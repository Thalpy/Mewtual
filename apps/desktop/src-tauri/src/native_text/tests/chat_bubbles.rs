//! Four real joined peers form two offline bubbles, then exchange their
//! selected history through a single authenticated TCP connection.
use super::*;
use catcoms_app::store::V2MemberSaveRefusal;
use catcoms_replication::chat::{owner_facts::OwnerFactId, ActionId};
use catcoms_rt::PeerId;
use serde_json::{json, Value};
use tauri::Listener;

const LOCAL_SELECTION: Duration = Duration::from_secs(45);
const BRIDGE_SELECTION: Duration = Duration::from_secs(90);

mod founder_archive;
mod governing;
mod rollback;
mod scale;
type Original = (OwnerFactId, [u8; 32]);
type OriginalObservation = Result<Option<Original>, V2MemberSaveRefusal>;

#[derive(Clone, Copy)]
enum OriginalDigestKind {
    RawBytes,
    Audit,
}

struct ArmedGoverningReadback {
    original: std::sync::Weak<server_table::NativeMemberWork>,
    readback: oneshot::Receiver<server_table::GoverningReadbackProof>,
}

struct Desktop {
    app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
    queue: Queue,
    row: Value,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn legacy_leave_refuses_a_live_native_text_row() {
    let root = tempfile::tempdir().unwrap();
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, "Original native row");
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let server = founder.row["server"].as_u64().unwrap();
    let state = founder.app.state::<AppState>();
    assert!(matches!(
        crate::leaving::stop_server(&state, server, &SystemClock).await,
        Err(error) if error == "Leaving this Chat V2 server is currently unavailable."
    ));
    assert!(state.servers.lock().await.native(&server).is_some());
    founder
        .save(
            "send_message",
            2,
            json!({"text": "The original row still saves", "replyTo": null}),
        )
        .await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_paid_history_stage_selects_before_the_next_row_waiter() {
    let root = tempfile::tempdir().unwrap();
    let group = "Original history row custody";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let action = founder
        .save(
            "send_message",
            2,
            json!({"text":"Sent before the member joined","replyTo":null}),
        )
        .await;
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let wire = AdmissionBarrier::new();
    *founder
        .app
        .state::<AppState>()
        .native_text
        .founder_exact_history_request
        .lock()
        .unwrap() = Some(wire.clone());
    let live = AdmissionBarrier::new();
    let mut member = Desktop::unlock(&root.path().join("member"), Some(&live)).await;
    let (staged, release_stage) = BlockingIoBarrier::new();
    let probe = Arc::new(HistoryReplyProbe {
        action,
        edge: AdmissionBarrier::new(),
        staging_retry: AdmissionBarrier::new(),
        capture_busy: AdmissionBarrier::new(),
        staged: Some(staged.clone()),
        waiter_retained: AtomicBool::new(false),
        attempts: std::sync::atomic::AtomicUsize::new(0),
        selection: None,
    });
    for barrier in [&probe.edge, &probe.staging_retry, &probe.capture_busy] {
        barrier.release.notify_one();
    }
    *member
        .app
        .state::<AppState>()
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap() = Some(probe.clone());
    member.row = member.join_founder(&invite, group).await;
    timeout(LOCAL_SELECTION, live.arrived.notified())
        .await
        .unwrap();
    timeout(LOCAL_SELECTION, wire.arrived.notified())
        .await
        .expect("the exact request reached the paid TCP responder");
    SystemClock.sleep(Duration::from_millis(3_250)).await;
    wire.release.notify_one();
    timeout(LOCAL_SELECTION, staged.arrived.notified())
        .await
        .expect("the missed signed Create was staged over the real founder connection");

    let state = member.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let id = member.row["server"].as_u64().unwrap();
    let work = joined_work(&state, id).await;
    let scope = keep_session::current(&state, generation).unwrap();
    let mut following = Box::pin(work.foreground(scope));
    pending_once(following.as_mut()).await;
    drop(release_stage);
    let following = timeout(LOCAL_SELECTION, following).await.unwrap().unwrap();
    let (prepared, row, channel, scope) = capture_joined_worker(&state, id, generation).await;
    let covered = tauri::async_runtime::spawn_blocking(move || {
        let _following = following;
        prepared.selected_archive_target_data(&row, channel, action, &scope)
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(covered, Some(action));
    assert_eq!(probe.attempts.load(Ordering::SeqCst), 1);
    drop(state);
    member.close().await;
    founder.close().await;
}

impl Desktop {
    async fn unlock(path: &Path, pause: Option<&Arc<AdmissionBarrier>>) -> Self {
        let (app, window, queue) = app(path.to_owned(), None, true);
        if let Some(pause) = pause {
            *app.state::<AppState>()
                .native_text
                .join_history_receive_edge
                .lock()
                .unwrap() = Some(pause.clone());
        }
        unlock_current(&app, &window, &queue).await;
        Self {
            app,
            window,
            queue,
            row: Value::Null,
        }
    }

    async fn reopen(path: &Path, pause: Option<&Arc<AdmissionBarrier>>, prior: &Value) -> Self {
        let mut desktop = Self::unlock(path, pause).await;
        let resume = resume_request(&desktop.window);
        run(&desktop.queue).await;
        let resumed = found_value(resume.await.unwrap());
        let [row] = resumed["servers"].as_array().unwrap().as_slice() else {
            panic!("a cold bubble holder has its one original Chat V2 row");
        };
        for field in ["server", "context", "channel"] {
            assert_eq!(row[field], prior[field]);
        }
        desktop.row = row.clone();
        desktop
    }

    async fn close(self) {
        {
            let state = self.app.state::<AppState>();
            let _close = register_vault_close(&state).await.unwrap();
            sources::close_server_rows(&state, &SystemClock)
                .await
                .unwrap();
            assert!(state.store.lock().await.is_none());
            assert!(state.servers.lock().await.is_empty());
        }
        drop(self);
    }

    async fn row_command(&self, command: &str, busy: &str, extra: Value) -> Value {
        command_value_after_busy(
            &self.window,
            &self.queue,
            command,
            busy,
            removal_history_args(&self.row, extra),
        )
        .await
    }

    async fn member_command(&self, command: &str, busy: &str, mut extra: Value) -> Value {
        extra["server"] = self.row["server"].clone();
        extra["expectedContext"] = self.row["context"].clone();
        command_value_after_busy(&self.window, &self.queue, command, busy, extra).await
    }

    async fn inspect_joined<T: Send + 'static>(
        &self,
        inspect: impl FnOnce(
                catcoms_app::store::NativeTextJoinedSelectionPreparation<OsCryptoRng>,
                catcoms_app::store::NativeTextJoinedRowSelection,
                u128,
                catcoms_rt::RequestCancellation,
            ) -> T
            + Send
            + 'static,
    ) -> T {
        let state = self.app.state::<AppState>();
        let id = self.row["server"].as_u64().unwrap();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let local = joined_work(&state, id).await;
        let permit = local
            .foreground(keep_session::current(&state, generation).unwrap())
            .await
            .unwrap();
        let (prepared, selected, channel, scope) =
            capture_joined_worker(&state, id, generation).await;
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            inspect(prepared, selected, channel, scope)
        })
        .await
        .unwrap()
    }

