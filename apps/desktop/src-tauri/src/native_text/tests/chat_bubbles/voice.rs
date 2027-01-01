//! Two real desktop vaults, each driving just its own ACL-checked IPC.
//! The only path for the descriptions between them is the connected mesh.
//! The opt-in browser test also exercises the live WebRTC audio path.
mod group;
mod lan;
mod room;
use super::*;
use tauri::ipc::InvokeResponse;

const BUSY: &str = "Voice busy.";
const COMMAND: &str = "native_voice_call";

struct Participant<'a> {
    desktop: &'a Desktop,
    request: Value,
    local: String,
}

impl<'a> Participant<'a> {
    async fn select(desktop: &'a Desktop, nonce: u8) -> Self {
        let roster = desktop
            .member_command("get_native_chat_members", membership::BUSY, json!({}))
            .await;
        let rows = roster["members"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let own = rows.iter().find(|m| m["you"] == true).unwrap();
        let peer = rows.iter().find(|m| m["you"] == false).unwrap();
        let id = desktop.row["server"].as_u64().unwrap();
        let state = desktop.app.state::<AppState>();
        assert!(state.servers.lock().await.legacy(&id).is_none());
        Self {
            desktop,
            local: own["identity"].as_str().unwrap().to_owned(),
            request: json!({
                "server": id,
                "expectedContext": desktop.row["context"],
                "channel": desktop.row["channel"],
                "peer": peer["identity"],
                "admission": peer["admission"],
                "attempt": hex::encode([nonce; 16]),
            }),
        }
    }

    async fn invoke(&self, action: &str, sdp: Option<&str>) -> InvokeResponse {
        let mut args = self.request.clone();
        args["action"] = json!(action);
        if let Some(sdp) = sdp {
            args["sdp"] = json!(sdp);
        }
        command_after_busy(
            &self.desktop.window,
            &self.desktop.queue,
            COMMAND,
            BUSY,
            args,
        )
        .await
    }

    async fn success(&self, action: &str, sdp: Option<&str>) -> Value {
        match self.invoke(action, sdp).await {
            InvokeResponse::Ok(body) => body.deserialize().unwrap(),
            InvokeResponse::Err(error) => panic!("voice {action} refused: {error:?}"),
        }
    }
}

/// The two distinct fixtures model complete gathered audio-only descriptions.
/// These are fixed test credentials and fingerprints, never real browser data.
fn description(answer: bool) -> String {
    let (session, setup, fragment, port, byte) = if answer {
        (2, "active", "YZYZ", 50002, "BB")
    } else {
        (1, "actpass", "ABAB", 50001, "AA")
    };
    let fingerprint = [byte; 32].join(":");
    format!(
        "v=0\r\no=- {session} 1 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n\
         a=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n\
         c=IN IP4 0.0.0.0\r\na=mid:0\r\na=sendrecv\r\na=rtcp-mux\r\n\
         a=rtpmap:111 opus/48000/2\r\na=ice-ufrag:{fragment}\r\n\
         a=ice-pwd:abcdefghijklmnopqrstuvwx\r\na=setup:{setup}\r\n\
         a=fingerprint:sha-256 {fingerprint}\r\n\
         a=candidate:1 1 udp 2130706431 127.0.0.1 {port} typ host\r\n\
         a=end-of-candidates\r\n"
    )
}

/// Poll both sides as the two clients do. The waiting side cannot let its
/// local heartbeat expire while the other negotiates or discovery catches up.
async fn negotiate(low: &Participant<'_>, high: &Participant<'_>) {
    let offer = description(false);
    let answer = description(true);
    let mut offered = false;
    let mut answered = false;
    loop {
        let l = low.success("poll", None).await;
        match l["phase"].as_str().unwrap() {
            "waiting" => assert!(l["sdp"].is_null()),
            "offer" if !offered => {
                assert!(l["sdp"].is_null());
                low.success("offer", Some(&offer)).await;
                offered = true;
            }
            "accept" if answered => {
                assert_eq!(l["sdp"], answer);
                assert_eq!(high.success("poll", None).await["phase"], "active");
                return;
            }
            phase => panic!("unexpected low-device phase {phase}"),
        }
        let h = high.success("poll", None).await;
        match h["phase"].as_str().unwrap() {
            "waiting" if !answered => assert!(h["sdp"].is_null()),
            "answer" if offered && !answered => {
                assert_eq!(h["sdp"], offer);
                high.success("answer", Some(&answer)).await;
                answered = true;
            }
            "active" if answered => {}
            phase => panic!("unexpected high-device phase {phase}"),
        }
        SystemClock.sleep(Duration::from_secs(1)).await;
    }
}

async fn joined_pair(root: &Path) -> (Desktop, Desktop) {
    let group = "Native voice exchange";
    let mut founder = Desktop::unlock(&root.join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = governing::join_desktop(&founder, &root.join("member"), group).await;
    (founder, member)
}

async fn participants<'a>(
    founder: &'a Desktop,
    member: &'a Desktop,
) -> (Participant<'a>, Participant<'a>) {
    let a = Participant::select(founder, 1).await;
    let b = Participant::select(member, 2).await;
    assert_eq!(a.request["peer"], b.local);
    assert_eq!(b.request["peer"], a.local);
    if a.local < b.local {
        (a, b)
    } else {
        (b, a)
    }
}

/// Busy after preparing a start must leave neither an active call nor the
/// pending reservation behind. A renderer retries with the same attempt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_voice_busy_at_final_admission_allows_same_attempt_retry() {
    use std::sync::atomic::Ordering;

