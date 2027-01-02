//! Native text factory entry for the isolated Chat V2 preview.
//! The warm fixture uses this SAME synchronous router and authentication flow;
//! its trusted Rust policy selects implementation, never grants authority.
use super::*;
use catcoms_app::store::{
    NativeTextHistoryResponseBudget, NativeTextVaultAuthenticationCheck, NativeUiInvocationBudget,
};
use tauri::ipc::{Invoke, InvokeBody};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[cfg(any(windows, target_os = "linux"))]
mod archive;
mod boot;
mod boot_lifetime;
mod connected;
pub(super) mod continuity;
pub(super) mod copy_receipts;
#[cfg(any(windows, target_os = "linux"))]
mod departure;
pub(super) mod files;
mod founding;
mod history;
mod invite_mint;
mod invite_preview;
mod joining;
mod listing;
mod membership;
mod receiving;
mod rejoin;
pub(super) mod retirement;
mod sending;
pub(super) mod sources;
mod studio_peers;
#[cfg(test)]
mod tests;
pub(super) mod ui_state;
mod workspace_delivery;
mod workspace_peer;

// This branch has its own installer and vault identifier for live testing.
const ENABLED: bool = true;
const MAX_SECRET: usize = 4096;
type Task = std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

#[cfg(test)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ReviewLayoutFixture {
    #[default]
    Normal,
    BeforeReceiver,
    LinkedRejoin,
}

