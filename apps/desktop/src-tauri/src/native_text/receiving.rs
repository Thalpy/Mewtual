//! One bounded receiver on the installed joined row, with guarded live
//! projection and archive selection under the same local permit.
use super::{
    connected::{JoinedCaptureRefusal, Source},
    sending::{CONTENTION_PAUSE, CONTENTION_PAUSE_LONGEST},
    workspace_peer::ExchangeMiss,
    *,
};
use catcoms_app::store::{
    NativeTextFounderDependencyExchange, NativeTextFounderFrameOutcome,
    NativeTextFounderMemberReceiver, NativeTextFounderReceived, NativeTextJoinedMemberLedger,
    NativeTextJoinedMemberReceiver, NativeTextJoinedReceivedOriginal, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberPreparation, NativeUiInvocationMetadata,
    V2MemberSaveRefusal,
};
use catcoms_net::{
    NativeChatIngressAttachRefusal as AttachFounder, NativeChatMemberFrame,
    NativeChatMemberGossipEvent,
};
use catcoms_replication::chat::{ActionId, ActionState, V2OrdinaryReceiveStatus};
use catcoms_rt::{RequestCancellation, TransportError};
use std::time::Duration;

mod founder_archive;

const REOPEN_DELAY: Duration = Duration::from_secs(1);
const DEPENDENCY_TIMEOUT: Duration = Duration::from_secs(2);
const DEPENDENCIES_PER_FRAME: usize = 4;
// In addition to the single in-flight recovery. Each authenticated child
// keeps App's original buffer charge, carrier observation and row selection.
const QUEUED_CHILDREN: usize = 2;
// Founder and joined receivers wait out the same short local contention. The
// inbox behind a waiting frame holds only a few more, so both waits stay
// bounded and a frame that outlasts them falls back to history recovery.
// Every try takes the row turn and opens the frame again, so the pause between
// two tries doubles. One round of captures pauses for 175 ms in all.
const ROW_CAPTURE_ATTEMPTS: usize = 4;
const FRAME_RETRY_MS: u64 = 2_000;
const FOUNDER_ARCHIVE_RECONCILE_MS: u64 = 1_000;
// One ordinary rescan interval. Each answer adds at most one early sweep per
// contact, and a contact's own back-off continues, so a lasting stream of
// unnamed losses never asks for more than one extra sweep per interval.
const UNNAMED_LOSS_INTERVAL_MS: u64 = 30_000;

/// Lost gossip that names no usable publisher.
///
/// The publisher in a loss hint is only a gossip signing key. Anyone who can
/// publish on the topic can sign with many fresh keys and fill the bounded
/// queues, so a real member's loss can arrive without a name. The answer is an
/// earlier ordinary sweep of every approved contact. It is limited to one per
/// interval, because the same flood could otherwise ask for sweeps without end.
#[derive(Default)]
pub(super) struct UnnamedLoss {
    pending: bool,
    next: u64,
}

impl UnnamedLoss {
    pub(super) fn note(&mut self) {
        self.pending = true;
    }

    /// Whether the ordinary sweeps should come forward now. A loss noted too
    /// soon after the last answer stays pending and is answered later.
    pub(super) fn take_due(&mut self, now: u64) -> bool {
        if !self.pending || now < self.next {
            return false;
        }
        self.pending = false;
        self.next = now.saturating_add(UNNAMED_LOSS_INTERVAL_MS);
        true
    }
}

type FounderPreparation = NativeTextMemberPreparation<catcoms_net::MeshService, OsCryptoRng>;
type FounderReceiver = NativeTextFounderMemberReceiver<OsCryptoRng>;
type FounderReceiveResult = Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal>;

/// One round of tries at the founder's row, as `capture_while_busy` describes.
/// `None` means the row retired. `Busy` leaves the caller to wait longer.
pub(super) async fn capture_founder_frame(
    state: &AppState,
    source: &Source,
) -> Option<Result<(tokio::sync::OwnedMutexGuard<()>, FounderPreparation), V2MemberSaveRefusal>> {
    capture_while_busy(
        &SystemClock,
        source.member_work(),
        source.negative(),
        move || async move {
            source
                .try_capture_founder(state)
                .await
                .map_err(|refusal| match refusal {
                    AttachFounder::Contended => JoinedCaptureRefusal::Busy,
                    _ => JoinedCaptureRefusal::Stale,
                })
        },
    )
    .await
}

/// Local contention or a retired carrier says nothing about the sender, so a
/// frame lost to it may still be valid. `Failed` covers every signature and
/// membership failure and `Conflict` is final. Neither may nominate a peer.
fn was_refused_locally(refusal: &V2MemberSaveRefusal) -> bool {
    use V2MemberSaveRefusal as Refusal;
    matches!(
        refusal,
        Refusal::Busy
            | Refusal::ReceiveCapacity
            | Refusal::Unavailable
            | Refusal::Pressure
            | Refusal::Stale
            | Refusal::Cancelled
    )
}

/// What one founder frame leaves for its receiver loop to do.
enum FounderFrame {
    /// The projection target to refresh, and whether it is a new live message.
    Changed(ActionId, bool),
    /// Verified, but the archive did not select it. The target still needs a
    /// refresh, and the message itself still needs an archive sweep.
    Unsaved(ActionId, Option<catcoms_rt::PeerId>),
    /// Verified, but the archive has no room for it. No saved text changed,
    /// and a sweep could not save it either.
    Full,
    /// The frame may have carried a message this founder still lacks. The
    /// publisher only reorders separately authorized archive sweeps.
    Lost(Option<catcoms_rt::PeerId>),
    Rejected,
}

impl FounderFrame {
    fn received(
        receipt: &NativeTextFounderReceived,
        publisher: Option<catcoms_rt::PeerId>,
    ) -> Self {
        let target = receipt.projection_target;
        if receipt.archive_full {
            return Self::Full;
        }
        // `None` means a vault with no archive, which reads its live ledger.
        if receipt.archived == Some(false) {
            return Self::Unsaved(target, publisher);
        }
        Self::Changed(target, live_create_notice(receipt.action, target, true))
    }