    let root = tempfile::tempdir().unwrap();
    let (founder, member) = joined_pair(root.path()).await;
    {
        let caller = Participant::select(&founder, 1).await;
        let state = founder.app.state::<AppState>();
        let calls = &state.native_text.voice;
        assert!(!calls.has_attempt());
        calls.force_start_busy.store(true, Ordering::SeqCst);
        let mut args = caller.request.clone();
        args["action"] = json!("start");

        // Bypass the usual Busy retry helper so the failed attempt can be
        // inspected before a retry. Earlier transient refusals do not consume
        // the hook and must not be mistaken for the final admission failure.
        timeout(LOCAL_SELECTION, async {
            loop {
                let reply = invite_command(&founder.window, COMMAND, args.clone());
                let work = founder.queue.lock().unwrap().pop();
                if let Some(work) = work {
                    work.await;
                }
                let InvokeResponse::Err(error) = reply.await.unwrap() else {
                    panic!("start succeeded despite forced final admission refusal");
                };
                assert_eq!(error.0, json!(BUSY));
                assert!(!calls.has_attempt(), "Busy left an abandoned voice attempt");
                if !calls.force_start_busy.load(Ordering::SeqCst) {
                    break;
                }
                SystemClock.sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("start reached final admission");

        assert_eq!(caller.success("start", None).await["phase"], "waiting");
        assert!(calls.has_attempt());
        assert_eq!(caller.success("poll", None).await["phase"], "waiting");
        assert_eq!(caller.success("end", None).await["phase"], "ended");
        assert!(!calls.has_attempt());
    }
    member.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_voice_two_vaults_exchange_audio_sdp_only_after_mutual_join() {
    let root = tempfile::tempdir().unwrap();
    let (founder, member) = joined_pair(root.path()).await;
    let (low, high) = participants(&founder, &member).await;

    // Start the device that could generate an offer. Neither a connected
    // transport nor knowing the other member's admission is consent.
    assert_eq!(low.success("start", None).await["phase"], "waiting");
    SystemClock.sleep(Duration::from_secs(1)).await;
    let alone = low.success("poll", None).await;
    assert_eq!(alone["phase"], "waiting");
    assert!(alone["sdp"].is_null());

    high.success("start", None).await;
    timeout(BRIDGE_SELECTION, negotiate(&low, &high))
        .await
        .expect("two installed native rows exchange the exact offer and answer");

    assert_eq!(low.success("end", None).await["phase"], "ended");
    assert_eq!(low.success("end", None).await["phase"], "ended");
    let InvokeResponse::Err(error) = low.invoke("poll", None).await else {
        panic!("a late poll cannot recover an ended answer");
    };
    assert_eq!(error.0, json!("Voice ended."));
    // Keep the other renderer alive. It must detect loss of *remote*
    // participation even though both vaults and the TCP route still exist.
    timeout(Duration::from_secs(35), async {
        loop {
            SystemClock.sleep(Duration::from_secs(1)).await;
            match high.invoke("poll", None).await {
                InvokeResponse::Err(error) => {
                    assert_eq!(error.0, json!("Voice ended."));
                    return;
                }
                InvokeResponse::Ok(body) => {
                    let status: Value = body.deserialize().unwrap();
                    assert_eq!(status["phase"], "active");
                }
            }
        }
    })
    .await
    .expect("local polling alone cannot renew a remote voice participant");
    drop((low, high));
    member.close().await;
    founder.close().await;
}

/// Opt-in full-chain check. Pipe only the browser's action and description
/// through the test process; each vault supplies its own real roster bindings.
/// Keep stdout strictly for the protocol and do not log SDP or ICE on failure.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_voice_two_vaults_browser_audio() {
    browser_call(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_voice_two_vaults_browser_video() {
    browser_call(true).await;
}

async fn browser_call(video: bool) {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::process::Command;

    let root = tempfile::tempdir().unwrap();
    let (founder, member) = joined_pair(root.path()).await;
    let (low, high) = participants(&founder, &member).await;
    let mut peers = [low, high];
    if video {
        for peer in &mut peers {
            peer.request["video"] = json!(true);
        }
    }

    let mut child = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["../scripts/native-voice-rtc-browser.mjs", "--native-stdio"])
        .args(video.then_some("--video"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("launch native browser acceptance");
    timeout(Duration::from_secs(120), async {
        let mut input = child.stdin.take().unwrap();
        // Bound the entire exchange, including repeated polls and descriptions.
        let output = child.stdout.take().unwrap().take(4 * 1024 * 1024);
        let mut lines = BufReader::new(output).lines();
        input.write_all(b"READY\n").await.unwrap();
        let mut started = [false; 2];
        let mut ended = [false; 2];
        let mut offer = None;
        let mut answer = None;
        let mut received = [false; 2];
        while let Some(line) = lines.next_line().await.unwrap() {
            let msg: Value = serde_json::from_str(&line).expect("browser protocol JSON");
            if msg["done"] == true {
                assert!(started == [true; 2] && ended == [true; 2]);
                assert!(received == [true; 2], "both native descriptions delivered");
                return;
            }
            let index = match msg["index"].as_u64() {
                Some(i @ 0..=1) => i as usize,
                _ => panic!("invalid browser endpoint"),
            };
            // The session must repeat its exact consent mode on every action,
            // including poll and hangup. Audio keeps the original wire shape.
            assert_eq!(
                msg.get("video").and_then(Value::as_bool),
                video.then_some(true)
            );
            let action = msg["action"].as_str().expect("browser action");
            let sdp = msg["sdp"].as_str();
            let response = match peers[index].invoke(action, sdp).await {
                InvokeResponse::Ok(body) => {
                    let reply: Value = body.deserialize().unwrap();
                    match (index, action) {
                        (_, "start") => started[index] = true,
                        (0, "offer") => offer = sdp.map(str::to_owned),
                        (1, "answer") => answer = sdp.map(str::to_owned),
                        (_, "end") => ended[index] = reply["phase"] == "ended",
                        (_, "poll") => {}
                        _ => panic!("unexpected browser action or role"),
                    }
                    // A browser-only signalling fallback must never satisfy this test.
                    match (index, reply["phase"].as_str()) {
                        (1, Some("answer")) => {
                            assert!(offer.is_some() && reply["sdp"].as_str() == offer.as_deref());
                            received[1] = true;
                        }
                        (0, Some("accept")) => {
                            assert!(answer.is_some() && reply["sdp"].as_str() == answer.as_deref());
                            received[0] = true;
                        }
                        _ => {}
                    }
                    reply
                }
                InvokeResponse::Err(_) => json!({"phase": "ended"}),
            };
            let mut wire = serde_json::to_vec(&response).unwrap();
            wire.push(b'\n');
            input.write_all(&wire).await.unwrap();
        }
        panic!("browser stopped before verifying media");
    })
    .await
    .expect("native browser acceptance timed out");
    let status = timeout(Duration::from_secs(10), child.wait())
        .await
        .expect("browser test did not exit")
        .unwrap();
    assert!(status.success(), "browser test failed");
    drop(peers);
    member.close().await;
    founder.close().await;
}
