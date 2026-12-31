//! Room enrollment persists across the two-to-three-to-two media changes.
//! Drive three real Tauri queues in parallel over a private, tagged pipe.
use super::*;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_voice_room_join_expand_and_leave() {
    room_call(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Node, desktop npm dependencies and a Chromium browser"]
async fn native_video_room_join_expand_and_leave() {
    room_call(true).await;
}

async fn bootstrap(desktop: &Desktop) -> Value {
    let roster = desktop
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    let rows = roster["members"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let me = rows.iter().find(|m| m["you"] == true).unwrap();
    let id = desktop.row["server"].as_u64().unwrap();
    assert!(desktop
        .app
        .state::<AppState>()
        .servers
        .lock()
        .await
        .legacy(&id)
        .is_none());
    let allowed: Vec<_> = rows
        .iter()
        .filter(|m| m["you"] == false)
        .map(|m| json!({"peer": m["identity"], "admission": m["admission"]}))
        .collect();
    json!({
        "target": {
            "server": id,
            "channel": desktop.row["channel"],
            "expectedContext": desktop.row["context"]
        },
        "identity": me["identity"],
        "allowed": allowed,
    })
}

// Each mock app owns a separate worker queue. Complete one command at a time
// per vault, but do not block other vaults behind a slow membership check.
// Pass Busy through to the controller so its normal watchdog still applies.
async fn vault(
    desktop: &Desktop,
    mut commands: mpsc::Receiver<Value>,
    replies: mpsc::Sender<Value>,
) {
    let mut enrollment = None;
    let mut paired = false;
    let mut group_peers = std::collections::BTreeSet::new();
    let mut left = false;
    while let Some(mut message) = commands.recv().await {
        let id = message["id"].as_u64().unwrap();
        let args = message["request"].take();
        let action = args["action"].as_str().unwrap();
        let presence = matches!(action, "room" | "leave");
        if enrollment.is_none() {
            assert_eq!(action, "room");
            enrollment = Some(args["attempt"].as_str().unwrap().to_owned());
        }
        let token = if presence { "attempt" } else { "room" };
        assert!(args[token].as_str() == enrollment.as_deref());
        let answer = invite_command(&desktop.window, COMMAND, args.clone());
        let pending = desktop.queue.lock().unwrap().pop();
        if let Some(work) = pending {
            work.await;
        }
        let result = match answer.await.unwrap() {
            InvokeResponse::Ok(body) => {
                let reply: Value = body.deserialize().unwrap();
                if action == "room" {
                    assert!(reply["phase"] == "room" && reply["full"].is_boolean());
                    for member in reply["members"].as_array().unwrap() {
                        assert!(member["nonce"].is_string() && member["video"].is_boolean());
                    }
                } else if action == "leave" {
                    left = true;
                } else if reply["phase"] == "active" || reply["phase"] == "accept" {
                    if args["otherPeer"].is_string() {
                        group_peers.insert(args["peer"].as_str().unwrap().to_owned());
                    } else {
                        paired = true;
                    }
                }
                json!({"id": id, "reply": reply})
            }
            InvokeResponse::Err(error) => json!({"id": id, "error": error.0}),
        };
        assert!(replies.send(result).await.is_ok());
    }
    assert!(left && paired && group_peers.len() == 2);
}

async fn relay(
    child: &mut Child,
    setup: [Value; 3],
    commands: [mpsc::Sender<Value>; 3],
    mut replies: mpsc::Receiver<Value>,
) {
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap().take(16 * 1024 * 1024);
    let mut lines = BufReader::new(output).lines();
    input.write_all(b"READY\n").await.unwrap();
    let mut pending = 0usize;
    loop {
        let result = tokio::select! {
            Some(reply) = replies.recv() => {
                pending = pending.checked_sub(1).unwrap();
                reply
            }
            line = lines.next_line() => {
                let line = line.unwrap().expect("room harness exited before completion");
                let msg: Value = serde_json::from_str(&line).expect("room protocol JSON");
                if msg["done"] == true {
                    assert_eq!(pending, 0);
                    return;
                }
                let index = usize::try_from(msg["index"].as_u64().unwrap()).unwrap();
                if msg["bootstrap"] == true {
                    json!({"id": msg["id"], "reply": setup[index]})
                } else {
                    // Never format a failed send: the command can contain SDP.
                    assert!(commands[index].try_send(msg).is_ok());
                    pending += 1;
                    continue;
                }
            }
        };
        let mut wire = serde_json::to_vec(&result).unwrap();
        wire.push(b'\n');
        input.write_all(&wire).await.unwrap();
    }
}

async fn room_call(video: bool) {
    let root = tempfile::tempdir().unwrap();
    let (founder, first) = joined_pair(root.path()).await;
    let second = governing::join_desktop(
        &founder,
        &root.path().join("third"),
        "Native voice exchange",
    )
    .await;
    first
        .await_epoch("room member sees third admission", 2)
        .await;
    second.await_epoch("third member sees both peers", 2).await;
    first.connect_once(&second.share().await).await;
    let setup = [
        bootstrap(&founder).await,
        bootstrap(&first).await,
        bootstrap(&second).await,
    ];
    let mut child = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "../scripts/native-voice-rtc-browser.mjs",
            "--native-stdio",
            "--room",
        ])
        .args(video.then_some("--video"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("launch room browser acceptance");
    let (a, founder_rx) = mpsc::channel(16);
    let (b, first_rx) = mpsc::channel(16);
    let (c, second_rx) = mpsc::channel(16);
    let (tx, rx) = mpsc::channel(48);
    timeout(Duration::from_secs(270), async {
        tokio::join!(
            relay(&mut child, setup, [a, b, c], rx),
            vault(&founder, founder_rx, tx.clone()),
            vault(&first, first_rx, tx.clone()),
            vault(&second, second_rx, tx)
        );
        assert!(child.wait().await.unwrap().success());
    })
    .await
    .expect("room lifecycle timed out");
    second.close().await;
    first.close().await;
    founder.close().await;
}
