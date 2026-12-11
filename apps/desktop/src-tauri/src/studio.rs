//! Nonvisual Studio IPC. Ready first; all subsequent lock acquisition is fail-fast to avoid
//! parking the actor behind native work that itself needs that actor (lock cleanup/persistence).
use super::*;
use catcoms_app::studio::{
    types::*, EpochPhase, StudioRead, StudioRequest, StudioVaultLease, StudioView,
};
use serde_json::{json, Value};
// Overlay lifecycle and copy commands are registered atomically with their reviewed policy,
// capability, frontend-contract and session-gate rows. Explicit repair delegates to the actor's
// current durable-owner authority; Closing edits use a separate vault-derived local draft ticket.
pub(crate) mod copy;
pub(crate) mod fault;
pub(crate) mod inspection;
pub(crate) mod lifecycle;
pub(crate) mod recovery;
mod requests;
pub(crate) mod settlement;

enum InvokeRequest {
    Document(StudioRequest),
    Control(catcoms_app::studio::StudioControlRequest),
}
enum InvokeReady {
    Document(catcoms_app::studio::StudioReady),
    Control(catcoms_app::studio::StudioControlReady),
}
enum InvokeResponse {
    Document(Option<StudioRead>),
    Control(catcoms_app::studio::StudioControlResponse),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WithheldWrite {
    Archive,
    Save,
    Release,
    Dispose,
    Copy,
    Repair,
}

/// Classify the response before conversion or any final UI-session fence can withhold it. This is
/// based on the typed outcome, never its eventual JSON or diagnostic text: a refused/busy Save is
/// known not to have written, while a scheduled Save can still commit after native loses interest.
fn withheld_write(response: &InvokeResponse) -> Option<WithheldWrite> {
    use catcoms_app::studio::StudioControlResponse as R;
    match response {
        InvokeResponse::Control(R::OverlayArchived(_)) => Some(WithheldWrite::Archive),
        InvokeResponse::Control(R::OverlayArchiveReleased) => Some(WithheldWrite::Release),
        InvokeResponse::Control(R::OverlayDisposed(_)) => Some(WithheldWrite::Dispose),
        InvokeResponse::Control(R::OverlayCopyApplied { .. }) => Some(WithheldWrite::Copy),
        InvokeResponse::Control(R::RepairStarted {
            start: catcoms_app::studio::StudioRepairStart::Scheduled,
            ..
        }) => Some(WithheldWrite::Repair),
        InvokeResponse::Control(
            R::UnconfirmedOverlaySaved { outcome, .. } | R::ClosingOverlaySaved { outcome, .. },
        ) if outcome.may_have_durable_effect() => Some(WithheldWrite::Save),
        _ => None,
    }
}

fn id(s: &str) -> Result<[u8; 16], String> {
    if s.len() != 32
        || !s
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("Studio id must be 32 lowercase hex characters".into());
    }
    hex::decode(s)
        .map_err(|_| "invalid Studio id".to_string())?
        .try_into()
        .map_err(|_| "invalid Studio id".into())
}
pub(crate) fn channel_id(s: &str) -> Result<[u8; 16], String> {
    let value: u128 = s.parse().map_err(|_| "invalid channel".to_string())?;
    if value.to_string() != s {
        return Err("channel must be canonical decimal".into());
    }
    Ok(value.to_be_bytes())
}
fn apply_request(
    channel: &str,
    object: Option<&str>,
    epoch_id: &str,
    nonce: &str,
    body: String,
) -> Result<StudioRequest, String> {
    apply_request_with_kind(channel, object, None, epoch_id, nonce, body)
}
fn apply_request_with_kind(
    channel: &str,
    object: Option<&str>,
    object_kind: Option<&str>,
    epoch_id: &str,
    nonce: &str,
    body: String,
) -> Result<StudioRequest, String> {
    if body.len() > 64 * 1024 {
        return Err("Studio body exceeds 64 KiB".into());
    }
    let target = recovery::target_with_kind(channel, object, object_kind)?;
    let request = StudioRequest::Apply {
        target,
        epoch_id: u128::from_be_bytes(id(epoch_id)?),
        nonce: id(nonce)?,
        body: body.into_bytes(),
    };
    request.validate().map_err(|e| e.to_string())?;
    Ok(request)
}

