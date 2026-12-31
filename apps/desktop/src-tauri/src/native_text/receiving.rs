//! One bounded receiver on the installed joined row, with guarded live
//! projection and archive selection under the same local permit.
use super::{connected::Source, *};
use catcoms_app::store::{
    NativeTextFounderDependencyExchange, NativeTextFounderFrameOutcome,
    NativeTextFounderMemberReceiver, NativeTextFounderReceived, NativeTextJoinedMemberLedger,
    NativeTextJoinedMemberReceiver, NativeTextJoinedReceivedOriginal, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberPreparation, NativeUiInvocationMetadata,
    V2MemberSaveRefusal,
};
use catcoms_net::{NativeChatMemberFrame, NativeChatMemberGossipEvent};
use catcoms_replication::chat::{ActionId, ActionState, V2OrdinaryReceiveStatus};
use catcoms_rt::RequestCancellation;
use std::time::Duration;

mod founder_archive;

const REOPEN_DELAY: Duration = Duration::from_secs(1);
const DEPENDENCY_TIMEOUT: Duration = Duration::from_secs(2);
const DEPENDENCIES_PER_FRAME: usize = 4;
// In addition to the single in-flight recovery. Each authenticated child
// keeps App's original buffer charge, carrier observation and row selection.
const QUEUED_CHILDREN: usize = 2;
const FOUNDER_CAPTURE_RETRY_DELAY: Duration = Duration::from_millis(25);
const FOUNDER_CAPTURE_ATTEMPTS: usize = 8;
const FOUNDER_RECEIVE_RETRY_MS: u64 = 2_000;
const FOUNDER_ARCHIVE_RECONCILE_MS: u64 = 1_000;

type FounderPreparation = NativeTextMemberPreparation<catcoms_net::MeshService, OsCryptoRng>;
type FounderReceiver = NativeTextFounderMemberReceiver<OsCryptoRng>;
type FounderReceiveResult = Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal>;

pub(super) async fn capture_founder_frame(
    state: &AppState,
    source: &Source,
) -> Option<(tokio::sync::OwnedMutexGuard<()>, FounderPreparation)> {
    let mut scope = source.negative();
    for attempt in 0..FOUNDER_CAPTURE_ATTEMPTS {
        let permit = source.member_work().foreground(scope.clone()).await?;
        if let Some(prepared) = source.capture(state).await {
            return Some((permit, prepared));
        }
        drop(permit);
        if attempt + 1 == FOUNDER_CAPTURE_ATTEMPTS {
            break;
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = SystemClock.sleep(FOUNDER_CAPTURE_RETRY_DELAY) => {}
        }
    }
    None
}

pub(super) async fn run_founder<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
) {
    let mut scope = source.negative();
    let channel = source.channel();
    let mut receiver: Option<FounderReceiver> = None;
    let mut next_archive_check = SystemClock.monotonic_ms();
    let mut archive_cursor = 0;
    let mut archive_recovery = founder_archive::Recovery::default();
    loop {
        let state = app.state::<AppState>();
        let now = SystemClock.monotonic_ms();
        if now >= next_archive_check {
            next_archive_check = now.saturating_add(FOUNDER_ARCHIVE_RECONCILE_MS);
            if let Some(target) =
                reconcile_founder_archive_change(&state, source, &mut archive_cursor).await
            {
                source.notify_received(app, &state, Some(target)).await;
            }
        }
        let Some(mut original) = receiver.take() else {
            // Any pending archive item belongs to the retired receiver.
            archive_recovery = founder_archive::Recovery::default();
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = SystemClock.sleep(REOPEN_DELAY) => {},
            }
            let local = source.member_work();
            // This registration has no receiver yet. Taking a FIFO turn lets it
            // subscribe even when another periodic worker always wins the timer.
            let Some(permit) = local.foreground(scope.clone()).await else {
                return;
            };
            let Some(preparation) = source.capture(&state).await else {
                continue;
            };
            let caller = scope.clone();
            let Ok(Ok(prepared)) = tauri::async_runtime::spawn_blocking(move || {
                let _permit = permit;
                preparation.prepare_founder_member_ingress(channel, caller)
            })
            .await
            else {
                continue;
            };
            receiver = prepared.open().await.ok();
            #[cfg(test)]
            if receiver.is_some() {
                state.native_text.founder_ingress_ready.notify_one();
            }
            continue;
        };
        // A warm founder is an ordinary history requester too. Discovery only
        // nominates live members. The holder still enforces its own approval
        // on this connection. An empty candidate set schedules no request.
        if archive_recovery.is_due(now) {
            let Some(advanced) = archive_recovery.turn(app, &state, source, original).await else {
                source.notify_received(app, &state, None).await;
                archive_recovery = founder_archive::Recovery::default();
                continue;
            };
            original = advanced;
        }
        let event = if let Some(event) = archive_recovery.take_live() {
            Some(event)
        } else {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                event = original.next() => event,
                _ = SystemClock.sleep(Duration::from_millis(
                    next_archive_check.saturating_sub(SystemClock.monotonic_ms()),
                )) => {
                    receiver = Some(original);
                    continue;
                }
            }
        };
        match event {
            Some(NativeChatMemberGossipEvent::Frame(frame)) => {
                if let Some((original, action)) =
                    receive_founder_frame(app, &state, source, original, frame).await
                {
                    receiver = Some(original);
                    if let Some((action, live_create)) = action {
                        source
                            .notify_chat_change(app, &state, Some(action), live_create)
                            .await;
                    }
                }
            }
            Some(NativeChatMemberGossipEvent::RecoveryNeeded(publisher)) => {
                archive_recovery.note_loss(publisher, SystemClock.monotonic_ms());
                receiver = Some(original);
            }
            None => {
                drop(original);
                archive_recovery = founder_archive::Recovery::default();
                source.notify_received(app, &state, None).await;
            }
        }
    }
}