pub(super) struct Registry {
    pub(super) selected: bool,
    inflight: Arc<Semaphore>,
    removed_post_checks: Arc<Semaphore>,
    founder_route_requests: Arc<Semaphore>,
    studio_requests: Arc<Semaphore>,
    pixel_visit: StdMutex<Option<server_table::StudioPixelVisit>>,
    // A remote preview can wait for several network windows after releasing its member turn.
    file_reads: Arc<Semaphore>,
    #[cfg(test)]
    mint_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    founder_route_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    share_prepare_busy: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    interrupt_pixel_receipt: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    studio_read_preparations: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pixel_disk_probe: StdMutex<Option<Arc<tests::BlockingIoBarrier>>>,
    #[cfg(test)]
    share_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    connect_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    remove_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    list_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    review_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    profile_save_reply_probe: StdMutex<Option<Arc<tests::MembershipReplyProbe>>>,
    #[cfg(test)]
    profile_save_wakes: AtomicU64,
    #[cfg(test)]
    profile_receive_probe: StdMutex<Option<Arc<tests::ProfileReceiveProbe>>>,
    bootstrap: Arc<StdMutex<Option<boot::Bootstrap>>>,
    retired_authorized: Arc<AtomicU64>,
    retired_lock_requested: Arc<AtomicBool>,
    rejoin_files: rejoin::files::Lane,
    #[cfg(any(windows, target_os = "linux"))]
    departure: departure::Lane,
    #[cfg(any(windows, target_os = "linux"))]
    archive: archive::Slot,
    #[cfg(all(test, any(windows, target_os = "linux")))]
    archive_before_install: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(all(test, any(windows, target_os = "linux")))]
    archive_before_reply: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(all(test, any(windows, target_os = "linux")))]
    departure_before_admission: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(all(test, any(windows, target_os = "linux")))]
    departure_after_admission: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    rejoin_operation: Arc<boot_lifetime::Control>,
    #[cfg(test)]
    rejoin_file_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    rejoin_network_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    ui_budget: NativeUiInvocationBudget,
    history_budget: NativeTextHistoryResponseBudget,
    held_review_cursor: StdMutex<Option<history::held_posts::Cursor>>,
    listing: listing::Policy,
    #[cfg(test)]
    listing_reply_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    listing_drop_watch: StdMutex<Option<Arc<listing::DropWatch>>>,
    #[cfg(test)]
    history_drop_watch: StdMutex<Option<Arc<history::DropWatch>>>,
    #[cfg(test)]
    history_capture_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    join_startup_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    review_layout_fixture: StdMutex<ReviewLayoutFixture>,
    #[cfg(test)]
    join_history_receive_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    join_history_reply_probe: StdMutex<Option<Arc<tests::HistoryReplyProbe>>>,
    #[cfg(test)]
    copy_reply_probe: StdMutex<Option<Arc<copy_receipts::OpenProbe>>>,
    #[cfg(test)]
    founder_exact_history_request: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    join_history_staging_wait: tokio::sync::Notify,
    #[cfg(test)]
    join_startup_busy: tokio::sync::Notify,
    #[cfg(test)]
    join_startup_table_busy: tokio::sync::Notify,
    #[cfg(test)]
    join_dependency_ingress_busy: tokio::sync::Notify,
    #[cfg(test)]
    join_dependency_transport_busy: tokio::sync::Notify,
    #[cfg(test)]
    join_dependency_reopen_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    join_dependency_reopen_pending: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    #[cfg(test)]
    reconnect_probe: StdMutex<Option<Arc<tests::ReconnectProbe>>>,
    #[cfg(test)]
    founder_archive_probe: StdMutex<Option<Arc<tests::FounderArchiveProbe>>>,
    #[cfg(test)]
    join_dependency_pending: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    #[cfg(test)]
    join_dependency_table_busy: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    #[cfg(test)]
    join_governing_start: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    join_discovery_turn_probe: StdMutex<Option<Arc<tests::DiscoveryTurnProbe>>>,
    #[cfg(test)]
    first_join_refusal: StdMutex<Option<Arc<tests::FirstJoinRefusalProbe>>>,
    #[cfg(test)]
    founder_join_capture_probe: StdMutex<Option<Arc<tests::FounderJoinCaptureProbe>>>,
    #[cfg(test)]
    founder_join_continuation_probe: StdMutex<Option<Arc<tests::FounderJoinContinuationProbe>>>,
    #[cfg(test)]
    founder_join_recovery_probe: StdMutex<Option<Arc<tests::FounderJoinRecoveryProbe>>>,
    #[cfg(test)]
    join_governing_apply_probe: StdMutex<Option<Arc<tests::GoverningApplyProbe>>>,
    #[cfg(test)]
    join_governing_pending: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    #[cfg(test)]
    join_governing_table_busy: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    #[cfg(test)]
    publication_turn_probe: StdMutex<Option<Arc<tests::PublicationTurnProbe>>>,
    #[cfg(test)]
    join_publication_idle_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    founder_publication_idle_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    pub(super) ui_state: ui_state::Controller,
    retirement: retirement::Coalescer,
    pub(super) preludes: Arc<retirement::Prelude>,
    sources: sources::Controller,
    #[cfg(test)]
    directory: Option<PathBuf>,
    #[cfg(test)]
    final_edge: Option<Arc<tests::AdmissionBarrier>>,
    #[cfg(test)]
    boot_return_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    source_work_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    source_work_waiting: tokio::sync::Notify,
    #[cfg(test)]
    found_publication_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    /// Hold a real creation just before the named setup step.
    #[cfg(test)]
    found_step_edge: StdMutex<Option<(&'static str, Arc<tests::AdmissionBarrier>)>>,
    #[cfg(test)]
    found_setup_busy: StdMutex<Option<Arc<tokio::sync::Notify>>>,
    #[cfg(test)]
    founder_workers_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    founder_startup_probe: StdMutex<Option<Arc<tests::FounderStartupProbe>>>,
    #[cfg(test)]
    founder_governing_reply_probe: StdMutex<Option<Arc<tests::FounderGoverningReplyProbe>>>,
    #[cfg(test)]
    founder_ingress_ready: tokio::sync::Notify,
    #[cfg(test)]
    founder_receive_busy: tokio::sync::Notify,
    #[cfg(test)]
    text_reply_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    invite_preview_now: AtomicU64,
    #[cfg(test)]
    send_final_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    /// After a save and before its receipt is read back.
    #[cfg(test)]
    send_receipt_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    send_preparation_busy: tokio::sync::Notify,
    #[cfg(test)]
    send_io_edge: StdMutex<Option<Arc<tests::BlockingIoBarrier>>>,
    #[cfg(test)]
    source_retirement_waiting: tokio::sync::Notify,
    #[cfg(test)]
    reply_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    retirement_queue: StdMutex<Option<Arc<StdMutex<Vec<Task>>>>>,
    #[cfg(test)]
    retirement_enqueued: tokio::sync::Notify,
    #[cfg(test)]
    pub(super) lock_prelude_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    pub(super) lock_commit_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
    #[cfg(test)]
    panic_retirement_publication: AtomicBool,
    #[cfg(test)]
    pub(super) unlock_commit_wait: tokio::sync::Notify,
    #[cfg(test)]
    ticket_edge: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
}
impl Default for Registry {
    fn default() -> Self {
        use catcoms_app::store::CriticalCatalogReadPool;
        let retirement = retirement::Coalescer::default();
        let preludes = retirement.prelude();
        let ui_budget = NativeUiInvocationBudget::new(
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity())
                .expect("fixed native UI policy"),
        )
        .expect("fixed native UI capacity");
        let ui_state =
            ui_state::Controller::new(ui_budget.prepare().expect("UI-state control payment"));
        let sources = sources::Controller::new(
            ui_budget
                .prepare()
                .expect("source lifecycle control payment"),
        );
        let history_budget = NativeTextHistoryResponseBudget::new(
            CriticalCatalogReadPool::new(NativeTextHistoryResponseBudget::required_capacity())
                .expect("fixed history response policy"),
        )
        .expect("fixed history response capacity");
        let rejoin_operation = boot_lifetime::Control::new(
            ui_budget
                .prepare()
                .expect("rejoin operation control payment"),
        );
        Self {
            selected: false,
            inflight: Arc::new(Semaphore::new(1)),
            removed_post_checks: Arc::new(Semaphore::new(1)),
            founder_route_requests: Arc::new(Semaphore::new(1)),
            studio_requests: Arc::new(Semaphore::new(1)),
            pixel_visit: Default::default(),
            file_reads: Arc::new(Semaphore::new(1)),
            #[cfg(test)]
            mint_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_route_edge: StdMutex::new(None),
            #[cfg(test)]
            share_prepare_busy: StdMutex::new(None),
            #[cfg(test)]
            interrupt_pixel_receipt: Default::default(),
            #[cfg(test)]
            studio_read_preparations: Default::default(),
            #[cfg(test)]
            pixel_disk_probe: StdMutex::new(None),
            #[cfg(test)]
            share_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            connect_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            remove_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            list_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            review_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            profile_save_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            profile_save_wakes: AtomicU64::new(0),
            #[cfg(test)]
            profile_receive_probe: StdMutex::new(None),
            bootstrap: Arc::new(StdMutex::new(Some(boot::Bootstrap::Fresh))),
            retired_authorized: Arc::new(AtomicU64::new(0)),
            retired_lock_requested: Arc::new(AtomicBool::new(true)),
            rejoin_files: rejoin::files::Lane::default(),
            #[cfg(any(windows, target_os = "linux"))]
            departure: departure::Lane::default(),
            #[cfg(any(windows, target_os = "linux"))]
            archive: archive::Slot::default(),
            #[cfg(all(test, any(windows, target_os = "linux")))]
            archive_before_install: StdMutex::new(None),
            #[cfg(all(test, any(windows, target_os = "linux")))]
            archive_before_reply: StdMutex::new(None),
            #[cfg(all(test, any(windows, target_os = "linux")))]
            departure_before_admission: StdMutex::new(None),
            #[cfg(all(test, any(windows, target_os = "linux")))]
            departure_after_admission: StdMutex::new(None),
            rejoin_operation,
            #[cfg(test)]
            rejoin_file_edge: StdMutex::new(None),
            #[cfg(test)]
            rejoin_network_edge: StdMutex::new(None),
            ui_budget,
            history_budget,
            held_review_cursor: StdMutex::new(None),
            listing: listing::Policy::default(),
            #[cfg(test)]
            listing_reply_edge: StdMutex::new(None),
            #[cfg(test)]
            listing_drop_watch: StdMutex::new(None),
            #[cfg(test)]
            history_drop_watch: StdMutex::new(None),
            #[cfg(test)]
            history_capture_edge: StdMutex::new(None),
            #[cfg(test)]
            join_startup_edge: StdMutex::new(None),
            #[cfg(test)]
            review_layout_fixture: StdMutex::new(ReviewLayoutFixture::default()),
            #[cfg(test)]
            join_history_receive_edge: StdMutex::new(None),
            #[cfg(test)]
            join_history_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            copy_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_exact_history_request: StdMutex::new(None),
            #[cfg(test)]
            join_history_staging_wait: tokio::sync::Notify::new(),
            #[cfg(test)]
            join_startup_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            join_startup_table_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            join_dependency_ingress_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            join_dependency_transport_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            join_dependency_reopen_edge: StdMutex::new(None),
            #[cfg(test)]
            join_dependency_reopen_pending: StdMutex::new(None),
            #[cfg(test)]
            reconnect_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_archive_probe: StdMutex::new(None),
            #[cfg(test)]
            join_dependency_pending: StdMutex::new(None),
            #[cfg(test)]
            join_dependency_table_busy: StdMutex::new(None),
            #[cfg(test)]
            join_governing_start: StdMutex::new(None),
            #[cfg(test)]
            join_discovery_turn_probe: StdMutex::new(None),
            #[cfg(test)]
            first_join_refusal: StdMutex::new(None),
            #[cfg(test)]
            founder_join_capture_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_join_continuation_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_join_recovery_probe: StdMutex::new(None),
            #[cfg(test)]
            join_governing_apply_probe: StdMutex::new(None),
            #[cfg(test)]
            join_governing_pending: StdMutex::new(None),
            #[cfg(test)]
            join_governing_table_busy: StdMutex::new(None),
            #[cfg(test)]
            publication_turn_probe: StdMutex::new(None),
            #[cfg(test)]
            join_publication_idle_edge: StdMutex::new(None),
            #[cfg(test)]
            founder_publication_idle_edge: StdMutex::new(None),
            ui_state,
            retirement,
            preludes,
            sources,
            #[cfg(test)]
            directory: None,
            #[cfg(test)]
            final_edge: None,
            #[cfg(test)]
            boot_return_edge: StdMutex::new(None),
            #[cfg(test)]
            source_work_edge: StdMutex::new(None),
            #[cfg(test)]
            source_work_waiting: tokio::sync::Notify::new(),
            #[cfg(test)]
            found_publication_edge: StdMutex::new(None),
            #[cfg(test)]
            found_step_edge: StdMutex::new(None),
            #[cfg(test)]
            found_setup_busy: StdMutex::new(None),
            #[cfg(test)]
            founder_workers_edge: StdMutex::new(None),
            #[cfg(test)]
            founder_startup_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_governing_reply_probe: StdMutex::new(None),
            #[cfg(test)]
            founder_ingress_ready: tokio::sync::Notify::new(),
            #[cfg(test)]
            founder_receive_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            text_reply_edge: StdMutex::new(None),
            #[cfg(test)]
            invite_preview_now: AtomicU64::new(0),
            #[cfg(test)]
            send_final_edge: StdMutex::new(None),
            #[cfg(test)]
            send_receipt_edge: StdMutex::new(None),
            #[cfg(test)]
            send_preparation_busy: tokio::sync::Notify::new(),
            #[cfg(test)]
            send_io_edge: StdMutex::new(None),
            #[cfg(test)]
            source_retirement_waiting: tokio::sync::Notify::new(),
            #[cfg(test)]
            reply_edge: StdMutex::new(None),
            #[cfg(test)]
            retirement_queue: StdMutex::new(None),
            #[cfg(test)]
            retirement_enqueued: tokio::sync::Notify::new(),
            #[cfg(test)]
            lock_prelude_edge: StdMutex::new(None),
            #[cfg(test)]
            lock_commit_edge: StdMutex::new(None),
            #[cfg(test)]
            panic_retirement_publication: AtomicBool::new(false),
            #[cfg(test)]
            unlock_commit_wait: tokio::sync::Notify::new(),
            #[cfg(test)]
            ticket_edge: StdMutex::new(None),
        }
    }
}