/// Decode the original Studio commands on the V2 dispatcher before a membership
/// turn. The caller separately binds server, channel, session and admission.
pub(crate) fn native_document_request(
    command: &str,
    fields: &serde_json::Map<String, Value>,
) -> Result<StudioRequest, String> {
    let text = |key: &str| {
        fields
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| "Invalid Studio field".to_owned())
    };
    let channel = text("channel")?;
    let object = || text("object");
    let kind = fields
        .get("objectKind")
        .map(|v| v.as_str().ok_or_else(|| "Invalid Studio family".to_owned()))
        .transpose()?;
    let request = match command {
        "studio_list" => StudioRequest::Read {
            target: StudioTarget::Index {
                channel: channel_id(channel)?,
            },
        },
        "studio_read" => StudioRequest::Read {
            target: recovery::target_with_kind(channel, Some(object()?), kind)?,
        },
        "studio_create" => {
            let target = recovery::target_with_kind(channel, Some(object()?), kind)?;
            let title = text("title")?;
            if title.len() > 65536 {
                return Err("Studio title exceeds its bound".into());
            }
            let ts = fields
                .get("createdAtMs")
                .and_then(Value::as_u64)
                .ok_or("Invalid creation time")?;
            let nonce = id(text("nonce")?)?;
            match target {
                StudioTarget::Score { channel, object } => StudioRequest::CreateScore {
                    channel,
                    object,
                    nonce,
                    title: title.into(),
                    ts,
                },
                StudioTarget::Flipnote { channel, object } => StudioRequest::Create {
                    channel,
                    object,
                    nonce,
                    title: title.into(),
                    ts,
                },
                StudioTarget::Index { .. } => return Err("Invalid Studio object".into()),
            }
        }
        "studio_apply" | "studio_apply_index" => {
            let body = text("body")?;
            if body.len() > 65536 {
                return Err("Studio body exceeds 64 KiB".into());
            }
            let object = if command == "studio_apply" {
                Some(object()?)
            } else {
                None
            };
            apply_request_with_kind(
                channel,
                object,
                kind,
                text("epochId")?,
                text("nonce")?,
                body.to_owned(),
            )?
        }
        "studio_apply_batch" => {
            let rows = fields
                .get("operations")
                .and_then(Value::as_array)
                .ok_or("Invalid Studio batch")?;
            if rows.len() > catcoms_app::studio::STUDIO_BATCH_MAX_OPERATIONS {
                return Err("Studio batch exceeds its bound".into());
            }
            let mut bytes = 0usize;
            let mut operations = Vec::new();
            for row in rows {
                let body = row
                    .get("body")
                    .and_then(Value::as_str)
                    .ok_or("Invalid Studio operation")?;
                let nonce = row
                    .get("nonce")
                    .and_then(Value::as_str)
                    .ok_or("Invalid Studio nonce")?;
                bytes = bytes.saturating_add(body.len());
                if body.len() > 65536 || bytes > catcoms_app::studio::STUDIO_BATCH_MAX_BYTES {
                    return Err("Studio batch exceeds its bound".into());
                }
                id(nonce)?;
                operations.push(StudioBatchOperationArgs {
                    nonce: nonce.into(),
                    body: body.into(),
                });
            }
            apply_batch_request(channel, object()?, kind, text("epochId")?, operations)?
        }
        _ => return Err("Invalid Studio command".into()),
    };
    request.validate().map_err(|e| e.to_string())?;
    Ok(request)
}

async fn invoke(
    state: &AppState,
    server: u64,
    request: StudioRequest,
) -> Result<Option<Value>, String> {
    invoke_custody(
        state,
        server,
        InvokeRequest::Document(request),
        |response| match response {
            InvokeResponse::Document(response) => response.map(read_view).transpose(),
            _ => Err("mismatched Studio response".into()),
        },
    )
    .await
}

/// The one Ready/lease/session fence used by both live document and historical recovery IPC.
/// Export keeps its returned bytes private until the same final generation/instance recheck.
async fn invoke_custody<V>(
    state: &AppState,
    server: u64,
    request: InvokeRequest,
    convert: impl FnOnce(InvokeResponse) -> Result<V, String>,
) -> Result<V, String> {
    if let InvokeRequest::Document(request) = &request {
        request.validate().map_err(|e| e.to_string())?;
    }
    let target = match &request {
        InvokeRequest::Document(request) => Some((
            request.target(),
            !matches!(request, StudioRequest::Read { .. }),
        )),
        _ => None,
    };
    let mut context = if foreground(&request) {
        InvokeContext::new(state, server, None).await?
    } else {
        InvokeContext::background(state, server, None).await?
    };
    context.view_request = target.map(|(target, save)| {
        if save {
            requests::ViewRequest::begin_save(state, server, target)
        } else {
            requests::ViewRequest::begin(state, server, target)
        }
    });
    invoke_with_context(state, &context, request, convert).await
}

/// Whether a Studio request may take the last inline slot (see
/// `FOREGROUND_RESERVED_INLINE_DOWNLOADS`): it writes, or is a step of a write the member asked
/// for. Reads, inspections, listings and previews are background. Exhaustive on purpose, so a new
/// control action has to be classified here rather than defaulting either way.
fn foreground(request: &InvokeRequest) -> bool {
    use catcoms_app::studio::StudioControlAction as A;
    match request {
        InvokeRequest::Document(request) => !matches!(request, StudioRequest::Read { .. }),
        InvokeRequest::Control(control) => match &control.action {
            A::ArchiveOverlay
            | A::FinishOverlayArchive(_)
            | A::ReleaseOverlayArchive(_)
            | A::ApplyOverlayCopy(_)
            | A::DisposeOverlay(_)
            | A::BeginUnconfirmedOverlaySave
            | A::BeginClosingOverlaySave
            | A::SaveClosingOverlay(_)
            | A::SaveUnconfirmedOverlay(_)
            | A::RestorePointer
            | A::Apply(_)
            | A::RepairFault(_)
            | A::RepairRegistryFault(_)
            | A::Acknowledge { .. } => true,
            A::InspectOverlay
            | A::FinishOverlayInspection(_)
            | A::OverlayLifecycle
            | A::ExportOverlay
            | A::FinishOverlayExport(_)
            | A::ReadOverlayArchive
            | A::PrepareOverlayCopy(_)
            | A::FinishOverlayCopyPreview(_)
            | A::Preview { .. }
            | A::ReadFault
            | A::ReadRegistryFault
            | A::List
            | A::Read { .. }
            | A::Export { .. } => false,
        },
    }
}