async fn reconcile_founder_archive_change(
    state: &AppState,
    source: &Source,
    cursor: &mut usize,
) -> Option<ActionId> {
    let local = source.member_work().clone();
    let pending = local.pending_archive_changes();
    let index = (0..pending.len())
        .map(|offset| (*cursor + offset) % pending.len())
        .find(|index| pending[*index].is_some())?;
    let permit = local.try_background()?;
    let preparation = source.capture(state).await?;
    let change = pending[index]?;
    *cursor = (index + 1) % pending.len();
    let channel = source.channel();
    let caller = source.negative();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let selected = preparation.selected_founder_archive_target(channel, change.action, &caller);
        if caller.is_cancelled() {
            return None;
        }
        selected
            .ok()
            .and_then(|target| local.reconcile_archive_change(change, target))
            .or_else(|| local.take_archive_invalidation(change))
    })
    .await
    .ok()
    .flatten()
}

async fn run_founder_receive<I: Send + 'static>(
    state: &AppState,
    source: &Source,
    mut receiver: FounderReceiver,
    mut input: I,
    run: impl Fn(
            FounderPreparation,
            &FounderReceiver,
            &I,
            &server_table::NativeMemberWork,
        ) -> FounderReceiveResult
        + Copy
        + Send
        + 'static,
) -> Option<(FounderReceiver, I, FounderReceiveResult)> {
    let deadline = SystemClock
        .monotonic_ms()
        .saturating_add(FOUNDER_RECEIVE_RETRY_MS);
    let mut scope = source.negative();
    let mut rotated = false;
    loop {
        let Some((permit, preparation)) = capture_founder_frame(state, source).await else {
            return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)));
        };
        let local = source.member_work().clone();
        let (next_receiver, next_input, result) = tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let result = run(preparation, &receiver, &input, &local);
            if let Ok(NativeTextFounderFrameOutcome::Retained(receipt)) = &result {
                note_founder_archive_change(&local, receipt);
            }
            (receiver, input, result)
        })
        .await
        .ok()?;
        receiver = next_receiver;
        input = next_input;
        // App retires only a mounted cache at exact import capacity. The
        // original frame or response and its carrier stay with this task.
        if matches!(result, Err(V2MemberSaveRefusal::ReceiveCapacity))
            && !rotated
            && !scope.is_cancelled()
        {
            rotated = true;
            continue;
        }
        if !matches!(result, Err(V2MemberSaveRefusal::Busy))
            || SystemClock.monotonic_ms() >= deadline
        {
            #[cfg(test)]
            if let Err(ref refusal) = result {
                eprintln!("native founder receive stopped: {refusal:?}");
            }
            return Some((receiver, input, result));
        }
        // The original input still owns its carrier scope. The local permit
        // and the refused physical preparation have both returned.
        #[cfg(test)]
        state.native_text.founder_receive_busy.notify_one();
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = SystemClock.sleep(FOUNDER_CAPTURE_RETRY_DELAY) => {},
        }
    }
}

async fn receive_founder_frame<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    mut receiver: FounderReceiver,
    mut frame: NativeChatMemberFrame,
) -> Option<(FounderReceiver, Option<(ActionId, bool)>)> {
    let mut remaining = DEPENDENCIES_PER_FRAME;
    loop {
        let (original, original_frame, next) = run_founder_receive(
            state,
            source,
            receiver,
            frame,
            move |prepared, receiver, frame, local| {
                if remaining > 0 {
                    prepared.receive_founder_member_with_recovery(receiver, frame, local)
                } else {
                    prepared
                        .receive_founder_member(receiver, frame, local)
                        .map(|received| {
                            received.map_or(
                                NativeTextFounderFrameOutcome::Unresolved,
                                NativeTextFounderFrameOutcome::Retained,
                            )
                        })
                }
            },
        )
        .await?;
        receiver = original;
        frame = original_frame;

        let exchange = match next {
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) => {
                // The notice invalidates cached text. A fresh read still
                // requires the exact archive selection for mounted rows.
                let create = live_create_notice(
                    receipt.action,
                    receipt.projection_target,
                    receipt.archived != Some(false),
                );
                return Some((receiver, Some((receipt.projection_target, create))));
            }
            Ok(NativeTextFounderFrameOutcome::NeedsDependency(exchange)) => exchange,
            _ => break,
        };
        let (original, recovered) =
            recover_founder_chain(app, state, source, receiver, exchange, &mut remaining).await?;
        receiver = original;
        if !recovered {
            break;
        }
    }
    Some((receiver, None))
}