    /// App reports `Unresolved` only after it opened the signed envelope, so
    /// it cannot hide an authentication failure.
    fn unfinished(outcome: &FounderReceiveResult, publisher: Option<catcoms_rt::PeerId>) -> Self {
        match outcome {
            Err(refusal) if !was_refused_locally(refusal) => Self::Rejected,
            _ => Self::Lost(publisher),
        }
    }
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
            let owed = archive_recovery.unsaved();
            if let Some(target) =
                reconcile_founder_archive_change(&state, source, &mut archive_cursor, owed).await
            {
                source.notify_received(app, &state, Some(target)).await;
            }
            // The open conversation reads the full-archive notice with its
            // index. Tell it once, since no saved message will refresh it.
            if source.member_work().take_archive_full_notice() {
                source.notify_received(app, &state, None).await;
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
                if let Some((original, outcome)) =
                    receive_founder_frame(app, &state, source, original, frame).await
                {
                    receiver = Some(original);
                    match outcome {
                        FounderFrame::Changed(action, live_create) => {
                            source
                                .notify_chat_change(app, &state, Some(action), live_create)
                                .await;
                        }
                        FounderFrame::Unsaved(action, publisher) => {
                            note_founder_loss(
                                &mut archive_recovery,
                                source.member_work(),
                                publisher,
                                SystemClock.monotonic_ms(),
                            );
                            source
                                .notify_chat_change(app, &state, Some(action), false)
                                .await;
                        }
                        // Without this the message waits for the holder's
                        // next quiet sweep, which can be a minute away.
                        FounderFrame::Lost(publisher) => note_founder_loss(
                            &mut archive_recovery,
                            source.member_work(),
                            publisher,
                            SystemClock.monotonic_ms(),
                        ),
                        FounderFrame::Full | FounderFrame::Rejected => {}
                    }
                }
            }
            Some(NativeChatMemberGossipEvent::RecoveryNeeded(publisher)) => {
                note_founder_loss(
                    &mut archive_recovery,
                    source.member_work(),
                    publisher,
                    SystemClock.monotonic_ms(),
                );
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

/// A lost message makes its holder's next sweep start sooner. While the
/// archive is full that sweep could save nothing, so every new message would
/// only restart another empty round. The sweep after the pause still finds it.
fn note_founder_loss(
    recovery: &mut founder_archive::Recovery,
    local: &server_table::NativeMemberWork,
    publisher: Option<catcoms_rt::PeerId>,
    now: u64,
) {
    if local.archive_full_wait(now).is_none() {
        recovery.note_loss(publisher, now);
    }
}

/// The next archive change to check, taken in turn. A message that the archive
/// walk still holds is passed over. Checking it between two tries would find it
/// absent and tell the window about it once for every try.
fn next_unsettled(
    pending: &[Option<server_table::ArchiveChange>],
    cursor: usize,
    owed: Option<ActionId>,
) -> Option<usize> {
    (0..pending.len())
        .map(|offset| (cursor + offset) % pending.len())
        .find(|index| pending[*index].is_some_and(|change| Some(change.action) != owed))
}

async fn reconcile_founder_archive_change(
    state: &AppState,
    source: &Source,
    cursor: &mut usize,
    owed: Option<ActionId>,
) -> Option<ActionId> {
    let local = source.member_work().clone();
    let pending = local.pending_archive_changes();
    let index = next_unsettled(&pending, *cursor, owed)?;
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

/// Run one receive step on the founder's row with its original input. `None`
/// means the row's scope ended, or the step itself panicked.
pub(super) async fn run_founder_receive<O: Send + 'static, I: Send + 'static>(
    state: &AppState,
    source: &Source,
    receiver: O,
    input: I,
    run: impl Fn(FounderPreparation, &O, &I, &server_table::NativeMemberWork) -> FounderReceiveResult
        + Copy
        + Send
        + 'static,
) -> Option<(O, I, FounderReceiveResult)> {
    let held = (receiver, input);
    let attempt = move |held: (O, I)| attempt_founder_receive(state, source, held, run);
    let ((receiver, input), result) =
        retry_founder_receive(&SystemClock, source.negative(), held, attempt).await?;
    #[cfg(test)]
    if let Err(ref refusal) = result {
        eprintln!("native founder receive stopped: {refusal:?}");
    }
    Some((receiver, input, result))
}

/// Repeat one founder frame or response until the frame's one deadline, while
/// only a busy row, store or archive refuses it. `held` is the original input,
/// so it keeps its carrier scope and nothing is fetched twice. Only the last
/// result leaves this loop, so the caller reports one frame once.
async fn retry_founder_receive<T, F: Future<Output = Option<(T, FounderReceiveResult)>>>(
    clock: &impl Clock,
    mut scope: RequestCancellation,
    mut held: T,
    mut attempt: impl FnMut(T) -> F,
) -> Option<(T, FounderReceiveResult)> {
    use NativeTextFounderFrameOutcome::{Retained, Unresolved};
    let deadline = clock.monotonic_ms().saturating_add(FRAME_RETRY_MS);
    let mut rotated = false;
    let mut unsaved = None;
    let mut pause = CONTENTION_PAUSE;
    loop {
        let (returned, result) = attempt(held).await?;
        held = returned;
        // App retires only a mounted cache at exact import capacity. The
        // original frame or response and its carrier stay with this task.
        if matches!(result, Err(V2MemberSaveRefusal::ReceiveCapacity))
            && !rotated
            && !scope.is_cancelled()
        {
            rotated = true;
            continue;
        }
        let result = match result {
            // Verified, but another user of the archive kept it from being
            // written. A sweep finds this message again only while somebody
            // who has it is connected and approved this device, and that can
            // take minutes. A short local wait is much cheaper.
            Ok(Retained(receipt)) if receipt.archive_busy => {
                unsaved = Some(receipt);
                Err(V2MemberSaveRefusal::Busy)
            }
            result => result,
        };
        let left = time_left(clock, deadline);
        if !matches!(result, Err(V2MemberSaveRefusal::Busy)) || left.is_zero() {
            let result = match (result, unsaved) {
                // An earlier try did verify this message. Its target still
                // needs a refresh, and its publisher a recovery hint.
                (Err(_) | Ok(Unresolved), Some(receipt)) => Ok(Retained(receipt)),
                (result, _) => result,
            };
            return Some((held, result));
        }
        // The local permit and the refused physical preparation have both
        // returned.
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = clock.sleep(pause.min(left)) => {},
        }
        pause = (pause * 2).min(CONTENTION_PAUSE_LONGEST);
    }
}

/// What remains of a frame's wait. The last pause ends with it, so a longer
/// pause neither loses the final try nor makes it late.
fn time_left(clock: &impl Clock, deadline: u64) -> Duration {
    Duration::from_millis(deadline.saturating_sub(clock.monotonic_ms()))
}

/// Wait for a request's turn on its outbound slot. Running out of time means
/// that this device was busy. No peer has been asked.
async fn wait_for_slot(
    clock: &impl Clock,
    limit: Duration,
    admission: impl Future<Output = Result<(), TransportError>>,
) -> Result<(), ExchangeMiss> {
    tokio::select! {
        biased;
        admitted = admission => admitted.map_err(ExchangeMiss::from),
        _ = clock.sleep(limit) => Err(ExchangeMiss::LocallyBusy),
    }
}

/// One try. A row that stayed busy or has retired returns the input unused.
async fn attempt_founder_receive<O: Send + 'static, I: Send + 'static>(
    state: &AppState,
    source: &Source,
    (receiver, input): (O, I),
    run: impl Fn(FounderPreparation, &O, &I, &server_table::NativeMemberWork) -> FounderReceiveResult
        + Send
        + 'static,
) -> Option<((O, I), FounderReceiveResult)> {
    let captured = capture_founder_frame(state, source)
        .await
        .unwrap_or(Err(V2MemberSaveRefusal::Stale));
    let (permit, preparation) = match captured {
        Ok(captured) => captured,
        Err(refusal) => return Some(((receiver, input), Err(refusal))),
    };
    let local = source.member_work().clone();
    let (held, result) = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let result = run(preparation, &receiver, &input, &local);
        if let Ok(NativeTextFounderFrameOutcome::Retained(receipt)) = &result {
            note_founder_archive_change(&local, receipt);
        }
        ((receiver, input), result)
    })
    .await
    .ok()?;
    #[cfg(test)]
    if matches!(result, Err(V2MemberSaveRefusal::Busy)) {
        state.native_text.founder_receive_busy.notify_one();
    }
    Some((held, result))
}

