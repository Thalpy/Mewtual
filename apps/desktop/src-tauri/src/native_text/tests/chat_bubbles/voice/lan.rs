//! Cross-host opt-in acceptance. The wrapper privately pipes the founder's
//! one invitation to the joiner. Never log it, the approved host, or SDP.
use super::*;
use std::io::{IsTerminal, Write};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const GROUP: &str = "LAN voice acceptance";

async fn receive_invite() -> String {
    use std::io::{BufRead, Read};
    assert!(
        !std::io::stdin().is_terminal(),
        "private invite pipe required"
    );
    // A detached reader cannot hold runtime shutdown open if the other
    // endpoint disappears before passing its one line to the wrapper.
    let (send, recv) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let input = std::io::stdin();
        let mut bounded = input.lock().take(1024 * 1024);
        if bounded.read_line(&mut line).is_ok() && line.ends_with('\n') {
            let _ = send.send(line);
        }
    });
    let line = recv.await.expect("missing LAN invitation");
    let code = line.trim();
    assert!(!code.is_empty() && code.bytes().all(|b| b.is_ascii_hexdigit()));
    code.to_owned()
}

async fn mount(desktop: &mut Desktop, role: &str) {
    match role {
        "founder" => {
            assert!(
                !std::io::stdout().is_terminal(),
                "private invite pipe required"
            );
            let found = found_request(&desktop.window, 1, GROUP);
            run(&desktop.queue).await;
            desktop.row = found_value(found.await.unwrap());
            let invite = desktop
                .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
                .await;
            let hex = invite.as_str().expect("missing invite");
            assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
            // libtest can leave a partial "test ..." line on stdout.
            let mut output = std::io::stdout().lock();
            writeln!(output, "\nLAN_INVITE {hex}").unwrap();
            output.flush().unwrap();
        }
        "joiner" => {
            let host = std::env::var("MEWTUAL_LAN_HOST").expect("missing approved LAN host");
            assert!(host
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| ip.is_private()));
            let invite = receive_invite().await;
            let reply = command_after_busy(
                &desktop.window,
                &desktop.queue,
                "join_server",
                JOIN_BUSY,
                json!({"inviteHex": invite, "approvedHost": host, "displayName": "Member",
                    "serverName": GROUP, "isDm": false, "allowSwitchboards": false}),
            )
            .await;
            let InvokeResponse::Ok(body) = reply else {
                panic!("LAN join refused");
            };
            desktop.row = body.deserialize().unwrap();
        }
        _ => panic!("set MEWTUAL_LAN_ROLE to founder or joiner"),
    }
}

async fn bootstrap(desktop: &Desktop) -> Value {
    let id = desktop.row["server"].as_u64().unwrap();
    assert!(desktop
        .app
        .state::<AppState>()
        .servers
        .lock()
        .await
        .legacy(&id)
        .is_none());
    loop {
        let roster = desktop
            .member_command("get_native_chat_members", membership::BUSY, json!({}))
            .await;
        let rows = roster["members"].as_array().unwrap();
        if rows.len() == 1 {
            SystemClock.sleep(Duration::from_millis(500)).await;
            continue;
        }
        assert_eq!(rows.len(), 2);
        let me = rows.iter().find(|m| m["you"] == true).unwrap();
        let peer = rows.iter().find(|m| m["you"] == false).unwrap();
        return json!({
            "target": {"server": id, "channel": desktop.row["channel"], "expectedContext": desktop.row["context"]},
            "identity": me["identity"],
            "allowed": [{"peer": peer["identity"], "admission": peer["admission"]}],
        });
    }
}

// The IPC deliberately acknowledges idempotent hangups. A reply alone
// cannot show that the measured call and its room have actually gone.
#[derive(Default)]
struct Receipt {
    active: Option<String>,
    ended: bool,
    left: bool,
}

impl Receipt {
    fn observe(&mut self, action: &str, attempt: &str, phase: &str) {
        if action == "start" {
            *self = Self::default();
        }
        if matches!(phase, "accept" | "active") && !matches!(action, "room" | "leave" | "end") {
            if self.active.is_none() {
                eprintln!("LAN native description exchange complete");
            }
            self.active = Some(attempt.to_owned());
            self.ended = false;
        }
        if phase == "ended" {
            if action == "end" && self.active.as_deref() == Some(attempt) {
                self.ended = true;
            }
            if action == "leave" {
                self.left = true;
            }
        }
    }

    fn complete(&self, call_present: bool, room_present: bool) -> bool {
        self.ended && self.left && !call_present && !room_present
    }
}