async fn recover_founder_chain<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    mut receiver: FounderReceiver,
    first: NativeTextFounderDependencyExchange,
    remaining: &mut usize,
) -> Option<(FounderReceiver, bool)> {
    let mut next = Some(first);
    let mut waiting = Vec::with_capacity(*remaining);
    loop {
        if let Some(exchange) = next.take() {
            let Some(budget) = remaining.checked_sub(1) else {
                break;
            };
            *remaining = budget;
            let Ok(Ok(response)) =
                tokio::time::timeout(DEPENDENCY_TIMEOUT, exchange.receive()).await
            else {
                break;
            };
            waiting.push(response);
        }
        let Some(response) = waiting.pop() else {
            return Some((receiver, true));
        };
        let may_follow = *remaining > 0;
        let (original, response, result) = run_founder_receive(
            state,
            source,
            receiver,
            response,
            move |prepared, receiver, response, local| {
                prepared
                    .recover_founder_dependency_with_followup(receiver, response, may_follow, local)
            },
        )
        .await?;
        receiver = original;
        match result {
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) => {
                source
                    .notify_received(app, state, Some(receipt.projection_target))
                    .await;
            }
            Ok(NativeTextFounderFrameOutcome::NeedsDependency(exchange)) => {
                waiting.push(response);
                next = Some(exchange);
            }
            _ => break,
        }
    }
    Some((receiver, false))
}

fn note_founder_archive_change(
    local: &server_table::NativeMemberWork,
    receipt: &NativeTextFounderReceived,
) {
    #[cfg(test)]
    if receipt.archived == Some(true) {
        local.record_archive_selection(receipt.action, SystemClock.monotonic_ms());
    }
    if receipt.archived != Some(false) {
        local.settle_archive_change(receipt.action, receipt.projection_target);
    }
}

pub(super) async fn serve_founder_dependencies<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
) {
    let mut scope = source.negative();
    let channel = source.channel();
    // If one Discovery yields, a later live request keeps its ordinary
    // place until Discovery can finish. Expiry or reattachment keeps this
    // obligation on the same original worker.
    let mut owes_discovery = false;
    // Keep inventory fairness separate. A successful Discovery must never
    // consume the ordinary turn owed to a previous inventory or vice versa.
    let mut owes_inventory = false;
    loop {
        tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            _ = SystemClock.sleep(REOPEN_DELAY) => {},
        }
        let state = app.state::<AppState>();
        let local = source.member_work();
        let Some(permit) = local.foreground(scope.clone()).await else {
            return;
        };
        let Some(preparation) = source.capture(&state).await else {
            continue;
        };
        let caller = scope.clone();
        #[cfg(test)]
        let started = SystemClock.monotonic_ms();
        let opened = tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            preparation.attach_founder_dependency_provider(channel, caller)
        })
        .await;
        #[cfg(test)]
        super::connected::governing_trace(
            source,
            "founder dependency attachment",
            started,
            matches!(&opened, Ok(Ok(_))),
        );
        let Ok(Ok(mut provider)) = opened else {
            continue;
        };
        loop {
            if let Some((requests, file_provider)) = provider.take_file_requests() {
                let app = app.clone();
                let source = source.clone();
                tauri::async_runtime::spawn(async move {
                    super::files::remote::serve(&app, &source, requests, Some(file_provider)).await;
                });
            }
            if let Some((requests, studio_provider)) = provider.take_studio_requests() {
                let app = app.clone();
                let source = source.clone();
                tauri::async_runtime::spawn(async move {
                    super::studio_peers::serve(&app, &source, requests, Some(studio_provider))
                        .await;
                });
            }
            if let Some((requests, voice_provider)) = provider.take_voice_requests() {
                let app = app.clone();
                let source = source.clone();
                tauri::async_runtime::spawn(async move {
                    super::voice_routes::serve(&app, &source, requests, Some(voice_provider)).await;
                });
            }
            let Some(request) = provider.next().await else {
                break;
            };
            let discovery = provider.owns_discovery_request(&request);
            let carrier = request
                .current_data()
                .map(|(peer, _)| peer)
                .zip(request.observe_connection());
            // Classification is a scheduling hint only. The provider still
            // authenticates the original request under its existing permit.
            let inventory = !discovery
                && request.current_data().is_some_and(|(_, wire)| {
                    catcoms_sync::owner_v2::OpenedV2MemberHistoryRequest::recognizes(wire)
                });
            #[cfg(test)]
            let wire_class = request.current_data().map(|_| {
                if discovery {
                    "discovery"
                } else if inventory {
                    "history inventory"
                } else {
                    "other"
                }
            });
            let waiting = request.cancellation_authority();
            #[cfg(test)]
            if wire_class == Some("other") {
                let barrier = state
                    .native_text
                    .founder_exact_history_request
                    .lock()
                    .unwrap()
                    .take();
                if let Some(barrier) = barrier {
                    tokio::select! {
                        biased;
                        _ = waiting.revoked() => continue,
                        _ = scope.cancelled() => return,
                        _ = barrier.wait_once() => {},
                    }
                }
            }
            let permit = source
                .take_founder_dependency_turn(
                    waiting.as_ref(),
                    discovery || inventory,
                    if discovery {
                        &mut owes_discovery
                    } else {
                        &mut owes_inventory
                    },
                )
                .await;
            let Some(permit) = permit else {
                if scope.is_cancelled() {
                    return;
                }
                continue;
            };
            let captured = tokio::select! {
                biased;
                _ = waiting.revoked() => continue,
                captured = source.capture(&state) => captured,
            };
            let Some(preparation) = captured else {
                continue;
            };
            #[cfg(test)]
            let started = SystemClock.monotonic_ms();
            let processed = tauri::async_runtime::spawn_blocking(move || {
                let _permit = permit;
                let outcome = preparation.serve_founder_dependency_request(&provider, request);
                (provider, outcome)
            })
            .await;
            #[cfg(test)]
            super::connected::governing_trace(
                source,
                "founder dependency task completion",
                started,
                (wire_class, processed.as_ref().map(|(_, outcome)| outcome)),
            );
            let Ok((next, result)) = processed else {
                break;
            };
            if result.is_ok()
                && carrier.is_some_and(|(peer, lease)| {
                    next.take_workspace_replay(peer, &lease, discovery)
                })
            {
                source.member_work().request_workspace_replay();
            }
            if inventory && result.is_ok() {
                owes_inventory = false;
            }
            if discovery && result.is_ok() {
                owes_discovery = false;
                // Files and Studio use the same live, signed Discovery grant.
                // An empty local workspace can receive another peer's first edit.
                source.remember_archive_peers(next.archive_peers());
            }
            provider = next;
        }
        source.remember_archive_peers(None);
    }
}