impl Registry {
    pub(super) fn lock_retired_ui(&self) {
        self.retired_lock_requested.store(true, Ordering::SeqCst);
    }
}

pub(super) fn retired_ui_current(state: &AppState, generation: u64) -> bool {
    !state
        .native_text
        .retired_lock_requested
        .load(Ordering::SeqCst)
        && state.native_text.retired_authorized.load(Ordering::SeqCst) == generation
        && state.ui_session_generation.load(Ordering::SeqCst) == generation
        && !state.native_text.sources.is_closing_cached()
}

fn startup_atoms(state: &AppState) -> boot::Atoms {
    (
        (
            state.ui_session_generation.clone(),
            state.ui_authorized_generation.clone(),
            state.session_lock_requested.clone(),
        ),
        (
            state.native_text.retired_authorized.clone(),
            state.native_text.retired_lock_requested.clone(),
        ),
    )
}

struct Captured {
    generation: u64,
    lifetime: Arc<boot_lifetime::Control>,
    secret: Zeroizing<Vec<u8>>,
    _permit: OwnedSemaphorePermit,
}

fn arguments(payload: &InvokeBody, generation: u64) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    let InvokeBody::Json(value) = payload else {
        return Err("Invalid unlock request.");
    };
    let object = value.as_object().ok_or("Invalid unlock request.")?;
    if object.len() > 3
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "passphrase" | "expectedUiGeneration" | "trace"
            )
        })
    {
        return Err("Invalid unlock request.");
    }
    let supplied = object
        .get("expectedUiGeneration")
        .and_then(serde_json::Value::as_str)
        .ok_or("Missing lock generation.")?;
    if parse_unlock_generation(supplied)? != generation {
        return Err("Unlock was superseded. Try again.");
    }
    let secret = object
        .get("passphrase")
        .and_then(serde_json::Value::as_str)
        .ok_or("Missing secret.")?;
    if secret.is_empty() {
        return Err("Enter your vault secret.");
    }
    if secret.len() > MAX_SECRET {
        return Err("The secret is too long.");
    }
    if object
        .get("trace")
        .is_some_and(|trace| !trace.is_null() && trace.as_str().is_none_or(|v| v.len() > 128))
    {
        return Err("Invalid unlock request.");
    }
    Ok(Zeroizing::new(secret.as_bytes().to_vec()))
}

