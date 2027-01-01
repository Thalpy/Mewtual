//! A send meeting momentary local contention finishes under its original
//! token. The composer must not have to back off for work nobody refused.
use super::*;

async fn founded(
    path: PathBuf,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
    serde_json::Value,
) {
    let (app, main, queue) = app(path, None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    (app, main, queue, found)
}

/// The first pass is fully prepared when another worker takes the table. The
/// refused admission started no job, so the same command retries and saves.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_send_retries_final_admission_and_saves_exactly_once() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue, found) = founded(root.path().join("vault")).await;
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.send_final_edge.lock().unwrap() = Some(edge.clone());
    let args = native_send_args(&found, 4, "Saved after contention");
    let (reply, work) = unpolled_request(&main, &queue, "send_message", &args, sending::BUSY).await;
    let send = tokio::spawn(work);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .expect("the send prepared its final admission");
    let table = state.servers.lock().await;
    // The parked send cannot signal here. Discard any permit left by an
    // earlier phase so that the next one proves the admission itself retried.
    let busy = &state.native_text.send_preparation_busy;
    let _ = timeout(Duration::ZERO, busy.notified()).await;
    edge.release.notify_one();
    timeout(Duration::from_secs(10), busy.notified())
        .await
        .expect("a contended admission retries instead of refusing the send");
    assert!(!send.is_finished());
    drop(table);
    timeout(Duration::from_secs(60), send)
        .await
        .unwrap()
        .unwrap();
    let saved = found_value(reply.await.unwrap());
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "0");
    *state.native_text.send_final_edge.lock().unwrap() = None;

    // The token still names that one original, and the next message takes the
    // very next ordinal. A second append from the retry would occupy it.
    let again = command_value_after_busy(&main, &queue, "send_message", sending::BUSY, args).await;
    assert_eq!(again, saved);
    let next = command_value_after_busy(
        &main,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(&found, 5, "Next message"),
    )
    .await;
    assert_eq!(next["ordinal"], "1");
}

/// A contended send must not keep the row to itself. Only the final edge is
/// blocked here, so the send could retry, but another user of the row that is
/// already queued has to be served before that next try.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_contended_send_gives_the_row_to_its_next_user() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue, found) = founded(root.path().join("vault")).await;
    let state = app.state::<AppState>();
    let server = found["server"].as_u64().unwrap();
    let edge = AdmissionBarrier::new();
    *state.native_text.send_final_edge.lock().unwrap() = Some(edge.clone());
    let args = native_send_args(&found, 7, "Saved after another turn");
    let (reply, work) = unpolled_request(&main, &queue, "send_message", &args, sending::BUSY).await;
    let send = tokio::spawn(work);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .expect("the send prepared its final admission");

    let row = joined_work(&state, server).await;
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let scope = keep_session::current(&state, generation).unwrap();
    // Admission alone tries this lock, so the row's own workers stay free.
    let persist = persist_lock_for(&state, server);
    let saving = persist.lock().await;
    let mut reader = std::pin::pin!(row.foreground(scope));
    assert!(
        timeout(Duration::from_millis(50), reader.as_mut())
            .await
            .is_err(),
        "the prepared send still owns the row"
    );
    edge.release.notify_one();
    let turn = timeout(Duration::from_secs(10), reader)
        .await
        .expect("the refused send gave up the row before its pause")
        .unwrap();
    assert!(!send.is_finished(), "the send still owes its next try");
    drop(saving);
    drop(turn);

    timeout(Duration::from_secs(60), send)
        .await
        .unwrap()
        .unwrap();
    let saved = found_value(reply.await.unwrap());
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "0");
}

/// UI credits run out for a moment during capture. That refusal comes from the
/// founding helper, whose wording the composer cannot recognise as contention.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_send_retries_capture_when_ui_credits_are_briefly_spent() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue, found) = founded(root.path().join("vault")).await;
    let state = app.state::<AppState>();
    let busy = &state.native_text.send_preparation_busy;
    // A background worker can return a credit at the moment the send asks for
    // one. That send succeeds at once and proves nothing, so send another.
    for ordinal in 0..10_u8 {
        let (reply, work) = unpolled_request(
            &main,
            &queue,
            "send_message",
            &native_send_args(&found, 60 + ordinal, "Saved after a full budget"),
            sending::BUSY,
        )
        .await;
        // The command has paid for itself. Only its capture still needs a credit.
        let mut held = Vec::new();
        let mut drain = || {
            while let Ok(credit) = state.native_text.ui_budget.prepare() {
                held.push(credit);
            }
        };
        let _ = timeout(Duration::ZERO, busy.notified()).await;
        drain();
        let send = tokio::spawn(work);
        let contended = timeout(Duration::from_secs(60), async {
            while !send.is_finished() {
                drain();
                if timeout(Duration::from_millis(5), busy.notified())
                    .await
                    .is_ok()
                {
                    return true;
                }
            }
            false
        })
        .await
        .expect("the send neither finished nor met the spent budget");
        drop(held);
        timeout(Duration::from_secs(60), send)
            .await
            .unwrap()
            .unwrap();
        let saved = found_value(reply.await.unwrap());
        assert_eq!(saved["disposition"], "saved-local");
        assert_eq!(saved["ordinal"], ordinal.to_string());
        if contended {
            return;
        }
    }
    panic!("no send met the spent budget");
}