/// One original operation registration/session/request spans every custody visit.
struct InvokeContext {
    server: u64,
    generation: u64,
    actor: ServerActor,
    instance: u64,
    view_request: Option<requests::ViewRequest>,
    cancellation: RequestCancellation,
    _slot: InlineDownloadLease,
}
impl InvokeContext {
    /// A foreground operation: it may take the last free inline slot.
    async fn new(
        state: &AppState,
        server: u64,
        target: Option<StudioTarget>,
    ) -> Result<Self, String> {
        Self::claiming(state, server, target, true).await
    }

    /// A read-only operation (a document or list read, a retained-draft inspection): it leaves a
    /// slot free for the member's next Save (`FOREGROUND_RESERVED_INLINE_DOWNLOADS`). Refused with
    /// the same pre-dispatch text, which the renderer resends after a short backoff.
    async fn background(
        state: &AppState,
        server: u64,
        target: Option<StudioTarget>,
    ) -> Result<Self, String> {
        Self::claiming(state, server, target, false).await
    }

    async fn claiming(
        state: &AppState,
        server: u64,
        target: Option<StudioTarget>,
        foreground: bool,
    ) -> Result<Self, String> {
        let generation = unlocked_ui_session_generation(state).await?;
        let (slot, signal) = if foreground {
            claim_internal_inline_download(state)?
        } else {
            claim_background_inline_download(state)?
        };
        let view_request = target.map(|target| requests::ViewRequest::begin(state, server, target));
        let (actor, instance) = actor_instance_of(state, server).await?;
        let cancellation = RequestCancellation::new(signal, Some(slot.request_keepalive()));
        Ok(Self {
            server,
            generation,
            actor,
            instance,
            view_request,
            cancellation,
            _slot: slot,
        })
    }
}

async fn invoke_with_context<V>(
    state: &AppState,
    context: &InvokeContext,
    request: InvokeRequest,
    convert: impl FnOnce(InvokeResponse) -> Result<V, String>,
) -> Result<V, String> {
    let InvokeContext {
        server,
        generation,
        actor,
        instance,
        view_request,
        ..
    } = context;
    let (server, generation, instance) = (*server, *generation, *instance);
    let mut cancellation = context.cancellation.clone();
    if cancellation.is_cancelled()
        || state.session_lock_requested.load(Ordering::SeqCst)
        || state.ui_session_generation.load(Ordering::SeqCst) != generation
    {
        return Err("Studio request belongs to a locked or changed UI session".into());
    }
    if view_request
        .as_ref()
        .is_some_and(|request| !request.is_current())
    {
        return Err("Studio view request was superseded; refresh".into());
    }
    let clock = SystemClock;
    let ready = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err("Studio request cancelled".into()),
        _ = clock.sleep(std::time::Duration::from_secs(5)) => return Err("Studio actor busy; retry".into()),
        result = async { match request {
            InvokeRequest::Document(request) => actor.studio_begin(request).await.map(InvokeReady::Document),
            InvokeRequest::Control(request) => actor.studio_control_begin(request).await.map(InvokeReady::Control),
        }} => result?,
    };
    let lease =
        authorize(state, server, instance, generation)?.with_cancellation(cancellation.clone());
    // After lease transfer the finite worker owns ALL fences, even if this invoke is dropped.
    // Cancellation can suppress its result, not roll back a save that already began.
    let response = match ready {
        InvokeReady::Document(ready) => InvokeResponse::Document(ready.execute_read(lease).await?),
        InvokeReady::Control(ready) => InvokeResponse::Control(ready.execute(lease).await?),
    };
    let preview_delivery = match &response {
        InvokeResponse::Document(Some(StudioRead::AwaitingTenureReceipt(preview))) => {
            Some(preview.delivery())
        }
        _ => None,
    };
    // Every control result that carries a job's slot - inspection, export, archive, copy preview -
    // has a delivery the actor began. Asked of the response, which lists its delivered variants
    // exhaustively, rather than re-matched here where a second list could drift from the first.
    let inspection_delivery = match &response {
        InvokeResponse::Control(control) => control.delivery(),
        _ => None,
    };
    // An archive result is a DURABLE WRITE that already happened. Every refusal below withholds
    // its result, but none of them undoes the write, so for an archive each one is `uncertain`,
    // not `refused` (design section 11's write outcomes): the renderer must re-read rather than
    // tell a user nothing was preserved. Reads lose nothing by being withheld and keep the plain
    // refusals. Before results were delivered this could not arise for an archive.
    let durable_write = withheld_write(&response);
    let delivered = async {
        if cancellation.is_cancelled() {
            return Err("Studio request cancelled; its local save may have completed".into());
        }
        let _commit = require_ui_session_generation(state, generation).await?;
        let servers = state.servers.lock().await;
        if servers
            .legacy(&server)
            .is_none_or(|entry| entry.instance != instance)
        {
            return Err("server changed during Studio operation".into());
        }
        // Conversion can be substantial (base64 and full conflict-preserving JSON). Keep the
        // completion fences until it is finished, and suppress even a lock request that arrived
        // during conversion before the actual lock task can acquire this commit guard.
        let value = convert(response)?;
        if view_request
            .as_ref()
            .is_some_and(|request| !request.is_current())
        {
            return Err("Studio view request was superseded; refresh".into());
        }
        if preview_delivery
            .as_ref()
            .is_some_and(|delivery| !delivery.is_current())
            || inspection_delivery
                .as_ref()
                .is_some_and(|delivery| !delivery.is_current())
            || cancellation.is_cancelled()
            || state.session_lock_requested.load(Ordering::SeqCst)
            || state.ui_session_generation.load(Ordering::SeqCst) != generation
        {
            return Err("Studio response belongs to a locked or changed UI session".into());
        }
        Ok(value)
    }
    .await;
    if let Some(write) = durable_write {
        let message = match write {
            WithheldWrite::Archive => UNDELIVERED_ARCHIVE,
            WithheldWrite::Save => UNDELIVERED_SAVE,
            WithheldWrite::Release => UNDELIVERED_RELEASE,
            WithheldWrite::Dispose => UNDELIVERED_DISPOSE,
            WithheldWrite::Copy => UNDELIVERED_COPY,
            WithheldWrite::Repair => "outcome=uncertain; repair was scheduled and may still commit; refresh the actual fault status before making another decision",
        };
        return delivered.map_err(|error| format!("{message} ({error})"));
    }
    delivered
}