/// Trusted startup initialization, before manage(), captures or any task. Zero
/// remains Root's unauthenticated marker. Never normalize a captured invoke to
/// a new generation in the router or its asynchronous continuation.
pub(super) fn initial_state() -> AppState {
    initial_state_selected(ENABLED)
}
fn initial_state_selected(enabled: bool) -> AppState {
    let mut state = AppState::default();
    state.native_text.selected = enabled;
    if enabled {
        state.ui_session_generation.store(1, Ordering::SeqCst);
        state.ui_authorized_generation.store(0, Ordering::SeqCst);
        state.session_lock_requested.store(true, Ordering::SeqCst);
    }
    state
}

pub(super) fn with_commands<R: tauri::Runtime>(
    fallback: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    router(fallback, ENABLED, |task| {
        drop(tauri::async_runtime::spawn(task));
    })
}

// Scheduling is the only test seam. No bool/result replaces window/ACL,
// passphrase, original generation, mounted owner or final authorization checks.
fn router<R: tauri::Runtime>(
    fallback: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
    enabled: bool,
    spawn: impl Fn(Task) + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if enabled && matches!(invoke.message.command(), "get_invite" | "send_dm_invite") {
            invoke
                .resolver
                .reject("Invitations are unavailable in this Chat V2 checkpoint.");
            return true;
        }
        if enabled && invoke.message.command() == "preview_invite" {
            return invite_preview::route(invoke, &spawn);
        }
        if enabled && invoke.message.command() == "join_server" {
            return joining::route(invoke, &spawn);
        }
        if enabled && rejoin::handles(invoke.message.command()) {
            return rejoin::route(invoke, &spawn);
        }
        if enabled && invoke.message.command() == "mint_invite_fresh" {
            return invite_mint::route(invoke, &spawn);
        }
        #[cfg(any(windows, target_os = "linux"))]
        if enabled && invoke.message.command() == departure::COMMAND {
            return departure::route(invoke, &spawn);
        }
        #[cfg(any(windows, target_os = "linux"))]
        if enabled && archive::handles(invoke.message.command()) {
            return archive::route(invoke, &spawn);
        }
        if enabled && membership::handles_studio(invoke.message.command(), invoke.message.payload())
        {
            return membership::route(invoke, &spawn);
        }
        if enabled && membership::handles(invoke.message.command()) {
            return membership::route(invoke, &spawn);
        }
        if enabled
            && matches!(
                invoke.message.command(),
                "lock_session" | "close_vault_window"
            )
        {
            return ui_state::snapshots::route(invoke, &spawn);
        }
        if enabled && matches!(invoke.message.command(), "get_ui_state" | "save_ui_state") {
            return ui_state::route(invoke, &spawn);
        }
        if enabled && invoke.message.command() == "found_server" {
            return founding::route(invoke, &spawn);
        }
        if enabled
            && matches!(
                invoke.message.command(),
                "send_message" | "edit_message" | "delete_message"
            )
        {
            return sending::route(invoke, &spawn);
        }
        if enabled && invoke.message.command() == "get_message_page" {
            return history::route(invoke, &spawn);
        }
        if enabled && invoke.message.command() == "resume_session" {
            return listing::route(invoke, &spawn);
        }
        if !enabled || invoke.message.command() != "unlock" {
            return fallback(invoke);
        }
        if invoke.acl.is_none()
            || invoke.message.webview_ref().label() != "main"
            || invoke.message.webview_ref().window().label() != "main"
        {
            invoke
                .resolver
                .reject("Unlock is not authorized from this window.");
            return true;
        }
        let app = invoke.message.webview_ref().app_handle().clone();
        let captured = {
            let state = app.state::<AppState>();
            // BEFORE parsing or scheduling: a completely unpolled old invoke
            // cannot adopt the authorization of a subsequent lock/unlock cycle.
            let generation = state.ui_session_generation.load(Ordering::SeqCst);
            let lifetime = state.native_text.sources.boot.clone();
            let captured = state
                .native_text
                .inflight
                .clone()
                .try_acquire_owned()
                .map_err(|_| "Unlock is already running.")
                .and_then(|permit| {
                    arguments(invoke.message.payload(), generation).map(|secret| Captured {
                        generation,
                        lifetime,
                        secret,
                        _permit: permit,
                    })
                });
            match captured {
                Ok(captured) => captured,
                Err(error) => {
                    invoke.resolver.reject(error);
                    return true;
                }
            }
        };
        let directory = {
            #[cfg(test)]
            let override_path = app.state::<AppState>().native_text.directory.clone();
            #[cfg(not(test))]
            let override_path: Option<PathBuf> = None;
            match override_path
                .map(Ok)
                .unwrap_or_else(|| app.path().app_data_dir().map(|p| p.join("vault")))
            {
                Ok(directory) => directory,
                Err(_) => {
                    invoke.resolver.reject("Could not locate the vault.");
                    return true;
                }
            }
        };
        let resolver = invoke.resolver;
        drop(invoke.message); // retain only one bounded secret, never arbitrary JSON
        spawn(Box::pin(async move {
            let state = app.state::<AppState>();
            let mut notice = None;
            let mut original_error = false;
            let mut result = match execute(&state, &captured, directory, &mut notice).await {
                Ok(authentication) => {
                    if !authentication.is_retired_mount_data() {
                        connected::start_current(
                            &app,
                            &state,
                            captured.generation,
                            &authentication,
                        )
                        .await;
                    }
                    match state
                        .native_text
                        .listing
                        .prepare(&state.native_text.ui_budget)
                    {
                        Ok(payment) => {
                            listing::snapshot(&state, captured.generation, authentication, payment)
                                .await
                        }
                        Err(error) => Err(error),
                    }
                }
                Err(error) => {
                    original_error = true;
                    Err(error)
                }
            };
            #[cfg(test)]
            {
                let edge = state.native_text.reply_edge.lock().unwrap().clone();
                if let Some(edge) = edge {
                    edge.wait_once().await;
                }
            }
            let mut _retired_notice = None;
            let _commit = state.ui_session_commit.lock().await;
            if state.ui_session_generation.load(Ordering::SeqCst) != captured.generation {
                resolver.reject("Unlock was superseded. Try again.");
            } else {
                // Keep the whole owning output outside these final guards,
                // including through a real callback panic.
                let store = state.store.lock().await;
                let table = state.servers.lock().await;
                let success = result
                    .as_ref()
                    .is_ok_and(|output| output.current(&state, &store, &table));
                match &mut result {
                    Ok(output) if success => resolver.resolve(
                        tauri::ipc::InvokeResponseBody::Json(output.body.take().unwrap()),
                    ),
                    Ok(_) => resolver.reject(listing::STALE),
                    Err(error) => resolver.reject(&*error),
                }
                if notice.as_ref().is_some_and(|n| {
                    n.delivered_by_unlock(original_error, success)
                        && state.native_text.preludes.is_idle_cached()
                        && !state.native_text.sources.is_closing_cached()
                        && state
                            .native_text
                            .ui_state
                            .snapshots
                            .notice_is_current_in_store(&state, n, &store)
                }) && state.ui_session_generation.load(Ordering::SeqCst) == captured.generation
                {
                    _retired_notice = state
                        .native_text
                        .ui_state
                        .snapshots
                        .publish_notice(notice.as_ref().unwrap());
                }
            }
        }));
        true
    }
}

