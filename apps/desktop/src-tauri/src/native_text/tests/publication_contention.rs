//! The real outbox publisher keeps its turn through brief local contention,
//! and tells the window once when a sent message is recorded.
use super::*;
use connected::PublicationTurn;

/// Found a server and capture its installed row, as its own publisher does.
async fn founder_source(
    app: &tauri::App<MockRuntime>,
    main: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
) -> (serde_json::Value, Arc<connected::Source>) {
    unlock_current(app, main, queue).await;
    let found = found_request(main, 1, "Original");
    run(queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let target = state.native_text.ui_state.original_target().unwrap();
    let account = keep_session::current(&state, generation).unwrap();
    // The new row's own workers are starting and can briefly use every credit.
    let mut paid = timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(payment) = state.native_text.ui_budget.prepare() {
                break Some(payment);
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a UI credit became available");

    let table = state.servers.lock().await;
    let server = found["server"].as_u64().unwrap();
    let source = Arc::new(
        connected::Source::for_row(
            generation,
            &target,
            table.native(&server).unwrap(),
            account,
            &mut paid,
        )
        .unwrap(),
    );
    drop(table);
    (found, source)
}

/// A save wakes the publisher once. If the UI happens to hold the server table
/// at that moment, the turn has to wait for it: ending there would leave the
/// message for the five second timer. A solo founder has nothing to publish,
/// so a turn that really ran reports an idle outbox and a lost one `Retry`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_publication_turn_survives_a_briefly_held_server_table() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    let (_, source) = founder_source(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let table = state.servers.lock().await;
    let publication = connected::publish_debt(
        app.handle(),
        &state,
        &source,
        source.member_work(),
        (PublicationTurn::Retry, true),
    );
    tokio::pin!(publication);
    // The table stays held well past the first capture. A single attempt
    // would already have given up its turn by now.
    let early = timeout(Duration::from_millis(100), publication.as_mut()).await;
    assert!(
        early.is_err(),
        "the publication gave up its turn: {early:?}"
    );
    drop(table);
    let turn = timeout(Duration::from_secs(30), publication)
        .await
        .expect("the publication resumed once the table was free");
    assert_eq!(turn, PublicationTurn::FounderIdle);
}

/// An open chat shows the state it last read for its own message. The end of a
/// publication is the only thing that can tell it to read again. This solo
/// founder has nobody to send to, so both ends of a turn are entered directly.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_recorded_publication_asks_the_window_to_reread_it_once() {
    use tauri::Listener;

    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    let (found, source) = founder_source(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let message = catcoms_replication::chat::ActionId::from_bytes([0x5a; 32]);
    let (notices, mut seen) = tokio::sync::mpsc::unbounded_channel();
    let listener = app.listen_any("chat-v2-received", move |event| {
        let body: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        // The row's own workers may send notices about other changes.
        if body["action"] == hex::encode([0x5a; 32]) {
            let _ = notices.send(body);
        }
    });
    use connected::Checkpoint;
    let mut notice = serde_json::Value::Null;
    for (checkpoint, expected) in [
        (Checkpoint::NotRecorded, PublicationTurn::Retry),
        // The write may have happened before its last check failed.
        (Checkpoint::Unknown, PublicationTurn::Retry),
        (Checkpoint::Recorded, PublicationTurn::Checkpointed),
    ] {
        let turn =
            connected::finish_checkpoint(app.handle(), &state, &source, Some(message), checkpoint)
                .await;
        assert_eq!(turn, expected);
        if checkpoint == Checkpoint::NotRecorded {
            assert!(
                seen.try_recv().is_err(),
                "an unrecorded send told the window to expect a new state"
            );
            continue;
        }
        notice = timeout(Duration::from_secs(5), seen.recv())
            .await
            .unwrap_or_else(|_| panic!("{checkpoint:?} did not reach the window"))
            .unwrap();
        assert!(seen.try_recv().is_err(), "one checkpoint is one notice");
    }
    // The window rejects a notice with any other shape. `own` tells it not to
    // look for this message among the received ones.
    let mut expected = serde_json::json!({
        "server": found["server"],
        "channel": found["channel"],
        "context": found["context"],
        "action": hex::encode([0x5a; 32]),
        "own": true,
    });
    assert_eq!(notice, expected);
    assert!(seen.try_recv().is_err(), "one checkpoint is one notice");

    // A received message must still be looked for, so its notice has no mark.
    source
        .notify_received(app.handle(), &state, Some(message))
        .await;
    let received = timeout(Duration::from_secs(5), seen.recv())
        .await
        .expect("the received message reached the window")
        .unwrap();
    expected.as_object_mut().unwrap().remove("own");
    assert_eq!(received, expected);
    app.unlisten(listener);
}
