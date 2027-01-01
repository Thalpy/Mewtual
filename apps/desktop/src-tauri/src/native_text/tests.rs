//! Actual Tauri ACL/router, real selected3 vault and AppState finalization.
//! Scheduling barriers never replace a secret, owner or native generation.
use super::*;
use catcoms_replication::chat::ActionId;
use tauri::test::MockRuntime;
use tokio::sync::{oneshot, Notify};

mod chat_bubbles;
mod founding_advice;
mod linked_rejoin_predecessor;
mod publication_contention;
mod send_contention;

const SECRET: &str = "native text fixture secret";
const JOIN_BUSY: &str = "Chat is busy. Retry the same invitation.";
type Queue = Arc<StdMutex<Vec<Task>>>;
type Reply = oneshot::Receiver<tauri::ipc::InvokeResponse>;

/// Signal only after the real permit future has registered a waiter.
pub(super) async fn observe_queued_turn<F: Future>(
    permit: F,
    probe: &StdMutex<Option<oneshot::Sender<()>>>,
) -> F::Output {
    let mut permit = std::pin::pin!(permit);
    std::future::poll_fn(|cx| {
        let result = permit.as_mut().poll(cx);
        if result.is_pending() {
            if let Some(queued) = probe.lock().unwrap().take() {
                let _ = queued.send(());
            }
        }
        result
    })
    .await
}

pub(crate) struct AdmissionBarrier {
    armed: AtomicBool,
    arrived: Notify,
    release: Notify,
}
impl AdmissionBarrier {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            armed: AtomicBool::new(true),
            arrived: Notify::new(),
            release: Notify::new(),
        })
    }
    pub(crate) async fn wait_once(&self) {
        if self.armed.swap(false, Ordering::SeqCst) {
            self.arrived.notify_one();
            self.release.notified().await;
        }
    }
}

pub(super) struct FounderArchiveProbe {
    pub(super) denied: Notify,
    pub(super) exact: Arc<AdmissionBarrier>,
    pub(super) live_publish: Arc<AdmissionBarrier>,
    pub(super) live_action: std::sync::OnceLock<ActionId>,
    pub(super) waiting: std::sync::OnceLock<Arc<dyn catcoms_rt::RequestAuthority>>,
}

pub(super) struct MembershipReplyProbe {
    pub(super) ready: Arc<AdmissionBarrier>,
    pub(super) waiting_for_table: Notify,
    pub(super) body: StdMutex<Option<blake3::Hash>>,
}

impl MembershipReplyProbe {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            ready: AdmissionBarrier::new(),
            waiting_for_table: Notify::new(),
            body: StdMutex::new(None),
        })
    }

    pub(super) fn record_body(&self, body: &[u8]) {
        let mut recorded = self.body.lock().unwrap();
        assert!(
            recorded.is_none(),
            "one contact command must produce one reply"
        );
        *recorded = Some(blake3::hash(body));
    }

    pub(super) async fn observe_table_wait<F: Future>(&self, lock: F) -> F::Output {
        let mut lock = std::pin::pin!(lock);
        std::future::poll_fn(|context| {
            let polled = lock.as_mut().poll(context);
            if polled.is_pending() {
                self.waiting_for_table.notify_one();
            }
            polled
        })
        .await
    }
}

/// Observe the receive and targeted export of an already persisted profile.
pub(super) struct ProfileReceiveProbe {
    pub(super) slot: std::sync::OnceLock<u8>,
    pub(super) receive_deadline: std::sync::OnceLock<u64>,
    pub(super) saved: Arc<AdmissionBarrier>,
    pub(super) busy: Notify,
    pub(super) relayed: Notify,
    pub(super) wakes: std::sync::atomic::AtomicUsize,
    pub(super) watch_duplicate: AtomicBool,
    pub(super) duplicate: Notify,
}

impl ProfileReceiveProbe {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            slot: std::sync::OnceLock::new(),
            receive_deadline: std::sync::OnceLock::new(),
            saved: AdmissionBarrier::new(),
            busy: Notify::new(),
            relayed: Notify::new(),
            wakes: std::sync::atomic::AtomicUsize::new(0),
            watch_duplicate: AtomicBool::new(false),
            duplicate: Notify::new(),
        })
    }
}

pub(super) struct GoverningApplyProbe {
    pub(super) preparation_busy: Arc<AdmissionBarrier>,
    pub(super) short_capture: AtomicBool,
    pub(super) submissions: std::sync::atomic::AtomicUsize,
    pub(super) received: Arc<AdmissionBarrier>,
    pub(super) local_busy: Arc<AdmissionBarrier>,
    pub(super) fast_selected:
        StdMutex<Option<(catcoms_replication::chat::owner_header::OwnerHeaderId, u64)>>,
    pub(super) fast_applied: Notify,
}

pub(super) struct HistoryReplyProbe {
    pub(super) action: catcoms_replication::chat::ActionId,
    pub(super) edge: Arc<AdmissionBarrier>,
    pub(super) staging_retry: Arc<AdmissionBarrier>,
    pub(super) capture_busy: Arc<AdmissionBarrier>,
    pub(super) staged: Option<Arc<BlockingIoBarrier>>,
    pub(super) waiter_retained: AtomicBool,
    pub(super) attempts: std::sync::atomic::AtomicUsize,
    pub(super) selection: Option<Arc<HistorySelectionReadback>>,
}

pub(super) struct HistorySelectionReadback {
    original: std::sync::Weak<server_table::NativeMemberWork>,
    expected: [(ActionId, ActionId); 4],
    selected_at: tokio::sync::watch::Sender<[Option<u64>; 4]>,
}

impl HistorySelectionReadback {
    pub(super) fn is_for(&self, row: &Arc<server_table::NativeMemberWork>) -> bool {
        std::ptr::eq(self.original.as_ptr(), Arc::as_ptr(row))
    }

    pub(super) fn record(&self, action: ActionId, target: ActionId, now: u64) {
        let Some(index) = self
            .expected
            .iter()
            .position(|entry| *entry == (action, target))
        else {
            return;
        };
        self.selected_at.send_if_modified(|times| {
            if times[index].is_some() {
                return false;
            }
            times[index] = Some(now);
            true
        });
    }
}

#[test]
fn history_readback_keeps_the_first_exact_completion() {
    let target = ActionId::from_bytes([1; 32]);
    let actions = [2_u8, 3, 4, 5].map(|id| ActionId::from_bytes([id; 32]));
    let expected = actions.map(|action| (action, target));
    let (selected_at, observed) = tokio::sync::watch::channel([None; 4]);
    let readback = HistorySelectionReadback {
        original: std::sync::Weak::new(),
        expected,
        selected_at,
    };
    readback.record(actions[0], actions[1], 10);
    readback.record(target, target, 11);
    assert_eq!(*observed.borrow(), [None; 4]);
    readback.record(actions[0], target, 12);
    readback.record(actions[0], target, 19);
    readback.record(actions[2], target, 22);
    assert_eq!(*observed.borrow(), [Some(12), None, Some(22), None]);
}

pub(super) struct DiscoveryTurnProbe {
    pub(super) peer: catcoms_rt::PeerId,
    pub(super) requester: catcoms_rt::PeerId,
    pub(super) received: Arc<AdmissionBarrier>,
    pub(super) refreshed: Arc<BlockingIoBarrier>,
    pub(super) prepared: AtomicBool,
    pub(super) refreshes: std::sync::atomic::AtomicUsize,
    pub(super) attempts: std::sync::atomic::AtomicUsize,
    pub(super) held_attempt: std::sync::OnceLock<usize>,
    pub(super) first_verified: std::sync::OnceLock<usize>,
    pub(super) verified: Notify,
}

pub(super) struct FirstJoinRefusalProbe {
    pub(super) cut: FirstJoinRefusalCut,
    pub(super) reached: Notify,
}

#[derive(Clone, Copy)]
pub(super) enum FirstJoinRefusalCut {
    BeforeFence,
    Reserved,
    LaterReserved,
    Staged { archive_covered: bool },
    Selected,
}

pub(super) struct FounderStartupProbe {
    pub(super) before: Arc<AdmissionBarrier>,
    pub(super) join_busy: Notify,
    pub(super) governing_busy: Notify,
    pub(super) join_ready: Notify,
}

pub(super) struct FounderJoinCaptureProbe {
    pub(super) before: Arc<AdmissionBarrier>,
    pub(super) busy: Notify,
    pub(super) before_app: bool,
}

pub(super) struct FounderJoinContinuationProbe {
    pub(super) before_reply: Arc<BlockingIoBarrier>,
    pub(super) first_reply: StdMutex<Option<blake3::Hash>>,
    pub(super) joined_same_turn: AtomicBool,
    pub(super) before_cover: bool,
}

impl FounderJoinContinuationProbe {
    pub(super) fn wait_for_first_request(&self, cancellation: &RequestCancellation) {
        self.before_reply.wait_once();
        let mut original = cancellation.clone();
        tokio::runtime::Handle::current().block_on(async {
            timeout(Duration::from_secs(5), original.cancelled())
                .await
                .expect("the original lower responder retires");
        });
    }
}

#[derive(Default)]
pub(super) struct FounderJoinRecoveryProbe {
    pub(super) replies: StdMutex<Vec<blake3::Hash>>,
}

impl FounderJoinRecoveryProbe {
    pub(super) fn observe(&self, delivery: &[u8], cancellation: &RequestCancellation) {
        let attempt = {
            let mut replies = self.replies.lock().unwrap();
            replies.push(blake3::hash(delivery));
            replies.len()
        };
        if attempt <= 2 {
            // Wait for the real lower request to expire after the original
            // Welcome is selected. The final attempt gets the same bytes.
            let mut cancellation = cancellation.clone();
            tokio::runtime::Handle::current().block_on(async {
                timeout(Duration::from_secs(15), cancellation.cancelled())
                    .await
                    .expect("the lower Join request times out");
            });
        }
    }
}

pub(super) struct FounderGoverningReplyProbe {
    pub(super) peer: catcoms_rt::PeerId,
    pub(super) hold: Arc<AdmissionBarrier>,
    pub(super) batch: Option<FounderGoverningBatchProbe>,
    pub(super) requests: std::sync::atomic::AtomicUsize,
}

pub(super) struct FounderGoverningBatchProbe {
    pub(super) expected: usize,
    pub(super) queued: Notify,
    pub(super) continued: Notify,
    pub(super) admitted: Arc<AdmissionBarrier>,
}

pub(super) struct PublicationTurnProbe {
    pub(super) before: Arc<AdmissionBarrier>,
    pub(super) queued: Notify,
    pub(super) woke_from_idle: AtomicBool,
}

fn existing_backend(invoke: tauri::ipc::Invoke<MockRuntime>) -> bool {
    invoke.resolver.reject("existing backend");
    true
}

fn app(
    path: PathBuf,
    edge: Option<Arc<AdmissionBarrier>>,
    enabled: bool,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
) {
    app_with_dial_scheduler(path, edge, enabled, None)
}

fn app_with_dial_scheduler(
    path: PathBuf,
    edge: Option<Arc<AdmissionBarrier>>,
    enabled: bool,
    dial_scheduler: Option<catcoms_discovery::EndpointDialScheduler>,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
) {
    app_with_policy(path, edge, Some(enabled), dial_scheduler)
}

fn app_with_policy(
    path: PathBuf,
    edge: Option<Arc<AdmissionBarrier>>,
    scheduled_policy: Option<bool>,
    dial_scheduler: Option<catcoms_discovery::EndpointDialScheduler>,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
) {
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let mut state = scheduled_policy.map_or_else(initial_state, initial_state_selected);
    if let Some(dial_scheduler) = dial_scheduler {
        state.endpoint_dials = dial_scheduler;
    }
    state.native_text.directory = Some(path);
    state.native_text.final_edge = edge;
    let queue: Queue = Arc::new(StdMutex::new(Vec::new()));
    let capture = queue.clone();
    let handler: Box<dyn Fn(tauri::ipc::Invoke<MockRuntime>) -> bool + Send + Sync> =
        if let Some(enabled) = scheduled_policy {
            Box::new(router(existing_backend, enabled, move |task| {
                capture.lock().unwrap().push(task)
            }))
        } else {
            // Use the same state and command selection as the packaged preview.
            Box::new(with_commands(existing_backend))
        };
    let app = tauri::test::mock_builder()
        .manage(state)
        .invoke_handler(handler)
        .build(context)
        .unwrap();
    let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, main, queue)
}

fn request(
    window: &tauri::WebviewWindow<MockRuntime>,
    generation: &str,
    secret: &str,
) -> tauri::webview::InvokeRequest {
    tauri::webview::InvokeRequest {
        cmd: "unlock".into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: window.url().unwrap(),
        body: InvokeBody::Json(
            serde_json::json!({ "passphrase": secret, "expectedUiGeneration": generation, "trace": null }),
        ),
        headers: Default::default(),
        invoke_key: tauri::test::INVOKE_KEY.into(),
    }
}
fn invoke(window: &tauri::WebviewWindow<MockRuntime>, generation: &str, secret: &str) -> Reply {
    let (tx, rx) = oneshot::channel();
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request(window, generation, secret),
        Box::new(move |_, _, result, _, _| {
            let _ = tx.send(result);
        }),
    );
    rx
}
#[track_caller]
fn run(queue: &Queue) -> Task {
    queue
        .lock()
        .unwrap()
        .pop()
        .expect("actual router scheduled one task")
}
fn success(reply: tauri::ipc::InvokeResponse) {
    let body = match reply {
        tauri::ipc::InvokeResponse::Ok(body) => body,
        tauri::ipc::InvokeResponse::Err(error) => panic!("actual unlock refused: {}", error.0),
    };
    let restored = body.deserialize::<serde_json::Value>().unwrap();
    assert_eq!(restored["backend"], "text-v2");
    assert!(
        restored["servers"].is_array(),
        "native session has its own closed envelope, including zero rows"
    );
}
fn refused(reply: tauri::ipc::InvokeResponse) {
    assert!(matches!(reply, tauri::ipc::InvokeResponse::Err(_)));
}

fn found_request(window: &tauri::WebviewWindow<MockRuntime>, id: u8, name: &str) -> Reply {
    let mut request = request(window, "1", SECRET);
    request.cmd = "found_server".into();
    request.body = InvokeBody::Json(serde_json::json!({
        "requestId":hex::encode([id;32]), "displayName":"Founder", "serverName":name,
        "advertise":"", "relay":"", "rendezvous":"", "isDm":false,
    }));
    let (tx, rx) = oneshot::channel();
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, result, _, _| {
            let _ = tx.send(result);
        }),
    );
    rx
}

#[track_caller]
fn found_value(reply: tauri::ipc::InvokeResponse) -> serde_json::Value {
    match reply {
        tauri::ipc::InvokeResponse::Ok(body) => body.deserialize().unwrap(),
        tauri::ipc::InvokeResponse::Err(error) => panic!("native founding refused: {error:?}"),
    }
}

async fn hold_vault_metadata(
    state: &AppState,
) -> catcoms_app::store::NativeTextVaultAuthentication {
    timeout(Duration::from_secs(2), async {
        loop {
            let preparation = {
                let store = state.store.lock().await;
                let vault = store.as_ref().unwrap().as_text_v2().unwrap();
                vault.prepare_native_authentication(state.native_text.ui_budget.prepare().unwrap())
            };
            if !preparation.is_capture_busy_cached() {
                break preparation;
            }
            drop(preparation);
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the original vault's metadata slot became available")
}

fn resume_request(window: &tauri::WebviewWindow<MockRuntime>) -> Reply {
    resume_request_with_reply(window, false)
}
fn resume_request_with_reply(
    window: &tauri::WebviewWindow<MockRuntime>,
    panic_on_reply: bool,
) -> Reply {
    let mut request = request(window, "1", SECRET);
    request.cmd = "resume_session".into();
    request.body = InvokeBody::Json(serde_json::json!({}));
    let (tx, rx) = oneshot::channel();
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, result, _, _| {
            if panic_on_reply {
                panic!("actual listing resolver unwind");
            }
            let _ = tx.send(result);
        }),
    );
    rx
}

async fn listing_warning_seen(
    app: &tauri::App<MockRuntime>,
    main: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
) {
    let bad = snapshot_request(main, Some(r#"{"version":999}"#));
    run(queue).await;
    assert!(snapshot_result(bad.await.unwrap())["continuity_error"].is_string());
    let generation = app
        .state::<AppState>()
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let warning = invoke(main, &generation, SECRET);
    run(queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = warning.await.unwrap() else {
        panic!("expected actual screen-state warning")
    };
    assert!(error.0.as_str().unwrap().contains("Unlock again"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_busy_reply_cannot_consume_the_actual_authenticated_acknowledgement() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    listing_warning_seen(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let held = [
        state
            .native_text
            .listing
            .prepare(&state.native_text.ui_budget)
            .unwrap(),
        state
            .native_text
            .listing
            .prepare(&state.native_text.ui_budget)
            .unwrap(),
    ];
    let generation = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let busy = invoke(&main, &generation, SECRET);
    run(&queue).await;
    refused(busy.await.unwrap());
    assert!(
        state
            .native_text
            .ui_state
            .snapshots
            .close_decision(None)
            .notice
            .is_some(),
        "a rejected listing must retain the acknowledgement"
    );
    drop(held);
    let admitted = invoke(&main, &generation, SECRET);
    run(&queue).await;
    success(admitted.await.unwrap());
    assert!(
        state
            .native_text
            .ui_state
            .snapshots
            .close_decision(None)
            .notice
            .is_none(),
        "only genuine successful restoration consumes it"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_actual_resolver_unwind_and_lost_results_drop_outside_guards_with_original_payment(
) {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let watch = Arc::new(listing::DropWatch {
        commit: state.ui_session_commit.clone(),
        store: state.store.clone(),
        table: state.servers.clone(),
        observed: std::sync::atomic::AtomicUsize::new(0),
        outside: AtomicBool::new(true),
    });
    *state.native_text.listing_drop_watch.lock().unwrap() = Some(watch.clone());
    for _ in 0..3 {
        let reply = resume_request_with_reply(&main, true);
        let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
        assert!(task.await.unwrap_err().is_panic());
        assert!(reply.await.is_err());
    }
    for _ in 0..3 {
        drop(resume_request(&main));
        run(&queue).await;
    }
    let reply = resume_request(&main);
    run(&queue).await;
    assert_eq!(found_value(reply.await.unwrap())["backend"], "text-v2");
    assert_eq!(watch.observed.load(Ordering::SeqCst), 7);
    assert!(watch.outside.load(Ordering::SeqCst));
    *state.native_text.listing_drop_watch.lock().unwrap() = None;
    let one = state
        .native_text
        .listing
        .prepare(&state.native_text.ui_budget)
        .unwrap();
    let two = state
        .native_text
        .listing
        .prepare(&state.native_text.ui_budget)
        .unwrap();
    drop((one, two));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_empty_unlock_and_each_native_role_resumes_with_exact_context() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    let locked = resume_request(&main);
    assert_eq!(found_value(locked.await.unwrap()), serde_json::Value::Null);
    assert!(queue.lock().unwrap().is_empty());
    let unlocked = invoke(&main, "1", SECRET);
    run(&queue).await;
    let empty = found_value(unlocked.await.unwrap());
    assert_eq!(empty, serde_json::json!({"backend":"text-v2","servers":[]}));
    let first = found_request(&main, 1, "First");
    run(&queue).await;
    let first = found_value(first.await.unwrap());
    let (member, member_window, member_queue) = self::app(root.path().join("member"), None, true);
    unlock_current(&member, &member_window, &member_queue).await;
    let join_args = native_join_fixture_args(&main, &queue, &first).await;
    let joined = timeout(
        Duration::from_secs(45),
        command_value_after_busy(
            &member_window,
            &member_queue,
            "join_server",
            JOIN_BUSY,
            join_args,
        ),
    )
    .await
    .expect("the member row joins through the original founder connection");
    assert_eq!(joined["channel"], first["channel"]);
    assert_ne!(joined["context"], first["context"]);
    let mut wrong_context = joined.clone();
    wrong_context["context"] = first["context"].clone();
    let result = command_after_busy(
        &member_window,
        &member_queue,
        "send_message",
        sending::BUSY,
        native_send_args(&wrong_context, 9, "Member message"),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = result else {
        panic!("the founder context authorized the guest's send");
    };
    assert_eq!(
        error.0.as_str(),
        Some("The chat session changed. Retry with the same message.")
    );
    assert!(member_queue.lock().unwrap().is_empty());
    let saved = command_value_after_busy(
        &member_window,
        &member_queue,
        "send_message",
        sending::BUSY,
        native_send_args(&joined, 9, "Member message"),
    )
    .await;
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "0");
    for (app, window, queue, created, display_name) in [
        (&app, &main, &queue, &first, "Founder"),
        (&member, &member_window, &member_queue, &joined, "Member"),
    ] {
        let resumed = resume_request(window);
        run(queue).await;
        let resumed = found_value(resumed.await.unwrap());
        assert_eq!(resumed["backend"], "text-v2");
        let [row] = resumed["servers"].as_array().unwrap().as_slice() else {
            panic!("expected the one supported native row for this vault");
        };
        assert_eq!(row["server"], created["server"]);
        assert_eq!(row["context"], created["context"]);
        assert_eq!(row["channel"], created["channel"]);
        assert_eq!(row["display_name"], display_name);
        let state = app.state::<AppState>();
        lock_session_outcome_inner(&state, None).await;
        assert_eq!(
            found_value(resume_request(window).await.unwrap()),
            serde_json::Value::Null
        );
        let generation = state
            .ui_session_generation
            .load(Ordering::SeqCst)
            .to_string();
        let reauthenticated = invoke(window, &generation, SECRET);
        run(queue).await;
        assert_eq!(found_value(reauthenticated.await.unwrap()), resumed);
        let _close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
    }
}

async fn native_join_fixture_args(
    founder: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    created: &serde_json::Value,
) -> serde_json::Value {
    let code = command_value_after_busy(
        founder,
        queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        serde_json::json!({ "server": created["server"], "expectedContext": created["context"] }),
    )
    .await;
    serde_json::json!({"inviteHex":code,"approvedHost":"127.0.0.1","displayName":"Member",
        "serverName":"Other server","isDm":false,"allowSwitchboards":false})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_empty_snapshot_cannot_omit_a_later_genuine_row_or_adopt_a_new_generation() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.listing_reply_edge.lock().unwrap() = Some(edge.clone());
    let empty = resume_request(&main);
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let created = found_request(&main, 1, "Inserted");
    run(&queue).await;
    found_value(created.await.unwrap());
    edge.release.notify_one();
    task.await.unwrap();
    refused(empty.await.unwrap());
    *state.native_text.listing_reply_edge.lock().unwrap() = None;
    let old = resume_request(&main);
    lock_session_outcome_inner(&state, None).await;
    // Unlock is an independent authoring admission, not the listing slot. Poll
    // the newer unlock before the deliberately unpolled original resume.
    unlock_current(&app, &main, &queue).await;
    run(&queue).await;
    refused(old.await.unwrap());
    let valid = resume_request(&main);
    run(&queue).await;
    assert_eq!(
        found_value(valid.await.unwrap())["servers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_same_id_replacement_and_whole_close_with_held_output_refuse_stale_reply() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let created = found_request(&main, 1, "Original");
    run(&queue).await;
    let created = found_value(created.await.unwrap());
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.listing_reply_edge.lock().unwrap() = Some(edge.clone());
    let old = resume_request(&main);
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let replacement = replacement_table(&state, &created).await;
    let original = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, replacement)
    };
    edge.release.notify_one();
    task.await.unwrap();
    refused(old.await.unwrap());
    let replacement = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, original)
    };
    let edge = AdmissionBarrier::new();
    *state.native_text.listing_reply_edge.lock().unwrap() = Some(edge.clone());
    let old = resume_request(&main);
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let close = register_vault_close(&state).await.unwrap();
    timeout(
        Duration::from_secs(60),
        sources::close_server_rows(&state, &SystemClock),
    )
    .await
    .unwrap()
    .unwrap();
    catcoms_storage::acquire_vault_session(&path).unwrap();
    edge.release.notify_one();
    task.await.unwrap();
    refused(old.await.unwrap());
    drop((close, replacement));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_listing_unlock_keeps_its_actual_authentication_when_a_live_foreign_mount_replaces_it(
) {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("original"), None, true);
    let (foreign, other, other_queue) = self::app(root.path().join("foreign"), None, true);
    unlock_current(&app, &main, &queue).await;
    unlock_current(&foreign, &other, &other_queue).await;
    listing_warning_seen(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let foreign_state = foreign.state::<AppState>();
    let generation = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let edge = AdmissionBarrier::new();
    *state.native_text.reply_edge.lock().unwrap() = Some(edge.clone());
    let reply = invoke(&main, &generation, SECRET);
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let moved = foreign_state.store.lock().await.take().unwrap();
    let original = state.store.lock().await.replace(moved).unwrap();
    edge.release.notify_one();
    task.await.unwrap();
    refused(reply.await.unwrap());
    let moved = state.store.lock().await.replace(original).unwrap();
    *foreign_state.store.lock().await = Some(moved);
    assert!(
        state
            .native_text
            .ui_state
            .snapshots
            .close_decision(None)
            .notice
            .is_some(),
        "stale listing cannot consume its acknowledgement"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_reply_rechecks_actual_mount_even_when_original_is_still_live() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let (foreign_app, foreign_main, foreign_queue) =
        self::app(root.path().join("foreign"), None, true);
    unlock_current(&foreign_app, &foreign_main, &foreign_queue).await;
    let foreign_state = foreign_app.state::<AppState>();
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let reply = found_request(&main, 1, "Original");
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let foreign = foreign_state.store.lock().await.take().unwrap();
    let original = state.store.lock().await.replace(foreign).unwrap();
    let target = state.native_text.ui_state.original_target().unwrap();
    assert!(target.is_for_original_vault(original.as_text_v2().unwrap()));
    assert_eq!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    edge.release.notify_one();
    task.await.unwrap();
    refused(reply.await.unwrap());
    let foreign = state.store.lock().await.replace(original).unwrap();
    *foreign_state.store.lock().await = Some(foreign);
    *state.native_text.text_reply_edge.lock().unwrap() = None;
    let retry = found_request(&main, 1, "Original");
    run(&queue).await;
    assert_eq!(found_value(retry.await.unwrap())["backend"], "text-v2");
    assert_eq!(state.servers.lock().await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_send_reply_rechecks_installed_row_without_relying_on_owner_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let account = keep_session::current(&state, generation).unwrap();
    let scope = state
        .servers
        .lock()
        .await
        .native(&found["server"].as_u64().unwrap())
        .unwrap()
        .scope(account)
        .unwrap();
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let reply = native_send_request(&main, &found, 3, "Saved original");
    let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let mut replacement = replacement_table(&state, &found).await;
    let original = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, replacement)
    };
    assert!(
        !scope.is_cancelled(),
        "parked owner deliberately remains live"
    );
    assert_eq!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    edge.release.notify_one();
    task.await.unwrap();
    refused(reply.await.unwrap());
    replacement = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, original)
    };
    *state.native_text.text_reply_edge.lock().unwrap() = None;
    let retry = native_send_request(&main, &found, 3, "Saved original");
    run(&queue).await;
    let saved = found_value(retry.await.unwrap());
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "0");
    drop(replacement); // outside guards, AFTER exact retry; closes its Source
}

/// A real nonempty table holding the SAME numeric ID/context but a different
/// native incarnation. Keep the original owner live so negative cancellation
/// cannot mask a missing positive identity check.
async fn replacement_table(
    state: &AppState,
    found: &serde_json::Value,
) -> server_table::ServerTable {
    let mut replacement = server_table::ServerTable::default();
    let credit = replacement.native_budget().prepare().unwrap();
    let mut candidate = {
        let table = state.servers.lock().await;
        let data = table
            .native(&found["server"].as_u64().unwrap())
            .unwrap()
            .data();
        Some(
            server_table::PreparedNativeRow::new(
                server_table::NativeRowSpec {
                    selection: data.selection.clone(),
                    instance: data.instance + 1,
                    target: data.target.clone(),
                    request: data.request,
                    name: &data.name,
                    display_name: &data.display_name,
                    is_dm: data.is_dm,
                    channel: data.channel,
                },
                credit,
            )
            .unwrap(),
        )
    };
    replacement.install_native(&mut candidate).unwrap();
    replacement
}

fn native_history_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    found: &serde_json::Value,
    start: &str,
    end: Option<&str>,
    limit: usize,
) -> Reply {
    native_history_request_with_reply(window, found, start, end, limit, false)
}

fn native_history_request_with_reply(
    window: &tauri::WebviewWindow<MockRuntime>,
    found: &serde_json::Value,
    start: &str,
    end: Option<&str>,
    limit: usize,
    panic_on_reply: bool,
) -> Reply {
    let mut request = request(window, "1", SECRET);
    request.cmd = "get_message_page".into();
    request.body = InvokeBody::Json(
        serde_json::json!({"server":found["server"],"channel":found["channel"],"expectedContext":found["context"],"start":start,"endExclusive":end,"limit":limit}),
    );
    let (tx, rx) = oneshot::channel();
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, result, _, _| {
            if panic_on_reply {
                panic!("actual history resolver unwind");
            }
            let _ = tx.send(result);
        }),
    );
    rx
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_history_reads_actual_saved_originals_and_keeps_first_end_across_new_saves() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "History");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    // Founder background work can briefly refuse admission. Drive the actual
    // router and retry only Busy with the identical request.
    let read = |mut args: serde_json::Value| {
        args["server"] = found["server"].clone();
        args["channel"] = found["channel"].clone();
        args["expectedContext"] = found["context"].clone();
        command_value_after_busy(&main, &queue, "get_message_page", history::BUSY, args)
    };
    let range = |start, end, limit| {
        read(serde_json::json!({"start":start,"endExclusive":end,"limit":limit}))
    };
    let send = |token, text| {
        command_value_after_busy(
            &main,
            &queue,
            "send_message",
            sending::BUSY,
            native_send_args(&found, token, text),
        )
    };
    let empty = range("0", None::<&str>, 8).await;
    assert_eq!(empty["scope"], "own-saved-originals");
    assert_eq!(empty["next"], "0");
    assert_eq!(empty["end_exclusive"], "0");
    let mut originals = Vec::new();
    for (token, text) in [(4, "First original"), (5, "Second original")] {
        let saved = send(token, text).await;
        originals.push(saved["message_id"].clone());
    }
    let latest = read(serde_json::json!({"latest":true,"limit":1})).await;
    assert_eq!(latest["next"], "2");
    assert_eq!(latest["end_exclusive"], "2");
    assert_eq!(latest["items"].as_array().unwrap().len(), 1);
    assert_eq!(latest["items"][0]["action"], originals[1]);
    let first = range("0", None, 1).await;
    assert_eq!(first["backend"], "text-v2");
    assert_eq!(first["next"], "1");
    assert_eq!(first["end_exclusive"], "2");
    assert_eq!(first["items"][0]["action"], originals[0]);
    assert_eq!(first["items"][0]["status"], "pending");
    assert_eq!(first["items"][0]["channel"], found["channel"]);
    assert_eq!(first["items"][0]["body"]["text"], "First original");
    let late = send(6, "Later original").await;
    assert_eq!(late["ordinal"], "2");
    let second = range("1", Some("2"), 1).await;
    assert_eq!(second["next"], "2");
    assert_eq!(second["end_exclusive"], "2");
    assert_eq!(second["items"][0]["action"], originals[1]);
    let terminal = range("2", Some("2"), 8).await;
    assert!(terminal["items"].as_array().unwrap().is_empty());
    let current = range("0", None, 8).await;
    assert_eq!(current["items"].as_array().unwrap().len(), 3);
}

/// The desktop serializes its own reader and writer. Exercise the stronger
/// case at the router where another caller can contend for the same vault.
/// Keep elapsed time diagnostic only. A slow machine must see the same
/// selected revision and exactly one saved Create after any Busy retries.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_history_send_during_a_populated_revision_scan() {
    let root = tempfile::tempdir().unwrap();
    let (app, window, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &window, &queue).await;
    let found = found_request(&window, 42, "History contention");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    for token in 1..=18 {
        let saved = command_value_after_busy(
            &window,
            &queue,
            "send_message",
            sending::BUSY,
            native_send_args(&found, token, "Earlier message"),
        )
        .await;
        assert_eq!(saved["ordinal"], (token - 1).to_string());
    }
    let page = |start: &str| {
        command_value_after_busy(
            &window,
            &queue,
            "get_message_page",
            history::BUSY,
            serde_json::json!({
                "server":found["server"], "channel":found["channel"],
                "expectedContext":found["context"], "start":start, "limit":8,
            }),
        )
    };
    let first = page("0").await;
    let target = &first["items"][0]["action"];
    let selection = serde_json::json!({
        "server":found["server"], "channel":found["channel"],
        "expectedContext":found["context"], "ownAction":target, "presentation":"confirmed-copies",
    });
    let mut read_busy = 0;
    let mut scans = 0;
    // Seventeen later ordinals require multiple eight-entry scan turns.
    // Admit the competing send only after seeing a partial result.
    let mut scan = async || {
        scans += 1;
        found_value(
            command_after_busy_at(
                &window,
                &queue,
                "get_message_page",
                history::BUSY,
                selection.clone(),
                CommandCompletion::Counted(&mut read_busy),
            )
            .await,
        )
    };
    let partial = scan().await;
    assert_eq!(partial["scanning"], true);
    assert!(partial["item"].is_null());
    // Pause after the second reader owns the real vault and admission permit.
    // Starting two futures together would also pass on a serialized schedule.
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.history_capture_edge.lock().unwrap() = Some(edge.clone());
    let args = native_send_args(&found, 19, "During selection");
    let contend = async {
        timeout(Duration::from_secs(60), edge.arrived.notified())
            .await
            .expect("second scan reached native capture");
        assert_eq!(state.native_text.inflight.available_permits(), 0);
        let start = SystemClock.monotonic_ms();
        let attempted = invite_command(&window, "send_message", args.clone());
        assert!(queue.lock().unwrap().is_empty(), "a second worker escaped");
        let tauri::ipc::InvokeResponse::Err(error) = attempted.await.unwrap() else {
            panic!("a competing send must yield to the active reader");
        };
        assert_eq!(error.0.as_str(), Some(sending::BUSY));
        edge.release.notify_one();
        start
    };
    let (mut selected, start) = tokio::join!(scan(), contend);
    *state.native_text.history_capture_edge.lock().unwrap() = None;
    let mut send_busy = 1; // the forced refusal above
    let saved = found_value(
        command_after_busy_at(
            &window,
            &queue,
            "send_message",
            sending::BUSY,
            args,
            CommandCompletion::Counted(&mut send_busy),
        )
        .await,
    );
    let elapsed = SystemClock.monotonic_ms().saturating_sub(start);
    for _ in 2..16 {
        if selected["scanning"] == false {
            break;
        }
        assert!(selected["item"].is_null());
        selected = scan().await;
    }
    assert_eq!(selected["scanning"], false);
    assert_eq!(&selected["item"]["revision"], target);
    assert_eq!(selected["item"]["text"], "Earlier message");
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "18");
    let tail = page("18").await;
    assert_eq!(tail["end_exclusive"], "19");
    assert_eq!(tail["items"][0]["action"], saved["message_id"]);
    eprintln!("history contention: scans={scans} read_busy={read_busy} send_busy={send_busy} send_ms={elapsed}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_history_unrun_admission_is_bounded_and_stale_context_never_selects_another_row(
) {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "History");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    for _ in 0..3 {
        let pending = native_history_request(&main, &found, "0", None, 8);
        let overflow = native_history_request(&main, &found, "0", None, 8);
        refused(overflow.await.unwrap());
        assert_eq!(queue.lock().unwrap().len(), 1);
        queue.lock().unwrap().clear();
        assert!(pending.await.is_err());
    }
    for (start, end, limit) in [("01", None, 8), ("0", None, 9), ("2", Some("1"), 1)] {
        refused(
            native_history_request(&main, &found, start, end, limit)
                .await
                .unwrap(),
        );
        assert!(queue.lock().unwrap().is_empty());
    }
    let mut foreign = found.clone();
    foreign["context"] = serde_json::json!(hex::encode([9; 32]));
    refused(
        native_history_request(&main, &foreign, "0", None, 8)
            .await
            .unwrap(),
    );
    let valid = native_history_request(&main, &found, "0", None, 8);
    run(&queue).await;
    assert_eq!(found_value(valid.await.unwrap())["next"], "0");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_history_real_resolver_unwind_and_lost_observers_release_original_work_and_credits(
) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let workers = AdmissionBarrier::new();
    *state.native_text.founder_workers_edge.lock().unwrap() = Some(workers.clone());
    let found = found_request(&main, 1, "History");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    // The drop probe checks the shared mutexes. Park the founder's unrelated
    // connected workers so their independent traffic cannot trip that probe.
    timeout(Duration::from_secs(5), workers.arrived.notified())
        .await
        .expect("the original founder workers are parked before taking the shared guards");
    let saved = native_send_request(&main, &found, 4, "Original");
    run(&queue).await;
    found_value(saved.await.unwrap());
    let watch = Arc::new(history::DropWatch {
        commit: state.ui_session_commit.clone(),
        store: state.store.clone(),
        table: state.servers.clone(),
        observed: std::sync::atomic::AtomicUsize::new(0),
        outside: AtomicBool::new(true),
    });
    *state.native_text.history_drop_watch.lock().unwrap() = Some(watch.clone());
    // Three actual callback unwinds exceed the two-credit policy if any paid
    // output survives its task. No mocked Root result or fake save is used.
    for _ in 0..3 {
        let reply = native_history_request_with_reply(&main, &found, "0", None, 8, true);
        let task = tokio::spawn(queue.lock().unwrap().pop().unwrap());
        assert!(task.await.unwrap_err().is_panic());
        assert!(reply.await.is_err());
        assert!(state.ui_session_commit.try_lock().is_ok());
        assert!(state.store.try_lock().is_ok());
        assert!(state.servers.try_lock().is_ok());
    }
    for _ in 0..3 {
        drop(native_history_request(&main, &found, "0", None, 8));
        run(&queue).await;
    }
    let reply = native_history_request(&main, &found, "0", None, 8);
    run(&queue).await;
    assert_eq!(
        found_value(reply.await.unwrap())["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(watch.observed.load(Ordering::SeqCst), 7);
    assert!(
        watch.outside.load(Ordering::SeqCst),
        "actual page/body dropped outside all native guards while original credit remained live"
    );
    *state.native_text.history_drop_watch.lock().unwrap() = None;
    let close = register_vault_close(&state).await.unwrap();
    workers.release.notify_one();
    timeout(
        Duration::from_secs(60),
        sources::close_server_rows(&state, &SystemClock),
    )
    .await
    .unwrap()
    .unwrap();
    catcoms_storage::acquire_vault_session(&path).unwrap();
    drop(close);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_critical4_real_sealed_roundtrip_and_lock_preserve_exact_retry_data() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let token = "01".repeat(32);
    // Deliberately not an actual row's context: this journal stores caller DATA
    // and cannot grant signing authority. The native send factory remains the
    // independent original-object/generation enforcement boundary.
    let json=serde_json::json!({"version":4,"drafts":{},"readMarks":{},"nativeTextIntents":{token.clone():{"kind":"create","token":token,"server":7,"channel":"9","expectedContext":"02".repeat(32),"text":"exact original\n🐈"}}}).to_string();
    let saved = ui_request(&main, "save_ui_state", Some(&json));
    run(&queue).await;
    assert!(matches!(
        saved.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    assert_eq!(read_ui(&main, &queue).await, json);
    let state = app.state::<AppState>();
    let outcome = lock_session_outcome_inner(&state, Some(json.clone())).await;
    assert!(outcome.continuity_error.is_none());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, json);
    let ciphertext = std::fs::read(path.join("ui-state.bin")).unwrap();
    for malformed in [
        serde_json::json!({"version":5,"drafts":{},"readMarks":{}}),
        serde_json::json!({"version":4,"drafts":{},"readMarks":{},"nativeTextIntents":{token.clone():{"kind":"future","token":token}}}),
        serde_json::json!({"version":3,"drafts":{},"readMarks":{},"nativeTextIntents":{}}),
    ] {
        let malformed = malformed.to_string();
        let refused_write = ui_request(&main, "save_ui_state", Some(&malformed));
        if !queue.lock().unwrap().is_empty() {
            run(&queue).await;
        }
        refused(refused_write.await.unwrap());
        assert_eq!(
            std::fs::read(path.join("ui-state.bin")).unwrap(),
            ciphertext
        );
        assert_eq!(read_ui(&main, &queue).await, json);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_history_reply_rechecks_same_id_incarnation_and_does_not_hold_source_across_lock(
) {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "History");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    // Startup may own the table before dispatch. Retry only synchronous
    // Busy on this generation. Never retry a worker past its reply fence.
    let (saved, write) = unpolled_request(
        &main,
        &queue,
        "send_message",
        &native_send_args(&found, 4, "Original"),
        sending::BUSY,
    )
    .await;
    write.await;
    assert_eq!(
        found_value(saved.await.unwrap())["disposition"],
        "saved-local"
    );
    let page = serde_json::json!({
        "server": found["server"], "channel": found["channel"],
        "expectedContext": found["context"], "start": "0", "endExclusive": null, "limit": 8,
    });
    let read = || unpolled_request(&main, &queue, "get_message_page", &page, history::BUSY);
    let require_stale = |response| {
        let tauri::ipc::InvokeResponse::Err(error) = response else {
            panic!("the retired history page escaped");
        };
        assert_eq!(error.0.as_str(), Some(history::STALE));
    };
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let (reply, task) = read().await;
    let task = tokio::spawn(task);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let replacement = replacement_table(&state, &found).await;
    let original = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, replacement)
    };
    edge.release.notify_one();
    task.await.unwrap();
    require_stale(reply.await.unwrap());
    let replacement = {
        let mut table = state.servers.lock().await;
        std::mem::replace(&mut *table, original)
    };
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let (reply, task) = read().await;
    let task = tokio::spawn(task);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    timeout(
        Duration::from_secs(60),
        lock_session_outcome_inner(&state, None),
    )
    .await
    .unwrap();
    edge.release.notify_one();
    task.await.unwrap();
    require_stale(reply.await.unwrap());
    *state.native_text.text_reply_edge.lock().unwrap() = None;
    unlock_current(&app, &main, &queue).await;
    let (retry, task) = read().await;
    task.await;
    assert_eq!(
        found_value(retry.await.unwrap())["items"][0]["body"]["text"],
        "Original"
    );
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let (reply, task) = read().await;
    let task = tokio::spawn(task);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let close = register_vault_close(&state).await.unwrap();
    timeout(
        Duration::from_secs(60),
        sources::close_server_rows(&state, &SystemClock),
    )
    .await
    .unwrap()
    .unwrap();
    // Unlike UI lock, whole close drains actual Root/Source/SDK/Physical work.
    // The still-paid page must not retain any of those execution owners.
    catcoms_storage::acquire_vault_session(root.path().join("vault")).unwrap();
    edge.release.notify_one();
    task.await.unwrap();
    require_stale(reply.await.unwrap());
    drop(close);
    drop(replacement);
}

fn native_send_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    found: &serde_json::Value,
    token: u8,
    text: &str,
) -> Reply {
    let mut request = request(window, "1", SECRET);
    request.cmd = "send_message".into();
    request.body = InvokeBody::Json(native_send_args(found, token, text));
    let (tx, rx) = oneshot::channel();
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, result, _, _| {
            let _ = tx.send(result);
        }),
    );
    rx
}

fn native_send_args(found: &serde_json::Value, token: u8, text: &str) -> serde_json::Value {
    serde_json::json!({
        "server": found["server"],
        "channel": found["channel"],
        "expectedContext": found["context"],
        "retryToken": hex::encode([token; 32]),
        "text": text,
        "replyTo": null,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_mutations_preserve_exact_originals_and_the_observed_revision() {
    let directory = tempfile::tempdir().unwrap();
    let (app, window, queue) = app(directory.path().join("vault"), None, true);
    unlock_current(&app, &window, &queue).await;
    let found = found_request(&window, 1, "Native revisions");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let create = command_value_after_busy(
        &window,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(&found, 31, "original text"),
    )
    .await;
    let target = &create["message_id"];
    let view = |action: &serde_json::Value| {
        serde_json::json!({
            "server":found["server"], "channel":found["channel"], "expectedContext":found["context"],
            "ownAction":action,
        })
    };
    let read_view =
        |input| command_value_after_busy(&window, &queue, "get_message_page", history::BUSY, input);
    let original = read_view(view(target)).await;
    assert_eq!(original["scope"], "own-message-revision");
    assert_eq!(original["item"]["text"], "original text");
    assert_eq!(&original["item"]["revision"], target);
    // Publication can briefly own the same source before an edit is even
    // scheduled. Retry only the documented Busy response with its original
    // token, and require a substantive rejection for each invalid revision.
    let reject_mutation = |reply| match reply {
        tauri::ipc::InvokeResponse::Err(error) => assert_ne!(error.0.as_str(), Some(sending::BUSY)),
        _ => panic!("unexpected mutation success"),
    };
    let mutate = |command: &'static str,
                  token: u8,
                  message: &serde_json::Value,
                  revision: &serde_json::Value,
                  text: Option<&str>| {
        let mut body = serde_json::json!({
            "server":found["server"], "channel":found["channel"], "expectedContext":found["context"],
            "retryToken":hex::encode([token;32]), "messageId":message, "expectedRevision":revision,
        });
        if let Some(text) = text {
            body["text"] = text.into();
        }
        command_after_busy(&window, &queue, command, sending::BUSY, body)
    };
    let first = mutate("edit_message", 32, target, target, Some("first edit"));
    let first = found_value(first.await);
    assert_eq!(first["disposition"], "saved-local");
    assert_ne!(first["message_id"], *target);
    let unrelated = command_value_after_busy(
        &window,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(&found, 33, "unrelated message"),
    )
    .await;
    let invalid = mutate(
        "edit_message",
        34,
        target,
        &unrelated["message_id"],
        Some("second edit"),
    );
    reject_mutation(invalid.await);
    let second = mutate(
        "edit_message",
        34,
        target,
        &first["message_id"],
        Some("second edit"),
    );
    let second = found_value(second.await);
    assert_eq!(second["disposition"], "saved-local");
    let state = app.state::<AppState>();
    let table = state.servers.lock().await;
    // Background publication can occupy the table between Save and Read.
    // The synchronous router then reports Busy before scheduling a task.
    let mut read = invite_command(&window, "get_message_page", view(target));
    assert!(queue.lock().unwrap().is_empty());
    assert!(matches!(
        read.try_recv().expect("the synchronous router returned Busy"),
        tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(history::BUSY)
    ));
    drop(table);
    let read = read_view(view(target)).await;
    assert_eq!(&read["action"], target);
    assert_eq!(read["item"]["revision"], second["message_id"]);
    assert_eq!(read["item"]["text"], "second edit");
    let indirect = read_view(view(&second["message_id"])).await;
    assert!(indirect["item"].is_null());
    let crossed = invite_command(
        &window,
        "get_message_page",
        serde_json::json!({
            "server":found["server"], "channel":found["channel"], "expectedContext":found["context"],
            "ownAction":target, "receivedAction":target,
        }),
    );
    refused(crossed.await.unwrap());
    let retry = mutate(
        "edit_message",
        34,
        target,
        &first["message_id"],
        Some("second edit"),
    );
    assert_eq!(found_value(retry.await), second);
    let stale = mutate("edit_message", 34, target, target, Some("second edit"));
    reject_mutation(stale.await);
    let stale = mutate("delete_message", 35, target, &first["message_id"], None);
    reject_mutation(stale.await);
    let removed = mutate("delete_message", 35, target, &second["message_id"], None);
    let removed = found_value(removed.await);
    assert_eq!(removed["disposition"], "saved-local");
    let read = read_view(view(target)).await;
    assert_eq!(read["scanning"], false);
    assert!(read["item"].is_null());
    let after_delete = mutate(
        "edit_message",
        36,
        target,
        &removed["message_id"],
        Some("resurrected text"),
    );
    reject_mutation(after_delete.await);
    let retry = mutate("delete_message", 35, target, &second["message_id"], None);
    assert_eq!(found_value(retry.await), removed);
    let audit = read_view(serde_json::json!({
        "server":found["server"], "channel":found["channel"], "expectedContext":found["context"],
        "start":"0", "endExclusive":null, "limit":8,
    }))
    .await;
    assert_eq!(audit["end_exclusive"], "5");
    assert_eq!(audit["items"][0]["body"]["text"], "original text");
    assert_eq!(audit["items"][3]["body"]["text"], "second edit");
    assert_eq!(audit["items"][4]["action"], removed["message_id"]);
    assert_eq!(
        audit["items"][4]["body"],
        serde_json::json!({"kind":"delete","create":target})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_refuses_second_birth_without_stranding_the_first_on_disk() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = self::app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let first = found_request(&main, 1, "Original founder");
    run(&queue).await;
    let first = found_value(first.await.unwrap());
    let id = first["server"].as_u64().unwrap();
    let index = path.join("chat-owner-v2/native-registry.bin");
    let index_bytes = std::fs::read(&index).unwrap();
    let original_network = path.join(format!("servers/{id}.native-net-v1"));
    let network_bytes = std::fs::read(&original_network).unwrap();
    let second_network = path.join(format!("servers/{}.native-net-v1", id + 1));

    let second = found_request(&main, 2, "Second founder");
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = second.await.unwrap() else {
        panic!("a second founder was created in the single-founder profile");
    };
    assert_eq!(
        error.0.as_str(),
        Some("You can create one Chat V2 server in this vault. A server already exists or its setup is in progress.")
    );
    assert_eq!(std::fs::read(&index).unwrap(), index_bytes);
    assert_eq!(std::fs::read(&original_network).unwrap(), network_bytes);
    assert!(!path.join("chat-owner-v2/native-registry.stage").exists());
    assert!(!second_network.exists());

    let retry = found_request(&main, 1, "Original founder");
    run(&queue).await;
    assert_eq!(found_value(retry.await.unwrap()), first);
    let state = app.state::<AppState>();
    assert_eq!(state.servers.lock().await.native_iter().count(), 1);
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
    drop((main, app));

    let (reopened, main, queue) = self::app(path.clone(), None, true);
    let generation = reopened
        .state::<AppState>()
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let unlocked = invoke(&main, &generation, SECRET);
    run(&queue).await;
    let restored = found_value(unlocked.await.unwrap());
    let restored = restored["servers"].as_array().unwrap();
    assert_eq!(restored.len(), 1);
    for key in ["server", "context", "channel", "is_dm"] {
        assert_eq!(restored[0][key], first[key]);
    }
    let targets: Vec<_> = std::fs::read_dir(path.join("chat-owner-v2"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|target| target.join("text.seed").is_file())
        .collect();
    let [target] = targets.as_slice() else {
        panic!("expected the original promoted founder target");
    };
    let fence = target.join("text.wal.stage.v1");
    let state = reopened.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state.native_text.send_io_edge.lock().unwrap() = Some(edge.clone());
    let text = "Still writable after reopen";
    let blocked = native_send_request(&main, &restored[0], 3, text);
    let blocked_work = tokio::spawn(run(&queue));
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .expect("the cold genesis write won native admission");
    assert!(state.ui_session_commit.try_lock().is_err());
    std::fs::File::create_new(&fence).unwrap();
    drop(release);
    blocked_work.await.unwrap();
    let tauri::ipc::InvokeResponse::Err(error) = blocked.await.unwrap() else {
        panic!("an entered Add must refuse even an already admitted genesis save");
    };
    assert_eq!(
        error.0.as_str(),
        Some("Chat changed before the message was saved. Retry with the same message.")
    );
    assert!(fence.is_file(), "the refusal preserved the entered Add");
    std::fs::remove_file(&fence).unwrap();
    *state.native_text.send_io_edge.lock().unwrap() = None;
    let history = native_history_request(&main, &restored[0], "0", None, 8);
    run(&queue).await;
    assert!(found_value(history.await.unwrap())["items"]
        .as_array()
        .unwrap()
        .is_empty());

    let send = native_send_args(&restored[0], 3, text);
    let receipt =
        command_value_after_busy(&main, &queue, "send_message", sending::BUSY, send.clone()).await;
    assert_eq!(receipt["disposition"], "saved-local");
    assert_eq!(receipt["ordinal"], "0");
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
    drop((main, reopened));

    // A new process-visible mount can recover this exact receipt before its
    // genesis signer is restored. A retry must not draw or sign another row.
    let (reopened, main, queue) = self::app(path, None, true);
    unlock_current(&reopened, &main, &queue).await;
    let retry = command_value_after_busy(&main, &queue, "send_message", sending::BUSY, send).await;
    assert_eq!(retry, receipt);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_router_preserves_original_row_when_another_group_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let first_reply = found_request(&main, 1, "First");
    run(&queue).await;
    let first = found_value(first_reply.await.unwrap());
    assert_eq!(first["backend"], "text-v2");
    let id = first["server"].as_u64().unwrap();
    let state = app.state::<AppState>();
    let (instance, selection) = {
        let table = state.servers.lock().await;
        assert_eq!(table.len(), 1);
        assert!(
            table.legacy(&id).is_none(),
            "no dummy actor backs native text"
        );
        let row = table.native(&id).unwrap().data();
        (row.instance, row.selection.clone())
    };
    let retry = found_request(&main, 1, "First");
    run(&queue).await;
    assert_eq!(found_value(retry.await.unwrap()), first);
    {
        let table = state.servers.lock().await;
        let row = table.native(&id).unwrap().data();
        assert_eq!(row.instance, instance);
        assert!(row.selection.same_original(&selection));
    }
    let conflict = found_request(&main, 1, "Changed");
    run(&queue).await;
    refused(conflict.await.unwrap());
    let occupied = hold_vault_metadata(&state).await;
    let busy = Arc::new(Notify::new());
    *state.native_text.found_setup_busy.lock().unwrap() = Some(busy.clone());
    let retry = found_request(&main, 1, "First");
    let retry_task = tokio::spawn(run(&queue));
    timeout(Duration::from_secs(5), busy.notified())
        .await
        .expect("the original Found retry reached the busy metadata slot");
    drop(occupied);
    retry_task.await.unwrap();
    assert_eq!(found_value(retry.await.unwrap()), first);
    *state.native_text.found_setup_busy.lock().unwrap() = None;
    let index = path.join("chat-owner-v2/native-registry.bin");
    let index_bytes = std::fs::read(&index).unwrap();
    let network = path.join(format!("servers/{id}.native-net-v1"));
    let network_bytes = std::fs::read(&network).unwrap();
    let (other, other_window, other_queue) = self::app(root.path().join("other"), None, true);
    unlock_current(&other, &other_window, &other_queue).await;
    let remote = found_request(&other_window, 1, "Other server");
    run(&other_queue).await;
    let remote = found_value(remote.await.unwrap());
    let invite = native_join_fixture_args(&other_window, &other_queue, &remote).await;
    let result = command_after_busy(&main, &queue, "join_server", JOIN_BUSY, invite).await;
    let tauri::ipc::InvokeResponse::Err(error) = result else {
        panic!("a Join landed alongside the original founder");
    };
    assert_eq!(error.0.as_str(), Some(joining::FOUNDER_EXISTS));
    assert_eq!(std::fs::read(&index).unwrap(), index_bytes);
    assert_eq!(std::fs::read(&network).unwrap(), network_bytes);
    assert!(!path
        .join("chat-critical-namespaces.joined-pending.bin")
        .exists());
    assert!(!path.join("chat-owner-v2/native-registry.stage").exists());
    {
        let state = other.state::<AppState>();
        let _close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
    }
    let occupied = hold_vault_metadata(&state).await;
    let post = native_send_request(&main, &first, 9, "First native message");
    let post_task = tokio::spawn(run(&queue));
    timeout(
        Duration::from_secs(5),
        state.native_text.send_preparation_busy.notified(),
    )
    .await
    .expect("native send retries the original metadata lookup");
    drop(occupied);
    post_task.await.unwrap();
    let post = found_value(post.await.unwrap());
    assert_eq!(post["disposition"], "saved-local");
    assert_eq!(post["ordinal"], "0");
    let retry = native_send_request(&main, &first, 9, "First native message");
    run(&queue).await;
    assert_eq!(found_value(retry.await.unwrap()), post);
    let changed = native_send_request(&main, &first, 9, "Changed text");
    run(&queue).await;
    refused(changed.await.unwrap());
    let exhausted = found_request(&main, 2, "Second founder");
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = exhausted.await.unwrap() else {
        panic!("a second founder was created alongside the original founder");
    };
    assert_eq!(
        error.0.as_str(),
        Some("You can create one Chat V2 server in this vault. A server already exists or its setup is in progress.")
    );
    assert_eq!(state.servers.lock().await.len(), 1);
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    assert!(state.store.lock().await.is_none());
    assert!(state.servers.lock().await.is_empty());
    // A retained paid selector cannot retain the SDK or actual Physical owner.
    catcoms_storage::acquire_vault_session(&path).unwrap();
    drop(close);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_connected_join_keeps_legacy_invitation_handlers_outside_native_mode() {
    for enabled in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("vault");
        let (_app, main, queue) = self::app(path.clone(), None, enabled);
        for command in [
            "join_server",
            "preview_invite",
            "get_invite",
            "mint_invite_fresh",
            "send_dm_invite",
        ] {
            let (send, reply) = oneshot::channel();
            let mut request = request(&main, "1", SECRET);
            request.cmd = command.into();
            request.body = InvokeBody::Json(serde_json::json!({}));
            let view: &tauri::Webview<MockRuntime> = main.as_ref();
            view.clone().on_message(
                request,
                Box::new(move |_, _, result, _, _| {
                    let _ = send.send(result);
                }),
            );
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("invitation IPC reached a worker");
            };
            let expected = if enabled
                && matches!(
                    command,
                    "join_server" | "preview_invite" | "mint_invite_fresh"
                ) {
                listing::STALE
            } else if enabled {
                "Invitations are unavailable in this Chat V2 checkpoint."
            } else {
                "existing backend"
            };
            assert_eq!(error.0, serde_json::json!(expected), "{command}");
            assert!(queue.lock().unwrap().is_empty());
        }
        assert!(!path.exists());
    }
}

fn preview_request(window: &tauri::WebviewWindow<MockRuntime>, hex: String) -> Reply {
    invite_command(
        window,
        "preview_invite",
        serde_json::json!({ "inviteHex": hex }),
    )
}

fn invite_command(
    window: &tauri::WebviewWindow<MockRuntime>,
    command: &str,
    body: serde_json::Value,
) -> Reply {
    let (send, reply) = oneshot::channel();
    let mut invocation = request(window, "1", SECRET);
    invocation.cmd = command.into();
    invocation.body = InvokeBody::Json(body);
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        invocation,
        Box::new(move |_, _, result, _, _| {
            let _ = send.send(result);
        }),
    );
    reply
}

async fn command_value_after_busy(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    command: &str,
    busy: &str,
    input: serde_json::Value,
) -> serde_json::Value {
    match command_after_busy(window, queue, command, busy, input).await {
        tauri::ipc::InvokeResponse::Ok(body) => body.deserialize().unwrap(),
        tauri::ipc::InvokeResponse::Err(error) => panic!("{command} refused: {error:?}"),
    }
}

fn workspace_unavailable(reply: tauri::ipc::InvokeResponse) {
    let tauri::ipc::InvokeResponse::Err(error) = reply else {
        panic!("a changed physical workspace must refuse the read");
    };
    assert_eq!(
        error.0.as_str(),
        Some(membership::refusal(
            catcoms_app::store::V2MemberSaveRefusal::Failed
        ))
    );
}

async fn command_after_busy(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    command: &str,
    busy: &str,
    input: serde_json::Value,
) -> tauri::ipc::InvokeResponse {
    command_after_busy_at(
        window,
        queue,
        command,
        busy,
        input,
        CommandCompletion::Worker,
    )
    .await
}

enum CommandCompletion<'a> {
    Worker,
    // Count only explicit IPC Busy retries. Successful partial selections
    // are separate scan turns, even when the vault is otherwise idle.
    Counted(&'a mut usize),
    Reply(&'a mut tokio::task::JoinSet<()>),
    // Preserve pre-cover retries, but return the very first IPC result
    // after the mint probe sees a journal-covered packet, including Busy.
    CoveredMint(&'a MembershipReplyProbe),
}

async fn command_after_busy_at(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    command: &str,
    busy: &str,
    input: serde_json::Value,
    mut completion: CommandCompletion<'_>,
) -> tauri::ipc::InvokeResponse {
    // A transient admission refusal can precede scheduling or come from the
    // worker. Every retry uses the same original request data.
    let retry_until = SystemClock.monotonic_ms().saturating_add(5_000);
    loop {
        let reply = invite_command(window, command, input.clone());
        let pending = queue.lock().unwrap().pop();
        if let Some(work) = pending {
            match &mut completion {
                CommandCompletion::Worker | CommandCompletion::Counted(_) => work.await,
                CommandCompletion::Reply(startups) => drop(startups.spawn(work)),
                CommandCompletion::CoveredMint(probe) => {
                    work.await;
                    if probe.body.lock().unwrap().is_some() {
                        return reply.await.unwrap();
                    }
                }
            }
        }
        match reply.await.unwrap() {
            tauri::ipc::InvokeResponse::Err(error)
                if error.0.as_str() == Some(busy) && SystemClock.monotonic_ms() < retry_until =>
            {
                if let CommandCompletion::Counted(count) = &mut completion {
                    **count += 1;
                }
                SystemClock.sleep(Duration::from_millis(25)).await;
            }
            result => return result,
        }
    }
}

// A connected worker may hold the table at router admission. Only retry a
// synchronous Busy with no scheduled work, and never across a generation.
// Return the very first admitted worker unpolled so the test can close the vault.
async fn unpolled_membership_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    command: &str,
    request: &serde_json::Value,
) -> (Reply, Task) {
    unpolled_request(window, queue, command, request, membership::BUSY).await
}

async fn unpolled_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    command: &str,
    request: &serde_json::Value,
    busy: &str,
) -> (Reply, Task) {
    let state = window.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    timeout(Duration::from_secs(5), async {
        loop {
            assert_eq!(
                state.ui_session_generation.load(Ordering::SeqCst),
                generation
            );
            assert!(queue.lock().unwrap().is_empty());
            let reply = invite_command(window, command, request.clone());
            let pending = queue.lock().unwrap().pop();
            if let Some(work) = pending {
                assert!(queue.lock().unwrap().is_empty());
                return (reply, work);
            }
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("{command} returned success before scheduling");
            };
            assert_eq!(error.0.as_str(), Some(busy));
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("capture the original unpolled {command} request"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn held_review_does_not_adopt_an_unlock_after_router_admission() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 17, "Review source");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let (old, task) = unpolled_membership_request(
        &main,
        &queue,
        "check_native_chat_removed_posts",
        &serde_json::json!({
            "server": found["server"], "expectedContext": found["context"],
            "expectedAdmission": "a1".repeat(32),
            "contact": "a2".repeat(catcoms_sync::V2_MEMBER_CONTACT_BYTES),
        }),
    )
    .await;
    // Actual router admission succeeded. Nothing in the worker has run yet.
    let sent = command_value_after_busy(
        &main,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(&found, 46, "Send while a device check is queued"),
    )
    .await;
    assert_eq!(sent["disposition"], "saved-local");
    let state = app.state::<AppState>();
    let previous = state.ui_session_generation.load(Ordering::SeqCst);
    lock_session_outcome_inner(&state, None).await;
    unlock_current(&app, &main, &queue).await;
    assert_ne!(state.ui_session_generation.load(Ordering::SeqCst), previous);
    task.await;
    let tauri::ipc::InvokeResponse::Err(error) = old.await.unwrap() else {
        panic!("stale review invocation returned a result");
    };
    assert_eq!(error.0, serde_json::json!(listing::STALE));
    let holds = path.join("chat-v2-removed-holds");
    if holds.exists() {
        assert!(std::fs::read_dir(holds).unwrap().next().is_none());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_workspace_wiki_solo_save_retry_history_and_cold_reopen() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("wiki");
    let (first, window, queue) = app(path.clone(), None, true);
    unlock_current(&first, &window, &queue).await;
    let row = found_request(&window, 5, "Solo Wiki");
    run(&queue).await;
    let row = found_value(row.await.unwrap());
    let read = serde_json::json!({"server":row["server"], "expectedContext":row["context"], "page":"Home"});
    let mut save = read.clone();
    save["target"] = serde_json::Value::Null;
    save["body"] = "First revision".into();
    save["token"] = "12".repeat(16).into();
    let before = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read.clone(),
    )
    .await;
    assert_eq!(before["pages"], serde_json::json!({}));
    for _ in 0..2 {
        let proposed = command_value_after_busy(
            &window,
            &queue,
            "save_native_workspace_wiki",
            membership::BUSY,
            save.clone(),
        )
        .await;
        assert_eq!(
            proposed["proposed"], false,
            "a solo founder saves immediately"
        );
        assert_eq!(proposed["target"].as_str().unwrap().len(), 64);
    }
    let mut other_page = save.clone();
    other_page["page"] = "Another page".into();
    refused(
        command_after_busy(
            &window,
            &queue,
            "save_native_workspace_wiki",
            membership::BUSY,
            other_page,
        )
        .await,
    );
    let hot = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read.clone(),
    )
    .await;
    assert_eq!(hot["pages"]["Home"], "First revision");
    assert_eq!(hot["moderator"], true);
    let format = serde_json::json!({"server":row["server"],"expectedContext":row["context"],
        "edit":{"kind":"format","page":"Home","target":hot["targets"]["Home"],"format":"wiki"},
        "token":"bc".repeat(16)});
    for _ in 0..2 {
        let result = command_value_after_busy(
            &window,
            &queue,
            "apply_native_workspace_wiki",
            membership::BUSY,
            format.clone(),
        )
        .await;
        assert_eq!(result, false);
    }
    let formatted = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read.clone(),
    )
    .await;
    assert_eq!(formatted["meta"]["Home"], "wiki");
    let mut stale = format;
    stale["token"] = "bd".repeat(16).into();
    stale["edit"]["target"] = "00".repeat(32).into();
    refused(
        command_after_busy(
            &window,
            &queue,
            "apply_native_workspace_wiki",
            membership::BUSY,
            stale,
        )
        .await,
    );
    assert_eq!(
        hot["history"].as_array().unwrap().len(),
        1,
        "a lost reply cannot duplicate a revision"
    );
    let mut wrong = read.clone();
    wrong["expectedContext"] = "73".repeat(32).into();
    refused(
        invite_command(&window, "get_native_workspace_wiki", wrong)
            .await
            .unwrap(),
    );
    let scope = serde_json::json!({"server":row["server"],"expectedContext":row["context"]});
    let mut event = scope.clone();
    for (key, value) in [
        ("title", serde_json::json!("Picnic")),
        ("body", "Bring tea".into()),
        ("startTs", 1000.into()),
        ("endTs", 0.into()),
        ("image", "".into()),
        ("token", "15".repeat(16).into()),
    ] {
        event[key] = value;
    }
    for _ in 0..2 {
        command_value_after_busy(
            &window,
            &queue,
            "create_native_workspace_event",
            membership::BUSY,
            event.clone(),
        )
        .await;
    }
    let calendar = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_events",
        membership::BUSY,
        scope.clone(),
    )
    .await;
    assert_eq!(calendar.as_array().unwrap().len(), 1);
    assert_eq!(calendar[0]["mine"], true);
    assert_eq!(calendar[0]["title"], "Picnic");
    let mut conflict = event.clone();
    conflict["title"] = "Different payload".into();
    refused(
        command_after_busy(
            &window,
            &queue,
            "create_native_workspace_event",
            membership::BUSY,
            conflict,
        )
        .await,
    );
    let news_request = |token: u8, edit: serde_json::Value| serde_json::json!({"server":row["server"],"expectedContext":row["context"],"token":format!("{token:02x}").repeat(16),"edit":edit});
    let post = news_request(
        49,
        serde_json::json!({"kind":"post","text":"An announcement"}),
    );
    for _ in 0..2 {
        command_value_after_busy(
            &window,
            &queue,
            "apply_native_workspace_announcement",
            membership::BUSY,
            post.clone(),
        )
        .await;
    }
    let news = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_announcements",
        membership::BUSY,
        scope.clone(),
    )
    .await;
    assert_eq!(news["rows"].as_array().unwrap().len(), 1);
    assert_eq!(news["moderator"], true);
    assert_eq!(news["rows"][0]["mine"], true);
    let id = &news["rows"][0]["id"];
    for (token, edit) in [
        (
            50,
            serde_json::json!({"kind":"edit","id":id,"text":"Updated notice"}),
        ),
        (51, serde_json::json!({"kind":"pin","id":id,"on":true})),
        (
            52,
            serde_json::json!({"kind":"reaction","id":id,"emoji":"tea","on":true}),
        ),
        (53, serde_json::json!({"kind":"policy","on":true})),
    ] {
        command_value_after_busy(
            &window,
            &queue,
            "apply_native_workspace_announcement",
            membership::BUSY,
            news_request(token, edit),
        )
        .await;
    }
    let state = first.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    drop((first, window));
    let (cold, window, queue) = app(path, None, true);
    unlock_current(&cold, &window, &queue).await;
    let original = found_request(&window, 5, "Solo Wiki");
    run(&queue).await;
    assert_eq!(found_value(original.await.unwrap()), row);
    let restored = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read.clone(),
    )
    .await;
    // The format change is a durable part of the last live snapshot.
    assert_eq!(restored, formatted);
    let news = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_announcements",
        membership::BUSY,
        scope.clone(),
    )
    .await;
    assert_eq!(news["rows"][0]["text"], "Updated notice");
    assert_eq!(news["rows"][0]["pinned"], true);
    assert_eq!(news["rows"][0]["reactions"][0]["emoji"], "tea");
    assert_eq!(news["membersMayPost"], true);
    command_value_after_busy(
        &window,
        &queue,
        "apply_native_workspace_announcement",
        membership::BUSY,
        news_request(54, serde_json::json!({"kind":"delete","id":id})),
    )
    .await;
    command_value_after_busy(
        &window,
        &queue,
        "apply_native_workspace_announcement",
        membership::BUSY,
        post,
    )
    .await;
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "get_native_workspace_announcements",
            membership::BUSY,
            scope.clone()
        )
        .await["rows"],
        serde_json::json!([])
    );

    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "get_native_workspace_events",
            membership::BUSY,
            scope.clone()
        )
        .await,
        calendar
    );
    let mut delete = scope.clone();
    delete["id"] = calendar[0]["id"].clone();
    delete["version"] = calendar[0]["version"].clone();
    // A stale retry targets the version captured in the pane and leaves the
    // current event visible through the same native command path.
    let mut stale_delete = delete.clone();
    stale_delete["version"] = serde_json::json!("ff".repeat(32));
    command_value_after_busy(
        &window,
        &queue,
        "delete_native_workspace_event",
        membership::BUSY,
        stale_delete,
    )
    .await;
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "get_native_workspace_events",
            membership::BUSY,
            scope.clone()
        )
        .await,
        calendar
    );
    command_value_after_busy(
        &window,
        &queue,
        "delete_native_workspace_event",
        membership::BUSY,
        delete,
    )
    .await;
    command_value_after_busy(
        &window,
        &queue,
        "create_native_workspace_event",
        membership::BUSY,
        event,
    )
    .await;
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "get_native_workspace_events",
            membership::BUSY,
            scope
        )
        .await,
        serde_json::json!([])
    );
    save["target"] = restored["targets"]["Home"].clone();
    save["body"] = "Updated offline".into();
    save["token"] = "13".repeat(16).into();
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "save_native_workspace_wiki",
            membership::BUSY,
            save.clone()
        )
        .await["proposed"],
        false
    );
    let result = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read,
    )
    .await;
    assert_eq!(result["pages"]["Home"], "Updated offline");
    assert_eq!(result["history"].as_array().unwrap().len(), 2);
    // A new Text object can reuse the name and bytes. The first save's exact original still
    // reconciles, but a fresh request from that editor cannot modify or recreate the replacement.
    let old_target = result["targets"]["Home"].clone();
    let operation = serde_json::json!({"server":row["server"],"expectedContext":row["context"],
        "edit":{"kind":"delete","page":"Home","target":old_target},"token":"be".repeat(16)});
    command_value_after_busy(
        &window,
        &queue,
        "apply_native_workspace_wiki",
        membership::BUSY,
        operation,
    )
    .await;
    let mut replacement = save.clone();
    replacement["target"] = serde_json::Value::Null;
    replacement["body"] = "Replacement body".into();
    replacement["token"] = "bf".repeat(16).into();
    command_value_after_busy(
        &window,
        &queue,
        "save_native_workspace_wiki",
        membership::BUSY,
        replacement,
    )
    .await;
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "save_native_workspace_wiki",
            membership::BUSY,
            save.clone()
        )
        .await["target"],
        old_target
    );
    save["token"] = "c0".repeat(16).into();
    refused(
        command_after_busy(
            &window,
            &queue,
            "save_native_workspace_wiki",
            membership::BUSY,
            save,
        )
        .await,
    );
    let after = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        serde_json::json!({"server":row["server"],"expectedContext":row["context"],"page":"Home"}),
    )
    .await;
    assert_ne!(after["targets"]["Home"], old_target);
    assert_eq!(after["pages"]["Home"], "Replacement body");
    let renamed = serde_json::json!({"server":row["server"],"expectedContext":row["context"],
        "edit":{"kind":"rename","page":"Home","to":"Book","target":after["targets"]["Home"]},
        "token":"cd".repeat(16),"returnRenameTarget":true});
    let receipt = command_value_after_busy(
        &window,
        &queue,
        "apply_native_workspace_wiki",
        membership::BUSY,
        renamed.clone(),
    )
    .await;
    let book = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        serde_json::json!({"server":row["server"],"expectedContext":row["context"]}),
    )
    .await;
    assert!(receipt["target"].is_string());
    assert_eq!(receipt["target"], book["targets"]["Book"]);
    assert_eq!(book["pages"]["Book"], "Replacement body");
    let mut legacy = renamed;
    legacy.as_object_mut().unwrap().remove("returnRenameTarget");
    assert_eq!(
        command_value_after_busy(
            &window,
            &queue,
            "apply_native_workspace_wiki",
            membership::BUSY,
            legacy
        )
        .await,
        false,
        "the original boolean receipt remains available"
    );

    // This SDK was restored and used repeatedly. A warm editor must still check the
    // physical genesis even if the replacement has exactly the same file contents.
    let group = first_add_fixture_directory(root.path(), 0).expect("selected founder");
    let head = group.join("head.bin");
    let parked = root.path().join("head.test-original");
    let fence = group.join("text.wal.stage.v1");
    let read = serde_json::json!({"server":row["server"], "expectedContext":row["context"]});
    std::fs::write(&fence, b"interrupted membership change").unwrap();
    workspace_unavailable(
        command_after_busy(
            &window,
            &queue,
            "get_native_workspace_wiki",
            membership::BUSY,
            read.clone(),
        )
        .await,
    );
    std::fs::remove_file(fence).unwrap();
    std::fs::rename(&head, &parked).unwrap();
    std::fs::copy(&parked, &head).unwrap();
    workspace_unavailable(
        command_after_busy(
            &window,
            &queue,
            "get_native_workspace_wiki",
            membership::BUSY,
            read.clone(),
        )
        .await,
    );
    std::fs::remove_file(&head).unwrap();
    std::fs::rename(parked, head).unwrap();
    let original = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_wiki",
        membership::BUSY,
        read,
    )
    .await;
    assert_eq!(original["pages"]["Book"], "Replacement body");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_files_stream_reject_stale_origin_and_reopen_verified_content() {
    use catcoms_app::store::{NativeFileRequest, NativeFileResult};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file vault");
    let (first, window, queue) = app(path.clone(), None, true);
    unlock_current(&first, &window, &queue).await;
    let founded = found_request(&window, 7, "Files");
    run(&queue).await;
    let row = found_value(founded.await.unwrap());
    let server = row["server"].as_u64().unwrap();
    let context = row["context"].as_str().unwrap().to_owned();
    let request = serde_json::json!({"server":server,"expectedContext":context});
    let listing = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_files",
        membership::BUSY,
        request.clone(),
    )
    .await;
    assert_eq!(listing["files"], serde_json::json!([]));
    let state = first.state::<AppState>();
    let bytes = b"Shared file in the original V2 vault.";
    assert!(files::Selection::capture(&state, server, &"23".repeat(32))
        .await
        .is_err());
    let mut cid = String::new();
    for (id, name) in [("upload-1", "notes.txt"), ("upload-alias", "alias.txt")] {
        let ticket = begin_file_upload(
            first.state(),
            server,
            Some(context.clone()),
            id.into(),
            "text/plain".into(),
            bytes.len() as u64,
            None,
        )
        .await
        .unwrap();
        push_file_chunk(
            first.handle().clone(),
            first.state(),
            server,
            ticket.token.clone(),
            0,
            B64.encode(bytes),
            None,
        )
        .await
        .unwrap();
        cid = finish_file_upload(
            first.handle().clone(),
            first.state(),
            server,
            ticket.token.clone(),
            name.into(),
            "docs".into(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(cid, Cid::of(bytes).to_hex());
    }
    let png = include_bytes!("../../icons/32x32.png");
    let art = begin_file_upload(
        first.state(),
        server,
        Some(context.clone()),
        "upload-image".into(),
        "image/png".into(),
        png.len() as u64,
        None,
    )
    .await
    .unwrap();
    push_file_chunk(
        first.handle().clone(),
        first.state(),
        server,
        art.token.clone(),
        0,
        B64.encode(png),
        None,
    )
    .await
    .unwrap();
    let art_cid = finish_file_upload(
        first.handle().clone(),
        first.state(),
        server,
        art.token,
        "cat.png".into(),
        "".into(),
        None,
    )
    .await
    .unwrap();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    drop((first, window));
    let (cold, window, queue) = app(path, None, true);
    unlock_current(&cold, &window, &queue).await;
    let listed = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_files",
        membership::BUSY,
        request,
    )
    .await;
    assert_eq!(listed["files"].as_array().unwrap().len(), 3);
    let file = listed["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "notes.txt")
        .unwrap();
    assert_eq!(file["cid"], cid);
    assert_eq!(file["name"], "notes.txt");
    assert_eq!(file["path"], "docs");
    assert_eq!(file["author_verified"], true);
    assert_eq!(file["held"], 1);
    let state = cold.state::<AppState>();
    let selected = files::Selection::capture(&state, server, &context)
        .await
        .unwrap();
    assert!(selected
        .perform(&state, NativeFileRequest::read(Cid::of(bytes), 1))
        .await
        .is_err());
    // Exhaust the real preparation pool before this solo member captures its
    // founder. A temporary Busy must release its turn and resume the same read.
    let mut credits = Vec::new();
    while let Ok(credit) = state
        .native_text
        .sources
        .policy()
        .prepare_member::<catcoms_net::MeshService, OsCryptoRng>()
    {
        credits.push(credit);
    }
    let mut waiting =
        Box::pin(selected.perform(&state, NativeFileRequest::read(Cid::of(bytes), 128)));
    pending_once(waiting.as_mut()).await;
    drop(credits);
    let read = waiting.await.unwrap();
    let NativeFileResult::Read(actual) = read else {
        panic!("file bytes")
    };
    assert_eq!(actual.as_slice(), bytes);
    // Park the actual file IPC with its lifetime permit held. The ordinary roster
    // request must finish first, while a second large read still meets bounded admission.
    let input =
        serde_json::json!({"server":server,"expectedContext":context,"cid":cid,"maxBytes":128});
    let preview = invite_command(&window, "read_native_workspace_file", input.clone());
    let parked_file = run(&queue);
    let duplicate = invite_command(&window, "read_native_workspace_file", input);
    match duplicate.await.unwrap() {
        tauri::ipc::InvokeResponse::Err(error) => assert_eq!(error.0, membership::BUSY),
        _ => panic!("duplicate file read escaped its own lane"),
    }
    let _roster = command_value_after_busy(
        &window,
        &queue,
        "get_native_chat_members",
        membership::BUSY,
        serde_json::json!({"server":server,"expectedContext":context}),
    )
    .await;
    parked_file.await;
    let preview: serde_json::Value = match preview.await.unwrap() {
        tauri::ipc::InvokeResponse::Ok(body) => body.deserialize().unwrap(),
        tauri::ipc::InvokeResponse::Err(error) => panic!("verified file preview failed: {error:?}"),
    };
    assert_eq!(preview, B64.encode(bytes));
    let folder = root.path().join("Downloads");
    std::fs::create_dir(&folder).unwrap();
    let exported = files::save::save_verified(
        cold.handle(),
        &state,
        selected.clone(),
        Cid::of(bytes),
        None,
        "notes.txt",
        Some("save-1".into()),
        Some(folder.clone()),
        None,
        false,
        |path| {
            assert_eq!(std::fs::read(path).unwrap(), bytes);
            Ok(())
        },
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&exported.path).unwrap(), bytes);
    assert!(exported.displayed);
    let transfers = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_transfers",
        membership::BUSY,
        serde_json::json!({"server":server,"expectedContext":context}),
    )
    .await;
    assert_eq!(transfers["saved"]["files"][0]["cid"], cid);
    assert!(!transfers.to_string().contains(folder.to_str().unwrap()));
    let saved_entry = transfers["saved"]["files"][0]["id"].as_str().unwrap();
    assert!(crate::saved_files::forget_native_saved_file(
        &state,
        server,
        &"00".repeat(32),
        saved_entry
    )
    .await
    .is_err());
    // A ledger can become unreadable between rendering and the click. Clear
    // preserves that evidence and reports the local ledger failure accurately.
    let ledger = std::fs::read_dir(root.path().join("file vault").join("servers"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|entry| entry.extension().is_some_and(|ext| ext == "saved"))
        .unwrap();
    let original_ledger = std::fs::read(&ledger).unwrap();
    std::fs::write(&ledger, b"damaged saved list").unwrap();
    assert_eq!(
        crate::saved_files::forget_native_saved_file(&state, server, &context, saved_entry)
            .await
            .unwrap_err(),
        crate::saved_files::LIST_UNREADABLE
    );
    assert_eq!(std::fs::read(&ledger).unwrap(), b"damaged saved list");
    std::fs::write(&ledger, original_ledger).unwrap();
    for _ in 0..2 {
        crate::saved_files::forget_native_saved_file(&state, server, &context, saved_entry)
            .await
            .unwrap();
    }
    let cleared = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_transfers",
        membership::BUSY,
        serde_json::json!({"server":server,"expectedContext":context}),
    )
    .await;
    assert_eq!(cleared["saved"]["files"], serde_json::json!([]));
    assert_eq!(std::fs::read(&exported.path).unwrap(), bytes);

    let epoch = state.ui_session_generation.load(Ordering::SeqCst);
    let media = format!("/v2/{server}/{context}/{art_cid}");
    files::media::serve(&state, &media, None, epoch, |r| {
        assert_eq!(r.status(), http::StatusCode::OK);
        assert_eq!(r.headers()["content-type"], "image/png");
        assert!(r.body().starts_with(b"\x89PNG\r\n\x1a\n"));
    })
    .await;
    files::media::serve(&state, &media, None, epoch + 1, |r| {
        assert_eq!(r.status(), http::StatusCode::FORBIDDEN);
        assert!(r.body().is_empty());
    })
    .await;
    let transfers = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_transfers",
        membership::BUSY,
        serde_json::json!({"server":server,"expectedContext":context}),
    )
    .await;
    assert_eq!(transfers["saved"]["state"], "ok");
    assert_eq!(transfers["downloads"], serde_json::json!([]));
    // Drive the same selected version used by Properties. A stale menu cannot
    // change a replacement, and cached bytes stop being readable once unlisted.
    let version: [u8; 32] = serde_json::from_value(file["manifest_version"].clone()).unwrap();
    let selected_cid = Cid::of(bytes);
    assert!(selected
        .change_listing(
            &state,
            NativeFileRequest::remove_listing(selected_cid, [0; 32])
        )
        .await
        .is_err());
    selected
        .change_listing(
            &state,
            NativeFileRequest::change_expiry(
                selected_cid,
                version,
                "docs",
                None,
                serde_json::from_value(file["listing_id"].clone()).unwrap(),
            ),
        )
        .await
        .unwrap();
    let refreshed = command_value_after_busy(
        &window,
        &queue,
        "get_native_workspace_files",
        membership::BUSY,
        serde_json::json!({"server":server,"expectedContext":context}),
    )
    .await;
    let kept = refreshed["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "notes.txt")
        .unwrap();
    assert_eq!(kept["expires_known"], true);
    assert!(kept["expires"].is_null());
    let alias = refreshed["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "alias.txt")
        .unwrap();
    assert_eq!(alias["cid"], cid);
    assert_ne!(alias["listing_id"], kept["listing_id"]);
    assert!(alias["expires"].is_number());
    assert!(selected
        .change_listing(
            &state,
            NativeFileRequest::change_expiry(selected_cid, version, "docs", None, [0; 32])
        )
        .await
        .is_err());
    selected
        .change_listing(
            &state,
            NativeFileRequest::remove_listing(selected_cid, version),
        )
        .await
        .unwrap();
    assert!(selected
        .perform(&state, NativeFileRequest::head(selected_cid))
        .await
        .is_err());
    let mut credits = Vec::new();
    while let Ok(credit) = state
        .native_text
        .sources
        .policy()
        .prepare_member::<catcoms_net::MeshService, OsCryptoRng>()
    {
        credits.push(credit);
    }
    let mut waiting =
        Box::pin(selected.perform(&state, NativeFileRequest::read(Cid::of(bytes), 128)));
    pending_once(waiting.as_mut()).await;
    let _closing = register_vault_close(&state).await.unwrap();
    assert!(waiting.await.is_err());
    drop(credits);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_studio_editor_creates_edits_and_reopens_the_original_score() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("studio");
    let (first, window, queue) = app(path.clone(), None, true);
    unlock_current(&first, &window, &queue).await;
    let found = found_request(&window, 7, "Studio");
    run(&queue).await;
    let row = found_value(found.await.unwrap());
    let scope = serde_json::json!({"server":row["server"],"channel":row["channel"],"expectedContext":row["context"]});
    let empty = command_value_after_busy(
        &window,
        &queue,
        "studio_list",
        membership::BUSY,
        scope.clone(),
    )
    .await;
    assert_eq!(empty["content"]["kind"], "index");
    let mut create = scope.clone();
    create["object"] = "13".repeat(16).into();
    create["objectKind"] = "score".into();
    create["nonce"] = "11".repeat(16).into();
    create["title"] = "First score".into();
    create["createdAtMs"] = 123.into();
    let score = command_value_after_busy(
        &window,
        &queue,
        "studio_create",
        membership::BUSY,
        create.clone(),
    )
    .await;
    assert_eq!(score["content"]["kind"], "score");
    let duplicate = command_value_after_busy(
        &window,
        &queue,
        "studio_create",
        membership::BUSY,
        create.clone(),
    )
    .await;
    assert_eq!(score, duplicate);
    let mut read = scope.clone();
    read["object"] = create["object"].clone();
    read["objectKind"] = "score".into();
    let mut apply = read.clone();
    apply["nonce"] = "22".repeat(16).into();
    apply["epochId"] = score["epochId"].clone();
    apply["body"] = serde_json::json!({"op":"set_header","field":"title","value":"Saved on V2"})
        .to_string()
        .into();
    let saved =
        command_value_after_busy(&window, &queue, "studio_apply", membership::BUSY, apply).await;
    assert!(saved.to_string().contains("Saved on V2"));
    let mut foreign = read.clone();
    foreign["expectedContext"] = "99".repeat(32).into();
    assert!(matches!(
        invite_command(&window, "studio_read", foreign)
            .await
            .unwrap(),
        tauri::ipc::InvokeResponse::Err(_)
    ));
    // A complete 192x144, four-color PIX1 canvas. The compressed frame and the
    // signed reference have distinct IPC operations and both must survive restart.
    let mut pix = b"PIX1".to_vec();
    pix.extend([
        191, 143, 3, 0, 0, 0, 0, 1, 16, 16, 16, 2, 64, 64, 64, 3, 255, 255, 255,
    ]);
    for _ in 0..108 {
        pix.extend([255, 0]);
    }
    let mut blob = scope.clone();
    blob["bytesB64"] = B64.encode(&pix).into();
    let published =
        command_value_after_busy(&window, &queue, "publish_pix", membership::BUSY, blob).await;
    assert_eq!(published["cid"], Cid::of(&pix).to_hex());
    let mut lookup = scope.clone();
    lookup["cid"] = published["cid"].clone();
    lookup["maxBytes"] = pix.len().into();
    let mut flip = create.clone();
    flip["object"] = "45".repeat(16).into();
    flip["nonce"] = "36".repeat(16).into();
    flip["objectKind"] = "flipnote".into();
    flip["title"] = "Tea".into();
    let created = command_value_after_busy(
        &window,
        &queue,
        "studio_create",
        membership::BUSY,
        flip.clone(),
    )
    .await;
    let mut frame = scope.clone();
    frame["object"] = flip["object"].clone();
    frame["objectKind"] = "flipnote".into();
    let frame_read = frame.clone();
    frame["nonce"] = "42".repeat(16).into();
    frame["epochId"] = created["epochId"].clone();
    frame["body"]=serde_json::json!({"op":"insert_frame","frame":"55".repeat(16),"after":null,"cid":published["cid"],"bytes":pix.len()}).to_string().into();
    let drawn =
        command_value_after_busy(&window, &queue, "studio_apply", membership::BUSY, frame).await;
    assert!(drawn.to_string().contains(&Cid::of(&pix).to_hex()));
    let mut stale = lookup.clone();
    stale["channel"] = "42".into();
    assert!(matches!(
        invite_command(&window, "request_blob_bounded", stale)
            .await
            .unwrap(),
        tauri::ipc::InvokeResponse::Err(_)
    ));
    let state = first.state::<AppState>();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../crates/catcoms-replication/tests/fixtures/studio-export-v1.json"
    ))
    .unwrap();
    let animation = hex::decode(fixture["pixaHex"].as_str().unwrap()).unwrap();
    let mut animation_job = scope.clone();
    animation_job["bytesB64"] = B64.encode(&animation).into();
    let exported = command_value_after_busy(
        &window,
        &queue,
        "publish_pixa",
        membership::BUSY,
        animation_job,
    )
    .await;
    assert_eq!(exported["cid"], Cid::of(&animation).to_hex());
    let mut animation_lookup = scope.clone();
    animation_lookup["cid"] = exported["cid"].clone();
    animation_lookup["maxBytes"] = animation.len().into();
    let downloads = tempfile::tempdir().unwrap();
    let server = row["server"].as_u64().unwrap();
    let context = row["context"].as_str();
    let gif = |channel| {
        crate::studio_exports::export_to(
            &state,
            server,
            context,
            channel,
            B64.encode(&animation),
            downloads.path().to_owned(),
            |_| Ok(()),
        )
    };
    assert!(gif(Some("42")).await.is_err());
    assert_eq!(std::fs::read_dir(downloads.path()).unwrap().count(), 0);
    let result = gif(row["channel"].as_str()).await.unwrap();
    assert!(result.displayed);
    let bytes = std::fs::read(result.path).unwrap();
    assert!(bytes.starts_with(b"GIF89a") && bytes.last() == Some(&0x3b));
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    drop((first, window));
    let (cold, window, queue) = app(path, None, true);
    unlock_current(&cold, &window, &queue).await;
    let reopened = command_value_after_busy(
        &window,
        &queue,
        "studio_read",
        membership::BUSY,
        read.clone(),
    )
    .await;
    let cold_state = cold.state::<AppState>();
    let preparations = &cold_state.native_text.studio_read_preparations;
    let after_open = preparations.load(Ordering::Relaxed);
    let restored_frame =
        command_value_after_busy(&window, &queue, "studio_read", membership::BUSY, frame_read)
            .await;
    assert_eq!(restored_frame, drawn);
    assert_eq!(
        preparations.load(Ordering::Relaxed),
        after_open,
        "opening another document on the mounted child needs no second membership turn"
    );
    let pixels = command_value_after_busy(
        &window,
        &queue,
        "request_blob_bounded",
        membership::BUSY,
        lookup,
    )
    .await;
    let package = command_value_after_busy(
        &window,
        &queue,
        "request_blob_bounded",
        membership::BUSY,
        animation_lookup,
    )
    .await;
    assert_eq!(package["bytes_b64"], B64.encode(&animation));
    assert_eq!(pixels["bytes_b64"], B64.encode(&pix));
    assert_eq!(saved, reopened);
    let index =
        command_value_after_busy(&window, &queue, "studio_list", membership::BUSY, scope).await;
    assert!(index.to_string().contains("First score"));

    // A fast read must still observe a same-byte replacement of the membership
    // map after the Studio child has been opened. On Unix even renaming the
    // original changes its pinned ctime, so a changed mount must be retired.
    let members = root.path().join("studio").join("studio-v2").join("members");
    let held = root.path().join("members.test-original");
    std::fs::rename(&members, &held).unwrap();
    std::fs::copy(&held, &members).unwrap();
    workspace_unavailable(
        command_after_busy(&window, &queue, "studio_read", membership::BUSY, read).await,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_membership_dispatch_uses_the_original_founder_row() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 5, "Roster source");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let request =
        serde_json::json!({ "server": found["server"], "expectedContext": found["context"] });
    let legacy = invite_command(
        &main,
        "get_members",
        serde_json::json!({ "server": found["server"] }),
    );
    let tauri::ipc::InvokeResponse::Err(error) = legacy.await.unwrap() else {
        panic!("legacy membership uses the existing backend");
    };
    assert_eq!(error.0, serde_json::json!("existing backend"));
    refused(
        invite_command(
            &main,
            "get_native_chat_members",
            serde_json::json!({
                "server": found["server"], "expectedContext": "73".repeat(32),
            }),
        )
        .await
        .unwrap(),
    );
    let other =
        tauri::WebviewWindowBuilder::new(&app, "unregistered-membership", Default::default())
            .build()
            .unwrap();
    refused(
        invite_command(&other, "get_native_chat_members", request.clone())
            .await
            .unwrap(),
    );
    assert!(queue.lock().unwrap().is_empty());
    let state = app.state::<AppState>();
    let probe = MembershipReplyProbe::new();
    *state.native_text.list_reply_probe.lock().unwrap() = Some(probe.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let list = command_after_busy_at(
        &main,
        &queue,
        "get_native_chat_members",
        membership::BUSY,
        request.clone(),
        CommandCompletion::Reply(&mut tasks),
    );
    let contend = async {
        probe.ready.arrived.notified().await;
        let table = state.servers.lock().await;
        probe.ready.release.notify_one();
        probe.waiting_for_table.notified().await;
        drop(table);
    };
    let (response, ()) = timeout(Duration::from_secs(15), async {
        tokio::join!(list, contend)
    })
    .await
    .expect("the original roster waits for the reply table");
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    let tauri::ipc::InvokeResponse::Ok(tauri::ipc::InvokeResponseBody::Json(body)) = &response
    else {
        panic!("the selected roster must publish after the table is released");
    };
    assert_eq!(
        *probe.body.lock().unwrap(),
        Some(blake3::hash(body.as_bytes()))
    );
    *state.native_text.list_reply_probe.lock().unwrap() = None;
    let roster = found_value(response);
    let [original] = roster["members"].as_array().unwrap().as_slice() else {
        panic!("selected genesis has one original founder");
    };
    assert_eq!(original["founder"], true);
    assert_eq!(original["you"], true);
    assert_eq!(roster["canRemove"], false);
    let signer = hex::decode(roster["ownSigner"].as_str().unwrap()).unwrap();
    let device = catcoms_crypto::DeviceId::from_public_key_bytes(&signer);
    assert_eq!(original["identity"], hex::encode(device.as_bytes()));
    assert_ne!(roster["ownSigner"], original["identity"]);
    assert_eq!(original["admission"].as_str().unwrap().len(), 64);
    let saved = native_send_request(&main, &found, 45, "Saved before the first Add");
    run(&queue).await;
    let saved = found_value(saved.await.unwrap());

    // List may refuse before scheduling while a connected worker holds the
    // table. Exercise that refusal, then capture the same read without
    // polling it so the original-vault close still wins before its first turn.
    let table = state.servers.lock().await;
    let busy = invite_command(&main, "get_native_chat_members", request.clone());
    assert!(queue.lock().unwrap().is_empty());
    let tauri::ipc::InvokeResponse::Err(busy) = busy.await.unwrap() else {
        panic!("a busy table must refuse roster admission");
    };
    assert_eq!(busy.0.as_str(), Some(membership::BUSY));
    drop(table);
    let (stale, worker) =
        unpolled_membership_request(&main, &queue, "get_native_chat_members", &request).await;
    let _close = register_vault_close(&state).await.unwrap();
    worker.await;
    let tauri::ipc::InvokeResponse::Err(stale) = stale.await.unwrap() else {
        panic!("the unpolled roster published after its vault closed");
    };
    assert_eq!(stale.0.as_str(), Some(listing::STALE));
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(_close);
    drop((other, main, app));

    let (reopened, window, cold_queue) = self::app(path, None, true);
    unlock_current(&reopened, &window, &cold_queue).await;
    let conflicting = invite_command(
        &window,
        "found_server",
        serde_json::json!({
            "requestId": found["context"], "displayName": "Founder", "serverName": "Roster source",
            "advertise": "127.0.0.1:46955", "relay": "", "rendezvous": "", "isDm": false,
        }),
    );
    run(&cold_queue).await;
    refused(conflicting.await.unwrap());
    let exact = found_request(&window, 5, "Roster source");
    run(&cold_queue).await;
    assert_eq!(found_value(exact.await.unwrap()), found);
    let restored = command_value_after_busy(
        &window,
        &cold_queue,
        "get_native_chat_members",
        membership::BUSY,
        request.clone(),
    )
    .await;
    assert_eq!(restored, roster);
    let resumed = resume_request(&window);
    run(&cold_queue).await;
    let resumed = found_value(resumed.await.unwrap());
    let [cold] = resumed["servers"].as_array().unwrap().as_slice() else {
        panic!("the original founder is installed after cold unlock");
    };
    assert_eq!(cold["server"], found["server"]);
    assert_eq!(cold["context"], found["context"]);
    assert_eq!(cold["channel"], found["channel"]);
    let state = reopened.state::<AppState>();
    let server = cold["server"].as_u64().unwrap();
    let request_digest = {
        let table = state.servers.lock().await;
        let row = table.native(&server).unwrap();
        row.data().selection.founder().unwrap().request_data()
    };
    let mut wrong = cold.clone();
    wrong["context"] = serde_json::json!(hex::encode(request_digest));
    assert_ne!(wrong["context"], cold["context"]);
    let refused_history = native_history_request(&window, &wrong, "0", None, 1);
    refused(refused_history.await.unwrap());
    assert!(cold_queue.lock().unwrap().is_empty());
    let local = joined_work(&state, server).await;
    let account =
        keep_session::current(&state, state.ui_session_generation.load(Ordering::SeqCst)).unwrap();
    let foreground = local.foreground(account).await.unwrap();
    let page = native_history_request(&window, cold, "0", None, 1);
    let work = cold_queue.lock().unwrap().pop();
    drop(foreground);
    if let Some(work) = work {
        work.await;
    }
    let page = found_value(page.await.unwrap());
    assert_eq!(page["items"][0]["action"], saved["message_id"]);
    assert_eq!(
        page["items"][0]["body"]["text"],
        "Saved before the first Add"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_founder_frame_capture_survives_transient_row_contention() {
    use catcoms_app::store::{NativeTextFounderFrameOutcome, V2MemberSaveRefusal};

    let root = tempfile::tempdir().unwrap();
    let (app, window, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &window, &queue).await;
    let found = found_request(&window, 1, "Original receiver");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let table = state.servers.lock().await;
    let row = table.native(&found["server"].as_u64().unwrap()).unwrap();
    let source = connected::Source::for_row(
        generation,
        &state.native_text.ui_state.original_target().unwrap(),
        row,
        keep_session::current(&state, generation).unwrap(),
        &mut Some(state.native_text.ui_budget.prepare().unwrap()),
    )
    .unwrap();

    let mut capture = Box::pin(receiving::capture_founder_frame(&state, &source));
    pending_once(capture.as_mut()).await;
    drop(table);
    let (permit, prepared) = timeout(Duration::from_secs(5), capture)
        .await
        .expect("capture retained the original receiver while the table was busy")
        .expect("the original row is still installed")
        .unwrap();
    let caller = source.negative();
    let roster = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        prepared.governed_roster(&caller)
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(roster.members().len(), 1);

    // One round of tries lasts about 0.2 seconds, but a frame may wait for
    // two. A row held for a whole second must still get to receive it.
    let receive = || {
        receiving::run_founder_receive(&state, &source, (), (), |_, _, _, _| {
            Ok(NativeTextFounderFrameOutcome::Unresolved)
        })
    };
    let table = state.servers.lock().await;
    {
        let mut received = Box::pin(receive());
        let early = timeout(Duration::from_secs(1), received.as_mut()).await;
        assert!(
            early.is_err(),
            "the frame was given up while the row was busy"
        );
        drop(table);
        let (_, _, outcome) = timeout(Duration::from_secs(10), received)
            .await
            .expect("the frame was received once the row was free")
            .expect("the row's scope is still open");
        assert!(matches!(
            outcome,
            Ok(NativeTextFounderFrameOutcome::Unresolved)
        ));
    }

    // A retired row refuses at once. `Busy` would mean that it was waited for.
    state.ui_session_generation.fetch_add(1, Ordering::SeqCst);
    let (_, _, outcome) = receive().await.expect("the row's scope is still open");
    assert!(matches!(outcome, Err(V2MemberSaveRefusal::Stale)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_membership_selected_eviction_notifies_the_original_joined_row() {
    native_text_membership_removal_reopen(MembershipAfterRemove::Retired).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_recovered_founder_admits_a_fresh_join_after_selected_remove() {
    native_text_membership_removal_reopen(MembershipAfterRemove::NewMember).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_finishes_a_complete_staged_add() {
    native_text_membership_removal_reopen(MembershipAfterRemove::StagedAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_recovers_later_add_from_signed_response() {
    native_text_membership_removal_reopen(MembershipAfterRemove::ResponseOnlyAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_rebuilds_later_response_from_the_original_signature() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RawWelcomeAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_completes_later_response_from_the_exact_pair() {
    native_text_membership_removal_reopen(MembershipAfterRemove::PartialResponseAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_completes_exact_later_add_output_prefixes() {
    native_text_membership_removal_reopen(MembershipAfterRemove::PartialOutputsAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_recovers_an_unentered_later_add_reservation() {
    native_text_membership_removal_reopen(MembershipAfterRemove::ReservedAdd).await;
}

struct RetainedRemovalHistory {
    visible: serde_json::Value,
    selected_edit: serde_json::Value,
    deleted: serde_json::Value,
    deleted_audit: serde_json::Value,
}

fn removal_history_args(
    row: &serde_json::Value,
    mut arguments: serde_json::Value,
) -> serde_json::Value {
    arguments["server"] = row["server"].clone();
    arguments["channel"] = row["channel"].clone();
    arguments["expectedContext"] = row["context"].clone();
    arguments
}

async fn check_retained_removal_history(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    row: &serde_json::Value,
    expected: &RetainedRemovalHistory,
) {
    for (action, text) in [
        (&expected.visible, Some("edited before removal")),
        (&expected.deleted, None),
    ] {
        for (key, scope) in [
            ("archivedAction", "received-archive"),
            ("receivedAction", "received-live"),
        ] {
            let mut args = serde_json::json!({});
            args[key] = action.clone();
            let result = command_value_after_busy(
                window,
                queue,
                "get_message_page",
                history::BUSY,
                removal_history_args(row, args),
            )
            .await;
            assert_eq!(result["scope"], scope);
            if let Some(text) = text {
                assert_eq!(&result["item"]["action"], action);
                assert_eq!(result["item"]["text"], text);
            } else {
                assert!(result["item"].is_null());
            }
        }
    }
    let audit = command_value_after_busy(
        window,
        queue,
        "get_message_page",
        history::BUSY,
        removal_history_args(
            row,
            serde_json::json!({"auditAction":expected.deleted,"auditAfter":null,"limit":8}),
        ),
    )
    .await;
    assert_eq!(audit["scope"], "selected-shared-history-audit");
    assert_eq!(audit["items"], expected.deleted_audit);
}

async fn check_reply_to_removed_author(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    row: &serde_json::Value,
    target: &serde_json::Value,
    token: u8,
) {
    let text = format!("reply from the current member {token}");
    let reply = command_value_after_busy(
        window,
        queue,
        "send_message",
        sending::BUSY,
        removal_history_args(
            row,
            serde_json::json!({
                "retryToken": hex::encode([token; 32]), "text": text, "replyTo": target,
            }),
        ),
    )
    .await;
    assert_eq!(reply["disposition"], "saved-local");

    let saved = native_history_request(window, row, "0", None, 8);
    run(queue).await;
    let saved = found_value(saved.await.unwrap());
    let original = saved["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|record| record["action"] == reply["message_id"])
        .expect("the current signer saved the reply's exact original");
    assert_eq!(original["body"]["reply_to"], *target);
    assert_eq!(original["body"]["text"], text);
}

async fn archive_originals_before_removal(
    (founder_window, founder_queue, founder): (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
    (member_window, member_queue, member): (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
) -> RetainedRemovalHistory {
    let mut targets = Vec::with_capacity(2);
    let mut selected_edit = serde_json::Value::Null;
    let mut deleted_audit = serde_json::Value::Null;
    for (token, mutation, edited) in [
        (51, "edit_message", Some("edited before removal")),
        (53, "delete_message", None),
    ] {
        let create = command_value_after_busy(
            member_window, member_queue, "send_message", sending::BUSY,
            removal_history_args(member, serde_json::json!({
                "retryToken":hex::encode([token;32]), "text":"original before removal", "replyTo":null,
            })),
        ).await;
        let action = create["message_id"].clone();
        let mut input = serde_json::json!({
            "retryToken":hex::encode([token + 1;32]), "messageId":action, "expectedRevision":action,
        });
        if let Some(text) = edited {
            input["text"] = text.into();
        }
        let revision = command_value_after_busy(
            member_window,
            member_queue,
            mutation,
            sending::BUSY,
            removal_history_args(member, input),
        )
        .await;
        assert_ne!(revision["message_id"], action);
        let records = timeout(Duration::from_secs(30), async {
            loop {
                let audit = command_value_after_busy(
                    founder_window,
                    founder_queue,
                    "get_message_page",
                    history::BUSY,
                    removal_history_args(
                        founder,
                        serde_json::json!({"auditAction":action,"auditAfter":null,"limit":8}),
                    ),
                )
                .await;
                if let Some(items) = audit["items"].as_array() {
                    if items
                        .iter()
                        .any(|item| item["action"] == revision["message_id"])
                    {
                        assert_eq!(items.len(), 2);
                        assert!(items.iter().any(|item| item["action"] == action));
                        break audit["items"].clone();
                    }
                }
                SystemClock.sleep(Duration::from_millis(35)).await;
            }
        })
        .await
        .expect("the founder selected the exact TCP Create and revision before Remove");
        if edited.is_none() {
            deleted_audit = records;
        } else {
            selected_edit = revision["message_id"].clone();
        }
        targets.push(action);
    }
    let [visible, deleted] = targets.try_into().unwrap();
    let history = RetainedRemovalHistory {
        visible,
        selected_edit,
        deleted,
        deleted_audit,
    };
    check_retained_removal_history(founder_window, founder_queue, founder, &history).await;
    history
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_exchange_uses_the_cold_original_pending_over_tcp() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinExchange).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_received_data_recovers_without_network_or_key_entry() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinReceived).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_welcome_covers_a_closed_outcome_and_holds_ambiguous_entry() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinWelcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_prefix_matches_the_closed_replacement_and_reopens_exactly() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinPrefix).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_index_recovers_saved_invite_and_preserves_original_membership() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinIndex).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_rejoin_activates_the_replacement_row_on_startup() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinActive).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_linked_review_rejoin_restores_the_exact_replacement() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinLinked).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_linked_review_rejoin_recovers_the_synced_stage_on_unlock() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinLinkedStage).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_linked_review_rejoin_preserves_an_intervening_replacement_add() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinLinkedAfterAdd).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_linked_review_rejoin_recovers_after_live_fifo_busy() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinLinkedLive).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_routes_same_vault_rejoin_and_drains_the_original_file_loan() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinRouted).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MembershipAfterRemove {
    Retired,
    NewMember,
    StagedAdd,
    ResponseOnlyAdd,
    RawWelcomeAdd,
    PartialResponseAdd,
    PartialOutputsAdd,
    ReservedAdd,
    RejoinExchange,
    RejoinReceived,
    RejoinWelcome,
    RejoinPrefix,
    RejoinIndex,
    RejoinActive,
    RejoinPopulated,
    RejoinLinked,
    RejoinLinkedStage,
    RejoinLinkedAfterAdd,
    RejoinLinkedLive,
    RejoinLinkedPredecessor,
    RejoinRouted,
}

impl MembershipAfterRemove {
    fn linked_review(self) -> bool {
        matches!(
            self,
            Self::RejoinLinked
                | Self::RejoinLinkedStage
                | Self::RejoinLinkedAfterAdd
                | Self::RejoinLinkedLive
                | Self::RejoinLinkedPredecessor
        )
    }

    fn activates_replacement(self) -> bool {
        matches!(self, Self::RejoinActive | Self::RejoinPopulated) || self.linked_review()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_direct_rejoin_replays_a_selected_reply_offline() {
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinPopulated).await;
}

struct RejoinArchiveProof {
    parent: serde_json::Value,
    reply: serde_json::Value,
    signed_reply: (
        catcoms_replication::chat::owner_facts::OwnerFactId,
        [u8; 32],
    ),
}

async fn rejoin_archive_original(
    member: &tauri::App<MockRuntime>,
    row: &serde_json::Value,
    action: &serde_json::Value,
) -> Result<
    Option<(
        catcoms_replication::chat::owner_facts::OwnerFactId,
        [u8; 32],
    )>,
    catcoms_app::store::V2MemberSaveRefusal,
> {
    use catcoms_replication::chat::ActionId;
    let action =
        ActionId::from_bytes(membership::decode_exact_hex(action.as_str().unwrap()).unwrap());
    let state = member.state::<AppState>();
    let id = row["server"].as_u64().unwrap();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let work = joined_work(&state, id).await;
    let account = keep_session::current(&state, generation).unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            let permit = work.foreground(account.clone()).await.unwrap();
            let (prepared, selection, channel, caller) =
                capture_joined_worker(&state, id, generation).await;
            if prepared.is_capture_busy_cached() {
                drop(permit);
            } else {
                let observed = tauri::async_runtime::spawn_blocking(move || {
                    let _permit = permit;
                    prepared
                        .selected_archive_original_for_test(&selection, channel, action, &caller)
                })
                .await
                .unwrap();
                if !matches!(observed, Err(catcoms_app::store::V2MemberSaveRefusal::Busy)) {
                    return observed;
                }
            }
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the original row can inspect its selected archive")
}

async fn prepare_rejoin_archive_proof(
    (founder, founder_queue, founder_row): (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
    (member, window, queue, row): (
        &tauri::App<MockRuntime>,
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
) -> RejoinArchiveProof {
    use serde_json::json;
    const PARENT: &str = "A1 original retained only in its local outbox";
    const REPLY: &str = "Founder reply selected by the original member";
    let saved = command_value_after_busy(
        window,
        queue,
        "send_message",
        sending::BUSY,
        native_send_args(row, 71, PARENT),
    )
    .await;
    let parent = saved["message_id"].clone();
    timeout(Duration::from_secs(45), async {
        loop {
            let reply = command_value_after_busy(
                founder,
                founder_queue,
                "get_message_page",
                history::BUSY,
                removal_history_args(founder_row, json!({"archivedAction": parent})),
            )
            .await;
            if reply["item"]["text"] == PARENT {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the founder covers A1's exact original before replying");
    let mut args = native_send_args(founder_row, 72, REPLY);
    args["replyTo"] = parent.clone();
    let sent =
        command_value_after_busy(founder, founder_queue, "send_message", sending::BUSY, args).await;
    let reply = sent["message_id"].clone();
    let signed_reply = timeout(Duration::from_secs(45), async {
        loop {
            if let Ok(Some(original)) = rejoin_archive_original(member, row, &reply).await {
                return original;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the original member covers the founder reply while A1 is live");
    assert_eq!(
        rejoin_archive_original(member, row, &parent).await,
        Ok(None)
    );
    let prior = command_value_after_busy(
        window,
        queue,
        "get_message_page",
        history::BUSY,
        removal_history_args(row, json!({"archivedAction": reply})),
    )
    .await;
    assert_eq!(prior["item"]["text"], REPLY);
    RejoinArchiveProof {
        parent,
        reply,
        signed_reply,
    }
}

async fn verify_rejoined_archive_offline(
    path: &Path,
    a1_port: u16,
    a2: u64,
    proof: &RejoinArchiveProof,
) {
    use serde_json::json;
    // The completed rejoin has no reachable peer in this fixture. The old
    // port is intentionally unavailable to the installed replacement.
    let _occupied_a1 = std::net::TcpListener::bind(("0.0.0.0", a1_port)).unwrap();
    let (member, window, queue) = app(path.to_owned(), None, true);
    let publication = Arc::new(PublicationTurnProbe {
        before: AdmissionBarrier::new(),
        queued: Notify::new(),
        woke_from_idle: AtomicBool::new(false),
    });
    *member
        .state::<AppState>()
        .native_text
        .publication_turn_probe
        .lock()
        .unwrap() = Some(publication.clone());
    unlock_current(&member, &window, &queue).await;
    timeout(
        Duration::from_secs(15),
        publication.before.arrived.notified(),
    )
    .await
    .expect("the offline display cannot depend on an outbox publication turn");
    let resumed = resume_request(&window);
    run(&queue).await;
    let rows = found_value(resumed.await.unwrap());
    let [row] = rows["servers"].as_array().unwrap().as_slice() else {
        panic!("exactly one replacement row is selected");
    };
    assert_eq!(row["server"].as_u64(), Some(a2));
    assert_eq!(
        rejoin_archive_original(&member, row, &proof.reply).await,
        Ok(Some(proof.signed_reply))
    );
    let request = removal_history_args(row, json!({"archivedAction": proof.reply}));
    let selected = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        request.clone(),
    )
    .await;
    assert_eq!(
        selected["item"]["text"],
        "Founder reply selected by the original member"
    );
    assert_eq!(selected["item"]["action"], proof.reply);
    let hidden = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        removal_history_args(row, json!({"archivedAction": proof.parent})),
    )
    .await;
    assert!(
        hidden["item"].is_null(),
        "the historical parent adds ancestry without selecting a visible record"
    );

    let index = path.join("chat-critical-namespaces.rejoin-native-index.bin");
    let parked = index.with_extension("original-for-local-replay-test");
    let bytes = std::fs::read(&index).unwrap();
    std::fs::rename(&index, &parked).unwrap();
    std::fs::write(&index, bytes).unwrap();
    refused(
        command_after_busy(
            &window,
            &queue,
            "get_message_page",
            history::BUSY,
            request.clone(),
        )
        .await,
    );
    std::fs::remove_file(&index).unwrap();
    std::fs::rename(&parked, &index).unwrap();
    assert_eq!(
        command_value_after_busy(&window, &queue, "get_message_page", history::BUSY, request).await,
        selected
    );
    publication.before.release.notify_one();
    let state = member.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
}

async fn check_routed_rejoin(
    path: PathBuf,
    old_port: u16,
    founder: (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
    retired: &serde_json::Value,
) {
    let invite = command_value_after_busy(
        founder.0,
        founder.1,
        "mint_invite_fresh",
        invite_mint::BUSY,
        serde_json::json!({"server":founder.2["server"],"expectedContext":founder.2["context"]}),
    )
    .await;
    let args = serde_json::json!({"inviteHex":invite,"approvedHost":"127.0.0.1"});
    for (first, expected) in [
        (true, "restart-to-continue"),
        (false, "restart-to-activate"),
    ] {
        let (app, main, queue) = app(path.clone(), None, true);
        unlock_current(&app, &main, &queue).await;
        let state = app.state::<AppState>();
        assert!(ui_session_closed(&state));
        assert!(retired_ui_current(
            &state,
            state.ui_session_generation.load(Ordering::SeqCst)
        ));
        if first {
            let edge = AdmissionBarrier::new();
            *state.native_text.rejoin_file_edge.lock().unwrap() = Some(edge.clone());
            let old = invite_command(&main, "rejoin_server", args.clone());
            let work = tokio::spawn(run(&queue));
            timeout(Duration::from_secs(10), edge.arrived.notified())
                .await
                .unwrap();
            assert!(state.store.lock().await.is_none());
            let mut locked = invite_command(
                &main,
                "lock_session",
                serde_json::json!({"uiStateJson":null}),
            );
            let locking = tokio::spawn(run(&queue));
            timeout(Duration::from_secs(10), async {
                while state.ui_session_generation.load(Ordering::SeqCst) == 1 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert!(matches!(
                locked.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ));
            edge.release.notify_one();
            work.await.unwrap();
            locking.await.unwrap();
            assert!(found_value(locked.await.unwrap())["continuity_error"].is_null());
            refused(old.await.unwrap());
            assert!(!path.join("chat-critical-namespaces.rejoin.stage").exists());
            assert!(matches!(
                state.store.lock().await.as_ref(),
                Some(MountedVault::TextV2Retired(_))
            ));
            unlock_current(&app, &main, &queue).await;
        } else {
            let edge = AdmissionBarrier::new();
            *state.native_text.rejoin_network_edge.lock().unwrap() = Some(edge.clone());
            let old = invite_command(&main, "rejoin_server", args.clone());
            let work = tokio::spawn(run(&queue));
            timeout(Duration::from_secs(20), edge.arrived.notified())
                .await
                .unwrap();
            assert!(matches!(
                state.store.lock().await.as_ref(),
                Some(MountedVault::TextV2Retired(_))
            ));
            let locked = invite_command(
                &main,
                "lock_session",
                serde_json::json!({"uiStateJson":null}),
            );
            timeout(Duration::from_secs(10), run(&queue))
                .await
                .expect("lock does not join the original TCP reply");
            assert!(found_value(locked.await.unwrap())["continuity_error"].is_null());
            // Authenticate another generation while a genuine, verified
            // response still belongs to the retired invocation.
            unlock_current(&app, &main, &queue).await;
            assert!(!work.is_finished());
            edge.release.notify_one();
            work.await.unwrap();
            refused(old.await.unwrap());
            assert!(!path
                .join("chat-critical-namespaces.rejoin-received.bin")
                .exists());
        }
        let reply = invite_command(&main, "rejoin_server", args.clone());
        timeout(Duration::from_secs(60), run(&queue))
            .await
            .expect("real native rejoin cut");
        assert_eq!(
            found_value(reply.await.unwrap()),
            serde_json::json!({"step":expected})
        );
        assert!(state.servers.lock().await.is_empty());
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        assert!(catcoms_storage::vault::acquire_vault_session(&path).is_ok());
    }
    let invite = hex::decode(invite.as_str().unwrap()).unwrap();
    check_active_rejoin(
        path,
        old_port,
        founder,
        (retired, None, &invite),
        (MembershipAfterRemove::RejoinRouted, None),
        None,
    )
    .await;
}

/// The extra retirement gate composes with the real account and row. It
/// cannot authorize a request, and lets the fixture retire one invocation
/// without invalidating the replacement needed by the subsequent real Join.
pub(super) struct ReconnectProbe {
    pub(super) owner: Option<keep_session::EntryOwner>,
    pub(super) queued: StdMutex<Option<oneshot::Sender<()>>>,
    completed: std::sync::atomic::AtomicUsize,
    retire_after_parked: bool,
    pub(super) selection_edge: Option<Arc<BlockingIoBarrier>>,
}

impl ReconnectProbe {
    pub(super) fn completed(&self, cut: usize) {
        assert_eq!(self.completed.fetch_add(1, Ordering::SeqCst), cut - 1);
        if cut == 1 && self.retire_after_parked {
            self.owner.as_ref().unwrap().retire();
        }
    }
}

async fn reconnect_rejoin_fixture(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    row: &serde_json::Value,
    invite: &[u8],
    scenario: MembershipAfterRemove,
) {
    let state = window.state::<AppState>();
    let work = joined_work(&state, row["server"].as_u64().unwrap()).await;
    let (_live, signal) = tokio::sync::watch::channel(false);
    let scope = catcoms_rt::RequestCancellation::new(signal, None);
    let input = serde_json::json!({
        "inviteHex": hex::encode(invite), "approvedHost": "127.0.0.1",
        "displayName": "Member", "serverName": "Joined group", "isDm": false,
        "allowSwitchboards": false,
    });
    if scenario == MembershipAfterRemove::RejoinLinkedLive {
        // Deliberately exhaust one real invocation's admission budget.
        // Neither this row nor its linked replay workers use stage_history.
        let id = row["server"].as_u64().unwrap();
        let next = state.next_server_instance.load(Ordering::SeqCst);
        let held = work.foreground(scope.clone()).await.unwrap();
        let (queued, mut admitted) = oneshot::channel();
        let probe = Arc::new(ReconnectProbe {
            owner: None,
            queued: StdMutex::new(Some(queued)),
            completed: std::sync::atomic::AtomicUsize::new(0),
            retire_after_parked: false,
            selection_edge: None,
        });
        *state.native_text.reconnect_probe.lock().unwrap() = Some(probe.clone());
        let (mut reply, task) =
            unpolled_request(window, queue, "join_server", &input, JOIN_BUSY).await;
        timeout(Duration::from_secs(4), task)
            .await
            .expect("bounded refusal");
        // The worker has returned. Both signals must already exist. The
        // probe retains the sender if a regression skips FIFO registration,
        // so awaiting it here could hang forever while we hold the row.
        admitted
            .try_recv()
            .expect("the refused worker actually queued");
        let tauri::ipc::InvokeResponse::Err(error) =
            reply.try_recv().expect("the refused worker replied")
        else {
            panic!("a blocked reconnect cannot publish");
        };
        assert_eq!(error.0.as_str(), Some(JOIN_BUSY));
        assert_eq!(probe.completed.load(Ordering::SeqCst), 0);
        drop(held);

        // A queued fence only proves that *older* work has finished.
        // Replay can refill the queue behind it. Observe an actual idle
        // turn without reserving a place, then release it before routing
        // one new invocation. New arrivals are unrestricted throughout.
        let released = SystemClock.monotonic_ms();
        timeout(Duration::from_secs(30), async {
            while work.try_background().is_none() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the live backlog drains");
        eprintln!(
            "live reconnect backlog drained after {} ms",
            SystemClock.monotonic_ms().saturating_sub(released)
        );
        assert_eq!(state.next_server_instance.load(Ordering::SeqCst), next);
        assert!(Arc::ptr_eq(&work, &joined_work(&state, id).await));
        let (fresh, task) = unpolled_request(window, queue, "join_server", &input, JOIN_BUSY).await;
        task.await;
        let returned = found_value(fresh.await.unwrap());
        assert_eq!(returned["server"], row["server"]);
        assert_eq!(returned["context"], row["context"]);
        assert!(Arc::ptr_eq(&work, &joined_work(&state, id).await));
        return;
    }
    // Exercise the real reconnect first, under the original startup load.
    // Neither refusal case retries a worker or supplies the successful reply.
    for retire_at in [None, Some(0), Some(1)] {
        // Linked review replay can continuously refill the FIFO. First
        // queue our predecessor normally, then hold only *new* arrivals
        // until Join queues. The two direct replacement cases always run
        // with unrestricted startup contention.
        let mut history = Box::pin(work.foreground(scope.clone()));
        let mut release = None;
        let history = if scenario.linked_review() && retire_at.is_none() {
            let first =
                std::future::poll_fn(|cx| std::task::Poll::Ready(history.as_mut().poll(cx))).await;
            match first {
                std::task::Poll::Ready(guard) => guard.unwrap(),
                std::task::Poll::Pending => {
                    let (send, wait) = tokio::sync::watch::channel(());
                    *work.stage_history.lock().unwrap() = Some(wait);
                    release = Some(send);
                    let guard = history.await.unwrap();
                    work.stage_history.lock().unwrap().take();
                    guard
                }
            }
        } else {
            history.await.unwrap()
        };
        let (queued, admitted) = oneshot::channel();
        let probe = Arc::new(ReconnectProbe {
            owner: retire_at.map(|_| keep_session::EntryOwner::new()),
            queued: StdMutex::new(Some(queued)),
            completed: std::sync::atomic::AtomicUsize::new(0),
            retire_after_parked: retire_at == Some(1),
            selection_edge: None,
        });
        *state.native_text.reconnect_probe.lock().unwrap() = Some(probe.clone());
        if retire_at == Some(1) {
            // Exercise the already-admitted blocking cut independently of
            // router timing. Transfer this real FIFO guard to the proof.
            joining::check_blocking_retirement(&state, &input, history).await;
            assert_eq!(probe.completed.load(Ordering::SeqCst), 1);
            continue;
        }
        let (reply, mut task) =
            unpolled_request(window, queue, "join_server", &input, JOIN_BUSY).await;
        tokio::select! {
            result = admitted => result.expect("actual FIFO registration"),
            _ = &mut task => panic!("Join finished without queuing on the installed row"),
        }
        drop(release);
        if retire_at == Some(0) {
            probe.owner.as_ref().unwrap().retire();
            // Cancellation must wake the waiter even with history still holding the row.
            task.await;
            drop(history);
        } else {
            let mut later = Box::pin(work.foreground(scope.clone()));
            pending_once(later.as_mut()).await;
            drop(history);
            // Keep this FIFO position through all blocking cuts. Releasing
            // and reacquiring between proofs would admit us too soon.
            let successor = async {
                let guard = later.await.expect("original successor remains live");
                assert_eq!(probe.completed.load(Ordering::SeqCst), 3);
                drop(guard);
            };
            tokio::join!(task, successor);
        }
        let result = reply.await.unwrap();
        if let Some(cut) = retire_at {
            assert_eq!(probe.completed.load(Ordering::SeqCst), cut);
            let tauri::ipc::InvokeResponse::Err(error) = result else {
                panic!("a retired reconnect must not publish")
            };
            assert_eq!(error.0.as_str(), Some(listing::STALE));
        } else {
            let returned = found_value(result);
            assert_eq!(returned["server"], row["server"]);
            assert_eq!(returned["context"], row["context"]);
        }
    }
}

/// The installed row is live, but its other workers have not yet started.
/// This isolates cancellation after admission from the two-second wait
/// for a backlogged row. Both replacement fixtures still exercise that wait.
async fn cancel_routed_selection(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    id: u64,
    input: serde_json::Value,
) {
    let state = window.state::<AppState>();
    let work = joined_work(&state, id).await;
    let (_live, signal) = tokio::sync::watch::channel(false);
    let scope = catcoms_rt::RequestCancellation::new(signal, None);
    // Cancel the real router future after registration while spawn_blocking
    // owns both selection metadata and the FIFO permit. Dropping the future
    // detaches the blocking worker. It must finish before a successor can
    // enter, and no detached selection may publish a new row or IPC reply.
    let (edge, release) = BlockingIoBarrier::new();
    let probe = Arc::new(ReconnectProbe {
        owner: None,
        queued: StdMutex::new(None),
        completed: std::sync::atomic::AtomicUsize::new(0),
        retire_after_parked: false,
        selection_edge: Some(edge.clone()),
    });
    *state.native_text.reconnect_probe.lock().unwrap() = Some(probe.clone());
    let next_instance = state.next_server_instance.load(Ordering::SeqCst);
    let (reply, mut task) = unpolled_request(window, queue, "join_server", &input, JOIN_BUSY).await;
    tokio::select! {
        _ = edge.arrived.notified() => {}
        _ = &mut task => panic!("reconnect ended before blocking selection"),
    }
    assert_eq!(probe.completed.load(Ordering::SeqCst), 2);
    let mut successor = Box::pin(work.foreground(scope));
    pending_once(successor.as_mut()).await;
    drop(task);
    pending_once(successor.as_mut()).await;
    drop(release);
    let guard = successor.await.expect("the original row remains live");
    assert_eq!(probe.completed.load(Ordering::SeqCst), 3);
    drop(guard);
    assert!(reply.await.is_err(), "abandoned Join must not reply");

    // A different invocation facing a backlog beyond the admission
    // budget must return Busy without publication. Never retry its worker.
    let held = work.try_background().expect("startup is still parked");
    let (reply, task) = unpolled_request(window, queue, "join_server", &input, JOIN_BUSY).await;
    timeout(Duration::from_secs(4), task)
        .await
        .expect("Join must finish even with the row held");
    let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
        panic!("the held row cannot admit a reconnect");
    };
    assert_eq!(error.0.as_str(), Some(JOIN_BUSY));
    drop(held);
    assert_eq!(
        state.next_server_instance.load(Ordering::SeqCst),
        next_instance
    );
    assert!(Arc::ptr_eq(&work, &joined_work(&state, id).await));
}

struct InterveningRejoinAdd {
    replacement: serde_json::Value,
    newcomer: serde_json::Value,
    covered: [(PathBuf, Vec<u8>); 3],
}

impl InterveningRejoinAdd {
    fn require_roster(&self, roster: &serde_json::Value) {
        let members = roster["members"].as_array().unwrap();
        assert_eq!(members.len(), 3);
        assert!(members.iter().any(|entry| entry["founder"] == true));
        assert!(members.iter().any(|entry| {
            entry["admission"] == self.replacement
                && entry["you"] == true
                && entry["founder"] == false
        }));
        assert!(members.iter().any(|entry| {
            entry["admission"] == self.newcomer
                && entry["you"] == false
                && entry["founder"] == false
        }));
    }

    fn require_exact_files(&self) {
        for (path, original) in &self.covered {
            assert_eq!(
                &std::fs::read(path).unwrap(),
                original,
                "{}",
                path.display()
            );
        }
    }
}

async fn rejoin_roster_at(
    window: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
    row: &serde_json::Value,
    phase: &str,
) -> serde_json::Value {
    let result = command_after_busy(
        window,
        queue,
        "get_native_chat_members",
        membership::BUSY,
        serde_json::json!({"server": row["server"], "expectedContext": row["context"]}),
    )
    .await;
    match result {
        tauri::ipc::InvokeResponse::Ok(body) => body.deserialize().unwrap(),
        tauri::ipc::InvokeResponse::Err(error) => {
            panic!("rejoin roster {phase} refused: {error:?}")
        }
    }
}

async fn select_intervening_rejoin_add(
    scenario: MembershipAfterRemove,
    (member_path, newcomer_path): (&Path, PathBuf),
    (founder, founder_queue, founder_row): (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
    (expected_row, registration, replacement_invite): (
        u64,
        catcoms_app::store::NativeTextJoinedRegistrationData,
        &[u8],
    ),
) -> InterveningRejoinAdd {
    use tauri::Listener;

    let (_, replacement_admission, original_epoch) = registration.selected_data();
    let epoch = original_epoch + 1;
    let selector_suffix = format!(".{epoch}.bin");
    let selected_paths = || {
        std::fs::read_dir(member_path)
            .unwrap()
            .filter_map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name();
                let name = name.to_str()?;
                (name.starts_with("chat-critical-namespaces.joined-member-selected.")
                    && name.ends_with(&selector_suffix))
                .then(|| entry.path())
            })
            .collect::<Vec<_>>()
    };
    assert!(selected_paths().is_empty());
    let (member, window, queue) = app(member_path.to_owned(), None, true);
    *member
        .state::<AppState>()
        .native_text
        .review_layout_fixture
        .lock()
        .unwrap() = ReviewLayoutFixture::BeforeReceiver;
    unlock_current(&member, &window, &queue).await;
    let resume = resume_request(&window);
    run(&queue).await;
    let resumed = found_value(resume.await.unwrap());
    let [active] = resumed["servers"].as_array().unwrap().as_slice() else {
        panic!("the direct catalog must restore exactly the replacement");
    };
    assert_eq!(active["server"].as_u64(), Some(expected_row));
    let (roster, work) = timeout(Duration::from_secs(5), async {
        loop {
            let reply = invite_command(
                &window,
                "get_native_chat_members",
                serde_json::json!({"server": active["server"], "expectedContext": active["context"]}),
            );
            let work = queue.lock().unwrap().pop();
            if let Some(work) = work {
                break (reply, work);
            }
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("only early Busy may decline the intended worker cut");
            };
            assert_eq!(error.0, serde_json::json!(membership::BUSY));
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the original row reaches the membership worker");
    {
        let state = member.state::<AppState>();
        // The command has captured this row. Contend only the worker's
        // second table capture, before it borrows the original source.
        let _table = state.servers.lock().await;
        timeout(Duration::from_secs(5), work)
            .await
            .expect("the contended membership command returns promptly");
        let tauri::ipc::InvokeResponse::Err(error) = roster.await.unwrap() else {
            panic!("table contention needs a retryable membership reply");
        };
        assert_eq!(error.0, serde_json::json!(membership::BUSY));
    }
    let before = rejoin_roster_at(&window, &queue, active, "on the same row after Busy").await;
    assert_eq!(before["members"].as_array().unwrap().len(), 2);
    reconnect_rejoin_fixture(&window, &queue, active, replacement_invite, scenario).await;

    let (notice, selected_add) = oneshot::channel();
    member.once_any("chat-v2-membership", move |event| {
        let value: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        let _ = notice.send(value);
    });
    let invite = command_value_after_busy(
        founder,
        founder_queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        serde_json::json!({
            "server": founder_row["server"], "expectedContext": founder_row["context"],
        }),
    )
    .await;
    assert_ne!(invite, serde_json::json!(hex::encode(replacement_invite)));
    let (newcomer, newcomer_window, newcomer_queue) = app(newcomer_path, None, true);
    unlock_current(&newcomer, &newcomer_window, &newcomer_queue).await;
    let request = invite_command(
        &newcomer_window,
        "join_server",
        serde_json::json!({
            "inviteHex": invite, "approvedHost": "127.0.0.1", "displayName": "Newcomer",
            "serverName": "Joined group", "isDm": false, "allowSwitchboards": false,
        }),
    );
    timeout(Duration::from_secs(45), run(&newcomer_queue))
        .await
        .expect("the third member joins the real founder over TCP");
    let joined = found_value(request.await.unwrap());
    assert_eq!(
        timeout(Duration::from_secs(45), selected_add)
            .await
            .expect("the existing A2 applies the founder's next Add over TCP")
            .unwrap(),
        serde_json::json!({
            "server": active["server"], "context": active["context"], "removed": false,
        }),
    );
    let newcomer_roster = rejoin_roster_at(
        &newcomer_window,
        &newcomer_queue,
        &joined,
        "on the newcomer after Join",
    )
    .await;
    let newcomer_admission = &newcomer_roster["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["you"] == true && entry["founder"] == false)
        .expect("the third member has its own new Admission")["admission"];
    let replacement = serde_json::json!(hex::encode(replacement_admission.as_bytes()));
    assert_ne!(&replacement, newcomer_admission);
    let paths = selected_paths();
    let [selector] = paths.as_slice() else {
        panic!("the A2 vault must cover exactly one selector at epoch {epoch}");
    };
    let name = selector.file_name().unwrap().to_str().unwrap();
    let member_add =
        selector.with_file_name(name.replace("joined-member-selected", "joined-member-add"));
    let header = |kind| {
        selector.with_file_name(
            name.replace("joined-member-selected", "joined-member-header")
                .replace(&selector_suffix, &format!(".{epoch}.{kind}.bin")),
        )
    };
    assert!(!header("conflict").exists());
    let result = InterveningRejoinAdd {
        replacement,
        newcomer: newcomer_admission.clone(),
        covered: [selector.clone(), member_add, header("first")].map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            assert!(!bytes.is_empty());
            (path, bytes)
        }),
    };
    let a2_roster = rejoin_roster_at(&window, &queue, active, "on A2 after its live Add").await;
    result.require_roster(&a2_roster);
    for desktop in [&member, &newcomer] {
        let state = desktop.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
    }
    result
}

async fn check_active_rejoin(
    path: std::path::PathBuf,
    old_port: u16,
    (founder, founder_queue, founder_row): (
        &tauri::WebviewWindow<MockRuntime>,
        &Queue,
        &serde_json::Value,
    ),
    (retired, expected, invite): (&serde_json::Value, Option<u64>, &[u8]),
    (scenario, staged): (MembershipAfterRemove, Option<LinkedReviewStage>),
    intervening: Option<&InterveningRejoinAdd>,
) {
    let linked_review = scenario.linked_review();
    // Hold the real old port throughout the rejoin. On Windows the kernel can
    // still be retiring the closed connection when the previous vault has drained.
    let _occupied_a1 = timeout(Duration::from_secs(10), async {
        loop {
            match std::net::TcpListener::bind(("0.0.0.0", old_port)) {
                Ok(listener) => break listener,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    SystemClock.sleep(Duration::from_millis(50)).await;
                }
                Err(e) => panic!("could not reserve the former listener: {e}"),
            }
        }
    })
    .await
    .expect("the retired admission released its listener before the real conflicting bind");
    let (member, window, queue) = app(path.clone(), None, true);
    if linked_review {
        *member
            .state::<AppState>()
            .native_text
            .review_layout_fixture
            .lock()
            .unwrap() = ReviewLayoutFixture::LinkedRejoin;
    }
    unlock_current(&member, &window, &queue).await;
    if let Some(staged) = staged {
        staged.require_selected(&path);
    }
    let resume = resume_request(&window);
    run(&queue).await;
    let result = found_value(resume.await.unwrap());
    let rows = result["servers"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    let active = &rows[0];
    let active_id = active["server"].as_u64().expect("a new registered row");
    if let Some(expected) = expected {
        assert_eq!(active_id, expected);
    }
    assert_ne!(active["context"], retired["context"]);
    if let Some(addition) = intervening {
        addition.require_exact_files();
        // Check the increment before reconnecting: the three Admissions must
        // come from replay of the already selected local Add.
        let roster =
            rejoin_roster_at(&window, &queue, active, "on linked A2 before reconnect").await;
        addition.require_roster(&roster);
    }
    if linked_review {
        let reviewed = command_value_after_busy(
            &window,
            &queue,
            "get_message_page",
            history::BUSY,
            removal_history_args(active, serde_json::json!({"reviewedAfter": null})),
        )
        .await;
        assert_eq!(
            reviewed,
            serde_json::json!({
                "backend": "text-v2", "scope": "reviewed-archive-index",
                "status": "current", "ids": [], "next": null
            }),
        );
        let witness = path.join("chat-critical-namespaces.rejoin-review-parent.bin");
        let parked = witness.with_extension("original-a2-test");
        std::fs::rename(&witness, &parked).unwrap();
        std::fs::copy(&parked, &witness).unwrap();
        timeout(Duration::from_secs(8), async {
            loop {
                let read = invite_command(
                    &window,
                    "get_message_page",
                    removal_history_args(active, serde_json::json!({"reviewedAfter": null})),
                );
                run(&queue).await;
                match read.await.unwrap() {
                    tauri::ipc::InvokeResponse::Err(error)
                        if error.0 == serde_json::json!(history::BUSY) =>
                    {
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                    tauri::ipc::InvokeResponse::Err(_) => break,
                    tauri::ipc::InvokeResponse::Ok(_) => {
                        panic!("the new file cannot authorize the already mounted row");
                    }
                }
            }
        })
        .await
        .expect("equal-byte file replacement causes a refusal beyond ordinary Busy");
        std::fs::remove_file(&witness).unwrap();
        std::fs::rename(parked, &witness).unwrap();
        assert_eq!(
            command_value_after_busy(
                &window,
                &queue,
                "get_message_page",
                history::BUSY,
                removal_history_args(active, serde_json::json!({"reviewedAfter": null})),
            )
            .await,
            reviewed,
        );
    }
    let old = native_send_request(&window, retired, 190, "The removed row cannot publish");
    let old_work = queue.lock().unwrap().pop();
    if let Some(work) = old_work {
        work.await;
    }
    refused(old.await.unwrap());

    reconnect_rejoin_fixture(&window, &queue, active, invite, scenario).await;
    let a2_context = serde_json::json!({
        "server": active_id, "expectedContext": active["context"],
    });
    let a2_roster = rejoin_roster_at(&window, &queue, active, "on A2 after reconnect").await;
    if let Some(addition) = intervening {
        addition.require_roster(&a2_roster);
    }
    assert_eq!(a2_roster["canRememberFounderRoute"], false);
    let mut a2_consent = a2_context;
    a2_consent["inviteHex"] = hex::encode(invite).into();
    a2_consent["approvedHost"] = "127.0.0.1".into();
    let rejected = command_after_busy(
        &window,
        &queue,
        "remember_native_chat_founder_route",
        membership::BUSY,
        a2_consent,
    )
    .await;
    refused(rejected);

    // Reconnection and the first archive pass also use the mounted row.
    // Only Busy permits a bounded retry with the same context and token.
    // The retired admission above still gets exactly one refused invocation.
    let post = command_value_after_busy(
        &window,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(active, 191, "Saved by the replacement admission"),
    )
    .await;
    assert_eq!(post["disposition"], "saved-local");
    let reply = command_value_after_busy(
        founder,
        founder_queue,
        "send_message",
        sending::BUSY,
        native_send_args(founder_row, 192, "Received by the replacement admission"),
    )
    .await;
    assert_eq!(reply["disposition"], "saved-local");
    async fn wait_for_archive(
        window: &tauri::WebviewWindow<MockRuntime>,
        queue: &Queue,
        row: &serde_json::Value,
        action: &serde_json::Value,
    ) -> serde_json::Value {
        timeout(Duration::from_secs(40), async {
            loop {
                let item = command_value_after_busy(
                    window,
                    queue,
                    "get_message_page",
                    history::BUSY,
                    removal_history_args(row, serde_json::json!({"archivedAction": action})),
                )
                .await;
                if !item["item"].is_null() {
                    return item;
                }
                SystemClock.sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .expect("the other native member selects the exact original under A2")
    }
    let found = wait_for_archive(founder, founder_queue, founder_row, &post["message_id"]).await;
    assert_eq!(found["item"]["text"], "Saved by the replacement admission");
    let joined = wait_for_archive(&window, &queue, active, &reply["message_id"]).await;
    assert_eq!(
        joined["item"]["text"],
        "Received by the replacement admission"
    );

    // The next governing operation uses A2's own covered Outcome before
    // retiring the replacement and emitting its terminal notification.
    use tauri::Listener;
    let (notice, removed) = oneshot::channel();
    member.once_any("chat-v2-membership", move |event| {
        let value: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        let _ = notice.send(value);
    });
    let roster = rejoin_roster_at(
        founder,
        founder_queue,
        founder_row,
        "on the founder before A2 removal",
    )
    .await;
    let replacement = roster["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| match intervening {
            Some(addition) => member["admission"] == addition.replacement,
            None => member["founder"] == false,
        })
        .expect("the founder's selected roster includes the original A2 Admission");
    let result = command_value_after_busy(
        founder,
        founder_queue,
        "remove_native_chat_member",
        membership::BUSY,
        serde_json::json!({
            "server": founder_row["server"], "expectedContext": founder_row["context"],
            "expectedAdmission": replacement["admission"],
        }),
    )
    .await;
    assert!(result.is_null());
    let removed = timeout(Duration::from_secs(40), removed)
        .await
        .expect("the covered A2 self-Remove publishes its terminal result")
        .unwrap();
    assert_eq!(removed["server"].as_u64(), Some(active_id));
    assert_eq!(removed["context"], active["context"]);
    assert_eq!(removed["removed"], true);

    let state = member.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
}

struct LinkedReviewFixture {
    fixed: [(PathBuf, Vec<u8>); 7],
    staged: Option<LinkedReviewStage>,
}

const LINKED_CATALOG_STAGE: &str = "chat-critical-namespaces.replace.tmp";
const LINKED_REVIEW_CLAIM: &str = "chat-critical-namespaces.governance.seed";
const LINKED_REVIEW_SCRATCH: &str = "chat-critical-namespaces.review-receiver.linked-claim";

struct LinkedReviewStage {
    file: std::fs::File,
    bytes: Vec<u8>,
    outputs: [(PathBuf, Vec<u8>); 3],
}

impl LinkedReviewStage {
    fn require_selected(self, path: &Path) {
        let selected = path.join("chat-critical-namespaces.bin");
        let current = std::fs::File::open(&selected).unwrap();
        assert_eq!(
            catcoms_storage::kept::session_id(&current).unwrap(),
            catcoms_storage::kept::session_id(&self.file).unwrap(),
            "native unlock must select the original physical Stage",
        );
        assert_eq!(std::fs::read(selected).unwrap(), self.bytes);
        for (file, bytes) in self.outputs {
            assert_eq!(std::fs::read(file).unwrap(), bytes);
        }
        for name in [
            LINKED_CATALOG_STAGE,
            LINKED_REVIEW_CLAIM,
            LINKED_REVIEW_SCRATCH,
        ] {
            let error = std::fs::symlink_metadata(path.join(name)).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        }
    }
}

async fn prepare_linked_review_fixture(
    path: &Path,
    caller: &catcoms_rt::RequestCancellation,
    interrupt_stage: bool,
) -> LinkedReviewFixture {
    use catcoms_app::store::NativeTextJoinedStorage;
    let fixed = [
        "rejoin-attempt",
        "rejoin-pending",
        "rejoin-received",
        "rejoin-welcome-attempt",
        "rejoin-outcome",
        "rejoin-initial-prefix",
        "rejoin-native-index",
    ]
    .map(|role| {
        let file = path.join(format!("chat-critical-namespaces.{role}.bin"));
        let bytes = std::fs::read(&file).unwrap();
        (file, bytes)
    });
    let open_original = || {
        NativeTextJoinedStorage::open_for_native_startup(
            path,
            SECRET.as_bytes(),
            &mut OsCryptoRng,
            boot::current_policy().unwrap(),
        )
    };
    let open_linked = || {
        NativeTextJoinedStorage::open_for_linked_rejoin_review(
            path,
            SECRET.as_bytes(),
            &mut OsCryptoRng,
            boot::current_policy().unwrap(),
        )
    };
    assert!(
        open_linked().is_err(),
        "the profile requires an actual linked selection"
    );
    let marker = path.join("chat-critical-namespaces.review-receiver.marker");
    let predecessor = path.join("chat-critical-namespaces.rejoin-review-parent.bin");
    assert!(!marker.exists() && !predecessor.exists());
    let current = path.join("chat-critical-namespaces.bin");
    let born = std::fs::read(&current).unwrap();
    let cover = || {
        open_original()
            .unwrap()
            .cover_linked_review_before_native_startup(
                caller,
                (OsCryptoRng, Box::new(SystemClock)),
                (OsCryptoRng, Box::new(SystemClock)),
                &mut OsCryptoRng,
            )
    };
    if interrupt_stage {
        let (result, reached) =
            NativeTextJoinedStorage::with_linked_review_stage_fault_for_test(cover);
        assert!(reached, "interrupt the genuine writer at the synced Stage");
        assert!(matches!(result, Err(catcoms_app::AppError::Io(_))));
        assert!(catcoms_storage::vault::acquire_vault_session(path).is_ok());
        assert_eq!(std::fs::read(&current).unwrap(), born);
        assert_eq!(std::fs::read(&predecessor).unwrap(), born);
        let staged = check_ordinary_unlock_refuses_linked_stage(path, &fixed).await;
        return LinkedReviewFixture {
            fixed,
            staged: Some(staged),
        };
    }
    cover().unwrap();
    assert_eq!(std::fs::read(&predecessor).unwrap(), born);
    assert!(
        open_original().is_err(),
        "ordinary startup must refuse the future catalog layout"
    );
    let parked = path.join("rejoin-parent.original-for-test");
    std::fs::rename(&predecessor, &parked).unwrap();
    assert!(
        open_linked().is_err(),
        "a missing birth frame cannot make a new mount"
    );
    assert!(!predecessor.exists());
    std::fs::rename(parked, &predecessor).unwrap();
    let selected = std::fs::read(&current).unwrap();
    for (name, bytes) in [
        ("chat-critical-namespaces.replace.tmp", selected.as_slice()),
        (
            "chat-critical-namespaces.shared-history.claim",
            &b"prior claim"[..],
        ),
        ("chat-critical-namespaces.rejoin.stage", born.as_slice()),
    ] {
        let stage = path.join(name);
        std::fs::write(&stage, bytes).unwrap();
        assert!(
            open_linked().is_err(),
            "the linked reader must preserve {name}"
        );
        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        std::fs::remove_file(stage).unwrap();
    }
    let intent = path.join("chat-owner-operations.replace.tmp");
    let same_intent = std::fs::read(path.join("chat-owner-operations.bin")).unwrap();
    std::fs::write(&intent, &same_intent).unwrap();
    assert!(
        open_linked().is_err(),
        "the linked reader must also preserve an older owner-intent Stage",
    );
    assert_eq!(std::fs::read(&intent).unwrap(), same_intent);
    std::fs::remove_file(intent).unwrap();
    for (file, bytes) in &fixed {
        assert_eq!(&std::fs::read(file).unwrap(), bytes);
    }
    LinkedReviewFixture {
        fixed,
        staged: None,
    }
}

async fn check_ordinary_unlock_refuses_linked_stage(
    path: &Path,
    fixed: &[(PathBuf, Vec<u8>); 7],
) -> LinkedReviewStage {
    use catcoms_storage::kept::session_id;
    let stage = path.join(LINKED_CATALOG_STAGE);
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE. This test
        // observes the Stage without keeping recovery from renaming it.
        options.share_mode(0x1 | 0x2 | 0x4);
    }
    let file = options.open(&stage).unwrap();
    let bytes = std::fs::read(&stage).unwrap();
    let outputs = [
        "chat-critical-namespaces.rejoin-review-parent.bin",
        "chat-critical-namespaces.review-receiver.marker",
        "chat-v2-review-received/manifest.current",
    ]
    .map(|name| {
        let path = path.join(name);
        let bytes = std::fs::read(&path).unwrap();
        (path, bytes)
    });
    let protected = [
        "chat-critical-namespaces.bin",
        LINKED_REVIEW_CLAIM,
        "chat-critical-namespaces.joined-pin.index",
        "chat-critical-namespaces.shared-history.marker",
        "chat-owner-v2/layout.bin",
        "chat-owner-v2/current-layout.bin",
        "chat-owner-v2/governance-layout.bin",
        "chat-owner-v2/member-outbox-layout.bin",
        "chat-owner-v2/native-registry-layout.bin",
        "chat-owner-v2/native-registry.bin",
    ]
    .map(|name| {
        let file = path.join(name);
        let bytes = std::fs::read(&file).unwrap();
        (file, bytes)
    });
    assert_ne!(bytes, protected[0].1);
    assert!(
        !protected[1].1.is_empty(),
        "the real shared claim is covered"
    );
    // An explicit linked opener can recover the original Stage only when an
    // indexed declaration has left no competing evidence, including before
    // that declaration publishes its shared claim.
    for foreign in [
        None,
        Some("chat-critical-namespaces.indexed-shared-history.claim"),
        Some("chat-critical-namespaces.indexed-shared-history.marker"),
    ] {
        let competing = foreign.map(|name| path.join(name));
        if let Some(file) = &competing {
            std::fs::write(file, b"foreign indexed profile evidence").unwrap();
        }
        let (member, window, queue) = app(path.to_path_buf(), None, true);
        {
            let state = member.state::<AppState>();
            if foreign.is_some() {
                *state.native_text.review_layout_fixture.lock().unwrap() =
                    ReviewLayoutFixture::LinkedRejoin;
            }
            let generation = state
                .ui_session_generation
                .load(Ordering::SeqCst)
                .to_string();
            let reply = invoke(&window, &generation, SECRET);
            run(&queue).await;
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("startup must preserve the pending linked Stage: {foreign:?}");
            };
            assert_eq!(
                error.0,
                serde_json::json!("Could not unlock the existing Chat V2 vault.")
            );
            assert!(state.store.lock().await.is_none());
            assert!(state.servers.lock().await.is_empty());
        }
        drop((window, member));

        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        assert_eq!(
            session_id(&options.open(&stage).unwrap()).unwrap(),
            session_id(&file).unwrap(),
            "a refusal must preserve the actual Stage",
        );
        for (name, before) in protected.iter().chain(outputs.iter()).chain(fixed.iter()) {
            assert_eq!(
                &std::fs::read(name).unwrap(),
                before,
                "preserve {}",
                name.display()
            );
        }
        if let Some(competing) = competing {
            assert_eq!(
                std::fs::read(&competing).unwrap(),
                b"foreign indexed profile evidence"
            );
            std::fs::remove_file(competing).unwrap();
        }
    }
    let error = std::fs::symlink_metadata(path.join(LINKED_REVIEW_SCRATCH)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(catcoms_storage::vault::acquire_vault_session(path).is_ok());
    LinkedReviewStage {
        file,
        bytes,
        outputs,
    }
}

async fn native_text_membership_removal_reopen(scenario: MembershipAfterRemove) {
    let repair_staged_add = matches!(
        scenario,
        MembershipAfterRemove::StagedAdd
            | MembershipAfterRemove::ResponseOnlyAdd
            | MembershipAfterRemove::RawWelcomeAdd
            | MembershipAfterRemove::PartialResponseAdd
            | MembershipAfterRemove::PartialOutputsAdd
    );
    let join_after_restart = repair_staged_add
        || matches!(
            scenario,
            MembershipAfterRemove::NewMember | MembershipAfterRemove::ReservedAdd
        );
    use catcoms_app::store::NativeTextInvitePacketData;
    use tauri::Listener;

    let root = tempfile::tempdir().unwrap();
    let founder_path = root.path().join("founder");
    let (founder, main, founder_queue) = app(founder_path.clone(), None, true);
    let linked_review = scenario.linked_review();
    let member_app = |path| {
        let (member, window, queue) = app(path, None, true);
        if linked_review {
            *member
                .state::<AppState>()
                .native_text
                .review_layout_fixture
                .lock()
                .unwrap() = ReviewLayoutFixture::BeforeReceiver;
        }
        (member, window, queue)
    };
    let member_path = if scenario == MembershipAfterRemove::RejoinLinkedPredecessor {
        linked_rejoin_predecessor::fixture_root().join("ordinary")
    } else {
        root.path().join("member")
    };
    let (member, window, member_queue) = member_app(member_path.clone());
    unlock_current(&founder, &main, &founder_queue).await;
    unlock_current(&member, &window, &member_queue).await;
    let found = found_request(&main, 1, "Founder group");
    run(&founder_queue).await;
    let found = found_value(found.await.unwrap());
    let invite = command_value_after_busy(
        &main,
        &founder_queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
    )
    .await;
    let (notice, selected_add) = oneshot::channel();
    founder.once_any("chat-v2-membership", move |event| {
        let notice_data: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        let _ = notice.send(notice_data);
    });
    let joined = invite_command(
        &window,
        "join_server",
        serde_json::json!({
            "inviteHex": invite, "approvedHost": "127.0.0.1", "displayName": "Member",
            "serverName": "Joined group", "isDm": false, "allowSwitchboards": false,
        }),
    );
    timeout(Duration::from_secs(45), run(&member_queue))
        .await
        .expect("the member joins over the founder's original TCP listener");
    let joined = found_value(joined.await.unwrap());
    assert_eq!(
        timeout(Duration::from_secs(10), selected_add)
            .await
            .unwrap()
            .unwrap(),
        serde_json::json!({"server": found["server"], "context": found["context"], "removed": false}),
    );

    let roster = command_value_after_busy(
        &main,
        &founder_queue,
        "get_native_chat_members",
        membership::BUSY,
        serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
    )
    .await;
    let admission = roster["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["founder"] == false)
        .expect("the selected roster names the joined admission");

    let rejoin_archive = if scenario == MembershipAfterRemove::RejoinPopulated {
        Some(
            prepare_rejoin_archive_proof(
                (&main, &founder_queue, &found),
                (&member, &window, &member_queue, &joined),
            )
            .await,
        )
    } else {
        None
    };
    let retained_history = if scenario == MembershipAfterRemove::Retired {
        Some(
            archive_originals_before_removal(
                (&main, &founder_queue, &found),
                (&window, &member_queue, &joined),
            )
            .await,
        )
    } else {
        None
    };
    if let Some(history) = &retained_history {
        use catcoms_replication::chat::ActionId;
        let selected = |value: &serde_json::Value| {
            ActionId::from_bytes(membership::decode_exact_hex(value.as_str().unwrap()).unwrap())
        };
        let target = selected(&history.visible);
        let edit = selected(&history.selected_edit);
        let unresolved = ActionId::from_bytes([235; 32]);
        let state = founder.state::<AppState>();
        let work = state
            .servers
            .lock()
            .await
            .native(&found["server"].as_u64().unwrap())
            .unwrap()
            .data()
            .member_work
            .clone();
        assert_eq!(work.reserve_archive_change(edit, target), Some(true));
        assert_eq!(work.reserve_archive_change(unresolved, target), Some(true));
        let incomplete = command_after_busy(
            &main,
            &founder_queue,
            "get_message_page",
            history::BUSY,
            removal_history_args(
                &found,
                serde_json::json!({"receivedAction":history.visible}),
            ),
        )
        .await;
        let tauri::ipc::InvokeResponse::Err(error) = incomplete else {
            panic!("one selected revision must not hide another unresolved revision");
        };
        assert_eq!(error.0, "A received change is waiting to be saved.");
        let outstanding = work.unsettled_archive_changes(target).unwrap();
        assert_eq!(
            outstanding.into_iter().flatten().collect::<Vec<_>>(),
            vec![unresolved]
        );
        work.settle_archive_change(unresolved, target);
    }

    let (notice, selected_eviction) = oneshot::channel();
    member.once_any("chat-v2-membership", move |event| {
        let notice_data: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        let _ = notice.send(notice_data);
    });
    let removal = command_value_after_busy(
        &main,
        &founder_queue,
        "remove_native_chat_member",
        membership::BUSY,
        serde_json::json!({
            "server": found["server"], "expectedContext": found["context"],
            "expectedAdmission": admission["admission"],
        }),
    )
    .await;
    assert!(removal.is_null());
    let selected_eviction = timeout(Duration::from_secs(40), selected_eviction)
        .await
        .expect("closing the joined worker must preserve the selected eviction notice")
        .unwrap();
    assert_eq!(
        selected_eviction,
        serde_json::json!({
            "server": joined["server"], "context": joined["context"], "removed": true,
        })
    );
    let send = native_send_request(&window, &joined, 45, "Removed admission cannot send");
    let pending = member_queue.lock().unwrap().pop();
    if let Some(work) = pending {
        work.await;
    }
    refused(send.await.unwrap());
    if let Some(history) = &retained_history {
        check_retained_removal_history(&main, &founder_queue, &found, history).await;
        check_reply_to_removed_author(&main, &founder_queue, &found, &history.visible, 91).await;
    }

    // Only the authenticated selected A1 Remove explains why this row
    // cannot be activated. An outcome with its selector removed is still
    // ambiguous and must not be classified as an eligible retired member.
    let state = member.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
    drop((window, member));
    let removed_response = |path: std::path::PathBuf| async move {
        let (app, main, queue) = member_app(path);
        let state = app.state::<AppState>();
        let generation = state
            .ui_session_generation
            .load(Ordering::SeqCst)
            .to_string();
        let reply = invoke(&main, &generation, SECRET);
        run(&queue).await;
        match reply.await.unwrap() {
            tauri::ipc::InvokeResponse::Err(error) => {
                assert!(state.store.lock().await.is_none());
                error.0
            }
            accepted @ tauri::ipc::InvokeResponse::Ok(_) => {
                assert!(matches!(
                    state.store.lock().await.as_ref(),
                    Some(MountedVault::TextV2Retired(_))
                ));
                assert!(state.servers.lock().await.is_empty());
                let data = found_value(accepted);
                assert!(ui_session_closed(&state));
                assert!(require_unlocked_session(&state).await.is_err());
                let post = invite_command(&main, "send_message", serde_json::json!({}));
                assert!(matches!(
                    post.await.unwrap(),
                    tauri::ipc::InvokeResponse::Err(_)
                ));
                let resume = invite_command(&main, "resume_session", serde_json::json!({}));
                run(&queue).await;
                assert_eq!(found_value(resume.await.unwrap()), data);
                let lock = invite_command(
                    &main,
                    "lock_session",
                    serde_json::json!({"unexpected": true}),
                );
                run(&queue).await;
                let lock = found_value(lock.await.unwrap());
                assert!(lock["continuity_error"].is_null());
                let resume = invite_command(&main, "resume_session", serde_json::json!({}));
                assert_eq!(found_value(resume.await.unwrap()), serde_json::Value::Null);
                let generation = lock["generation"].as_str().unwrap();
                let wrong = invoke(&main, generation, "wrong retired secret");
                run(&queue).await;
                assert!(matches!(
                    wrong.await.unwrap(),
                    tauri::ipc::InvokeResponse::Err(_)
                ));
                let reopen = invoke(&main, generation, SECRET);
                run(&queue).await;
                assert_eq!(found_value(reopen.await.unwrap()), data);
                let credit = state.native_text.ui_budget.prepare().unwrap();
                let authentication_work = {
                    let store = state.store.lock().await;
                    let Some(MountedVault::TextV2Retired(vault)) = store.as_ref() else {
                        panic!("the recovery session keeps its original affinity");
                    };
                    vault.prepare_native_authentication(credit)
                };
                let close = register_vault_close(&state).await.unwrap();
                let (result, ()) =
                    tokio::join!(sources::close_server_rows(&state, &SystemClock), async {
                        timeout(
                            Duration::from_secs(5),
                            state.native_text.source_work_waiting.notified(),
                        )
                        .await
                        .expect("close waits for the retired mount's actual authentication work");
                        drop(authentication_work);
                    },);
                result.unwrap();
                drop(close);
                assert!(state.store.lock().await.is_none());
                data
            }
        }
    };
    let retired_reply = serde_json::json!({"backend":"text-v2","servers":[],"recovery":"removed"});
    assert_eq!(removed_response(member_path.clone()).await, retired_reply,);
    let wait_for_original_vault = || async {
        timeout(Duration::from_secs(5), async {
            loop {
                match catcoms_storage::vault::acquire_vault_session(&member_path) {
                    Ok(session) => return drop(session),
                    Err(catcoms_storage::StorageError::VaultBusy) => {
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                    Err(error) => panic!("original vault session: {error}"),
                }
            }
        })
        .await
        .expect("the previous native TCP owner released the vault");
    };
    wait_for_original_vault().await;
    if scenario == MembershipAfterRemove::RejoinRouted {
        let original = catcoms_app::store::NativeTextJoinedStorage::open_for_native_startup(
            &member_path,
            SECRET.as_bytes(),
            &mut OsCryptoRng,
            boot::current_policy().unwrap(),
        )
        .unwrap();
        let (_, port) = original.recovered_join_transport_data().unwrap().unwrap();
        drop(original);
        check_routed_rejoin(member_path, port, (&main, &founder_queue, &found), &joined).await;
        return;
    }
    let selector = std::fs::read_dir(&member_path)
        .unwrap()
        .find_map(|entry| {
            let entry = entry.unwrap();
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| {
                    name.starts_with("chat-critical-namespaces.joined-member-selected.")
                        && name.ends_with(".2.bin")
                })
                .then(|| entry.path())
        })
        .expect("the covered A1 removal has an original selector");
    let parked = selector.with_extension("held-for-test");
    std::fs::rename(&selector, &parked).unwrap();
    assert_eq!(
        removed_response(member_path.clone()).await,
        serde_json::json!("Could not unlock the existing Chat V2 vault."),
    );
    assert!(parked.is_file() && !selector.exists());
    std::fs::rename(parked, &selector).unwrap();
    wait_for_original_vault().await;
    let body = selector.with_file_name(
        selector
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .replace("joined-member-selected", "joined-member-add"),
    );
    let parked_body = body.with_extension("held-for-test");
    std::fs::rename(&body, &parked_body).unwrap();
    assert_eq!(
        removed_response(member_path.clone()).await,
        serde_json::json!("Could not unlock the existing Chat V2 vault."),
    );
    assert!(parked_body.is_file() && selector.is_file() && !body.exists());
    std::fs::rename(parked_body, body).unwrap();
    wait_for_original_vault().await;
    assert_eq!(removed_response(member_path.clone()).await, retired_reply,);

    if !join_after_restart {
        use catcoms_app::store::{NativeTextJoinedRecovery, NativeTextJoinedStorage};
        wait_for_original_vault().await;
        let catalog = member_path.join("chat-critical-namespaces.bin");
        let before = std::fs::read(&catalog).unwrap();
        let old_port = std::cell::Cell::new(0);
        let open_retired_with_ui = |atoms, inspect_index| {
            let mut rng = OsCryptoRng;
            let registry = Registry::default();
            let storage = NativeTextJoinedStorage::open_for_native_startup(
                &member_path,
                SECRET.as_bytes(),
                &mut rng,
                boot::current_policy().unwrap(),
            )
            .unwrap();
            let retired_port = storage.recovered_join_transport_data().unwrap().unwrap().1;
            old_port.set(retired_port);
            let (_lifetime, signal) = tokio::sync::watch::channel(false);
            let negative = catcoms_rt::RequestCancellation::new(signal, None);
            let recovered = if inspect_index {
                // This fixture must inspect a covered Index4 from the retired
                // writer. Ordinary startup selects its replacement instead.
                storage
                    .bind_recovered_native_runtime(OsCryptoRng, Box::new(SystemClock), &negative)
                    .map_err(|(_, error)| error)
                    .unwrap()
                    .into_recovered_joined_membership(
                        atoms,
                        registry.ui_budget.clone(),
                        &registry.sources.policy(),
                        &negative,
                    )
                    .unwrap()
            } else {
                // Force the retired port to be unavailable during offline replay. Windows can
                // already reserve it for a recently closed TCP connection. Either case exercises
                // precisely the same bind refusal, while the vault lease above proves teardown.
                let _unavailable_old_port =
                    match std::net::TcpListener::bind(("0.0.0.0", retired_port)) {
                        Ok(listener) => Some(listener),
                        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => None,
                        Err(error) => panic!("retired port fixture: {error}"),
                    };
                storage
                    .into_native_startup_membership(
                        (atoms, None),
                        registry.ui_budget.clone(),
                        &registry.sources.policy(),
                        &negative,
                        (OsCryptoRng, Box::new(SystemClock)),
                        (OsCryptoRng, Box::new(SystemClock)),
                    )
                    .unwrap()
            };
            let NativeTextJoinedRecovery::Removed(retired) = recovered else {
                panic!("a proven terminal row must retain retired storage only");
            };
            assert!(
                inspect_index || retired.removal_data().unwrap().is_some(),
                "offline replay must never wait on the unavailable A1 TCP actor"
            );
            (retired, registry.ui_budget.clone())
        };
        let open_retired = || {
            open_retired_with_ui(
                (
                    Arc::new(AtomicU64::new(1)),
                    Arc::new(AtomicU64::new(0)),
                    Arc::new(AtomicBool::new(false)),
                ),
                false,
            )
            .0
        };
        let mut retired = open_retired();
        let mut rng = OsCryptoRng;
        timeout(Duration::from_secs(10), async {
            while !retired.prepare_rejoin_catalog(&mut rng).unwrap() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the original transport drains before rejoin preparation");
        struct NeverRng;
        impl rand_core::RngCore for NeverRng {
            fn next_u32(&mut self) -> u32 {
                panic!("retired catalog retry drew randomness")
            }
            fn next_u64(&mut self) -> u64 {
                panic!("retired catalog retry drew randomness")
            }
            fn fill_bytes(&mut self, _: &mut [u8]) {
                panic!("retired catalog retry drew randomness")
            }
            fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), rand_core::Error> {
                panic!("retired catalog retry drew randomness")
            }
        }
        impl rand_core::CryptoRng for NeverRng {}
        struct RevokeAfterJournal<'a> {
            path: &'a Path,
            signal: &'a tokio::sync::watch::Sender<bool>,
        }
        impl RevokeAfterJournal<'_> {
            fn before_draw(&self) {
                if self.path.is_file() {
                    self.signal.send_replace(true);
                }
            }
        }
        impl rand_core::RngCore for RevokeAfterJournal<'_> {
            fn next_u32(&mut self) -> u32 {
                self.before_draw();
                OsCryptoRng.next_u32()
            }
            fn next_u64(&mut self) -> u64 {
                self.before_draw();
                OsCryptoRng.next_u64()
            }
            fn fill_bytes(&mut self, dest: &mut [u8]) {
                self.before_draw();
                OsCryptoRng.fill_bytes(dest);
            }
            fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
                self.before_draw();
                OsCryptoRng.try_fill_bytes(dest)
            }
        }
        impl rand_core::CryptoRng for RevokeAfterJournal<'_> {}
        let proof = retired.removal_data().unwrap().unwrap();
        assert!(retired.cover_selected_rejoin_catalog().is_err());
        assert_eq!(proof.2, 2);
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert!(!member_path
            .join("chat-critical-namespaces.replace.tmp")
            .exists());

        let selector_bytes = std::fs::read(&selector).unwrap();
        let selector_backup = selector.with_extension("original-retired-owner-test");
        std::fs::rename(&selector, &selector_backup).unwrap();
        std::fs::write(&selector, &selector_bytes).unwrap();
        assert!(
            retired.removal_data().is_err(),
            "equal bytes cannot replace the same held selector"
        );
        assert!(retired.prepare_rejoin_catalog(&mut NeverRng).is_err());
        std::fs::remove_file(&selector).unwrap();
        std::fs::rename(&selector_backup, &selector).unwrap();

        let file_name = selector.file_name().unwrap().to_str().unwrap();
        let fork = file_name
            .replace("joined-member-selected", "joined-member-header")
            .replace(".2.bin", ".2.conflict.bin");
        let fork = member_path.join(fork);
        std::fs::write(&fork, b"unresolved late record").unwrap();
        assert!(
            retired.removal_data().is_err(),
            "late governing evidence suspends the old proof"
        );
        assert_eq!(std::fs::read(&fork).unwrap(), b"unresolved late record");
        std::fs::remove_file(fork).unwrap();
        assert_eq!(retired.removal_data().unwrap(), Some(proof));
        assert!(retired.prepare_rejoin_catalog(&mut NeverRng).unwrap());
        let stage = member_path.join("chat-critical-namespaces.rejoin.stage");
        assert!(!stage.exists());
        assert!(retired.stage_rejoin_catalog(&mut NeverRng).unwrap());
        let bytes = std::fs::read(&stage).unwrap();
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert_ne!(bytes, before);
        let held_stage = stage.with_extension("held-stage-for-test");
        std::fs::rename(&stage, &held_stage).unwrap();
        std::fs::write(&stage, &bytes).unwrap();
        assert!(retired.stage_rejoin_catalog(&mut NeverRng).is_err());
        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        std::fs::remove_file(&stage).unwrap();
        std::fs::rename(&held_stage, &stage).unwrap();
        assert!(retired.stage_rejoin_catalog(&mut NeverRng).unwrap());
        drop(retired);
        wait_for_original_vault().await;

        let mut reopened = open_retired();
        timeout(Duration::from_secs(10), async {
            while !reopened.stage_rejoin_catalog(&mut NeverRng).unwrap() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a complete authenticated Stage is reused on cold open");
        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        drop(reopened);
        wait_for_original_vault().await;

        // A fresh owner has no authority to finish a short Stage write.
        let partial = &bytes[..bytes.len() / 2];
        std::fs::write(&stage, partial).unwrap();
        let mut retired = open_retired();
        timeout(Duration::from_secs(10), async {
            loop {
                match retired.stage_rejoin_catalog(&mut NeverRng) {
                    Err(_) => break,
                    Ok(false) => SystemClock.sleep(Duration::from_millis(10)).await,
                    Ok(true) => panic!("partial cold Stage claimed a completed write"),
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read(&stage).unwrap(), partial);
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        drop(retired);
        wait_for_original_vault().await;

        // Select the same complete Stage through the production writer.
        // The old mount retains only its historical proof after the rename.
        let replacement = command_value_after_busy(
            &main,
            &founder_queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
        )
        .await;
        let replacement_bytes = hex::decode(replacement.as_str().unwrap()).unwrap();
        let replacement = NativeTextInvitePacketData::decode(&replacement_bytes).unwrap();
        let now = replacement.binding().spec_data().expires_at_ms - 1;
        let catalog_lock = Arc::new(AtomicBool::new(false));
        let catalog_generation = Arc::new(AtomicU64::new(1));
        let catalog_authorized = Arc::new(AtomicU64::new(1));
        std::fs::write(&stage, &bytes).unwrap();
        let mut retired = open_retired();
        timeout(Duration::from_secs(10), async {
            while !retired.stage_rejoin_catalog(&mut NeverRng).unwrap() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let conflict = member_path.join("chat-critical-namespaces.replace.tmp");
        std::fs::write(&conflict, b"unresolved competing catalog").unwrap();
        assert!(retired.select_rejoin_catalog(&mut NeverRng).is_err());
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        std::fs::remove_file(conflict).unwrap();
        let displaced = stage.with_extension("late-stage-original");
        let admissions = std::cell::Cell::new(0);
        assert!(retired
            .select_rejoin_catalog_with_admission_for_test(&mut NeverRng, &|| {
                let count = admissions.get() + 1;
                admissions.set(count);
                // The first admission covers the original Stage. Swap its
                // name at the next admission, immediately before rename.
                if count == 2 {
                    std::fs::rename(&stage, &displaced).unwrap();
                    std::fs::write(&stage, &bytes).unwrap();
                }
                Ok(())
            })
            .is_err());
        assert_eq!(admissions.get(), 2);
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert_eq!(std::fs::read(&stage).unwrap(), bytes);
        assert_eq!(std::fs::read(&displaced).unwrap(), bytes);
        std::fs::remove_file(&stage).unwrap();
        std::fs::rename(&displaced, &stage).unwrap();
        assert!(!retired.rejoin_catalog_is_selected().unwrap());
        drop(retired);
        wait_for_original_vault().await;
        std::fs::remove_file(&stage).unwrap();
        let (mut retired, catalog_budget) = open_retired_with_ui(
            (
                catalog_generation.clone(),
                catalog_authorized.clone(),
                catalog_lock.clone(),
            ),
            false,
        );
        timeout(Duration::from_secs(10), async {
            while retired.removal_data().unwrap().is_none() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();

        assert!(retired
            .prepare_native_authentication(catalog_budget.prepare().unwrap())
            .verify(b"wrong retired vault secret")
            .is_err());
        let authentication = retired
            .prepare_native_authentication(catalog_budget.prepare().unwrap())
            .verify(SECRET.as_bytes())
            .unwrap();
        assert!(retired.matches_native_authentication_cached(&authentication));
        let mut catalog_capture = retired
            .prepare_rejoin_ui(1, catalog_budget.prepare().unwrap())
            .finish()
            .unwrap();
        let catalog_ui = retired.admit_rejoin_ui(&mut catalog_capture).unwrap();
        let (_invocation, signal) = tokio::sync::watch::channel(false);
        let caller = catcoms_rt::RequestCancellation::new(signal, None);
        let first_packet = hex::decode(invite.as_str().unwrap()).unwrap();
        let first_packet = NativeTextInvitePacketData::decode(&first_packet).unwrap();
        assert!(
            retired
                .select_rejoin_catalog_for_invite(
                    &catalog_ui,
                    &first_packet,
                    0,
                    &caller,
                    &mut NeverRng,
                )
                .is_err()
        );
        assert!(matches!(
            retired.select_rejoin_catalog_for_invite(
                &catalog_ui,
                &replacement,
                u64::MAX,
                &caller,
                &mut NeverRng,
            ),
            Err(catcoms_app::AppError::ChatV2RejoinNeedsFreshInvite)
        ));
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert!(!stage.exists());
        #[derive(Debug)]
        struct FirstStageOnly {
            path: PathBuf,
            revoked: AtomicBool,
        }
        impl FirstStageOnly {
            fn new(path: PathBuf) -> Self {
                Self {
                    path,
                    revoked: AtomicBool::new(false),
                }
            }
        }
        #[async_trait::async_trait]
        impl catcoms_rt::RequestAuthority for FirstStageOnly {
            fn authorized(&self) -> bool {
                if self.path.is_file() {
                    self.revoked.store(true, Ordering::SeqCst);
                }
                !self.revoked.load(Ordering::SeqCst)
            }
            async fn revoked(&self) {
                std::future::pending::<()>().await;
            }
        }
        // The original caller can create and sync Stage. Its authority
        // refuses the independent rename as soon as the actual name exists.
        let cancelled_after_stage = caller
            .clone()
            .with_authority(Arc::new(FirstStageOnly::new(stage.clone())));
        assert!(retired
            .select_rejoin_catalog_for_invite(
                &catalog_ui,
                &replacement,
                now,
                &cancelled_after_stage,
                &mut rng,
            )
            .is_err());
        let bytes = std::fs::read(&stage).unwrap();
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        assert_ne!(bytes, before);
        catalog_lock.store(true, Ordering::SeqCst);
        assert!(retired
            .select_rejoin_catalog_for_invite(
                &catalog_ui,
                &replacement,
                now,
                &caller,
                &mut NeverRng,
            )
            .is_err());
        catalog_generation.store(2, Ordering::SeqCst);
        catalog_authorized.store(2, Ordering::SeqCst);
        catalog_lock.store(false, Ordering::SeqCst);
        assert!(retired
            .select_rejoin_catalog_for_invite(
                &catalog_ui,
                &replacement,
                now,
                &caller,
                &mut NeverRng,
            )
            .is_err());
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        let mut next_capture = retired
            .prepare_rejoin_ui(2, catalog_budget.prepare().unwrap())
            .finish()
            .unwrap();
        let next_ui = retired.admit_rejoin_ui(&mut next_capture).unwrap();
        assert!(retired
            .select_rejoin_catalog_for_invite(&next_ui, &replacement, now, &caller, &mut NeverRng,)
            .unwrap());
        assert!(matches!(
            retired.select_rejoin_catalog_for_invite(
                &next_ui,
                &replacement,
                now,
                &caller,
                &mut NeverRng,
            ),
            Err(catcoms_app::AppError::ChatV2RejoinCatalogReopen)
        ));
        assert!(retired.select_rejoin_catalog(&mut NeverRng).unwrap());
        assert_eq!(std::fs::read(&catalog).unwrap(), bytes);
        assert!(!stage.exists());
        assert!(
            retired.removal_data().is_err(),
            "the old Current lost custody"
        );
        assert!(matches!(
            catcoms_storage::vault::acquire_vault_session(&member_path),
            Err(catcoms_storage::StorageError::VaultBusy)
        ));
        drop((next_ui, next_capture, catalog_ui, catalog_capture, retired));
        wait_for_original_vault().await;

        for relative in [
            "chat-critical-namespaces.replace.tmp",
            "chat-critical-namespaces.native-registry.seed",
            "chat-critical-namespaces.native-index3.seed",
            "chat-owner-v2/native-registry.stage",
        ] {
            let conflict = member_path.join(relative);
            assert!(conflict.parent().unwrap().is_dir());
            assert!(!conflict.exists());
            std::fs::write(&conflict, b"unresolved original work").unwrap();
            let result = NativeTextJoinedStorage::open_for_native_startup(
                &member_path,
                SECRET.as_bytes(),
                &mut NeverRng,
                boot::current_policy().unwrap(),
            );
            assert!(result.is_err(), "ID9 must refuse {relative}");
            assert_eq!(
                std::fs::read(&conflict).unwrap(),
                b"unresolved original work"
            );
            assert_eq!(std::fs::read(&catalog).unwrap(), bytes);
            std::fs::remove_file(conflict).unwrap();
        }
        let reopened = open_retired();
        assert!(!reopened.matches_native_authentication_cached(&authentication));
        drop(authentication);
        timeout(Duration::from_secs(10), async {
            loop {
                if let Some(covered) = reopened.cover_selected_rejoin_catalog().unwrap() {
                    assert_eq!(covered, *blake3::hash(&bytes).as_bytes());
                    assert_eq!(reopened.removal_data().unwrap(), Some(proof));
                    break;
                }
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("cold startup covers the original ID9 and retains only terminal A1");
        let foreign = catalog.with_extension("held-cold-rejoin-for-test");
        std::fs::rename(&catalog, &foreign).unwrap();
        std::fs::write(&catalog, &bytes).unwrap();
        assert!(reopened.cover_selected_rejoin_catalog().is_err());
        std::fs::remove_file(&catalog).unwrap();
        std::fs::rename(foreign, &catalog).unwrap();
        assert_eq!(
            reopened.cover_selected_rejoin_catalog().unwrap(),
            Some(*blake3::hash(&bytes).as_bytes())
        );
        assert_eq!(std::fs::read(&catalog).unwrap(), bytes);
        assert!(!stage.exists());
        drop(reopened);
        wait_for_original_vault().await;

        let generation = Arc::new(AtomicU64::new(1));
        let authorized = Arc::new(AtomicU64::new(1));
        let lock = Arc::new(AtomicBool::new(false));
        let atoms = || (generation.clone(), authorized.clone(), lock.clone());
        let open = || open_retired_with_ui(atoms(), false);
        let (mut retired, ui_budget) = open();
        timeout(Duration::from_secs(10), async {
            while retired.removal_data().unwrap().is_none() {
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let mut candidate = retired
            .prepare_rejoin_ui(1, ui_budget.prepare().unwrap())
            .finish()
            .unwrap();
        let old_ui = retired.admit_rejoin_ui(&mut candidate).unwrap();
        let (_live, signal) = tokio::sync::watch::channel(false);
        let caller = catcoms_rt::RequestCancellation::new(signal, None);
        let attempt = member_path.join("chat-critical-namespaces.rejoin-attempt.bin");
        let pending = member_path.join("chat-critical-namespaces.rejoin-pending.bin");
        let token = if scenario.activates_replacement() {
            joining::request_token(&replacement)
        } else {
            [95; 32]
        };
        let inputs = (&replacement, token, now);
        lock.store(true, Ordering::SeqCst);
        assert!(retired
            .cover_rejoin_pending(&old_ui, inputs, &caller, &mut NeverRng)
            .is_err());
        generation.store(2, Ordering::SeqCst);
        authorized.store(2, Ordering::SeqCst);
        lock.store(false, Ordering::SeqCst);
        assert!(retired
            .cover_rejoin_pending(&old_ui, inputs, &caller, &mut NeverRng)
            .is_err());
        assert!(!attempt.exists() && !pending.exists());
        let mut candidate = retired
            .prepare_rejoin_ui(2, ui_budget.prepare().unwrap())
            .finish()
            .unwrap();
        let ui = retired.admit_rejoin_ui(&mut candidate).unwrap();
        let saved = if scenario.activates_replacement() {
            let expired = (&replacement, token, u64::MAX);
            assert!(matches!(
                retired.cover_rejoin_pending(&ui, expired, &caller, &mut NeverRng),
                Err(catcoms_app::AppError::ChatV2RejoinNeedsFreshInvite)
            ));
            assert!(!attempt.exists() && !pending.exists());
            let before_key = caller
                .clone()
                .with_authority(Arc::new(FirstStageOnly::new(attempt.clone())));
            assert!(retired
                .cover_rejoin_pending(&ui, inputs, &before_key, &mut OsCryptoRng)
                .is_err());
            assert!(before_key.is_cancelled() && !attempt.exists() && !pending.exists());

            let (revoke, signal) = tokio::sync::watch::channel(false);
            let original = catcoms_rt::RequestCancellation::new(signal, None);
            let mut rng = RevokeAfterJournal {
                path: &attempt,
                signal: &revoke,
            };
            // The first draw after the synced Attempt follows successful
            // JoinerDevice entry. The original signed Pending must survive,
            // while this invocation can no longer receive a receipt.
            assert!(retired
                .cover_rejoin_pending(&ui, inputs, &original, &mut rng)
                .is_err());
            assert!(original.is_cancelled() && pending.is_file());
            // Authentic covered Pending retains its original request
            // even if the invitation expires before this reply is recovered.
            retired.cover_rejoin_pending(&ui, expired, &caller, &mut NeverRng)
        } else {
            retired.cover_rejoin_pending(&ui, inputs, &caller, &mut OsCryptoRng)
        }
        .unwrap()
        .unwrap();
        assert_ne!(saved.request_digest, [0; 32]);
        let attempt_bytes = std::fs::read(&attempt).unwrap();
        let pending_bytes = std::fs::read(&pending).unwrap();
        for (path, expected) in [(&attempt, &attempt_bytes), (&pending, &pending_bytes)] {
            let original = path.with_extension("held-rejoin-test");
            std::fs::rename(path, &original).unwrap();
            std::fs::write(path, expected).unwrap();
            assert!(retired
                .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
                .is_err());
            assert_eq!(&std::fs::read(path).unwrap(), expected);
            std::fs::remove_file(path).unwrap();
            std::fs::rename(original, path).unwrap();
        }
        let warm = retired
            .cover_rejoin_pending(&ui, (&replacement, token, u64::MAX), &caller, &mut NeverRng)
            .unwrap()
            .unwrap();
        assert_eq!(warm.request_digest, saved.request_digest);
        assert_eq!(warm.context, saved.context);
        drop((old_ui, ui, candidate, retired));
        wait_for_original_vault().await;

        if scenario.activates_replacement() {
            // Restore only the genuine catalog from before ID9. The two
            // files for the exact covered Pending still bind ID9 ciphertext.
            std::fs::write(&catalog, &before).unwrap();
            let (device, window, work) = member_app(member_path.clone());
            unlock_current(&device, &window, &work).await;
            let input = serde_json::json!({
                "inviteHex": hex::encode(&replacement_bytes),
                "approvedHost": "127.0.0.1",
            });
            let reply = invite_command(&window, "rejoin_server", input);
            run(&work).await;
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("a rolled-back catalog cannot select another rejoin");
            };
            assert_eq!(
                error.0,
                serde_json::json!("Rejoin did not finish. Try the same invitation again.")
            );
            assert!(!stage.exists());
            assert_eq!(std::fs::read(&catalog).unwrap(), before);
            assert_eq!(std::fs::read(&attempt).unwrap(), attempt_bytes);
            assert_eq!(std::fs::read(&pending).unwrap(), pending_bytes);
            let state = device.state::<AppState>();
            let close = register_vault_close(&state).await.unwrap();
            sources::close_server_rows(&state, &SystemClock)
                .await
                .unwrap();
            drop((close, state));
            drop((window, device));
            wait_for_original_vault().await;
            std::fs::write(&catalog, &bytes).unwrap();
        }

        let (mut reopened, ui_budget) = open();
        let mut candidate = reopened
            .prepare_rejoin_ui(2, ui_budget.prepare().unwrap())
            .finish()
            .unwrap();
        let ui = reopened.admit_rejoin_ui(&mut candidate).unwrap();
        let exact = timeout(Duration::from_secs(10), async {
            loop {
                if let Some(receipt) = reopened
                    .cover_rejoin_pending(
                        &ui,
                        (&replacement, token, u64::MAX),
                        &caller,
                        &mut NeverRng,
                    )
                    .unwrap()
                {
                    break receipt;
                }
                SystemClock.sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(exact.request_digest, saved.request_digest);
        assert_eq!(exact.context, saved.context);
        assert!(reopened
            .cover_rejoin_pending(&ui, (&replacement, [96; 32], now), &caller, &mut NeverRng,)
            .is_err());
        for path in [&attempt, &pending] {
            let original = path.with_extension("held-cold-rejoin-test");
            std::fs::rename(path, &original).unwrap();
            assert!(reopened
                .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
                .is_err());
            assert!(!path.exists());
            std::fs::rename(original, path).unwrap();
        }
        let torn = &attempt_bytes[..attempt_bytes.len() / 2];
        std::fs::write(&attempt, torn).unwrap();
        assert!(reopened
            .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
            .is_err());
        assert_eq!(std::fs::read(&attempt).unwrap(), torn);
        std::fs::write(&attempt, &attempt_bytes).unwrap();

        let partial = &pending_bytes[..pending_bytes.len() / 2];
        std::fs::write(&pending, partial).unwrap();
        assert!(reopened
            .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
            .is_err());
        assert_eq!(std::fs::read(&pending).unwrap(), partial);
        assert_eq!(std::fs::read(&attempt).unwrap(), attempt_bytes);
        assert_eq!(std::fs::read(&catalog).unwrap(), bytes);
        assert_eq!(std::fs::read(&selector).unwrap(), selector_bytes);
        std::fs::write(&pending, &pending_bytes).unwrap();
        if matches!(
            scenario,
            MembershipAfterRemove::RejoinExchange
                | MembershipAfterRemove::RejoinReceived
                | MembershipAfterRemove::RejoinWelcome
                | MembershipAfterRemove::RejoinPrefix
                | MembershipAfterRemove::RejoinIndex
        ) || scenario.activates_replacement()
        {
            let admit = |owner: &catcoms_app::store::NativeTextRemovedJoinedVault, generation| {
                let mut prepared = owner
                    .prepare_rejoin_ui(generation, ui_budget.prepare().unwrap())
                    .finish()
                    .unwrap();
                owner.admit_rejoin_ui(&mut prepared).unwrap()
            };
            let held = pending.with_extension("exchange-foreign-for-test");
            std::fs::rename(&pending, &held).unwrap();
            std::fs::write(&pending, &pending_bytes).unwrap();
            assert!(reopened
                .prepare_rejoin_exchange(admit(&reopened, 2), &replacement, token, caller.clone())
                .is_err());
            std::fs::remove_file(&pending).unwrap();
            std::fs::rename(&held, &pending).unwrap();

            let scheduler = catcoms_discovery::EndpointDialScheduler::new(Default::default());
            let host = std::net::Ipv4Addr::LOCALHOST.into();
            let old = reopened
                .prepare_rejoin_exchange(admit(&reopened, 2), &replacement, token, caller.clone())
                .unwrap()
                .expect("the original A1 listener drained");
            lock.store(true, Ordering::SeqCst);
            generation.store(3, Ordering::SeqCst);
            authorized.store(3, Ordering::SeqCst);
            lock.store(false, Ordering::SeqCst);
            assert!(old
                .connect_approved_host(&replacement, host, &scheduler)
                .await
                .is_err());
            drop(old);

            let original_received =
                member_path.join("chat-critical-namespaces.rejoin-received.bin");
            let local_ui = admit(&reopened, 3);
            let invitation = (&replacement, token);
            assert!(reopened
                .recover_rejoin_received(&local_ui, invitation, &caller, &mut NeverRng)
                .unwrap()
                .is_none());
            assert!(!original_received.exists());
            let exchange = reopened
                .prepare_rejoin_exchange(admit(&reopened, 3), &replacement, token, caller.clone())
                .unwrap()
                .unwrap();
            exchange
                .connect_approved_host(&replacement, host, &scheduler)
                .await
                .unwrap();
            let delivery = timeout(Duration::from_secs(45), exchange.receive())
                .await
                .expect("the original founder answers A2 over its TCP listener")
                .unwrap();
            assert_eq!(delivery.request_digest_data(), saved.request_digest);
            assert!(delivery.is_for_original_cached(&reopened));
            assert_eq!(reopened.removal_data().unwrap(), Some(proof));
            assert_eq!(std::fs::read(&catalog).unwrap(), bytes);
            assert_eq!(std::fs::read(&pending).unwrap(), pending_bytes);

            if scenario != MembershipAfterRemove::RejoinExchange {
                use catcoms_app::store::NativeTextRejoinWelcomeStatus;
                let receipt = delivery
                    .cover(&mut reopened, invitation, &mut OsCryptoRng)
                    .unwrap();
                assert_eq!(receipt.request_digest, saved.request_digest);
                assert_ne!(receipt.delivery_digest, [0; 32]);
                let raw = std::fs::read(&original_received).unwrap();
                let renamed = original_received.with_extension("received-for-test");
                std::fs::rename(&original_received, &renamed).unwrap();
                std::fs::write(&original_received, &raw).unwrap();
                assert!(reopened
                    .recover_rejoin_received(&local_ui, invitation, &caller, &mut NeverRng)
                    .is_err());
                std::fs::remove_file(&original_received).unwrap();
                std::fs::rename(&renamed, &original_received).unwrap();
                assert_eq!(
                    reopened
                        .recover_rejoin_received(&local_ui, invitation, &caller, &mut NeverRng)
                        .unwrap(),
                    Some(receipt),
                );
                let welcome = if matches!(
                    scenario,
                    MembershipAfterRemove::RejoinWelcome
                        | MembershipAfterRemove::RejoinPrefix
                        | MembershipAfterRemove::RejoinIndex
                ) || scenario.activates_replacement()
                {
                    let result = if scenario.activates_replacement() {
                        let (revoke, signal) = tokio::sync::watch::channel(false);
                        let original = catcoms_rt::RequestCancellation::new(signal, None);
                        let entry =
                            member_path.join("chat-critical-namespaces.rejoin-welcome-attempt.bin");
                        let outcome =
                            member_path.join("chat-critical-namespaces.rejoin-outcome.bin");
                        let before_sdk = caller
                            .clone()
                            .with_authority(Arc::new(FirstStageOnly::new(entry.clone())));
                        assert!(reopened
                            .cover_rejoin_welcome(
                                &local_ui,
                                invitation,
                                &before_sdk,
                                &mut OsCryptoRng
                            )
                            .is_err());
                        assert!(before_sdk.is_cancelled() && !entry.exists() && !outcome.exists());
                        let mut rng = RevokeAfterJournal {
                            path: &entry,
                            signal: &revoke,
                        };
                        // Outcome sealing is the first draw after the synced
                        // entry and successful Welcome SDK call.
                        assert!(reopened
                            .cover_rejoin_welcome(&local_ui, invitation, &original, &mut rng)
                            .is_err());
                        assert!(original.is_cancelled());
                        assert!(outcome.is_file());
                        reopened.cover_rejoin_welcome(&local_ui, invitation, &caller, &mut NeverRng)
                    } else {
                        reopened.cover_rejoin_welcome(
                            &local_ui,
                            invitation,
                            &caller,
                            &mut OsCryptoRng,
                        )
                    };
                    let NativeTextRejoinWelcomeStatus::Covered(result) = result.unwrap() else {
                        panic!("the exact covered delivery enters one Welcome");
                    };
                    assert_eq!(result.request_digest, receipt.request_digest);
                    assert_eq!(result.epoch, 3);
                    assert_eq!(
                        reopened
                            .cover_rejoin_welcome(&local_ui, invitation, &caller, &mut NeverRng)
                            .unwrap(),
                        NativeTextRejoinWelcomeStatus::Covered(result),
                    );
                    assert_eq!(reopened.removal_data().unwrap(), Some(proof));
                    Some(result)
                } else {
                    None
                };
                let prefix_path =
                    member_path.join("chat-critical-namespaces.rejoin-initial-prefix.bin");
                let covered_prefix = if matches!(
                    scenario,
                    MembershipAfterRemove::RejoinPrefix | MembershipAfterRemove::RejoinIndex,
                ) || scenario.activates_replacement()
                {
                    let result = reopened
                        .cover_rejoin_prefix(&local_ui, invitation, &caller, &mut OsCryptoRng)
                        .unwrap()
                        .unwrap();
                    let (head, active, epoch) = result.registration.selected_data();
                    assert_eq!(epoch, 3);
                    assert_eq!(head, welcome.unwrap().header);
                    assert_ne!(active, proof.1);
                    let original = std::fs::read(&prefix_path).unwrap();
                    let saved_file = prefix_path.with_extension("prefix-role-for-test");
                    std::fs::rename(&prefix_path, &saved_file).unwrap();
                    std::fs::write(&prefix_path, &original).unwrap();
                    assert!(reopened
                        .cover_rejoin_prefix(&local_ui, invitation, &caller, &mut NeverRng)
                        .is_err());
                    std::fs::remove_file(&prefix_path).unwrap();
                    std::fs::rename(saved_file, &prefix_path).unwrap();
                    let same = reopened
                        .cover_rejoin_prefix(&local_ui, invitation, &caller, &mut NeverRng)
                        .unwrap()
                        .unwrap();
                    assert_eq!(same.history_fingerprint, result.history_fingerprint);
                    assert_eq!(reopened.removal_data().unwrap(), Some(proof));
                    Some((result, original))
                } else {
                    None
                };
                let index_path =
                    member_path.join("chat-critical-namespaces.rejoin-native-index.bin");
                let covered_index = if scenario == MembershipAfterRemove::RejoinIndex
                    || scenario.activates_replacement()
                {
                    let installed = reopened
                        .cover_rejoin_index(&local_ui, invitation, &caller, &mut OsCryptoRng)
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        installed.prefix_fingerprint,
                        covered_prefix.as_ref().unwrap().0.history_fingerprint,
                    );
                    let retired_id = joined["server"]
                        .as_u64()
                        .or_else(|| joined["server"].as_str()?.parse().ok())
                        .expect("the original join returns a numeric native row");
                    assert!(installed.row.id > retired_id);
                    let raw = std::fs::read(&index_path).unwrap();
                    let held = index_path.with_extension("held-index-for-test");
                    std::fs::rename(&index_path, &held).unwrap();
                    std::fs::write(&index_path, &raw).unwrap();
                    assert!(reopened
                        .cover_rejoin_index(&local_ui, invitation, &caller, &mut NeverRng)
                        .is_err());
                    std::fs::remove_file(&index_path).unwrap();
                    std::fs::rename(&held, &index_path).unwrap();
                    assert_eq!(
                        reopened
                            .cover_rejoin_index(&local_ui, invitation, &caller, &mut NeverRng)
                            .unwrap(),
                        Some(installed),
                    );
                    assert_eq!(reopened.removal_data().unwrap(), Some(proof));
                    Some((installed, raw))
                } else {
                    None
                };
                drop((local_ui, ui, candidate, reopened));
                wait_for_original_vault().await;

                let (mut cold, ui_budget) = open_retired_with_ui(atoms(), covered_index.is_some());
                timeout(Duration::from_secs(10), async {
                    while cold.removal_data().unwrap().is_none() {
                        SystemClock.sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
                let mut capture = cold
                    .prepare_rejoin_ui(3, ui_budget.prepare().unwrap())
                    .finish()
                    .unwrap();
                let ui = cold.admit_rejoin_ui(&mut capture).unwrap();
                if let Some((expected, raw)) = covered_index {
                    let half = &raw[..raw.len() / 2];
                    std::fs::write(&index_path, half).unwrap();
                    assert!(cold
                        .recover_rejoin_index(&ui, &caller, &mut NeverRng)
                        .is_err());
                    assert_eq!(std::fs::read(&index_path).unwrap(), half);
                    std::fs::write(&index_path, &raw).unwrap();

                    let prefix = prefix_path.with_extension("held-prefix-for-test");
                    std::fs::rename(&prefix_path, &prefix).unwrap();
                    assert!(cold
                        .recover_rejoin_index(&ui, &caller, &mut NeverRng)
                        .is_err());
                    assert!(!prefix_path.exists());
                    assert_eq!(std::fs::read(&index_path).unwrap(), raw);
                    std::fs::rename(&prefix, &prefix_path).unwrap();

                    assert_eq!(
                        cold.recover_rejoin_index(&ui, &caller, &mut NeverRng)
                            .unwrap(),
                        Some(expected),
                    );
                    assert_eq!(
                        cold.recover_rejoin_index(&ui, &caller, &mut NeverRng)
                            .unwrap(),
                        Some(expected),
                    );
                    assert_eq!(cold.removal_data().unwrap(), Some(proof));
                    assert_eq!(std::fs::read(&index_path).unwrap(), raw);
                    drop((ui, capture, cold));
                    wait_for_original_vault().await;
                    if let Some(proof) = &rejoin_archive {
                        let state = founder.state::<AppState>();
                        let close = register_vault_close(&state).await.unwrap();
                        sources::close_server_rows(&state, &SystemClock)
                            .await
                            .unwrap();
                        drop((close, state));
                        verify_rejoined_archive_offline(
                            &member_path,
                            old_port.get(),
                            expected.row.id,
                            proof,
                        )
                        .await;
                        return;
                    }
                    if scenario.activates_replacement() {
                        // Put back the real pre-ID9 catalog and park the three
                        // original Remove files. A2's surviving Index must
                        // prevent this partial rollback from restoring A1.
                        let name = selector.file_name().unwrap().to_str().unwrap();
                        let roles = [
                            selector.clone(),
                            selector.with_file_name(
                                name.replace("joined-member-selected", "joined-member-add"),
                            ),
                            selector.with_file_name(
                                name.replace("joined-member-selected", "joined-member-header")
                                    .replace(".2.bin", ".2.first.bin"),
                            ),
                        ];
                        let parked = roles
                            .each_ref()
                            .map(|role| role.with_extension("rollback-for-test"));
                        for (role, saved) in roles.iter().zip(&parked) {
                            std::fs::rename(role, saved).unwrap();
                        }
                        std::fs::write(&catalog, &before).unwrap();
                        assert_eq!(
                            removed_response(member_path.clone()).await,
                            serde_json::json!("Could not unlock the existing Chat V2 vault."),
                        );
                        wait_for_original_vault().await;
                        assert_eq!(std::fs::read(&index_path).unwrap(), raw);
                        std::fs::write(&catalog, &bytes).unwrap();
                        for (role, saved) in roles.iter().zip(&parked) {
                            std::fs::rename(saved, role).unwrap();
                        }
                        // The predecessor gate needs the fully retired, direct A2 before any
                        // linked review write. It stages the three boundaries in separate copies.
                        if scenario == MembershipAfterRemove::RejoinLinkedPredecessor {
                            wait_for_original_vault().await;
                            linked_rejoin_predecessor::export(
                                &member_path,
                                &caller,
                                expected.row.id,
                            );
                            return;
                        }
                        let intervening = if matches!(
                            scenario,
                            MembershipAfterRemove::RejoinLinkedAfterAdd
                                | MembershipAfterRemove::RejoinLinkedLive
                        ) {
                            let before = covered_prefix.as_ref().unwrap().0.registration;
                            let addition = select_intervening_rejoin_add(
                                scenario,
                                (&member_path, root.path().join("newcomer")),
                                (&main, &founder_queue, &found),
                                (expected.row.id, before, &replacement_bytes),
                            )
                            .await;
                            wait_for_original_vault().await;
                            Some(addition)
                        } else {
                            None
                        };
                        let mut review = if linked_review {
                            Some(
                                prepare_linked_review_fixture(
                                    &member_path,
                                    &caller,
                                    scenario == MembershipAfterRemove::RejoinLinkedStage,
                                )
                                .await,
                            )
                        } else {
                            None
                        };
                        check_active_rejoin(
                            member_path.clone(),
                            old_port.get(),
                            (&main, &founder_queue, &found),
                            (&joined, Some(expected.row.id), &replacement_bytes),
                            (
                                scenario,
                                review.as_mut().and_then(|prepared| prepared.staged.take()),
                            ),
                            intervening.as_ref(),
                        )
                        .await;
                        if let Some(addition) = intervening {
                            addition.require_exact_files();
                        }
                        if let Some(review) = review {
                            for (path, bytes) in review.fixed {
                                assert_eq!(std::fs::read(path).unwrap(), bytes);
                            }
                        }
                    }
                    return;
                }
                let replay = cold
                    .cover_rejoin_pending(
                        &ui,
                        (&replacement, token, u64::MAX),
                        &caller,
                        &mut NeverRng,
                    )
                    .unwrap()
                    .unwrap();
                assert_eq!(replay.request_digest, saved.request_digest);
                if welcome.is_some() {
                    let backup = original_received.with_extension("missing-received-for-test");
                    let sdk =
                        member_path.join("chat-critical-namespaces.rejoin-welcome-attempt.bin");
                    let outcome = member_path.join("chat-critical-namespaces.rejoin-outcome.bin");
                    let before = (
                        std::fs::read(&sdk).unwrap(),
                        std::fs::read(&outcome).unwrap(),
                    );
                    std::fs::rename(&original_received, &backup).unwrap();
                    assert!(cold
                        .recover_rejoin_received(&ui, invitation, &caller, &mut NeverRng)
                        .is_err());
                    assert!(!original_received.exists());
                    assert_eq!(std::fs::read(sdk).unwrap(), before.0);
                    assert_eq!(std::fs::read(outcome).unwrap(), before.1);
                    std::fs::rename(&backup, &original_received).unwrap();
                }
                let partial = &raw[..raw.len() / 2];
                std::fs::write(&original_received, partial).unwrap();
                assert!(cold
                    .recover_rejoin_received(&ui, invitation, &caller, &mut NeverRng)
                    .is_err());
                assert_eq!(std::fs::read(&original_received).unwrap(), partial);
                std::fs::write(&original_received, &raw).unwrap();
                assert_eq!(
                    cold.recover_rejoin_received(&ui, invitation, &caller, &mut NeverRng)
                        .unwrap(),
                    Some(receipt),
                );
                assert_eq!(std::fs::read(&original_received).unwrap(), raw);
                assert_eq!(cold.removal_data().unwrap(), Some(proof));
                if let Some(result) = welcome {
                    assert_eq!(
                        cold.recover_rejoin_welcome(&ui, invitation, &caller, &mut NeverRng)
                            .unwrap(),
                        NativeTextRejoinWelcomeStatus::Covered(result),
                    );
                    assert_eq!(cold.removal_data().unwrap(), Some(proof));
                }
                if let Some((covered, original)) = covered_prefix {
                    let partial = &original[..original.len() / 2];
                    std::fs::write(&prefix_path, partial).unwrap();
                    assert!(cold
                        .cover_rejoin_prefix(&ui, invitation, &caller, &mut NeverRng)
                        .is_err());
                    assert_eq!(std::fs::read(&prefix_path).unwrap(), partial);
                    std::fs::write(&prefix_path, &original).unwrap();
                    let recovered = cold
                        .cover_rejoin_prefix(&ui, invitation, &caller, &mut NeverRng)
                        .unwrap()
                        .unwrap();
                    assert_eq!(recovered.registration, covered.registration);
                    assert_eq!(recovered.history_fingerprint, covered.history_fingerprint);
                    assert_eq!(std::fs::read(&prefix_path).unwrap(), original);
                }
                drop((ui, capture, cold));
                wait_for_original_vault().await;

                if scenario == MembershipAfterRemove::RejoinWelcome {
                    let sdk_attempt =
                        member_path.join("chat-critical-namespaces.rejoin-welcome-attempt.bin");
                    let sdk_outcome =
                        member_path.join("chat-critical-namespaces.rejoin-outcome.bin");
                    let attempt_frame = std::fs::read(&sdk_attempt).unwrap();
                    let held_outcome = sdk_outcome.with_extension("held-outcome-for-test");
                    std::fs::rename(&sdk_outcome, &held_outcome).unwrap();
                    let (mut held, paid) = open();
                    timeout(Duration::from_secs(10), async {
                        while held.removal_data().unwrap().is_none() {
                            SystemClock.sleep(Duration::from_millis(10)).await;
                        }
                    })
                    .await
                    .unwrap();
                    let mut capture = held
                        .prepare_rejoin_ui(3, paid.prepare().unwrap())
                        .finish()
                        .unwrap();
                    let ui = held.admit_rejoin_ui(&mut capture).unwrap();
                    held.cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        held.recover_rejoin_received(&ui, invitation, &caller, &mut NeverRng)
                            .unwrap(),
                        Some(receipt),
                    );
                    assert_eq!(
                        held.recover_rejoin_welcome(&ui, invitation, &caller, &mut NeverRng)
                            .unwrap(),
                        NativeTextRejoinWelcomeStatus::Held,
                    );
                    assert_eq!(std::fs::read(&sdk_attempt).unwrap(), attempt_frame);
                    assert!(!sdk_outcome.exists());
                    std::fs::rename(&held_outcome, &sdk_outcome).unwrap();
                    drop((ui, capture, held));
                    wait_for_original_vault().await;
                }

                let held_attempt = attempt.with_extension("rejoin-attempt-held-for-test");
                let held_pending = pending.with_extension("rejoin-pending-held-for-test");
                std::fs::rename(&attempt, &held_attempt).unwrap();
                std::fs::rename(&pending, &held_pending).unwrap();
                let (mut orphaned, ui_budget) = open();
                timeout(Duration::from_secs(10), async {
                    while orphaned.removal_data().unwrap().is_none() {
                        SystemClock.sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
                let mut capture = orphaned
                    .prepare_rejoin_ui(3, ui_budget.prepare().unwrap())
                    .finish()
                    .unwrap();
                let ui = orphaned.admit_rejoin_ui(&mut capture).unwrap();
                assert!(orphaned
                    .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
                    .is_err());
                assert!(!attempt.exists() && !pending.exists());
                assert_eq!(std::fs::read(&original_received).unwrap(), raw);
                std::fs::rename(&held_attempt, &attempt).unwrap();
                std::fs::rename(&held_pending, &pending).unwrap();
                assert_eq!(
                    orphaned
                        .cover_rejoin_pending(&ui, inputs, &caller, &mut NeverRng)
                        .unwrap()
                        .unwrap()
                        .request_digest,
                    saved.request_digest,
                );
                drop((ui, capture, orphaned));
            } else {
                lock.store(true, Ordering::SeqCst);
                assert!(!delivery.is_for_original_cached(&reopened));
                drop((delivery, local_ui, ui, candidate, reopened));
            }
            wait_for_original_vault().await;
            let founder_state = founder.state::<AppState>();
            let close = register_vault_close(&founder_state).await.unwrap();
            sources::close_server_rows(&founder_state, &SystemClock)
                .await
                .unwrap();
            drop((close, founder_state));
            return;
        }
        drop((ui, candidate, reopened));
        wait_for_original_vault().await;
    }

    // The selected Remove is already on disk. A different application
    // instance must use the original founder identity to mint its next invite.
    let founder_state = founder.state::<AppState>();
    let close = register_vault_close(&founder_state).await.unwrap();
    sources::close_server_rows(&founder_state, &SystemClock)
        .await
        .unwrap();
    drop((close, founder_state));
    drop((main, founder));

    let mint_args =
        serde_json::json!({"server": found["server"], "expectedContext": found["context"]});
    let (reopened, main, queue) = app(founder_path.clone(), None, true);
    unlock_current(&reopened, &main, &queue).await;
    let review_marker = founder_path.join("chat-critical-namespaces.review-hold.marker");
    let review_cover =
        std::fs::read(&review_marker).expect("cold founder provisions review storage");
    assert_eq!(review_cover.len(), 32);
    let decision_marker = founder_path.join("chat-critical-namespaces.review-decision.marker");
    let decision_head = founder_path
        .join("chat-v2-review-decisions")
        .join("head.current");
    let review_catalog = founder_path.join("chat-critical-namespaces.bin");
    let decision_cover = std::fs::read(&decision_marker).expect("startup covers both declarations");
    let decision_empty = std::fs::read(&decision_head).expect("startup covers the empty head");
    assert_eq!(decision_cover.len(), 32);
    assert_eq!(decision_empty.len(), 32);
    let selected_catalog = std::fs::read(&review_catalog).unwrap();
    let mut held = serde_json::json!({
        "server": found["server"], "channel": found["channel"], "expectedContext": found["context"],
        "heldAfter": null, "limit": 2,
    });
    let empty = command_value_after_busy(
        &main,
        &queue,
        "get_message_page",
        history::BUSY,
        held.clone(),
    )
    .await;
    assert_eq!(
        empty,
        serde_json::json!({
            "backend": "text-v2", "scope": "selected-held-posts", "items": [],
            "next": null, "unavailable": 0,
        })
    );
    held["heldAfter"] = serde_json::json!("93".repeat(32));
    refused(command_after_busy(&main, &queue, "get_message_page", history::BUSY, held).await);
    if let Some(history) = &retained_history {
        check_retained_removal_history(&main, &queue, &found, history).await;
        check_reply_to_removed_author(&main, &queue, &found, &history.visible, 92).await;
    }
    async fn mint(
        window: &tauri::WebviewWindow<MockRuntime>,
        queue: &Queue,
        args: &serde_json::Value,
    ) -> serde_json::Value {
        command_value_after_busy(
            window,
            queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            args.clone(),
        )
        .await
    }
    let cold = mint(&main, &queue, &mint_args).await;
    let warm_bytes = hex::decode(invite.as_str().unwrap()).unwrap();
    let cold_bytes = hex::decode(cold.as_str().unwrap()).unwrap();
    let warm = NativeTextInvitePacketData::decode(&warm_bytes).unwrap();
    let next = NativeTextInvitePacketData::decode(&cold_bytes).unwrap();
    let warm_binding = warm.binding().spec_data();
    let next_binding = next.binding().spec_data();
    assert!(next_binding.anchor == warm_binding.anchor);
    assert_eq!(next_binding.inviter, warm_binding.inviter);
    assert_ne!(next_binding.nonce, warm_binding.nonce);
    assert_eq!(next.policy_bytes(), warm.policy_bytes());
    assert_eq!(next.reservation_bytes(), warm.reservation_bytes());
    assert_eq!(
        mint(&main, &queue, &mint_args).await,
        cold,
        "same selected parent and token"
    );
    let state = reopened.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
    drop((main, reopened));

    let (reopened, main, queue) = app(founder_path.clone(), None, true);
    unlock_current(&reopened, &main, &queue).await;
    assert_eq!(
        mint(&main, &queue, &mint_args).await,
        cold,
        "cold replay returns the exact original packet"
    );
    assert_eq!(std::fs::read(review_marker).unwrap(), review_cover);
    assert_eq!(std::fs::read(decision_marker).unwrap(), decision_cover);
    assert_eq!(std::fs::read(decision_head).unwrap(), decision_empty);
    assert_eq!(std::fs::read(review_catalog).unwrap(), selected_catalog);
    if join_after_restart {
        fn archive_paths(dir: &std::path::Path) -> std::collections::BTreeSet<std::path::PathBuf> {
            std::fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("h-") && name.ends_with(".bin"))
                })
                .collect()
        }

        fn group_directory(dir: &std::path::Path, depth: usize) -> Option<std::path::PathBuf> {
            assert!(depth < 12, "isolated fixture tree");
            if dir.join("text.add.response.v2").is_file() && dir.join("head.bin").is_file() {
                return Some(dir.to_owned());
            }
            std::fs::read_dir(dir).unwrap().find_map(|entry| {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    group_directory(&entry.path(), depth + 1)
                } else {
                    None
                }
            })
        }
        let before = if repair_staged_add {
            use catcoms_storage::kept::session_id;
            let directory = group_directory(&founder_path, 0).expect("governed founder directory");
            let head = directory.join("head.bin");
            let parent_id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
            let archives = archive_paths(&directory);
            Some((
                directory,
                std::fs::read(&head).unwrap(),
                parent_id,
                archives,
            ))
        } else {
            None
        };
        let successor_path = root.path().join("successor");
        let (successor, window, successor_queue) = app(successor_path.clone(), None, true);
        unlock_current(&successor, &window, &successor_queue).await;
        let join_args = serde_json::json!({
            "inviteHex": cold, "approvedHost": "127.0.0.1", "displayName": "Successor",
            "serverName": "Recovered group", "isDm": false, "allowSwitchboards": false,
        });
        let mut original_pending = None;
        let (reopened, main, queue) = if scenario == MembershipAfterRemove::ReservedAdd {
            use catcoms_storage::kept::session_id;
            let directory = group_directory(&founder_path, 0).unwrap();
            let head = directory.join("head.bin");
            let parent = std::fs::read(&head).unwrap();
            let id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
            let state = reopened.state::<AppState>();
            let probe = Arc::new(FirstJoinRefusalProbe {
                cut: FirstJoinRefusalCut::LaterReserved,
                reached: Notify::new(),
            });
            *state.native_text.first_join_refusal.lock().unwrap() = Some(probe.clone());
            let rejected = command_after_busy(
                &window,
                &successor_queue,
                "join_server",
                joining::BUSY,
                join_args.clone(),
            )
            .await;
            refused(rejected);
            timeout(Duration::from_secs(5), probe.reached.notified())
                .await
                .unwrap();
            let pending = successor_path.join("chat-critical-namespaces.joined-pending.bin");
            original_pending = Some((pending.clone(), std::fs::read(&pending).unwrap()));
            let request = std::fs::read_dir(&directory)
                .unwrap()
                .find_map(|entry| {
                    let entry = entry.unwrap();
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with("text.add.request.v2.next."))
                        .then(|| entry.path())
                })
                .expect("the original later Add reservation request");
            let suffix = request
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .strip_prefix("text.add.request.v2.next.")
                .unwrap();
            let fence = directory.join(format!("text.wal.stage.v1.next.{suffix}"));
            let entry = directory.join(format!("text.add.sdk-entry.v2.next.{suffix}"));
            let competing = directory.join(format!("text.remove.sdk-entry.v1.next.{suffix}"));
            assert!(fence.is_file() && request.is_file() && !entry.exists());
            let close = register_vault_close(&state).await.unwrap();
            sources::close_server_rows(&state, &SystemClock)
                .await
                .unwrap();
            drop((close, state));
            drop((main, reopened));
            wait_for_first_add_vault_release(&founder_path).await;

            let exact_fence = std::fs::read(&fence).unwrap();
            let exact_request = std::fs::read(&request).unwrap();
            std::fs::write(&competing, []).unwrap();
            {
                let (blocked, main, queue) = app(founder_path.clone(), None, true);
                let unlock = invoke(&main, "1", SECRET);
                run(&queue).await;
                refused(unlock.await.unwrap());
                let state = blocked.state::<AppState>();
                assert!(state.store.lock().await.is_none());
                assert!(state.servers.lock().await.is_empty());
            }
            assert_eq!(std::fs::read(&fence).unwrap(), exact_fence);
            assert_eq!(std::fs::read(&request).unwrap(), exact_request);
            assert_eq!(std::fs::read(&competing).unwrap(), b"");
            std::fs::remove_file(competing).unwrap();
            wait_for_first_add_vault_release(&founder_path).await;
            let (recovered, main, queue) = app(founder_path.clone(), None, true);
            unlock_current(&recovered, &main, &queue).await;
            assert_eq!(std::fs::read(&head).unwrap(), parent);
            assert_eq!(
                session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
                id
            );
            assert!(!fence.exists() && !request.exists() && !entry.exists());
            (recovered, main, queue)
        } else if let Some((directory, parent, parent_id, prior_archives)) = before {
            use catcoms_storage::kept::session_id;
            let state = reopened.state::<AppState>();
            let probe = Arc::new(FirstJoinRefusalProbe {
                cut: FirstJoinRefusalCut::Staged {
                    archive_covered: true,
                },
                reached: Notify::new(),
            });
            *state.native_text.first_join_refusal.lock().unwrap() = Some(probe.clone());
            let rejected = command_after_busy(
                &window,
                &successor_queue,
                "join_server",
                joining::BUSY,
                join_args.clone(),
            )
            .await;
            refused(rejected);
            timeout(Duration::from_secs(5), probe.reached.notified())
                .await
                .unwrap();

            let pending = successor_path.join("chat-critical-namespaces.joined-pending.bin");
            original_pending = Some((pending.clone(), std::fs::read(&pending).unwrap()));
            let close = register_vault_close(&state).await.unwrap();
            sources::close_server_rows(&state, &SystemClock)
                .await
                .unwrap();
            drop((close, state));
            drop((main, reopened));
            wait_for_first_add_vault_release(&founder_path).await;

            let head = directory.join("head.bin");
            let response = std::fs::read_dir(&directory)
                .unwrap()
                .find_map(|entry| {
                    let entry = entry.unwrap();
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with("text.add.response.v2.next."))
                        .then(|| entry.path())
                })
                .expect("the original covered later Add response");
            let name = response.file_name().unwrap().to_str().unwrap();
            let stage =
                directory.join(name.replacen("text.add.response.v2", "text.add.head-stage.v2", 1));
            let child = std::fs::read(&stage).unwrap();
            let staged_id = session_id(&std::fs::File::open(&stage).unwrap()).unwrap();
            let archives = archive_paths(&directory);
            let created: Vec<_> = archives.difference(&prior_archives).collect();
            assert_eq!(created.len(), 1, "the exact later Add archive");
            let archive = created[0];
            let archived = std::fs::read(archive).unwrap();
            let archive_id = session_id(&std::fs::File::open(archive).unwrap()).unwrap();
            assert_ne!(child, parent);
            assert_eq!(std::fs::read(&head).unwrap(), parent);
            assert_eq!(
                session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
                parent_id
            );
            let parked = response.with_extension("held-response");
            std::fs::rename(&response, &parked).unwrap();
            {
                let (blocked, main, queue) = app(founder_path.clone(), None, true);
                let reply = invoke(&main, "1", SECRET);
                run(&queue).await;
                refused(reply.await.unwrap());
                let state = blocked.state::<AppState>();
                assert!(state.store.lock().await.is_none());
                assert!(state.servers.lock().await.is_empty());
            }
            wait_for_first_add_vault_release(&founder_path).await;
            assert_eq!(std::fs::read(&head).unwrap(), parent);
            assert_eq!(
                session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
                parent_id
            );
            assert_eq!(std::fs::read(&stage).unwrap(), child);
            assert_eq!(
                session_id(&std::fs::File::open(&stage).unwrap()).unwrap(),
                staged_id
            );
            assert!(!response.exists());
            std::fs::rename(parked, &response).unwrap();
            let original_response = std::fs::read(&response).unwrap();
            let copy =
                directory.join(name.replacen("text.add.response.v2", "text.add.output-pair.v1", 1));
            let raw =
                directory.join(name.replacen("text.add.response.v2", "text.add.raw-welcome.v2", 1));
            let original_raw = std::fs::read(&raw).unwrap();
            let raw_identity = session_id(&std::fs::File::open(&raw).unwrap()).unwrap();
            let mut copy_identity = None;
            let mut response_identity = None;
            if matches!(
                scenario,
                MembershipAfterRemove::ResponseOnlyAdd
                    | MembershipAfterRemove::RawWelcomeAdd
                    | MembershipAfterRemove::PartialResponseAdd
            ) {
                // Recreate a cut before either canonical output.
                std::fs::remove_file(&stage).unwrap();
                std::fs::remove_file(archive).unwrap();
                assert!(!copy.exists());
                if scenario == MembershipAfterRemove::RawWelcomeAdd {
                    std::fs::remove_file(&response).unwrap();
                    let mut damaged = original_raw.clone();
                    let last = damaged.last_mut().unwrap();
                    *last ^= 1;
                    std::fs::write(&raw, &damaged).unwrap();
                    assert_cold_founder_startup_refused(&founder_path).await;
                    assert_eq!(std::fs::read(&head).unwrap(), parent);
                    assert_eq!(std::fs::read(&raw).unwrap(), damaged);
                    assert!(!copy.exists() && !stage.exists() && !response.exists());
                    std::fs::write(&raw, &original_raw).unwrap();
                } else if scenario == MembershipAfterRemove::PartialResponseAdd {
                    let mut pair = child.clone();
                    pair.extend_from_slice(&archived);
                    std::fs::write(&copy, &pair).unwrap();
                    let prefix = &original_response[..original_response.len() / 2];
                    let mut conflicting = prefix.to_vec();
                    conflicting[0] ^= 1;
                    std::fs::write(&response, &conflicting).unwrap();
                    let hold_response =
                        session_id(&std::fs::File::open(&response).unwrap()).unwrap();
                    let hold_copy = session_id(&std::fs::File::open(&copy).unwrap()).unwrap();
                    assert_cold_founder_startup_refused(&founder_path).await;
                    assert_eq!(std::fs::read(&head).unwrap(), parent);
                    assert_eq!(std::fs::read(&response).unwrap(), conflicting);
                    assert_eq!(std::fs::read(&copy).unwrap(), pair);
                    assert!(!stage.exists() && !archive.exists());
                    std::fs::write(&response, prefix).unwrap();
                    response_identity = Some(hold_response);
                    copy_identity = Some(hold_copy);
                }
            } else if scenario == MembershipAfterRemove::PartialOutputsAdd {
                // The copy had already been covered. Both named outputs
                // must be finished from its exact prefixes after reopen.
                let mut pair = child.clone();
                pair.extend_from_slice(&archived);
                std::fs::write(&copy, &pair).unwrap();
                std::fs::write(&stage, &child[..child.len() / 2]).unwrap();
                let mut bad_prefix = archived[..archived.len() / 2].to_vec();
                bad_prefix[0] ^= 1;
                std::fs::write(archive, &bad_prefix).unwrap();
                {
                    let (blocked, main, queue) = app(founder_path.clone(), None, true);
                    let reply = invoke(&main, "1", SECRET);
                    run(&queue).await;
                    refused(reply.await.unwrap());
                    let state = blocked.state::<AppState>();
                    assert!(state.store.lock().await.is_none());
                    assert!(state.servers.lock().await.is_empty());
                }
                wait_for_first_add_vault_release(&founder_path).await;
                assert_eq!(std::fs::read(&head).unwrap(), parent);
                assert_eq!(std::fs::read(&stage).unwrap(), &child[..child.len() / 2]);
                assert_eq!(std::fs::read(archive).unwrap(), bad_prefix);
                assert_eq!(std::fs::read(&copy).unwrap(), pair);
                std::fs::write(archive, &archived[..archived.len() / 2]).unwrap();
                copy_identity = Some(session_id(&std::fs::File::open(&copy).unwrap()).unwrap());
            }

            let (recovered, main, queue) = app(founder_path.clone(), None, true);
            unlock_current(&recovered, &main, &queue).await;
            assert!(!stage.exists());
            let covered = std::fs::read(&response).unwrap();
            if scenario == MembershipAfterRemove::RawWelcomeAdd {
                assert_eq!(covered.len(), original_response.len());
            } else {
                assert_eq!(covered, original_response);
            }
            assert_eq!(std::fs::read(&raw).unwrap(), original_raw);
            assert_eq!(
                session_id(&std::fs::File::open(&raw).unwrap()).unwrap(),
                raw_identity
            );
            if matches!(
                scenario,
                MembershipAfterRemove::ResponseOnlyAdd | MembershipAfterRemove::RawWelcomeAdd
            ) {
                assert!(copy.is_file());
                assert_ne!(std::fs::read(&head).unwrap(), parent);
            } else {
                assert_eq!(std::fs::read(&head).unwrap(), child);
                assert_eq!(std::fs::read(archive).unwrap(), archived);
                if let Some(original) = copy_identity {
                    assert_eq!(
                        session_id(&std::fs::File::open(&copy).unwrap()).unwrap(),
                        original
                    );
                }
                if let Some(original) = response_identity {
                    assert_eq!(
                        session_id(&std::fs::File::open(&response).unwrap()).unwrap(),
                        original
                    );
                } else {
                    assert_eq!(
                        session_id(&std::fs::File::open(archive).unwrap()).unwrap(),
                        archive_id
                    );
                    assert_eq!(
                        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
                        staged_id
                    );
                }
            }
            (recovered, main, queue)
        } else {
            (reopened, main, queue)
        };
        let request = invite_command(&window, "join_server", join_args);
        timeout(Duration::from_secs(45), run(&successor_queue))
            .await
            .expect("the fresh Add runs over the recovered founder TCP listener");
        let joined = found_value(request.await.unwrap());
        assert!(joined["server"].is_number());
        if let Some((pending, original)) = original_pending {
            assert_eq!(std::fs::read(pending).unwrap(), original);
        }
        let new_roster = command_value_after_busy(
            &main,
            &queue,
            "get_native_chat_members",
            membership::BUSY,
            mint_args.clone(),
        )
        .await;
        let live = new_roster["members"].as_array().unwrap();
        assert_eq!(live.len(), 2, "founder and the new Admission only");
        assert!(live
            .iter()
            .all(|entry| entry["admission"] != admission["admission"]));
        let new_admission = live
            .iter()
            .find(|member| member["founder"] == false)
            .unwrap();

        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((main, reopened));
        let (reopened, main, queue) = app(founder_path.clone(), None, true);
        unlock_current(&reopened, &main, &queue).await;
        let cold_roster = command_value_after_busy(
            &main,
            &queue,
            "get_native_chat_members",
            membership::BUSY,
            mint_args.clone(),
        )
        .await;
        assert!(cold_roster["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["admission"] == new_admission["admission"]));
        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((main, reopened));
        let state = successor.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((window, successor));
        return;
    }
    let state = reopened.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, state));
    drop((main, reopened));

    fn find_selected_invite_raw(dir: &std::path::Path, depth: u8) -> Option<std::path::PathBuf> {
        assert!(depth < 12, "bounded isolated fixture tree");
        std::fs::read_dir(dir).unwrap().find_map(|entry| {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                find_selected_invite_raw(&entry.path(), depth + 1)
            } else if entry
                .file_name()
                .to_string_lossy()
                .starts_with("invite.raw.v2.")
            {
                Some(entry.path())
            } else {
                None
            }
        })
    }
    let raw = find_selected_invite_raw(&founder_path, 0).unwrap();
    let name = raw.file_name().unwrap().to_str().unwrap();
    let attempt = raw.with_file_name(name.replacen(".raw.", ".attempt.", 1));
    let intent = raw.with_file_name(name.replacen(".raw.", ".intent.", 1));
    let snapshot = [
        std::fs::read(&intent).unwrap(),
        std::fs::read(&attempt).unwrap(),
    ];
    let original = std::fs::read(&raw).unwrap();
    let torn = &original[..original.len() - 1];
    std::fs::write(&raw, torn).unwrap();

    let (reopened, main, queue) = app(founder_path.clone(), None, true);
    unlock_current(&reopened, &main, &queue).await;
    let invalid = command_after_busy(
        &main,
        &queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        mint_args.clone(),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = invalid else {
        panic!("a new process published through a torn raw signature");
    };
    assert_eq!(error.0, serde_json::json!(invite_mint::FAILED));
    assert_eq!(std::fs::read(&raw).unwrap(), torn);
    assert_eq!(
        [
            std::fs::read(intent).unwrap(),
            std::fs::read(attempt).unwrap()
        ],
        snapshot
    );

    #[cfg(any(windows, target_os = "linux"))]
    if let Some(history) = retained_history {
        // Undo the invite fault and start the Leave case from a fresh
        // mount that can again reproduce the original invite.
        std::fs::write(&raw, &original).unwrap();
        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((main, reopened));
        let (reopened, main, queue) = app(founder_path.clone(), None, true);
        unlock_current(&reopened, &main, &queue).await;
        assert_eq!(mint(&main, &queue, &mint_args).await, cold);
        // The selected history was built from real member signatures
        // over TCP, including the exact Edit and Delete.
        let audit = command_value_after_busy(
            &main,
            &queue,
            "get_message_page",
            history::BUSY,
            removal_history_args(
                &found,
                serde_json::json!({"auditAction":history.visible,"auditAfter":null,"limit":8}),
            ),
        )
        .await;
        let original_and_edit = audit["items"].as_array().unwrap();
        assert_eq!(original_and_edit.len(), 2);
        for action in [&history.visible, &history.selected_edit] {
            assert!(original_and_edit.iter().any(|row| &row["action"] == action));
        }
        let left = command_after_busy(
            &main,
            &queue,
            departure::COMMAND,
            departure::BUSY,
            serde_json::json!({
                "server": found["server"], "expectedContext": found["context"],
            }),
        )
        .await;
        assert_eq!(found_value(left), serde_json::Value::Null);
        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((main, reopened));

        let archive_directory = founder_path.join("chat-v2-received-history");
        let archive_bytes = || {
            std::fs::read_dir(&archive_directory)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    assert!(entry.file_type().unwrap().is_file());
                    (entry.file_name(), std::fs::read(entry.path()).unwrap())
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let before = archive_bytes();
        let (archive, window, queue) = app(founder_path.clone(), None, true);
        let state = archive.state::<AppState>();
        let generation = state
            .ui_session_generation
            .load(Ordering::SeqCst)
            .to_string();
        let open = invite_command(
            &window,
            archive::COMMANDS[0],
            serde_json::json!({
                "passphrase": SECRET, "expectedUiGeneration": generation,
            }),
        );
        run(&queue).await;
        assert_eq!(found_value(open.await.unwrap())["canAudit"], true);
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
        for (target, records) in [
            (history.visible, audit["items"].clone()),
            (history.deleted, history.deleted_audit),
        ] {
            let read = invite_command(
                &window,
                archive::COMMANDS[1],
                serde_json::json!({
                    "target": target, "after":null, "expectedUiGeneration": generation,
                }),
            );
            run(&queue).await;
            let page = found_value(read.await.unwrap());
            assert_eq!(page["target"], target);
            assert_eq!(page["items"], records);
        }
        assert!(lock_session_outcome_inner(&state, None)
            .await
            .continuity_error
            .is_none());
        catcoms_storage::acquire_vault_session(&founder_path).unwrap();
        assert_eq!(archive_bytes(), before);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_joined_dependency_provider_reopens_after_selected_add() {
    check_reopened_provider(0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_joined_dependency_provider_with_competing_archive_read() {
    check_reopened_provider(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_joined_dependency_provider_with_three_competing_archive_reads() {
    check_reopened_provider(3).await;
}

async fn check_reopened_provider(readers: usize) {
    use catcoms_replication::chat::ActionId;
    use tauri::Listener;

    let root = tempfile::tempdir().unwrap();
    let (founder, main, founder_queue) = app(root.path().join("founder"), None, true);
    let (member, member_window, member_queue) = app(root.path().join("member"), None, true);
    let (newcomer, new_window, new_queue) = app(root.path().join("newcomer"), None, true);
    unlock_current(&founder, &main, &founder_queue).await;
    unlock_current(&member, &member_window, &member_queue).await;
    unlock_current(&newcomer, &new_window, &new_queue).await;
    let found = found_request(&main, 1, "Original room");
    run(&founder_queue).await;
    let found = found_value(found.await.unwrap());
    let mint = || {
        invite_command(
            &main,
            "mint_invite_fresh",
            serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
        )
    };
    let join = |window: &tauri::WebviewWindow<MockRuntime>, invite: &serde_json::Value, name| {
        invite_command(
            window,
            "join_server",
            serde_json::json!({
                "inviteHex": invite, "approvedHost": "127.0.0.1", "displayName": name,
                "serverName": "Original room", "isDm": false, "allowSwitchboards": false,
            }),
        )
    };
    let invite = mint();
    run(&founder_queue).await;
    let invite = found_value(invite.await.unwrap());
    let joined = join(&member_window, &invite, "Existing member");
    timeout(Duration::from_secs(45), run(&member_queue))
        .await
        .unwrap();
    let joined = found_value(joined.await.unwrap());
    let member_id = joined["server"].as_u64().unwrap();
    let member_state = member.state::<AppState>();
    let workers = assert_joined_connected_workers(&member_state, member_id).await;
    let member_generation = member_state.ui_session_generation.load(Ordering::SeqCst);
    let action_id = |text| ActionId::from_bytes(membership::decode_exact_hex(text).unwrap());
    let holder_selected = async |action, expected_target, phase: &str| {
        let work = joined_work(&member_state, member_id).await;
        let caller = keep_session::current(&member_state, member_generation).unwrap();
        timeout(Duration::from_secs(15), async {
            loop {
                let result = {
                    let _permit = work.foreground(caller.clone()).await.unwrap();
                    let (prepared, selection, channel, scope) =
                        capture_joined_worker(&member_state, member_id, member_generation).await;
                    prepared.selected_archive_target_data(&selection, channel, action, &scope)
                };
                if result == Ok(Some(expected_target)) {
                    break;
                }
                SystemClock.sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the holder did not select the founder {phase} before the Add"));
    };
    // The eventual recipient is still outside the group. Only the existing
    // joined member can select these publisher originals before the Add.
    let offline = command_value_after_busy(
        &main,
        &founder_queue,
        "send_message",
        sending::BUSY,
        serde_json::json!({"server": found["server"], "channel": found["channel"],
            "expectedContext": found["context"], "retryToken": hex::encode([81; 32]),
            "text": "From the later offline founder", "replyTo": null}),
    )
    .await;
    assert_eq!(offline["disposition"], "saved-local");
    let offline_message = offline["message_id"].as_str().unwrap().to_owned();
    let offline_id = action_id(&offline_message);
    holder_selected(offline_id, offline_id, "Create").await;
    let offline_edited = command_value_after_busy(
        &main,
        &founder_queue,
        "edit_message",
        sending::BUSY,
        serde_json::json!({"server": found["server"], "channel": found["channel"],
            "expectedContext": found["context"], "retryToken": hex::encode([82; 32]),
            "messageId": offline_message, "expectedRevision": offline_message,
            "text": "Changed by the later offline founder"}),
    )
    .await;
    assert_eq!(offline_edited["disposition"], "saved-local");
    let offline_edit = offline_edited["message_id"].as_str().unwrap();
    let offline_edit_id = action_id(offline_edit);
    holder_selected(offline_edit_id, offline_id, "Edit").await;
    let offline_deleted = command_value_after_busy(
        &main,
        &founder_queue,
        "delete_message",
        sending::BUSY,
        serde_json::json!({"server": found["server"], "channel": found["channel"],
            "expectedContext": found["context"], "retryToken": hex::encode([83; 32]),
            "messageId": offline_message, "expectedRevision": offline_edit}),
    )
    .await;
    assert_eq!(offline_deleted["disposition"], "saved-local");
    let offline_delete = action_id(offline_deleted["message_id"].as_str().unwrap());
    holder_selected(offline_delete, offline_id, "Delete").await;
    let reopen = AdmissionBarrier::new();
    *member_state
        .native_text
        .join_dependency_reopen_edge
        .lock()
        .unwrap() = Some(reopen.clone());

    let (notice, selected_add) = oneshot::channel();
    member.once_any("chat-v2-membership", move |event| {
        let _ = notice.send(serde_json::from_str::<serde_json::Value>(event.payload()).unwrap());
    });
    let next_invite = mint();
    run(&founder_queue).await;
    let next_invite = found_value(next_invite.await.unwrap());
    assert_ne!(next_invite, invite);
    let new_state = newcomer.state::<AppState>();
    let startup = AdmissionBarrier::new();
    *new_state.native_text.join_startup_edge.lock().unwrap() = Some(startup.clone());
    let new_row = join(&new_window, &next_invite, "New member");
    let new_task = tokio::spawn(run(&new_queue));
    let new_row = found_value(
        timeout(Duration::from_secs(45), new_row)
            .await
            .unwrap()
            .unwrap(),
    );
    timeout(Duration::from_secs(5), startup.arrived.notified())
        .await
        .unwrap();
    let notice = timeout(Duration::from_secs(45), selected_add)
        .await
        .expect("the running desktop applies the successor Add automatically")
        .unwrap();
    assert_eq!(
        notice,
        serde_json::json!({
            "server": joined["server"], "context": joined["context"], "removed": false,
        })
    );
    timeout(Duration::from_secs(5), reopen.arrived.notified())
        .await
        .expect("the old dependency provider retired after the selected Add");
    // Hold the actual row across replacement. A polling capture that bypasses
    // the FIFO could reach the TCP mutex but would never queue on this turn.
    let work = joined_work(&member_state, member_id).await;
    let scope = keep_session::current(&member_state, member_generation).unwrap();
    let prior = timeout(Duration::from_secs(5), work.foreground(scope))
        .await
        .expect("the row was released before provider replacement")
        .unwrap();
    let (queued, pending) = oneshot::channel();
    *member_state
        .native_text
        .join_dependency_reopen_pending
        .lock()
        .unwrap() = Some(queued);
    let (original, _, _, _) =
        capture_joined_worker(&member_state, member_id, member_generation).await;
    let (transport, release_transport) = BlockingIoBarrier::new();
    let held = transport.clone();
    let holder = tokio::task::spawn_blocking(move || {
        original.hold_dependency_transport_for_test(|| held.wait_once())
    });
    timeout(Duration::from_secs(5), transport.arrived.notified())
        .await
        .expect("the original TCP transport capture mutex is held");
    reopen.release.notify_one();
    timeout(Duration::from_secs(5), pending)
        .await
        .expect("the replacement queued for the original row")
        .unwrap();
    drop(prior);
    timeout(
        Duration::from_secs(5),
        member_state
            .native_text
            .join_dependency_transport_busy
            .notified(),
    )
    .await
    .expect("provider replacement reached the contended TCP capture");
    drop(release_transport);
    assert_eq!(holder.await.unwrap(), Some(()));

    let contact = command_value_after_busy(
        &member_window,
        &member_queue,
        "share_native_chat_contact",
        membership::BUSY,
        serde_json::json!({"server": joined["server"], "expectedContext": joined["context"]}),
    )
    .await;
    let raw = hex::decode(contact.as_str().unwrap()).unwrap();
    let signed = catcoms_sync::V2MemberContactData::decode(&raw).unwrap();
    let peer = PeerId::new(*blake3::hash(signed.address_data().0).as_bytes());
    let connect = command_value_after_busy(
        &new_window,
        &new_queue,
        "connect_native_chat_contact",
        membership::BUSY,
        serde_json::json!({"server": new_row["server"], "expectedContext": new_row["context"],
            "contact": contact, "approvedHost": "127.0.0.1", "remember": true}),
    )
    .await;
    assert!(connect.is_null());

    let founder_state = founder.state::<AppState>();
    let close = register_vault_close(&founder_state).await.unwrap();
    sources::close_server_rows(&founder_state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    let saved = command_value_after_busy(
        &member_window,
        &member_queue,
        "send_message",
        sending::BUSY,
        serde_json::json!({"server": joined["server"], "channel": joined["channel"],
            "expectedContext": joined["context"], "retryToken": hex::encode([91; 32]),
            "text": "Parent after the Add", "replyTo": null}),
    )
    .await;
    assert_eq!(saved["disposition"], "saved-local");
    let parent = saved["message_id"].as_str().unwrap();
    let reply = command_value_after_busy(
        &member_window,
        &member_queue,
        "send_message",
        sending::BUSY,
        serde_json::json!({"server": joined["server"], "channel": joined["channel"],
            "expectedContext": joined["context"], "retryToken": hex::encode([92; 32]),
            "text": "Reply after the Add", "replyTo": parent}),
    )
    .await;
    assert_eq!(reply["disposition"], "saved-local");
    let missing = invite_command(
        &new_window,
        "get_message_page",
        serde_json::json!({"server": new_row["server"], "channel": new_row["channel"],
            "expectedContext": new_row["context"], "archivedAction": parent}),
    );
    run(&new_queue).await;
    assert!(found_value(missing.await.unwrap())["item"].is_null());

    // Keep C's gossip receiver parked, so only its real dependency exchange
    // can recover the parent's signed original from B on the direct TCP link.
    let action = ActionId::from_bytes(membership::decode_exact_hex(parent).unwrap());
    let id = new_row["server"].as_u64().unwrap();
    let generation = new_state.ui_session_generation.load(Ordering::SeqCst);
    let recovered = timeout(Duration::from_secs(30), async {
        loop {
            let (prepared, selection, channel, scope) =
                capture_joined_worker(&new_state, id, generation).await;
            if let Ok(exchange) = prepared.prepare_dependency_exchange(
                &selection,
                channel,
                peer,
                action,
                scope,
                &mut OsCryptoRng,
            ) {
                if let Ok(Ok(response)) = timeout(Duration::from_secs(3), exchange.receive()).await
                {
                    let (prepared, current, _, scope) =
                        capture_joined_worker(&new_state, id, generation).await;
                    if let Ok(Some(original)) =
                        prepared.open_dependency_response(&current, response, &scope)
                    {
                        break original.action_id_data();
                    }
                }
            }
            SystemClock.sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the joined worker serves the dependency after the TCP capture mutex is released");
    assert_eq!(recovered, action);
    assert_eq!(
        member_state.ui_session_generation.load(Ordering::SeqCst),
        member_generation
    );
    assert!(Arc::ptr_eq(
        &workers.upgrade().unwrap(),
        &joined_work(&member_state, member_id).await
    ));
    let reverse_contact = command_value_after_busy(
        &new_window,
        &new_queue,
        "share_native_chat_contact",
        membership::BUSY,
        serde_json::json!({"server": new_row["server"], "expectedContext": new_row["context"]}),
    )
    .await;
    let connect_input = |remember| {
        serde_json::json!({"server": joined["server"], "expectedContext": joined["context"],
            "contact": reverse_contact, "approvedHost": "127.0.0.1", "remember": remember})
    };
    let probe = MembershipReplyProbe::new();
    *member_state.native_text.connect_reply_probe.lock().unwrap() = Some(probe.clone());
    let reverse = command_value_after_busy(
        &member_window,
        &member_queue,
        "connect_native_chat_contact",
        membership::BUSY,
        connect_input(true),
    );
    let contend = async {
        probe.ready.arrived.notified().await;
        let table = member_state.servers.lock().await;
        probe.ready.release.notify_one();
        probe.waiting_for_table.notified().await;
        drop(table);
    };
    let (connect_reply, ()) = timeout(Duration::from_secs(45), async {
        tokio::join!(reverse, contend)
    })
    .await
    .expect("the completed contact approval keeps its original IPC reply");
    assert!(connect_reply.is_null());
    assert_eq!(*probe.body.lock().unwrap(), Some(blake3::hash(b"null")));

    let probe = MembershipReplyProbe::new();
    *member_state.native_text.connect_reply_probe.lock().unwrap() = Some(probe.clone());
    let mut workers = tokio::task::JoinSet::new();
    let connect_once = command_after_busy_at(
        &member_window,
        &member_queue,
        "connect_native_chat_contact",
        membership::BUSY,
        connect_input(false),
        CommandCompletion::Reply(&mut workers),
    );
    let expired = timeout(Duration::from_secs(45), async {
        let mut connect_once = std::pin::pin!(connect_once);
        let table = tokio::select! {
            _ = connect_once.as_mut() => panic!("Connect returned before waiting for its result"),
            table = async {
                probe.ready.arrived.notified().await;
                let table = member_state.servers.lock().await;
                probe.ready.release.notify_one();
                probe.waiting_for_table.notified().await;
                table
            } => table,
        };
        let response = connect_once.await;
        drop(table);
        response
    })
    .await
    .expect("the completed Connect reports expiry while the UI table stays busy");
    let tauri::ipc::InvokeResponse::Err(expired) = expired else {
        panic!("Connect returned success while its original table was held");
    };
    assert_eq!(
        expired.0,
        "The contact connected. The app couldn't show the result."
    );
    while let Some(worker) = workers.join_next().await {
        worker.unwrap();
    }
    assert_eq!(*probe.body.lock().unwrap(), Some(blake3::hash(b"null")));
    *member_state.native_text.connect_reply_probe.lock().unwrap() = None;

    let deleted = command_value_after_busy(
        &member_window,
        &member_queue,
        "delete_message",
        sending::BUSY,
        serde_json::json!({"server": joined["server"], "channel": joined["channel"],
            "expectedContext": joined["context"], "retryToken": hex::encode([93; 32]),
            "messageId": parent, "expectedRevision": parent}),
    )
    .await;
    assert_eq!(deleted["disposition"], "saved-local");
    let delete = ActionId::from_bytes(
        membership::decode_exact_hex(deleted["message_id"].as_str().unwrap()).unwrap(),
    );
    let reply_id = reply["message_id"].as_str().unwrap();
    let mut deepest_reply = reply_id.to_owned();
    for depth in 2u8..=5 {
        let saved = command_value_after_busy(
            &member_window,
            &member_queue,
            "send_message",
            sending::BUSY,
            serde_json::json!({"server": joined["server"], "channel": joined["channel"],
                "expectedContext": joined["context"], "retryToken": hex::encode([100 + depth; 32]),
                "text": format!("Nested reply {depth}"), "replyTo": deepest_reply}),
        )
        .await;
        assert_eq!(saved["disposition"], "saved-local");
        deepest_reply = saved["message_id"].as_str().unwrap().to_owned();
    }
    // Keep the provider occupied until it has taken ownership of a real
    // request on the known link. After the local permit retires the
    // provider must also survive a contended table lookup on the same request.
    let member_work = joined_work(&member_state, member_id).await;
    let member_scope = keep_session::current(&member_state, member_generation).unwrap();
    let permit = member_work.foreground(member_scope).await.unwrap();
    let (probe, selection, channel, scope) =
        capture_joined_worker(&new_state, id, generation).await;
    let probe = probe
        .prepare_history_exchange(&selection, channel, peer, scope, &mut OsCryptoRng)
        .unwrap();
    let (entered, waiting) = oneshot::channel();
    *member_state
        .native_text
        .join_dependency_pending
        .lock()
        .unwrap() = Some(entered);
    let (start, started) = oneshot::channel();
    let response = tokio::spawn(async move {
        let _ = start.send(SystemClock.monotonic_ms());
        connected::receive_history_inventory(probe).await
    });
    let started = started.await.unwrap();
    timeout(Duration::from_secs(5), waiting)
        .await
        .expect("the original history request reached the occupied provider")
        .unwrap();
    // The requester used to leave this still-paid exchange after three seconds.
    let hold_ms = started
        .saturating_add(4_000)
        .saturating_sub(SystemClock.monotonic_ms());
    SystemClock.sleep(Duration::from_millis(hold_ms)).await;
    assert!(!response.is_finished());
    let (table_busy, observed) = oneshot::channel();
    let table = member_state.servers.lock().await;
    *member_state
        .native_text
        .join_dependency_table_busy
        .lock()
        .unwrap() = Some(table_busy);
    drop(permit);
    timeout(Duration::from_secs(5), observed)
        .await
        .expect("the original history request reached the occupied table")
        .unwrap();
    assert!(!response.is_finished());
    drop(table);
    let response = timeout(Duration::from_secs(5), response)
        .await
        .expect("the original provider request resumed after local contention")
        .unwrap()
        .unwrap()
        .unwrap();
    let (prepared, selection, _, scope) = capture_joined_worker(&new_state, id, generation).await;
    let page = prepared
        .open_history_response(&selection, response, &scope)
        .unwrap();
    let own_outbox_offers: Vec<_> = page
        .data()
        .unwrap()
        .entries()
        .iter()
        .map(|entry| (entry.ordinal, entry.action))
        .collect();
    assert_eq!(own_outbox_offers.len(), 7);
    drop(page);

    let newcomer_work = joined_work(&new_state, id).await;
    let reply = ActionId::from_bytes(membership::decode_exact_hex(&deepest_reply).unwrap());
    let expected = [
        (delete, action),
        (reply, reply),
        (offline_edit_id, offline_id),
        (offline_delete, offline_id),
    ];
    let (readback, mut selected_at) = tokio::sync::watch::channel([None; 4]);
    let observer = Arc::new(HistorySelectionReadback {
        original: Arc::downgrade(&newcomer_work),
        expected,
        selected_at: readback,
    });
    assert!(observer.is_for(&newcomer_work));
    assert!(!observer.is_for(&member_work));
    drop(member_work);
    // Let the ordinary joined workers start, but keep incoming gossip parked.
    // Only the automatic history worker can cover these targets in the archive.
    let parked_live = AdmissionBarrier::new();
    let paid_reply = Arc::new(HistoryReplyProbe {
        action,
        edge: AdmissionBarrier::new(),
        staging_retry: AdmissionBarrier::new(),
        capture_busy: AdmissionBarrier::new(),
        staged: None,
        waiter_retained: AtomicBool::new(false),
        attempts: std::sync::atomic::AtomicUsize::new(0),
        selection: Some(observer),
    });
    *new_state
        .native_text
        .join_history_receive_edge
        .lock()
        .unwrap() = Some(parked_live.clone());
    *new_state
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap() = Some(paid_reply.clone());
    startup.release.notify_one();
    timeout(Duration::from_secs(15), new_task)
        .await
        .unwrap()
        .unwrap();
    timeout(Duration::from_secs(10), parked_live.arrived.notified())
        .await
        .unwrap();
    let newcomer_scope = keep_session::current(&new_state, generation).unwrap();
    let recovery_deadline = SystemClock.monotonic_ms().saturating_add(45_000);
    eprintln!(
        "automatic history requires originals {:?} by {recovery_deadline} ms",
        expected.map(|(action, _)| action),
    );
    timeout(Duration::from_secs(35), paid_reply.edge.arrived.notified())
        .await
        .expect("an exact reply reached the receiver before local staging");
    let original_attempts = paid_reply.attempts.load(Ordering::SeqCst);
    assert!(original_attempts > 0);
    let held = newcomer_work
        .foreground(newcomer_scope.clone())
        .await
        .unwrap();
    paid_reply.edge.release.notify_one();
    timeout(
        Duration::from_secs(5),
        new_state.native_text.join_history_staging_wait.notified(),
    )
    .await
    .expect("the receiver retained the paid reply across a real local admission timeout");
    timeout(
        Duration::from_secs(5),
        paid_reply.staging_retry.arrived.notified(),
    )
    .await
    .expect("the paid reply is paused before retrying local admission");
    assert!(
        paid_reply.waiter_retained.load(Ordering::SeqCst),
        "the original paid reply still owns its FIFO waiter"
    );
    {
        let mut later = Box::pin(newcomer_work.foreground(newcomer_scope.clone()));
        std::future::poll_fn(|context| {
            assert!(std::future::Future::poll(later.as_mut(), context).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(held);
        std::future::poll_fn(|context| {
            assert!(
                std::future::Future::poll(later.as_mut(), context).is_pending(),
                "the original paid waiter keeps its queue place after timing out"
            );
            std::task::Poll::Ready(())
        })
        .await;
    }
    let metadata = hold_vault_metadata(&new_state).await;
    paid_reply.staging_retry.release.notify_one();
    timeout(
        Duration::from_secs(5),
        paid_reply.capture_busy.arrived.notified(),
    )
    .await
    .expect("the same paid reply waits when its real metadata capture is busy");
    assert_eq!(
        paid_reply.attempts.load(Ordering::SeqCst),
        original_attempts
    );
    drop(metadata);
    paid_reply.capture_busy.release.notify_one();
    // All cases use the original deadline. Each reader takes its own
    // turn and physically verifies a selected record. None can supply a
    // missing original or update the selection observer.
    let mut read_finished = false;
    let _ = timeout(
        Duration::from_millis(recovery_deadline.saturating_sub(SystemClock.monotonic_ms())),
        async {
            if readers != 0 {
                let _ = selected_at
                    .wait_for(|times| times[0].is_some())
                    .await
                    .unwrap();
                let read = || async {
                    let queued = SystemClock.monotonic_ms();
                    let guard = newcomer_work
                        .foreground(newcomer_scope.clone())
                        .await
                        .unwrap();
                    assert!(
                        selected_at.borrow()[1].is_none(),
                        "the deepest reply must still be outstanding"
                    );
                    let admitted = SystemClock.monotonic_ms();
                    let (prepared, selection, channel, scope) =
                        capture_joined_worker(&new_state, id, generation).await;
                    tauri::async_runtime::spawn_blocking(move || {
                        let _guard = guard;
                        let reader = prepared; // Return metadata before handing off the row.
                        assert_eq!(
                            reader
                                .selected_archive_target_data(&selection, channel, delete, &scope)
                                .unwrap(),
                            Some(action)
                        );
                    })
                    .await
                    .unwrap();
                    eprintln!(
                        "competing archive read queued {queued}, admitted {admitted}, finished {} ms",
                        SystemClock.monotonic_ms()
                    );
                };
                match readers {
                    1 => read().await,
                    3 => {
                        // Poll all three before the first blocking read
                        // returns, so the other readers contend for the FIFO.
                        tokio::join!(read(), read(), read());
                    }
                    _ => unreachable!(),
                }
                read_finished = true;
            }
            let _ = selected_at
                .wait_for(|times| times.iter().all(Option::is_some))
                .await
                .expect("the original selection observer must stay attached");
        },
    )
    .await;
    let times = *selected_at.borrow();
    let progress = times.map(|time| time.is_some_and(|at| at < recovery_deadline));
    eprintln!(
        "provider recovery readers={readers} deadline {recovery_deadline} ms, selections {times:?}"
    );
    if !progress.iter().all(|covered| *covered) {
        let outbox_progress: Vec<_> = own_outbox_offers
            .iter()
            .map(|&(ordinal, action)| {
                (
                    ordinal,
                    action,
                    newcomer_work.archive_selection_time(action),
                )
            })
            .collect();
        eprintln!(
            "automatic history row {:p} deadline at {recovery_deadline} ms, signed selections {times:?}, own outbox selections by ordinal {outbox_progress:?}",
            Arc::as_ptr(&newcomer_work),
        );
        // Freeze the failure above. Observe late convergence separately
        // before teardown can turn an in-flight selection into Stale.
        // Gossip stays parked and even a complete late recovery fails.
        let converged = matches!(
            timeout(
                Duration::from_secs(30),
                selected_at.wait_for(|times| times.iter().all(Option::is_some))
            )
            .await,
            Ok(Ok(_))
        );
        eprintln!("after deadline: converged={}, selections {:?}, original attempts {original_attempts}, now {}",
            converged, *selected_at.borrow(), paid_reply.attempts.load(Ordering::SeqCst));
        parked_live.release.notify_one();
        for state in [&member_state, &new_state] {
            let _ = timeout(Duration::from_secs(15), async {
                if let Ok(_close) = register_vault_close(state).await {
                    let _ = sources::close_server_rows(state, &SystemClock).await;
                }
            })
            .await;
        }
        panic!(
            "automatic history before gossip: own Delete {}, deepest reply {}, carried Edit {}, carried Delete {}",
            progress[0], progress[1], progress[2], progress[3],
        );
    }
    assert_eq!(read_finished, readers != 0);
    timeout(Duration::from_secs(10), async {
        let permit = newcomer_work
            .foreground(newcomer_scope.clone())
            .await
            .expect("the selected receiver must remain live");
        let (prepared, selection, channel, scope) =
            capture_joined_worker(&new_state, id, generation).await;
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            for (signed, target) in expected {
                assert_eq!(
                    prepared
                        .selected_archive_target_data(&selection, channel, signed, &scope)
                        .unwrap(),
                    Some(target)
                );
            }
        })
        .await
        .unwrap();
    })
    .await
    .expect("the four original signed records must still be readable before gossip");
    assert_eq!(
        paid_reply.attempts.load(Ordering::SeqCst),
        original_attempts,
        "local staging contention must not request the same signed parent again"
    );
    *new_state
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap() = None;
    let reply_view = command_value_after_busy(
        &new_window,
        &new_queue,
        "get_message_page",
        history::BUSY,
        serde_json::json!({"server": new_row["server"], "channel": new_row["channel"],
            "expectedContext": new_row["context"], "receivedAction": reply_id}),
    )
    .await;
    assert_eq!(reply_view["item"]["text"], "Reply after the Add");
    let nested_view = command_value_after_busy(
        &new_window,
        &new_queue,
        "get_message_page",
        history::BUSY,
        serde_json::json!({"server": new_row["server"], "channel": new_row["channel"],
            "expectedContext": new_row["context"], "receivedAction": deepest_reply}),
    )
    .await;
    assert_eq!(nested_view["item"]["text"], "Nested reply 5");
    let deleted_view = command_value_after_busy(
        &new_window,
        &new_queue,
        "get_message_page",
        history::BUSY,
        serde_json::json!({"server": new_row["server"], "channel": new_row["channel"],
            "expectedContext": new_row["context"], "receivedAction": parent}),
    )
    .await;
    assert!(deleted_view["item"].is_null());
    let carried_view = command_value_after_busy(
        &new_window,
        &new_queue,
        "get_message_page",
        history::BUSY,
        serde_json::json!({"server": new_row["server"], "channel": new_row["channel"],
            "expectedContext": new_row["context"], "receivedAction": offline_message}),
    )
    .await;
    assert!(carried_view["item"].is_null());
    let forgotten = command_value_after_busy(
        &new_window,
        &new_queue,
        "forget_native_chat_contacts",
        membership::BUSY,
        serde_json::json!({"server": new_row["server"], "expectedContext": new_row["context"]}),
    )
    .await;
    assert!(forgotten.is_null());
    parked_live.release.notify_one();
    for state in [&member_state, &new_state] {
        let _close = register_vault_close(state).await.unwrap();
        sources::close_server_rows(state, &SystemClock)
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_original_founder_address_reconnects_only_after_explicit_consent() {
    use catcoms_app::store::{
        NativeTextFounderRouteAttempt, NativeTextJoinedRowSelection, V2MemberSaveRefusal,
    };

    async fn original_row(state: &AppState, id: u64) -> NativeTextJoinedRowSelection {
        let table = state.servers.lock().await;
        let association = &table.native(&id).unwrap().data().selection;
        let server_table::NativeSelection::Joined(row) = association else {
            panic!("the original joined row is installed");
        };
        row.clone()
    }

    async fn attempt(
        state: &AppState,
        id: u64,
    ) -> Result<Option<NativeTextFounderRouteAttempt>, V2MemberSaveRefusal> {
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let caller = keep_session::current(state, generation).unwrap();
        let _local = joined_work(state, id)
            .await
            .foreground(caller)
            .await
            .unwrap();
        let (prepared, selection, _, caller) = capture_joined_worker(state, id, generation).await;
        tauri::async_runtime::spawn_blocking(move || {
            prepared.prepare_saved_founder_reconnect(&selection, caller)
        })
        .await
        .unwrap()
    }

    async fn close(state: &AppState) {
        let _closing = register_vault_close(state).await.unwrap();
        sources::close_server_rows(state, &SystemClock)
            .await
            .unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let founder_path = dir.path().join("founder");
    let joiner_path = dir.path().join("joiner");
    let (founder, founder_window, founder_queue) = app(founder_path.clone(), None, true);
    let (joiner, joiner_window, joiner_queue) = app(joiner_path.clone(), None, true);
    unlock_current(&founder, &founder_window, &founder_queue).await;
    unlock_current(&joiner, &joiner_window, &joiner_queue).await;

    let found = found_request(&founder_window, 1, "Standing founder route");
    run(&founder_queue).await;
    let found = found_value(found.await.unwrap());
    let mint = || {
        command_value_after_busy(
            &founder_window,
            &founder_queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
        )
    };
    let accepted = mint().await;
    let joined = invite_command(
        &joiner_window,
        "join_server",
        serde_json::json!({
            "inviteHex": accepted, "approvedHost": "127.0.0.1", "displayName": "Member",
            "serverName": "Standing founder route", "isDm": false, "allowSwitchboards": false,
        }),
    );
    timeout(Duration::from_secs(45), run(&joiner_queue))
        .await
        .unwrap();
    let joined = found_value(joined.await.unwrap());
    let id = joined["server"].as_u64().unwrap();
    let request =
        serde_json::json!({"server": joined["server"], "expectedContext": joined["context"]});
    let path = joiner_path.join("chat-v2-a1-founder-consent.bin");
    let identity_hint = joiner_path.join("chat-v2-a1-founder-peer.bin");
    assert!(identity_hint.is_file());
    assert!(
        !path.exists(),
        "ordinary Join must leave only the inert identity hint"
    );
    let state = joiner.state::<AppState>();
    assert!(attempt(&state, id).await.unwrap().is_none());
    let original = original_row(&state, id).await;
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let current = keep_session::current(&state, generation).unwrap();
    {
        let _occupied = state.store.lock().await;
        assert!(original.knows_founder_restore_disabled(&current));
    }

    let roster = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_native_chat_members",
        membership::BUSY,
        request.clone(),
    )
    .await;
    assert_eq!(roster["canRememberFounderRoute"], true);
    let remember = |invite: &serde_json::Value, host| {
        let mut payload = request.clone();
        payload["inviteHex"] = invite.clone();
        payload["approvedHost"] = serde_json::json!(host);
        payload
    };
    let other = mint().await;
    let bad = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "remember_native_chat_founder_route",
        membership::BUSY,
        remember(&other, "127.0.0.1"),
    )
    .await;
    refused(bad);
    let different_endpoint = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "remember_native_chat_founder_route",
        membership::BUSY,
        remember(&accepted, "127.0.0.2"),
    )
    .await;
    refused(different_endpoint);
    assert!(!path.exists());

    {
        let edge = AdmissionBarrier::new();
        *state.native_text.founder_route_edge.lock().unwrap() = Some(edge.clone());
        let old_remember = command_after_busy(
            &joiner_window,
            &joiner_queue,
            "remember_native_chat_founder_route",
            membership::BUSY,
            remember(&accepted, "127.0.0.1"),
        );
        tokio::pin!(old_remember);
        timeout(Duration::from_secs(5), async {
            tokio::select! {
                _ = edge.arrived.notified() => {}
                _ = &mut old_remember => panic!("Remember must reach its bounded network wait"),
            }
        })
        .await
        .expect("the approved route has released its local turn before dialing");
        let history = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        serde_json::json!({
            "server": joined["server"], "channel": joined["channel"],
            "expectedContext": joined["context"], "start": "0", "endExclusive": null, "limit": 8,
        }),
    )
    .await;
        assert_eq!(history["scope"], "own-saved-originals");
        let cancelled = command_value_after_busy(
            &joiner_window,
            &joiner_queue,
            "forget_native_chat_founder_route",
            membership::BUSY,
            request.clone(),
        )
        .await;
        assert!(cancelled.is_null());
        edge.release.notify_one();
        refused(old_remember.await);
    }
    assert!(attempt(&state, id).await.unwrap().is_none());

    let saved = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "remember_native_chat_founder_route",
        membership::BUSY,
        remember(&accepted, "127.0.0.1"),
    )
    .await;
    assert!(saved.is_null());
    assert!(!original.knows_founder_restore_disabled(&current));
    drop((original, current));
    assert!(attempt(&state, id).await.unwrap().is_some());
    assert!(path.is_file());
    close(&state).await;
    close(&founder.state::<AppState>()).await;
    drop((joiner_window, joiner, founder_window, founder));

    // No route command or invitation is submitted after reopening either actor.
    let (founder, founder_window, founder_queue) = app(founder_path, None, true);
    let (joiner, joiner_window, joiner_queue) = app(joiner_path.clone(), None, true);
    unlock_current(&founder, &founder_window, &founder_queue).await;
    unlock_current(&joiner, &joiner_window, &joiner_queue).await;
    let state = joiner.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let caller = keep_session::current(&state, generation).unwrap();
    let work = joined_work(&state, id).await;
    timeout(Duration::from_secs(30), async {
        loop {
            let ready = {
                let _local = work.foreground(caller.clone()).await.unwrap();
                let (prepared, selection, _, negative) =
                    capture_joined_worker(&state, id, generation).await;
                tauri::async_runtime::spawn_blocking(move || {
                    prepared
                        .prepare_governing_exchange(&selection, negative)
                        .is_ok()
                })
                .await
                .unwrap()
            };
            if ready {
                break;
            }
            SystemClock.sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("the reopened joined worker must reach its original founder");

    let reopened_row = original_row(&state, id).await;
    let queued = attempt(&state, id).await.unwrap().unwrap();
    let stage = joiner_path.join("chat-v2-a1-founder-consent.stage");
    std::fs::create_dir(&stage).unwrap();
    let failed = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "forget_native_chat_founder_route",
        membership::BUSY,
        request.clone(),
    )
    .await;
    // Busy or Stale can precede the write and cannot prove that a failed
    // durable clear revoked the already queued restore.
    let tauri::ipc::InvokeResponse::Err(error) = failed else {
        panic!("the blocked consent stage must reject Forget");
    };
    assert_eq!(error.0, serde_json::json!(membership::FAILED));
    assert!(queued.connect(&state.endpoint_dials).await.is_err());
    assert!(
        attempt(&state, id).await.unwrap().is_none(),
        "the older durable approval must stay suppressed"
    );
    assert!(path.is_file() && stage.is_dir());
    assert!(reopened_row.knows_founder_restore_disabled(&caller));
    std::fs::remove_dir(stage).unwrap();
    let cleared = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "forget_native_chat_founder_route",
        membership::BUSY,
        request,
    )
    .await;
    assert!(cleared.is_null());
    assert!(attempt(&state, id).await.unwrap().is_none());
    close(&state).await;
    assert!(!reopened_row.knows_founder_restore_disabled(&caller));
    close(&founder.state::<AppState>()).await;
    drop((
        reopened_row,
        caller,
        work,
        joiner_window,
        joiner,
        founder_window,
        founder,
    ));

    let (joiner, window, queue) = app(joiner_path, None, true);
    unlock_current(&joiner, &window, &queue).await;
    let state = joiner.state::<AppState>();
    assert!(
        attempt(&state, id).await.unwrap().is_none(),
        "covered Forget survives cold open"
    );
    close(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_expired_preview_reproves_the_original_pending_after_restart() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("joiner");
    let (founder, main, founder_queue) = app(root.path().join("founder"), None, true);
    let (joiner, window, queue) = app(path.clone(), None, true);
    unlock_current(&founder, &main, &founder_queue).await;
    unlock_current(&joiner, &window, &queue).await;
    let found = found_request(&main, 1, "Founder");
    run(&founder_queue).await;
    let found = found_value(found.await.unwrap());
    // The founder's receiver can hold the server table during startup. Mint may
    // synchronously return Busy before scheduling a worker. The recovery fixture
    // needs the same genuine invite in either ordering.
    let code = command_value_after_busy(
        &main,
        &founder_queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
    )
    .await
    .as_str()
    .unwrap()
    .to_owned();
    let wire = hex::decode(&code).unwrap();
    let invite = catcoms_app::store::NativeTextInvitePacketData::decode(&wire).unwrap();
    let expires = invite.binding().spec_data().expires_at_ms;

    let state = joiner.state::<AppState>();
    state
        .native_text
        .invite_preview_now
        .store(expires, Ordering::SeqCst);
    let fresh = preview_request(&window, code.clone());
    run(&queue).await;
    refused(fresh.await.unwrap());
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let target = state.native_text.ui_state.original_target().unwrap();
    let caller = keep_session::current(&state, generation).unwrap();
    let preparation = joining::capture_once(&state, generation, &target, |sources, command| {
        sources.capture_join_request(command)
    })
    .await
    .unwrap();
    let token = joining::request_token(&invite);
    preparation
        .cover(
            &invite,
            &invite.binding().spec_data().anchor,
            token,
            expires - 1,
            &caller,
            &mut OsCryptoRng,
        )
        .unwrap();
    let pending = path.join("chat-critical-namespaces.joined-pending.bin");
    let original = std::fs::read(&pending).unwrap();
    let occupied = {
        let store = state.store.lock().await;
        let vault = store.as_ref().unwrap().as_text_v2().unwrap();
        vault.prepare_native_authentication(state.native_text.ui_budget.prepare().unwrap())
    };
    assert!(!occupied.is_capture_busy_cached());
    let warm = preview_request(&window, code.clone());
    let release = async {
        SystemClock.sleep(Duration::from_millis(100)).await;
        drop(occupied);
    };
    tokio::join!(run(&queue), release);
    let warm = found_value(warm.await.unwrap());
    assert_eq!(warm["expires_at_ms"], expires);

    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop((close, caller, target, state));
    drop((window, joiner));
    let (reopened, window, queue) = app(path, None, true);
    unlock_current(&reopened, &window, &queue).await;
    let state = reopened.state::<AppState>();
    state
        .native_text
        .invite_preview_now
        .store(expires, Ordering::SeqCst);
    let cold = preview_request(&window, code);
    run(&queue).await;
    assert_eq!(found_value(cold.await.unwrap()), warm);
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let target = state.native_text.ui_state.original_target().unwrap();
    let caller = keep_session::current(&state, generation).unwrap();
    let preparation = joining::capture_once(&state, generation, &target, |sources, command| {
        sources.capture_joined_selection(command)
    })
    .await
    .unwrap();
    let mut wrong_token = token;
    wrong_token[0] ^= 1;
    assert!(preparation
        .require_recovery_invite(&invite, wrong_token, &caller)
        .is_err());
    assert_eq!(std::fs::read(pending).unwrap(), original);
    assert!(state.servers.lock().await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_connected_join_retries_original_welcome_after_authenticated_unlock() {
    first_add_welcome_retry(FirstWelcomeCase::Lock).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_finishes_a_complete_first_add() {
    first_add_welcome_retry(FirstWelcomeCase::Staged).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_finishes_first_add_from_the_signed_response() {
    first_add_welcome_retry(FirstWelcomeCase::ResponseOnly).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_rebuilds_first_response_from_the_original_signature() {
    for torn_copy in [false, true] {
        first_add_welcome_retry(FirstWelcomeCase::RawWelcome { torn_copy }).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_completes_first_response_from_the_exact_pair() {
    first_add_welcome_retry(FirstWelcomeCase::PartialResponse).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_restarts_after_torn_first_output_copy() {
    first_add_welcome_retry(FirstWelcomeCase::TornOutputCopy).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_completes_exact_first_output_prefixes() {
    first_add_welcome_retry(FirstWelcomeCase::PartialOutputs).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_first_join_retries_after_unentered_fence_and_interrupted_transfer() {
    first_add_welcome_retry(FirstWelcomeCase::ColdTransfer).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_cold_founder_recovers_an_unentered_first_add_reservation() {
    for request_unlinked in [false, true] {
        first_add_welcome_retry(FirstWelcomeCase::Reserved { request_unlinked }).await;
    }
}

#[tokio::test]
async fn native_text_founder_keeps_original_join_during_table_contention() {
    first_add_welcome_retry(FirstWelcomeCase::CaptureBusy).await;
}

#[tokio::test]
async fn native_text_founder_keeps_original_join_during_app_preparation_contention() {
    first_add_welcome_retry(FirstWelcomeCase::AppCaptureBusy).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_buffered_exact_join_continues_before_an_older_row_waiter() {
    first_add_welcome_retry(FirstWelcomeCase::Continuation {
        before_cover: false,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_buffered_exact_join_keeps_its_turn_before_covering_the_request() {
    first_add_welcome_retry(FirstWelcomeCase::Continuation { before_cover: true }).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_preserves_first_add_stage_without_its_archive() {
    first_add_welcome_retry(FirstWelcomeCase::StageOnly).await;
}

#[derive(Clone, Copy)]
enum FirstWelcomeCase {
    Lock,
    CaptureBusy,
    AppCaptureBusy,
    Continuation { before_cover: bool },
    Staged,
    StageOnly,
    ResponseOnly,
    RawWelcome { torn_copy: bool },
    PartialResponse,
    TornOutputCopy,
    PartialOutputs,
    ColdTransfer,
    Reserved { request_unlinked: bool },
}

async fn first_add_welcome_retry(case: FirstWelcomeCase) {
    use catcoms_rt::{MeshTransport, ProtocolId, TransportError, CHAT_V2_JOIN_KIND};
    use catcoms_sync::{DirectJoinLimits, PreparedV2JoinRequest};

    fn read_field<'a>(wire: &mut &'a [u8]) -> &'a [u8] {
        let bytes = *wire;
        let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        let (field, rest) = bytes[4..].split_at(size);
        *wire = rest;
        field
    }

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (founder_app, main, queue) = app(path.clone(), None, true);
    unlock_current(&founder_app, &main, &queue).await;
    assert!(path
        .join("chat-critical-namespaces.joined-pin.index")
        .is_file());
    let found = found_request(&main, 1, "Connected founder");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let id = found["server"].as_u64().unwrap();
    let state = founder_app.state::<AppState>();
    let parent = matches!(
        case,
        FirstWelcomeCase::Staged
            | FirstWelcomeCase::ResponseOnly
            | FirstWelcomeCase::RawWelcome { .. }
            | FirstWelcomeCase::PartialResponse
            | FirstWelcomeCase::TornOutputCopy
            | FirstWelcomeCase::PartialOutputs
    )
    .then(|| {
        let directory = first_add_fixture_directory(&path, 0).unwrap();
        let head = std::fs::read(directory.join("head.bin")).unwrap();
        (directory, head)
    });
    let mint = || {
        invite_command(
            &main,
            "mint_invite_fresh",
            serde_json::json!({ "server": id, "expectedContext": found["context"] }),
        )
    };
    for arguments in [
        serde_json::json!({ "server": id }),
        serde_json::json!({ "server": id, "expectedContext": "fe".repeat(32) }),
    ] {
        let wrong = invite_command(&main, "mint_invite_fresh", arguments);
        refused(wrong.await.unwrap());
    }
    assert!(queue.lock().unwrap().is_empty());
    // The installed row may briefly own the metadata permit before this
    // fixture enters the exact-join path being exercised.
    let mint_args = serde_json::json!({ "server": id, "expectedContext": found["context"] });
    let original_code = command_value_after_busy(
        &main,
        &queue,
        "mint_invite_fresh",
        invite_mint::BUSY,
        mint_args.clone(),
    )
    .await;
    assert_eq!(
        command_value_after_busy(
            &main,
            &queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            mint_args
        )
        .await,
        original_code
    );
    let hex = original_code.as_str().unwrap().to_owned();
    let packet = hex::decode(&hex).unwrap();
    let invite = catcoms_app::store::NativeTextInvitePacketData::decode(&packet).unwrap();
    let expires = invite.binding().spec_data().expires_at_ms;
    let preview = preview_request(&main, hex.clone());
    run(&queue).await;
    assert_eq!(
        found_value(preview.await.unwrap()),
        serde_json::json!({
            "direct_routes": 0, "rendezvous_routes": 0, "switchboards": 0,
            "expires_at_ms": expires, "communication_mode": "peer_to_peer",
            "approved_host_required": true,
            "join_generation": state.ui_session_generation.load(Ordering::SeqCst).to_string()
        })
    );
    state
        .native_text
        .invite_preview_now
        .store(expires, Ordering::SeqCst);
    // Even this founder's exact code has no covered join in this vault.
    let expired = preview_request(&main, hex.clone());
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = expired.await.unwrap() else {
        panic!("an expired invite cannot start a new join");
    };
    assert_eq!(
        error.0,
        serde_json::json!("This Chat V2 invite has expired.")
    );
    state
        .native_text
        .invite_preview_now
        .store(0, Ordering::SeqCst);
    let trailing = preview_request(&main, format!("{hex}00"));
    run(&queue).await;
    refused(trailing.await.unwrap());
    let too_large = preview_request(
        &main,
        "00".repeat(catcoms_app::store::MAX_NATIVE_TEXT_INVITE_PACKET_BYTES + 1),
    );
    refused(too_large.await.unwrap());
    assert!(queue.lock().unwrap().is_empty());
    let request = PreparedV2JoinRequest::prepare(
        catcoms_mls::MlsDevice::generate().unwrap(),
        &invite.binding().spec_data().anchor,
        invite.binding(),
        [72; 32],
        expires - 1,
        DirectJoinLimits::new(512 * 1024, 512 * 1024, 64 * 1024).unwrap(),
    )
    .unwrap();
    let mut wire = vec![CHAT_V2_JOIN_KIND];
    wire.extend_from_slice(request.request_bytes_data());
    let wire = bytes::Bytes::from(wire);

    // The in-process test knows this exact original node listens on loopback.
    // Read the already authenticated reservation solely to address that fixture.
    let mut route = invite.reservation_bytes();
    read_field(&mut route);
    route = &route[2..];
    read_field(&mut route);
    read_field(&mut route);
    let peer = std::str::from_utf8(read_field(&mut route)).unwrap();
    read_field(&mut route);
    let port = u16::from_be_bytes(route[2..4].try_into().unwrap());
    let address = format!("/ip4/127.0.0.1/tcp/{port}/p2p/{peer}");
    let peer = invite.connected_peer_data();
    if matches!(
        case,
        FirstWelcomeCase::ColdTransfer | FirstWelcomeCase::Reserved { .. }
    ) {
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((main, founder_app));
        if let FirstWelcomeCase::Reserved { request_unlinked } = case {
            retry_reserved_first_add_over_tcp(
                &path,
                &address,
                peer,
                wire,
                &request,
                &found,
                request_unlinked,
            )
            .await;
        } else {
            retry_first_transfer_over_tcp(&path, &address, peer, wire, &request, &found).await;
        }
        return;
    }
    let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
    client.dial(address.parse().unwrap()).await.unwrap();
    tokio::time::timeout(
        Duration::from_secs(10),
        client.wait_for_peer_connected(peer),
    )
    .await
    .unwrap()
    .unwrap();
    let send = || client.request_connected(peer, ProtocolId("/catcoms/rr/1"), wire.clone());
    if matches!(case, FirstWelcomeCase::StageOnly) {
        use catcoms_storage::kept::session_id;

        let directory = first_add_fixture_directory(&path, 0).unwrap();
        let head = directory.join("head.bin");
        let stage = directory.join("text.add.head-stage.v2");
        let response = directory.join("text.add.response.v2");
        let parent = std::fs::read(&head).unwrap();
        let parent_id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
        let archives = || {
            std::fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .filter(|name| {
                    name.to_str()
                        .is_some_and(|name| name.starts_with("h-") && name.ends_with(".bin"))
                })
                .count()
        };
        let prior_archives = archives();
        let probe = Arc::new(FirstJoinRefusalProbe {
            cut: FirstJoinRefusalCut::Staged {
                archive_covered: false,
            },
            reached: Notify::new(),
        });
        *state.native_text.first_join_refusal.lock().unwrap() = Some(probe.clone());
        assert!(matches!(send().await, Err(TransportError::NoResponse)));
        timeout(Duration::from_secs(5), probe.reached.notified())
            .await
            .unwrap();

        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(client);
        drop((close, state));
        drop((main, founder_app));
        wait_for_first_add_vault_release(&path).await;
        assert_eq!(archives(), prior_archives);
        assert_eq!(std::fs::read(&head).unwrap(), parent);
        let original_stage = std::fs::read(&stage).unwrap();
        let stage_id = session_id(&std::fs::File::open(&stage).unwrap()).unwrap();
        let original_response = std::fs::read(&response).unwrap();
        {
            let (blocked, window, queue) = app(path.clone(), None, true);
            let answer = invoke(&window, "1", SECRET);
            run(&queue).await;
            refused(answer.await.unwrap());
            let state = blocked.state::<AppState>();
            assert!(state.store.lock().await.is_none());
            assert!(state.servers.lock().await.is_empty());
        }
        assert_eq!(archives(), prior_archives);
        assert_eq!(std::fs::read(&head).unwrap(), parent);
        assert_eq!(
            session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
            parent_id
        );
        assert_eq!(std::fs::read(&stage).unwrap(), original_stage);
        assert_eq!(
            session_id(&std::fs::File::open(&stage).unwrap()).unwrap(),
            stage_id
        );
        assert_eq!(std::fs::read(&response).unwrap(), original_response);
        return;
    }
    let captures_contend = matches!(
        case,
        FirstWelcomeCase::CaptureBusy | FirstWelcomeCase::AppCaptureBusy
    );
    let original = if let FirstWelcomeCase::Continuation { before_cover } = case {
        let (before_reply, release) = BlockingIoBarrier::new();
        let probe = Arc::new(FounderJoinContinuationProbe {
            before_reply,
            first_reply: StdMutex::new(None),
            joined_same_turn: AtomicBool::new(false),
            before_cover,
        });
        *state
            .native_text
            .founder_join_continuation_probe
            .lock()
            .unwrap() = Some(probe.clone());
        let mut first = std::pin::pin!(send());
        timeout(Duration::from_secs(12), async {
            tokio::select! {
                biased;
                _ = probe.before_reply.arrived.notified() => {}
                result = &mut first => panic!("original Join finished before the reply cut: {result:?}"),
            }
        })
        .await
        .unwrap();
        if before_cover {
            let directory = first_add_fixture_directory(&path, 0).unwrap();
            assert!(!directory.join("text.add.request.v2").try_exists().unwrap());
            assert!(!directory
                .join("text.add.sdk-entry.v2")
                .try_exists()
                .unwrap());
            assert!(!directory.join("text.add.response.v2").try_exists().unwrap());
        }
        let member_work = state
            .servers
            .lock()
            .await
            .native(&id)
            .unwrap()
            .data()
            .member_work
            .clone();
        let (_retire, lifetime) = tokio::sync::watch::channel(false);
        let mut older =
            std::pin::pin!(member_work.foreground(RequestCancellation::new(lifetime, None)));
        std::future::poll_fn(|cx| {
            assert!(older.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        let expired = timeout(Duration::from_secs(15), first).await.unwrap();
        assert!(matches!(
            expired,
            Err(TransportError::NoResponse | TransportError::Timeout(_))
        ));
        drop(release);
        let (retry, ()) = timeout(Duration::from_secs(15), async {
            tokio::join!(send(), async {
                let guard = older
                    .await
                    .expect("older local operation was still eligible");
                assert!(probe.joined_same_turn.load(Ordering::SeqCst));
                drop(guard);
            })
        })
        .await
        .unwrap();
        let retry = retry.expect("the exact buffered retry delivers its original Welcome");
        let first_reply = *probe.first_reply.lock().unwrap();
        if before_cover {
            assert!(first_reply.is_none());
        } else {
            assert_eq!(Some(blake3::hash(&retry)), first_reply);
        }
        state
            .native_text
            .founder_join_continuation_probe
            .lock()
            .unwrap()
            .take();
        retry
    } else if captures_contend {
        let before_app = matches!(case, FirstWelcomeCase::AppCaptureBusy);
        let probe = Arc::new(FounderJoinCaptureProbe {
            before: AdmissionBarrier::new(),
            busy: Notify::new(),
            before_app,
        });
        *state.native_text.founder_join_capture_probe.lock().unwrap() = Some(probe.clone());
        let release_pressure = async {
            timeout(Duration::from_secs(4), probe.before.arrived.notified())
                .await
                .expect("the original TCP request reached its preparation barrier");
            let (table, metadata) = if before_app {
                (None, Some(hold_vault_metadata(&state).await))
            } else {
                (Some(state.servers.lock().await), None)
            };
            probe.before.release.notify_one();
            timeout(Duration::from_secs(4), probe.busy.notified())
                .await
                .expect("the expected preparation boundary returned Busy");
            drop((table, metadata));
        };
        let (reply, ()) = tokio::join!(send(), release_pressure);
        reply.expect("the same request receives its Welcome after local contention")
    } else {
        send().await.unwrap()
    };
    request
        .validate_first_join_delivery_data(&original)
        .unwrap();

    if matches!(case, FirstWelcomeCase::Continuation { .. }) {
        let roster = command_value_after_busy(
            &main,
            &queue,
            "get_native_chat_members",
            membership::BUSY,
            serde_json::json!({ "server": id, "expectedContext": found["context"] }),
        )
        .await;
        assert_eq!(roster["members"].as_array().unwrap().len(), 2);
    }
    if captures_contend || matches!(case, FirstWelcomeCase::Continuation { .. }) {
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(close);
        return;
    }

    if let Some((directory, parent)) = parent {
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(client);
        drop((close, state));
        drop((main, founder_app));
        let (reopened, main, queue) = if matches!(case, FirstWelcomeCase::Staged) {
            reopen_staged_first_add(&path, &directory, &parent).await
        } else {
            reopen_first_add_outputs(&path, &directory, &parent, case).await
        };
        let roster = command_value_after_busy(
            &main,
            &queue,
            "get_native_chat_members",
            membership::BUSY,
            serde_json::json!({ "server": id, "expectedContext": found["context"] }),
        )
        .await;
        assert_eq!(roster["members"].as_array().unwrap().len(), 2);
        let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        client.dial(address.parse().unwrap()).await.unwrap();
        timeout(
            Duration::from_secs(10),
            client.wait_for_peer_connected(peer),
        )
        .await
        .unwrap()
        .unwrap();
        let replay = client.request_connected(peer, ProtocolId("/catcoms/rr/1"), wire);
        assert_eq!(
            timeout(Duration::from_secs(15), replay)
                .await
                .unwrap()
                .unwrap(),
            original
        );
        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(close);
        return;
    }

    let stale_preview = preview_request(&main, hex);
    let locked = snapshot_request(&main, None);
    run(&queue).await;
    assert!(snapshot_result(locked.await.unwrap())["continuity_error"].is_null());
    run(&queue).await;
    refused(stale_preview.await.unwrap());
    refused(mint().await.unwrap());
    assert!(matches!(send().await, Err(TransportError::NoResponse)));
    let occupied = hold_vault_metadata(&state).await;
    let release = async {
        SystemClock.sleep(Duration::from_millis(100)).await;
        drop(occupied);
    };
    tokio::join!(unlock_current(&founder_app, &main, &queue), release);
    assert_eq!(send().await.unwrap(), original);

    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
}

async fn retry_first_transfer_over_tcp(
    path: &std::path::Path,
    address: &str,
    peer: catcoms_rt::PeerId,
    wire: bytes::Bytes,
    original: &catcoms_sync::PreparedV2JoinRequest,
    found: &serde_json::Value,
) {
    use catcoms_rt::{MeshTransport, ProtocolId, TransportError};
    wait_for_first_add_vault_release(path).await;
    let directory = first_add_fixture_directory(path, 0).unwrap();
    let head = directory.join("head.bin");
    let fence = directory.join("text.wal.stage.v1");
    let genesis = std::fs::read(&head).unwrap();
    let (app, main, queue) = app(path.to_owned(), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
    client.dial(address.parse().unwrap()).await.unwrap();
    timeout(
        Duration::from_secs(10),
        client.wait_for_peer_connected(peer),
    )
    .await
    .unwrap()
    .unwrap();
    let send = || client.request_connected(peer, ProtocolId("/catcoms/rr/1"), wire.clone());
    for cut in [
        FirstJoinRefusalCut::BeforeFence,
        FirstJoinRefusalCut::Selected,
    ] {
        let probe = Arc::new(FirstJoinRefusalProbe {
            cut,
            reached: Notify::new(),
        });
        *state.native_text.first_join_refusal.lock().unwrap() = Some(probe.clone());
        assert!(matches!(
            timeout(Duration::from_secs(20), send()).await.unwrap(),
            Err(TransportError::NoResponse)
        ));
        timeout(Duration::from_secs(2), probe.reached.notified())
            .await
            .expect("the real first Join reached the requested custody boundary");
        if matches!(cut, FirstJoinRefusalCut::BeforeFence) {
            assert_eq!(std::fs::read(&head).unwrap(), genesis);
            assert!(!fence.exists());
            let value = command_value_after_busy(
                &main,
                &queue,
                "mint_invite_fresh",
                invite_mint::BUSY,
                serde_json::json!({"server":found["server"],"expectedContext":found["context"]}),
            )
            .await;
            assert!(
                value.is_string(),
                "the unentered Join released the epoch-zero command"
            );
        }
    }
    let selected = std::fs::read(&head).unwrap();
    assert_ne!(selected, genesis);
    assert!(fence.exists());
    let reply = timeout(Duration::from_secs(20), send())
        .await
        .unwrap()
        .unwrap();
    original.validate_first_join_delivery_data(&reply).unwrap();
    assert_eq!(std::fs::read(&head).unwrap(), selected);
    assert_eq!(
        timeout(Duration::from_secs(20), send())
            .await
            .unwrap()
            .unwrap(),
        reply
    );
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
}

async fn retry_reserved_first_add_over_tcp(
    path: &std::path::Path,
    address: &str,
    peer: catcoms_rt::PeerId,
    wire: bytes::Bytes,
    original: &catcoms_sync::PreparedV2JoinRequest,
    found: &serde_json::Value,
    request_unlinked: bool,
) {
    use catcoms_rt::{MeshTransport, ProtocolId, TransportError};
    use catcoms_storage::kept::session_id;
    wait_for_first_add_vault_release(path).await;
    let directory = first_add_fixture_directory(path, 0).unwrap();
    let head = directory.join("head.bin");
    let fence = directory.join("text.wal.stage.v1");
    let request = directory.join("text.add.request.v2");
    let entry = directory.join("text.add.sdk-entry.v2");
    let genesis = std::fs::read(&head).unwrap();
    let genesis_id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
    let connect = || async {
        let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        client.dial(address.parse().unwrap()).await.unwrap();
        timeout(
            Duration::from_secs(10),
            client.wait_for_peer_connected(peer),
        )
        .await
        .unwrap()
        .unwrap();
        client
    };
    {
        let (app, main, queue) = app(path.to_owned(), None, true);
        unlock_current(&app, &main, &queue).await;
        let state = app.state::<AppState>();
        let probe = Arc::new(FirstJoinRefusalProbe {
            cut: FirstJoinRefusalCut::Reserved,
            reached: Notify::new(),
        });
        *state.native_text.first_join_refusal.lock().unwrap() = Some(probe.clone());
        let client = connect().await;
        let attempt = client.request_connected(peer, ProtocolId("/catcoms/rr/1"), wire.clone());
        assert!(matches!(
            timeout(Duration::from_secs(20), attempt).await.unwrap(),
            Err(TransportError::NoResponse)
        ));
        timeout(Duration::from_secs(2), probe.reached.notified())
            .await
            .unwrap();
        assert_eq!(std::fs::read(&head).unwrap(), genesis);
        assert!(fence.is_file() && request.is_file() && !entry.exists());
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(close);
    }
    wait_for_first_add_vault_release(path).await;
    let original_fence = std::fs::read(&fence).unwrap();
    let original_request = std::fs::read(&request).unwrap();
    // A possible Entry is ambiguous even if its bytes were torn.
    std::fs::write(&entry, []).unwrap();
    {
        let (blocked, main, queue) = app(path.to_owned(), None, true);
        let reply = invoke(&main, "1", SECRET);
        run(&queue).await;
        refused(reply.await.unwrap());
        let state = blocked.state::<AppState>();
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
    }
    assert_eq!(std::fs::read(&entry).unwrap(), b"");
    assert_eq!(std::fs::read(&fence).unwrap(), original_fence);
    assert_eq!(std::fs::read(&request).unwrap(), original_request);
    std::fs::remove_file(&entry).unwrap();
    if request_unlinked {
        // Recreate restart after the Request unlink but before the Fence
        // unlink, using the same actual authenticated reservation.
        std::fs::remove_file(&request).unwrap();
    }
    wait_for_first_add_vault_release(path).await;

    let (app, main, queue) = app(path.to_owned(), None, true);
    unlock_current(&app, &main, &queue).await;
    assert_eq!(std::fs::read(&head).unwrap(), genesis);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        genesis_id
    );
    assert!(!fence.exists() && !request.exists() && !entry.exists());
    let roster = command_value_after_busy(
        &main,
        &queue,
        "get_native_chat_members",
        membership::BUSY,
        serde_json::json!({"server": found["server"], "expectedContext": found["context"]}),
    )
    .await;
    assert_eq!(roster["members"].as_array().unwrap().len(), 1);
    let client = connect().await;
    let send = || client.request_connected(peer, ProtocolId("/catcoms/rr/1"), wire.clone());
    let reply = timeout(Duration::from_secs(20), send())
        .await
        .unwrap()
        .unwrap();
    original.validate_first_join_delivery_data(&reply).unwrap();
    let selected = std::fs::read(&head).unwrap();
    assert_ne!(selected, genesis);
    assert_eq!(
        timeout(Duration::from_secs(20), send())
            .await
            .unwrap()
            .unwrap(),
        reply
    );
    assert_eq!(std::fs::read(&head).unwrap(), selected);
    let state = app.state::<AppState>();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
}

fn first_add_fixture_directory(path: &std::path::Path, depth: u8) -> Option<std::path::PathBuf> {
    assert!(depth < 12, "bounded isolated fixture tree");
    if path.join("text.seed").is_file() && path.join("head.bin").is_file() {
        return Some(path.to_owned());
    }
    std::fs::read_dir(path).unwrap().find_map(|entry| {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            first_add_fixture_directory(&entry.path(), depth + 1)
        } else {
            None
        }
    })
}

async fn reopen_staged_first_add(
    path: &std::path::Path,
    directory: &std::path::Path,
    parent: &[u8],
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
) {
    use catcoms_storage::kept::session_id;
    let head = directory.join("head.bin");
    let stage = directory.join("text.add.head-stage.v2");
    let response = directory.join("text.add.response.v2");
    let child = std::fs::read(&head).unwrap();
    assert_ne!(child, parent);
    assert!(!stage.exists());
    // Recreate the cut before Head selection using the actual paid journal
    // and child from the first TCP Add. Move the same child file back to Stage.
    std::fs::rename(&head, &stage).unwrap();
    std::fs::write(&head, parent).unwrap();
    let original_id = session_id(&std::fs::File::open(&stage).unwrap()).unwrap();
    let parked = response.with_extension("held-response");
    std::fs::rename(&response, &parked).unwrap();
    wait_for_first_add_vault_release(path).await;
    {
        let (blocked, main, queue) = app(path.to_owned(), None, true);
        let reply = invoke(&main, "1", SECRET);
        run(&queue).await;
        refused(reply.await.unwrap());
        let state = blocked.state::<AppState>();
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
    }
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    assert_eq!(std::fs::read(&stage).unwrap(), child);
    assert_eq!(
        session_id(&std::fs::File::open(&stage).unwrap()).unwrap(),
        original_id
    );
    assert!(!response.exists());
    std::fs::rename(parked, &response).unwrap();
    wait_for_first_add_vault_release(path).await;
    let (reopened, main, queue) = app(path.to_owned(), None, true);
    unlock_current(&reopened, &main, &queue).await;
    assert!(!stage.exists());
    assert_eq!(std::fs::read(&head).unwrap(), child);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        original_id
    );
    (reopened, main, queue)
}

async fn reopen_first_add_outputs(
    path: &std::path::Path,
    directory: &std::path::Path,
    parent: &[u8],
    case: FirstWelcomeCase,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    Queue,
) {
    use catcoms_storage::kept::session_id;
    wait_for_first_add_vault_release(path).await;
    let head = directory.join("head.bin");
    let stage = directory.join("text.add.head-stage.v2");
    let scratch = directory.join("text.add.first-output-pair.v1");
    let response = directory.join("text.add.response.v2");
    let raw_welcome = directory.join("text.add.raw-welcome.v2");
    let original_response = std::fs::read(&response).unwrap();
    let original_signature = std::fs::read(&raw_welcome).unwrap();
    let child = std::fs::read(&head).unwrap();
    assert_ne!(child, parent);
    let archives = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|entry| {
            entry
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("h-") && name.ends_with(".bin"))
        })
        .collect::<Vec<_>>();
    let [archive] = archives.as_slice() else {
        panic!("the first governed Add has one immutable archive");
    };
    let archive_bytes = std::fs::read(archive).unwrap();
    let hold_id = |name: &std::path::Path| session_id(&std::fs::File::open(name).unwrap()).unwrap();
    let signature_id = hold_id(&raw_welcome);
    let mut pair = child.clone();
    pair.extend_from_slice(&archive_bytes);
    let mut response_id = None;
    // Recreate earlier file cuts from the real first TCP Add. The original
    // journal and signed delivery stay unchanged in every case.
    std::fs::write(&head, parent).unwrap();
    let earlier_ids = match case {
        FirstWelcomeCase::ResponseOnly
        | FirstWelcomeCase::TornOutputCopy
        | FirstWelcomeCase::RawWelcome { .. }
        | FirstWelcomeCase::PartialResponse => {
            std::fs::remove_file(archive).unwrap();
            assert!(!stage.exists());
            if matches!(case, FirstWelcomeCase::TornOutputCopy) {
                std::fs::write(&scratch, &pair[..child.len() / 2]).unwrap();
            }
            if let FirstWelcomeCase::RawWelcome { torn_copy } = case {
                std::fs::remove_file(&response).unwrap();
                assert!(!scratch.exists());
                if torn_copy {
                    std::fs::write(&scratch, &pair[..child.len() / 2]).unwrap();
                }
            }
            if matches!(case, FirstWelcomeCase::PartialResponse) {
                std::fs::write(&scratch, &pair).unwrap();
                let prefix = &original_response[..original_response.len() / 2];
                let mut conflicting = prefix.to_vec();
                conflicting[0] ^= 1;
                std::fs::write(&response, &conflicting).unwrap();
                response_id = Some(hold_id(&response));
                {
                    let (blocked, main, queue) = app(path.to_owned(), None, true);
                    let reply = invoke(&main, "1", SECRET);
                    run(&queue).await;
                    refused(reply.await.unwrap());
                    let state = blocked.state::<AppState>();
                    assert!(state.store.lock().await.is_none());
                    assert!(state.servers.lock().await.is_empty());
                }
                wait_for_first_add_vault_release(path).await;
                assert_eq!(std::fs::read(&head).unwrap(), parent);
                assert_eq!(std::fs::read(&response).unwrap(), conflicting);
                assert_eq!(Some(hold_id(&response)), response_id);
                assert_eq!(std::fs::read(&scratch).unwrap(), pair);
                assert!(!stage.exists() && !archive.exists());
                std::fs::write(&response, prefix).unwrap();
            }
            None
        }
        FirstWelcomeCase::PartialOutputs => {
            std::fs::write(&scratch, &pair).unwrap();
            std::fs::write(&stage, []).unwrap();
            let prefix = &archive_bytes[..archive_bytes.len() / 2];
            let mut conflicting = prefix.to_vec();
            conflicting[0] ^= 1;
            std::fs::write(archive, &conflicting).unwrap();
            let ids = (hold_id(&stage), hold_id(archive), hold_id(&scratch));
            {
                let (blocked, main, queue) = app(path.to_owned(), None, true);
                let reply = invoke(&main, "1", SECRET);
                run(&queue).await;
                refused(reply.await.unwrap());
                let state = blocked.state::<AppState>();
                assert!(state.store.lock().await.is_none());
                assert!(state.servers.lock().await.is_empty());
            }
            wait_for_first_add_vault_release(path).await;
            assert_eq!(std::fs::read(&head).unwrap(), parent);
            assert!(std::fs::read(&stage).unwrap().is_empty());
            assert_eq!(std::fs::read(archive).unwrap(), conflicting);
            assert_eq!(std::fs::read(&scratch).unwrap(), pair);
            assert_eq!((hold_id(&stage), hold_id(archive), hold_id(&scratch)), ids);
            std::fs::write(archive, prefix).unwrap();
            Some(ids)
        }
        _ => unreachable!("an original signed-response cut"),
    };
    let (reopened, main, queue) = app(path.to_owned(), None, true);
    unlock_current(&reopened, &main, &queue).await;
    let selected = std::fs::read(&head).unwrap();
    assert_ne!(selected, parent);
    assert!(!stage.exists());
    let covered = std::fs::read(&response).unwrap();
    if matches!(case, FirstWelcomeCase::RawWelcome { .. }) {
        // Recovery may use a fresh storage nonce. The caller below still
        // compares the original and recovered TCP delivery byte for byte.
        assert_eq!(covered.len(), original_response.len());
    } else {
        assert_eq!(covered, original_response);
    }
    assert_eq!(hold_id(&raw_welcome), signature_id);
    assert_eq!(std::fs::read(&raw_welcome).unwrap(), original_signature);
    assert!(std::fs::read(&scratch).unwrap().starts_with(&selected));
    if let Some(response_id) = response_id {
        assert_eq!(hold_id(&response), response_id);
        assert_eq!(selected, child);
        assert_eq!(std::fs::read(archive).unwrap(), archive_bytes);
        assert_eq!(std::fs::read(&scratch).unwrap(), pair);
    }
    if let Some(ids) = earlier_ids {
        assert_eq!(selected, child);
        assert_eq!(std::fs::read(archive).unwrap(), archive_bytes);
        assert_eq!(std::fs::read(&scratch).unwrap(), pair);
        assert_eq!((hold_id(&head), hold_id(archive), hold_id(&scratch)), ids);
        // Once both canonical outputs verify independently, damaged
        // scratch cannot make that older source of recovery unavailable.
        let state = reopened.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state));
        drop((reopened, main, queue));
        wait_for_first_add_vault_release(path).await;
        std::fs::rename(&head, &stage).unwrap();
        std::fs::write(&head, parent).unwrap();
        let damaged = b"damaged private recovery copy";
        std::fs::write(&scratch, damaged).unwrap();
        let (reopened, main, queue) = app(path.to_owned(), None, true);
        unlock_current(&reopened, &main, &queue).await;
        assert_eq!(std::fs::read(&head).unwrap(), child);
        assert!(!stage.exists());
        assert_eq!(std::fs::read(archive).unwrap(), archive_bytes);
        assert_eq!(std::fs::read(&scratch).unwrap(), damaged);
        assert_eq!((hold_id(&head), hold_id(archive), hold_id(&scratch)), ids);
        return (reopened, main, queue);
    }
    (reopened, main, queue)
}

async fn wait_for_first_add_vault_release(path: &std::path::Path) {
    timeout(Duration::from_secs(5), async {
        loop {
            match catcoms_storage::vault::acquire_vault_session(path) {
                Ok(vault) => return drop(vault),
                Err(catcoms_storage::StorageError::VaultBusy) => {
                    SystemClock.sleep(Duration::from_millis(20)).await;
                }
                Err(other) => panic!("the original vault session refused: {other}"),
            }
        }
    })
    .await
    .expect("the preceding instance released the original vault");
}

async fn assert_cold_founder_startup_refused(path: &std::path::Path) {
    {
        let (app, main, queue) = app(path.to_owned(), None, true);
        let reply = invoke(&main, "1", SECRET);
        run(&queue).await;
        refused(reply.await.unwrap());
        let state = app.state::<AppState>();
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
    }
    wait_for_first_add_vault_release(path).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_mint_busy_before_dispatch_and_after_save_replays_the_same_packet() {
    let root = tempfile::tempdir().unwrap();
    let (app, window, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &window, &queue).await;
    let found = found_request(&window, 1, "Mint retry");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let args = serde_json::json!({"server": found["server"], "expectedContext": found["context"]});
    let state = app.state::<AppState>();
    {
        let _table = state.servers.lock().await;
        let reply = invite_command(&window, "mint_invite_fresh", args.clone());
        assert!(queue.lock().unwrap().is_empty());
        let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
            panic!("the busy table must block dispatch");
        };
        assert_eq!(error.0, serde_json::json!(invite_mint::BUSY));
    }

    let probe = MembershipReplyProbe::new();
    *state.native_text.mint_reply_probe.lock().unwrap() = Some(probe.clone());
    let code = timeout(Duration::from_secs(15), async {
        let mint = command_after_busy_at(
            &window,
            &queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            args.clone(),
            CommandCompletion::CoveredMint(&probe),
        );
        tokio::pin!(mint);
        tokio::select! {
            _ = probe.ready.arrived.notified() => {}
            _ = &mut mint => panic!("mint ended before covering its packet"),
        }
        {
            let _table = state.servers.lock().await;
            probe.ready.release.notify_one();
            let tauri::ipc::InvokeResponse::Err(error) = mint.await else {
                panic!("the covered packet escaped the busy reply fence");
            };
            assert_eq!(error.0, serde_json::json!(invite_mint::BUSY));
        }

        // A separate invocation must recover exactly the covered bytes.
        command_value_after_busy(
            &window,
            &queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            args,
        )
        .await
    })
    .await
    .expect("the identical retry must publish the original covered invite");
    assert!(code.is_string());
    assert_eq!(
        *probe.body.lock().unwrap(),
        Some(blake3::hash(&serde_json::to_vec(&code).unwrap()))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_connected_join_gated_route_publishes_one_original_joined_row() {
    native_text_connected_join(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_unconfirmed_delete_invalidates_the_visible_founder_message() {
    native_text_connected_join(true).await;
}

async fn native_text_connected_join(block_delete_archive: bool) {
    let root = tempfile::tempdir().unwrap();
    let founder_path = root.path().join("founder");
    let (founder, founder_window, founder_queue) = app(founder_path.clone(), None, true);
    let joiner_path = root.path().join("joiner");
    let (joiner, joiner_window, joiner_queue) = app(joiner_path.clone(), None, true);
    unlock_current(&founder, &founder_window, &founder_queue).await;
    unlock_current(&joiner, &joiner_window, &joiner_queue).await;
    let found = found_request(&founder_window, 1, "Founder group");
    run(&founder_queue).await;
    let found = found_value(found.await.unwrap());
    assert!(
        founder_path.join("chat-v2-removed-holds").is_dir()
            && founder_path.join("chat-v2-review-decisions").is_dir(),
        "first native Found publishes only after its exact original review mounts"
    );
    let listing = resume_request(&founder_window);
    run(&founder_queue).await;
    let listing = found_value(listing.await.unwrap());
    let [warm_founder] = listing["servers"].as_array().unwrap().as_slice() else {
        panic!("expected the original founder row");
    };
    assert_eq!(warm_founder["name"], "Founder group");
    assert_eq!(warm_founder["display_name"], "Founder");
    // The founder's startup workers may hold the table at the router.
    // Wait only for synchronous Busy and execute exactly one minted task.
    let (minted, mint_task) = unpolled_request(
        &founder_window,
        &founder_queue,
        "mint_invite_fresh",
        &serde_json::json!({ "server": found["server"], "expectedContext": found["context"] }),
        invite_mint::BUSY,
    )
    .await;
    mint_task.await;
    let code = found_value(minted.await.unwrap());
    let preview = preview_request(&joiner_window, code.as_str().unwrap().to_owned());
    run(&joiner_queue).await;
    let preview = found_value(preview.await.unwrap());
    assert_eq!(preview["approved_host_required"], true);
    assert_eq!(preview["direct_routes"], 0);
    let join_payload = |host: &str, display: &str| {
        serde_json::json!({
            "inviteHex": code, "approvedHost": host, "displayName": display,
            "serverName": "My joined group", "isDm": false, "allowSwitchboards": false,
        })
    };
    let join =
        |host, display| invite_command(&joiner_window, "join_server", join_payload(host, display));
    refused(join("localhost", "Member").await.unwrap());
    refused(join("0.0.0.0", "Member").await.unwrap());
    assert!(joiner_queue.lock().unwrap().is_empty());
    let joiner_state = joiner.state::<AppState>();
    let idle = (!block_delete_archive).then(AdmissionBarrier::new);
    *joiner_state
        .native_text
        .join_publication_idle_edge
        .lock()
        .unwrap() = idle.clone();
    let occupied = {
        let store = joiner_state.store.lock().await;
        let vault = store.as_ref().unwrap().as_text_v2().unwrap();
        vault.prepare_native_authentication(joiner_state.native_text.ui_budget.prepare().unwrap())
    };
    assert!(!occupied.is_capture_busy_cached());
    let startup = AdmissionBarrier::new();
    let history = AdmissionBarrier::new();
    *joiner_state.native_text.join_startup_edge.lock().unwrap() = Some(startup.clone());
    let original = join("127.0.0.1", "Member");
    let mut join_task = tokio::spawn(joiner_queue.lock().unwrap().pop().unwrap());
    let initial_response = tokio::time::timeout(Duration::from_secs(30), async {
        let release = async {
            SystemClock.sleep(Duration::from_millis(100)).await;
            drop(occupied);
        };
        tokio::join!(original, release).0.unwrap()
    })
    .await
    .expect("the native Join completes over the founder TCP actor");
    if let tauri::ipc::InvokeResponse::Err(error) = &initial_response {
        panic!("initial native join after metadata capture release refused: {error:?}");
    }
    let original = found_value(initial_response);
    assert_eq!(original["backend"], "text-v2");
    assert_eq!(original["name"], "My joined group");
    assert_eq!(original["display_name"], "Member");
    assert_eq!(original["channel"], found["channel"]);
    assert!(
        joiner_path.join("chat-v2-review-received").is_dir(),
        "the first native joined result already has its original receiver"
    );
    timeout(Duration::from_secs(5), startup.arrived.notified())
        .await
        .expect("Join published before starting the original row workers");
    let id = original["server"].as_u64().unwrap();
    let generation = joiner_state.ui_session_generation.load(Ordering::SeqCst);
    if !block_delete_archive {
        cancel_routed_selection(
            &joiner_window,
            &joiner_queue,
            id,
            join_payload("127.0.0.1", "Member"),
        )
        .await;
        // No workers can take these ends while startup is parked. The first
        // preparation also owns metadata. The next retains only its end.
        let (first, ..) = capture_joined_worker(&joiner_state, id, generation).await;
        let (second, ..) = capture_joined_worker(&joiner_state, id, generation).await;
        assert!(!first.is_capture_busy_cached());
        assert!(second.is_capture_busy_cached());
        let blocked = native_history_request(&joiner_window, &original, "0", None, 8);
        run(&joiner_queue).await;
        assert!(matches!(
            blocked.await.unwrap(),
            tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(history::BUSY)
        ));
        drop(first);
        let read = native_history_request(&joiner_window, &original, "0", None, 8);
        run(&joiner_queue).await;
        assert_eq!(
            found_value(read.await.unwrap())["items"],
            serde_json::json!([])
        );
        drop(second);
    }
    *joiner_state
        .native_text
        .history_capture_edge
        .lock()
        .unwrap() = Some(history.clone());
    let first_history = native_history_request(&joiner_window, &original, "0", None, 8);
    let history_task = tokio::spawn(joiner_queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(5), history.arrived.notified())
        .await
        .expect("first history read holds the original metadata slot");
    // Exercise the other startup order in the delete variant. Leave just
    // enough credit for the installed Source, with none for its provider.
    // Unlock must be able to return while this exact row waits. The normal
    // Join startup below must share that claim and the receiver must attach
    // once we release the credits and the paused history read.
    let receiver_ready = block_delete_archive.then(AdmissionBarrier::new);
    if let Some(ready) = &receiver_ready {
        *joiner_state
            .native_text
            .join_history_receive_edge
            .lock()
            .unwrap() = Some(ready.clone());
        let target = joiner_state.native_text.ui_state.original_target().unwrap();
        let mut held = Vec::new();
        while let Ok(payment) = joiner_state.native_text.ui_budget.prepare() {
            held.push(payment);
        }
        drop(held.pop().unwrap());
        timeout(
            Duration::from_secs(5),
            connected::start_current(joiner.handle(), &joiner_state, generation, &target),
        )
        .await
        .expect("provider budget pressure must not block startup");
        assert!(joiner_state.native_text.ui_budget.prepare().is_err());
        drop(held);
    }
    startup.release.notify_one();
    if receiver_ready.is_some() {
        // Finish duplicate startup before taking the table below. Waiting
        // for the probe while another start holds the UI commit would
        // invert the order of those locks.
        timeout(Duration::from_secs(5), &mut join_task)
            .await
            .expect("duplicate Join startup shares the existing worker claim")
            .unwrap();
    }
    timeout(
        Duration::from_secs(5),
        joiner_state.native_text.join_startup_busy.notified(),
    )
    .await
    .expect("startup observed the same metadata slot busy while history was paused");
    {
        let _table = joiner_state.servers.lock().await;
        timeout(
            Duration::from_secs(5),
            joiner_state.native_text.join_startup_table_busy.notified(),
        )
        .await
        .expect("startup retries a contended row lookup before attaching workers");
    }
    let (original_ingress, _, _, _) = capture_joined_worker(&joiner_state, id, generation).await;
    let (ingress, release_ingress) = BlockingIoBarrier::new();
    let held = ingress.clone();
    let holder = tokio::task::spawn_blocking(move || {
        original_ingress.hold_dependency_ingress_for_test(|| held.wait_once())
    });
    timeout(Duration::from_secs(5), ingress.arrived.notified())
        .await
        .expect("the original network ingress mutex is held");
    history.release.notify_one();
    timeout(
        Duration::from_secs(5),
        joiner_state
            .native_text
            .join_dependency_ingress_busy
            .notified(),
    )
    .await
    .expect("startup reached the actual contended dependency ingress");
    drop(release_ingress);
    assert_eq!(holder.await.unwrap(), Some(()));
    timeout(Duration::from_secs(15), history_task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        found_value(first_history.await.unwrap())["items"],
        serde_json::json!([])
    );
    if let Some(ready) = receiver_ready {
        timeout(Duration::from_secs(10), ready.arrived.notified())
            .await
            .expect("the receiver resumed on the same installed row");
        ready.release.notify_one();
    } else {
        timeout(Duration::from_secs(15), join_task)
            .await
            .expect("the original Join starts its workers after history drains")
            .unwrap();
    }
    let state = joiner.state::<AppState>();
    let instance = state
        .servers
        .lock()
        .await
        .native(&id)
        .unwrap()
        .data()
        .instance;
    let original_publication = assert_joined_connected_workers(&state, id).await;
    let received_probe = serde_json::json!({
        "server": original["server"],
        "channel": original["channel"],
        "expectedContext": original["context"],
        "receivedAction": hex::encode([249; 32]),
    });
    if !block_delete_archive {
        let occupied = hold_vault_metadata(&state).await;
        let probe = invite_command(&joiner_window, "get_message_page", received_probe.clone());
        // The same Busy can be returned before scheduling or during capture.
        // Keep the slot held in either case and require the exact refusal.
        let pending = joiner_queue.lock().unwrap().pop();
        if let Some(work) = pending {
            work.await;
        }
        assert!(matches!(
            probe.await.unwrap(),
            tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(history::BUSY)
        ));
        drop(occupied);
    }
    let probe = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        received_probe,
    )
    .await;
    assert_eq!(
        probe,
        serde_json::json!({"backend":"text-v2","scope":"received-live","item":null})
    );
    let archive_request = |row: &serde_json::Value, payload: serde_json::Value| {
        let mut body = payload;
        body["server"] = row["server"].clone();
        body["channel"] = row["channel"].clone();
        body["expectedContext"] = row["context"].clone();
        body
    };
    let reviewed = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&original, serde_json::json!({ "reviewedAfter": null })),
    )
    .await;
    assert_eq!(
        reviewed,
        serde_json::json!({
            "backend": "text-v2", "scope": "reviewed-archive-index",
            "status": "current", "ids": [], "next": null
        })
    );
    let empty_archive = serde_json::json!({
        "backend":"text-v2","scope":"received-archive-index","available":true,"ids":[],"more":false,
    });
    let probe = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            &original,
            serde_json::json!({"archiveAfter":null,"limit":8}),
        ),
    )
    .await;
    assert_eq!(probe, empty_archive);
    let missing = hex::encode([249; 32]);
    let probe = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&original, serde_json::json!({"archivedAction":missing})),
    )
    .await;
    assert_eq!(
        probe,
        serde_json::json!({"backend":"text-v2","scope":"received-archive","item":null})
    );
    let work = joined_work(&state, id).await;
    let scope =
        keep_session::current(&state, state.ui_session_generation.load(Ordering::SeqCst)).unwrap();
    let target = catcoms_replication::chat::ActionId::from_bytes([249; 32]);
    let edit = catcoms_replication::chat::ActionId::from_bytes([248; 32]);
    let delete = catcoms_replication::chat::ActionId::from_bytes([247; 32]);
    {
        let _permit = work.foreground(scope.clone()).await.unwrap();
        assert_eq!(work.reserve_archive_change(edit, target), Some(true));
        assert_eq!(work.reserve_archive_change(delete, target), Some(true));
        work.settle_archive_change(edit, target);
    }
    let probe = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&original, serde_json::json!({"archivedAction":missing})),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = probe else {
        panic!("the archive replied before its outstanding deletion settled");
    };
    assert_eq!(error.0, "A received change is waiting to be saved.");
    {
        let _permit = work.foreground(scope).await.unwrap();
        work.settle_archive_change(delete, target);
    }
    drop(work);
    let probe = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&original, serde_json::json!({"archivedAction":missing})),
    )
    .await;
    assert_eq!(
        probe,
        serde_json::json!({"backend":"text-v2","scope":"received-archive","item":null})
    );
    let probe = invite_command(
        &joiner_window,
        "get_message_page",
        archive_request(
            &original,
            serde_json::json!({"archiveAfter":null,"limit":8,"archivedAction":missing}),
        ),
    );
    refused(probe.await.unwrap());
    assert!(joiner_queue.lock().unwrap().is_empty());

    let founder_text = "Founder message on the installed native mesh";
    let sent = native_send_request(&founder_window, &found, 21, founder_text);
    run(&founder_queue).await;
    let sent = found_value(sent.await.unwrap());
    assert_eq!(sent["disposition"], "saved-local");
    let founder_action = sent["message_id"].as_str().unwrap();
    let mut raw = [0; 32];
    hex::decode_to_slice(founder_action, &mut raw).unwrap();
    let action = catcoms_replication::chat::ActionId::from_bytes(raw);
    timeout(Duration::from_secs(15), async {
        loop {
            let result = command_after_busy(
                &joiner_window,
                &joiner_queue,
                "get_message_page",
                history::BUSY,
                archive_request(
                    &original,
                    serde_json::json!({"receivedAction":founder_action}),
                ),
            )
            .await;
            if let tauri::ipc::InvokeResponse::Ok(raw) = result {
                let received: serde_json::Value = raw.deserialize().unwrap();
                if !received["item"].is_null() {
                    assert_eq!(received["item"]["text"], founder_text);
                    break;
                }
            }
            SystemClock.sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the automatic founder worker selected exact text on the joined receiver");

    use tauri::Listener;
    let delete_notices = block_delete_archive.then(|| {
        let (notices, changes) = tokio::sync::mpsc::unbounded_channel();
        let listener = founder.listen_any("chat-v2-received", move |event| {
            let body: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            let _ = notices.send(body);
        });
        (listener, changes)
    });
    let member_text = "Joined message on the founder's installed receiver";
    if let Some(idle) = &idle {
        timeout(Duration::from_secs(10), idle.arrived.notified())
            .await
            .expect("the joined publication worker checked its empty durable outbox");
    }
    let publication = (!block_delete_archive).then(|| {
        let probe = Arc::new(PublicationTurnProbe {
            before: AdmissionBarrier::new(),
            queued: Notify::new(),
            woke_from_idle: AtomicBool::new(false),
        });
        *state.native_text.publication_turn_probe.lock().unwrap() = Some(probe.clone());
        probe
    });
    let send = command_value_after_busy(
        &joiner_window,
        &joiner_queue,
        "send_message",
        sending::BUSY,
        native_send_args(&original, 20, member_text),
    )
    .await;
    let member_action = send["message_id"].as_str().unwrap();
    assert_eq!(send["ordinal"], "0");
    if let Some(idle) = idle {
        idle.release.notify_one();
    }
    if let Some(publication) = publication {
        timeout(
            Duration::from_secs(6),
            publication.before.arrived.notified(),
        )
        .await
        .expect("the original joined publication worker reached its preparation turn");
        assert!(publication.woke_from_idle.load(Ordering::SeqCst));
        let local = joined_work(&state, id).await;
        let scope = keep_session::current(&state, generation).unwrap();
        let holder = timeout(Duration::from_secs(3), local.foreground(scope))
            .await
            .expect("acquire the original row's local work permit")
            .unwrap();
        publication.before.release.notify_one();
        timeout(Duration::from_secs(3), publication.queued.notified())
            .await
            .expect("the outbox turn waits for the original row instead of dropping it");
        // Release the holder and require real TCP and durable checkpoint
        // success within the existing publication bound.
        drop(holder);
    }
    let mut phase = "founder received view";
    let mut admitted_reads = 0;
    let mut refused_reads = 0;
    let outcome = timeout(Duration::from_secs(18), async {
        loop {
            let received = invite_command(&founder_window, "get_message_page",
                archive_request(&found, serde_json::json!({"receivedAction":member_action})));
            let task = founder_queue.lock().unwrap().pop();
            if let Some(task) = task { task.await; }
            if let tauri::ipc::InvokeResponse::Ok(body) = received.await.unwrap() {
                admitted_reads += 1;
                let body: serde_json::Value = body.deserialize().unwrap();
                if !body["item"].is_null() {
                    assert_eq!(body, serde_json::json!({
                        "backend":"text-v2","scope":"received-live",
                        "item":{"action":member_action,"text":member_text,"certainty":"provisional"},
                    }));
                    break;
                }
            } else {
                refused_reads += 1;
            }
            SystemClock.sleep(Duration::from_millis(35)).await;
        }
        phase = "joined outbox checkpoint";
        admitted_reads = 0;
        refused_reads = 0;
        loop {
            let page = native_history_request(&joiner_window, &original, "0", None, 8);
            let task = joiner_queue.lock().unwrap().pop();
            if let Some(task) = task { task.await; }
            if let tauri::ipc::InvokeResponse::Ok(body) = page.await.unwrap() {
                admitted_reads += 1;
                let body: serde_json::Value = body.deserialize().unwrap();
                if body["items"][0]["status"] == "submitted" {
                    assert_eq!(body["items"][0]["action"], member_action);
                    break;
                }
            } else {
                refused_reads += 1;
            }
            SystemClock.sleep(Duration::from_millis(35)).await;
        }
    }).await;
    assert!(
        outcome.is_ok(),
        "native member publication timed out in {phase} after {admitted_reads} admitted and {refused_reads} refused reads"
    );

    let page = command_value_after_busy(
        &founder_window,
        &founder_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&found, serde_json::json!({"archiveAfter":null,"limit":8})),
    )
    .await;
    assert_eq!(
        page,
        serde_json::json!({
            "backend":"text-v2","scope":"received-archive-index","available":true,
            "ids":[member_action],"more":false,
        })
    );
    let archived = command_value_after_busy(
        &founder_window,
        &founder_queue,
        "get_message_page",
        history::BUSY,
        archive_request(&found, serde_json::json!({"archivedAction":member_action})),
    )
    .await;
    assert_eq!(
        archived,
        serde_json::json!({
            "backend":"text-v2","scope":"received-archive",
            "item":{"action":member_action,"text":member_text,"certainty":"provisional"},
        })
    );
    let audit = |row: &serde_json::Value, target| {
        archive_request(
            row,
            serde_json::json!({"auditAction":target,"auditAfter":null,"limit":8}),
        )
    };
    if let Some((listener, mut changes)) = delete_notices {
        timeout(Duration::from_secs(12), async {
            while let Some(notice) = changes.recv().await {
                if notice["action"] == member_action {
                    return;
                }
            }
            panic!("the original Create notice did not arrive");
        })
        .await
        .unwrap();
        while changes.try_recv().is_ok() {}
        let wal = root
            .path()
            .join("founder/chat-v2-received-history/history.wal");
        assert!(!wal.exists());
        let obstruction = b"incomplete history write";
        std::fs::write(&wal, obstruction).unwrap();
        let deletion = command_value_after_busy(
            &joiner_window,
            &joiner_queue,
            "delete_message",
            sending::BUSY,
            archive_request(
                &original,
                serde_json::json!({"retryToken":hex::encode([30;32]), "messageId":member_action,
                    "expectedRevision":member_action}),
            ),
        )
        .await;
        assert_eq!(deletion["disposition"], "saved-local");
        let action_id = |hex: &str| {
            catcoms_replication::chat::ActionId::from_bytes(
                hex::decode(hex).unwrap().try_into().unwrap(),
            )
        };
        let action = action_id(deletion["message_id"].as_str().unwrap());
        let target = action_id(member_action);
        let state = founder.state::<AppState>();
        let work = joined_work(&state, found["server"].as_u64().unwrap()).await;
        timeout(Duration::from_secs(18), async {
            while let Some(notice) = changes.recv().await {
                if notice["action"] == member_action {
                    assert_eq!(notice["context"], found["context"]);
                    assert_eq!(notice["server"], found["server"]);
                    if work
                        .unsettled_archive_changes(target)
                        .unwrap()
                        .contains(&Some(action))
                    {
                        return;
                    }
                }
            }
            panic!("the invalidation listener closed");
        })
        .await
        .expect("the original founder row invalidates the displayed Create before settlement");
        let result = command_after_busy(
            &founder_window,
            &founder_queue,
            "get_message_page",
            history::BUSY,
            archive_request(&found, serde_json::json!({"receivedAction":member_action})),
        )
        .await;
        refused(result);
        assert_eq!(std::fs::read(&wal).unwrap(), obstruction);
        founder.unlisten(listener);
        std::fs::remove_file(wal).unwrap();
        for state in [founder.state::<AppState>(), joiner.state::<AppState>()] {
            let close = register_vault_close(&state).await.unwrap();
            sources::close_server_rows(&state, &SystemClock)
                .await
                .unwrap();
            drop(close);
        }
        return;
    }
    let warm_audit = command_value_after_busy(
        &founder_window,
        &founder_queue,
        "get_message_page",
        history::BUSY,
        audit(&found, None),
    )
    .await;
    assert_eq!(warm_audit["scope"], "selected-shared-history-audit");
    assert!(warm_audit["target"].is_null());
    assert_eq!(warm_audit["items"].as_array().unwrap().len(), 1);
    assert_eq!(warm_audit["items"][0]["action"], member_action);
    assert_eq!(warm_audit["items"][0]["body"]["text"], member_text);
    for field in ["signer", "admission", "original_digest"] {
        assert_eq!(warm_audit["items"][0][field].as_str().unwrap().len(), 64);
    }
    let denied = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "get_message_page",
        history::BUSY,
        audit(&original, Some(member_action)),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = denied else {
        panic!("a joined row returned the founder's retained records");
    };
    assert_eq!(
        error.0,
        "Only the server owner can inspect retained records."
    );

    // The saved native row can be reported after the actual founder retires.
    let locked = snapshot_request(&founder_window, None);
    run(&founder_queue).await;
    assert!(snapshot_result(locked.await.unwrap())["continuity_error"].is_null());
    let retry = command_after_busy(
        &joiner_window,
        &joiner_queue,
        "join_server",
        joining::BUSY,
        join_payload("127.0.0.1", "Member"),
    )
    .await;
    assert_eq!(found_value(retry), original);
    let changed = join("127.0.0.1", "Changed member");
    run(&joiner_queue).await;
    refused(changed.await.unwrap());
    assert_eq!(
        state
            .servers
            .lock()
            .await
            .native(&id)
            .unwrap()
            .data()
            .instance,
        instance
    );
    let listed = resume_request(&joiner_window);
    run(&joiner_queue).await;
    let listed = found_value(listed.await.unwrap());
    assert_eq!(
        listed["servers"].as_array().unwrap(),
        std::slice::from_ref(&original)
    );
    let local = joined_work(&state, id)
        .await
        .foreground(
            keep_session::current(&state, state.ui_session_generation.load(Ordering::SeqCst))
                .unwrap(),
        )
        .await
        .unwrap();
    let empty = native_history_request(&joiner_window, &original, "0", None, 8);
    let pending = run(&joiner_queue);
    tokio::pin!(pending);
    assert!(timeout(Duration::from_millis(15), &mut pending)
        .await
        .is_err());
    drop(local);
    pending.await;
    let empty = found_value(empty.await.unwrap());
    assert_eq!(empty["end_exclusive"], "1");
    assert_eq!(empty["items"][0]["action"], member_action);
    let send = native_send_request(&joiner_window, &original, 9, "Joined message");
    run(&joiner_queue).await;
    let saved = found_value(send.await.unwrap());
    assert_eq!(saved["disposition"], "saved-local");
    assert!(saved["message_id"]
        .as_str()
        .is_some_and(|id| id.len() == 64));
    let history = native_history_request(&joiner_window, &original, "0", None, 8);
    run(&joiner_queue).await;
    let history = found_value(history.await.unwrap());
    assert_eq!(history["scope"], "own-saved-originals");
    assert_eq!(history["end_exclusive"], "2");
    assert_eq!(history["items"][1]["action"], saved["message_id"]);
    assert_eq!(history["items"][1]["body"]["text"], "Joined message");
    let locked = snapshot_request(&joiner_window, None);
    run(&joiner_queue).await;
    assert!(snapshot_result(locked.await.unwrap())["continuity_error"].is_null());

    let saved_pins =
        std::fs::read(joiner_path.join("chat-critical-namespaces.joined-pin.index")).unwrap();
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    assert_joined_publication_stopped(original_publication).await;
    drop(close);
    drop(joiner);
    let (reopened, window, queue) = app(joiner_path.clone(), None, true);
    let wrong = invoke(&window, "1", "different secret");
    run(&queue).await;
    refused(wrong.await.unwrap());
    let state = reopened.state::<AppState>();
    assert!(state.store.lock().await.is_none());
    assert!(state.servers.lock().await.native(&id).is_none());
    let unlocked = invoke(&window, "1", SECRET);
    run(&queue).await;
    let restored = found_value(unlocked.await.unwrap());
    let restored = restored["servers"].as_array().unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0], original);
    let code_text = code.as_str().unwrap();
    let wire = hex::decode(code_text).unwrap();
    let invite = catcoms_app::store::NativeTextInvitePacketData::decode(&wire).unwrap();
    let expires = invite.binding().spec_data().expires_at_ms;
    state
        .native_text
        .invite_preview_now
        .store(expires, Ordering::SeqCst);
    // The product repeats this metadata read if a mounted worker temporarily
    // holds its permit. The expiry and original membership checks still run.
    let preview = command_value_after_busy(
        &window,
        &queue,
        "preview_invite",
        invite_preview::BUSY,
        serde_json::json!({"inviteHex": code_text}),
    )
    .await;
    assert_eq!(preview["expires_at_ms"], expires);
    assert_eq!(preview["approved_host_required"], true);
    let recovered_publication = assert_joined_connected_workers(&state, id).await;
    // A reopened row can already be recovering in the background. A
    // synchronous Busy schedules no task and preserves the original token.
    let retry = command_value_after_busy(
        &window,
        &queue,
        "send_message",
        sending::BUSY,
        native_send_args(&restored[0], 9, "Joined message"),
    )
    .await;
    assert_eq!(retry, saved);
    let page = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            &restored[0],
            serde_json::json!({"start":"0","endExclusive":"2","limit":8}),
        ),
    )
    .await;
    assert_eq!(page, history);
    let changed = command_after_busy(
        &window,
        &queue,
        "send_message",
        sending::BUSY,
        serde_json::json!({
            "server": restored[0]["server"],
            "channel": restored[0]["channel"],
            "expectedContext": restored[0]["context"],
            "retryToken": hex::encode([9; 32]),
            "text": "Changed joined message",
            "replyTo": null,
        }),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = changed else {
        panic!("changed payload reused a saved message token");
    };
    assert_eq!(
        error.0.as_str(),
        Some("This retry belongs to a different message request.")
    );

    let founder_state = founder.state::<AppState>();
    let close = register_vault_close(&founder_state).await.unwrap();
    sources::close_server_rows(&founder_state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    drop(founder_window);
    drop(founder);

    let fresh = invite_command(
        &window,
        "send_message",
        archive_request(
            &restored[0],
            serde_json::json!({
                "retryToken":hex::encode([10;32]),
                "text":"Message after restart", "replyTo":member_action,
            }),
        ),
    );
    run(&queue).await;
    let fresh = found_value(fresh.await.unwrap());
    assert_eq!(fresh["disposition"], "saved-local");
    assert_eq!(fresh["ordinal"], "2");
    assert_ne!(fresh["message_id"], saved["message_id"]);
    let fixed_page = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            &restored[0],
            serde_json::json!({"start":"0","endExclusive":"2","limit":8}),
        ),
    )
    .await;
    assert_eq!(fixed_page, history);
    let probe = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            &restored[0],
            serde_json::json!({"archiveAfter":null,"limit":8}),
        ),
    )
    .await;
    assert_eq!(
        probe,
        serde_json::json!({
            "backend":"text-v2","scope":"received-archive-index","available":true,"ids":[founder_action],"more":false,
        })
    );
    let probe = command_value_after_busy(
        &window,
        &queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            &restored[0],
            serde_json::json!({"archivedAction":founder_action}),
        ),
    )
    .await;
    assert_eq!(
        probe,
        serde_json::json!({
            "backend":"text-v2","scope":"received-archive",
            "item":{"action":founder_action,"text":founder_text,"certainty":"provisional"},
        })
    );
    assert_eq!(
        std::fs::read(joiner_path.join("chat-critical-namespaces.joined-pin.index")).unwrap(),
        saved_pins
    );
    let (reopened_founder, founder_window, founder_queue) =
        app(root.path().join("founder"), None, true);
    // This test opens an explicit TCP route while founder metadata is held.
    // Give the returning founder a separate LAN so the member cannot deliver
    // its frame during the earlier audit reads, before that barrier is armed.
    reopened_founder.manage(super::workspace_delivery::IsolatedPeerNetwork);
    let wrong = invoke(&founder_window, "1", "different secret");
    run(&founder_queue).await;
    refused(wrong.await.unwrap());
    let state = reopened_founder.state::<AppState>();
    assert!(state.store.lock().await.is_none());
    assert!(state.servers.lock().await.native_iter().next().is_none());
    let unlock = invoke(&founder_window, "1", SECRET);
    run(&founder_queue).await;
    let restored = found_value(unlock.await.unwrap());
    let rows = restored["servers"].as_array().unwrap();
    let [founder_row] = rows.as_slice() else {
        panic!("expected the restored founder row");
    };
    for field in ["server", "name", "display_name", "channel", "backend"] {
        assert_eq!(
            founder_row[field], warm_founder[field],
            "restored founder {field}"
        );
    }
    let archived = command_value_after_busy(
        &founder_window,
        &founder_queue,
        "get_message_page",
        history::BUSY,
        archive_request(
            founder_row,
            serde_json::json!({ "archivedAction": member_action }),
        ),
    )
    .await;
    assert_eq!(archived["item"]["action"], member_action);
    assert_eq!(archived["item"]["text"], member_text);
    let cold_audit = command_value_after_busy(
        &founder_window,
        &founder_queue,
        "get_message_page",
        history::BUSY,
        audit(founder_row, Some(member_action)),
    )
    .await;
    assert_eq!(cold_audit["target"], member_action);
    assert_eq!(cold_audit["items"], warm_audit["items"]);
    let page = native_history_request(&founder_window, founder_row, "0", None, 8);
    run(&founder_queue).await;
    let own = found_value(page.await.unwrap());
    assert_eq!(own["items"][0]["action"], founder_action);
    assert_eq!(own["items"][0]["body"]["text"], founder_text);
    let retry = native_send_request(&founder_window, founder_row, 21, founder_text);
    run(&founder_queue).await;
    assert_eq!(
        found_value(retry.await.unwrap())["message_id"],
        founder_action
    );
    let reply_to = |target: &str| {
        invite_command(
            &founder_window,
            "send_message",
            archive_request(
                founder_row,
                serde_json::json!({
                    "retryToken":hex::encode([22;32]),
                    "text":"Founder message after restart", "replyTo":target,
                }),
            ),
        )
    };
    let missing_parent = "ab".repeat(32);
    let unavailable = reply_to(&missing_parent);
    run(&founder_queue).await;
    refused(unavailable.await.unwrap());
    let send = reply_to(member_action);
    run(&founder_queue).await;
    let saved = found_value(send.await.unwrap());
    assert_eq!(saved["disposition"], "saved-local");
    assert_ne!(saved["message_id"], founder_action);
    let retry = reply_to(member_action);
    run(&founder_queue).await;
    assert_eq!(found_value(retry.await.unwrap()), saved);
    let changed = reply_to(founder_action);
    run(&founder_queue).await;
    refused(changed.await.unwrap());
    let page = native_history_request(&founder_window, founder_row, "0", None, 8);
    run(&founder_queue).await;
    let originals = found_value(page.await.unwrap());
    assert_eq!(originals["items"][1]["action"], saved["message_id"]);
    assert_eq!(originals["items"][1]["body"]["reply_to"], member_action);

    timeout(
        Duration::from_secs(15),
        state.native_text.founder_ingress_ready.notified(),
    )
    .await
    .expect("the cold founder has subscribed on its original mesh");
    // Check exclusive ownership on the resumed row before reconnecting.
    // A duplicate attachment pays for a complete physical subscription
    // proof before checking the lane. Once traffic resumes that probe can
    // queue behind the very requests that demonstrate a working receiver.
    // The post-reconnect exchange below still checks the signed parent
    // over the actual live connection, independently of this Busy result.
    let founder_generation = state.ui_session_generation.load(Ordering::SeqCst);
    let source = {
        let target = state.native_text.ui_state.original_target().unwrap();
        let account = keep_session::current(&state, founder_generation).unwrap();
        let mut paid = Some(state.native_text.ui_budget.prepare().unwrap());
        let table = state.servers.lock().await;
        let founder_id = founder_row["server"].as_u64().unwrap();
        connected::Source::for_row(
            founder_generation,
            &target,
            table.native(&founder_id).unwrap(),
            account,
            &mut paid,
        )
        .unwrap()
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let permit = source
                .member_work()
                .foreground(source.negative())
                .await
                .unwrap();
            if let Some(preparation) = source.capture(&state).await {
                let scope = source.negative();
                let channel = source.channel();
                let attached = tauri::async_runtime::spawn_blocking(move || {
                    let _permit = permit;
                    preparation.attach_founder_dependency_provider(channel, scope)
                })
                .await
                .unwrap();
                if matches!(attached, Err(catcoms_app::store::V2MemberSaveRefusal::Busy)) {
                    break;
                }
                drop(attached);
            } else {
                drop(permit);
            }
            SystemClock.sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the resumed native founder's dependency receiver owns the original lane");
    drop(source);
    let occupied = hold_vault_metadata(&state).await;
    let reconnect = invite_command(
        &window,
        "join_server",
        serde_json::json!({
            "inviteHex":code, "approvedHost":"127.0.0.1", "displayName":"Member",
            "serverName":"New group", "isDm":false, "allowSwitchboards":false,
        }),
    );
    run(&queue).await;
    let reconnect_response = reconnect.await.unwrap();
    assert!(
        matches!(reconnect_response, tauri::ipc::InvokeResponse::Ok(_)),
        "original joined row reconnect after restart"
    );
    assert_eq!(found_value(reconnect_response), original);
    timeout(
        Duration::from_secs(20),
        state.native_text.founder_receive_busy.notified(),
    )
    .await
    .expect("a reconnected member frame reached the held founder metadata slot");
    drop(occupied);
    for (window, queue, row, action, expected) in [
        (
            &window,
            &queue,
            &original,
            &saved["message_id"],
            "Founder message after restart",
        ),
        (
            &founder_window,
            &founder_queue,
            founder_row,
            &fresh["message_id"],
            "Message after restart",
        ),
    ] {
        let received = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let reply = command_after_busy(
                    window,
                    queue,
                    "get_message_page",
                    history::BUSY,
                    archive_request(row, serde_json::json!({"archivedAction":action})),
                )
                .await;
                match reply {
                    tauri::ipc::InvokeResponse::Ok(body) => {
                        let value = body.deserialize::<serde_json::Value>().unwrap();
                        if !value["item"].is_null() {
                            assert_eq!(&value["item"]["action"], action);
                            break value;
                        }
                    }
                    tauri::ipc::InvokeResponse::Err(error)
                        if error.0 == "A received change is waiting to be saved." => {}
                    tauri::ipc::InvokeResponse::Err(error) => {
                        panic!("the waiting archive read refused: {error:?}")
                    }
                }
                SystemClock.sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!("the offline original was not received after reconnect: {expected}")
        });
        assert_eq!(received["item"]["text"], expected);
    }
    assert_eq!(
        std::fs::read(joiner_path.join("chat-critical-namespaces.joined-pin.index")).unwrap(),
        saved_pins,
    );

    let joined_state = reopened.state::<AppState>();
    let packet = hex::decode(code.as_str().unwrap()).unwrap();
    let peer = catcoms_app::store::NativeTextInvitePacketData::decode(&packet)
        .unwrap()
        .connected_peer_data();
    let founder_saved = action;
    let joined_generation = joined_state.ui_session_generation.load(Ordering::SeqCst);
    let joined_work = joined_work(&joined_state, id).await;
    let joined_session = keep_session::current(&joined_state, joined_generation).unwrap();
    let mut last_refusal = String::new();
    let recovered_parent = tokio::time::timeout(Duration::from_secs(28), async {
        loop {
            let guard = joined_work
                .foreground(joined_session.clone())
                .await
                .unwrap();
            let (prepare, selection, channel, scope) =
                capture_joined_worker(&joined_state, id, joined_generation).await;
            let exchange = prepare.prepare_dependency_exchange(
                &selection,
                channel,
                peer,
                founder_saved,
                scope,
                &mut OsCryptoRng,
            );
            drop(guard);
            match exchange {
                Ok(exchange) => {
                    match tokio::time::timeout(Duration::from_secs(8), exchange.receive()).await {
                        Ok(Ok(reply)) => {
                            let _guard = joined_work
                                .foreground(joined_session.clone())
                                .await
                                .unwrap();
                            let (prepare, selection, _, scope) =
                                capture_joined_worker(&joined_state, id, joined_generation).await;
                            let original = prepare
                                .open_dependency_response(&selection, reply, &scope)
                                .unwrap()
                                .expect("the cold founder has its exact original outbox receipt");
                            assert_eq!(original.action_id_data(), founder_saved);
                            break;
                        }
                        Ok(Err(error)) => last_refusal = format!("transport reported {error:?}"),
                        Err(_) => last_refusal = "transport timed out".into(),
                    }
                }
                Err(error) => last_refusal = format!("preparation reported {error:?}"),
            }
            SystemClock.sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        recovered_parent.is_ok(),
        "the cold founder's native worker did not answer: {last_refusal}"
    );
    drop(joined_work);
    let close = register_vault_close(&joined_state).await.unwrap();
    sources::close_server_rows(&joined_state, &SystemClock)
        .await
        .unwrap();
    assert_joined_publication_stopped(recovered_publication).await;
    drop(close);
    // Changing only the original founder source must withhold the prepared
    // audit even though the UI generation and table entry still match.
    let edge = AdmissionBarrier::new();
    *state.native_text.text_reply_edge.lock().unwrap() = Some(edge.clone());
    let late = invite_command(
        &founder_window,
        "get_message_page",
        audit(founder_row, Some(member_action)),
    );
    let task = tokio::spawn(founder_queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(10), edge.arrived.notified())
        .await
        .expect("an authorized audit held its exact records before native publication");
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    {
        let table = state.servers.lock().await;
        let row = table
            .native(&founder_row["server"].as_u64().unwrap())
            .unwrap();
        row.data()
            .selection
            .founder()
            .unwrap()
            .close_original_cached();
    }
    edge.release.notify_one();
    task.await.unwrap();
    refused(late.await.unwrap());
    assert_eq!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    *state.native_text.text_reply_edge.lock().unwrap() = None;
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
}

async fn assert_joined_connected_workers(
    state: &AppState,
    id: u64,
) -> std::sync::Weak<server_table::NativeMemberWork> {
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let work = joined_work(state, id).await;
    let _local = work
        .foreground(keep_session::current(state, generation).unwrap())
        .await
        .unwrap();
    assert!(Arc::strong_count(&work) >= 3);
    let (preparation, selection, _, scope) = capture_joined_worker(state, id, generation).await;
    let result = tauri::async_runtime::spawn_blocking(move || {
        preparation.attach_dependency_provider_checked(&selection, scope)
    })
    .await
    .unwrap();
    assert!(matches!(
        result,
        Err(catcoms_app::store::NativeTextJoinedDependencyAttachRefusal::Occupied)
    ));
    let (preparation, selection, channel, scope) =
        capture_joined_worker(state, id, generation).await;
    let listener = tauri::async_runtime::spawn_blocking(move || {
        preparation.prepare_member_ingress(&selection, channel, scope)
    })
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(
        listener.open().await,
        Err(catcoms_net::NativeChatMemberGossipError::Busy)
    ));
    Arc::downgrade(&work)
}

async fn capture_joined_worker(
    state: &AppState,
    id: u64,
    generation: u64,
) -> (
    catcoms_app::store::NativeTextJoinedSelectionPreparation<OsCryptoRng>,
    catcoms_app::store::NativeTextJoinedRowSelection,
    u128,
    catcoms_rt::RequestCancellation,
) {
    let target = state.native_text.ui_state.original_target().unwrap();
    let mut ui = Some(
        founding::ui_capture(state, generation, &target)
            .await
            .unwrap(),
    );
    let mut preparation = None;
    let (selection, channel, scope) = {
        let _commit = require_ui_session_generation(state, generation)
            .await
            .unwrap();
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        let original = table.native(&id).unwrap();
        let server_table::NativeSelection::Joined(selection) = &original.data().selection else {
            panic!("the registered row must still be the original joined source");
        };
        let scope = original
            .scope(keep_session::current(state, generation).unwrap())
            .unwrap();
        state
            .native_text
            .sources
            .capture_joined_member(&store, &mut ui, selection, &mut preparation)
            .unwrap();
        (selection.clone(), original.data().channel, scope)
    };
    (preparation.unwrap(), selection, channel, scope)
}

async fn joined_work(state: &AppState, id: u64) -> Arc<server_table::NativeMemberWork> {
    state
        .servers
        .lock()
        .await
        .native(&id)
        .unwrap()
        .data()
        .member_work
        .clone()
}

async fn assert_joined_publication_stopped(
    original: std::sync::Weak<server_table::NativeMemberWork>,
) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while original.strong_count() != 0 {
            SystemClock.sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the publication worker should release the original closed row");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_connected_join_cold_idle_unlock_requires_the_existing_vault() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (first, main, queue) = app(path.clone(), None, true);
    unlock_current(&first, &main, &queue).await;
    let pin_path = path.join("chat-critical-namespaces.joined-pin.index");
    let vault_path = path.join("vault.bin");
    let original = std::fs::read(&vault_path).unwrap();
    let pin = std::fs::read(&pin_path).unwrap();
    let identities = [&vault_path, &pin_path].map(|file| {
        catcoms_storage::kept::session_id(&std::fs::File::open(file).unwrap()).unwrap()
    });

    let (second, main, queue) = app(path.clone(), None, true);
    let contender = invoke(&main, "1", SECRET);
    run(&queue).await;
    refused(contender.await.unwrap());
    {
        let state = first.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop(close);
    }
    drop(first);

    let wrong = invoke(&main, "1", "a different secret");
    run(&queue).await;
    refused(wrong.await.unwrap());
    let state = second.state::<AppState>();
    assert_locked(&state).await;
    assert!(state.store.lock().await.is_none());
    unlock_current(&second, &main, &queue).await;
    for (file, identity) in [&vault_path, &pin_path].into_iter().zip(identities) {
        assert!(matches!(
            catcoms_storage::kept::session_at(file, identity),
            catcoms_storage::kept::SessionAt::Ours
        ));
    }
    assert_eq!(std::fs::read(&vault_path).unwrap(), original);
    assert_eq!(std::fs::read(&pin_path).unwrap(), pin);

    let founded = found_request(&main, 1, "Founded after restart");
    run(&queue).await;
    let founded = found_value(founded.await.unwrap());
    assert!(founded["server"].is_u64());
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    let (third, main, queue) = app(path, None, true);
    unlock_current(&third, &main, &queue).await;
    let row = resume_request(&main);
    run(&queue).await;
    let row = found_value(row.await.unwrap());
    let [reopened] = row["servers"].as_array().unwrap().as_slice() else {
        panic!("expected the original founder created after the first reopen");
    };
    assert_eq!(reopened["server"], founded["server"]);
    assert_eq!(reopened["context"], founded["context"]);
    assert_eq!(reopened["channel"], founded["channel"]);
    for (file, identity) in [&vault_path, &pin_path].into_iter().zip(identities) {
        assert!(matches!(
            catcoms_storage::kept::session_at(file, identity),
            catcoms_storage::kept::SessionAt::Ours
        ));
    }
    assert_eq!(std::fs::read(&vault_path).unwrap(), original);
    assert_eq!(std::fs::read(&pin_path).unwrap(), pin);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_final_publication_cannot_cross_actual_whole_close() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let edge = AdmissionBarrier::new();
    let state = app.state::<AppState>();
    *state.native_text.found_publication_edge.lock().unwrap() = Some(edge.clone());
    let reply = found_request(&main, 1, "Paused");
    let task = queue.lock().unwrap().pop().unwrap();
    let task = tokio::spawn(task);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    assert!(state.servers.lock().await.is_empty());
    let close = register_vault_close(&state).await.unwrap();
    timeout(
        Duration::from_secs(60),
        sources::close_server_rows(&state, &SystemClock),
    )
    .await
    .unwrap()
    .unwrap();
    catcoms_storage::acquire_vault_session(&path).unwrap();
    edge.release.notify_one();
    task.await.unwrap();
    refused(reply.await.unwrap());
    assert!(state.servers.lock().await.is_empty());
    drop(close);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_found_old_unpolled_invoke_and_lost_reply_keep_exact_original_custody() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let before = index(&path);
    let old = found_request(&main, 1, "Original");
    assert_eq!(queue.lock().unwrap().len(), 1);
    lock_session_outcome_inner(&state, None).await;
    run(&queue).await;
    refused(old.await.unwrap());
    assert_eq!(
        index(&path),
        before,
        "old unpolled founding must perform no birth"
    );
    assert!(state.servers.lock().await.is_empty());
    unlock_current(&app, &main, &queue).await;

    let observer = found_request(&main, 1, "Original");
    drop(observer); // native job still owns all work despite the lost reply
    run(&queue).await;
    let (id, instance, original) = {
        let table = state.servers.lock().await;
        assert_eq!(table.native_iter().count(), 1);
        let (id, row) = table.native_iter().next().unwrap();
        (*id, row.data().instance, row.data().selection.clone())
    };
    let retry = found_request(&main, 1, "Original");
    run(&queue).await;
    assert_eq!(found_value(retry.await.unwrap())["server"], id);
    let table = state.servers.lock().await;
    assert_eq!(table.len(), 1);
    let row = table.native(&id).unwrap().data();
    assert_eq!(row.instance, instance);
    assert!(row.selection.same_original(&original));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_send_counted_final_preparation_retires_without_waiting_for_close_commit() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.send_final_edge.lock().unwrap() = Some(edge.clone());
    let reply = native_send_request(&main, &found, 4, "Before close");
    let send = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let prelude = register_vault_close(&state).await.unwrap();
    let handle = app.handle().clone();
    let closing = tokio::spawn(async move {
        sources::close_server_rows(&handle.state::<AppState>(), &SystemClock).await
    });
    // This signal follows an actual Root try_retire -> Pending, not merely a
    // task scheduling pause. The prepared Source work still belongs to send.
    timeout(
        Duration::from_secs(60),
        state.native_text.source_retirement_waiting.notified(),
    )
    .await
    .unwrap();
    assert!(!closing.is_finished());
    assert!(state.ui_session_commit.try_lock().is_ok());
    assert!(state.servers.try_lock().is_ok());
    assert_eq!(
        state.servers.lock().await.len(),
        1,
        "retain the same fenced row during incomplete drainage"
    );
    edge.release.notify_one();
    send.await.unwrap();
    refused(reply.await.unwrap());
    timeout(Duration::from_secs(60), closing)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(state.servers.lock().await.is_empty());
    catcoms_storage::acquire_vault_session(&path).unwrap();
    drop(prelude);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_send_lost_observer_keeps_actual_admitted_io_ahead_of_lock_completion() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state.native_text.send_io_edge.lock().unwrap() = Some(edge.clone());
    // This scenario starts *after* the router admitted real I/O. Mount workers
    // can temporarily take the row before admission. Preserve the send token
    // and retry only an explicit busy response until the actual barrier is reached.
    let (observer, send) = timeout(Duration::from_secs(60), async {
        loop {
            let mut observer = native_send_request(&main, &found, 5, "Saved despite lost reply");
            let task = queue.lock().unwrap().pop().map(tokio::spawn);
            tokio::select! {
                _ = edge.arrived.notified(), if task.is_some() => {
                    break (observer, task.expect("file I/O has an admitted worker"));
                }
                reply = &mut observer => {
                    assert!(matches!(reply.unwrap(), tauri::ipc::InvokeResponse::Err(e)
                        if e.0.as_str() == Some(sending::BUSY)));
                    if let Some(task) = task {
                        task.await.unwrap();
                    }
                }
            }
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the real send entered its file job");
    drop(observer);
    // The real admitted file job owns both guards before any IO starts. The
    // pause supplies no authority; releasing it executes actual encrypted IO.
    assert!(state.ui_session_commit.try_lock().is_err());
    let locking = lock_session_outcome_inner(&state, None);
    tokio::pin!(locking);
    pending_once(locking.as_mut()).await;
    assert!(state.session_lock_requested.load(Ordering::SeqCst));
    drop(release);
    send.await.unwrap();
    locking.await;
    *state.native_text.send_io_edge.lock().unwrap() = None;
    unlock_current(&app, &main, &queue).await;
    let replay = || {
        command_value_after_busy(
            &main,
            &queue,
            "send_message",
            sending::BUSY,
            native_send_args(&found, 5, "Saved despite lost reply"),
        )
    };
    let saved = replay().await;
    assert_eq!(saved["disposition"], "saved-local");
    assert_eq!(saved["ordinal"], "0");
    assert_eq!(replay().await, saved);
}
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_local_departure_orders_lock_admission_and_keeps_a_lost_receipt() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let found = found_request(&main, 1, "Original");
    run(&queue).await;
    let found = found_value(found.await.unwrap());
    let state = app.state::<AppState>();
    let server = found["server"].as_u64().unwrap();
    let leave = || {
        invite_command(
            &main,
            departure::COMMAND,
            serde_json::json!({
                "server": server,
                "expectedContext": found["context"],
            }),
        )
    };
    let leave_at = async |edge: &AdmissionBarrier| {
        timeout(Duration::from_secs(60), async {
            loop {
                // Ordinary founder work can yield Busy before the barrier.
                // Observe the actual reply, including a router refusal that
                // never scheduled a worker.
                let mut reply = leave();
                let task = queue.lock().unwrap().pop().map(tokio::spawn);
                let result = tokio::select! {
                    biased;
                    _ = edge.arrived.notified() => {
                        break (reply, task.expect("the Leave at the barrier owns its worker"));
                    }
                    result = &mut reply => result.expect("the Leave command replied"),
                };
                if let Some(task) = task {
                    task.await.unwrap();
                }
                let tauri::ipc::InvokeResponse::Err(error) = result else {
                    panic!("Leave completed without waiting at its admission barrier");
                };
                assert!(
                    matches!(error.0.as_str(), Some(departure::BUSY | founding::BUSY)),
                    "Leave stopped before the admission barrier: {}",
                    error.0
                );
                SystemClock.sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the original Leave reaches its barrier within the existing bound")
    };
    let current = path.join("chat-critical-namespaces.bin");
    let original_catalog = std::fs::read(&current).unwrap();
    let original_index = index(&path);

    let edge = AdmissionBarrier::new();
    *state.native_text.departure_before_admission.lock().unwrap() = Some(edge.clone());
    let (old, old_task) = leave_at(&edge).await;
    let _locked = lock_session_outcome_inner(&state, None).await;
    unlock_current(&app, &main, &queue).await;
    edge.release.notify_one();
    old_task.await.unwrap();
    refused(old.await.unwrap());
    assert!(state.servers.lock().await.native(&server).is_some());
    assert_eq!(std::fs::read(&current).unwrap(), original_catalog);

    let expect_busy = |reply| {
        let tauri::ipc::InvokeResponse::Err(error) = reply else {
            panic!("pre-admission contention must not close the conversation");
        };
        assert_eq!(error.0, departure::BUSY);
    };
    // The cold-reopened founder still owns its original row. A paid
    // registry reader can occupy its physical preflight slot.
    let metadata = hold_vault_metadata(&state).await;
    let contended = leave();
    run(&queue).await;
    expect_busy(contended.await.unwrap());
    assert!(state.servers.lock().await.native(&server).is_some());
    assert_eq!(std::fs::read(&current).unwrap(), original_catalog);
    drop(metadata);

    // Reserve the exact source's retirement claim without entering its
    // fence. Final native admission must also remain retryable.
    let release_claim = {
        let store = state.store.lock().await;
        let mut held = None;
        state
            .native_text
            .sources
            .capture_join(&store, departure::BUSY, |sources, _| {
                held = sources.hold_local_departure_claim_for_test();
                Ok(())
            })
            .unwrap();
        held.expect("the original live retirement claim")
    };
    let final_edge = AdmissionBarrier::new();
    *state.native_text.departure_before_admission.lock().unwrap() = Some(final_edge.clone());
    let (contended, contending) = leave_at(&final_edge).await;
    final_edge.release.notify_one();
    contending.await.unwrap();
    expect_busy(contended.await.unwrap());
    assert!(state.servers.lock().await.native(&server).is_some());
    assert_eq!(std::fs::read(&current).unwrap(), original_catalog);
    release_claim();
    departure::assert_coalesced_busy_for_test(
        &state,
        server,
        membership::decode_exact_hex(found["context"].as_str().unwrap()).unwrap(),
    )
    .await;

    // The controller can refuse before the Root's claim check. The exact
    // coalesced receipt must still report the same Busy as the IPC owner.
    let controller_edge = AdmissionBarrier::new();
    *state.native_text.departure_before_admission.lock().unwrap() = Some(controller_edge.clone());
    let (contended, contending) = leave_at(&controller_edge).await;
    let (record_edge, release_record) = BlockingIoBarrier::new();
    let handle = app.handle().clone();
    let holder = tauri::async_runtime::spawn_blocking({
        let record_edge = record_edge.clone();
        move || {
            handle
                .state::<AppState>()
                .native_text
                .sources
                .with_record_held_for_test(|| record_edge.wait_once());
        }
    });
    timeout(Duration::from_secs(60), record_edge.arrived.notified())
        .await
        .expect("the original controller record is held");
    controller_edge.release.notify_one();
    timeout(Duration::from_secs(60), contending)
        .await
        .unwrap()
        .unwrap();
    expect_busy(contended.await.unwrap());
    departure::assert_coalesced_busy_for_test(
        &state,
        server,
        membership::decode_exact_hex(found["context"].as_str().unwrap()).unwrap(),
    )
    .await;
    assert!(state.servers.lock().await.native(&server).is_some());
    assert_eq!(std::fs::read(&current).unwrap(), original_catalog);
    drop(release_record);
    holder.await.unwrap();

    let edge = AdmissionBarrier::new();
    *state.native_text.departure_after_admission.lock().unwrap() = Some(edge.clone());
    let (lost, task) = leave_at(&edge).await;
    drop(lost);
    let lane = &state.native_text.departure;
    let observers = (1..departure::MAX_OBSERVERS)
        .map(|_| leave())
        .collect::<Vec<_>>();
    // Even unpolled duplicate tasks own an observer slot at router admission.
    let excess = leave();
    assert_eq!(queue.lock().unwrap().len(), observers.len());
    expect_busy(excess.await.unwrap());
    assert_eq!(lane.available_observers(), 0);
    let observers = observers
        .into_iter()
        .map(|reply| (reply, tokio::spawn(run(&queue))))
        .collect::<Vec<_>>();
    let locking = lock_session_outcome_inner(&state, None);
    tokio::pin!(locking);
    pending_once(locking.as_mut()).await;
    assert!(state.session_lock_requested.load(Ordering::SeqCst));
    timeout(Duration::from_secs(5), async {
        for (reply, worker) in observers {
            let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
                panic!("an observer from the locked session returned success");
            };
            assert_eq!(error.0, listing::STALE);
            worker.await.unwrap();
        }
        while lane.available_observers() != departure::MAX_OBSERVERS {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("Lock releases all IPC slots while the admitted Leave is still parked");
    assert!(state.servers.lock().await.native(&server).is_some());
    assert_eq!(std::fs::read(&current).unwrap(), original_catalog);
    edge.release.notify_one();
    timeout(Duration::from_secs(60), task)
        .await
        .unwrap()
        .unwrap();
    timeout(Duration::from_secs(60), locking).await.unwrap();

    assert!(state.servers.lock().await.is_empty());
    let selected = std::fs::read(&current).unwrap();
    assert_ne!(selected, original_catalog);
    assert_eq!(index(&path), original_index);
    unlock_current(&app, &main, &queue).await;
    let retry = leave();
    run(&queue).await;
    assert!(matches!(
        retry.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    assert_eq!(std::fs::read(&current).unwrap(), selected);
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    catcoms_storage::acquire_vault_session(&path).unwrap();

    let (reopened, window, reopened_queue) = self::app(path.clone(), None, true);
    let state = reopened.state::<AppState>();
    let generation = || {
        state
            .ui_session_generation
            .load(Ordering::SeqCst)
            .to_string()
    };
    let reply = invoke(&window, &generation(), SECRET);
    run(&reopened_queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
        panic!("a locally departed conversation must never reinstall an active row");
    };
    assert_eq!(
        error.0,
        "You left this conversation on this device. Its saved chat history is still here."
    );
    let open = |secret: &str| {
        invite_command(
            &window,
            archive::COMMANDS[0],
            serde_json::json!({
                "passphrase": secret, "expectedUiGeneration": generation(),
            }),
        )
    };
    let read = |expected: String| {
        invite_command(
            &window,
            archive::COMMANDS[1],
            serde_json::json!({
                "expectedUiGeneration": expected, "target": null, "after": null,
            }),
        )
    };
    let wrong = open("the wrong password");
    run(&reopened_queue).await;
    refused(wrong.await.unwrap());
    catcoms_storage::acquire_vault_session(&path).unwrap();
    let opening_edge = AdmissionBarrier::new();
    *state.native_text.archive_before_install.lock().unwrap() = Some(opening_edge.clone());
    let interrupted_open = open(SECRET);
    let opening = tokio::spawn(run(&reopened_queue));
    timeout(Duration::from_secs(60), opening_edge.arrived.notified())
        .await
        .unwrap();
    let opening_generation = state.ui_session_generation.load(Ordering::SeqCst);
    let locking = lock_session_outcome_inner(&state, None);
    tokio::pin!(locking);
    pending_once(locking.as_mut()).await;
    assert!(state
        .native_text
        .archive
        .is_draining_for_test(opening_generation));
    opening_edge.release.notify_one();
    timeout(Duration::from_secs(60), opening)
        .await
        .unwrap()
        .unwrap();
    refused(interrupted_open.await.unwrap());
    assert!(timeout(Duration::from_secs(60), locking)
        .await
        .unwrap()
        .continuity_error
        .is_none());
    catcoms_storage::acquire_vault_session(&path).unwrap();
    *state.native_text.archive_before_install.lock().unwrap() = None;

    let lost = open(SECRET);
    drop(lost);
    run(&reopened_queue).await;
    assert!(matches!(
        catcoms_storage::acquire_vault_session(&path),
        Err(catcoms_storage::StorageError::VaultBusy)
    ));
    // The renderer issues a new native Lock barrier before retrying Open.
    lock_session_outcome_inner(&state, None).await;
    catcoms_storage::acquire_vault_session(&path).unwrap();
    let opened = open(SECRET);
    run(&reopened_queue).await;
    assert_eq!(
        found_value(opened.await.unwrap()),
        serde_json::json!({
            "generation": generation(), "canAudit": true,
        })
    );
    assert_locked(&state).await;
    assert!(state.store.lock().await.is_none());
    assert!(state.servers.lock().await.is_empty());
    let page = read(generation());
    run(&reopened_queue).await;
    let page = found_value(page.await.unwrap());
    assert_eq!(page["scope"], "selected-shared-history-audit");
    assert_eq!(page["items"], serde_json::json!([]));

    let edge = AdmissionBarrier::new();
    *state.native_text.archive_before_reply.lock().unwrap() = Some(edge.clone());
    let old_generation = generation();
    let late = read(old_generation.clone());
    let task = tokio::spawn(run(&reopened_queue));
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let keys = lock_session_outcome_inner(&state, None);
    tokio::pin!(keys);
    pending_once(keys.as_mut()).await;
    assert_ne!(generation(), old_generation);
    assert!(state
        .native_text
        .archive
        .is_draining_for_test(old_generation.parse().unwrap()));
    assert!(matches!(
        catcoms_storage::acquire_vault_session(&path),
        Err(catcoms_storage::StorageError::VaultBusy)
    ));
    edge.release.notify_one();
    timeout(Duration::from_secs(60), task)
        .await
        .unwrap()
        .unwrap();
    refused(late.await.unwrap());
    assert!(timeout(Duration::from_secs(60), keys)
        .await
        .unwrap()
        .continuity_error
        .is_none());
    catcoms_storage::acquire_vault_session(&path).unwrap();
    let opened = open(SECRET);
    run(&reopened_queue).await;
    assert_eq!(
        found_value(opened.await.unwrap())["generation"],
        generation()
    );
    let stale = read(old_generation);
    assert!(reopened_queue.lock().unwrap().is_empty());
    refused(stale.await.unwrap());

    // An idle viewer also holds keys until its destructor. A second Lock
    // cannot bypass the first after it takes the viewer out of the slot.
    let dropping_edge = AdmissionBarrier::new();
    *state
        .native_text
        .archive
        .before_retired_drop
        .lock()
        .unwrap() = Some(dropping_edge.clone());
    let first_lock = lock_session_outcome_inner(&state, None);
    tokio::pin!(first_lock);
    pending_once(first_lock.as_mut()).await;
    timeout(Duration::from_secs(60), dropping_edge.arrived.notified())
        .await
        .unwrap();
    let second_lock = lock_session_outcome_inner(&state, None);
    tokio::pin!(second_lock);
    pending_once(second_lock.as_mut()).await;
    assert!(matches!(
        catcoms_storage::acquire_vault_session(&path),
        Err(catcoms_storage::StorageError::VaultBusy)
    ));
    dropping_edge.release.notify_one();
    let (first_result, second_result) = timeout(Duration::from_secs(60), async {
        tokio::join!(first_lock, second_lock)
    })
    .await
    .unwrap();
    assert!(first_result.continuity_error.is_none());
    assert!(second_result.continuity_error.is_none());
    *state
        .native_text
        .archive
        .before_retired_drop
        .lock()
        .unwrap() = None;
    catcoms_storage::acquire_vault_session(&path).unwrap();
    let opened = open(SECRET);
    run(&reopened_queue).await;
    assert_eq!(
        found_value(opened.await.unwrap())["generation"],
        generation()
    );
    let close = register_vault_close(&state).await.unwrap();
    sources::close_server_rows(&state, &SystemClock)
        .await
        .unwrap();
    drop(close);
    catcoms_storage::acquire_vault_session(&path).unwrap();
    assert_eq!(std::fs::read(current).unwrap(), selected);
    assert_eq!(index(&path), original_index);
}

async fn assert_locked(state: &AppState) {
    assert!(require_unlocked_session(state).await.is_err());
    assert!(!*state.session_resumable.lock().await);
    assert!(state.session_lock_requested.load(Ordering::SeqCst));
}
fn index(path: &Path) -> Vec<u8> {
    std::fs::read(path.join("chat-owner-v2/native-registry.bin")).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_real_boot_envelope_unpolled_and_unwind_drop_files_before_wake() {
    struct WakeAfterFiles {
        path: PathBuf,
        observed: Arc<AtomicBool>,
        released: Arc<AtomicBool>,
    }
    impl std::task::Wake for WakeAfterFiles {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.released.store(
                catcoms_storage::acquire_vault_session(&self.path).is_ok(),
                Ordering::SeqCst,
            );
            self.observed.store(true, Ordering::SeqCst);
        }
    }
    for unwind in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("vault");
        let state = initial_state_selected(true);
        let original = state.native_text.sources.boot.clone();
        let mut output = BootOutput {
            plan: Some(boot::Bootstrap::Fresh),
            outcome: Ok(()),
            _end: original.enter().unwrap(),
        };
        output
            .plan
            .as_mut()
            .unwrap()
            .advance(
                &path,
                SECRET.as_bytes(),
                startup_atoms(&state),
                state.native_text.ui_budget.clone(),
                state.native_text.sources.policy(),
                boot::NativeRowBudget::capture(&state).await,
            )
            .unwrap();
        assert!(matches!(
            catcoms_storage::acquire_vault_session(&path),
            Err(catcoms_storage::StorageError::VaultBusy)
        ));
        original.close();
        let observed = Arc::new(AtomicBool::new(false));
        let released = Arc::new(AtomicBool::new(false));
        let waker = std::task::Waker::from(Arc::new(WakeAfterFiles {
            path: path.clone(),
            observed: observed.clone(),
            released: released.clone(),
        }));
        let mut wait = Box::pin(original.wait());
        assert!(wait
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
            .is_pending());
        if unwind {
            let task = move || {
                let _output = output;
                panic!("real boot envelope unwind");
            };
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(task)).is_err());
        } else {
            let task = move || output;
            drop(task); // actual owning closure never polled
        }
        assert!(observed.load(Ordering::SeqCst));
        assert!(
            released.load(Ordering::SeqCst),
            "End woke before the actual vault destructor"
        );
        assert!(original.is_drained_cached());
        catcoms_storage::acquire_vault_session(&path).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_ui_output_and_unlock_waiting_prelude_do_not_deadlock_close() {
    use catcoms_app::store::{CriticalCatalogReadPool, NativeUiStateBudget};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let budget = NativeUiStateBudget::new(
        CriticalCatalogReadPool::new(NativeUiStateBudget::required_capacity()).unwrap(),
    )
    .unwrap();
    let credit = budget.prepare().unwrap();
    let preparation = {
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .prepare_ui_state(credit)
    };
    let output = preparation.read().unwrap(); // actual completed output owns UiWork
    let close_prelude = register_vault_close(&state).await.unwrap();
    let generation = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let reply = invoke(&main, &generation, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let unlocking = tokio::spawn(task);
    timeout(
        Duration::from_secs(60),
        state.native_text.preludes.wait_blocked_for_test(),
    )
    .await
    .unwrap();
    assert!(
        state.vault_mount.try_lock().is_err(),
        "real unlock holds mount while awaiting prelude"
    );
    let handle = app.handle().clone();
    let closing = tokio::spawn(async move {
        sources::close_server_rows(&handle.state::<AppState>(), &SystemClock).await
    });
    timeout(
        Duration::from_secs(60),
        state.native_text.source_work_waiting.notified(),
    )
    .await
    .unwrap();
    assert!(
        !closing.is_finished(),
        "the actual original UiWork keeps close Pending"
    );
    assert!(
        state.ui_session_commit.try_lock().is_ok(),
        "native work drain must not hold UI commit"
    );
    assert!(
        state.servers.try_lock().is_ok(),
        "native work drain must not hold the server table"
    );
    assert!(matches!(
        catcoms_storage::acquire_vault_session(&path),
        Err(catcoms_storage::StorageError::VaultBusy)
    ));
    drop(output);
    timeout(Duration::from_secs(60), closing)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // Metadata-only auth/UI negatives still exist, but actual files are free.
    catcoms_storage::acquire_vault_session(&path).unwrap();
    assert!(
        !unlocking.is_finished(),
        "close must finish WITHOUT joining the blocked unlock task"
    );
    drop(close_prelude);
    unlocking.await.unwrap();
    refused(reply.await.unwrap());
    assert!(state.store.lock().await.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_close_before_unpolled_boot_never_creates_a_vault() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    let reply = invoke(&main, "1", SECRET);
    let _close = register_vault_close(&state).await.unwrap();
    let (_, may_destroy) = close_vault_window_plan_inner(&state, None, false).await;
    assert!(may_destroy);
    sources::close(&state, &SystemClock).await.unwrap();
    assert!(state.store.lock().await.is_none());
    assert!(state.native_text.bootstrap.lock().unwrap().is_none());
    run(&queue).await;
    refused(reply.await.unwrap());
    assert!(
        !path.exists(),
        "old queued startup must not create files after close"
    );
    // A later lock generation and the correct secret cannot revive the
    // irreversibly closed original bootstrap/controller.
    let later = lock_session_outcome_inner(&state, None).await;
    let retry = invoke(&main, &later.generation, SECRET);
    run(&queue).await;
    refused(retry.await.unwrap());
    assert!(!path.exists());
    sources::close(&state, &SystemClock).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_close_waits_returned_boot_pair_then_drops_parked_original() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.boot_return_edge.lock().unwrap() = Some(edge.clone());
    let reply = invoke(&main, "1", SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    assert!(path.exists());
    assert!(state.store.lock().await.is_none());
    let _close = register_vault_close(&state).await.unwrap();
    let (_, may_destroy) = close_vault_window_plan_inner(&state, None, false).await;
    assert!(may_destroy);
    let mut closing = Box::pin(sources::close(&state, &SystemClock));
    pending_once(closing.as_mut()).await;
    assert!(state.native_text.sources.is_closing_cached());
    assert!(
        !state.native_text.sources.boot.is_drained_cached(),
        "returned pair still owns real files"
    );
    edge.release.notify_one();
    timeout(Duration::from_secs(60), closing)
        .await
        .unwrap()
        .unwrap();
    running.await.unwrap();
    refused(reply.await.unwrap());
    assert!(state.store.lock().await.is_none());
    assert!(state.native_text.bootstrap.lock().unwrap().is_none());
    assert!(state.native_text.sources.boot.is_drained_cached());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_close_waits_actual_auth_capsule_and_survives_lost_close_future() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let credit = state.native_text.ui_budget.prepare().unwrap();
    let auth = {
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .prepare_native_authentication(credit)
    };
    let _close = register_vault_close(&state).await.unwrap();
    let edge = AdmissionBarrier::new();
    *state.native_text.source_work_edge.lock().unwrap() = Some(edge.clone());
    let handle = app.handle().clone();
    let closing =
        tokio::spawn(
            async move { sources::close(&handle.state::<AppState>(), &SystemClock).await },
        );
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    assert!(
        state.store.lock().await.is_some(),
        "actual Auth custody outlives source zero"
    );
    closing.abort();
    assert!(closing.await.unwrap_err().is_cancelled());
    // No failed-task flag substitutes for the old active original capsule.
    let mut retry = Box::pin(sources::close(&state, &SystemClock));
    pending_once(retry.as_mut()).await;
    drop(auth);
    timeout(Duration::from_secs(60), retry)
        .await
        .unwrap()
        .unwrap();
    assert!(state.store.lock().await.is_none());
    assert!(state.native_text.sources.is_closing_cached());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_sources_replacement_between_close_stages_preserves_both_original_owners() {
    let root = tempfile::tempdir().unwrap();
    let (old, old_main, old_queue) = app(root.path().join("old"), None, true);
    let (new, new_main, new_queue) = app(root.path().join("new"), None, true);
    unlock_current(&old, &old_main, &old_queue).await;
    unlock_current(&new, &new_main, &new_queue).await;
    let state = old.state::<AppState>();
    let foreign = new.state::<AppState>();
    let _close = register_vault_close(&state).await.unwrap();
    let edge = AdmissionBarrier::new();
    *state.native_text.source_work_edge.lock().unwrap() = Some(edge.clone());
    let handle = old.handle().clone();
    let closing =
        tokio::spawn(
            async move { sources::close(&handle.state::<AppState>(), &SystemClock).await },
        );
    timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    // Trusted test replacement, not a renderer-created owner. The final
    // comparison must refuse and leave this foreign facade completely alone.
    {
        let mut first = state.store.lock().await;
        let mut second = foreign.store.lock().await;
        std::mem::swap(&mut *first, &mut *second);
    }
    edge.release.notify_one();
    assert!(closing.await.unwrap().is_err());
    let credit = foreign.native_text.ui_budget.prepare().unwrap();
    let original = {
        let store = state.store.lock().await;
        assert!(state
            .native_text
            .sources
            .capture_retirement(&store)
            .is_err());
        // The foreign facade uses its actual matching budget. The old close
        // must leave its Host and original physical work admission untouched.
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .prepare_native_authentication(credit)
    };
    assert!(original.verify(SECRET.as_bytes()).is_ok());
    {
        let mut first = state.store.lock().await;
        let mut second = foreign.store.lock().await;
        std::mem::swap(&mut *first, &mut *second);
    }
    sources::close(&state, &SystemClock).await.unwrap();
    assert!(state.store.lock().await.is_none());
    unlock_current(&new, &new_main, &new_queue).await;
    require_unlocked_session(&foreign).await.unwrap();
}

#[test]
fn native_text_arguments_are_bounded_canonical_and_cannot_select_a_protocol() {
    let good = serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"7"});
    assert_eq!(
        arguments(&InvokeBody::Json(good.clone()), 7)
            .unwrap()
            .as_slice(),
        SECRET.as_bytes()
    );
    for bad in [
        serde_json::json!({"passphrase":"","expectedUiGeneration":"7"}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"07"}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"8"}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":7}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"7","protocol":"v2"}),
        serde_json::json!({"passphrase":"x".repeat(MAX_SECRET+1),"expectedUiGeneration":"7"}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"7","trace":"x".repeat(129)}),
        serde_json::json!({"passphrase":SECRET,"expectedUiGeneration":"7","trace":{}}),
    ] {
        assert!(arguments(&InvokeBody::Json(bad), 7).is_err());
    }
    assert!(arguments(&InvokeBody::Raw(vec![0; 16]), 7).is_err());
    assert!(arguments(&InvokeBody::Json(good), 8).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_preview_unlocks_and_actual_acl_denies_secondary_window() {
    let root = tempfile::tempdir().unwrap();
    let disabled_path = root.path().join("disabled");
    let (disabled, main, queue) = app_with_policy(disabled_path.clone(), None, Some(false), None);
    let tauri::ipc::InvokeResponse::Err(error) = invoke(&main, "0", SECRET).await.unwrap() else {
        panic!("the disabled policy unexpectedly selected the text backend");
    };
    assert_eq!(error.0, serde_json::json!("existing backend"));
    assert!(queue.lock().unwrap().is_empty());
    assert!(!disabled_path.exists());
    drop(disabled);

    let path = root.path().join("preview");
    let (app, main, _) = app_with_policy(path.clone(), None, None, None);
    let other = tauri::WebviewWindowBuilder::new(&app, "security-approval", Default::default())
        .build()
        .unwrap();
    let response = tauri::test::get_ipc_response(&other, request(&other, "1", SECRET));
    assert!(
        response.is_err(),
        "actual Tauri command ACL must reject before scheduling"
    );
    assert!(!path.exists());
    success(
        tokio::time::timeout(
            std::time::Duration::from_secs(45),
            invoke(&main, "1", SECRET),
        )
        .await
        .expect("the configured preview router must answer a fresh unlock")
        .unwrap(),
    );
    assert!(path.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_unpolled_invoke_cannot_adopt_a_later_lock_and_busy_is_bounded() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    let first = lock_session_outcome_inner(&state, None).await;
    refused(invoke(&main, &first.generation, "").await.unwrap());
    assert!(queue.lock().unwrap().is_empty());
    assert!(!path.exists());
    assert!(matches!(
        state.native_text.bootstrap.lock().unwrap().as_ref(),
        Some(boot::Bootstrap::Fresh)
    ));
    let old = invoke(&main, &first.generation, SECRET);
    assert_eq!(queue.lock().unwrap().len(), 1);
    refused(invoke(&main, &first.generation, SECRET).await.unwrap());
    let second = lock_session_outcome_inner(&state, None).await;
    run(&queue).await;
    refused(old.await.unwrap());
    assert!(
        !path.exists(),
        "superseded work must not even start the fresh vault"
    );
    assert_locked(&state).await;
    let current = invoke(&main, &second.generation, SECRET);
    run(&queue).await;
    success(current.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    let bytes = index(&path);
    assert_eq!(
        state
            .store
            .lock()
            .await
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .row_count_data()
            .unwrap(),
        0
    );
    let locked = lock_session_outcome_inner(&state, None).await;
    let wrong = invoke(&main, &locked.generation, "wrong secret");
    run(&queue).await;
    refused(wrong.await.unwrap());
    assert_locked(&state).await;
    assert_eq!(index(&path), bytes);
    let correct = invoke(&main, &locked.generation, SECRET);
    run(&queue).await;
    success(correct.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    assert_eq!(index(&path), bytes);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_lock_wins_after_real_mount_but_retry_reuses_that_same_owner() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let edge = AdmissionBarrier::new();
    let (app, main, queue) = app(path.clone(), Some(edge.clone()), true);
    let state = app.state::<AppState>();
    let first = lock_session_outcome_inner(&state, None).await;
    let old = invoke(&main, &first.generation, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let before = index(&path);
    let locked = lock_session_outcome_inner(&state, None).await;
    edge.release.notify_one();
    running.await.unwrap();
    refused(old.await.unwrap());
    assert_locked(&state).await;
    assert_eq!(index(&path), before);
    assert!(matches!(
        state.native_text.bootstrap.lock().unwrap().as_ref(),
        Some(boot::Bootstrap::Mounted)
    ));
    // The retained correct-key mount must NOT authenticate this new secret.
    let wrong = invoke(&main, &locked.generation, "wrong retry secret");
    run(&queue).await;
    refused(wrong.await.unwrap());
    assert_locked(&state).await;
    let current = invoke(&main, &locked.generation, SECRET);
    run(&queue).await;
    success(current.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    assert_eq!(index(&path), before);
    // The reverse ordering is ordinary successful publication followed by
    // actual lock completion; it must close the just-authorized generation.
    lock_session_outcome_inner(&state, None).await;
    assert_locked(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_original_host_close_at_final_admission_never_reports_unlocked() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let edge = AdmissionBarrier::new();
    let (app, main, queue) = app(path.clone(), Some(edge.clone()), true);
    let state = app.state::<AppState>();
    let locked = lock_session_outcome_inner(&state, None).await;
    let reply = invoke(&main, &locked.generation, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let before = index(&path);
    {
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .close_admission();
    }
    edge.release.notify_one();
    running.await.unwrap();
    refused(reply.await.unwrap());
    assert_locked(&state).await;
    let retry = invoke(&main, &locked.generation, SECRET);
    run(&queue).await;
    refused(retry.await.unwrap());
    assert_locked(&state).await;
    assert_eq!(index(&path), before);
    assert!(matches!(
        state.store.lock().await.as_ref(),
        Some(MountedVault::TextV2(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_lost_reply_keeps_mount_and_foreign_wrapper_cannot_unlock_it() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    let first = lock_session_outcome_inner(&state, None).await;
    drop(invoke(&main, &first.generation, SECRET));
    run(&queue).await; // caller disappeared, actual owned native work still completes
    require_unlocked_session(&state).await.unwrap();
    let before = index(&path);
    let wrapper = std::fs::read(path.join("vault.bin")).unwrap();
    let locked = lock_session_outcome_inner(&state, None).await;
    let other_path = root.path().join("other");
    let other = ServerStore::open(&other_path, b"foreign", &mut OsCryptoRng).unwrap();
    drop(
        other
            .into_critical_namespace_store(b"foreign", &mut OsCryptoRng)
            .unwrap(),
    );
    std::fs::copy(other_path.join("vault.bin"), path.join("vault.bin")).unwrap();
    catcoms_storage::verify_vault_passphrase(&path, b"foreign").unwrap();
    let foreign = invoke(&main, &locked.generation, "foreign");
    run(&queue).await;
    refused(foreign.await.unwrap());
    assert_locked(&state).await;
    assert_eq!(index(&path), before);
    std::fs::write(path.join("vault.bin"), wrapper).unwrap();
    let correct = invoke(&main, &locked.generation, SECRET);
    run(&queue).await;
    success(correct.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    assert_eq!(index(&path), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_connected_join_existing_directory_is_preserved_and_never_tried_as_another_format(
) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("unknown"), b"preserve exactly").unwrap();
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    let locked = lock_session_outcome_inner(&state, None).await;
    for _ in 0..2 {
        let reply = invoke(&main, &locked.generation, SECRET);
        run(&queue).await;
        refused(reply.await.unwrap());
        assert_locked(&state).await;
        assert!(state.store.lock().await.is_none());
        assert!(!path.join("vault.bin").exists());
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1);
        assert_eq!(
            std::fs::read(path.join("unknown")).unwrap(),
            b"preserve exactly"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_first_unlock_without_prior_lock_has_a_real_usable_generation() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    let state = app.state::<AppState>();
    assert_eq!(state.ui_session_generation.load(Ordering::SeqCst), 1);
    assert_eq!(state.ui_authorized_generation.load(Ordering::SeqCst), 0);
    assert_locked(&state).await;
    refused(invoke(&main, "0", SECRET).await.unwrap());
    assert!(queue.lock().unwrap().is_empty());
    assert!(!path.exists());
    let reply = invoke(&main, "1", SECRET);
    run(&queue).await;
    success(reply.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    let credit = state.native_text.ui_budget.prepare().unwrap();
    let preparation = {
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .capture_ui(1, credit)
    };
    let mut candidate = preparation.finish().unwrap();
    let observation = {
        let store = state.store.lock().await;
        let vault = store.as_ref().unwrap().as_text_v2().unwrap();
        let observation = vault.admit_ui(&mut candidate).unwrap();
        vault.require_ui(&observation).unwrap();
        assert!(vault.ui_is_current_cached(&observation));
        observation
    };
    lock_session_outcome_inner(&state, None).await;
    assert_locked(&state).await;
    {
        let store = state.store.lock().await;
        let vault = store.as_ref().unwrap().as_text_v2().unwrap();
        assert!(!vault.ui_is_current_cached(&observation));
    }
}

// These lifecycle tests use the real native router and a real mounted selected3
// owner. Hooks pause scheduling only; no fixture boolean grants key authority.
async fn capture_current_ui(state: &AppState) -> catcoms_app::store::NativeTextUiObservation {
    let credit = state.native_text.ui_budget.prepare().unwrap();
    let preparation = {
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .capture_ui(state.ui_session_generation.load(Ordering::SeqCst), credit)
    };
    let mut candidate = preparation.finish().unwrap();
    let capture = {
        let store = state.store.lock().await;
        let vault = store.as_ref().unwrap().as_text_v2().unwrap();
        let capture = vault.admit_ui(&mut candidate).unwrap();
        vault.require_ui(&capture).unwrap();
        capture
    };
    drop(candidate);
    capture
}
async fn current_ui_is_live(
    state: &AppState,
    capture: &catcoms_app::store::NativeTextUiObservation,
) -> bool {
    let store = state.store.lock().await;
    store
        .as_ref()
        .unwrap()
        .as_text_v2()
        .unwrap()
        .require_ui(capture)
        .is_ok()
}
async fn unlock_current(
    app: &tauri::App<MockRuntime>,
    main: &tauri::WebviewWindow<MockRuntime>,
    queue: &Queue,
) {
    let generation = app
        .state::<AppState>()
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let reply = invoke(main, &generation, SECRET);
    run(queue).await;
    success(reply.await.unwrap());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn confirmed_join_retries_only_unstarted_work_in_its_original_vault() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let input = serde_json::json!({
        "inviteHex":"00", "approvedHost":"127.0.0.1", "displayName":"Member",
        "serverName":"Group", "isDm":false, "allowSwitchboards":false,
        "expectedJoinGeneration":generation.to_string()
    });
    // Synchronous admission failure spawns no worker, so nothing can dial or
    // write. Deliberately use inert invite bytes to exercise this cut alone.
    let rejected = |expected: &'static str| {
        let response = invite_command(&main, "join_server", input.clone());
        assert!(queue.lock().unwrap().is_empty());
        async move {
            let tauri::ipc::InvokeResponse::Err(error) = response.await.unwrap() else {
                panic!("Join unexpectedly admitted");
            };
            assert_eq!(error.0.as_str(), Some(expected));
        }
    };
    let occupied = state
        .native_text
        .inflight
        .clone()
        .try_acquire_owned()
        .unwrap();
    rejected(joining::NOT_STARTED).await;
    drop(occupied);

    let budget = &state.native_text.ui_budget;
    let mut held = Vec::new();
    while let Ok(credit) = budget.prepare_join_input() {
        held.push(credit);
    }
    assert!(held.len() > 7);
    held.truncate(held.len() - 7);
    rejected(joining::NOT_STARTED).await;
    assert_eq!(state.native_text.inflight.available_permits(), 1);
    // The partial seven reservations, as well as the semaphore, returned.
    for _ in 0..7 {
        held.push(budget.prepare_join_input().unwrap());
    }
    assert!(matches!(
        budget.prepare_join_input(),
        Err(catcoms_app::AppError::ChatV2RegistryBusy)
    ));
    drop(held);

    assert!(lock_session_outcome_inner(&state, None)
        .await
        .continuity_error
        .is_none());
    unlock_current(&app, &main, &queue).await;
    assert_ne!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    rejected(listing::STALE).await;
}

async fn pending_once<F: Future + ?Sized>(mut future: std::pin::Pin<&mut F>) {
    std::future::poll_fn(|cx| {
        assert!(
            future.as_mut().poll(cx).is_pending(),
            "expected an actual pending barrier"
        );
        std::task::Poll::Ready(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_retirement_collects_more_than_the_generation_cap_without_reviving_old_pins() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let mut old = Vec::new();
    for _ in 0..40 {
        let capture = capture_current_ui(&state).await;
        assert!(current_ui_is_live(&state, &capture).await);
        let outcome = lock_session_outcome_inner(&state, None).await;
        assert!(outcome.continuity_error.is_none());
        assert!(!current_ui_is_live(&state, &capture).await);
        old.push(capture);
        unlock_current(&app, &main, &queue).await;
    }
    let fresh = capture_current_ui(&state).await;
    assert!(current_ui_is_live(&state, &fresh).await);
    for capture in &old {
        assert!(!current_ui_is_live(&state, capture).await);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_retirement_coalesces_and_survives_a_lost_lock_waiter() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    let retirement: Queue = Arc::new(StdMutex::new(Vec::new()));
    *state.native_text.retirement_queue.lock().unwrap() = Some(retirement.clone());
    let handle = app.handle().clone();
    let first =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.retirement_enqueued.notified(),
    )
    .await
    .unwrap();
    assert_eq!(retirement.lock().unwrap().len(), 1);
    let mut second = Box::pin(lock_session_outcome_inner(&state, None));
    pending_once(second.as_mut()).await;
    assert_eq!(
        retirement.lock().unwrap().len(),
        1,
        "both locks must use the same original batch"
    );
    assert!(!current_ui_is_live(&state, &original).await);
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    run(&retirement).await;
    assert!(second.await.continuity_error.is_none());
    assert!(retirement.lock().unwrap().is_empty());
    unlock_current(&app, &main, &queue).await;
    assert!(current_ui_is_live(&state, &capture_current_ui(&state).await).await);
    assert!(!current_ui_is_live(&state, &original).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_retirement_unpolled_task_drop_recovers_from_its_original_closed_counters() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    let retirement: Queue = Arc::new(StdMutex::new(Vec::new()));
    *state.native_text.retirement_queue.lock().unwrap() = Some(retirement.clone());
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.retirement_enqueued.notified(),
    )
    .await
    .unwrap();
    let unpolled = retirement.lock().unwrap().pop().unwrap();
    drop(unpolled); // Outside the queue lock: actual batch destruction closes its owners.
    assert!(locking.await.unwrap().continuity_error.is_none());
    unlock_current(&app, &main, &queue).await;
    assert!(current_ui_is_live(&state, &capture_current_ui(&state).await).await);
    assert!(!current_ui_is_live(&state, &original).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_retirement_publication_gap_panic_does_not_strand_the_next_real_unlock() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    state
        .native_text
        .panic_retirement_publication
        .store(true, Ordering::SeqCst);
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    assert!(locking.await.unwrap_err().is_panic());
    assert_locked(&state).await;
    unlock_current(&app, &main, &queue).await;
    assert!(current_ui_is_live(&state, &capture_current_ui(&state).await).await);
    assert!(!current_ui_is_live(&state, &original).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_unlock_cannot_overtake_an_older_locks_unfinished_prelude() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    let edge = AdmissionBarrier::new();
    *state.native_text.lock_prelude_edge.lock().unwrap() = Some(edge.clone());
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let generation = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let mut reply = invoke(&main, &generation, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    // This signal requires the actual native unlock to observe this exact
    // active prelude. Pending KDF or unrelated IO cannot satisfy the test.
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.preludes.wait_blocked_for_test(),
    )
    .await
    .unwrap();
    assert!(matches!(
        reply.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert!(require_unlocked_session(&state).await.is_err());
    edge.release.notify_one();
    assert!(locking.await.unwrap().continuity_error.is_none());
    running.await.unwrap();
    success(reply.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    assert!(*state.session_resumable.lock().await);
    assert!(!current_ui_is_live(&state, &original).await);
    assert!(current_ui_is_live(&state, &capture_current_ui(&state).await).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_late_lock_cleanup_cannot_close_a_correct_same_generation_unlock() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    let edge = AdmissionBarrier::new();
    *state.native_text.lock_commit_edge.lock().unwrap() = Some(edge.clone());
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    unlock_current(&app, &main, &queue).await;
    let replacement = capture_current_ui(&state).await;
    // Actual post-auth plaintext cache: deleting the late-cleanup exception
    // must fail even though G-1 separately preserves the Root UI owner.
    state.media_cache.lock().await.push(MediaChunk {
        server: 17,
        cid: "new-session".into(),
        manifest_version: [9; 32],
        index: 0,
        bytes: Arc::new(vec![1, 2, 3]),
    });
    edge.release.notify_one();
    assert!(locking.await.unwrap().continuity_error.is_none());
    require_unlocked_session(&state).await.unwrap();
    assert!(*state.session_resumable.lock().await);
    assert!(current_ui_is_live(&state, &replacement).await);
    assert!(!current_ui_is_live(&state, &original).await);
    assert_eq!(
        state.media_cache.lock().await.len(),
        1,
        "old lock cleared newly authenticated media"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_close_debt_acknowledgement_still_fences_the_current_generation() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    *state.vault_window_close_debt.lock().await = Some("prior snapshot failed".into());
    let fence = register_vault_close(&state).await.unwrap();
    let (outcome, may_destroy) = close_vault_window_plan_inner(&state, None, true).await;
    assert!(may_destroy);
    assert!(outcome.continuity_error.is_some());
    retirement::older_than(&state, state.ui_session_generation.load(Ordering::SeqCst))
        .await
        .unwrap();
    assert!(!current_ui_is_live(&state, &original).await);
    let generation = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let mut reply = invoke(&main, &generation, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    // This signal requires the actual native unlock to observe this exact
    // active prelude. Pending KDF or unrelated IO cannot satisfy the test.
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.preludes.wait_blocked_for_test(),
    )
    .await
    .unwrap();
    assert!(matches!(
        reply.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert!(require_unlocked_session(&state).await.is_err());
    drop(fence); // Simulate a deferred close; production retains this through destruction.
    running.await.unwrap();
    success(reply.await.unwrap());
    require_unlocked_session(&state).await.unwrap();
    assert!(!current_ui_is_live(&state, &original).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_close_cannot_discard_real_key_retirement_failure_as_snapshot_loss() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = capture_current_ui(&state).await;
    state.native_text.retirement.poison_for_test();
    let (outcome, may_destroy) = close_vault_window_plan_inner(&state, None, true).await;
    assert!(outcome.key_work_error.is_some());
    assert!(outcome.continuity_error.is_none());
    assert!(
        !may_destroy,
        "snapshot-loss acknowledgement bypassed failed key work"
    );
    assert!(
        state.vault_window_close_debt.lock().await.is_none(),
        "key failure became discardable continuity debt"
    );
    assert!(!current_ui_is_live(&state, &original).await);
    assert_locked(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_unlock_rechecks_prelude_after_wait_idle_before_committing() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    lock_session_outcome_inner(&state, None).await;
    // Consume the initial successful finalizer's observation, then force THIS
    // actual authenticated finalizer to wait on the real UI commit mutex.
    state.native_text.unlock_commit_wait.notified().await;
    let held = state.ui_session_commit.lock().await;
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let reply = invoke(&main, &generation.to_string(), SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.unlock_commit_wait.notified(),
    )
    .await
    .unwrap();
    // Models a lock thread descheduled after prelude registration but before
    // its SC increment. A generation-only recheck cannot detect this boundary.
    let prelude = state.native_text.preludes.begin().unwrap();
    drop(held);
    running.await.unwrap();
    refused(reply.await.unwrap());
    assert_eq!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    assert_locked(&state).await;
    drop(prelude);
    unlock_current(&app, &main, &queue).await;
    require_unlocked_session(&state).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_pre_auth_ticket_cannot_adopt_an_intervening_voice_session() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    lock_session_outcome_inner(&state, None).await;
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let before = index(&path);
    let edge = AdmissionBarrier::new();
    *state.native_text.ticket_edge.lock().unwrap() = Some(edge.clone());
    let reply = invoke(&main, &generation.to_string(), SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let running = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    // This is the real Coordinator/Runtime replacement, with NO UI generation
    // change. A ticket sampled after KDF would incorrectly adopt this session.
    state.voice_authority.lock().unwrap().revoke_all();
    assert_eq!(
        state.ui_session_generation.load(Ordering::SeqCst),
        generation
    );
    edge.release.notify_one();
    running.await.unwrap();
    refused(reply.await.unwrap());
    assert_locked(&state).await;
    assert_eq!(index(&path), before);
    unlock_current(&app, &main, &queue).await;
    require_unlocked_session(&state).await.unwrap();
}

async fn unexpected_legacy_cold(
    _: u64,
    _: SessionTicket,
    _: Operation,
    _: String,
) -> Result<Vec<ReloadedServer>, AppError> {
    panic!("real mounted Legacy authentication must never reopen the vault")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_shared_legacy_authentication_waits_before_its_pre_auth_voice_ticket() {
    let root = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::default());
    let store = ServerStore::open(root.path(), b"correct horse", &mut OsCryptoRng).unwrap();
    *state.store.lock().await = Some(store.into());
    let edge = AdmissionBarrier::new();
    *state.native_text.lock_prelude_edge.lock().unwrap() = Some(edge.clone());
    let locking_state = state.clone();
    let locking =
        tokio::spawn(async move { lock_session_outcome_inner(&locking_state, None).await });
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let unlock_state = state.clone();
    let unlocking = tokio::spawn(async move {
        unlock_authentication(
            &unlock_state,
            "correct horse".into(),
            generation.to_string(),
            None,
            unexpected_legacy_cold,
        )
        .await
    });
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.preludes.wait_blocked_for_test(),
    )
    .await
    .unwrap();
    assert!(require_unlocked_session(&state).await.is_err());
    edge.release.notify_one();
    assert!(locking.await.unwrap().continuity_error.is_none());
    assert!(unlocking.await.unwrap().unwrap().is_empty());
    require_unlocked_session(&state).await.unwrap();
    assert!(*state.session_resumable.lock().await);
    assert!(matches!(
        state.store.lock().await.as_ref(),
        Some(MountedVault::Legacy(_))
    ));
}

fn ui_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    command: &str,
    json: Option<&str>,
) -> Reply {
    let (tx, rx) = oneshot::channel();
    let mut request = self::request(window, "0", SECRET);
    request.cmd = command.into();
    request.body = InvokeBody::Json(match json {
        None => serde_json::json!({}),
        Some(json) => serde_json::json!({"json":json}),
    });
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, response, _, _| {
            let _ = tx.send(response);
        }),
    );
    rx
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_real_router_roundtrip_and_old_unpolled_request_refusal() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    refused(ui_request(&main, "get_ui_state", None).await.unwrap());
    unlock_current(&app, &main, &queue).await;
    let first = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Ok(body) = first.await.unwrap() else {
        panic!("first-run UI read failed");
    };
    assert_eq!(body.deserialize::<String>().unwrap(), ui_state::EMPTY);
    let json = r#"{"version":3,"drafts":{"room":"kept draft"},"readMarks":{}}"#;
    let saved = ui_request(&main, "save_ui_state", Some(json));
    run(&queue).await;
    assert!(matches!(
        saved.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    let raw = std::fs::read(path.join("ui-state.bin")).unwrap();
    assert!(!raw.windows(b"kept draft".len()).any(|w| w == b"kept draft"));
    let read = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Ok(body) = read.await.unwrap() else {
        panic!("saved UI read failed");
    };
    assert_eq!(body.deserialize::<String>().unwrap(), json);
    let stale = ui_request(
        &main,
        "save_ui_state",
        Some(r#"{"version":3,"drafts":{},"readMarks":{}}"#),
    );
    lock_session_outcome_inner(&app.state::<AppState>(), None).await;
    run(&queue).await;
    refused(stale.await.unwrap());
    assert_eq!(std::fs::read(path.join("ui-state.bin")).unwrap(), raw);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_present_empty_is_refused_and_preserved_by_actual_router() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    let budget = catcoms_app::store::NativeUiStateBudget::new(
        catcoms_app::store::CriticalCatalogReadPool::new(
            catcoms_app::store::NativeUiStateBudget::required_capacity(),
        )
        .unwrap(),
    )
    .unwrap();
    let credit = budget.prepare().unwrap();
    let prepared = {
        let state = app.state::<AppState>();
        let store = state.store.lock().await;
        store
            .as_ref()
            .unwrap()
            .as_text_v2()
            .unwrap()
            .prepare_ui_state(credit)
    };
    let written =
        tauri::async_runtime::spawn_blocking(move || prepared.save(b"", &mut OsCryptoRng))
            .await
            .unwrap()
            .unwrap();
    drop(written);
    let before = std::fs::read(path.join("ui-state.bin")).unwrap();
    let reply = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    refused(reply.await.unwrap());
    assert_eq!(std::fs::read(path.join("ui-state.bin")).unwrap(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_actual_responder_panic_releases_commit_before_paid_output() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let outside = Arc::new(AtomicBool::new(false));
    *state.native_text.ui_state.output_drop.lock().unwrap() = Some(outside.clone());
    let mut request = self::request(&main, "0", SECRET);
    request.cmd = "get_ui_state".into();
    request.body = InvokeBody::Json(serde_json::json!({}));
    let view: &tauri::Webview<MockRuntime> = main.as_ref();
    view.clone().on_message(
        request,
        Box::new(|_, _, _, _, _| {
            panic!("fixture panic in actual UI-state responder");
        }),
    );
    let task = queue.lock().unwrap().pop().unwrap();
    assert!(tokio::spawn(task).await.unwrap_err().is_panic());
    assert!(
        outside.load(Ordering::SeqCst),
        "Root output/slot/payment dropped under UI commit"
    );
    assert!(state.native_text.ui_state.lane.try_lock().is_ok());
    let next = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    assert!(
        matches!(next.await.unwrap(), tauri::ipc::InvokeResponse::Ok(_)),
        "actual Root UI slot must be reusable"
    );
}

/// Scheduling-only pause inside the actual blocking IO owner. A scoped release
/// always wakes it on a failed assertion/unwind; no test can strand the lane.
pub(crate) struct BlockingIoBarrier {
    arrived: Notify,
    released: StdMutex<bool>,
    changed: std::sync::Condvar,
}
struct ReleaseBlockingIo(Arc<BlockingIoBarrier>);
impl Drop for ReleaseBlockingIo {
    fn drop(&mut self) {
        *self
            .0
            .released
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = true;
        self.0.changed.notify_all();
    }
}
impl BlockingIoBarrier {
    fn new() -> (Arc<Self>, ReleaseBlockingIo) {
        let value = Arc::new(Self {
            arrived: Notify::new(),
            released: StdMutex::new(false),
            changed: std::sync::Condvar::new(),
        });
        (value.clone(), ReleaseBlockingIo(value))
    }
    pub(crate) fn wait_once(&self) {
        self.arrived.notify_one();
        let (released, _) = self
            .changed
            .wait_timeout_while(
                self.released.lock().unwrap(),
                Duration::from_secs(60),
                |released| !*released,
            )
            .unwrap();
        let was_released = *released;
        drop(released); // Timeout assertion must never poison the release path.
        assert!(was_released, "blocking IO fixture was not released");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_completed_read_cannot_publish_after_actual_lock_registration() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.ui_state.after_io.lock().unwrap() = Some(edge.clone());
    let reply = ui_request(&main, "get_ui_state", None);
    let task = queue.lock().unwrap().pop().unwrap();
    let reading = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let lock_edge = AdmissionBarrier::new();
    *state.native_text.lock_prelude_edge.lock().unwrap() = Some(lock_edge.clone());
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(Duration::from_secs(60), lock_edge.arrived.notified())
        .await
        .unwrap();
    // The plaintext has already been read and serialized. Only the actual final
    // generation/auth/request check prevents it reaching the old WebView now.
    edge.release.notify_one();
    reading.await.unwrap();
    refused(reply.await.unwrap());
    lock_edge.release.notify_one();
    assert!(locking.await.unwrap().continuity_error.is_none());
    assert_locked(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_state_lost_observer_keeps_blocking_io_lane_until_actual_work_drops() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state.native_text.ui_state.before_io.lock().unwrap() = Some(edge.clone());
    let reply = ui_request(&main, "get_ui_state", None);
    let task = queue.lock().unwrap().pop().unwrap();
    let reading = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    reading.abort();
    assert!(reading.await.unwrap_err().is_cancelled());
    assert!(reply.await.is_err(), "abandoned native observer replied");
    assert!(
        state.native_text.ui_state.lane.try_lock().is_err(),
        "lost observer released lane before actual IO owner"
    );
    let lock_edge = AdmissionBarrier::new();
    *state.native_text.lock_commit_edge.lock().unwrap() = Some(lock_edge.clone());
    let handle = app.handle().clone();
    let locking =
        tokio::spawn(
            async move { lock_session_outcome_inner(&handle.state::<AppState>(), None).await },
        );
    tokio::time::timeout(Duration::from_secs(60), lock_edge.arrived.notified())
        .await
        .unwrap();
    lock_edge.release.notify_one();
    // Receipt is issued only after THIS lock's real lane-acquisition future
    // returned Pending. A merely unscheduled JoinHandle cannot satisfy it.
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.ui_state.lock_waiting.notified(),
    )
    .await
    .unwrap();
    assert!(!locking.is_finished());
    drop(release); // always scoped: blocked work survives observer until HERE
    assert!(tokio::time::timeout(Duration::from_secs(60), locking)
        .await
        .unwrap()
        .unwrap()
        .continuity_error
        .is_none());
    assert!(state.native_text.ui_state.lane.try_lock().is_ok());
    *state.native_text.ui_state.before_io.lock().unwrap() = None;
    unlock_current(&app, &main, &queue).await;
    let next = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    assert!(matches!(
        next.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_target_reauthentication_keeps_the_same_original_canonical_pin() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let original = state.native_text.ui_state.original_target().unwrap();
    lock_session_outcome_inner(&state, None).await;
    unlock_current(&app, &main, &queue).await;
    let returned = state.native_text.ui_state.original_target().unwrap();
    assert!(
        Arc::ptr_eq(&original, &returned),
        "same-root reauth replaced canonical target"
    );
    assert!(original.is_live_cached());
    let next = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    assert!(matches!(
        next.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_target_actual_router_refuses_a_live_foreign_pin_without_writing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("first");
    let (first, main, queue) = app(path.clone(), None, true);
    let (second, other, other_queue) = app(root.path().join("second"), None, true);
    unlock_current(&first, &main, &queue).await;
    unlock_current(&second, &other, &other_queue).await;
    let json = r#"{"version":3,"drafts":{"room":"original"},"readMarks":{}}"#;
    let saved = ui_request(&main, "save_ui_state", Some(json));
    run(&queue).await;
    assert!(matches!(
        saved.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    let before = std::fs::read(path.join("ui-state.bin")).unwrap();
    let state = first.state::<AppState>();
    let wrong = second
        .state::<AppState>()
        .native_text
        .ui_state
        .original_target()
        .unwrap();
    assert!(wrong.is_live_cached());
    let original = state.native_text.ui_state.install_target(wrong).unwrap();
    let rejected = ui_request(
        &main,
        "save_ui_state",
        Some(r#"{"version":3,"drafts":{},"readMarks":{}}"#),
    );
    run(&queue).await;
    refused(rejected.await.unwrap());
    let read = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    refused(read.await.unwrap());
    assert_eq!(std::fs::read(path.join("ui-state.bin")).unwrap(), before);
    // Genuine own-target positive control: failure was not a closed UI/pool.
    let retired = state.native_text.ui_state.install_target(original);
    drop(retired);
    let read = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Ok(body) = read.await.unwrap() else {
        panic!("own target refused");
    };
    assert_eq!(body.deserialize::<String>().unwrap(), json);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_target_finalizer_refuses_absent_or_foreign_store_before_authorization_mutations()
{
    for foreign in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let edge = AdmissionBarrier::new();
        let (first, main, queue) = app(root.path().join("first"), Some(edge.clone()), true);
        let (second, other, other_queue) = app(root.path().join("second"), None, true);
        unlock_current(&second, &other, &other_queue).await;
        let reply = invoke(&main, "1", SECRET);
        let task = queue.lock().unwrap().pop().unwrap();
        let running = tokio::spawn(task);
        tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
            .await
            .unwrap();
        let state = first.state::<AppState>();
        let original = state.store.lock().await.take().unwrap();
        // Retain the original affine owner open: cached original negatives must
        // stay positive so only the ACTUAL mounted-target check can refuse.
        assert!(original.as_text_v2().unwrap().row_count_data().is_ok());
        if foreign {
            let replacement = second
                .state::<AppState>()
                .store
                .lock()
                .await
                .take()
                .unwrap();
            *state.store.lock().await = Some(replacement);
        }
        edge.release.notify_one();
        running.await.unwrap();
        refused(reply.await.unwrap());
        assert_locked(&state).await;
        assert_eq!(state.ui_authorized_generation.load(Ordering::SeqCst), 0);
        assert!(state.native_text.ui_state.original_target().is_none());
        let displaced = state.store.lock().await.replace(original);
        if let Some(displaced) = displaced {
            *second.state::<AppState>().store.lock().await = Some(displaced);
        }
        // Genuine original-owner retry succeeds; missing/foreign check was not
        // a synthetic closed owner, failed secret, or an always-refusing fence.
        unlock_current(&first, &main, &queue).await;
        require_unlocked_session(&state).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_ui_target_unpolled_command_cannot_adopt_a_replacement_at_the_same_ui_epoch() {
    let root = tempfile::tempdir().unwrap();
    let path_a = root.path().join("first");
    let path_b = root.path().join("second");
    let (first, main, queue) = app(path_a.clone(), None, true);
    let (second, other, other_queue) = app(path_b.clone(), None, true);
    unlock_current(&first, &main, &queue).await;
    unlock_current(&second, &other, &other_queue).await;
    let a = r#"{"version":3,"drafts":{"room":"original A"},"readMarks":{}}"#;
    let b = r#"{"version":3,"drafts":{"room":"original B"},"readMarks":{}}"#;
    for (view, work, json) in [(&main, &queue, a), (&other, &other_queue, b)] {
        let saved = ui_request(view, "save_ui_state", Some(json));
        run(work).await;
        assert!(matches!(
            saved.await.unwrap(),
            tauri::ipc::InvokeResponse::Ok(_)
        ));
    }
    let before_a = std::fs::read(path_a.join("ui-state.bin")).unwrap();
    let before_b = std::fs::read(path_b.join("ui-state.bin")).unwrap();
    let state = first.state::<AppState>();
    let other_state = second.state::<AppState>();
    let original_target = state.native_text.ui_state.original_target().unwrap();
    let replacement_target = other_state.native_text.ui_state.original_target().unwrap();
    let old = ui_request(&main, "save_ui_state", Some(b));
    assert_eq!(
        queue.lock().unwrap().len(),
        1,
        "original task was not kept unpolled"
    );
    let replacement = other_state.store.lock().await.take().unwrap();
    let original = state.store.lock().await.replace(replacement).unwrap();
    assert!(original_target.is_for_original_vault(original.as_text_v2().unwrap()));
    assert!(replacement_target.is_live_cached());
    let retired = state
        .native_text
        .ui_state
        .install_target(replacement_target);
    drop(retired);
    for (left, right) in [
        (
            &state.ui_session_generation,
            &other_state.ui_session_generation,
        ),
        (
            &state.ui_authorized_generation,
            &other_state.ui_authorized_generation,
        ),
    ] {
        assert_eq!(left.load(Ordering::SeqCst), right.load(Ordering::SeqCst));
    }
    assert!(!state.session_lock_requested.load(Ordering::SeqCst));
    assert!(!other_state.session_lock_requested.load(Ordering::SeqCst));
    run(&queue).await; // FIRST poll: only pre-schedule original-target custody differs.
    refused(old.await.unwrap());
    assert_eq!(
        std::fs::read(path_a.join("ui-state.bin")).unwrap(),
        before_a
    );
    assert_eq!(
        std::fs::read(path_b.join("ui-state.bin")).unwrap(),
        before_b
    );
    // A NEW request succeeds on B+its installed target. Refreshing the old
    // request's target when first polled would therefore have corrupted B.
    let fresh_b = ui_request(&main, "save_ui_state", Some(a));
    run(&queue).await;
    assert!(matches!(
        fresh_b.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    assert_ne!(
        std::fs::read(path_b.join("ui-state.bin")).unwrap(),
        before_b
    );
    let displaced = state.store.lock().await.replace(original).unwrap();
    *other_state.store.lock().await = Some(displaced);
    let retired = state.native_text.ui_state.install_target(original_target);
    drop(retired);
    let fresh_a = ui_request(&main, "get_ui_state", None);
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Ok(body) = fresh_a.await.unwrap() else {
        panic!("original A refused");
    };
    assert_eq!(body.deserialize::<String>().unwrap(), a);
}

fn snapshot_request(window: &tauri::WebviewWindow<MockRuntime>, json: Option<&str>) -> Reply {
    let (tx, rx) = oneshot::channel();
    let mut value = request(window, "0", SECRET);
    value.cmd = "lock_session".into();
    value.body = InvokeBody::Json(serde_json::json!({ "uiStateJson": json }));
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        value,
        Box::new(move |_, _, reply, _, _| {
            let _ = tx.send(reply);
        }),
    );
    rx
}
async fn read_ui(window: &tauri::WebviewWindow<MockRuntime>, queue: &Queue) -> String {
    let read = ui_request(window, "get_ui_state", None);
    run(queue).await;
    let tauri::ipc::InvokeResponse::Ok(body) = read.await.unwrap() else {
        panic!("UI read refused");
    };
    body.deserialize::<String>().unwrap()
}
fn snapshot_result(reply: tauri::ipc::InvokeResponse) -> serde_json::Value {
    let tauri::ipc::InvokeResponse::Ok(body) = reply else {
        panic!("native lock bridge rejected");
    };
    body.deserialize::<serde_json::Value>().unwrap()
}
const SNAPSHOT: &str = r#"{"version":3,"drafts":{"room":"final native draft"},"readMarks":{}}"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_actual_lock_saves_and_locked_echo_cannot_replace_it() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let reply = snapshot_request(&main, Some(SNAPSHOT));
    run(&queue).await;
    assert!(snapshot_result(reply.await.unwrap())["continuity_error"].is_null());
    assert_locked(&app.state::<AppState>()).await;
    let echo = snapshot_request(&main, Some(r#"{"version":3,"drafts":{},"readMarks":{}}"#));
    run(&queue).await;
    assert!(snapshot_result(echo.await.unwrap())["continuity_error"].is_null());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_storage_failure_retains_exact_bytes_and_unlock_retries() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    // Real atomic file publication refuses this directory, not a fake IO flag.
    std::fs::create_dir(path.join("ui-state.bin")).unwrap();
    let reply = snapshot_request(&main, Some(SNAPSHOT));
    run(&queue).await;
    assert!(snapshot_result(reply.await.unwrap())["continuity_error"].is_string());
    assert_locked(&app.state::<AppState>()).await;
    std::fs::remove_dir(path.join("ui-state.bin")).unwrap();
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_real_unpolled_job_drop_and_postwrite_panic_keep_retry_custody() {
    for after_write in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (app, main, queue) = app(root.path().join("vault"), None, true);
        unlock_current(&app, &main, &queue).await;
        let state = app.state::<AppState>();
        if after_write {
            state
                .native_text
                .ui_state
                .snapshots
                .panic_after_write
                .store(true, Ordering::SeqCst);
        } else {
            state
                .native_text
                .ui_state
                .snapshots
                .drop_job
                .store(true, Ordering::SeqCst);
        }
        let reply = snapshot_request(&main, Some(SNAPSHOT));
        run(&queue).await;
        assert!(snapshot_result(reply.await.unwrap())["continuity_error"].is_string());
        assert_locked(&state).await;
        unlock_current(&app, &main, &queue).await;
        assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
    }
}

const NEWER_SNAPSHOT: &str =
    r#"{"version":3,"drafts":{"room":"newer native draft"},"readMarks":{}}"#;

fn close_request(
    window: &tauri::WebviewWindow<MockRuntime>,
    json: Option<&str>,
    token: Option<&str>,
) -> Reply {
    let (tx, rx) = oneshot::channel();
    let mut request = self::request(window, "0", SECRET);
    request.cmd = "close_vault_window".into();
    request.body = InvokeBody::Json(serde_json::json!({ "uiStateJson": json,
        "discardContinuityError": token.is_some(), "discardContinuityRevision": token }));
    let view: &tauri::Webview<MockRuntime> = window.as_ref();
    view.clone().on_message(
        request,
        Box::new(move |_, _, response, _, _| {
            let _ = tx.send(response);
        }),
    );
    rx
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_newer_unpolled_ingress_is_saved_by_older_lock() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let older = snapshot_request(&main, Some(SNAPSHOT));
    let newer = snapshot_request(&main, Some(NEWER_SNAPSHOT));
    // Neither task has been polled. Its DATA must already be visible; a
    // scheduled future is neither custody nor an ordering guarantee.
    let older_task = queue.lock().unwrap().remove(0);
    older_task.await;
    assert!(snapshot_result(older.await.unwrap())["continuity_error"].is_null());
    drop(queue.lock().unwrap().pop());
    assert!(newer.await.is_err());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, NEWER_SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_ordinary_actual_save_fences_a_slower_ingress_copy() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state
        .native_text
        .ui_state
        .snapshots
        .before_publish
        .lock()
        .unwrap() = Some(edge.clone());
    let window = main.clone();
    let receiving = tokio::task::spawn_blocking(move || snapshot_request(&window, Some(SNAPSHOT)));
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    // No snapshot is published yet. A watermark that exists only while pending
    // would miss this case and allow the older final copy to overwrite disk.
    let saved = ui_request(&main, "save_ui_state", Some(NEWER_SNAPSHOT));
    run(&queue).await;
    assert!(matches!(
        saved.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    drop(release);
    let older = receiving.await.unwrap();
    run(&queue).await;
    assert!(snapshot_result(older.await.unwrap())["continuity_error"].is_null());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, NEWER_SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_old_unpolled_close_cannot_close_a_reauthenticated_session() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let old = close_request(&main, Some(SNAPSHOT), None);
    let state = app.state::<AppState>();
    assert!(lock_session_outcome_inner(&state, None)
        .await
        .continuity_error
        .is_none());
    unlock_current(&app, &main, &queue).await;
    let saved = ui_request(&main, "save_ui_state", Some(NEWER_SNAPSHOT));
    run(&queue).await;
    assert!(matches!(
        saved.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    run(&queue).await; // first poll of the old authenticated close
    let outcome = snapshot_result(old.await.unwrap());
    assert_eq!(outcome["deferred"], true);
    assert!(outcome["continuity_error"]
        .as_str()
        .unwrap()
        .contains("older close"));
    assert!(app.get_webview_window("main").is_some());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, NEWER_SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_two_concurrent_closes_do_not_wait_on_each_others_long_fences() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    std::fs::create_dir(path.join("ui-state.bin")).unwrap();
    let a = close_request(&main, Some(SNAPSHOT), None);
    let b = close_request(&main, Some(NEWER_SNAPSHOT), None);
    let mut tasks = queue.lock().unwrap().drain(..).collect::<Vec<_>>();
    // Both real close preludes must coexist BEFORE either checks other finite
    // producers. Merely spawning two tasks would not prove this interleaving.
    let state = app.state::<AppState>();
    let guard = register_vault_close(&state).await.unwrap();
    let other = register_vault_close(&state).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            guard.wait_for_other_mutations(),
            other.wait_for_other_mutations()
        );
    })
    .await
    .expect("long close fences deadlocked");
    drop((guard, other));
    tokio::time::timeout(Duration::from_secs(60), async {
        tokio::join!(tasks.pop().unwrap(), tasks.pop().unwrap());
    })
    .await
    .unwrap();
    for result in [a.await.unwrap(), b.await.unwrap()] {
        let outcome = snapshot_result(result);
        assert_eq!(outcome["deferred"], true);
        assert!(outcome["continuity_error"].is_string());
    }
    assert!(app.get_webview_window("main").is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_actual_close_requires_the_exact_displayed_loss_revision() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    std::fs::create_dir(path.join("ui-state.bin")).unwrap();
    let first = close_request(&main, Some(SNAPSHOT), None);
    run(&queue).await;
    let first = snapshot_result(first.await.unwrap());
    assert_eq!(first["deferred"], true);
    assert_eq!(first["continuity_discardable"], true);
    let token = first["continuity_revision"].as_str().unwrap();
    // Wrong acknowledgements must retry IO, keep the window and issue a new
    // revision. That new failure must not be discardable by the original token.
    let wrong = close_request(&main, None, Some("0"));
    run(&queue).await;
    let wrong = snapshot_result(wrong.await.unwrap());
    assert_eq!(wrong["deferred"], true);
    assert_ne!(wrong["continuity_revision"], first["continuity_revision"]);
    let stale = close_request(&main, None, Some(token));
    run(&queue).await;
    let stale = snapshot_result(stale.await.unwrap());
    assert_eq!(stale["deferred"], true);
    assert!(app.get_webview_window("main").is_some());
    let exact = close_request(&main, None, stale["continuity_revision"].as_str());
    run(&queue).await;
    assert_eq!(snapshot_result(exact.await.unwrap())["deferred"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_overloaded_close_resolves_without_destroy_and_does_not_mask_disk_failure()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    let (app, main, queue) = app(path.clone(), None, true);
    unlock_current(&app, &main, &queue).await;
    std::fs::create_dir(path.join("ui-state.bin")).unwrap();
    let failing = snapshot_request(&main, Some(SNAPSHOT));
    run(&queue).await;
    assert!(snapshot_result(failing.await.unwrap())["continuity_error"].is_string());
    let held = (0..8)
        .map(|_| snapshot_request(&main, None))
        .collect::<Vec<_>>();
    let overflow = close_request(&main, None, None);
    assert_eq!(queue.lock().unwrap().len(), 8);
    let result = snapshot_result(overflow.await.unwrap());
    assert_eq!(result["deferred"], true);
    assert_eq!(result["continuity_discardable"], false);
    assert!(result["history_error"].is_string());
    assert!(app.get_webview_window("main").is_some());
    run(&queue).await;
    // Drainage resolves the control-only Busy, but not the retained actual IO.
    assert!(
        snapshot_result(held.into_iter().last().unwrap().await.unwrap())["continuity_error"]
            .is_string()
    );
    queue.lock().unwrap().clear();
    std::fs::remove_dir(path.join("ui-state.bin")).unwrap();
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_stale_auth_reply_cannot_consume_an_unseen_loss_warning() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let bad = snapshot_request(&main, Some(r#"{"version":999}"#));
    run(&queue).await;
    assert!(snapshot_result(bad.await.unwrap())["continuity_error"].is_string());
    let state = app.state::<AppState>();
    let edge = AdmissionBarrier::new();
    *state.native_text.reply_edge.lock().unwrap() = Some(edge.clone());
    let g = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let unseen = invoke(&main, &g, SECRET);
    let task = queue.lock().unwrap().pop().unwrap();
    let answering = tokio::spawn(task);
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    lock_session_outcome_inner(&state, None).await;
    edge.release.notify_one();
    answering.await.unwrap();
    refused(unseen.await.unwrap());
    let g = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let warning = invoke(&main, &g, SECRET);
    run(&queue).await;
    let tauri::ipc::InvokeResponse::Err(error) = warning.await.unwrap() else {
        panic!("unseen loss was acknowledged");
    };
    assert!(error.0.as_str().unwrap().contains("Unlock again"));
    assert_locked(&state).await;
    unlock_current(&app, &main, &queue).await; // only this explicit retry acknowledges it
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_slower_ordinary_copy_cannot_supersede_a_newer_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state.native_text.ui_state.before_copy.lock().unwrap() = Some(edge.clone());
    let window = main.clone();
    let receiving =
        tokio::task::spawn_blocking(move || ui_request(&window, "save_ui_state", Some(SNAPSHOT)));
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    let newer = snapshot_request(&main, Some(NEWER_SNAPSHOT));
    drop(release);
    let older = receiving.await.unwrap();
    run(&queue).await; // the earlier ordinary invocation copied/queued last
    assert!(matches!(
        older.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    run(&queue).await;
    assert!(snapshot_result(newer.await.unwrap())["continuity_error"].is_null());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, NEWER_SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_old_ordinary_writer_cannot_regress_a_superseding_durable_save() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let older = ui_request(&main, "save_ui_state", Some(SNAPSHOT));
    let snapshot = snapshot_request(&main, Some(SNAPSHOT));
    let newer = ui_request(&main, "save_ui_state", Some(NEWER_SNAPSHOT));
    run(&queue).await; // actual newer ordinary IO supersedes the snapshot
    assert!(matches!(
        newer.await.unwrap(),
        tauri::ipc::InvokeResponse::Ok(_)
    ));
    let old = queue.lock().unwrap().remove(0);
    old.await; // same authorized generation, but earlier ingress
    refused(older.await.unwrap());
    run(&queue).await;
    assert!(snapshot_result(snapshot.await.unwrap())["continuity_error"].is_null());
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, NEWER_SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_lost_observer_retains_actual_io_and_unlock_waits_for_its_result() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let (edge, release) = BlockingIoBarrier::new();
    *state
        .native_text
        .ui_state
        .snapshots
        .before_io
        .lock()
        .unwrap() = Some(edge.clone());
    let reply = snapshot_request(&main, Some(SNAPSHOT));
    let saving = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    tokio::time::timeout(Duration::from_secs(60), edge.arrived.notified())
        .await
        .unwrap();
    saving.abort();
    assert!(saving.await.unwrap_err().is_cancelled());
    assert!(reply.await.is_err());
    assert!(state.native_text.ui_state.lane.try_lock().is_err());
    let g = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let reopened = invoke(&main, &g, SECRET);
    let opening = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    tokio::time::timeout(
        Duration::from_secs(60),
        state.native_text.ui_state.lock_waiting.notified(),
    )
    .await
    .unwrap();
    assert!(!opening.is_finished());
    drop(release);
    tokio::time::timeout(Duration::from_secs(60), opening)
        .await
        .unwrap()
        .unwrap();
    success(reopened.await.unwrap());
    assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_old_admitted_success_cannot_erase_a_newer_delayed_capture_loss() {
    let root = tempfile::tempdir().unwrap();
    let (app, main, queue) = app(root.path().join("vault"), None, true);
    unlock_current(&app, &main, &queue).await;
    let state = app.state::<AppState>();
    let earlier = snapshot_request(&main, Some(SNAPSHOT));
    let (copy_edge, release_copy) = BlockingIoBarrier::new();
    *state
        .native_text
        .ui_state
        .snapshots
        .before_publish
        .lock()
        .unwrap() = Some(copy_edge.clone());
    let window = main.clone();
    let copying = tokio::task::spawn_blocking(move || {
        let oversized = "x".repeat(MAX_UI_STATE_BYTES + 1);
        snapshot_request(&window, Some(&oversized))
    });
    tokio::time::timeout(Duration::from_secs(60), copy_edge.arrived.notified())
        .await
        .unwrap();
    let (io_edge, release_io) = BlockingIoBarrier::new();
    *state
        .native_text
        .ui_state
        .snapshots
        .before_io
        .lock()
        .unwrap() = Some(io_edge.clone());
    let saving = tokio::spawn(queue.lock().unwrap().pop().unwrap());
    tokio::time::timeout(Duration::from_secs(60), io_edge.arrived.notified())
        .await
        .unwrap();
    // The older real Job is admitted. Publish the newer failed capture before
    // allowing that actual disk write to succeed and record its outcome.
    drop(release_copy);
    let lost = copying.await.unwrap();
    drop(release_io);
    saving.await.unwrap();
    assert!(snapshot_result(earlier.await.unwrap())["continuity_error"]
        .as_str()
        .unwrap()
        .contains("too large"));
    drop(queue.lock().unwrap().pop());
    assert!(lost.await.is_err());
    let close = close_request(&main, None, None);
    run(&queue).await;
    let close = snapshot_result(close.await.unwrap());
    assert_eq!(close["deferred"], true);
    assert!(close["continuity_error"]
        .as_str()
        .unwrap()
        .contains("too large"));
    let g = state
        .ui_session_generation
        .load(Ordering::SeqCst)
        .to_string();
    let warning = invoke(&main, &g, SECRET);
    run(&queue).await;
    refused(warning.await.unwrap());
    assert_locked(&state).await;
    unlock_current(&app, &main, &queue).await;
    assert_eq!(read_ui(&main, &queue).await, SNAPSHOT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_snapshot_foreign_origin_loss_can_be_acknowledged_without_writing_either_vault() {
    let root = tempfile::tempdir().unwrap();
    let path_a = root.path().join("first");
    let path_b = root.path().join("second");
    let (first, main, queue) = app(path_a.clone(), None, true);
    let (second, other, other_queue) = app(path_b.clone(), None, true);
    unlock_current(&first, &main, &queue).await;
    unlock_current(&second, &other, &other_queue).await;
    for (window, requests, json) in [
        (&main, &queue, SNAPSHOT),
        (&other, &other_queue, NEWER_SNAPSHOT),
    ] {
        let saved = ui_request(window, "save_ui_state", Some(json));
        run(requests).await;
        assert!(matches!(
            saved.await.unwrap(),
            tauri::ipc::InvokeResponse::Ok(_)
        ));
    }
    let before_a = std::fs::read(path_a.join("ui-state.bin")).unwrap();
    let before_b = std::fs::read(path_b.join("ui-state.bin")).unwrap();
    let old = snapshot_request(&main, Some(NEWER_SNAPSHOT));
    let state = first.state::<AppState>();
    let other_state = second.state::<AppState>();
    let foreign = other_state.store.lock().await.take().unwrap();
    let original = state.store.lock().await.replace(foreign).unwrap();
    let original_target = state
        .native_text
        .ui_state
        .install_target(other_state.native_text.ui_state.original_target().unwrap())
        .unwrap();
    let blocked = close_request(&main, None, None);
    run(&queue).await;
    let blocked = snapshot_result(blocked.await.unwrap());
    assert_eq!(blocked["deferred"], true);
    assert_eq!(blocked["continuity_discardable"], false);
    assert!(blocked["continuity_revision"].is_null());
    assert_eq!(
        blocked["history_error"],
        "The original vault changed while closing."
    );
    drop(queue.lock().unwrap().pop());
    assert!(old.await.is_err());

    // Issue the revision through an actual IO failure on the original mount
    // after its key drain succeeds. Preserve the previously saved ciphertext.
    let foreign = state.store.lock().await.replace(original).unwrap();
    let foreign_target = state
        .native_text
        .ui_state
        .install_target(original_target.clone())
        .unwrap();
    let snapshot_path = path_a.join("ui-state.bin");
    let parked = path_a.join("saved-ui-before-close.bin");
    std::fs::rename(&snapshot_path, &parked).unwrap();
    std::fs::create_dir(&snapshot_path).unwrap();
    let close = close_request(&main, None, None);
    run(&queue).await;
    let close = snapshot_result(close.await.unwrap());
    assert_eq!(close["deferred"], true);
    assert_eq!(close["continuity_discardable"], true);
    assert!(close["continuity_error"].is_string());
    assert!(close["history_error"].is_null());
    let revision = close["continuity_revision"].as_str().unwrap();
    std::fs::remove_dir(&snapshot_path).unwrap();
    std::fs::rename(&parked, &snapshot_path).unwrap();

    let original = state.store.lock().await.replace(foreign).unwrap();
    drop(state.native_text.ui_state.install_target(foreign_target));
    let acknowledged = close_request(&main, None, Some(revision));
    run(&queue).await;
    let acknowledged = snapshot_result(acknowledged.await.unwrap());
    // The former snapshot-only close could finish here. With canonical
    // Sources, acknowledging DATA loss cannot certify a foreign owner pair.
    // Retain both original owners and leave both ciphertexts unchanged.
    assert_eq!(acknowledged["deferred"], true);
    assert_eq!(
        acknowledged["history_error"],
        "The original vault changed while closing."
    );
    assert!(
        state
            .native_text
            .ui_state
            .snapshots
            .close_decision(Some(revision))
            .acknowledged
    );
    assert!(state.native_text.sources.retains_original(&original));
    {
        let store = state.store.lock().await;
        let foreign = store.as_ref().expect("foreign facade retained");
        assert!(!state.native_text.sources.retains_original(foreign));
        assert!(other_state.native_text.sources.retains_original(foreign));
    }
    assert!(state.session_lock_requested.load(Ordering::SeqCst));
    assert_eq!(
        std::fs::read(path_a.join("ui-state.bin")).unwrap(),
        before_a
    );
    assert_eq!(
        std::fs::read(path_b.join("ui-state.bin")).unwrap(),
        before_b
    );
    let foreign = state.store.lock().await.replace(original).unwrap();
    *other_state.store.lock().await = Some(foreign);
    drop(state.native_text.ui_state.install_target(original_target));
    // The same acknowledged close can now retire the actual original pair.
    let retry = close_request(&main, None, Some(revision));
    run(&queue).await;
    let retried = snapshot_result(retry.await.unwrap());
    assert_eq!(retried["deferred"], false);
    assert!(retried["history_error"].is_null());
    assert!(state.store.lock().await.is_none());
    assert!(other_state.store.lock().await.is_some());
    assert_eq!(
        std::fs::read(path_a.join("ui-state.bin")).unwrap(),
        before_a
    );
    assert_eq!(
        std::fs::read(path_b.join("ui-state.bin")).unwrap(),
        before_b
    );
}

/// Closing between the Pending save and activation loses the only signing
/// device. A later start must give that reason and leave the files alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupted_native_creation_reopens_with_an_honest_repeatable_message() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("vault");
    {
        let (app, main, queue) = app(path.clone(), None, true);
        unlock_current(&app, &main, &queue).await;
        let state = app.state::<AppState>();
        let edge = AdmissionBarrier::new();
        // Every step before this one, including the Pending save, has run.
        *state.native_text.found_step_edge.lock().unwrap() =
            Some(("transport preparation", edge.clone()));
        let reply = found_request(&main, 1, "Original");
        let task = tokio::spawn(run(&queue));
        timeout(Duration::from_secs(60), edge.arrived.notified())
            .await
            .expect("the real creation saved its Pending row");
        let close = register_vault_close(&state).await.unwrap();
        edge.release.notify_one();
        task.await.unwrap();
        refused(reply.await.unwrap());
        timeout(
            Duration::from_secs(60),
            sources::close_server_rows(&state, &SystemClock),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(state.store.lock().await.is_none());
        drop(close);
    }
    drop(catcoms_storage::acquire_vault_session(&path).unwrap());
    let index = path.join("chat-owner-v2/native-registry.bin");
    let index_bytes = std::fs::read(&index).unwrap();
    let networks = || {
        let mut files: Vec<_> = std::fs::read_dir(path.join("servers"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.to_string_lossy().ends_with(".native-net-v1"))
            .map(|file| {
                let bytes = std::fs::read(&file).unwrap();
                (file, bytes)
            })
            .collect();
        files.sort();
        files
    };
    let network_bytes = networks();
    assert_eq!(network_bytes.len(), 1, "the Pending save wrote one network");

    let (app, main, queue) = self::app(path.clone(), None, true);
    let state = app.state::<AppState>();
    // The reason must repeat, and only the correct secret may reveal it.
    for (secret, expected) in [
        (SECRET, boot::CREATION_INTERRUPTED),
        (SECRET, boot::CREATION_INTERRUPTED),
        (
            "a different vault secret",
            "Could not unlock the existing Chat V2 vault.",
        ),
    ] {
        let generation = state
            .ui_session_generation
            .load(Ordering::SeqCst)
            .to_string();
        let reply = invoke(&main, &generation, secret);
        run(&queue).await;
        let tauri::ipc::InvokeResponse::Err(error) = reply.await.unwrap() else {
            panic!("an interrupted creation opened as an ordinary vault");
        };
        assert_eq!(error.0.as_str(), Some(expected));
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
    }
    assert_eq!(std::fs::read(&index).unwrap(), index_bytes);
    assert_eq!(networks(), network_bytes);
}