async fn authenticate_mounted(
    state: &AppState,
    secret: &[u8],
    generation: u64,
) -> Result<Option<NativeTextVaultAuthenticationCheck>, String> {
    let deadline = SystemClock.monotonic_ms().saturating_add(2_000);
    let work = loop {
        if state.ui_session_generation.load(Ordering::SeqCst) != generation
            || state.native_text.sources.is_closing_cached()
        {
            return Err("Unlock was superseded. Try again.".into());
        }
        let credit = state
            .native_text
            .ui_budget
            .prepare()
            .map_err(|_| "Vault authentication is busy. Try again.")?;
        let work = {
            let guard = state.store.lock().await;
            match guard.as_ref() {
                None if state.native_text.rejoin_files.has_loan()? => {
                    return Err("Rejoin is still saving its work. Try again.".into());
                }
                None => return Ok(None),
                Some(MountedVault::TextV2(vault)) => vault.prepare_native_authentication(credit),
                Some(MountedVault::TextV2Retired(vault)) => {
                    vault.prepare_native_authentication(credit)
                }
                Some(MountedVault::Legacy(_)) => {
                    return Err("This vault is using the existing chat backend.".into());
                }
            }
        };
        if !work.is_capture_busy_cached() {
            break work;
        }
        // A connected worker can still be returning its original metadata
        // read after the prior UI session closed. No key check has run yet.
        drop(work);
        if SystemClock.monotonic_ms() >= deadline {
            return Err("Vault authentication is busy. Try again.".into());
        }
        SystemClock.sleep(Duration::from_millis(25)).await;
    };
    let secret = Zeroizing::new(secret.to_vec());
    tauri::async_runtime::spawn_blocking(move || work.verify(&secret))
        .await
        .map_err(|_| "Vault authentication failed.")?
        .map(Some)
        .map_err(|_| "Could not unlock the vault.".into())
}