pub(super) async fn open(
    state: &AppState,
    source: &Arc<Source>,
) -> Option<NativeTextJoinedMemberReceiver> {
    let channel = source.channel();
    let prepared = with_row(state, source, move |selected, row, _, scope| {
        selected.prepare_member_ingress(&row, channel, scope).ok()
    })
    .await?;
    prepared.open().await.ok()
}

pub(super) async fn run<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    initial: Option<NativeTextJoinedMemberReceiver>,
    _payment: NativeUiInvocationMetadata,
) {
    let local = source.member_work();
    let mut scope = source.negative();
    let mut receiver = initial;
    loop {
        let state = app.state::<AppState>();
        let Some(mut ingress) = receiver.take() else {
            tokio::select! {
                biased;
                _ = scope.cancelled() => break,
                _ = SystemClock.sleep(REOPEN_DELAY) => {}
            }
            receiver = open(&state, source).await;
            continue;
        };
        // Both futures belong to this exact attachment. A closed subscription
        // drops its queue and pending exchange before the next open. Neither
        // a detached task nor a row permit survives a dependency network wait.
        tokio::select! {
            biased;
            _ = scope.cancelled() => break,
            _ = run_attachment(app, &state, source, &mut ingress) => {}
        }
        drop(ingress);
        let retired = local
            .received
            .try_lock()
            .ok()
            .and_then(|mut slot| slot.take());
        drop(retired);
        source.notify_received(app, &state, None).await;
    }
    let retired = local
        .received
        .try_lock()
        .ok()
        .and_then(|mut slot| slot.take());
    drop(retired);
}

/// Follow the authenticated original across blocking work, rollover,
/// queue admission and the active exchange. Dropping any unfinished stage
/// nominates only a peer for separately authorized history. The source
/// suppresses hints after retirement. No carrier lease lives in this guard.
struct RecoveryHint<T> {
    pending: Option<T>,
    handoff: fn(T),
}

impl<T> RecoveryHint<T> {
    fn settle(&mut self) {
        self.pending = None;
    }
}

impl<T> Drop for RecoveryHint<T> {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            (self.handoff)(pending);
        }
    }
}

struct WaitingChild {
    original: Arc<NativeTextJoinedReceivedOriginal>,
    hint: RecoveryHint<(Arc<Source>, catcoms_rt::PeerId)>,
}

