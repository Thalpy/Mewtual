//! The real outbox publisher keeps its turn through brief local contention.
use super::*;
use connected::PublicationTurn;

/// A save wakes the publisher once. If the UI happens to hold the server table
/// at that moment, the turn has to wait for it: ending there would leave the
/// message for the five second timer. A solo founder has nothing to publish,
/// so a turn that really ran reports an idle outbox and a lost one `Retry`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_publication_turn_survives_a_briefly_held_server_table() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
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
    let publication = connected::publish_debt(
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