    async fn arm_governing_readback(&self, epoch: u64) -> ArmedGoverningReadback {
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = self.installed_source(&state, generation).await;
        let (answer, readback) = oneshot::channel();
        let prior = source
            .member_work()
            .governing_readback
            .lock()
            .unwrap()
            .replace(server_table::GoverningReadback {
                generation,
                epoch,
                answer,
            });
        assert!(prior.is_none_or(|waiting| waiting.answer.is_closed()));
        ArmedGoverningReadback {
            original: Arc::downgrade(source.member_work()),
            readback,
        }
    }

    async fn await_epoch(
        &self,
        peer_label: &str,
        epoch: u64,
    ) -> catcoms_replication::chat::owner_header::OwnerHeaderId {
        self.await_epoch_with_readback(peer_label, epoch, None)
            .await
    }

    async fn await_epoch_with_readback(
        &self,
        peer_label: &str,
        epoch: u64,
        readback: Option<ArmedGoverningReadback>,
    ) -> catcoms_replication::chat::owner_header::OwnerHeaderId {
        use connected::JoinedCaptureRefusal;
        use V2MemberSaveRefusal as Refusal;
        let mut last = None;
        let deadline = SystemClock
            .monotonic_ms()
            .saturating_add(LOCAL_SELECTION.as_millis() as u64);
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let remaining =
            || Duration::from_millis(deadline.saturating_sub(SystemClock.monotonic_ms()));
        let source = timeout(remaining(), self.installed_source(&state, generation))
            .await
            .expect("the exact installed row is captured within the readback deadline");
        let original = source.member_work();
        let mut selection_wake = original.last_governing_selection.subscribe();
        let last_native =
            |wake: &tokio::sync::watch::Receiver<Option<server_table::GoverningSelection>>| {
                wake.borrow()
                    .filter(|observation| observation.generation == generation)
            };
        let worker_checked = async {
            if let Some(witness) =
                readback.filter(|witness| witness.original.ptr_eq(&Arc::downgrade(original)))
            {
                if let Ok(proof) = witness.readback.await {
                    if proof.generation == generation
                        && proof.position.1 == epoch
                        && proof.checked_at <= deadline
                        && !source.negative().is_cancelled()
                    {
                        eprintln!("{peer_label} independently checked epoch {epoch} at {} ms on the apply turn", proof.checked_at);
                        return proof.position.0;
                    }
                }
            }
            std::future::pending().await
        };
        let inspect = async {
            loop {
                // Only clear wakes that precede this inspection. An apply
                // during the proof wakes another checked read immediately.
                selection_wake.borrow_and_update();
                let scope = source.negative();
                let permit = source
                    .member_work()
                    .foreground(scope.clone())
                    .await
                    .unwrap();
                let observed = match source.try_capture_joined(&state).await {
                    Ok((prepared, row)) if !prepared.is_capture_busy_cached() => {
                        tauri::async_runtime::spawn_blocking(move || {
                            let _permit = permit;
                            prepared.checked_governing_position_for_test(&row, &scope)
                        })
                        .await
                        .unwrap()
                    }
                    Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                        drop(permit);
                        Err(Refusal::Busy)
                    }
                    Err(JoinedCaptureRefusal::Stale) => Err(Refusal::Stale),
                };
                if let Ok((head, current)) = observed {
                    assert!(
                        current <= epoch,
                        "{peer_label} passed expected epoch {epoch}"
                    );
                    if current == epoch && SystemClock.monotonic_ms() <= deadline {
                        return head;
                    }
                }
                let native = last_native(&selection_wake);
                let retry_own_cut = matches!(observed, Err(Refusal::Busy))
                    && native.is_some_and(|observation| observation.position.1 >= epoch);
                last = Some(observed);
                // Each inspection needs the real row permit and disk proof.
                // Observe the original worker's apply wake first. Under scale load the
                // disk proof can take longer than a two-second fallback and
                // queue ahead of the very Add the fixture is waiting for.
                let fallback = if retry_own_cut {
                    100
                } else {
                    deadline
                        .saturating_sub(SystemClock.monotonic_ms())
                        .saturating_sub(2_000)
                        .clamp(150, 8_000)
                };
                tokio::select! {
                    _ = selection_wake.changed() => {}
                    _ = SystemClock.sleep(Duration::from_millis(fallback)) => {}
                }
            }
        };
        let selected = timeout(remaining(), async {
            tokio::select! {
                biased;
                head = worker_checked => head,
                head = inspect => head,
            }
        })
        .await;
        // Dropping the raced receiver retires an unclaimed test request.
        original
            .governing_readback
            .lock()
            .unwrap()
            .take_if(|request| request.answer.is_closed());
        if let Ok(head) = selected {
            return head;
        }