/// One consumer preserves the existing per-row dependency exchange limit.
/// A slow carrier must never make ingress wait for a queue position.
async fn run_attachment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    ingress: &mut NativeTextJoinedMemberReceiver,
) {
    let intake = |send: tokio::sync::mpsc::Sender<Box<WaitingChild>>| async move {
        while let Some(event) = ingress.next().await {
            let frame = match event {
                NativeChatMemberGossipEvent::Frame(frame) => frame,
                NativeChatMemberGossipEvent::RecoveryNeeded(publisher) => {
                    if let Some(peer) = publisher {
                        source.note_history_loss(peer);
                    }
                    continue;
                }
            };
            let Some((_, publisher, _)) = frame.current_data() else {
                continue;
            };
            let Some((mut child, status)) = receive(state, source, frame, publisher).await else {
                continue;
            };
            if matches!(
                status,
                JoinedApply::Ordinary(V2OrdinaryReceiveStatus::WaitingForDependencies(_))
            ) {
                // Only keep the paid original. Missing IDs can change while
                // waiting and are recomputed under the checked row on dequeue.
                if let Ok(permit) = send.try_reserve() {
                    permit.send(Box::new(child));
                }
            } else {
                child.hint.settle();
                notify_live(app, state, source, &child.original, status).await;
            }
        }
    };
    drive_attachment(intake, |child| async move {
        let WaitingChild { original, mut hint } = child;
        match repair_child(app, state, source, &original).await {
            None
            | Some(JoinedApply::Ordinary(V2OrdinaryReceiveStatus::WaitingForDependencies(_))) => {}
            Some(status) => {
                hint.settle();
                notify_live(app, state, source, &original, status).await;
            }
        }
    })
    .await;
}

/// Keep the queue scoped to the subscription. The sender reserves a slot
/// before boxing a child, so even a flood cannot allocate a waiting list.
async fn drive_attachment<T, I: Future<Output = ()>, R: Future<Output = ()>>(
    intake: impl FnOnce(tokio::sync::mpsc::Sender<Box<T>>) -> I,
    mut repair: impl FnMut(T) -> R,
) {
    let (send, mut pending) = tokio::sync::mpsc::channel(QUEUED_CHILDREN);
    let intake = intake(send);
    let repair = async {
        while let Some(child) = pending.recv().await {
            repair(*child).await;
        }
    };
    tokio::select! {
        _ = intake => {}
        _ = repair => {}
    }
}

async fn receive(
    state: &AppState,
    source: &Arc<Source>,
    frame: NativeChatMemberFrame,
    publisher: catcoms_rt::PeerId,
) -> Option<(WaitingChild, JoinedApply)> {
    if !prepare_ledger(state, source).await {
        #[cfg(test)]
        eprintln!(
            "chat live receiver row {:p} could not prepare ledger for {publisher:?}",
            Arc::as_ptr(source.member_work())
        );
        source.note_history_loss(publisher);
        return None;
    }
    let channel = source.channel();
    let recovery = source.clone();
    let admission = with_row(state, source, move |selected, row, local, scope| {
        let mut slot = local.received.lock().ok()?;
        #[cfg(test)]
        let open_started = SystemClock.monotonic_ms();
        let opened = selected.open_member_frame(&row, channel, &frame, &scope);
        let original = match opened {
            Ok(original) => original,
            Err(error) => {
                #[cfg(test)]
                eprintln!(
                    "chat live receiver row {local:p} refused frame from {publisher:?}: {error:?}"
                );
                return Some(Err(error));
            }
        };
        #[cfg(test)]
        {
            let elapsed = SystemClock.monotonic_ms().saturating_sub(open_started);
            if elapsed >= 100 {
                eprintln!(
                    "chat live receiver row {local:p} authenticated {:?} in {elapsed} ms",
                    original.action_id_data(),
                );
            }
        }
        let child = WaitingChild {
            original: Arc::new(original),
            hint: RecoveryHint {
                pending: Some((recovery, publisher)),
                handoff: |(source, peer)| source.note_history_loss(peer),
            },
        };
        let status = apply_original(
            &selected,
            &row,
            &mut slot,
            &child.original,
            local,
            &scope,
            true,
        );
        Some(Ok((child, status)))
    })
    .await;
    let (child, status) = match admission {
        // A local capture miss may lose a valid frame. This only reorders
        // independently authorized history work. An authentication failure
        // below never nominates a publisher or allocates a queue entry.
        None | Some(Err(V2MemberSaveRefusal::Busy)) => {
            source.note_history_loss(publisher);
            return None;
        }
        Some(Err(_)) => return None,
        Some(Ok((child, status))) => (child, status?),
    };
    let status = retry_after_rollover(state, source, &child.original, status).await?;
    Some((child, status))
}

async fn repair_child<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    original: &Arc<NativeTextJoinedReceivedOriginal>,
) -> Option<JoinedApply> {
    // Re-stage before any fetch. Another live frame may have supplied all
    // missing parents or rotated the ledger. App rechecks the original lease.
    match apply_and_archive(state, source, original.clone()).await? {
        JoinedApply::Ordinary(V2OrdinaryReceiveStatus::WaitingForDependencies(missing)) => {
            recover_dependencies(app, state, source, original, missing).await;
            apply_and_archive(state, source, original.clone()).await
        }
        status => Some(status),
    }
}