async fn execute(
    state: &AppState,
    captured: &Captured,
    directory: PathBuf,
    notice: &mut Option<ui_state::snapshots::Notice>,
) -> Result<Arc<NativeTextVaultAuthenticationCheck>, String> {
    if !state
        .native_text
        .sources
        .boot
        .same_original(&captured.lifetime)
        || state.native_text.sources.is_closing_cached()
    {
        return Err("This vault is closing. Try closing the window again.".into());
    }
    let _mount = state.vault_mount.lock().await;
    // An older lock can publish this generation before revoking voice state.
    // Snapshot its original ticket only AFTER that mutation prelude ends, but
    // BEFORE KDF/verification, so authentication cannot adopt a later Host.
    state.native_text.preludes.wait_idle().await;
    if state.ui_session_generation.load(Ordering::SeqCst) != captured.generation
        || state.native_text.sources.is_closing_cached()
    {
        return Err("Unlock was superseded. Try again.".into());
    }
    let ticket = voice_runtime(state).session_ticket();
    #[cfg(test)]
    {
        let edge = state.native_text.ticket_edge.lock().unwrap().clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    let mut authentication =
        authenticate_mounted(state, &captured.secret, captured.generation).await?;
    if authentication.is_none() {
        // Count only actual bootstrap/file custody, never the complete unlock
        // task that may later wait for close's prelude while owning vault_mount.
        let boot_end = captured.lifetime.enter().map_err(str::to_string)?;
        let plan = {
            let mut slot = state
                .native_text
                .bootstrap
                .lock()
                .map_err(|_| "Vault startup is unavailable.")?;
            slot.take().ok_or("Vault startup is already running.")?
        };
        let secret = captured.secret.clone();
        let atoms = startup_atoms(state);
        let budget = state.native_text.ui_budget.clone();
        let source_policy = state.native_text.sources.policy();
        let row = boot::NativeRowBudget::capture(state).await;
        // Whole original storage work, outside store/UI/operation guards. A
        // waiter disappearing does not cancel this owned native router task.
        // Construct BEFORE scheduling: an unpolled closure or panic in file
        // work must drop the actual plan before retiring its End too.
        let mut output = BootOutput {
            plan: Some(plan),
            outcome: Ok(()),
            _end: boot_end,
        };
        let result = tauri::async_runtime::spawn_blocking(move || {
            output.outcome = output.plan.as_mut().expect("original boot plan").advance(
                &directory,
                &secret,
                atoms,
                budget,
                source_policy,
                row,
            );
            output
        })
        .await;
        let mut output = match result {
            Ok(result) => result,
            Err(_) => {
                *state
                    .native_text
                    .bootstrap
                    .lock()
                    .map_err(|_| "Vault startup is unavailable.")? = Some(boot::Bootstrap::Failed);
                return Err("Vault startup failed. Its files have been kept.".into());
            }
        };
        #[cfg(test)]
        {
            let edge = state.native_text.boot_return_edge.lock().unwrap().clone();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let mut install_error = None;
        // Own a losing whole pair OUTSIDE Store/controller even on unwind.
        let (mut ready, mut retired) = match output.plan.as_mut().unwrap().take_ready() {
            Some(boot::StartupReady::Active(ready)) => (Some(ready), None),
            Some(boot::StartupReady::Retired(retired)) => (None, Some(retired)),
            None => (None, None),
        };
        {
            let mut store = state.store.lock().await;
            // Pair-install admission linearizes at these final checks while
            // the SAME boot End remains live. Irreversible close fences the
            // controller and waits that End before collecting an admitted pair.
            if state.ui_session_generation.load(Ordering::SeqCst) == captured.generation
                && !state.native_text.sources.is_closing_cached()
                && state.native_text.preludes.is_idle_cached()
            {
                if ready.is_some() {
                    let mut table = state.servers.lock().await;
                    if let Err(error) = state.native_text.sources.install(
                        &mut store,
                        &mut table,
                        &mut ready,
                        &captured.lifetime,
                    ) {
                        install_error = Some(error.to_string());
                    }
                } else if retired.is_some() {
                    let table = state.servers.lock().await;
                    if let Err(error) = state.native_text.sources.install_retired(
                        &mut store,
                        &table,
                        &mut retired,
                        &captured.lifetime,
                    ) {
                        install_error = Some(error.to_string());
                    }
                }
            } else {
                install_error = Some("Unlock was superseded. Try again.".into());
            }
        }
        // Retain an uninstalled pair in the original canonical plan. This move
        // and any destructor are outside Store/controller, including failure.
        if let Some(ready) = ready
            .map(boot::StartupReady::Active)
            .or_else(|| retired.map(boot::StartupReady::Retired))
        {
            *output.plan.as_mut().unwrap() = boot::Bootstrap::Ready(ready);
        }
        {
            let mut slot = state
                .native_text
                .bootstrap
                .lock()
                .map_err(|_| "Vault startup is unavailable.")?;
            if slot.is_some() {
                return Err("The original vault startup changed.".into());
            }
            *slot = output.plan.take(); // None before move, no losing owner Drop here
        }
        let outcome = std::mem::replace(&mut output.outcome, Ok(()));
        drop(output); // returned owning plan transferred; End BEFORE finalizer wait
        if let Some(error) = install_error {
            return Err(error);
        }
        outcome?;
        // Retrying retained metadata work is NOT authentication. Even if a
        // previous correct secret created the plan, THIS caller must verify
        // its own secret against the same completed mounted keystore.
        authentication = authenticate_mounted(state, &captured.secret, captured.generation).await?;
    }
    let authentication = Arc::new(authentication.ok_or("Vault startup did not complete.")?);
    #[cfg(test)]
    if let Some(edge) = &state.native_text.final_edge {
        edge.wait_once().await;
    }
    if authentication.is_retired_mount_data() {
        authorize_retired(state, captured.generation, &authentication).await?;
    } else {
        finalize_unlock_session_with_voice_checked(
            state,
            captured.generation,
            false,
            &ticket,
            || !state.native_text.sources.is_closing_cached() && authentication.is_live_cached(),
            Some(authentication.clone()),
            Some(notice),
        )
        .await?;
    }
    // Preserve THIS actual authenticated association through listing/reply.
    // Looking up a later canonical target could adopt a replacement mount.
    Ok(authentication)
}

async fn authorize_retired(
    state: &AppState,
    generation: u64,
    authentication: &Arc<NativeTextVaultAuthenticationCheck>,
) -> Result<(), String> {
    state.native_text.preludes.wait_idle().await;
    retirement::older_than(state, generation).await?;
    let target = state.native_text.ui_state.canonical_target(authentication);
    let _retired_target;
    let _commit = state.ui_session_commit.lock().await;
    let store = state.store.lock().await;
    let current = || {
        state.native_text.preludes.is_idle_cached()
            && !state.native_text.sources.is_closing_cached()
            && state.ui_session_generation.load(Ordering::SeqCst) == generation
            && matches!(
                store.as_ref(),
                Some(MountedVault::TextV2Retired(vault))
                    if vault.matches_native_authentication_cached(authentication)
            )
    };
    if !current() {
        return Err(listing::STALE.into());
    }
    _retired_target = state.native_text.ui_state.install_target(target);
    // The recovery permit has a separate authorizer. General chat,
    // preferences, media and legacy commands keep the ordinary UI fence.
    state.session_lock_requested.store(true, Ordering::SeqCst);
    state
        .native_text
        .retired_authorized
        .store(generation, Ordering::SeqCst);
    state
        .native_text
        .retired_lock_requested
        .store(false, Ordering::SeqCst);
    if !current() || !retired_ui_current(state, generation) {
        state.native_text.lock_retired_ui();
        return Err(listing::STALE.into());
    }
    Ok(())
}

/// Actual returned bootstrap ownership precedes its file-work End, including
/// an unpolled/lost JoinHandle result. A timer or finished blocking closure
/// alone cannot release a still-returned original facade/partial plan.
struct BootOutput {
    plan: Option<boot::Bootstrap>,
    outcome: Result<(), String>,
    _end: boot_lifetime::End,
}
