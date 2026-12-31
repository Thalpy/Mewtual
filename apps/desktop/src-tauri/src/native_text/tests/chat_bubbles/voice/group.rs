//! Three independently mounted Chat V2 vaults and the real group controller.
//! Run with --ignored; the browser uses synthetic media and private pipes.
use super::*;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_voice_three_vaults_browser_audio() {
    group_call(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_voice_three_vaults_browser_video() {
    group_call(true).await;
}

struct Leg<'a> {
    local: usize,
    remote: usize,
    participant: Participant<'a>,
    started: bool,
    established: bool,
    ended: bool,
}

// Order the vaults by their actual device IDs so that the lower simulated
// browser index is always the offerer. Construct targets independently from
// each vault's local membership projection, never another desktop's row.
async fn legs(desktops: [&Desktop; 3], video: bool) -> Vec<Leg<'_>> {
    let mut endpoints = Vec::new();
    for desktop in desktops {
        let roster = desktop
            .member_command("get_native_chat_members", membership::BUSY, json!({}))
            .await;
        let mut rows = roster["members"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 3);
        rows.sort_by(|a, b| {
            a["identity"]
                .as_str()
                .unwrap()
                .cmp(b["identity"].as_str().unwrap())
        });
        let local = rows.iter().position(|row| row["you"] == true).unwrap();
        let id = desktop.row["server"].as_u64().unwrap();
        assert!(desktop
            .app
            .state::<AppState>()
            .servers
            .lock()
            .await
            .legacy(&id)
            .is_none());
        endpoints.push((local, desktop, rows));
    }
    endpoints.sort_by_key(|(index, _, _)| *index);
    let mut result = Vec::new();
    for (local, &(index, desktop, ref rows)) in endpoints.iter().enumerate() {
        assert_eq!(index, local);
        for remote in 0..3 {
            if local == remote {
                continue;
            }
            let other = 3 - local - remote;
            for i in [remote, other] {
                assert!(rows[i]["identity"] == endpoints[i].2[i]["identity"]);
                assert!(rows[i]["admission"] == endpoints[i].2[i]["admission"]);
            }
            let mut request = json!({
                "server": desktop.row["server"],
                "expectedContext": desktop.row["context"],
                "channel": desktop.row["channel"],
                "attempt": hex::encode([local as u8 + 1; 16]),
                "peer": rows[remote]["identity"],
                "admission": rows[remote]["admission"],
                "otherPeer": rows[other]["identity"],
                "otherAdmission": rows[other]["admission"],
            });
            if video {
                request["video"] = json!(true);
            }
            result.push(Leg {
                local,
                remote,
                participant: Participant {
                    desktop,
                    request,
                    local: rows[local]["identity"].as_str().unwrap().to_owned(),
                },
                started: false,
                established: false,
                ended: false,
            });
        }
    }
    result
}

async fn group_call(video: bool) {
    let root = tempfile::tempdir().unwrap();
    let (founder, left) = joined_pair(root.path()).await;
    let right = governing::join_desktop(
        &founder,
        &root.path().join("right"),
        "Native voice exchange",
    )
    .await;
    left.await_epoch("first caller selects third admission", 2)
        .await;
    right.await_epoch("third caller sees both peers", 2).await;
    left.connect_once(&right.share().await).await;
    let mut calls = legs([&founder, &left, &right], video).await;
    let mut child = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "../scripts/native-voice-rtc-browser.mjs",
            "--native-stdio",
            "--group",
        ])
        .args(video.then_some("--video"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("launch native group acceptance");
    timeout(Duration::from_secs(120), async {
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap().take(8 * 1024 * 1024);
        let mut lines = BufReader::new(output).lines();
        input.write_all(b"READY\n").await.unwrap();
        while let Some(line) = lines.next_line().await.unwrap() {
            let msg: Value = serde_json::from_str(&line).expect("browser protocol JSON");
            if msg["done"] == true {
                assert_eq!(calls.len(), 6);
                assert!(calls
                    .iter()
                    .all(|leg| leg.started && leg.established && leg.ended));
                return;
            }
            // Never include an untrusted description or command in diagnostics.
            let leg = calls
                .iter_mut()
                .find(|leg| msg["index"] == leg.local && msg["peer"] == leg.remote)
                .expect("known directed group leg");
            assert!(msg["otherPeer"] == 3 - leg.local - leg.remote);
            assert!(msg["attempt"] == leg.participant.request["attempt"]);
            assert!(msg.get("video") == leg.participant.request.get("video"));
            let action = msg["action"].as_str().expect("browser action");
            let response = match leg.participant.invoke(action, msg["sdp"].as_str()).await {
                InvokeResponse::Ok(body) => {
                    let reply: Value = body.deserialize().unwrap();
                    leg.started |= action == "start";
                    leg.ended |= action == "end" && reply["phase"] == "ended";
                    leg.established |= if leg.local < leg.remote {
                        reply["phase"] == "accept" && reply["sdp"].is_string()
                    } else {
                        reply["phase"] == "active"
                    };
                    reply
                }
                InvokeResponse::Err(_) => json!({"phase":"ended"}),
            };
            let mut wire = serde_json::to_vec(&response).unwrap();
            wire.push(b'\n');
            input.write_all(&wire).await.unwrap();
        }
        panic!("group browser stopped before media checks completed");
    })
    .await
    .expect("native group acceptance timed out");
    assert!(timeout(Duration::from_secs(10), child.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
    drop(calls);
    right.close().await;
    left.close().await;
    founder.close().await;
}