async fn notify_live<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    original: &NativeTextJoinedReceivedOriginal,
    status: JoinedApply,
) {
    let target = original.projection_target_data();
    let id = original.action_id_data();
    let selected = matches!(
        status,
        JoinedApply::Ordinary(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
    );
    if let Some(target) = status.invalidation(target) {
        source
            .notify_chat_change(
                app,
                state,
                Some(target),
                live_create_notice(id, target, selected),
            )
            .await;
    }
}

/// Only a Create projects onto its own action ID. Edits, deletions and joins name
/// the original Create. A pending archive write may invalidate a view but cannot ring.
fn live_create_notice(action: ActionId, target: ActionId, selected: bool) -> bool {
    selected && action == target
}

enum DependencyWork {
    Resolve(Arc<NativeTextJoinedReceivedOriginal>, ActionId),
    Retry(Arc<NativeTextJoinedReceivedOriginal>),
}

async fn recover_dependencies<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    child: &Arc<NativeTextJoinedReceivedOriginal>,
    missing: Vec<ActionId>,
) {
    let mut pending = Vec::with_capacity(2 * DEPENDENCIES_PER_FRAME);
    pending.extend(
        missing
            .into_iter()
            .take(DEPENDENCIES_PER_FRAME)
            .rev()
            .map(|id| DependencyWork::Resolve(child.clone(), id)),
    );
    let mut remaining = DEPENDENCIES_PER_FRAME;
    while let Some(work) = pending.pop() {
        match work {
            DependencyWork::Resolve(child, action) => {
                let Some(next) = remaining.checked_sub(1) else {
                    return;
                };
                remaining = next;
                let Some(parent) = recover_dependency(state, source, &child, action).await else {
                    continue;
                };
                let Some(status) = apply_and_archive(state, source, parent.clone()).await else {
                    continue;
                };
                let JoinedApply::Ordinary(V2OrdinaryReceiveStatus::WaitingForDependencies(missing)) =
                    status
                else {
                    if let Some(target) = status.invalidation(parent.projection_target_data()) {
                        source.notify_received(app, state, Some(target)).await;
                    }
                    continue;
                };
                let queued = pending
                    .iter()
                    .filter(|work| matches!(work, DependencyWork::Resolve(..)))
                    .count();
                if missing.len() + queued <= remaining {
                    // This also keeps the original parent's reply scope held
                    // until its dependencies have returned and been checked.
                    pending.push(DependencyWork::Retry(parent.clone()));
                    pending.extend(
                        missing
                            .into_iter()
                            .rev()
                            .map(|id| DependencyWork::Resolve(parent.clone(), id)),
                    );
                }
            }
            DependencyWork::Retry(parent) => {
                let target = parent.projection_target_data();
                if let Some(target) = apply_and_archive(state, source, parent)
                    .await
                    .and_then(|status| status.invalidation(target))
                {
                    source.notify_received(app, state, Some(target)).await;
                }
            }
        }
    }
}

async fn prepare_ledger(state: &AppState, source: &Arc<Source>) -> bool {
    let local = source.member_work();
    if local.received.try_lock().is_ok_and(|slot| {
        slot.as_ref()
            .is_some_and(|ledger| ledger.is_current_cached())
    }) {
        return true;
    }
    let channel = source.channel();
    with_row(state, source, move |selected, row, local, scope| {
        let mut slot = local.received.lock().ok()?;
        // A busy fast-path lock can mean the other lane just prepared or
        // updated this ledger. Never discard its current causal evidence.
        if slot
            .as_ref()
            .is_some_and(|ledger| ledger.is_current_cached())
        {
            return Some(());
        }
        *slot = None;
        let ledger = selected.prepare_member_ledger(&row, channel, scope).ok()?;
        *slot = Some(Box::new(ledger));
        Some(())
    })
    .await
    .is_some()
}

async fn recover_dependency(
    state: &AppState,
    source: &Arc<Source>,
    child: &Arc<NativeTextJoinedReceivedOriginal>,
    action: ActionId,
) -> Option<Arc<NativeTextJoinedReceivedOriginal>> {
    // Consult the carrier only after an exact miss. The same trusted child
    // stays held through any local cache rotation and replay.
    if replay_local_dependency(state, source, child, action).await != Some(false) {
        return None;
    }
    let original = child.clone();
    let exchange = with_row(state, source, move |selected, _, _, scope| {
        selected
            .prepare_received_dependency_exchange(&original, action, scope, &mut OsCryptoRng)
            .ok()
    })
    .await?;
    let response = tokio::time::timeout(DEPENDENCY_TIMEOUT, exchange.receive())
        .await
        .ok()?
        .ok()?;
    with_row(state, source, move |selected, row, _, scope| {
        selected
            .open_dependency_response(&row, response, &scope)
            .ok()
            .flatten()
    })
    .await
    .map(Arc::new)
}