async fn receive_founder_frame<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    mut receiver: FounderReceiver,
    mut frame: NativeChatMemberFrame,
) -> Option<(FounderReceiver, FounderFrame)> {
    // Read this before any wait. A carrier that retires while the frame is
    // held hides its publisher as well as its bytes.
    let publisher = frame.current_data().map(|(_, publisher, _)| publisher);
    // A parent fetched for a full archive could not be saved, and neither
    // could this message without it.
    let archive_full = source
        .member_work()
        .archive_full_wait(SystemClock.monotonic_ms())
        .is_some();
    let mut remaining = if archive_full {
        0
    } else {
        DEPENDENCIES_PER_FRAME
    };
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
                return Some((receiver, FounderFrame::received(&receipt, publisher)));
            }
            Ok(NativeTextFounderFrameOutcome::NeedsDependency(exchange)) => exchange,
            unfinished => {
                return Some((receiver, FounderFrame::unfinished(&unfinished, publisher)));
            }
        };
        let (original, recovered) =
            recover_founder_chain(app, state, source, receiver, exchange, &mut remaining).await?;
        receiver = original;
        if !recovered {
            // The frame itself was authenticated before App asked for its
            // parent. A sweep can still find both originals together.
            return Some((receiver, FounderFrame::Lost(publisher)));
        }
    }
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
            // Do not wait in line for a taken slot here. This loop is the only
            // reader of the inbox, and the usual owner of the slot is its own
            // earlier request to a silent peer, which can keep it for eight more
            // seconds. Every later frame, whoever sent it, would wait as well. A
            // refusal leaves a hint at once, and the archive lane takes it up.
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
            // No saved text changed, so there is nothing to refresh.
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) if receipt.archive_full => {}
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
    if receipt.archive_full {
        local.refuse_full_archive_change(
            receipt.action,
            receipt.projection_target,
            SystemClock.monotonic_ms(),
        );
        return;
    }
    #[cfg(test)]
    if receipt.archived == Some(true) {
        local.record_archive_selection(receipt.action, SystemClock.monotonic_ms());
    }
    if receipt.archived != Some(false) {
        // Any member can send an old post again, so one that was already saved
        // must not end a full-archive pause.
        local.settle_saved_archive_change(
            receipt.action,
            receipt.projection_target,
            receipt.archive_new_record,
        );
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
        let attachment = Box::pin(run_attachment(app, &state, source, &mut ingress));
        let lost = || source.note_unnamed_history_loss();
        if !follow_attachment(scope.clone(), attachment, lost).await {
            break;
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

/// Wait for one attachment to end. `false` means that its row retired, so there
/// is nothing left to recover for.
///
/// A subscription that is replaced while its row lives on takes its queued
/// frames and hints with it, and the queue no longer says whose they were. That
/// counts as one unnamed loss. It cannot tell an empty queue from a full one,
/// so a quiet replacement is noted as well. The answer stays cheap: at most one
/// earlier sweep of each contact per `UNNAMED_LOSS_INTERVAL_MS`.
async fn follow_attachment(
    mut scope: RequestCancellation,
    attachment: impl Future<Output = ()>,
    lost: impl FnOnce(),
) -> bool {
    tokio::select! {
        biased;
        _ = scope.cancelled() => false,
        _ = attachment => {
            lost();
            true
        }
    }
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
                    match publisher {
                        Some(peer) => source.note_history_loss(peer),
                        None => source.note_unnamed_history_loss(),
                    }
                    continue;
                }
            };
            let Some((_, publisher, _)) = frame.current_data() else {
                // The carrier retired while this frame was queued. That hides
                // the publisher too, but the message may still be missing.
                source.note_unnamed_history_loss();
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
                // Otherwise dropping the child hands its publisher to history.
                if status.is_settled() {
                    child.hint.settle();
                }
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
                if status.is_settled() {
                    hint.settle();
                }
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
    // Every try reopens this one original. Its carrier and place in the
    // inbox stay with this task until the frame is admitted or given up.
    let frame = Arc::new(frame);
    let admission = with_row_while_busy(state, source, move |selected, row, local, scope| {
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
        let mut child = WaitingChild {
            original: Arc::new(original),
            hint: RecoveryHint {
                pending: Some((recovery.clone(), publisher)),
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
        match status.transpose() {
            Ok(status) => Some(Ok((child, status))),
            Err(refusal) => {
                // The next try opens this frame again and makes its own hint.
                // If no try succeeds, the check below names the publisher once.
                child.hint.settle();
                Some(Err(refusal))
            }
        }
    })
    .await;
    if refused_open_may_be_lost(&admission) {
        // This only reorders independently authorized history work.
        source.note_history_loss(publisher);
        return None;
    }
    let (child, status) = admission?.ok()?;
    let status = finish_apply(state, source, &child.original, status?).await?;
    Some((child, status))
}

/// Whether a frame that was not admitted may still have been valid. `None` means
/// that the row could not run the open at all. An authentication failure must
/// never nominate a publisher or allocate a queue entry.
fn refused_open_may_be_lost<T>(admission: &Option<Result<T, V2MemberSaveRefusal>>) -> bool {
    match admission {
        None => true,
        Some(Err(refusal)) => was_refused_locally(refusal),
        Some(Ok(_)) => false,
    }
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
    let prepared = with_row_while_busy(state, source, move |selected, row, local, scope| {
        let mut slot = local.received.lock().ok()?;
        // A busy fast-path lock can mean the other lane just prepared or
        // updated this ledger. Never discard its current causal evidence.
        if slot
            .as_ref()
            .is_some_and(|ledger| ledger.is_current_cached())
        {
            return Some(Ok(()));
        }
        *slot = None;
        Some(
            selected
                .prepare_member_ledger(&row, channel, scope)
                .map(|ledger| *slot = Some(Box::new(ledger))),
        )
    })
    .await;
    matches!(prepared, Some(Ok(())))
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
    // Neither this parent nor its child could be saved now. The child's
    // publisher stays hinted for the first sweep after the pause.
    if source
        .member_work()
        .archive_full_wait(SystemClock.monotonic_ms())
        .is_some()
    {
        return None;
    }
    // Each local step waits out short contention. A try only prepares, so
    // the one request goes out after a try has succeeded.
    let original = child.clone();
    let mut exchange = with_row_while_busy(state, source, move |selected, _, _, scope| {
        Some(selected.prepare_received_dependency_exchange(
            &original,
            action,
            scope,
            &mut OsCryptoRng,
        ))
    })
    .await?
    .ok()?;
    // The history worker uses the same slot for its exact requests. Wait for
    // our turn first, so that its slow holder costs no time of this request.
    wait_for_slot(&SystemClock, DEPENDENCY_TIMEOUT, exchange.admit())
        .await
        .ok()?;
    let response = tokio::time::timeout(DEPENDENCY_TIMEOUT, exchange.receive())
        .await
        .ok()?
        .ok()?;
    // Keep the fetched reply across tries, so a busy moment does not cost a
    // second request. Each try checks the reply and its lifetime again.
    let response = Arc::new(response);
    with_row_while_busy(state, source, move |selected, row, _, scope| {
        Some(selected.open_exact_dependency_reply(&row, &response, &scope))
    })
    .await?
    .ok()
    .flatten()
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
        let outcome = with_row_while_busy(state, source, move |selected, row, local, scope| {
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
                let mounted = selected.mounted_receive_archive(&row, &scope);
                let current = child.is_for_original_row_cached(&row) && !scope.is_cancelled();
                match FullLedger::decide(mounted, current) {
                    FullLedger::Replace => *slot = None,
                    FullLedger::TryAgain => return Some(Err(V2MemberSaveRefusal::Busy)),
                    FullLedger::Keep => return None,
                }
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

/// What to do with a receive ledger that has no room for one more message.
#[derive(Debug, PartialEq, Eq)]
enum FullLedger {
    /// The archive holds what this ledger knows, so a fresh one may replace it.
    Replace,
    /// The archive is busy. Keep the ledger and try the same original again.
    TryAgain,
    /// This ledger cannot be replaced now: nothing else could rebuild it, its
    /// archive cannot be checked, or the original has retired. The message is
    /// left to a later history read.
    Keep,
}

impl FullLedger {
    /// `mounted` says whether a selected archive backs this row, and `current`
    /// whether the original that needs the room still belongs to it.
    fn decide(mounted: Result<bool, V2MemberSaveRefusal>, current: bool) -> Self {
        match mounted {
            Ok(true) if current => Self::Replace,
            Err(V2MemberSaveRefusal::Busy) => Self::TryAgain,
            Ok(_) | Err(_) => Self::Keep,
        }
    }
}

#[cfg(test)]
#[test]
fn a_full_ledger_is_replaced_only_when_its_archive_can_rebuild_it() {
    use V2MemberSaveRefusal as Refusal;
    for current in [true, false] {
        assert_eq!(FullLedger::decide(Ok(false), current), FullLedger::Keep);
        assert_eq!(
            FullLedger::decide(Err(Refusal::Busy), current),
            FullLedger::TryAgain
        );
        for lasting in [Refusal::Unavailable, Refusal::Stale, Refusal::Failed] {
            assert_eq!(FullLedger::decide(Err(lasting), current), FullLedger::Keep);
        }
    }
    assert_eq!(FullLedger::decide(Ok(true), true), FullLedger::Replace);
    assert_eq!(FullLedger::decide(Ok(true), false), FullLedger::Keep);
}

#[derive(Debug, PartialEq, Eq)]
enum JoinedApply {
    Ordinary(V2OrdinaryReceiveStatus),
    // Verified in memory, but another reader held the archive for a moment
    // and nothing was written. `finish_apply` tries the same original again.
    ArchiveBusy,
    // Verified in memory, but the archive has reached its limit. It holds no
    // copy and nothing was written, so no saved text changed.
    ArchiveFull,
    // Verified in memory with no proof that the archive selected it.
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
        match status {
            Ok(status) => Some(Self::Ordinary(status)),
            Err(refusal) if was_refused_locally(&refusal) => None,
            Err(_) => Some(Self::Rejected),
        }
    }

    /// Hand a busy staging back to the retry helper, which tries the same
    /// original again for a short, bounded time. Every other answer is final.
    fn staging(
        status: Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal>,
    ) -> Option<Result<Self, V2MemberSaveRefusal>> {
        match status {
            Err(V2MemberSaveRefusal::Busy) => Some(Err(V2MemberSaveRefusal::Busy)),
            status => Self::staged(status).map(Ok),
        }
    }

    fn archived(refusal: &V2MemberSaveRefusal) -> Self {
        match refusal {
            V2MemberSaveRefusal::Busy => Self::ArchiveBusy,
            V2MemberSaveRefusal::Pressure => Self::ArchiveFull,
            _ => Self::ArchiveUnconfirmed,
        }
    }

    /// Whether this frame needs no more recovery. An unsaved message exists
    /// only in the live ledger, which the archive-backed view never reads.
    /// Its publisher must stay hinted or the message waits, unseen and
    /// unreported, for whichever ordinary sweep happens to reach it.
    fn is_settled(&self) -> bool {
        match self {
            Self::Ordinary(status) => {
                !matches!(status, V2OrdinaryReceiveStatus::WaitingForDependencies(_))
            }
            // A sweep of the publisher would meet the same limit.
            Self::Rejected | Self::ArchiveFull => true,
            Self::ArchiveBusy | Self::ArchiveUnconfirmed | Self::RetryAfterRollover => false,
        }
    }

    fn invalidation(self, target: ActionId) -> Option<ActionId> {
        // Each outcome invalidates old text. An unfinished archive write leaves
        // the exact reservation in place so targeted reads cannot publish it.
        matches!(
            self,
            Self::Ordinary(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
                | Self::ArchiveBusy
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
    finish_apply(state, source, &original, status).await
}

/// Give the same original its one fresh ledger, or a bounded wait for an
/// occupied archive. Applying it again is safe: the ledger accepts an action
/// it already holds only when the original is identical.
async fn finish_apply(
    state: &AppState,
    source: &Arc<Source>,
    original: &Arc<NativeTextJoinedReceivedOriginal>,
    mut status: JoinedApply,
) -> Option<JoinedApply> {
    if matches!(status, JoinedApply::RetryAfterRollover) {
        if !prepare_ledger(state, source).await {
            return None;
        }
        status = apply_to_current_ledger(state, source, original.clone(), false).await?;
    }
    wait_out_busy_archive(&SystemClock, source.negative(), status, || {
        apply_to_current_ledger(state, source, original.clone(), false)
    })
    .await
}

/// Another reader holds the archive for milliseconds at a time. Waiting it out
/// here costs far less than leaving a verified message to a history sweep.
/// Each try also waits out a busy row with a limit of its own. So on a row that
/// stays busy the whole wait can last about twice `FRAME_RETRY_MS`.
async fn wait_out_busy_archive<F: Future<Output = Option<JoinedApply>>>(
    clock: &impl Clock,
    scope: RequestCancellation,
    status: JoinedApply,
    mut apply: impl FnMut() -> F,
) -> Option<JoinedApply> {
    if status != JoinedApply::ArchiveBusy {
        return Some(status);
    }
    let retried = retry_while_busy(clock, scope, || {
        let applied = apply();
        async move {
            Some(match applied.await? {
                JoinedApply::ArchiveBusy => Err(V2MemberSaveRefusal::Busy),
                status => Ok(status),
            })
        }
    })
    .await;
    // The action is already in the live ledger, so old text for its target
    // must still be invalidated even when no later attempt could finish.
    Some(match retried {
        Some(Ok(status)) => status,
        _ => JoinedApply::ArchiveUnconfirmed,
    })
}

async fn apply_to_current_ledger(
    state: &AppState,
    source: &Arc<Source>,
    original: Arc<NativeTextJoinedReceivedOriginal>,
    may_rotate: bool,
) -> Option<JoinedApply> {
    // A busy capture and a busy staging are retried here. An archive that is
    // occupied after staging has its own status, which `finish_apply` waits out.
    with_row_while_busy(state, source, move |selected, row, local, scope| {
        let mut slot = local.received.lock().ok()?;
        apply_original(
            &selected, &row, &mut slot, &original, local, &scope, may_rotate,
        )
    })
    .await?
    .ok()
}

fn apply_original(
    selected: &NativeTextJoinedSelectionPreparation<OsCryptoRng>,
    row: &NativeTextJoinedRowSelection,
    slot: &mut Option<Box<NativeTextJoinedMemberLedger>>,
    original: &NativeTextJoinedReceivedOriginal,
    local: &server_table::NativeMemberWork,
    scope: &RequestCancellation,
    may_rotate: bool,
) -> Option<Result<JoinedApply, V2MemberSaveRefusal>> {
    // The other lane may have begun an archive-backed rotation after
    // prepare_ledger. Keep the paid child through one checked reprepare.
    let Some(ledger) = slot.as_deref_mut() else {
        return may_rotate.then_some(Ok(JoinedApply::RetryAfterRollover));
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
            return Some(Ok(JoinedApply::RetryAfterRollover));
        }
        if status == Err(V2MemberSaveRefusal::ReceiveCapacity) && may_rotate {
            let mounted = selected.mounted_receive_archive(row, scope);
            let current = original.is_for_original_row_cached(row) && !scope.is_cancelled();
            match FullLedger::decide(mounted, current) {
                FullLedger::Replace => {
                    *slot = None;
                    return Some(Ok(JoinedApply::RetryAfterRollover));
                }
                FullLedger::TryAgain => return Some(Err(V2MemberSaveRefusal::Busy)),
                FullLedger::Keep => return None,
            }
        }
        return JoinedApply::staging(status);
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
            match selected.project_received_member(ledger, original, scope) {
                Ok(status) => Some(Ok(JoinedApply::Ordinary(status))),
                // Staging the same original again is safe, so try it again.
                Err(V2MemberSaveRefusal::Busy) => Some(Err(V2MemberSaveRefusal::Busy)),
                Err(_) => None,
            }
        }
        Ok(Some(saved)) => {
            local.settle_saved_archive_change(action, target, saved.new_record);
            status.ok().map(JoinedApply::Ordinary).map(Ok)
        }
        Err(refusal) => {
            let applied = JoinedApply::archived(&refusal);
            if applied == JoinedApply::ArchiveFull {
                local.refuse_full_archive_change(action, target, SystemClock.monotonic_ms());
            }
            Some(Ok(applied))
        }
    }
}

/// Take the row and capture it, waiting out short contention with bounded
/// tries. Each one queues again, so a user's own command can go first. `None`
/// means the row retired, so another try could never succeed. Running out of
/// tries is `Busy`, which a caller with a longer wait may try again.
async fn capture_while_busy<T, F: Future<Output = Result<T, JoinedCaptureRefusal>>>(
    clock: &impl Clock,
    work: &server_table::NativeMemberWork,
    mut scope: RequestCancellation,
    mut capture: impl FnMut() -> F,
) -> Option<Result<(tokio::sync::OwnedMutexGuard<()>, T), V2MemberSaveRefusal>> {
    let mut pause = CONTENTION_PAUSE;
    for attempt in 0..ROW_CAPTURE_ATTEMPTS {
        let permit = work.foreground(scope.clone()).await?;
        match capture().await {
            Ok(captured) => return Some(Ok((permit, captured))),
            Err(JoinedCaptureRefusal::Stale) => return None,
            Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => drop(permit),
        }
        if attempt + 1 == ROW_CAPTURE_ATTEMPTS {
            break;
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = clock.sleep(pause) => {}
        }
        pause = (pause * 2).min(CONTENTION_PAUSE_LONGEST);
    }
    Some(Err(V2MemberSaveRefusal::Busy))
}

/// Repeat one row operation while only local contention refuses it. The
/// operation keeps its original input, so nothing is fetched or decoded
/// twice. `None` and every other refusal are final.
async fn retry_while_busy<T, F: Future<Output = Option<Result<T, V2MemberSaveRefusal>>>>(
    clock: &impl Clock,
    mut scope: RequestCancellation,
    mut attempt: impl FnMut() -> F,
) -> Option<Result<T, V2MemberSaveRefusal>> {
    let deadline = clock.monotonic_ms().saturating_add(FRAME_RETRY_MS);
    let mut pause = CONTENTION_PAUSE;
    loop {
        let outcome = attempt().await?;
        let left = time_left(clock, deadline);
        if !matches!(outcome, Err(V2MemberSaveRefusal::Busy)) || left.is_zero() {
            return Some(outcome);
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = clock.sleep(pause.min(left)) => {}
        }
        pause = (pause * 2).min(CONTENTION_PAUSE_LONGEST);
    }
}

async fn with_row_while_busy<T: Send + 'static>(
    state: &AppState,
    source: &Arc<Source>,
    perform: impl Fn(
            NativeTextJoinedSelectionPreparation<OsCryptoRng>,
            NativeTextJoinedRowSelection,
            &server_table::NativeMemberWork,
            RequestCancellation,
        ) -> Option<Result<T, V2MemberSaveRefusal>>
        + Clone
        + Send
        + 'static,
) -> Option<Result<T, V2MemberSaveRefusal>> {
    retry_while_busy(&SystemClock, source.negative(), move || {
        let attempt = attempt_row(state, source, perform.clone());
        // A row that stayed busy and an operation that found contention both
        // use the same wait.
        async move { Some(attempt.await?.and_then(std::convert::identity)) }
    })
    .await
}

/// Run one operation on the captured row, for callers that do not need to know
/// why it could not run.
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
    attempt_row(state, source, perform).await?.ok()
}

/// `Busy` means the row was never captured, so `perform` did not run.
async fn attempt_row<T: Send + 'static>(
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
) -> Option<Result<T, V2MemberSaveRefusal>> {
    let local = source.member_work().clone();
    let scope = source.negative();
    // Dropping a frame here costs far more than a short wait. Its message
    // would stay hidden until the next history sweep.
    let current: &Source = source;
    let captured = capture_while_busy(&SystemClock, &local, scope.clone(), move || async move {
        let (original, selected) = current.try_capture_joined(state).await?;
        // The capture can succeed while another reader holds the vault's
        // metadata slot. Nothing may be read through that preparation.
        if original.is_capture_busy_cached() {
            return Err(JoinedCaptureRefusal::Busy);
        }
        Ok((original, selected))
    })
    .await?;
    let (guard, (original, selected)) = match captured {
        Ok(captured) => captured,
        Err(refusal) => return Some(Err(refusal)),
    };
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
    .map(Ok)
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

    /// Frames that wait inside the subscription are dropped with it and name
    /// nobody, so history has to hear of them some other way.
    #[tokio::test]
    async fn a_replaced_subscription_reports_one_unnamed_loss_and_a_retired_row_none() {
        let loss = std::cell::RefCell::new(UnnamedLoss::default());
        let (retire, signal) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        let frame = Arc::new(());
        let ended = || {
            let queued = frame.clone();
            // The intake ends with one child still waiting for its turn.
            drive_attachment(
                |send| async move { send.try_send(Box::new(queued)).unwrap() },
                |held| async move {
                    std::future::pending::<()>().await;
                    drop(held);
                },
            )
        };
        let lost = || loss.borrow_mut().note();
        assert!(follow_attachment(scope.clone(), ended(), lost).await);
        assert_eq!(Arc::strong_count(&frame), 1);
        assert!(loss.borrow_mut().take_due(0));
        assert!(!loss.borrow_mut().take_due(u64::MAX), "one loss, one sweep");

        // A subscription that keeps being replaced asks for one sweep per
        // interval, however often that happens.
        let loss = std::cell::RefCell::new(UnnamedLoss::default());
        let lost = || loss.borrow_mut().note();
        let mut sweeps = 0;
        for now in (0..UNNAMED_LOSS_INTERVAL_MS).step_by(1_000) {
            assert!(follow_attachment(scope.clone(), ended(), lost).await);
            sweeps += usize::from(loss.borrow_mut().take_due(now));
        }
        assert_eq!(sweeps, 1);

        let loss = std::cell::RefCell::new(UnnamedLoss::default());
        let lost = || loss.borrow_mut().note();
        retire.send_replace(true);
        assert!(!follow_attachment(scope, ended(), lost).await);
        assert!(!loss.borrow_mut().take_due(u64::MAX));
    }

    #[test]
    fn a_founder_reports_only_frames_that_could_still_be_valid() {
        use V2MemberSaveRefusal as Refusal;
        let publisher = catcoms_rt::PeerId::from_u64(7);
        let outcome =
            |result: FounderReceiveResult| match FounderFrame::unfinished(&result, Some(publisher))
            {
                FounderFrame::Lost(peer) => peer,
                _ => None,
            };
        for lost in [
            Ok(NativeTextFounderFrameOutcome::Unresolved),
            Err(Refusal::Busy),
            Err(Refusal::ReceiveCapacity),
        ] {
            assert_eq!(outcome(lost), Some(publisher));
        }
        // An unauthenticated sender must not choose which holder goes first.
        for refused in [Refusal::Failed, Refusal::Conflict] {
            assert_eq!(outcome(Err(refused)), None);
        }
    }

    /// A carrier that retires while its frame is being opened refuses it as
    /// `Stale`. The message may be sound, so its publisher keeps a hint.
    #[test]
    fn a_joined_frame_refused_for_a_local_reason_keeps_its_publisher_hint() {
        use V2MemberSaveRefusal as Refusal;
        let refused = |refusal| refused_open_may_be_lost(&Some(Err::<(), _>(refusal)));
        for local in [Refusal::Busy, Refusal::Stale, Refusal::Cancelled] {
            assert!(refused(local), "{local:?}");
        }
        assert!(refused_open_may_be_lost::<()>(&None));
        // A sender that failed authentication must nominate nobody.
        for refusal in [Refusal::Failed, Refusal::Conflict] {
            assert!(!refused(refusal), "{refusal:?}");
        }
        assert!(!refused_open_may_be_lost(&Some(Ok(()))));
    }

    /// The archive-backed view cannot show a message that was only verified in
    /// memory. Treating it as delivered hid it, along with every reply to it.
    #[test]
    fn a_verified_message_missing_from_the_archive_still_needs_recovery() {
        use V2MemberSaveRefusal as Refusal;
        let target = ActionId::from_bytes([1; 32]);
        for refusal in [Refusal::Busy, Refusal::Stale, Refusal::Failed] {
            let status = JoinedApply::archived(&refusal);
            assert!(!status.is_settled(), "{refusal:?}");
            assert_eq!(status.invalidation(target), Some(target));
        }
        assert!(
            JoinedApply::Ordinary(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
                .is_settled()
        );
        // A final refusal must not nominate its publisher.
        assert!(JoinedApply::Rejected.is_settled());

        let publisher = Some(catcoms_rt::PeerId::from_u64(7));
        let received = |archived| {
            FounderFrame::received(
                &NativeTextFounderReceived {
                    action: target,
                    projection_target: target,
                    archived,
                    archive_new_record: archived == Some(true),
                    archive_full: false,
                    archive_busy: false,
                },
                publisher,
            )
        };
        assert!(matches!(
            received(Some(false)),
            FounderFrame::Unsaved(changed, peer) if changed == target && peer == publisher
        ));
        for saved in [Some(true), None] {
            assert!(matches!(
                received(saved),
                FounderFrame::Changed(changed, true) if changed == target
            ));
        }
    }

    /// A full archive is known to hold no copy, so it must not look like an
    /// uncertain save. That would refresh the view and sweep the publisher
    /// again for every new message.
    #[test]
    fn a_full_archive_settles_a_message_without_a_refresh_or_another_sweep() {
        let target = ActionId::from_bytes([1; 32]);
        let full = JoinedApply::archived(&V2MemberSaveRefusal::Pressure);
        assert_eq!(full, JoinedApply::ArchiveFull);
        assert!(full.is_settled());
        assert_eq!(full.invalidation(target), None);

        let receipt = |archive_full: bool| NativeTextFounderReceived {
            action: target,
            projection_target: target,
            archived: Some(!archive_full),
            archive_new_record: !archive_full,
            archive_full,
            archive_busy: false,
        };
        assert!(matches!(
            FounderFrame::received(&receipt(true), None),
            FounderFrame::Full
        ));

        let local = server_table::NativeMemberWork::new();
        assert_eq!(local.reserve_archive_change(target, target), Some(true));
        note_founder_archive_change(&local, &receipt(true));
        assert!(local.pending_archive_changes().iter().all(Option::is_none));
        assert!(local
            .archive_full_wait(SystemClock.monotonic_ms())
            .is_some());
        // A new record proves that there is room again.
        note_founder_archive_change(&local, &receipt(false));
        assert!(!local.archive_full());
    }

    /// The archive accepts a post that it already holds, whether or not it has
    /// room. Ending the pause for that let any member restart the fetches, and
    /// the next refusal then owed another notice.
    #[test]
    fn a_post_that_was_already_saved_does_not_end_a_full_archive_pause() {
        let refused = ActionId::from_bytes([1; 32]);
        let old = ActionId::from_bytes([2; 32]);
        for founder in [true, false] {
            let local = server_table::NativeMemberWork::new();
            let save = |new_record| {
                if !founder {
                    local.settle_saved_archive_change(old, old, new_record);
                    return;
                }
                let receipt = NativeTextFounderReceived {
                    action: old,
                    projection_target: old,
                    archived: Some(true),
                    archive_new_record: new_record,
                    archive_full: false,
                    archive_busy: false,
                };
                note_founder_archive_change(&local, &receipt);
            };
            local.refuse_full_archive_change(refused, refused, 1_000);
            assert!(local.take_archive_full_notice());
            let wait = local.archive_full_wait(2_000);
            assert!(wait.is_some());

            assert_eq!(local.reserve_archive_change(old, old), Some(true));
            save(false);
            // The retry settles its own debt and changes nothing else.
            assert!(local.pending_archive_changes().iter().all(Option::is_none));
            assert!(local.archive_full());
            assert_eq!(local.archive_full_wait(2_000), wait);
            local.refuse_full_archive_change(refused, refused, 2_000);
            assert!(!local.take_archive_full_notice());

            save(true);
            assert!(!local.archive_full());
        }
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

#[cfg(test)]
mod contention_tests {
    use super::*;
    use catcoms_rt::ManualClock;
    use std::{
        cell::Cell,
        future::{poll_fn, ready},
        pin::Pin,
        task::Poll,
    };

    /// Poll exactly once, so the test decides when each retry delay ends.
    async fn poll_once<F: Future>(mut future: Pin<&mut F>) -> Option<F::Output> {
        poll_fn(|cx| {
            Poll::Ready(match future.as_mut().poll(cx) {
                Poll::Ready(output) => Some(output),
                Poll::Pending => None,
            })
        })
        .await
    }

    fn row() -> (
        server_table::NativeMemberWork,
        tokio::sync::watch::Sender<bool>,
        RequestCancellation,
    ) {
        let (owner, signal) = tokio::sync::watch::channel(false);
        (
            server_table::NativeMemberWork::new(),
            owner,
            RequestCancellation::new(signal, None),
        )
    }

    /// A taken slot is this device's own business until the wait runs out, and
    /// even then it says nothing about the peer.
    #[tokio::test]
    async fn a_request_waits_for_its_slot_and_blames_no_peer_when_it_gets_none() {
        let clock = ManualClock::new(0);
        let slot = Arc::new(tokio::sync::Semaphore::new(1));
        let admit = || async {
            let turn = slot.clone().acquire_owned().await;
            turn.map(drop).map_err(|_| TransportError::Closed)
        };
        let abandoned = slot.clone().try_acquire_owned().unwrap();
        {
            let waiting = wait_for_slot(&clock, DEPENDENCY_TIMEOUT, admit());
            tokio::pin!(waiting);
            assert!(poll_once(waiting.as_mut()).await.is_none());
            clock.advance_ms(200);
            drop(abandoned);
            assert_eq!(poll_once(waiting.as_mut()).await, Some(Ok(())));
        }
        let _abandoned = slot.clone().try_acquire_owned().unwrap();
        let waiting = wait_for_slot(&clock, DEPENDENCY_TIMEOUT, admit());
        tokio::pin!(waiting);
        assert!(poll_once(waiting.as_mut()).await.is_none());
        clock.advance_ms(2_000);
        let ended = poll_once(waiting.as_mut()).await;
        assert_eq!(ended, Some(Err(ExchangeMiss::LocallyBusy)));
        // A connection that ended is the peer's side of it.
        let gone = ready(Err(TransportError::Cancelled));
        let ended = wait_for_slot(&clock, DEPENDENCY_TIMEOUT, gone).await;
        assert_eq!(ended, Err(ExchangeMiss::Unanswered));
    }

    #[tokio::test]
    async fn a_live_frame_waits_out_short_contention_without_holding_the_row() {
        let (work, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);
        let capture = capture_while_busy(&clock, &work, scope, || {
            tries.set(tries.get() + 1);
            ready(match tries.get() {
                1 => Err(JoinedCaptureRefusal::TableBusy),
                2 => Err(JoinedCaptureRefusal::Busy),
                _ => Ok("captured"),
            })
        });
        tokio::pin!(capture);
        for (expected, pause) in [(1, 25), (2, 50)] {
            assert!(poll_once(capture.as_mut()).await.is_none());
            assert_eq!(tries.get(), expected);
            // The user's own send can take its turn between two tries.
            assert!(work.try_background().is_some());
            clock.advance_ms(pause);
        }
        let (permit, captured) = poll_once(capture.as_mut())
            .await
            .flatten()
            .and_then(Result::ok)
            .expect("the third try captured the row");
        assert_eq!(captured, "captured");
        assert!(work.try_background().is_none());
        drop(permit);
    }

    #[tokio::test]
    async fn a_capture_stops_for_a_retired_row_and_after_its_last_try() {
        let (work, owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);
        let refuse = |refusal: fn() -> JoinedCaptureRefusal| {
            let tries = &tries;
            move || {
                tries.set(tries.get() + 1);
                ready(Err::<(), _>(refusal()))
            }
        };
        assert!(capture_while_busy(
            &clock,
            &work,
            scope.clone(),
            refuse(|| JoinedCaptureRefusal::Stale),
        )
        .await
        .is_none());
        assert_eq!(tries.replace(0), 1);

        {
            let exhausted = capture_while_busy(
                &clock,
                &work,
                scope.clone(),
                refuse(|| JoinedCaptureRefusal::Busy),
            );
            tokio::pin!(exhausted);
            for pause in [25, 50, 100] {
                assert!(poll_once(exhausted.as_mut()).await.is_none());
                clock.advance_ms(pause);
            }
            // Still busy is not the same as retired. A caller may wait longer.
            assert!(matches!(
                poll_once(exhausted.as_mut()).await,
                Some(Some(Err(V2MemberSaveRefusal::Busy)))
            ));
        }
        assert_eq!(tries.replace(0), ROW_CAPTURE_ATTEMPTS);

        let cancelled =
            capture_while_busy(&clock, &work, scope, refuse(|| JoinedCaptureRefusal::Busy));
        tokio::pin!(cancelled);
        assert!(poll_once(cancelled.as_mut()).await.is_none());
        owner.send(true).unwrap();
        assert!(matches!(poll_once(cancelled.as_mut()).await, Some(None)));
        assert_eq!(tries.get(), 1);
        assert!(work.try_background().is_some());
    }

    /// One round of captures lasts about 0.2 seconds. A row that stays busy
    /// longer must still get the frame's full wait.
    #[tokio::test]
    async fn a_row_busy_past_one_round_of_captures_still_admits_the_frame() {
        let (work, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);
        let capture = || {
            tries.set(tries.get() + 1);
            ready(if tries.get() <= 2 * ROW_CAPTURE_ATTEMPTS {
                Err(JoinedCaptureRefusal::Busy)
            } else {
                Ok("captured")
            })
        };
        let admitted = retry_while_busy(&clock, scope.clone(), || {
            capture_while_busy(&clock, &work, scope.clone(), capture)
        });
        tokio::pin!(admitted);
        // Each round pauses 25, 50 and 100 ms. The frame's own pause between
        // two rounds doubles as well.
        for pause in [25, 50, 100, 25, 25, 50, 100, 50] {
            assert!(poll_once(admitted.as_mut()).await.is_none());
            clock.advance_ms(pause);
        }
        assert!(matches!(
            poll_once(admitted.as_mut()).await,
            Some(Some(Ok((_, "captured"))))
        ));
    }

    /// Every try takes the row turn and opens the frame again. At a steady
    /// 25 ms a lock held for the whole wait would cost about 80 of them.
    #[tokio::test]
    async fn a_lock_held_for_the_whole_wait_costs_a_frame_only_a_few_tries() {
        const TRIES: usize = 12;
        /// Step well inside every pause, so that no due try is skipped.
        async fn run_out<F: Future>(clock: &ManualClock, mut waiting: Pin<&mut F>) -> F::Output {
            for _ in 0..FRAME_RETRY_MS / 25 {
                assert!(poll_once(waiting.as_mut()).await.is_none());
                clock.advance_ms(25);
            }
            poll_once(waiting)
                .await
                .expect("the last try comes at the deadline itself")
        }
        let (_, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);

        let joined = retry_while_busy(&clock, scope.clone(), || {
            tries.set(tries.get() + 1);
            ready(Some(Err::<(), _>(V2MemberSaveRefusal::Busy)))
        });
        tokio::pin!(joined);
        assert!(matches!(
            run_out(&clock, joined).await,
            Some(Err(V2MemberSaveRefusal::Busy))
        ));
        assert_eq!(tries.replace(0), TRIES);

        let founder = retry_founder_receive(&clock, scope, (), |()| {
            tries.set(tries.get() + 1);
            ready(Some(((), Err(V2MemberSaveRefusal::Busy))))
        });
        tokio::pin!(founder);
        assert!(matches!(
            run_out(&clock, founder).await,
            Some(((), Err(V2MemberSaveRefusal::Busy)))
        ));
        assert_eq!(tries.get(), TRIES);
    }

    #[tokio::test]
    async fn an_occupied_archive_is_retried_and_never_reported_as_saved() {
        let saved = || JoinedApply::Ordinary(V2OrdinaryReceiveStatus::Retained(ActionState::Valid));
        let (_, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);
        {
            let applied =
                wait_out_busy_archive(&clock, scope.clone(), JoinedApply::ArchiveBusy, || {
                    tries.set(tries.get() + 1);
                    ready(Some(if tries.get() == 1 {
                        JoinedApply::ArchiveBusy
                    } else {
                        saved()
                    }))
                });
            tokio::pin!(applied);
            assert!(poll_once(applied.as_mut()).await.is_none());
            clock.advance_ms(25);
            assert_eq!(poll_once(applied.as_mut()).await, Some(Some(saved())));
        }

        // A finished outcome is never applied a second time.
        tries.set(0);
        let finished = wait_out_busy_archive(&clock, scope.clone(), saved(), || {
            tries.set(tries.get() + 1);
            ready(None)
        })
        .await;
        assert_eq!((finished, tries.get()), (Some(saved()), 0));

        // Lasting contention and a lost capture both leave work for history.
        let expiring =
            wait_out_busy_archive(&clock, scope.clone(), JoinedApply::ArchiveBusy, || {
                ready(Some(JoinedApply::ArchiveBusy))
            });
        tokio::pin!(expiring);
        assert!(poll_once(expiring.as_mut()).await.is_none());
        clock.advance_ms(FRAME_RETRY_MS);
        assert_eq!(
            poll_once(expiring.as_mut()).await,
            Some(Some(JoinedApply::ArchiveUnconfirmed))
        );
        assert_eq!(
            wait_out_busy_archive(&clock, scope, JoinedApply::ArchiveBusy, || ready(None)).await,
            Some(JoinedApply::ArchiveUnconfirmed)
        );
    }

    /// The founder's own copy of the wait above. The first refusal must not end
    /// this frame. A sweep returns the message only if its author, or someone
    /// else who has it, approved this founder and is still connected, and that
    /// can take minutes.
    #[tokio::test]
    async fn a_founder_repeats_a_verified_frame_while_its_archive_is_busy() {
        use NativeTextFounderFrameOutcome::{Retained, Unresolved};
        let action = ActionId::from_bytes([1; 32]);
        let publisher = Some(catcoms_rt::PeerId::from_u64(7));
        let receipt = |archived, archive_busy| {
            Retained(NativeTextFounderReceived {
                action,
                projection_target: action,
                archived: Some(archived),
                archive_new_record: archived,
                archive_full: false,
                archive_busy,
            })
        };
        let (_, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let frame = Arc::new(());
        let tries = Cell::new(0);
        {
            let received = retry_founder_receive(&clock, scope.clone(), frame.clone(), |held| {
                tries.set(tries.get() + 1);
                let saved = tries.get() == 2;
                ready(Some((held, Ok(receipt(saved, !saved)))))
            });
            tokio::pin!(received);
            assert!(poll_once(received.as_mut()).await.is_none());
            clock.advance_ms(25);
            let (held, result) = poll_once(received.as_mut()).await.flatten().unwrap();
            assert!(Arc::ptr_eq(&held, &frame));
            assert!(matches!(result, Ok(Retained(saved)) if saved.archived == Some(true)));
        }

        // Lasting contention, a lost carrier and a replaced ledger can end the
        // wait. The message was verified before, so each still leaves one
        // refresh of its target and one hint for its publisher.
        let endings: [fn() -> Option<FounderReceiveResult>; 3] = [
            || None,
            || Some(Err(V2MemberSaveRefusal::Stale)),
            || Some(Ok(Unresolved)),
        ];
        for ending in endings {
            tries.set(0);
            let received = retry_founder_receive(&clock, scope.clone(), (), |()| {
                tries.set(tries.get() + 1);
                let last = if tries.get() == 1 { None } else { ending() };
                ready(Some(((), last.unwrap_or_else(|| Ok(receipt(false, true))))))
            });
            tokio::pin!(received);
            assert!(poll_once(received.as_mut()).await.is_none());
            clock.advance_ms(FRAME_RETRY_MS);
            let (_, result) = poll_once(received.as_mut()).await.flatten().unwrap();
            let Ok(Retained(receipt)) = result else {
                panic!("a verified message was reported as never received");
            };
            assert!(matches!(
                FounderFrame::received(&receipt, publisher),
                FounderFrame::Unsaved(target, peer) if target == action && peer == publisher
            ));
            assert_eq!(tries.get(), 2);
        }

        // Nothing was verified here, so an unauthenticated frame stays refused.
        tries.set(0);
        let refused = retry_founder_receive(&clock, scope, (), |()| {
            tries.set(tries.get() + 1);
            ready(Some(((), Err(V2MemberSaveRefusal::Failed))))
        })
        .await;
        assert!(matches!(
            refused,
            Some(((), Err(V2MemberSaveRefusal::Failed)))
        ));
        assert_eq!(tries.get(), 1);
    }

    /// Staging reads the member's own outbox and archive for a missing parent.
    /// A moment of contention there must not send a valid frame to history.
    #[tokio::test]
    async fn a_busy_staging_is_tried_again_and_a_bad_frame_is_not() {
        use V2MemberSaveRefusal as Refusal;
        let saved = || V2OrdinaryReceiveStatus::Retained(ActionState::Valid);
        let (_, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let tries = Cell::new(0);
        {
            let admitted = retry_while_busy(&clock, scope.clone(), || {
                tries.set(tries.get() + 1);
                ready(JoinedApply::staging(if tries.get() == 1 {
                    Err(Refusal::Busy)
                } else {
                    Ok(saved())
                }))
            });
            tokio::pin!(admitted);
            assert!(poll_once(admitted.as_mut()).await.is_none());
            clock.advance_ms(25);
            let admitted = poll_once(admitted.as_mut()).await.flatten();
            assert!(!refused_open_may_be_lost(&admitted));
            assert!(
                matches!(admitted, Some(Ok(JoinedApply::Ordinary(status))) if status == saved())
            );
        }

        // A bad signature and damaged evidence are final after one try. They
        // leave nothing for history, so a stranger cannot order more work.
        tries.set(0);
        let refused = retry_while_busy(&clock, scope.clone(), || {
            tries.set(tries.get() + 1);
            ready(JoinedApply::staging(Err(Refusal::Failed)))
        })
        .await;
        assert_eq!(tries.get(), 1);
        assert!(!refused_open_may_be_lost(&refused));
        assert!(matches!(&refused, Some(Ok(JoinedApply::Rejected))));
        assert!(JoinedApply::Rejected.is_settled());

        // Lasting contention ends, and then history looks for the message.
        let expiring = retry_while_busy(&clock, scope, || {
            ready(JoinedApply::staging(Err(Refusal::Busy)))
        });
        tokio::pin!(expiring);
        assert!(poll_once(expiring.as_mut()).await.is_none());
        clock.advance_ms(FRAME_RETRY_MS);
        let expired = poll_once(expiring.as_mut()).await.flatten();
        assert!(matches!(&expired, Some(Err(Refusal::Busy))));
        assert!(refused_open_may_be_lost(&expired));
    }

    #[tokio::test]
    async fn a_busy_open_retries_the_same_frame_until_its_deadline() {
        use V2MemberSaveRefusal as Refusal;
        let (_, _owner, scope) = row();
        let clock = ManualClock::new(0);
        let frame = Arc::new(());
        let tries = Cell::new(0);
        {
            let admitted = retry_while_busy(&clock, scope.clone(), || {
                tries.set(tries.get() + 1);
                ready(Some(if tries.get() == 1 {
                    Err(Refusal::Busy)
                } else {
                    Ok(frame.clone())
                }))
            });
            tokio::pin!(admitted);
            assert!(poll_once(admitted.as_mut()).await.is_none());
            clock.advance_ms(25);
            let admitted = poll_once(admitted.as_mut()).await.flatten();
            assert!(matches!(admitted, Some(Ok(original)) if Arc::ptr_eq(&original, &frame)));
        }

        // A frame that fails authentication is never offered a second time.
        tries.set(0);
        let refused = retry_while_busy(&clock, scope.clone(), || {
            tries.set(tries.get() + 1);
            ready(Some(Err::<(), _>(Refusal::Failed)))
        })
        .await;
        assert!(matches!(refused, Some(Err(Refusal::Failed))));
        assert_eq!(tries.get(), 1);

        // Lasting contention gives the caller Busy, so it can ask history.
        let expiring = retry_while_busy(&clock, scope, || ready(Some(Err::<(), _>(Refusal::Busy))));
        tokio::pin!(expiring);
        assert!(poll_once(expiring.as_mut()).await.is_none());
        clock.advance_ms(FRAME_RETRY_MS);
        assert!(matches!(
            poll_once(expiring.as_mut()).await.flatten(),
            Some(Err(Refusal::Busy))
        ));
    }
}