        // Probe the mounted worker's actual outgoing lane only on failure.
        // Preparing a route while waiting would compete for worker resources.
        let route = timeout(
            Duration::from_secs(3),
            self.inspect_joined(|prepared, row, _, scope| {
                prepared.prepare_governing_exchange(&row, scope).map(|_| ())
            }),
        )
        .await;
        let id = self.row["server"].as_u64().unwrap();
        let worker = original.worker_generation.load(Ordering::SeqCst);
        let native = last_native(&selection_wake)
            .map(|observation| (observation.position, observation.selected_at));
        panic!(
            "{peer_label} could not prove epoch {epoch} for row {id} by {deadline} ms, last checked {last:?}, \
             worker last selected {native:?}, original governing route {route:?}, worker generation {worker}, local row {:p}",
            Arc::as_ptr(original),
        );
    }

    async fn installed_source(&self, state: &AppState, generation: u64) -> connected::Source {
        let target = state.native_text.ui_state.original_target().unwrap();
        let account = keep_session::current(state, generation).unwrap();
        let mut payment = Some(state.native_text.ui_budget.prepare().unwrap());
        let table = state.servers.lock().await;
        let id = self.row["server"].as_u64().unwrap();
        let row = table.native(&id).unwrap();
        connected::Source::for_installed(generation, &target, row, account, &mut payment).unwrap()
    }

    async fn share(&self) -> Contact {
        let code = self
            .member_command("share_native_chat_contact", membership::BUSY, json!({}))
            .await;
        let bytes = hex::decode(code.as_str().unwrap()).unwrap();
        let card = catcoms_sync::V2MemberContactData::decode(&bytes).unwrap();
        Contact {
            code,
            peer: PeerId::new(*blake3::hash(card.address_data().0).as_bytes()),
            admission: OwnerFactId::from_bytes(*card.admission_data().as_bytes()),
        }
    }

    /// Join a bubble with the normal explicit one-shot native contact flow.
    async fn connect_once(&self, destination: &Contact) {
        let result = self
            .member_command(
                "connect_native_chat_contact",
                membership::BUSY,
                json!({"contact":destination.code,"approvedHost":"127.0.0.1","remember":false}),
            )
            .await;
        assert!(result.is_null());
    }

    async fn open_bridge_route(&self, destination: &Contact) {
        use connected::JoinedCaptureRefusal;
        let raw = Arc::new(hex::decode(destination.code.as_str().unwrap()).unwrap());
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = self.installed_source(&state, generation).await;
        let proof = timeout(LOCAL_SELECTION, async {
            loop {
                let scope = source.negative();
                let permit = source
                    .member_work()
                    .foreground(scope.clone())
                    .await
                    .unwrap();
                let prepared = match source.try_capture_joined(&state).await {
                    Ok((prepared, row)) if !prepared.is_capture_busy_cached() => {
                        let raw = raw.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let _permit = permit;
                            let consent = row.capture_contact_consent().unwrap();
                            let attempt = prepared.prepare_member_contact(
                                &row,
                                &raw,
                                std::net::Ipv4Addr::LOCALHOST.into(),
                                scope,
                            )?;
                            Ok((attempt, consent))
                        })
                        .await
                        .unwrap()
                    }
                    Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                        drop(permit);
                        Err(V2MemberSaveRefusal::Busy)
                    }
                    Err(JoinedCaptureRefusal::Stale) => Err(V2MemberSaveRefusal::Stale),
                };
                match prepared {
                    Ok((attempt, consent)) => {
                        return attempt
                            .connect_for_contact_approval(&state.endpoint_dials, consent)
                            .await;
                    }
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(25)).await
                    }
                    Err(error) => {
                        panic!("the original bridge contact preparation refused: {error:?}")
                    }
                }
            }
        })
        .await
        .expect("the original holder connects to the other signed TCP peer")
        .unwrap();
        // This cut creates the actual approved connection but deliberately
        // drops the proof before Remember can install a history grant. The
        // normal one-shot IPC also grants the dialer an in-memory contact,
        // which would mask a broken passive discovery path on that side.
        drop(proof);
    }

    async fn grant(&self, holder: &str, expected: PeerId, offline: [PeerId; 2]) {
        let mut last_candidates = None;
        let mut last_saved_count = None;
        let result = timeout(LOCAL_SELECTION, async {
            loop {
                let (grants, saved) = self
                    .inspect_joined(|prepared, row, _, scope| {
                        (
                            row.history_peer_candidates(),
                            prepared.read_member_contact_approvals(&row, &scope),
                        )
                    })
                    .await;
                last_candidates = grants.clone();
                last_saved_count = saved.as_ref().ok().map(|approvals| approvals.len());
                if let (Some(grants), Ok(saved)) = (grants, saved) {
                    assert!(saved.is_empty(), "the history edge must stay temporary");
                    if grants == [expected] && offline.iter().all(|peer| !grants.contains(peer)) {
                        return;
                    }
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await;
        assert!(
            result.is_ok(),
            "{holder} failed to earn a temporary grant for {expected:?}. Candidates: \
             {last_candidates:?}. Saved grants: {last_saved_count:?}",
        );
    }

    async fn selected(
        &self,
        id: ActionId,
    ) -> Result<Option<Original>, catcoms_app::store::V2MemberSaveRefusal> {
        self.selected_with_digest(id, OriginalDigestKind::RawBytes)
            .await
    }

    async fn selected_with_digest(
        &self,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> OriginalObservation {
        self.inspect_joined(move |prepared, row, channel, scope| {
            if prepared.is_capture_busy_cached() {
                return Err(catcoms_app::store::V2MemberSaveRefusal::Busy);
            }
            match digest {
                OriginalDigestKind::RawBytes => {
                    prepared.selected_archive_original_for_test(&row, channel, id, &scope)
                }
                OriginalDigestKind::Audit => {
                    prepared.selected_archive_audit_original_for_test(&row, channel, id, &scope)
                }
            }
        })
        .await
    }

    async fn await_original(&self, recipient: &str, operation: &str, id: ActionId) -> Original {
        self.await_original_with_digest(recipient, operation, id, OriginalDigestKind::RawBytes)
            .await
    }

    async fn await_original_with_digest(
        &self,
        recipient: &str,
        operation: &str,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> Original {
        self.wait_for_original(id, digest)
            .await
            .unwrap_or_else(|last_observation| {
                panic!(
                    "{recipient} never selected {operation} ({}). Last archive observation was {last_observation:?}",
                    id_hex(id),
                )
            })
    }

    async fn wait_for_original(
        &self,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> Result<Original, Option<OriginalObservation>> {
        let began = SystemClock.monotonic_ms();
        let cutoff = began.saturating_add(LOCAL_SELECTION.as_millis() as u64);
        let state = self.app.state::<AppState>();
        let row_id = self.row["server"].as_u64().unwrap();
        let mut original_work = None;
        let mut last_observation = None;
        let mut last_completed = None;
        let selected = timeout(LOCAL_SELECTION, async {
            original_work = Some(joined_work(&state, row_id).await);
            loop {
                match self.selected_with_digest(id, digest).await {
                    Ok(Some(selected)) => return (selected, SystemClock.monotonic_ms()),
                    other => last_observation = Some(other),
                }
                last_completed = Some(SystemClock.monotonic_ms());
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await;
        let selected = match selected {
            Ok((original, completed)) if completed < cutoff => return Ok(original),
            later => later,
        };
        let selection_time = original_work
            .as_ref()
            .and_then(|work| work.archive_selection_time(id));
        eprintln!(
            "archive observation for {} from {began} ms to {} ms, last checked read at {last_completed:?} ms, selected at {selection_time:?} ms",
            id_hex(id),
            SystemClock.monotonic_ms()
        );
        if let Some(work) =
            original_work.filter(|_| selection_time.is_some_and(|time| time < cutoff))
        {
            // Selection met the original cutoff. A later checked read of
            // the identical signed bytes can wait behind unrelated row
            // work while the scenario is still in this same topology.
            return timeout(LOCAL_SELECTION, async {
                if !Arc::ptr_eq(&work, &joined_work(&state, row_id).await) {
                    return Err(last_observation);
                }
                if let Ok((original, _)) = selected {
                    return Ok(original);
                }
                loop {
                    match self.selected_with_digest(id, digest).await {
                        Ok(Some(original)) => {
                            return if Arc::ptr_eq(&work, &joined_work(&state, row_id).await) {
                                Ok(original)
                            } else {
                                Err(last_observation)
                            };
                        }
                        Err(catcoms_app::store::V2MemberSaveRefusal::Busy) => {}
                        other => return Err(Some(other)),
                    }
                    SystemClock.sleep(Duration::from_millis(150)).await;
                }
            })
            .await
            .unwrap_or(Err(last_observation));
        }
        Err(last_observation)
    }

    async fn save(&self, command: &str, token: u8, mut extra: Value) -> ActionId {
        extra["retryToken"] = json!(hex::encode([token; 32]));
        let receipt = self.row_command(command, sending::BUSY, extra).await;
        assert_eq!(receipt["disposition"], "saved-local");
        ActionId::from_bytes(
            membership::decode_exact_hex(receipt["message_id"].as_str().unwrap()).unwrap(),
        )
    }

    async fn visible(&self, target: ActionId) -> Value {
        self.row_command(
            "get_message_page",
            history::BUSY,
            json!({"receivedAction": id_hex(target)}),
        )
        .await["item"]
            .clone()
    }

    async fn founder_outbox_original(&self, action: ActionId) -> [u8; 32] {
        let state = self.app.state::<AppState>();
        let source = {
            let generation = state.ui_session_generation.load(Ordering::SeqCst);
            let table = state.servers.lock().await;
            let row = table.native(&self.row["server"].as_u64().unwrap()).unwrap();
            connected::Source::for_row(
                generation,
                &state.native_text.ui_state.original_target().unwrap(),
                row,
                keep_session::current(&state, generation).unwrap(),
                &mut Some(state.native_text.ui_budget.prepare().unwrap()),
            )
            .unwrap()
        };
        let (permit, prepared) = receiving::capture_founder_frame(&state, &source)
            .await
            .expect("original founder outbox capture");
        let caller = source.negative();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let page = prepared
                .finish()
                .unwrap()
                .prepare_member_history(0, None, 8, &caller)
                .unwrap();
            let item = page
                .items()
                .find(|item| item.action().id() == action)
                .expect("original in the founder's exact selected outbox");
            *blake3::hash(item.original_bytes()).as_bytes()
        })
        .await
        .unwrap()
    }

    async fn join_founder(&self, invite: &Value, group: &str) -> Value {
        timeout(
            LOCAL_SELECTION,
            command_value_after_busy(
                &self.window,
                &self.queue,
                "join_server",
                JOIN_BUSY,
                json!({"inviteHex":invite,"approvedHost":"127.0.0.1","displayName":"Member",
                       "serverName":group,"isDm":false,"allowSwitchboards":false}),
            ),
        )
        .await
        .expect("the original signed invitation route uses real TCP")
    }

    async fn require_founder_outbox_only(&self, founder: PeerId) {
        timeout(LOCAL_SELECTION, async {
            loop {
                let (own, ordinary, saved) = self
                    .inspect_joined(|prepared, row, _, scope| {
                        (
                            row.founder_own_history_peer(),
                            row.history_peer_candidates(),
                            prepared
                                .read_member_contact_approvals(&row, &scope)
                                .map(|approvals| approvals.len()),
                        )
                    })
                    .await;
                if let (Some(founder_outbox), Ok(saved)) = (own, saved) {
                    assert_eq!(founder_outbox, founder);
                    assert!(ordinary.unwrap().is_empty(), "no generic history approval");
                    assert_eq!(saved, 0, "no saved history approval");
                    let archive = self
                        .inspect_joined(move |prepared, row, channel, scope| {
                            prepared.prepare_archive_history_exchange(
                                &row,
                                channel,
                                founder,
                                scope,
                                &mut OsCryptoRng,
                            )
                        })
                        .await;
                    assert!(
                        matches!(archive, Err(V2MemberSaveRefusal::Stale)),
                        "the founder grant cannot open archive inventory",
                    );
                    return;
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await
        .expect("the current pinned founder proves the connected own-outbox route");
    }
}

struct Contact {
    code: Value,
    peer: PeerId,
    admission: OwnerFactId,
}

struct Bubble {
    removed: ActionId,
    survivor: ActionId,
    label: &'static str,
    originals: [(ActionId, Original); 4],
}

fn id_hex(id: ActionId) -> String {
    hex::encode(id.as_bytes())
}

async fn write_bubble(
    author: &Desktop,
    holder: &Desktop,
    holder_name: &str,
    admission: OwnerFactId,
    base: ActionId,
    token: u8,
    label: &'static str,
) -> Bubble {
    let removed = author
        .save(
            "send_message",
            token,
            json!({"text":format!("{label} original"),"replyTo":null}),
        )
        .await;
    let first = holder.await_original(holder_name, "create", removed).await;
    let edit = author
        .save(
            "edit_message",
            token + 1,
            json!({"messageId":id_hex(removed),"expectedRevision":id_hex(removed),
                   "text":format!("{label} edit")}),
        )
        .await;
    let revised = holder.await_original(holder_name, "edit", edit).await;
    assert_eq!(
        holder.visible(removed).await["text"],
        format!("{label} edit")
    );
    let delete = author
        .save(
            "delete_message",
            token + 2,
            json!({"messageId":id_hex(removed),"expectedRevision":id_hex(edit)}),
        )
        .await;
    let deleted = holder.await_original(holder_name, "delete", delete).await;
    assert!(holder.visible(removed).await.is_null());
    let survivor = author
        .save(
            "send_message",
            token + 3,
            json!({"text":label,"replyTo":id_hex(base)}),
        )
        .await;
    let retained = holder.await_original(holder_name, "reply", survivor).await;
    let originals = [
        (removed, first),
        (edit, revised),
        (delete, deleted),
        (survivor, retained),
    ];
    for (_, original) in &originals {
        assert_eq!(original.0, admission);
    }
    Bubble {
        removed,
        survivor,
        label,
        originals,
    }
}

async fn require_union(
    holder: &Desktop,
    left: &Bubble,
    right: &Bubble,
    base: (ActionId, Original),
) {
    use catcoms_app::store::V2MemberSaveRefusal;

    timeout(LOCAL_SELECTION, async {
        let originals = std::iter::once(base)
            .chain(left.originals.iter().copied())
            .chain(right.originals.iter().copied());
        for (id, original) in originals {
            // Background workers may hold the metadata slot even when all
            // expected originals are already durable. Only Busy retries.
            loop {
                match holder.selected(id).await {
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(25)).await;
                    }
                    result => {
                        assert_eq!(result, Ok(Some(original)), "signed original {}", id_hex(id));
                        break;
                    }
                }
            }
        }
        for bubble in [left, right] {
            assert!(holder.visible(bubble.removed).await.is_null());
            assert_eq!(holder.visible(bubble.survivor).await["text"], bubble.label);
        }
    })
    .await
    .expect("the selected signed union and its projections remain readable");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_recovers_warm_and_cold_founder_outbox_with_live_receive_parked() {
    let temp = tempfile::tempdir().unwrap();
    let founder_path = temp.path().join("founder");
    let joined_path = temp.path().join("member");
    let group = "Founder outbox";
    let mut founder = Desktop::unlock(&founder_path, None).await;
    let request = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(request.await.unwrap());
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let bytes = hex::decode(invite.as_str().unwrap()).unwrap();
    let packet = catcoms_app::store::NativeTextInvitePacketData::decode(&bytes).unwrap();
    let founder_peer = packet.connected_peer_data();
    let founder_admission = OwnerFactId::from_bytes(packet.binding().spec_data().anchor.admission);
    let idle = AdmissionBarrier::new();
    {
        let state = founder.app.state::<AppState>();
        *state
            .native_text
            .founder_publication_idle_edge
            .lock()
            .unwrap() = Some(idle.clone());
    }
    let park = AdmissionBarrier::new();
    let mut joined = Desktop::unlock(&joined_path, Some(&park)).await;
    joined.row = joined.join_founder(&invite, group).await;
    timeout(LOCAL_SELECTION, park.arrived.notified())
        .await
        .unwrap();
    timeout(LOCAL_SELECTION, idle.arrived.notified())
        .await
        .expect("the founder's real Join wake produced one idle scan");
    timeout(
        LOCAL_SELECTION,
        founder
            .app
            .state::<AppState>()
            .native_text
            .founder_discovery_omitted
            .notified(),
    )
    .await
    .expect("the original founder omitted Discovery before its first save");
    assert_ne!(
        joined
            .inspect_joined(|_, row, _, _| row.founder_own_history_peer())
            .await,
        Some(founder_peer),
    );

    let turn = Arc::new(PublicationTurnProbe {
        before: AdmissionBarrier::new(),
        queued: Notify::new(),
        woke_from_idle: AtomicBool::new(false),
    });
    {
        let state = founder.app.state::<AppState>();
        *state.native_text.publication_turn_probe.lock().unwrap() = Some(turn.clone());
    }
    let create = founder
        .save(
            "send_message",
            71,
            json!({"text":"Warm founder original","replyTo":null}),
        )
        .await;
    idle.release.notify_one();
    timeout(LOCAL_SELECTION, turn.before.arrived.notified())
        .await
        .expect("the original founder worker observed the saved message");
    assert!(turn.woke_from_idle.load(Ordering::SeqCst));
    turn.before.release.notify_one();
    assert_eq!(
        joined
            .await_original("member", "warm founder create", create)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(create).await
        ),
    );
    joined.require_founder_outbox_only(founder_peer).await;

    use catcoms_replication::chat::{ActionState, V2OrdinaryReceiveStatus};
    for (id, expected) in [
        (
            create,
            (
                Some(V2OrdinaryReceiveStatus::Retained(ActionState::Valid)),
                0,
            ),
        ),
        (ActionId::from_bytes([0xa5; 32]), (None, 1)),
    ] {
        let actual = timeout(LOCAL_SELECTION, async {
            loop {
                match joined
                    .inspect_joined(move |prepared, row, channel, scope| {
                        if prepared.is_capture_busy_cached() {
                            return Err(V2MemberSaveRefusal::Busy);
                        }
                        prepared.check_local_archive_ancestry_for_test(&row, channel, id, &scope)
                    })
                    .await
                {
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(100)).await
                    }
                    checked => return checked.expect("the local archive replay was checked"),
                }
            }
        })
        .await
        .expect("the local archive replay completed");
        assert_eq!(actual, expected);
    }
    let edit = founder
        .save(
            "edit_message",
            72,
            json!({"messageId":id_hex(create), "expectedRevision":id_hex(create), "text":"Edited"}),
        )
        .await;
    assert_eq!(
        joined
            .await_original("member", "warm founder edit", edit)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(edit).await
        ),
    );
    assert_eq!(joined.visible(create).await["text"], "Edited");
    let delete = founder
        .save(
            "delete_message",
            73,
            json!({"messageId":id_hex(create), "expectedRevision":id_hex(edit)}),
        )
        .await;
    assert_eq!(
        joined
            .await_original("member", "warm founder delete", delete)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(delete).await
        ),
    );
    assert!(joined.visible(create).await.is_null());

    let joined_row = joined.row.clone();
    let founder_row = founder.row.clone();
    // Close the authenticated route before saving one more original. Nothing
    // on the joined peer knew its ActionId before the cold inventory round.
    joined.close().await;
    let cold_original = founder
        .save(
            "send_message",
            74,
            json!({"text":"Saved with member offline","replyTo":null}),
        )
        .await;
    let exact = founder.founder_outbox_original(cold_original).await;
    founder.close().await;
    let founder = Desktop::reopen(&founder_path, None, &founder_row).await;
    let park_cold = AdmissionBarrier::new();
    let joined = Desktop::reopen(&joined_path, Some(&park_cold), &joined_row).await;
    timeout(LOCAL_SELECTION, park_cold.arrived.notified())
        .await
        .unwrap();
    assert_eq!(joined.selected(cold_original).await.unwrap(), None);
    assert_eq!(joined.join_founder(&invite, group).await, joined_row);
    joined.require_founder_outbox_only(founder_peer).await;
    assert_eq!(
        joined
            .await_original(
                "reopened member",
                "founder create saved offline",
                cold_original
            )
            .await,
        (founder_admission, exact),
    );
    assert_eq!(
        joined.visible(cold_original).await["text"],
        "Saved with member offline"
    );
    assert!(joined.visible(create).await.is_null());
    joined.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_offline_bubbles_merge_through_the_only_remaining_tcp_bridge() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut founder = Desktop::unlock(&root.join("founder"), None).await;
    let request = found_request(&founder.window, 1, "Offline bubbles");
    run(&founder.queue).await;
    founder.row = found_value(request.await.unwrap());

    let mut peers = Vec::with_capacity(4);
    for name in ["author-left", "holder-left", "holder-right", "author-right"] {
        let invite = founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await;
        let mut joined = Desktop::unlock(&root.join(name), None).await;
        joined.row = timeout(
            LOCAL_SELECTION,
            command_value_after_busy(
                &joined.window,
                &joined.queue,
                "join_server",
                JOIN_BUSY,
                json!({"inviteHex":invite,"approvedHost":"127.0.0.1","displayName":name,
                       "serverName":"Offline bubbles","isDm":false,"allowSwitchboards":false}),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("the real TCP Welcome must register {name}"));
        peers.push(joined);
    }
    let [author_left, holder_left, holder_right, author_right]: [Desktop; 4] = peers
        .try_into()
        .unwrap_or_else(|_| panic!("four independently joined native vaults"));
    let selected_head = author_right.await_epoch("author-right", 4).await;
    for (label, peer) in [
        ("author-left", &author_left),
        ("holder-left", &holder_left),
        ("holder-right", &holder_right),
    ] {
        assert_eq!(peer.await_epoch(label, 4).await, selected_head);
    }
    let left_writer = author_left.share().await;
    let right_writer = author_right.share().await;
    assert_ne!(left_writer.admission, right_writer.admission);

    let base_id = founder
        .save(
            "send_message",
            41,
            json!({"text":"Before the split","replyTo":null}),
        )
        .await;
    let base = holder_left
        .await_original("holder-left", "founder create before the split", base_id)
        .await;
    for (name, peer) in [
        ("author-left", &author_left),
        ("holder-right", &holder_right),
        ("author-right", &author_right),
    ] {
        assert_eq!(
            peer.await_original(name, "founder create before the split", base_id)
                .await,
            base
        );
    }
    founder.close().await;

    holder_left.connect_once(&left_writer).await;
    holder_right.connect_once(&right_writer).await;
    let (left, right) = tokio::join!(
        write_bubble(
            &author_left,
            &holder_left,
            "holder-left",
            left_writer.admission,
            base_id,
            42,
            "Left reply"
        ),
        write_bubble(
            &author_right,
            &holder_right,
            "holder-right",
            right_writer.admission,
            base_id,
            48,
            "Right reply"
        ),
    );
    // The independent groups could obtain the common parent while the
    // founder lived. Neither holder has selected an action from the other.
    for (holder, absent) in [(&holder_left, &right), (&holder_right, &left)] {
        for (id, _) in absent.originals {
            assert_eq!(holder.selected(id).await.unwrap(), None);
        }
    }
    author_left.close().await;
    author_right.close().await;

    let left_path = root.join("holder-left");
    let right_path = root.join("holder-right");
    let left_row = holder_left.row.clone();
    let right_row = holder_right.row.clone();
    holder_left.close().await;
    holder_right.close().await;
    let park_left = AdmissionBarrier::new();
    let park_right = AdmissionBarrier::new();
    let holder_left = Desktop::reopen(&left_path, Some(&park_left), &left_row).await;
    let holder_right = Desktop::reopen(&right_path, Some(&park_right), &right_row).await;
    timeout(LOCAL_SELECTION, async {
        tokio::join!(park_left.arrived.notified(), park_right.arrived.notified());
    })
    .await
    .expect("both original live receive loops are parked before dialing the bridge");

    assert_eq!(
        holder_left.await_epoch("cold holder-left", 4).await,
        selected_head
    );
    assert_eq!(
        holder_right.await_epoch("cold holder-right", 4).await,
        selected_head
    );
    let left_contact = holder_left.share().await;
    let right_contact = holder_right.share().await;
    for holder in [&holder_left, &holder_right] {
        assert!(holder
            .inspect_joined(|_, row, _, _| row.history_peer_candidates())
            .await
            .unwrap()
            .is_empty());
    }
    holder_left.open_bridge_route(&right_contact).await;
    let offline = [left_writer.peer, right_writer.peer];
    tokio::join!(
        holder_left.grant("holder-left", right_contact.peer, offline),
        holder_right.grant("holder-right", left_contact.peer, offline),
    );
    let mut received_left = [false; 4];
    let mut received_right = [false; 4];
    let bridge = async |holder: &Desktop, remote: &Bubble, received: &mut [bool; 4]| {
        // Check outstanding originals in turn. A late first record must
        // not hide progress on the other records in the timeout report.
        loop {
            for (index, (id, original)) in remote.originals.iter().copied().enumerate() {
                if received[index] {
                    continue;
                }
                if let Ok(Some(found)) = holder.selected(id).await {
                    assert_eq!(found, original);
                    received[index] = true;
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
            if received.iter().all(|present| *present) {
                return;
            }
        }
    };
    let settled = timeout(BRIDGE_SELECTION, async {
        tokio::join!(
            bridge(&holder_left, &right, &mut received_left),
            bridge(&holder_right, &left, &mut received_right),
        )
    })
    .await;
    let missing = |bubble: &Bubble, received: [bool; 4]| {
        bubble
            .originals
            .iter()
            .zip(received)
            .filter_map(|((id, _), present)| (!present).then_some(*id))
            .collect::<Vec<_>>()
    };
    if settled.is_ok() {
        require_union(&holder_left, &left, &right, (base_id, base)).await;
        require_union(&holder_right, &left, &right, (base_id, base)).await;
    }
    // Retire the original worker lifetimes even on timeout so this
    // fixture cannot leave active vaults behind for a later native test.
    park_left.release.notify_one();
    park_right.release.notify_one();
    holder_right.close().await;
    holder_left.close().await;
    assert!(
        settled.is_ok(),
        "passive bridge stalled with live receive parked. Missing on left: {:?}. Missing on right: {:?}",
        missing(&right, received_left),
        missing(&left, received_right),
    );

    rollback::check_with_pinned_main(&left_path).await;
    let solo = Desktop::reopen(&left_path, None, &left_row).await;
    require_union(&solo, &left, &right, (base_id, base)).await;
    solo.close().await;
}