async fn replay_local_dependency(
    state: &AppState,
    source: &Arc<Source>,
    child: &Arc<NativeTextJoinedReceivedOriginal>,
    action: ActionId,
) -> Option<bool> {
    for may_rotate in [true, false] {
        let child = child.clone();
        let outcome = with_row(state, source, move |selected, row, local, scope| {
            let mut slot = local.received.lock().ok()?;
            if !child.is_for_original_row_cached(&row) {
                return None;
            }
            let result = selected.replay_saved_member_dependency(
                slot.as_deref_mut()?,
                action,
                &scope,
                &mut OsCryptoRng,
            );
            if result == Err(V2MemberSaveRefusal::ReceiveCapacity) && may_rotate {
                if !selected.mounted_receive_archive(&row, &scope).ok()?
                    || !child.is_for_original_row_cached(&row)
                    || scope.is_cancelled()
                {
                    return None;
                }
                *slot = None;
            }
            Some(result)
        })
        .await?;
        if outcome == Err(V2MemberSaveRefusal::ReceiveCapacity) && may_rotate {
            if !prepare_ledger(state, source).await {
                return None;
            }
            continue;
        }
        return outcome.ok().map(|original| original.is_some());
    }
    None
}

enum JoinedApply {
    Ordinary(V2OrdinaryReceiveStatus),
    ArchiveUnconfirmed,
    // A terminal ledger refusal is not a reason to prioritize this peer.
    Rejected,
    RetryAfterRollover,
}

impl JoinedApply {
    /// Stale or cancelled can mean only the ledger or carrier retired.
    /// The hint checks the mounted row separately and never reuses a grant.
    /// Malformed actions still map to Failed, even after frame open.
    fn staged(status: Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal>) -> Option<Self> {
        use V2MemberSaveRefusal as Refusal;
        match status {
            Ok(status) => Some(Self::Ordinary(status)),
            Err(
                Refusal::Busy
                | Refusal::ReceiveCapacity
                | Refusal::Unavailable
                | Refusal::Pressure
                | Refusal::Stale
                | Refusal::Cancelled,
            ) => None,
            Err(_) => Some(Self::Rejected),
        }
    }