/// What a caller is told when an archive was written but its result could not be shown. Prefixed
/// like every other uncertain outcome, so a renderer that already handles `outcome=uncertain;`
/// handles this, and the exact retry it suggests is safe: the archive writer treats an identical
/// payload as a sync-only repair.
pub(crate) const UNDELIVERED_ARCHIVE: &str = "outcome=uncertain; the archive was written, but its \
     result could not be delivered; read the archive to confirm it, or retry exactly";

/// A completed or still-running Save whose typed response was withheld by a final native fence.
/// The caller must re-read before claiming either success or refusal; an identical retry remains
/// safe because Save classification recognizes already accepted work.
pub(crate) const UNDELIVERED_SAVE: &str =
    "outcome=uncertain; the Save may have completed, but its \
     result could not be delivered; refresh the Studio document, or retry exactly";

/// A release or disposal cannot safely be repeated after a withheld result: each exact retry may
/// now find that the thing it destroyed is absent. The caller must reconcile the lifecycle view.
pub(crate) const UNDELIVERED_RELEASE: &str =
    "outcome=uncertain; the archive release completed, but \
     its result could not be delivered; refresh the local-draft lifecycle before acting again";
pub(crate) const UNDELIVERED_DISPOSE: &str =
    "outcome=uncertain; the draft disposal completed, but \
     its result could not be delivered; refresh the local-draft lifecycle before acting again";

/// Copy Apply is nonce-idempotent. Its result may be withheld after the destination write, so the
/// safe recovery is the same exact prepared request, never a newly previewed copy.
pub(crate) const UNDELIVERED_COPY: &str =
    "outcome=uncertain; the draft copy may have completed, but \
     its result could not be delivered; retry the exact prepared copy";

/// The weaker form, for an archive finish that failed without producing a result: the store could
/// not read back what it wrote, or the actor dropped the reply. The second can also happen BEFORE
/// the write, so this says "may have been", not "was". Same prefix, same safe action.
pub(crate) const ARCHIVE_MAYBE_WRITTEN: &str = "outcome=uncertain; the archive may have been \
     written; read the archive to confirm it, or retry exactly";

fn authorize(
    state: &AppState,
    server: u64,
    instance: u64,
    generation: u64,
) -> Result<StudioVaultLease, String> {
    let busy = || "Studio storage busy; retry the same request".to_string();
    // NEVER await any mutex once the actor has advertised Ready. Busy releases every guard and
    // dropping Ready resumes the actor. The registry guard fences leave/reinstall, not just saves.
    let persist = persist_lock_for(state, server)
        .try_lock_owned()
        .map_err(|_| busy())?;
    let commit = state
        .ui_session_commit
        .clone()
        .try_lock_owned()
        .map_err(|_| busy())?;
    let store = state.store.clone().try_lock_owned().map_err(|_| busy())?;
    let resumable = state.session_resumable.try_lock().map_err(|_| busy())?;
    if !*resumable
        || store.is_none()
        || state.session_lock_requested.load(Ordering::SeqCst)
        || state.ui_session_generation.load(Ordering::SeqCst) != generation
    {
        return Err("Studio request belongs to a locked or changed UI session".into());
    }
    drop(resumable);
    let servers = state.servers.clone().try_lock_owned().map_err(|_| busy())?;
    if servers
        .legacy(&server)
        .is_none_or(|entry| entry.instance != instance)
    {
        return Err("server changed before Studio commit".into());
    }
    StudioVaultLease::new_mounted(store, server, (persist, commit, servers))
        .map_err(|refused| refused.message().to_string())
}

