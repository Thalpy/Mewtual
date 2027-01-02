//! A failed server creation asks the person to keep Mewtual open exactly while
//! closing it would leave a vault that cannot open again.
use super::*;

/// A real creation held just before one named setup step.
struct Paused {
    edge: Arc<AdmissionBarrier>,
    reply: Reply,
    task: tokio::task::JoinHandle<()>,
    queue: Queue,
    main: tauri::WebviewWindow<MockRuntime>,
    app: tauri::App<MockRuntime>,
}

async fn paused_creation(path: PathBuf, step: &'static str) -> Paused {
    let (app, main, queue) = app(path, None, true);
    unlock_current(&app, &main, &queue).await;
    let edge = AdmissionBarrier::new();
    *app.state::<AppState>()
        .native_text
        .found_step_edge
        .lock()
        .unwrap() = Some((step, edge.clone()));
    let reply = found_request(&main, 1, "Original");
    let task = tokio::spawn(run(&queue));
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .expect("the real creation reached the held step");
    Paused {
        edge,
        reply,
        task,
        queue,
        main,
        app,
    }
}

fn refusal(reply: tauri::ipc::InvokeResponse) -> String {
    let tauri::ipc::InvokeResponse::Err(error) = reply else {
        panic!("a refused creation reported success");
    };
    error.0.as_str().unwrap().to_owned()
}

fn expected(reason: &str, advised: bool) -> String {
    if advised {
        format!("{reason} {}", founding::KEEP_OPEN)
    } else {
        reason.to_owned()
    }
}

/// Another owner keeps the index slot past the step's whole retry time. The
/// two saves and the device lookup all need that slot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_busy_advises_keeping_the_app_open_only_between_the_saves() {
    for (step, advised) in [
        ("device preparation", false),
        ("activation save", true),
        ("review storage", false),
    ] {
        let root = tempfile::tempdir().unwrap();
        let paused = paused_creation(root.path().join("vault"), step).await;
        let occupied = hold_vault_metadata(&paused.app.state::<AppState>()).await;
        paused.edge.release.notify_one();
        paused.task.await.unwrap();
        assert_eq!(
            refusal(paused.reply.await.unwrap()),
            expected(founding::BUSY, advised),
            "{step}"
        );
        drop(occupied);
        // The advice is honest only if the same request can still finish.
        let retry = found_request(&paused.main, 1, "Original");
        run(&paused.queue).await;
        assert_eq!(found_value(retry.await.unwrap())["backend"], "text-v2");
    }
}

/// Locking the vault replaces the reason with a generic one. The advice must
/// survive that, because this process still holds the only signing device.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_superseded_advises_keeping_the_app_open_only_between_the_saves() {
    for (step, advised) in [
        ("device preparation", false),
        ("transport preparation", true),
        ("review storage", false),
    ] {
        let root = tempfile::tempdir().unwrap();
        let paused = paused_creation(root.path().join("vault"), step).await;
        let state = paused.app.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        paused.edge.release.notify_one();
        paused.task.await.unwrap();
        assert_eq!(
            refusal(paused.reply.await.unwrap()),
            expected(founding::SUPERSEDED, advised),
            "{step}"
        );
        timeout(
            Duration::from_secs(60),
            sources::close_server_rows(&state, &SystemClock),
        )
        .await
        .unwrap()
        .unwrap();
        drop(close);
    }
}

/// The saved network file no longer matches, which is neither contention nor
/// a lock. The general refusal needs the same advice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_storage_failure_after_pending_advises_keeping_the_app_open() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let paused = paused_creation(path.clone(), "transport preparation").await;
    let network = std::fs::read_dir(path.join("servers"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|file| file.to_string_lossy().ends_with(".native-net-v1"))
        .expect("the Pending save wrote its network file");
    let mut bytes = std::fs::read(&network).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&network, bytes).unwrap();
    paused.edge.release.notify_one();
    paused.task.await.unwrap();
    assert_eq!(
        refusal(paused.reply.await.unwrap()),
        expected(
            "Server setup did not finish (Storage). Retry with the same request.",
            true
        )
    );
}