    fn invalidation(self, target: ActionId) -> Option<ActionId> {
        // Both outcomes invalidate old text. ArchiveUnconfirmed leaves the
        // exact reservation in place so targeted reads cannot publish it.
        matches!(
            self,
            Self::Ordinary(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
                | Self::ArchiveUnconfirmed
        )
        .then_some(target)
    }
}

async fn apply_and_archive(
    state: &AppState,
    source: &Arc<Source>,
    original: Arc<NativeTextJoinedReceivedOriginal>,
) -> Option<JoinedApply> {
    let status = apply_to_current_ledger(state, source, original.clone(), true).await?;
    retry_after_rollover(state, source, &original, status).await
}

async fn retry_after_rollover(
    state: &AppState,
    source: &Arc<Source>,
    original: &Arc<NativeTextJoinedReceivedOriginal>,
    status: JoinedApply,
) -> Option<JoinedApply> {
    if !matches!(status, JoinedApply::RetryAfterRollover) {
        return Some(status);
    }
    if !prepare_ledger(state, source).await {
        return None;
    }
    apply_to_current_ledger(state, source, original.clone(), false).await
}

async fn apply_to_current_ledger(
    state: &AppState,
    source: &Arc<Source>,
    original: Arc<NativeTextJoinedReceivedOriginal>,
    may_rotate: bool,
) -> Option<JoinedApply> {
    with_row(state, source, move |selected, row, local, scope| {
        let mut slot = local.received.lock().ok()?;
        apply_original(
            &selected, &row, &mut slot, &original, local, &scope, may_rotate,
        )
    })
    .await
}

fn apply_original(
    selected: &NativeTextJoinedSelectionPreparation<OsCryptoRng>,
    row: &NativeTextJoinedRowSelection,
    slot: &mut Option<Box<NativeTextJoinedMemberLedger>>,
    original: &NativeTextJoinedReceivedOriginal,
    local: &server_table::NativeMemberWork,
    scope: &RequestCancellation,
    may_rotate: bool,
) -> Option<JoinedApply> {
    // The other lane may have begun an archive-backed rotation after
    // prepare_ledger. Keep the paid child through one checked reprepare.
    let Some(ledger) = slot.as_deref_mut() else {
        return may_rotate.then_some(JoinedApply::RetryAfterRollover);
    };
    let action = original.action_id_data();
    let target = original.projection_target_data();
    let newly_reserved = local.reserve_archive_change(action, target)?;
    let status =
        selected.stage_received_member_with_history(ledger, original, scope, &mut OsCryptoRng);
    #[cfg(test)]
    let action_hex = hex::encode(action.as_bytes());
    #[cfg(test)]
    eprintln!("chat live receiver row {local:p} staged {action_hex}: {status:?}");
    if status != Ok(V2OrdinaryReceiveStatus::Retained(ActionState::Valid)) {
        if newly_reserved {
            local.settle_archive_change(action, target);
        }
        // An Add can invalidate the ledger after prepare_ledger, even when
        // this frame belongs to the new epoch. Reprepare once under a fresh
        // capture. Never discard a current ledger for an expired carrier.
        if may_rotate
            && matches!(
                status,
                Err(V2MemberSaveRefusal::Stale | V2MemberSaveRefusal::Cancelled)
            )
            && !ledger.is_current_cached()
            && original.is_for_original_row_cached(row)
            && !scope.is_cancelled()
        {
            return Some(JoinedApply::RetryAfterRollover);
        }
        if status == Err(V2MemberSaveRefusal::ReceiveCapacity)
            && may_rotate
            && selected.mounted_receive_archive(row, scope).ok()?
            && original.is_for_original_row_cached(row)
            && !scope.is_cancelled()
        {
            *slot = None;
            return Some(JoinedApply::RetryAfterRollover);
        }
        return JoinedApply::staged(status);
    }
    let archived = selected.archive_received_member(ledger, original, scope, &mut OsCryptoRng);
    #[cfg(test)]
    let selected_at = SystemClock.monotonic_ms();
    #[cfg(test)]
    if archived.as_ref().is_ok_and(Option::is_some) {
        local.record_archive_selection(action, selected_at);
    }
    #[cfg(test)]
    eprintln!(
        "chat live receiver row {local:p} archive result for {action_hex} at {selected_at} ms: {:?}",
        archived.as_ref().map(Option::is_some)
    );
    match archived {
        Ok(None) => {
            // Only a layout with no archive can publish from its live ledger.
            local.settle_archive_change(action, target);
            selected
                .project_received_member(ledger, original, scope)
                .ok()
                .map(JoinedApply::Ordinary)
        }
        Ok(Some(_)) => {
            local.settle_archive_change(action, target);
            status.ok().map(JoinedApply::Ordinary)
        }
        Err(_) => Some(JoinedApply::ArchiveUnconfirmed),
    }
}

async fn with_row<T: Send + 'static>(
    state: &AppState,
    source: &Arc<Source>,
    perform: impl FnOnce(
            NativeTextJoinedSelectionPreparation<OsCryptoRng>,
            NativeTextJoinedRowSelection,
            &server_table::NativeMemberWork,
            RequestCancellation,
        ) -> Option<T>
        + Send
        + 'static,
) -> Option<T> {
    let local = source.member_work().clone();
    let scope = source.negative();
    let guard = local.foreground(scope.clone()).await?;
    let (original, selected) = source.capture_joined(state).await?;
    let source = source.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _payment = source;
        let local = local;
        let _guard = guard;
        perform(original, selected, &local, scope)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod live_alert_tests {
    use super::*;

    #[tokio::test]
    async fn stalled_dependency_allows_ingress_and_retires_with_its_bounded_queue() {
        let started = tokio::sync::Notify::new();
        let child = Arc::new(());
        let first = child.clone();
        let queued = child.clone();
        let ready = &started;
        drive_attachment(
            |send| async move {
                send.try_send(Box::new(first)).unwrap();
                ready.notified().await;
                for _ in 0..QUEUED_CHILDREN {
                    send.try_send(Box::new(queued.clone())).unwrap();
                }
                assert!(send.try_reserve().is_err());
                // Independent intake can finish while the first exchange
                // is still pending and all waiting slots are occupied.
                assert_eq!(Arc::strong_count(&queued), QUEUED_CHILDREN + 3);
            },
            |held| async move {
                ready.notify_one();
                std::future::pending::<()>().await;
                drop(held);
            },
        )
        .await;
        assert_eq!(Arc::strong_count(&child), 1);
    }

    #[test]
    fn local_pressure_and_retired_carriers_preserve_only_the_history_hint() {
        use V2MemberSaveRefusal as Refusal;
        for refusal in [
            Refusal::Busy,
            Refusal::ReceiveCapacity,
            Refusal::Unavailable,
            Refusal::Pressure,
            Refusal::Stale,
            Refusal::Cancelled,
        ] {
            assert!(JoinedApply::staged(Err(refusal)).is_none());
        }
        for refusal in [Refusal::Failed, Refusal::Conflict] {
            assert!(matches!(
                JoinedApply::staged(Err(refusal)),
                Some(JoinedApply::Rejected)
            ));
        }
    }

    #[tokio::test]
    async fn eof_hands_active_and_queued_children_to_history_once() {
        let lost = std::sync::Mutex::new(Vec::new());
        let child = |peer: usize| RecoveryHint {
            pending: Some((&lost, peer)),
            handoff: |(lost, peer)| lost.lock().unwrap().push(peer),
        };
        child(0).settle();
        let started = tokio::sync::Notify::new();
        let ready = &started;
        drive_attachment(
            |send| async move {
                assert!(send.try_send(Box::new(child(1))).is_ok());
                ready.notified().await;
                for peer in 2..=3 {
                    assert!(send.try_send(Box::new(child(peer))).is_ok());
                }
                drop(child(4)); // admission or rollover refused
            },
            |held| async move {
                ready.notify_one();
                std::future::pending::<()>().await;
                drop(held);
            },
        )
        .await;
        let mut peers = lost.into_inner().unwrap();
        peers.sort_unstable();
        assert_eq!(peers, [1, 2, 3, 4]);
    }

    #[test]
    fn only_a_selected_live_create_can_request_a_sound() {
        let create = ActionId::from_bytes([1; 32]);
        let mutation = ActionId::from_bytes([2; 32]);
        assert!(live_create_notice(create, create, true));
        assert!(!live_create_notice(mutation, create, true));
        assert!(!live_create_notice(create, create, false));
    }
}