#[test]
fn native_voice_lan_requires_matching_end_and_empty_native_slots() {
    let mut receipt = Receipt::default();
    receipt.observe("poll", "first", "active");
    receipt.observe("end", "first", "ended");
    receipt.observe("start", "retry", "waiting");
    receipt.observe("answer", "retry", "accept");
    receipt.observe("end", "first", "ended");
    receipt.observe("leave", "room", "ended");
    assert!(!receipt.complete(false, false));
    receipt.observe("end", "retry", "ended");
    assert!(!receipt.complete(true, false));
    assert!(!receipt.complete(false, true));
    assert!(receipt.complete(false, false));
}

async fn media(desktop: &Desktop, setup: Value) {
    let script = if std::env::var_os("MEWTUAL_LAN_WRTC").is_some() {
        "../scripts/native-lan-node.mjs"
    } else {
        "../scripts/native-voice-rtc-browser.mjs"
    };
    let mut child = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([script, "--native-stdio", "--lan"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // On unwind let EOF reach the browser owner. Killing Node first
        // would bypass its profile and descendant cleanup.
        .kill_on_drop(false)
        .spawn()
        .expect("launch LAN voice endpoint");
    let result = timeout(
        Duration::from_secs(155),
        exchange(desktop, setup, &mut child),
    )
    .await;
    // Dropping exchange closes stdin even on timeout. Allow the owner to
    // finish browser shutdown before the outer process-tree guard is needed.
    let status = match timeout(Duration::from_secs(25), child.wait()).await {
        Ok(status) => status.unwrap(),
        Err(_) => {
            let _ = timeout(Duration::from_secs(5), child.kill()).await;
            panic!("LAN endpoint cleanup timed out");
        }
    };
    let receipt = result.expect("LAN media timeout");
    assert!(status.success(), "LAN endpoint failed");
    let state = desktop.app.state::<AppState>();
    let calls = &state.native_text.voice;
    assert!(
        receipt.complete(calls.has_attempt(), calls.has_enrollment()),
        "missing native call or room teardown"
    );
}

async fn exchange(desktop: &Desktop, setup: Value, child: &mut tokio::process::Child) -> Receipt {
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap().take(8 * 1024 * 1024);
    let mut lines = BufReader::new(output).lines();
    input.write_all(b"READY\n").await.unwrap();
    let mut enrollment = None;
    let mut receipt = Receipt::default();
    loop {
        let line = lines
            .next_line()
            .await
            .unwrap()
            .expect("LAN endpoint stopped before media check");
        let mut msg: Value = serde_json::from_str(&line).expect("LAN endpoint protocol");
        if msg["done"] == true {
            break;
        }
        let id = msg["id"].as_u64().unwrap();
        let result = if msg["bootstrap"] == true {
            json!({"id": id, "reply": setup})
        } else {
            let request = msg["request"].take();
            let action = request["action"].as_str().unwrap();
            if enrollment.is_none() {
                assert!(action == "room");
                enrollment = Some(request["attempt"].as_str().unwrap().to_owned());
            }
            let token = if matches!(action, "room" | "leave") {
                "attempt"
            } else {
                "room"
            };
            assert!(request[token].as_str() == enrollment.as_deref());
            let answer = invite_command(&desktop.window, COMMAND, request.clone());
            let pending = desktop.queue.lock().unwrap().pop();
            if let Some(work) = pending {
                work.await;
            }
            match answer.await.unwrap() {
                InvokeResponse::Ok(body) => {
                    let reply: Value = body.deserialize().unwrap();
                    receipt.observe(
                        action,
                        request["attempt"].as_str().unwrap(),
                        reply["phase"].as_str().unwrap_or_default(),
                    );
                    json!({"id": id, "reply": reply})
                }
                InvokeResponse::Err(error) => json!({"id": id, "error": error.0}),
            }
        };
        let mut wire = serde_json::to_vec(&result).unwrap();
        wire.push(b'\n');
        input.write_all(&wire).await.unwrap();
    }
    receipt
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires two hosts and private LAN acceptance wrapper"]
async fn native_voice_lan_room() {
    let role = std::env::var("MEWTUAL_LAN_ROLE").expect("missing LAN role");
    let root = tempfile::tempdir().unwrap();
    let (desktop, setup) = timeout(Duration::from_secs(150), async {
        let mut desktop = Desktop::unlock(&root.path().join("vault"), None).await;
        mount(&mut desktop, &role).await;
        eprintln!("LAN vault mounted");
        let setup = bootstrap(&desktop).await;
        eprintln!("LAN roster ready");
        (desktop, setup)
    })
    .await
    .expect("LAN room setup timed out");
    media(&desktop, setup).await;
    timeout(Duration::from_secs(20), desktop.close())
        .await
        .expect("LAN vault close timed out");
    eprintln!("LAN room left and vault closed");
}