/// One supervised receiver per installed actor, not one task per packet or open document.
/// The actor's boolean watch coalesces inbox work without making its event consumer await the
/// actor (which could deadlock on event backpressure). No vault guard is kept between passes.
pub(crate) fn spawn_receiver(app: AppHandle, server: u64, instance: u64, actor: ServerActor) {
    let task = tokio::spawn(async move {
        drive_receiver(
            &app.state::<AppState>(),
            server,
            instance,
            &actor,
            &SystemClock,
        )
        .await;
    });
    supervise("studio_receive", server, task);
}

async fn drive_receiver(
    state: &AppState,
    server: u64,
    instance: u64,
    actor: &ServerActor,
    clock: &dyn Clock,
) {
    let mut pending = actor.studio_pending();
    loop {
        if pending.has_changed().is_err() {
            break;
        }
        if !*pending.borrow_and_update() {
            // A disconnected peer can miss the LAST edit: no later gossip edge is guaranteed.
            // Poll the existing coordinator occasionally without adding an actor select timer
            // that would cancel legacy sync_once/outbox work. No vault guard survives this wait.
            if !idle_receiver_wake(&mut pending, clock).await {
                break;
            }
        }
        if state
            .servers
            .lock()
            .await
            .legacy(&server)
            .is_none_or(|e| e.instance != instance)
        {
            break;
        }
        // Busy, locked or failed storage leaves no success claim. Retry at most once per
        // second while this bounded inbox is nonempty; no packet is pulled before custody.
        let _ = receive_once(state, server, instance, actor).await;
        // Even repeated false/true edges cannot reset the throttle. No locks/slots remain
        // held during this delay; actor closure is noticed on its next bounded iteration.
        clock.sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// An idle catch-up check is needed even without another gossip edge. The peer's last edit
/// may have happened while disconnected; actor closure still stops the native worker promptly.
async fn idle_receiver_wake(
    pending: &mut tokio::sync::watch::Receiver<bool>,
    clock: &dyn Clock,
) -> bool {
    tokio::select! {
        result = pending.changed() => result.is_ok(),
        _ = clock.sleep(std::time::Duration::from_secs(5)) => true,
    }
}

async fn receive_once(
    state: &AppState,
    server: u64,
    instance: u64,
    actor: &ServerActor,
) -> Result<(), String> {
    let generation = unlocked_ui_session_generation(state).await?;
    // A receive pass is background work: it never takes the slot a member's Save may need.
    let (slot, signal) = claim_background_inline_download(state)?;
    let mut cancellation = RequestCancellation::new(signal, Some(slot.request_keepalive()));
    let ready = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err("Studio receive cancelled".into()),
        _ = SystemClock.sleep(std::time::Duration::from_secs(5)) => return Err("Studio receiver busy".into()),
        ready = actor.studio_receive_begin() => ready?,
    };
    // Uses the ORIGINAL worker incarnation, never the actor currently occupying this number.
    let lease = authorize(state, server, instance, generation)?.with_cancellation(cancellation);
    ready.execute(lease).await?;
    Ok(())
}

/// Retain exact UI/incarnation custody through synchronous emission, after source leases have
/// dropped. Delayed old-actor events cannot invalidate a replacement server's Studio views.
/// The bounded actor-event consumer must never await the long command commit mutex: an upload
/// can own it while queued behind that very consumer. Lock instead crosses a short event fence.
pub(crate) async fn forward_if_current(
    state: &AppState,
    server: u64,
    instance: u64,
    emit: impl FnOnce(),
) -> bool {
    // Capture before ANY await so a delayed event cannot adopt a replacement UI authorization.
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if require_unlocked_session(state).await.is_err() {
        return false;
    }
    let entries = state.servers.lock().await;
    let _event = state.ui_event_commit.lock().await;
    if entries
        .legacy(&server)
        .is_none_or(|e| e.instance != instance)
    {
        return false;
    }
    if ui_session_closed(state) || state.ui_session_generation.load(Ordering::SeqCst) != generation
    {
        return false;
    }
    // Both final guards cover this synchronous emit. No callback or await may reacquire native
    // state here. An admitted emit may finish after lock is requested, but never after it returns.
    emit();
    true
}

/// Preserve lossless ordering and actor incarnation through the renderer boundary. The detail
/// is private display data; it cannot select a repair or change any persistence decision.
pub(crate) fn sync_state_payload(
    server: u64,
    instance: u64,
    observation: catcoms_app::studio::StudioSyncObservation,
) -> Value {
    use catcoms_app::studio::StudioSyncPauseCause;
    serde_json::json!({ "server": server, "instance": instance.to_string(), "sequence": observation.sequence.to_string(),
        "paused": observation.paused, "cause": observation.cause.map(|cause| match cause {
            StudioSyncPauseCause::Background => "background", StudioSyncPauseCause::Incoming => "incoming"
        }), "detail": observation.detail })
}

#[tauri::command]
pub(crate) async fn studio_list(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
) -> Result<Option<Value>, String> {
    invoke(
        &state,
        server,
        StudioRequest::Read {
            target: StudioTarget::Index {
                channel: channel_id(&channel)?,
            },
        },
    )
    .await
}
#[tauri::command]
pub(crate) async fn studio_read(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
    object: String,
    object_kind: Option<String>,
) -> Result<Option<Value>, String> {
    invoke(
        &state,
        server,
        StudioRequest::Read {
            target: recovery::target_with_kind(&channel, Some(&object), object_kind.as_deref())?,
        },
    )
    .await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn studio_create(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
    object: String,
    nonce: String,
    title: String,
    created_at_ms: u64,
    object_kind: Option<String>,
) -> Result<Option<Value>, String> {
    let target = recovery::target_with_kind(&channel, Some(&object), object_kind.as_deref())?;
    let nonce = id(&nonce)?;
    let request = match target {
        StudioTarget::Flipnote { channel, object } => StudioRequest::Create {
            channel,
            object,
            nonce,
            title,
            ts: created_at_ms,
        },
        StudioTarget::Score { channel, object } => StudioRequest::CreateScore {
            channel,
            object,
            nonce,
            title,
            ts: created_at_ms,
        },
        StudioTarget::Index { .. } => unreachable!("create always names an object"),
    };
    invoke(&state, server, request).await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn studio_apply(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
    object: String,
    epoch_id: String,
    nonce: String,
    body: String,
    object_kind: Option<String>,
) -> Result<Option<Value>, String> {
    invoke(
        &state,
        server,
        apply_request_with_kind(
            &channel,
            Some(&object),
            object_kind.as_deref(),
            &epoch_id,
            &nonce,
            body,
        )?,
    )
    .await
}
#[tauri::command]
pub(crate) async fn studio_apply_index(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
    epoch_id: String,
    nonce: String,
    body: String,
) -> Result<Option<Value>, String> {
    invoke(
        &state,
        server,
        apply_request(&channel, None, &epoch_id, &nonce, body)?,
    )
    .await
}

/// One renderer-supplied member of a batched Score Apply; the same shape a lone Apply sends.
#[derive(serde::Deserialize)]
pub(crate) struct StudioBatchOperationArgs {
    nonce: String,
    body: String,
}

/// Several Score edits as one actor visit (`StudioRequest::ApplyBatch`). The count is bounded
/// before any body is decoded, and every body meets the same per-operation cap as `studio_apply`;
/// `validate()` then applies the batch's own byte bound, nonce distinctness and Score-only rule.
fn apply_batch_request(
    channel: &str,
    object: &str,
    object_kind: Option<&str>,
    epoch_id: &str,
    operations: Vec<StudioBatchOperationArgs>,
) -> Result<StudioRequest, String> {
    use catcoms_app::studio::{StudioBatchOperation, STUDIO_BATCH_MAX_OPERATIONS};
    if operations.is_empty() || operations.len() > STUDIO_BATCH_MAX_OPERATIONS {
        return Err(format!(
            "batched Apply holds 1 to {STUDIO_BATCH_MAX_OPERATIONS} operations"
        ));
    }
    let target = recovery::target_with_kind(channel, Some(object), object_kind)?;
    let operations = operations
        .into_iter()
        .map(|operation| {
            if operation.body.len() > 64 * 1024 {
                return Err("Studio body exceeds 64 KiB".to_string());
            }
            Ok(StudioBatchOperation {
                nonce: id(&operation.nonce)?,
                body: operation.body.into_bytes(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let request = StudioRequest::ApplyBatch {
        target,
        epoch_id: u128::from_be_bytes(id(epoch_id)?),
        operations,
    };
    request.validate().map_err(|e| e.to_string())?;
    Ok(request)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn studio_apply_batch(
    state: State<'_, AppState>,
    server: u64,
    channel: String,
    object: String,
    epoch_id: String,
    object_kind: Option<String>,
    operations: Vec<StudioBatchOperationArgs>,
) -> Result<Option<Value>, String> {
    invoke(
        &state,
        server,
        apply_batch_request(
            &channel,
            &object,
            object_kind.as_deref(),
            &epoch_id,
            operations,
        )?,
    )
    .await
}

// This bridge representation intentionally retains all conflict/deletion/overflow evidence.
// It is not the old fixture's lossy root or a synthetic "settled" label. Expiry is discriminated:
// absent, never and timestamp zero remain three different values at this boundary.
fn expiry(v: StudioExpiry) -> Value {
    match v {
        StudioExpiry::Unrecorded => json!({"kind":"unrecorded"}),
        StudioExpiry::Never => json!({"kind":"never"}),
        StudioExpiry::At(ms) => json!({"kind":"at", "ms":ms}),
    }
}
fn isource(v: &IndexSource) -> Value {
    json!({"opId":hex::encode(v.op_id),"author":v.author.to_string(),"nonce":hex::encode(v.nonce)})
}
fn fsource(v: &FrameSource) -> Value {
    json!({"opId":hex::encode(v.op_id),"author":v.author.to_string(),"nonce":hex::encode(v.nonce),"ts":v.ts})
}
fn ireg<T>(v: &IndexRegister<T>, f: impl Fn(&T) -> Value) -> Value {
    let value = |v: &IndexValue<T>| json!({"value":f(&v.value),"source":isource(&v.source)});
    json!({"selected":value(&v.selected),"conflicts":v.conflicts.iter().map(value).collect::<Vec<_>>()})
}
fn freg<T>(v: &FrameRegister<T>, f: impl Fn(&T) -> Value) -> Value {
    let value = |v: &FrameValue<T>| json!({"value":f(&v.value),"source":fsource(&v.source)});
    json!({"selected":value(&v.selected),"conflicts":v.conflicts.iter().map(value).collect::<Vec<_>>()})
}
fn objects(v: &std::collections::BTreeMap<[u8; 16], IndexEntry>) -> Value {
    Value::Object(v.iter().map(|(id,e)| (hex::encode(id), json!({
        "creations":e.creations.iter().map(|v| json!({"source":isource(&v.source),"value":{
            "kind":match v.value.kind { StudioKind::Flipnote=>"flipnote",StudioKind::Score=>"score" },
            "title":v.value.title,"createdBy":v.value.created_by.to_string(),"ts":v.value.ts,"expiry":expiry(v.value.expiry)
        }})).collect::<Vec<_>>(),"title":ireg(&e.title,|v|json!(v)),"expiry":ireg(&e.expiry,|v|expiry(*v))
    }))).collect())
}
fn blob(v: &FrameBlob) -> Value {
    json!({"cid":hex::encode(v.cid),"bytes":v.bytes})
}
fn read_view(read: StudioRead) -> Result<Value, String> {
    match read {
        StudioRead::Document(document) => view(document),
        StudioRead::AwaitingTenureReceipt(preview) => preview.inspect(|epoch_id, projection| {
            bounded_view(json!({
                "v": 1, "epochId": format!("{epoch_id:032x}"),
                "epoch": projection.epoch().to_string(),
                "channel": u128::from_be_bytes(projection.channel()).to_string(),
                "group": hex::encode(&projection.document().server_id),
                "provisional": true, "awaitingTenureReceipt": true,
                "content": projection_content(projection)?,
            }))
        })?,
    }
}

pub(crate) fn view(v: StudioView) -> Result<Value, String> {
    let content = projection_content(&v.projection)?;
    let value = json!({"v":1,"epochId":format!("{:032x}",v.epoch_id),"epoch":v.epoch.to_string(),
        "channel":u128::from_be_bytes(v.projection.channel()).to_string(),"group":hex::encode(&v.projection.document().server_id),"publication":"local", "provisional":true,
        "phase":match v.phase {EpochPhase::Open=>"open",EpochPhase::Closing=>"closing",EpochPhase::Settled=>"settled",EpochPhase::Fault=>"fault"},"content":content});
    bounded_view(value)
}
fn projection_content(projection: &StudioProjection) -> Result<Value, String> {
    Ok(match projection {
        StudioProjection::Index(p) => {
            json!({"kind":"index","objects":objects(&p.objects),"overflow":objects(&p.overflow),
            "deletedObjects":objects(&p.deleted_objects),"tombstones":p.tombstones.iter().map(|(id,vs)|(hex::encode(id),vs.iter().map(isource).collect::<Vec<_>>())).collect::<std::collections::BTreeMap<_,_>>() })
        }
        StudioProjection::Flipnote(p) => {
            let mut content = json!({"kind":"flipnote","title":p.title.as_ref().map(|v|freg(v,|v|json!(v))),"fps":p.fps.as_ref().map(|v|freg(v,|v|json!(v))),
            "timeline":p.timeline.iter().map(hex::encode).collect::<Vec<_>>(),"declaredFrameBytes":p.declared_frame_bytes,
            "overCap":p.over_cap.iter().map(|(id,v)|(hex::encode(id),json!({"count":v.count,"bytes":v.bytes}))).collect::<std::collections::BTreeMap<_,_>>(),
            "tombstones":p.tombstones.iter().map(|(id,vs)|(hex::encode(id),vs.iter().map(fsource).collect::<Vec<_>>())).collect::<std::collections::BTreeMap<_,_>>(),
            "frames":p.frames.iter().map(|(id,e)|(hex::encode(id),json!({"pixels":freg(&e.pixels,blob),"insertions":e.insertions.iter().map(|v| json!({
                "source":fsource(&v.source),"value":{"checkpoint":v.value.checkpoint,"after":v.value.after.map(hex::encode),"anchor":v.value.anchor.map(hex::encode),"before":v.value.before.map(hex::encode),"blob":blob(&v.value.blob)}
            })).collect::<Vec<_>>()}))).collect::<std::collections::BTreeMap<_,_>>() });
            // Remote edits and checkpoint seeds can already contain sound. Ordinary, preview,
            // draft and recovery readers share this converter: none may silently strip it.
            // Omit only genuinely absent evidence, preserving the legacy art-only shape.
            if !p.sound.records.is_empty() {
                content["sound"] = frame_sound_content(p)?;
            }
            content
        }
        // This diagnostic family is explicit even before score command activation. Never
        // flatten a removal into the AM selected value or discard losing source provenance.
        StudioProjection::Score(p) => {
            let ready = p.readiness().map_err(|e| e.to_string())?;
            let cell = |v: &ScoreCell| match v {
                ScoreCell::Note { patch, len, volume } => {
                    let mut value = json!({"k":"n","p":hex::encode(patch)});
                    if let Some(len) = len {
                        value["len"] = json!(len);
                    }
                    // Absent means full level; the renderer must not read a missing key as 0.
                    if let Some(volume) = volume {
                        value["vol"] = json!(volume);
                    }
                    value
                }
                ScoreCell::Drum { pad } => json!({"k":"d","pad":pad}),
            };
            let issues = |v: &ScoreCellIssues| json!({"count":v.count,"extent":v.extent,"recipe":v.recipe,"overlap":v.overlap,"conflict":v.conflict});
            let mut content = json!({"kind":"score","title":p.title.as_ref().map(|v|ireg(v,|v|json!(v))),
                "bpm":p.bpm.as_ref().map(|v|ireg(v,|v|json!(v))),"bpb":p.bpb.as_ref().map(|v|ireg(v,|v|json!(v))),
                "steps":p.steps.as_ref().map(|v|ireg(v,|v|json!(v))),
                "cells":p.cells.iter().map(|((step,row),slot)|(format!("{step}:{row}"),json!({"removed":slot.removed(),"register":ireg(&slot.register,|v|json!(v.as_ref().map(cell)))}))).collect::<std::collections::BTreeMap<_,_>>(),
                "patches":p.patches.iter().map(|(id,slot)|(hex::encode(id),json!({"removed":slot.removed(),"register":ireg(&slot.register,|v|json!(v.as_ref().map(|v|v.value())))}))).collect::<std::collections::BTreeMap<_,_>>(),
                "readiness":{"headerConflicts":ready.header_conflicts,
                    "cells":ready.cells.iter().map(|((step,row),v)|(format!("{step}:{row}"),issues(v))).collect::<std::collections::BTreeMap<_,_>>(),
                    "patches":ready.patches.iter().map(|(id,v)|(hex::encode(id),json!({"count":v.count,"conflict":v.conflict}))).collect::<std::collections::BTreeMap<_,_>>()}});
            // Layered notes (docs/design-score-layers.md section 4) are ADD WINS: `cleared` is
            // "no live value", never the removal-wins `removed`. Both `layers` and
            // `readiness.layers` appear exactly when layer slots exist (the latter possibly `{}`),
            // so a score without layers keeps the exact DTO older renderers parse. Keys are
            // `"S:R/L"` with `L` = `d` or the 64-hex sound id; registers use the cells' shape and
            // the renderer's shared evidence bound, which the projection's own bound covers.
            if !p.layers.is_empty() {
                content["layers"] = json!(p
                    .layers
                    .iter()
                    .map(|((step, row, layer), slot)| {
                        (
                            format!("{step}:{row}/{}", layer.key()),
                            json!({"cleared":slot.cleared(),"register":ireg(slot.register(),|v|json!(v.as_ref().map(cell)))}),
                        )
                    })
                    .collect::<std::collections::BTreeMap<_, _>>());
                content["readiness"]["layers"] = json!(ready
                    .layers
                    .iter()
                    .map(|((step, row, layer), v)| (
                        format!("{step}:{row}/{}", layer.key()),
                        issues(v)
                    ))
                    .collect::<std::collections::BTreeMap<_, _>>());
            }
            content
        }
    })
}

fn frame_sound_content(p: &FlipnoteFrameProjection) -> Result<Value, String> {
    // Measure/validate the complete retained sound set before allocating a JSON expansion.
    let ready = p.sound_readiness().map_err(|e| e.to_string())?;
    let value = |v: &FrameValue<FlipnoteOp>| -> Result<Value, String> {
        let body: Value = serde_json::from_slice(&v.value.encode().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(json!({"value":body,"source":fsource(&v.source)}))
    };
    let records = p.sound.records.iter().map(|(key,r)| -> Result<_,String> {
        Ok((key.clone(),json!({"selected":value(&r.selected)?,"conflicts":r.conflicts.iter().map(&value).collect::<Result<Vec<_>,_>>()?})))
    }).collect::<Result<std::collections::BTreeMap<_,_>,_>>()?;
    Ok(json!({"records":records,"readiness":{
        "sfxOverflow":ready.sfx_overflow.iter().map(hex::encode).collect::<Vec<_>>(),
        "patchOverflow":ready.patch_overflow.iter().map(hex::encode).collect::<Vec<_>>(),
        "exportOverflow":ready.export_overflow.iter().map(hex::encode).collect::<Vec<_>>(),
        "missingFrames":ready.missing_frames.iter().map(hex::encode).collect::<Vec<_>>(),
        "missingPatches":ready.missing_patches.iter().map(hex::encode).collect::<Vec<_>>(),
        "conflicts":ready.conflicts,
    }}))
}
const MAX_STUDIO_VIEW_BYTES: usize = 32 * 1024 * 1024;
fn bounded_view(value: Value) -> Result<Value, String> {
    check_view_size(&value, MAX_STUDIO_VIEW_BYTES)?;
    Ok(value)
}
fn check_view_size(value: &Value, limit: usize) -> Result<(), String> {
    struct Counter {
        used: usize,
        limit: usize,
    }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let next = self
                .used
                .checked_add(bytes.len())
                .filter(|n| *n <= self.limit)
                .ok_or_else(|| std::io::Error::other("Studio view exceeds IPC limit"))?;
            self.used = next;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Counter { used: 0, limit }, value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
