//! Native connected request dispatch for the exact mounted row.
mod contact_recovery;
mod discovery;
mod founder_turn;
mod history;

#[cfg(test)]
pub(super) use history::receive_history_inventory;

use super::*;
use catcoms_app::store::{
    NativeTextFounderArchivePeer, NativeTextFounderArchivePeers,
    NativeTextFounderMemberPublication, NativeTextFounderMemberPublicationReceipt,
    NativeTextJoinedDependencyAttachRefusal, NativeTextJoinedDependencyProvider,
    NativeTextJoinedGoverningPollObservation, NativeTextJoinedMemberPublication,
    NativeTextJoinedMemberPublicationReceipt, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberPreparation, NativeUiInvocationMetadata,
    NativeWorkspaceChange, V2MemberSaveRefusal,
};
use catcoms_net::{NativeChatIngressAttachRefusal as AttachFounder, NativeChatJoinRequests};
use catcoms_rt::{NativeChatKeyPurpose, RequestAuthority, RequestCancellation, TransportEvent};
use std::sync::atomic::AtomicBool;

type Preparation = NativeTextMemberPreparation<catcoms_net::MeshService, OsCryptoRng>;
pub(super) type JoinedPreparation = (
    NativeTextJoinedSelectionPreparation<OsCryptoRng>,
    NativeTextJoinedRowSelection,
);

pub(super) enum JoinedCaptureRefusal {
    Busy,
    TableBusy,
    Stale,
}

/// What a `chat-v2-received` notice is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChatNotice {
    Received,
    /// Also wakes the local sound policy.
    LiveCreate,
    /// The state of the user's own message may have changed: its outbox
    /// checkpoint was tried, or a peer confirmed a copy. Marked `own`, so that a
    /// window which has not loaded that row need not look for it among the
    /// received messages.
    Own,
}

pub(super) struct Source {
    generation: u64,
    target: Arc<NativeTextVaultAuthenticationCheck>,
    selection: server_table::NativeSelection,
    instance: u64,
    channel: u128,
    scope: RequestCancellation,
    member_work: Arc<server_table::NativeMemberWork>,
    founder_join: founder_turn::FounderJoinWaiter,
    // Scheduling hint for this original worker pair. Only a checked empty
    // outbox sets it. Saved messages bypass this hint at the native resolver.
    publication_idle: AtomicBool,
    // Distinct gossip losses only reorder this original worker. Nothing
    // survives a row replacement or UI generation change.
    history_loss: std::sync::Mutex<history::HistoryLossHints>,
    pub(super) founder_archive_peers: Arc<std::sync::Mutex<Option<NativeTextFounderArchivePeers>>>,
    _payment: NativeUiInvocationMetadata,
}
const _: () = assert!(
    size_of::<Source>() + 2 * size_of::<usize>() + history::LOSS_HINT_QUEUE_BYTES
        <= NativeUiInvocationBudget::metadata_bytes()
);

/// Called after authenticated unlock or after publishing a native row.
/// Each actual mesh admits one receiver. Foreign, removed and superseded rows
/// cannot start a worker, including after a later unlock of the same vault.
pub(super) async fn start_current<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    generation: u64,
    target: &Arc<NativeTextVaultAuthenticationCheck>,
) {
    let mut payments: [_; server_table::NATIVE_ROWS] =
        std::array::from_fn(|_| state.native_text.ui_budget.prepare().ok());
    let mut sources: [Option<_>; server_table::NATIVE_ROWS] = std::array::from_fn(|_| None);
    {
        let Ok(_commit) = require_ui_session_generation(state, generation).await else {
            return;
        };
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !store
            .as_ref()
            .and_then(MountedVault::as_text_v2)
            .is_some_and(|vault| target.is_for_original_vault(vault))
            || state.native_text.sources.is_closing_cached()
        {
            return;
        }
        let Some(account) = keep_session::current(state, generation) else {
            return;
        };
        for (((id, row), slot), payment) in table.native_iter().zip(&mut sources).zip(&mut payments)
        {
            let Some(scope) = row.scope(account.clone()) else {
                continue;
            };
            if !target.same_original(&row.data().target) || scope.is_cancelled() {
                continue;
            }
            // Claim even when this candidate missed its debit. Concurrent
            // starts cannot accumulate waiters for the same installed row.
            let Some(workers) = InstalledWorkers::claim(&row.data().member_work, generation) else {
                continue;
            };
            let source = Source::for_installed(generation, target, row, account.clone(), payment);
            *slot = Some((*id, scope, workers, source));
        }
    }
    // Unused candidate slots must not compete with the receivers being installed.
    drop(payments);
    for (id, scope, workers, source) in sources.into_iter().flatten() {
        if let Some(source) = source {
            start_installed(app, state, source, workers).await;
            continue;
        }
        // Do not block the unlock/creation reply while the UI pool is full.
        // Only capture a source after payment, from the exact same row.
        let app = app.clone();
        let target = target.clone();
        drop(tauri::async_runtime::spawn(async move {
            let state = app.state::<AppState>();
            let Some(payment) =
                retry_worker_payment(&state.native_text.ui_budget, scope, &SystemClock).await
            else {
                return;
            };
            let mut payment = Some(payment);
            let source = {
                let Ok(_commit) = require_ui_session_generation(&state, generation).await else {
                    return;
                };
                let store = state.store.lock().await;
                let table = state.servers.lock().await;
                let Some(row) = table.native(&id) else { return };
                let Some(account) = keep_session::current(&state, generation) else {
                    return;
                };
                if !Arc::ptr_eq(&workers.row, &row.data().member_work)
                    || state.native_text.sources.is_closing_cached()
                    || !store
                        .as_ref()
                        .and_then(MountedVault::as_text_v2)
                        .is_some_and(|vault| target.is_for_original_vault(vault))
                {
                    return;
                }
                Source::for_installed(generation, &target, row, account, &mut payment)
            };
            if let Some(source) = source {
                start_installed(&app, &state, source, workers).await;
            }
        }));
    }
}

async fn start_installed<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: Source,
    workers: InstalledWorkers,
) {
    if source.scope.is_cancelled() {
        return;
    }
    if matches!(&source.selection, server_table::NativeSelection::Joined(_)) {
        start_dependencies(app, Arc::new(source), workers).await;
    } else {
        start_founder(app, state, Arc::new(source), workers).await;
    }
}

type FounderAttachment = Result<NativeChatJoinRequests, AttachFounder>;

async fn attach_founder(
    state: &AppState,
    source: &Source,
    purpose: NativeChatKeyPurpose,
) -> FounderAttachment {
    let prepared = source.try_capture_founder(state).await?;
    let scope = source.negative();
    tauri::async_runtime::spawn_blocking(move || {
        prepared.attach_founder_requests_checked(purpose, scope)
    })
    .await
    .map_err(|_| AttachFounder::Closed)?
}

async fn finish_founder_attachment(
    state: &AppState,
    source: &Source,
    purpose: NativeChatKeyPurpose,
    mut attachment: FounderAttachment,
) -> Option<NativeChatJoinRequests> {
    let mut scope = source.negative();
    #[cfg(test)]
    let probe = state
        .native_text
        .founder_startup_probe
        .lock()
        .unwrap()
        .clone();
    loop {
        match attachment {
            Ok(requests) => {
                #[cfg(test)]
                if let Some(probe) = probe
                    .as_ref()
                    .filter(|_| purpose == NativeChatKeyPurpose::JoinWelcome)
                {
                    probe.join_ready.notify_one();
                }
                return Some(requests);
            }
            Err(AttachFounder::Contended) =>
            {
                #[cfg(test)]
                if let Some(probe) = &probe {
                    match purpose {
                        NativeChatKeyPurpose::JoinWelcome => probe.join_busy.notify_one(),
                        NativeChatKeyPurpose::GoverningHeader => probe.governing_busy.notify_one(),
                        _ => unreachable!("only founder ingress purposes are scheduled"),
                    }
                }
            }
            Err(_) => return None,
        }
        // The failed capture and its payment are gone before this wait.
        // Reacquire only through this installed row and UI generation.
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = SystemClock.sleep(Duration::from_millis(100)) => {},
        }
        attachment = attach_founder(state, source, purpose).await;
    }
}

async fn start_founder<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: Arc<Source>,
    workers: InstalledWorkers,
) {
    #[cfg(test)]
    {
        let probe = state
            .native_text
            .founder_startup_probe
            .lock()
            .unwrap()
            .clone();
        if let Some(probe) = probe {
            probe.before.wait_once().await;
        }
    }
    // Preserve immediate readiness on the uncontended startup path. A busy
    // lane transfers only its paid original source into the background.
    let join = attach_founder(state, &source, NativeChatKeyPurpose::JoinWelcome).await;
    let governing = attach_founder(state, &source, NativeChatKeyPurpose::GoverningHeader).await;
    let can_continue = |attachment: &FounderAttachment| {
        matches!(attachment, Ok(_) | Err(AttachFounder::Contended))
    };
    if !can_continue(&join) && !can_continue(&governing) {
        return;
    }
    let app = app.clone();
    drop(tauri::async_runtime::spawn(async move {
        let _workers = workers;
        let mut scope = source.negative();
        let state = app.state::<AppState>();
        tokio::select! {
            biased;
            _ = scope.cancelled() => {}
            _ = async {
                #[cfg(test)]
                {
                    let edge = state.native_text.founder_workers_edge.lock().unwrap().clone();
                    if let Some(edge) = edge {
                        edge.wait_once().await;
                    }
                }
                tokio::join!(
                    async {
                        if let Some(requests) = finish_founder_attachment(
                            &state, &source, NativeChatKeyPurpose::JoinWelcome, join,
                        ).await {
                            serve(&app, &source, requests).await;
                        }
                    },
                    drain_outbox(&app, &source),
                    super::receiving::run_founder(&app, &source),
                    super::workspace_delivery::founder(&app,&source),
                    super::copy_receipts::run(&app, &source, true),
                    super::receiving::serve_founder_dependencies(&app, &source),
                    super::studio_peers::scan_founder(&app, &source),
                    async {
                        if let Some(requests) = finish_founder_attachment(
                            &state, &source, NativeChatKeyPurpose::GoverningHeader, governing,
                        ).await {
                            serve_governing(&app, &source, requests).await;
                        }
                    },
                );
            } => {}
        }
    }));
}

impl Source {
    pub(super) fn for_row(
        generation: u64,
        target: &Arc<NativeTextVaultAuthenticationCheck>,
        row: &server_table::NativeRow,
        account: RequestCancellation,
        payment: &mut Option<NativeUiInvocationMetadata>,
    ) -> Option<Self> {
        row.data().selection.founder()?;
        Self::for_installed(generation, target, row, account, payment)
    }

    pub(super) fn for_installed(
        generation: u64,
        target: &Arc<NativeTextVaultAuthenticationCheck>,
        row: &server_table::NativeRow,
        account: RequestCancellation,
        payment: &mut Option<NativeUiInvocationMetadata>,
    ) -> Option<Self> {
        let data = row.data();
        if payment.is_none() || !target.same_original(&data.target) {
            return None;
        }
        let scope = row.scope(account)?;
        Some(Self {
            generation,
            target: target.clone(),
            selection: data.selection.clone(),
            instance: data.instance,
            channel: data.channel,
            scope,
            member_work: data.member_work.clone(),
            founder_join: founder_turn::FounderJoinWaiter::default(),
            publication_idle: AtomicBool::new(false),
            history_loss: std::sync::Mutex::default(),
            founder_archive_peers: data.member_work.founder_workspace_contacts.clone(),
            _payment: payment.take()?,
        })
    }

    pub(super) fn remember_archive_peers(&self, peers: Option<NativeTextFounderArchivePeers>) {
        if let Ok(mut old) = self.founder_archive_peers.lock() {
            if peers.is_some() && self.scope.is_cancelled() {
                return;
            }
            if peers.is_none() && old.as_ref().is_some_and(|p| p.is_current_cached()) {
                return;
            }
            let retired = std::mem::replace(&mut *old, peers);
            drop(old);
            drop(retired);
        }
    }

    pub(super) fn founder_archive_candidates(&self) -> Option<Vec<NativeTextFounderArchivePeer>> {
        let mut stored = self.founder_archive_peers.try_lock().ok()?;
        if stored
            .as_ref()
            .is_some_and(|peers| !peers.is_current_cached())
        {
            let retired = stored.take();
            drop(stored);
            drop(retired);
            return Some(Vec::new());
        }
        match stored.as_ref() {
            Some(peers) => peers.candidates(),
            None => Some(Vec::new()),
        }
    }

    pub(super) fn copy_holders(&self) -> Option<Vec<catcoms_app::store::NativeTextCopyHolder>> {
        match &self.selection {
            server_table::NativeSelection::Joined(row) => row.copy_holders(),
            server_table::NativeSelection::Founder(_) => {
                self.founder_archive_candidates().map(|holders| {
                    holders
                        .into_iter()
                        .map(|holder| holder.copy_holder())
                        .collect()
                })
            }
        }
    }

    pub(super) fn note_history_loss(&self, peer: catcoms_rt::PeerId) {
        if self.scope.is_cancelled() {
            return;
        }
        if let Ok(mut loss) = self.history_loss.lock() {
            loss.observe(peer, SystemClock.monotonic_ms());
        }
    }

    /// A frame was lost and its publisher is unknown.
    pub(super) fn note_unnamed_history_loss(&self) {
        if self.scope.is_cancelled() {
            return;
        }
        if let Ok(mut loss) = self.history_loss.lock() {
            loss.observe_unnamed();
        }
    }

    pub(super) async fn take_founder_dependency_turn(
        &self,
        original: &dyn RequestAuthority,
        may_yield: bool,
        owes_turn: &mut bool,
    ) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        self.founder_join
            .take_dependency_turn(
                &self.member_work,
                self.negative(),
                original,
                may_yield,
                owes_turn,
            )
            .await
    }

    pub(super) async fn capture_joined(&self, state: &AppState) -> Option<JoinedPreparation> {
        self.try_capture_joined(state).await.ok()
    }

    pub(super) async fn try_capture_joined(
        &self,
        state: &AppState,
    ) -> Result<JoinedPreparation, JoinedCaptureRefusal> {
        use JoinedCaptureRefusal::{Busy, Stale, TableBusy};
        let server_table::NativeSelection::Joined(row) = &self.selection else {
            return Err(Stale);
        };
        if self.scope.is_cancelled() {
            return Err(Stale);
        }
        let mut ui = Some(
            founding::ui_capture(state, self.generation, &self.target)
                .await
                .map_err(|error| if error == founding::BUSY { Busy } else { Stale })?,
        );
        let mut output = None;
        {
            let _commit = require_ui_session_generation(state, self.generation)
                .await
                .map_err(|_| Stale)?;
            let store = state.store.lock().await;
            {
                let table = state.servers.try_lock().map_err(|_| TableBusy)?;
                if !self.still_installed(state, &store, &table) {
                    return Err(Stale);
                }
            }
            state
                .native_text
                .sources
                .capture_joined_member(&store, &mut ui, row, &mut output)
                .map_err(|error| {
                    if error == membership::BUSY {
                        Busy
                    } else {
                        Stale
                    }
                })?;
        }
        Ok((output.ok_or(Stale)?, row.clone()))
    }

    pub(super) fn negative(&self) -> RequestCancellation {
        self.scope.clone()
    }

    pub(super) fn member_work(&self) -> &Arc<server_table::NativeMemberWork> {
        &self.member_work
    }

    pub(super) fn channel(&self) -> u128 {
        self.channel
    }

    pub(super) fn generation_data(&self) -> u64 {
        self.generation
    }

    /// Invalidate a cached Create, including when a newly staged mutation
    /// is waiting on disk. The event carries no text or save success.
    pub(super) async fn notify_received<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        action: Option<catcoms_replication::chat::ActionId>,
    ) {
        self.notify_chat_change(app, state, action, false).await;
    }

    /// Ask the window to read one of the user's own messages again. The notice
    /// carries no state and does not claim that anybody received the message.
    pub(super) async fn notify_own<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        create: catcoms_replication::chat::ActionId,
    ) {
        self.emit_chat_notice(app, state, Some(create), ChatNotice::Own)
            .await;
    }

    /// Direct gossip can also wake the local sound policy for an incoming Create. Archive
    /// catch-up, receipts and transient invalidations use only the ordinary cache notice.
    pub(super) async fn notify_chat_change<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        action: Option<catcoms_replication::chat::ActionId>,
        live_create: bool,
    ) {
        let kind = if live_create {
            ChatNotice::LiveCreate
        } else {
            ChatNotice::Received
        };
        self.emit_chat_notice(app, state, action, kind).await;
    }

    async fn emit_chat_notice<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        action: Option<catcoms_replication::chat::ActionId>,
        kind: ChatNotice,
    ) {
        let Ok(_commit) = require_ui_session_generation(state, self.generation).await else {
            return;
        };
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !self.still_installed(state, &store, &table) {
            return;
        }
        let server = self.selection.id_data();
        if let Some(row) = table.native(&server) {
            let mut notice = serde_json::json!({
                    "server": server,
                    "channel": self.channel.to_string(),
                    "context": hex::encode(row.data().request),
                    "action": action.map(|action| hex::encode(action.as_bytes())),
            });
            if kind == ChatNotice::Own {
                notice["own"] = true.into();
            }
            let _ = app.emit_to("main", "chat-v2-received", &notice);
            if kind == ChatNotice::LiveCreate && action.is_some() {
                let _ = app.emit_to("main", "chat-v2-live-create", &notice);
            }
        }
    }

    pub(super) async fn publish_workspace_change<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        kind: catcoms_replication::WorkspaceDocument,
        change: &NativeWorkspaceChange,
    ) -> Result<(), V2MemberSaveRefusal> {
        let _commit = require_ui_session_generation(state, self.generation)
            .await
            .map_err(|_| V2MemberSaveRefusal::Stale)?;
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !self.still_installed(state, &store, &table) {
            return Err(V2MemberSaveRefusal::Stale);
        }
        let server = self.selection.id_data();
        let row = table.native(&server).ok_or(V2MemberSaveRefusal::Stale)?;
        let notice = serde_json::json!({"server":server,"context":hex::encode(row.data().request),"document":match kind {
            catcoms_replication::WorkspaceDocument::Wiki => "wiki",
            catcoms_replication::WorkspaceDocument::Calendar => "events",
            catcoms_replication::WorkspaceDocument::Announcements => "announcements",
            catcoms_replication::WorkspaceDocument::Files => "files",
            catcoms_replication::WorkspaceDocument::Profiles => "profiles",
        }});
        // The original carrier can retire while this task waits on the current
        // UI row. Check the retained guard at the point both effects take place.
        change.with_publication(|slot| {
            if let Some(slot) = slot {
                self.member_work().wake_profile(slot);
            }
            let _ = app.emit_to("main", "chat-v2-workspace-document", notice);
        })
    }

    pub(super) async fn notify_studio<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        target: catcoms_replication::studio::StudioTarget,
    ) {
        use catcoms_replication::studio::StudioTarget;
        let Ok(_commit) = require_ui_session_generation(state, self.generation).await else {
            return;
        };
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if self.still_installed(state, &store, &table) {
            let object = match target {
                StudioTarget::Index { .. } => None,
                StudioTarget::Score { object, .. } | StudioTarget::Flipnote { object, .. } => {
                    Some(hex::encode(object))
                }
            };
            let _=app.emit_to("main","studio-updated",serde_json::json!({"server":self.selection.id_data(),"channel":self.channel().to_string(),"object":object}));
        }
    }

    pub(super) fn still_installed(
        &self,
        state: &AppState,
        store: &Option<MountedVault>,
        table: &server_table::ServerTable,
    ) -> bool {
        self.generation == state.ui_session_generation.load(Ordering::SeqCst)
            && !ui_session_closed(state)
            && !self.scope.is_cancelled()
            && !state.native_text.sources.is_closing_cached()
            && store
                .as_ref()
                .and_then(MountedVault::as_text_v2)
                .is_some_and(|vault| self.target.is_for_original_vault(vault))
            && table
                .native(&self.selection.id_data())
                .is_some_and(|row| row.matches(&self.selection, self.instance, &self.target))
    }

    async fn notify_membership<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        removed: bool,
    ) {
        self.member_work.wake_workspace_tail();
        let Ok(_commit) = require_ui_session_generation(state, self.generation).await else {
            return;
        };
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !self.still_installed(state, &store, &table) {
            return;
        }
        let server = self.selection.id_data();
        if let Some(row) = table.native(&server) {
            let _ = app.emit_to(
                "main",
                "chat-v2-membership",
                serde_json::json!({
                    "server": server,
                    "context": hex::encode(row.data().request),
                    "removed": removed,
                }),
            );
        }
    }

    pub(super) async fn capture(&self, state: &AppState) -> Option<Preparation> {
        self.try_capture_founder(state).await.ok()
    }

    /// A selected foreground operation keeps its original row across short physical
    /// budget and registry contention. Give the member turn back before sleeping
    /// so the current reader or writer can finish, including in a solo group.
    pub(super) async fn foreground_founder(
        &self,
        state: &AppState,
        mut turn: tokio::sync::OwnedMutexGuard<()>,
    ) -> Result<(tokio::sync::OwnedMutexGuard<()>, Preparation), &'static str> {
        let scope = self.negative();
        let mut delay = Duration::from_millis(25);
        loop {
            match self.try_capture_founder(state).await {
                Ok(ready) => return Ok((turn, ready)),
                Err(AttachFounder::Contended) => {
                    drop(turn);
                    super::files::wait_for_workspace(&scope, &mut delay).await?;
                    turn = self
                        .member_work()
                        .foreground(scope.clone())
                        .await
                        .ok_or(listing::STALE)?;
                }
                Err(_) => return Err(listing::STALE),
            }
        }
    }

    /// `Contended` is worth another try. Every other refusal means that this
    /// row retired, so another try could never succeed.
    pub(super) async fn try_capture_founder(
        &self,
        state: &AppState,
    ) -> Result<Preparation, AttachFounder> {
        if self.scope.is_cancelled() {
            return Err(AttachFounder::Revoked);
        }
        let mut budget = Some(
            state
                .native_text
                .sources
                .policy()
                .prepare_member()
                .map_err(|_| AttachFounder::Contended)?,
        );
        let mut ui = Some(
            founding::ui_capture(state, self.generation, &self.target)
                .await
                .map_err(|error| {
                    if error == founding::BUSY {
                        AttachFounder::Contended
                    } else {
                        AttachFounder::Closed
                    }
                })?,
        );
        let mut output = None;
        {
            let _commit = require_ui_session_generation(state, self.generation)
                .await
                .map_err(|_| AttachFounder::Revoked)?;
            let store = state.store.lock().await;
            {
                let table = state
                    .servers
                    .try_lock()
                    .map_err(|_| AttachFounder::Contended)?;
                if !self.still_installed(state, &store, &table) {
                    return Err(AttachFounder::Revoked);
                }
            }
            state
                .native_text
                .sources
                .capture_member(&store, &mut ui, &self.selection, &mut budget, &mut output)
                .map_err(|error| {
                    if error == sending::BUSY {
                        AttachFounder::Contended
                    } else {
                        AttachFounder::Closed
                    }
                })?;
        }
        output.ok_or(AttachFounder::Closed)
    }
}

#[derive(Clone, Copy)]
enum ProviderPhase {
    Startup,
    Replacement,
}

impl ProviderPhase {
    // A first attachment can precede the startup history read. After an
    // Add, compete fairly with the already-running workers for metadata.
    async fn acquire(
        self,
        work: &server_table::NativeMemberWork,
        scope: RequestCancellation,
    ) -> Option<Option<tokio::sync::OwnedMutexGuard<()>>> {
        match self {
            Self::Startup => Some(None),
            Self::Replacement => work.foreground(scope).await.map(Some),
        }
    }
}

async fn attach_joined_dependency_provider(
    state: &AppState,
    source: &Arc<Source>,
    phase: ProviderPhase,
    mut on_pressure: impl FnMut(),
) -> Option<NativeTextJoinedDependencyProvider> {
    use NativeTextJoinedDependencyAttachRefusal as Attach;
    let mut scope = source.negative();
    let mut backoff = Duration::from_millis(100);
    loop {
        let mut delay = Duration::from_millis(25);
        let turn = phase.acquire(source.member_work(), scope.clone());
        // Startup never queues. The replacement fixture observes the real
        // FIFO wait before it contends the physical attachment.
        #[cfg(test)]
        let turn = super::tests::observe_queued_turn(
            turn,
            &state.native_text.join_dependency_reopen_pending,
        );
        let mut turn = turn.await?;
        match source.try_capture_joined(state).await {
            Ok((original, row)) => {
                if original.is_capture_busy_cached() {
                    drop((original, row));
                    #[cfg(test)]
                    state.native_text.join_startup_busy.notify_one();
                } else {
                    let original_source = source.clone();
                    let permit = turn.take();
                    match tauri::async_runtime::spawn_blocking(move || {
                        // The physical attempt owns the turn through cancellation.
                        let _permit = permit;
                        original
                            .attach_dependency_provider_checked(&row, original_source.negative())
                    })
                    .await
                    .ok()?
                    {
                        Ok(provider) => return Some(provider),
                        Err(Attach::IngressContended) => {
                            #[cfg(test)]
                            state.native_text.join_dependency_ingress_busy.notify_one();
                        }
                        Err(Attach::TransportContended) => {
                            #[cfg(test)]
                            state
                                .native_text
                                .join_dependency_transport_busy
                                .notify_one();
                        }
                        Err(Attach::Member(
                            V2MemberSaveRefusal::Busy | V2MemberSaveRefusal::Cancelled,
                        )) => {}
                        Err(_) => return None,
                    }
                }
            }
            Err(JoinedCaptureRefusal::TableBusy) => {
                #[cfg(test)]
                state.native_text.join_startup_table_busy.notify_one();
            }
            Err(JoinedCaptureRefusal::Busy) => {
                // The source itself may have taken the last UI credit.
                // Let unlock and the other rows proceed before waiting.
                on_pressure();
                delay = backoff;
                backoff = (backoff * 2).min(Duration::from_secs(1));
            }
            Err(JoinedCaptureRefusal::Stale) => return None,
        }
        drop(turn);
        // Each failed attempt has returned all original guards and payment.
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = SystemClock.sleep(delay) => {},
        }
    }
}

struct InstalledWorkers {
    row: Arc<server_table::NativeMemberWork>,
    generation: u64,
}

impl InstalledWorkers {
    fn claim(row: &Arc<server_table::NativeMemberWork>, generation: u64) -> Option<Self> {
        row.worker_generation
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |current| {
                (current < generation).then_some(generation)
            })
            .ok()?;
        Some(Self {
            row: row.clone(),
            generation,
        })
    }
}

impl Drop for InstalledWorkers {
    fn drop(&mut self) {
        // A previous authenticated generation cannot release a newer claim.
        let _ = self.row.worker_generation.compare_exchange(
            self.generation,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}

async fn start_dependencies<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: Arc<Source>,
    worker_group: InstalledWorkers,
) {
    // Preserve immediate attachment before returning on normal startup.
    // Dropping the sender also releases the caller on pressure or retirement.
    // The same single claimed worker owns both the retry and the live lanes.
    let (starting, ready) = tokio::sync::oneshot::channel::<()>();
    let app = app.clone();
    drop(tauri::async_runtime::spawn(async move {
        let _worker_group = worker_group;
        let state = app.state::<AppState>();
        let mut starting = Some(starting);
        let Some(provider) =
            attach_joined_dependency_provider(&state, &source, ProviderPhase::Startup, || {
                drop(starting.take());
            })
            .await
        else {
            return;
        };
        let receive = match state.native_text.ui_budget.prepare() {
            Ok(payment) => Some((super::receiving::open(&state, &source).await, payment)),
            Err(_) => None,
        };
        drop(starting);
        let (first_history, startup) = tokio::sync::oneshot::channel();
        let mut scope = source.negative();
        tokio::select! {
            biased;
            _ = scope.cancelled() => {}
            _ = catch_up_governing(&app, &source) => {}
            // The covered eviction can close the dependency or receiver before
            // its blocking worker returns. Keep the membership reply alive.
            _ = async {
                // One coalescing generation for this installation only. Both
                // restore loops can observe the same verified connection.
                let routes = NetworkChangeSignal::default();
                tokio::join!(
                    serve_dependencies(app.clone(), source.clone(), provider),
                    drain_outbox(&app, &source),
                    serve_joined_governing(&app, &source),
                    async {
                        // Let an already approved contact use the first row turns
                        // before two more subscriptions start physical proofs.
                        // No row or metadata is held across this bounded wait.
                        // The outer select cancels the whole original group.
                        history::initial_turn(startup, &SystemClock).await;
                        tokio::join!(
                            super::workspace_delivery::joined(&app, &source),
                            discovery::run(&app, &source, &routes),
                        );
                    },
                    super::copy_receipts::run(&app, &source, false),
                    history::recover(&app, &source, first_history),
                    contact_recovery::restore(&app, &source, &routes),
                    contact_recovery::restore_founder(&app, &source, &routes),
                    async {
                        // Keep the uncontended synchronous open above. A missed
                        // payment belongs to this worker group, so it can recover
                        // without another start_current or a second generation.
                        let state = app.state::<AppState>();
                        let (initial, payment) = match receive {
                            Some(ready) => ready,
                            None => {
                                let Some(payment) = retry_worker_payment(
                                    &state.native_text.ui_budget, source.negative(), &SystemClock,
                                ).await else { return };
                                (super::receiving::open(&state, &source).await, payment)
                            }
                        };
                        #[cfg(test)]
                        {
                            let edge = state.native_text.join_history_receive_edge.lock().unwrap().take();
                            if let Some(edge) = edge {
                                edge.wait_once().await;
                            }
                        }
                        super::receiving::run(&app, &source, initial, payment).await;
                    },
                );
                std::future::pending::<()>().await;
            } => {}
        }
    }));
    let _ = ready.await;
}

/// At most one credit waiter per installed worker group. Hold no table lock,
/// row turn or preparation while waiting. Retirement takes priority.
async fn retry_worker_payment(
    budget: &NativeUiInvocationBudget,
    mut scope: RequestCancellation,
    clock: &impl Clock,
) -> Option<NativeUiInvocationMetadata> {
    let mut delay = Duration::from_millis(100);
    loop {
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = clock.sleep(delay) => {}
        }
        match budget.prepare_retryable() {
            Ok(payment) => return Some(payment),
            Err(catcoms_app::AppError::ChatV2RegistryBusy) => {
                delay = (delay * 2).min(Duration::from_secs(1));
            }
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
#[test]
fn a_waiting_worker_claim_cannot_duplicate_or_retire_a_newer_group() {
    let row = Arc::new(server_table::NativeMemberWork::new());
    let first = InstalledWorkers::claim(&row, 1).unwrap();
    assert!(InstalledWorkers::claim(&row, 1).is_none());
    let replacement = InstalledWorkers::claim(&row, 2).unwrap();
    drop(first);
    assert!(InstalledWorkers::claim(&row, 1).is_none());
    assert!(InstalledWorkers::claim(&row, 2).is_none());
    drop(replacement);
    assert!(InstalledWorkers::claim(&row, 2).is_some());
}

#[cfg(test)]
#[tokio::test]
async fn receiver_resumes_after_pressure_and_lock_wins_over_released_credit() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    let budget = NativeUiInvocationBudget::new(
        catcoms_app::store::CriticalCatalogReadPool::new(
            NativeUiInvocationBudget::required_capacity(),
        )
        .unwrap(),
    )
    .unwrap();
    let mut held = Vec::new();
    while let Ok(payment) = budget.prepare() {
        held.push(payment);
    }
    let clock = catcoms_rt::ManualClock::new(0);
    let mut cx = Context::from_waker(Waker::noop());
    for lock in [false, true] {
        assert!(budget.prepare().is_err());
        let (cancel, signal) = tokio::sync::watch::channel(false);
        let mut wait = std::pin::pin!(retry_worker_payment(
            &budget,
            RequestCancellation::new(signal, None),
            &clock,
        ));
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(100);
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        drop(held.pop().unwrap());
        clock.advance_ms(199);
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        if lock {
            cancel.send_replace(true);
        }
        clock.advance_ms(1);
        let Poll::Ready(result) = wait.as_mut().poll(&mut cx) else {
            panic!("the retry must finish on this turn");
        };
        assert_eq!(result.is_none(), lock);
        held.push(result.unwrap_or_else(|| budget.prepare().unwrap()));
    }
}

const OUTBOX_COOLDOWN: std::time::Duration = std::time::Duration::from_millis(250);
const OUTBOX_BURST: usize = 4;
const OUTBOX_RETRY: std::time::Duration = std::time::Duration::from_secs(5);
const OUTBOX_IDLE_SCAN: std::time::Duration = std::time::Duration::from_secs(15);
const GOVERNING_RETRY: std::time::Duration = std::time::Duration::from_secs(5);
const GOVERNING_FOLLOW_UP: std::time::Duration = std::time::Duration::from_secs(1);
const GOVERNING_LOCAL_RETRY: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Default, PartialEq, Eq)]
enum GoverningPollCadence {
    #[default]
    Ordinary,
    FollowUpReady,
    FollowUpStarted,
}

#[derive(Default)]
struct GoverningPollSchedule {
    cadence: GoverningPollCadence,
    omissions: u8,
    completed_wait: std::time::Duration,
    counted_wait: std::time::Duration,
}

impl GoverningPollSchedule {
    fn next_delay(&mut self) -> std::time::Duration {
        if self.cadence == GoverningPollCadence::FollowUpReady {
            self.cadence = GoverningPollCadence::FollowUpStarted;
            return GOVERNING_FOLLOW_UP;
        }
        self.cadence = GoverningPollCadence::Ordinary;
        // One verified local frontier can count at most one request window
        // toward its retries. Quiet omissions consume only their own wait.
        // Keep at least the ordinary cooldown after each request completes.
        let interval = GOVERNING_RETRY * (u32::from(self.omissions) + 1);
        let credit = std::mem::take(&mut self.completed_wait)
            .min(catcoms_rt::REQUEST_TIMEOUT.saturating_sub(self.counted_wait))
            .min(interval - GOVERNING_RETRY);
        self.counted_wait += credit;
        interval - credit
    }

    fn note_receive<T>(
        &mut self,
        received: &Result<Result<T, catcoms_rt::TransportError>, tokio::time::error::Elapsed>,
        wait: std::time::Duration,
    ) {
        use catcoms_rt::TransportError;
        self.completed_wait = std::time::Duration::ZERO;
        if matches!(
            received,
            Err(_) | Ok(Err(TransportError::NoResponse | TransportError::Timeout(_)))
        ) {
            self.omissions = (self.omissions + 1).min(2);
            self.completed_wait = wait.min(catcoms_rt::REQUEST_TIMEOUT);
        }
    }

    fn reset_route(&mut self) {
        self.cadence = GoverningPollCadence::Ordinary;
        self.omissions = 0;
        self.completed_wait = std::time::Duration::ZERO;
    }

    fn selected_successor(&mut self, only_founder_route: bool) {
        // The current row has durably selected the exact successor. Allow
        // one earlier check for another step, then owe an ordinary wait
        // even if that follow-up also advances the ledger.
        let cadence = match self.cadence {
            GoverningPollCadence::Ordinary if only_founder_route => {
                GoverningPollCadence::FollowUpReady
            }
            _ => GoverningPollCadence::Ordinary,
        };
        *self = Self {
            cadence,
            ..Self::default()
        };
    }

    fn started_follow_up(&self) -> bool {
        self.cadence == GoverningPollCadence::FollowUpStarted
    }

    fn accept_route(&mut self, same_connection: bool, only_founder_route: bool) -> bool {
        let allowed = !self.started_follow_up() || (same_connection && only_founder_route);
        if !same_connection || !allowed {
            self.reset_route();
        }
        allowed
    }
}

#[cfg(test)]
mod governing_poll_schedule_tests {
    use super::*;
    use catcoms_rt::{PeerId, TransportError};
    use std::time::Duration;

    #[tokio::test]
    async fn governing_poll_omissions_back_off_only_the_original_row() {
        let mut schedule = GoverningPollSchedule::default();
        let mut other = GoverningPollSchedule::default();
        assert_eq!(schedule.next_delay(), Duration::from_secs(5));
        schedule.note_receive::<()>(&Ok(Err(TransportError::Busy)), Duration::from_secs(8));
        assert_eq!(schedule.next_delay(), Duration::from_secs(5));
        // The failing 50-member run reached the high tier with a quiet tip
        // omission (81 ms) and a full queue omission (3 ms) before the Add.
        schedule.note_receive::<()>(
            &Ok(Err(TransportError::NoResponse)),
            Duration::from_millis(81),
        );
        assert_eq!(schedule.next_delay(), Duration::from_millis(9_919));
        schedule.note_receive::<()>(
            &Ok(Err(TransportError::NoResponse)),
            Duration::from_millis(3),
        );
        assert_eq!(schedule.next_delay(), Duration::from_millis(14_997));
        let elapsed = tokio::time::timeout(
            Duration::ZERO,
            std::future::pending::<Result<(), TransportError>>(),
        )
        .await;
        assert!(elapsed.is_err());
        schedule.note_receive(&elapsed, Duration::from_secs(10));
        assert_eq!(schedule.next_delay(), Duration::from_millis(5_084));
        // A local retry or a permanently silent peer cannot reuse the time.
        assert_eq!(schedule.next_delay(), Duration::from_secs(15));
        schedule.note_receive::<()>(
            &Ok(Err(TransportError::Timeout(PeerId::from_u64(1)))),
            Duration::from_secs(7),
        );
        assert_eq!(schedule.next_delay(), Duration::from_secs(15));
        schedule.reset_route();
        assert_eq!(schedule.next_delay(), Duration::from_secs(5));
        schedule.note_receive::<()>(&Ok(Err(TransportError::NoResponse)), Duration::ZERO);
        assert_eq!(schedule.next_delay(), Duration::from_secs(10));
        schedule.note_receive(&elapsed, Duration::from_secs(10));
        assert_eq!(schedule.next_delay(), Duration::from_secs(15));
        assert_eq!(other.next_delay(), Duration::from_secs(5));
        schedule.note_receive::<()>(&Ok(Err(TransportError::Cancelled)), Duration::from_secs(5));
        schedule.note_receive(&Ok(Ok(())), Duration::from_secs(5));
        assert_eq!(schedule.next_delay(), Duration::from_secs(15));
        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        schedule.note_receive::<()>(
            &Ok(Err(TransportError::Timeout(PeerId::from_u64(1)))),
            Duration::from_secs(3),
        );
        assert_eq!(schedule.next_delay(), Duration::from_secs(7));
        schedule.note_receive(&elapsed, Duration::from_secs(10));
        assert_eq!(schedule.completed_wait, Duration::from_secs(10));
        assert_eq!(schedule.next_delay(), Duration::from_secs(8));
        schedule.selected_successor(true);
        assert_eq!(schedule.completed_wait, Duration::ZERO);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        for outcome in [
            Ok(Err(TransportError::Busy)),
            Ok(Err(TransportError::Cancelled)),
            Ok(Ok(())),
        ] {
            let mut schedule = GoverningPollSchedule::default();
            schedule.note_receive(&elapsed, Duration::MAX);
            assert_eq!(schedule.completed_wait, catcoms_rt::REQUEST_TIMEOUT);
            schedule.note_receive(&outcome, Duration::MAX);
            assert_eq!(schedule.next_delay(), Duration::from_secs(10));
        }
    }

    #[test]
    fn governing_progress_allows_one_follow_up_between_ordinary_polls() {
        let mut schedule = GoverningPollSchedule::default();
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        schedule.selected_successor(false);
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        assert!(schedule.accept_route(true, true));
        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);

        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        // Local preparation can fail before using the wire. Its spent
        // opportunity does not change the next ordinary delay.
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        schedule.selected_successor(true);
        schedule.reset_route();
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        assert!(!schedule.started_follow_up());

        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        assert!(!schedule.accept_route(false, true));
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        assert!(!schedule.started_follow_up());

        schedule.selected_successor(true);
        assert_eq!(schedule.next_delay(), GOVERNING_FOLLOW_UP);
        assert!(!schedule.accept_route(true, false));
        assert_eq!(schedule.next_delay(), GOVERNING_RETRY);
        assert!(!schedule.started_follow_up());
    }
}

#[cfg(test)]
pub(super) fn governing_trace(
    source: &Source,
    phase: &str,
    started: u64,
    outcome: impl std::fmt::Debug,
) {
    eprintln!(
        "governing {phase} row {:p} at {started} ms, took {} ms, {outcome:?}",
        Arc::as_ptr(source.member_work()),
        SystemClock.monotonic_ms().saturating_sub(started),
    );
}

async fn serve_joined_governing<R: tauri::Runtime>(app: &tauri::AppHandle<R>, source: &Source) {
    let mut scope = source.negative();
    loop {
        tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            _ = SystemClock.sleep(GOVERNING_RETRY) => {}
        }
        let state = app.state::<AppState>();
        let Some(permit) = source.member_work.try_background() else {
            continue;
        };
        let Some((prepared, row)) = source.capture_joined(&state).await else {
            continue;
        };
        let caller = scope.clone();
        let Ok(Ok(mut provider)) = tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            prepared.attach_governing_provider(&row, caller)
        })
        .await
        else {
            continue;
        };
        while let Some(request) = provider.next().await {
            let waiting = request.cancellation_authority();
            let Some((permit, (prepared, row))) = capture_admitted_joined_request(
                &state,
                source,
                waiting.as_ref(),
                #[cfg(test)]
                false,
            )
            .await
            else {
                continue;
            };
            let caller = scope.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _permit = permit;
                prepared.serve_member_governing_request(&row, request, caller)
            })
            .await;
        }
    }
}

struct GoverningPollCapture {
    // Struct fields drop in declaration order. Even an abandoned poll
    // must return metadata before handing off the FIFO to its successor.
    prepared: JoinedPreparation,
    local: tokio::sync::OwnedMutexGuard<()>,
    #[cfg(test)]
    timing: GoverningPollTiming,
}

#[cfg(test)]
struct GoverningPollTiming {
    wait_ms: u64,
    capture_ms: u64,
    retried: bool,
}

#[cfg(test)]
impl GoverningPollTiming {
    fn report(&self, source: &Source, outcome: &str, proof_ms: Option<u64>) {
        eprintln!(
            "governing poll row {:p}, FIFO wait {} ms, capture {} ms, blocking proof {proof_ms:?} ms, short retry {}, {outcome}",
            Arc::as_ptr(source.member_work()),
            self.wait_ms,
            self.capture_ms,
            self.retried,
        );
    }
}

/// A poll refused at capture has no route or request yet. Release its local
/// permit and give the same original row one short chance to prepare.
async fn capture_governing_poll(
    state: &AppState,
    source: &Source,
    route: &mut Option<NativeTextJoinedGoverningPollObservation<OsCryptoRng>>,
) -> Option<GoverningPollCapture> {
    let mut scope = source.negative();
    // These negative observations keep no preparation or permit between
    // polls. A connected or unknown route still takes the original FIFO.
    if route.as_ref().is_some_and(|route| route.can_defer(&scope)) {
        #[cfg(test)]
        governing_trace(
            source,
            "poll preflight",
            SystemClock.monotonic_ms(),
            "no governing route",
        );
        return None;
    }
    let mut retried = false;
    loop {
        #[cfg(test)]
        let wait_start = SystemClock.monotonic_ms();
        let local = source.member_work.foreground(scope.clone()).await?;
        #[cfg(test)]
        let capture_start = SystemClock.monotonic_ms();
        let prepared = source.try_capture_joined(state).await;
        #[cfg(test)]
        let timing = GoverningPollTiming {
            wait_ms: capture_start.saturating_sub(wait_start),
            capture_ms: SystemClock.monotonic_ms().saturating_sub(capture_start),
            retried,
        };
        match prepared {
            Ok(prepared) if !prepared.0.is_capture_busy_cached() => {
                let (selection, row) = &prepared;
                let route = route.get_or_insert_with(|| selection.observe_governing_poll(row));
                if route.can_defer(&scope) {
                    drop(prepared);
                    drop(local);
                    #[cfg(test)]
                    timing.report(source, "no governing route", None);
                    return None;
                }
                return Some(GoverningPollCapture {
                    local,
                    prepared,
                    #[cfg(test)]
                    timing,
                });
            }
            Err(JoinedCaptureRefusal::Stale) => {
                drop(local);
                #[cfg(test)]
                timing.report(source, "stale", None);
                return None;
            }
            Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                drop(prepared);
                drop(local);
                #[cfg(test)]
                timing.report(source, "busy", None);
                if retried {
                    return None;
                }
            }
        }
        #[cfg(test)]
        {
            let probe = state
                .native_text
                .join_governing_apply_probe
                .lock()
                .unwrap()
                .clone();
            if let Some(probe) = probe {
                tokio::select! {
                    biased;
                    _ = scope.cancelled() => return None,
                    _ = probe.preparation_busy.wait_once() => {},
                }
            }
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = SystemClock.sleep(GOVERNING_LOCAL_RETRY) => {},
        }
        retried = true;
    }
}

#[cfg(test)]
pub(super) async fn governing_poll_needs_fifo_for_test(
    state: &AppState,
    source: &Source,
    route: &mut Option<NativeTextJoinedGoverningPollObservation<OsCryptoRng>>,
) -> bool {
    capture_governing_poll(state, source, route).await.is_some()
}

async fn catch_up_governing<R: tauri::Runtime>(app: &tauri::AppHandle<R>, source: &Source) {
    #[cfg(test)]
    {
        let edge = app
            .state::<AppState>()
            .native_text
            .join_governing_start
            .lock()
            .unwrap()
            .take();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    let mut scope = source.negative();
    let mut waiting = None;
    let mut retry_paid = false;
    let mut poll_schedule = GoverningPollSchedule::default();
    let mut poll_route = None;
    let mut previous_route: Option<catcoms_net::NativeChatMemberDependencyObservation> = None;
    #[cfg(test)]
    let mut probe: Option<Arc<super::tests::GoverningApplyProbe>> = None;
    loop {
        let fast = std::mem::take(&mut retry_paid);
        let delay = if fast {
            GOVERNING_LOCAL_RETRY
        } else if waiting.is_some() {
            GOVERNING_RETRY
        } else {
            poll_schedule.next_delay()
        };
        let idle_route = previous_route.clone().filter(|_| waiting.is_none());
        let retired_route = async move {
            match idle_route {
                Some(route) => route.revoked().await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            _ = retired_route => {
                previous_route = None;
                poll_schedule.reset_route();
                continue;
            }
            _ = SystemClock.sleep(delay) => {}
        }
        let state = app.state::<AppState>();
        if waiting.is_none() {
            // The short local retry applies held bytes only. It never
            // spends a wire attempt or changes the next poll interval.
            if fast {
                continue;
            }
            #[cfg(test)]
            let started = SystemClock.monotonic_ms();
            // Governing progress must survive another worker's periodic
            // local turn. Release local custody before waiting on TCP.
            let Some(GoverningPollCapture {
                local,
                prepared: (prepared, row),
                #[cfg(test)]
                timing,
            }) = capture_governing_poll(&state, source, &mut poll_route).await
            else {
                #[cfg(test)]
                governing_trace(source, "poll", started, "unavailable");
                continue;
            };
            let caller = source.negative();
            #[cfg(test)]
            let prepare_start = SystemClock.monotonic_ms();
            let prepared = tauri::async_runtime::spawn_blocking(move || {
                let _local = local;
                #[cfg(test)]
                let proof_start = SystemClock.monotonic_ms();
                let result = prepared.prepare_governing_exchange(&row, caller);
                #[cfg(test)]
                let result = (
                    result,
                    SystemClock.monotonic_ms().saturating_sub(proof_start),
                );
                result
            })
            .await;
            #[cfg(test)]
            let prepared = prepared.map(|(result, proof_ms)| {
                timing.report(source, "proof returned", Some(proof_ms));
                result
            });
            let Ok(Ok(exchange)) = prepared else {
                #[cfg(test)]
                governing_trace(source, "prepare", prepare_start, prepared);
                continue;
            };
            let route = exchange.observe_route();
            let only_founder_route = exchange.only_founder_route();
            let same_route = previous_route.as_ref().is_some_and(|previous| {
                previous.is_current_cached() && previous.is_same_connection(&route)
            });
            let use_route = poll_schedule.accept_route(same_route, only_founder_route);
            previous_route = Some(route);
            if !use_route {
                // A helper can have joined the route rotation, or the
                // founder can have reconnected during the early timer.
                // Drop the prepared turn and start with the ordinary wait.
                continue;
            }
            #[cfg(test)]
            governing_trace(source, "prepare", prepare_start, "exchange");
            #[cfg(test)]
            if let Some(probe) = state
                .native_text
                .join_governing_apply_probe
                .lock()
                .unwrap()
                .as_ref()
            {
                probe.submissions.fetch_add(1, Ordering::SeqCst);
            }
            // The lower request keeps its paid slot and the founder can
            // still serve it after this waiter goes away. Stay interested
            // for the existing transport window. The outer deadline also
            // bounds a request that has yet to enter the driver.
            let sent = SystemClock.monotonic_ms();
            let received =
                tokio::time::timeout(catcoms_rt::REQUEST_TIMEOUT, exchange.receive()).await;
            let Ok(Ok(response)) = received else {
                // An omission or elapsed wait changes cadence only. No
                // received bytes mean no new governing proof or absence claim.
                let wait = Duration::from_millis(SystemClock.monotonic_ms().saturating_sub(sent));
                poll_schedule.note_receive(&received, wait);
                #[cfg(test)]
                governing_trace(source, "receive", sent, received);
                continue;
            };
            #[cfg(test)]
            governing_trace(source, "receive", sent, "paid reply");
            waiting = Some((response, only_founder_route));
            #[cfg(test)]
            {
                probe = state
                    .native_text
                    .join_governing_apply_probe
                    .lock()
                    .unwrap()
                    .take();
                if let Some(probe) = &probe {
                    probe.short_capture.store(timing.retried, Ordering::SeqCst);
                    probe.received.wait_once().await;
                }
            }
        }
        // Hold the paid reply while waiting; applying it rechecks the
        // original request, selected parent and connection after the wait.
        #[cfg(test)]
        let started = SystemClock.monotonic_ms();
        let Some(local) = source.member_work.foreground(scope.clone()).await else {
            return;
        };
        #[cfg(test)]
        governing_trace(source, "apply permit", started, "admitted");
        #[cfg(test)]
        let capture_start = SystemClock.monotonic_ms();
        let capture = source.try_capture_joined(&state).await;
        #[cfg(test)]
        let table_busy = matches!(&capture, Err(JoinedCaptureRefusal::TableBusy));
        let (prepared, row) = match capture {
            Ok((prepared, row)) if !prepared.is_capture_busy_cached() => (prepared, row),
            Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                drop(local);
                retry_paid = !fast;
                #[cfg(test)]
                {
                    governing_trace(source, "apply capture", capture_start, "busy");
                    if let Some(probe) = probe.as_ref().filter(|_| table_busy) {
                        probe.local_busy.wait_once().await;
                    }
                }
                continue;
            }
            Err(JoinedCaptureRefusal::Stale) => {
                drop(local);
                waiting = None;
                #[cfg(test)]
                governing_trace(source, "apply capture", capture_start, "stale");
                continue;
            }
        };
        #[cfg(test)]
        governing_trace(source, "apply capture", capture_start, "ready");
        #[cfg(test)]
        let apply_start = SystemClock.monotonic_ms();
        let Some((response, only_founder_route)) = waiting.take() else {
            continue;
        };
        let caller = source.negative();
        #[cfg(test)]
        let original = (source.generation, source.member_work.clone());
        let result = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            // Applying the new membership can wake the replacement provider.
            // Release the borrowed preparation before the row on every exit.
            let selection = prepared;
            let result = selection.apply_governing_response_with_removal(
                &row,
                &response,
                &caller,
                &mut OsCryptoRng,
            );
            #[cfg(test)]
            if let Ok((selected, removed)) = result {
                let (generation, work) = original;
                work.last_governing_selection.send_replace(Some(
                    server_table::GoverningSelection {
                        generation,
                        position: selected,
                        selected_at: SystemClock.monotonic_ms(),
                    },
                ));
                let waiting = work.governing_readback.lock().unwrap().take_if(|request| {
                    !removed
                        && request.generation == generation
                        && request.epoch == selected.1
                        && !request.answer.is_closed()
                });
                if let Some(request) = waiting {
                    // Durable apply has released its App locks. The fixture
                    // asks for a fresh physical read while the same native
                    // row permit is still held, without queueing another turn.
                    if let Ok(position) =
                        selection.checked_governing_position_for_test(&row, &caller)
                    {
                        if position == selected {
                            let _ = request.answer.send(server_table::GoverningReadbackProof {
                                generation,
                                position,
                                checked_at: SystemClock.monotonic_ms(),
                            });
                        }
                    }
                }
            }
            (result, response)
        })
        .await;
        #[cfg(test)]
        governing_trace(source, "apply", apply_start, &result);
        match result {
            Ok((Ok((_selected, removed)), _)) => {
                poll_schedule.selected_successor(only_founder_route);
                if removed {
                    source
                        .member_work
                        .files_retired
                        .store(true, Ordering::SeqCst);
                    upload_session::retire_native(
                        &state,
                        source.selection.id_data(),
                        source.instance,
                    )
                    .await;
                }
                source.notify_membership(app, &state, removed).await;
                if !removed && !source.publication_idle.load(Ordering::SeqCst) {
                    source.member_work.publication_wake.notify_one();
                }
                #[cfg(test)]
                if let Some(probe) = probe.as_ref().filter(|_| fast) {
                    *probe.fast_selected.lock().unwrap() = Some(_selected);
                    probe.fast_applied.notify_one();
                }
                if removed {
                    return;
                }
            }
            Ok((Err(catcoms_app::store::V2MemberSaveRefusal::Busy), response)) => {
                waiting = Some((response, only_founder_route));
                retry_paid = !fast;
            }
            _ => {}
        }
    }
}

async fn drain_outbox<R: tauri::Runtime>(app: &tauri::AppHandle<R>, source: &Arc<Source>) {
    let local = &source.member_work;
    let mut scope = source.scope.clone();
    let mut turn = PublicationTurn::Retry;
    let mut checkpointed = 0;
    #[cfg(test)]
    let mut founder_wake_observed = false;
    loop {
        let woke = if let Some(interval) = turn.retry_interval() {
            let notified = tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = local.publication_wake.notified() => true,
                _ = SystemClock.sleep(interval - OUTBOX_COOLDOWN) => false,
            };
            // Give the renderer a chance to enqueue the history read it
            // commonly follows a newly saved receipt with.
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = SystemClock.sleep(OUTBOX_COOLDOWN) => {},
            }
            notified
        } else {
            false
        };
        let state = app.state::<AppState>();
        source.publication_idle.store(false, Ordering::SeqCst);
        turn = tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            advanced = publish_debt(
                app,
                &state,
                source,
                local,
                (turn, woke),
            ) => advanced,
        };
        source
            .publication_idle
            .store(turn == PublicationTurn::JoinedIdle, Ordering::SeqCst);
        #[cfg(test)]
        {
            founder_wake_observed |= woke;
            let edge = match turn {
                PublicationTurn::JoinedIdle => state
                    .native_text
                    .join_publication_idle_edge
                    .lock()
                    .unwrap()
                    .take(),
                // The fixture needs a genuine Join wake to be consumed
                // before it tests the independent saved-local wake.
                PublicationTurn::FounderIdle if founder_wake_observed => state
                    .native_text
                    .founder_publication_idle_edge
                    .lock()
                    .unwrap()
                    .take(),
                _ => None,
            };
            if let Some(edge) = edge {
                tokio::select! {
                    biased;
                    _ = scope.cancelled() => return,
                    _ = edge.wait_once() => {},
                }
            }
        }
        if turn.cool_down(&mut checkpointed) {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = SystemClock.sleep(OUTBOX_COOLDOWN) => {},
            }
        } else {
            // A burst continuation yields to existing row waiters. Never
            // hold a publication or a permit across the scheduler yield.
            tokio::task::yield_now().await;
        }
    }
}

/// What a finished publication turn proved, and so how soon the next may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PublicationTurn {
    Checkpointed,
    JoinedIdle,
    FounderIdle,
    Retry,
}

impl PublicationTurn {
    /// Only a durable checkpoint earns a prompt next turn. Preserve the
    /// existing wake debounce and retry floor after any other result.
    fn cool_down(self, checkpointed: &mut usize) -> bool {
        if self == Self::Checkpointed {
            *checkpointed += 1;
            if *checkpointed < OUTBOX_BURST {
                return false;
            }
        }
        *checkpointed = 0;
        true
    }

    fn is_idle(self) -> bool {
        matches!(self, Self::JoinedIdle | Self::FounderIdle)
    }

    fn may_yield_to_join(self, woke: bool) -> bool {
        !woke && self == Self::Retry
    }

    async fn take_permit(
        self,
        local: &server_table::NativeMemberWork,
        scope: RequestCancellation,
        woke: bool,
    ) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        // Idle probes and burst continuations take only a free row.
        // A contended probe returns Retry, whose next turn joins FIFO.
        // A save or Join notification always joins FIFO.
        if (self.is_idle() || self == Self::Checkpointed) && !woke {
            if scope.is_cancelled() {
                return None;
            }
            local.try_background()
        } else {
            local.foreground(scope).await
        }
    }

    fn retry_interval(self) -> Option<std::time::Duration> {
        match self {
            Self::Checkpointed => None,
            // The joined worker proved there was no debt, including Held
            // items. An Add cannot create an outbox entry. A confirmed save
            // still wakes it, and the timer covers uncertain commits or a
            // notification lost at the command edge.
            Self::JoinedIdle => Some(OUTBOX_IDLE_SCAN),
            // The founder also yields after an idle result. Its successful
            // Join and saved-local wakes still apply even before the first Add.
            Self::FounderIdle => Some(OUTBOX_IDLE_SCAN),
            Self::Retry => Some(OUTBOX_RETRY),
        }
    }
}

#[cfg(test)]
#[test]
fn publication_bursts_require_progress_and_stop_at_idle_or_failure() {
    use PublicationTurn::*;
    let mut count = 0;
    let pauses = (0..256)
        .filter(|_| Checkpointed.cool_down(&mut count))
        .count();
    assert_eq!(pauses, 64);
    for last in [Retry, JoinedIdle, FounderIdle] {
        assert!(!Checkpointed.cool_down(&mut count));
        assert!(last.cool_down(&mut count));
        assert_eq!(count, 0);
        assert!(last.retry_interval().is_some());
    }
}

#[cfg(test)]
#[tokio::test]
async fn provider_replacement_queues_once_and_cancels_behind_interactive_work() {
    use std::future::Future;
    use std::task::{Context, Waker};
    let mut cx = Context::from_waker(Waker::noop());
    let work = server_table::NativeMemberWork::new();
    let (cancel, signal) = tokio::sync::watch::channel(false);
    let scope = RequestCancellation::new(signal, None);
    let held = work.try_background().unwrap();
    assert!(matches!(
        ProviderPhase::Startup.acquire(&work, scope.clone()).await,
        Some(None)
    ));
    let mut interactive = std::pin::pin!(work.foreground(scope.clone()));
    assert!(interactive.as_mut().poll(&mut cx).is_pending());
    let mut replace = std::pin::pin!(ProviderPhase::Replacement.acquire(&work, scope));
    assert!(replace.as_mut().poll(&mut cx).is_pending());
    drop(held);
    let foreground = interactive.await.unwrap();
    assert!(replace.as_mut().poll(&mut cx).is_pending());
    cancel.send_replace(true);
    assert!(replace.await.is_none());
    drop(foreground);
    assert!(work.try_background().is_some());
}

#[cfg(test)]
#[tokio::test]
async fn idle_publication_timer_yields_only_before_the_retry() {
    use std::future::{poll_fn, Future};
    use std::task::Poll;

    for turn in [PublicationTurn::JoinedIdle, PublicationTurn::FounderIdle] {
        assert_eq!(turn.retry_interval(), Some(OUTBOX_IDLE_SCAN));
        assert_eq!(PublicationTurn::Retry.retry_interval(), Some(OUTBOX_RETRY));
        let work = server_table::NativeMemberWork::new();
        let (cancel, signal) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(signal, None);

        let held = work.try_background().unwrap();
        assert!(PublicationTurn::Checkpointed
            .take_permit(&work, scope.clone(), false)
            .await
            .is_none());
        assert!(turn
            .take_permit(&work, scope.clone(), false)
            .await
            .is_none());
        let mut retry =
            std::pin::pin!(PublicationTurn::Retry.take_permit(&work, scope.clone(), false,));
        work.publication_wake.notify_one();
        let mut notified = std::pin::pin!(work.publication_wake.notified());
        poll_fn(|cx| {
            assert!(retry.as_mut().poll(cx).is_pending());
            assert!(notified.as_mut().poll(cx).is_ready());
            Poll::Ready(())
        })
        .await;
        let mut woken = std::pin::pin!(turn.take_permit(&work, scope.clone(), true));
        poll_fn(|cx| {
            assert!(woken.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(held);
        let acquired = retry.await.unwrap();
        poll_fn(|cx| {
            assert!(woken.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        cancel.send_replace(true);
        drop(acquired);
        assert!(woken.await.is_none(), "shutdown wins over the ready row");
    }
}

#[cfg(test)]
#[test]
fn contended_publication_retries_within_a_bound_and_stops_when_the_row_ends() {
    use std::cell::Cell;
    use std::future::{ready, Future};
    use std::task::{Context, Poll, Waker};
    use PublicationRefusal::{Contended, Stopped};

    let mut cx = Context::from_waker(Waker::noop());
    let clock = catcoms_rt::ManualClock::new(0);
    let (cancel, signal) = tokio::sync::watch::channel(false);
    let scope = RequestCancellation::new(signal, None);
    let attempts = Cell::new(0);
    let count = || {
        attempts.set(attempts.get() + 1);
        attempts.get()
    };

    // Two occupied captures cost 75 ms here, not a whole outbox interval.
    let mut brief = std::pin::pin!(retry_publication(scope.clone(), &clock, || {
        ready(if count() < 3 { Err(Contended) } else { Ok(7) })
    }));
    assert!(brief.as_mut().poll(&mut cx).is_pending());
    clock.advance_ms(24);
    assert!(brief.as_mut().poll(&mut cx).is_pending());
    assert_eq!(attempts.get(), 1);
    clock.advance_ms(1);
    assert!(brief.as_mut().poll(&mut cx).is_pending());
    clock.advance_ms(50);
    assert_eq!(brief.as_mut().poll(&mut cx), Poll::Ready(Some(7)));

    // Lasting contention returns to the ordinary pacing.
    attempts.set(0);
    let mut lasting = std::pin::pin!(retry_publication(scope.clone(), &clock, || {
        count();
        ready(Err::<(), _>(Contended))
    }));
    for pause in [25, 50, 100, 200, 400, 400, 400] {
        assert!(lasting.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(pause);
    }
    assert_eq!(lasting.as_mut().poll(&mut cx), Poll::Ready(None));
    assert_eq!(attempts.get(), PUBLICATION_ATTEMPTS);

    // A retired row is never asked twice.
    attempts.set(0);
    let mut stopped = std::pin::pin!(retry_publication(scope.clone(), &clock, || {
        count();
        ready(Err::<(), _>(Stopped))
    }));
    assert_eq!(stopped.as_mut().poll(&mut cx), Poll::Ready(None));
    assert_eq!(attempts.get(), 1);

    // Cancellation beats a pause that ended at the same moment.
    attempts.set(0);
    let mut cancelled = std::pin::pin!(retry_publication(scope, &clock, || {
        count();
        ready(Err::<(), _>(Contended))
    }));
    assert!(cancelled.as_mut().poll(&mut cx).is_pending());
    cancel.send_replace(true);
    clock.advance_ms(25);
    assert_eq!(cancelled.as_mut().poll(&mut cx), Poll::Ready(None));
    assert_eq!(attempts.get(), 1);
}

#[cfg(test)]
#[test]
fn contended_publication_frees_the_row_and_a_burst_does_not_queue_for_it_again() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    let mut cx = Context::from_waker(Waker::noop());
    let clock = catcoms_rt::ManualClock::new(0);
    let work = server_table::NativeMemberWork::new();
    let (_cancel, signal) = tokio::sync::watch::channel(false);
    let scope = RequestCancellation::new(signal, None);
    for (turn, woke, queues) in [
        (PublicationTurn::Checkpointed, false, false),
        (PublicationTurn::Checkpointed, true, true),
        (PublicationTurn::Retry, false, true),
    ] {
        let (work, permit_scope) = (&work, &scope);
        let mut publication = std::pin::pin!(retry_publication(scope.clone(), &clock, || {
            async move {
                let _permit = turn
                    .take_permit(work, permit_scope.clone(), woke)
                    .await
                    .ok_or(PublicationRefusal::Stopped)?;
                Err::<(), PublicationRefusal>(PublicationRefusal::Contended)
            }
        }));
        assert!(publication.as_mut().poll(&mut cx).is_pending());
        let reader = work
            .try_background()
            .expect("the pause leaves the row to its other users");
        clock.advance_ms(25);
        let next = publication.as_mut().poll(&mut cx);
        if queues {
            assert!(next.is_pending(), "a queued turn waits behind the reader");
        } else {
            assert_eq!(next, Poll::Ready(None), "a burst takes only a free row");
        }
        drop(reader);
    }
}

enum PublicationSource {
    Founder(Preparation),
    Joined(
        NativeTextJoinedSelectionPreparation<OsCryptoRng>,
        NativeTextJoinedRowSelection,
    ),
}

// A row sends at most one original at a time. Bound both inline values
// together to avoid a separate heap allocation on every submission.
const _: () = assert!(
    size_of::<Publication>() + size_of::<PublicationReceipt>()
        <= NativeUiInvocationBudget::metadata_bytes()
);
#[expect(
    clippy::large_enum_variant,
    reason = "keep the single charged publication inline"
)]
enum Publication {
    Founder(NativeTextFounderMemberPublication<catcoms_net::MeshService, OsCryptoRng>),
    Joined(NativeTextJoinedMemberPublication),
}

#[expect(
    clippy::large_enum_variant,
    reason = "retain the original receipt through checkpointing"
)]
enum PublicationReceipt {
    Founder(NativeTextFounderMemberPublicationReceipt<catcoms_net::MeshService, OsCryptoRng>),
    Joined(NativeTextJoinedMemberPublicationReceipt),
}

impl PublicationReceipt {
    /// The message whose shown state changes once this receipt is recorded.
    fn projection_target_data(&self) -> Option<catcoms_replication::chat::ActionId> {
        match self {
            Self::Founder(receipt) => receipt.projection_target_data(),
            Self::Joined(receipt) => receipt.projection_target_data(),
        }
    }
}

/// Why one attempt at a publication step ended without a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PublicationRefusal {
    /// The original row is still current, but another short operation holds
    /// the UI budget, server table, source record or metadata slot.
    Contended,
    /// The row was retired, cancelled or superseded, or the step failed.
    /// Trying again at once cannot help, so the ordinary pacing applies.
    Stopped,
}

/// Tries for one publication step. The pauses between them double from
/// `PUBLICATION_RETRY_FIRST` to `PUBLICATION_RETRY_LONGEST`, about 1.6 s in
/// all. A row that stays contended then falls back to `OUTBOX_RETRY`.
const PUBLICATION_ATTEMPTS: usize = 8;
const PUBLICATION_RETRY_FIRST: Duration = Duration::from_millis(25);
const PUBLICATION_RETRY_LONGEST: Duration = Duration::from_millis(400);

/// Repeat one publication step across short local contention.
///
/// A save wakes the publisher exactly once. Ending the turn on the first
/// occupied lock would spend that wake and leave the message for the
/// `OUTBOX_RETRY` timer, although the lock is usually free milliseconds later.
///
/// Each attempt must own its row permit and captured work, so that returning
/// `Contended` drops both. The holder it lost to can then finish during the
/// pause. Cancellation wins over a further attempt.
async fn retry_publication<T, F: std::future::Future<Output = Result<T, PublicationRefusal>>>(
    mut scope: RequestCancellation,
    clock: &impl Clock,
    mut attempt: impl FnMut() -> F,
) -> Option<T> {
    let mut delay = PUBLICATION_RETRY_FIRST;
    for remaining in (0..PUBLICATION_ATTEMPTS).rev() {
        match attempt().await {
            Ok(done) => return Some(done),
            Err(PublicationRefusal::Stopped) => return None,
            // Do not sleep after the last attempt: nothing would follow it.
            Err(PublicationRefusal::Contended) if remaining == 0 => return None,
            Err(PublicationRefusal::Contended) => {}
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => return None,
            _ = clock.sleep(delay) => {}
        }
        delay = (delay * 2).min(PUBLICATION_RETRY_LONGEST);
    }
    None
}

/// Capture the row once, keeping contention apart from retirement.
async fn capture_publication(
    state: &AppState,
    source: &Source,
) -> Result<PublicationSource, PublicationRefusal> {
    use PublicationRefusal::{Contended, Stopped};
    match &source.selection {
        server_table::NativeSelection::Founder(_) => source
            .try_capture_founder(state)
            .await
            .map(PublicationSource::Founder)
            .map_err(|refusal| match refusal {
                AttachFounder::Contended => Contended,
                _ => Stopped,
            }),
        server_table::NativeSelection::Joined(_) => {
            let (prepared, row) =
                source
                    .try_capture_joined(state)
                    .await
                    .map_err(|refusal| match refusal {
                        JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy => Contended,
                        JoinedCaptureRefusal::Stale => Stopped,
                    })?;
            // A capture also succeeds without the metadata slot. Every later
            // step would refuse it, so do not start a blocking job for it.
            if prepared.is_capture_busy_cached() {
                return Err(Contended);
            }
            Ok(PublicationSource::Joined(prepared, row))
        }
    }
}

/// Take the row for one attempt to prepare a publication. `None` means the
/// row was retired, or this turn may only use a free row and it was occupied.
async fn take_publication_permit(
    #[cfg(test)] state: &AppState,
    source: &Source,
    local: &server_table::NativeMemberWork,
    (previous, woke): (PublicationTurn, bool),
) -> Option<tokio::sync::OwnedMutexGuard<()>> {
    let permit = previous.take_permit(local, source.negative(), woke);
    #[cfg(test)]
    let permit = async {
        let probe = state
            .native_text
            .publication_turn_probe
            .lock()
            .unwrap()
            .take();
        if let Some(probe) = probe {
            probe
                .woke_from_idle
                .store(woke && previous.is_idle(), Ordering::SeqCst);
            probe.before.wait_once().await;
            let mut permit = std::pin::pin!(permit);
            std::future::poll_fn(|context| {
                let result = std::future::Future::poll(permit.as_mut(), context);
                if result.is_pending() {
                    probe.queued.notify_one();
                }
                result
            })
            .await
        } else {
            permit.await
        }
    };
    let permit = permit.await?;
    // A timer retry can queue ahead of an incoming Join and spend much
    // of its transport window proving an empty outbox. Keep save wakes
    // and checkpoint continuations in their original order.
    if previous.may_yield_to_join(woke)
        && matches!(source.selection, server_table::NativeSelection::Founder(_))
    {
        source
            .founder_join
            .before_scan(local, source.negative(), permit)
            .await
    } else {
        Some(permit)
    }
}

/// One attempt to select and seal the oldest saved message. `Ok(None)` means
/// the outbox is empty. Nothing has reached the network and the outbox still
/// holds the message, so a contended attempt can simply be made again.
async fn prepare_publication(
    state: &AppState,
    source: &Arc<Source>,
    local: &server_table::NativeMemberWork,
    turn: (PublicationTurn, bool),
) -> Result<Option<Publication>, PublicationRefusal> {
    // No App work or UI guard is captured until the permit is held.
    // An occupied row is not retried here. A turn that may only use a free
    // row has to end, and any other turn has already waited in the queue.
    let preparation_guard = take_publication_permit(
        #[cfg(test)]
        state,
        source,
        local,
        turn,
    )
    .await
    .ok_or(PublicationRefusal::Stopped)?;
    let original = capture_publication(state, source).await?;
    let work = source.clone();
    #[cfg(test)]
    let publication_started = SystemClock.monotonic_ms();
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let _local = preparation_guard;
        match original {
            PublicationSource::Founder(original) => original
                .prepare_founder_member_publication(work.scope.clone())
                .map(|prepared| prepared.map(Publication::Founder)),
            PublicationSource::Joined(original, row) => original
                .prepare_member_publication(&row, work.scope.clone(), &mut OsCryptoRng)
                .map(|prepared| prepared.map(Publication::Joined)),
        }
    })
    .await;
    #[cfg(test)]
    if matches!(source.selection, server_table::NativeSelection::Founder(_)) {
        governing_trace(
            source,
            "founder publication preparation",
            publication_started,
            prepared
                .as_ref()
                .map(|outcome| outcome.as_ref().map(Option::is_some)),
        );
    }
    match prepared {
        Ok(Ok(prepared)) => Ok(prepared),
        // A founder capture does not report an occupied metadata slot. It
        // surfaces here instead, from the lookup that starts the job.
        Ok(Err(V2MemberSaveRefusal::Busy)) => Err(PublicationRefusal::Contended),
        _ => Err(PublicationRefusal::Stopped),
    }
}

/// One attempt to take back the row and record that its message was sent.
///
/// The store takes the receipt only for a checkpoint that can go ahead, and
/// puts it back after a momentary refusal: an occupied lock, a running save or
/// a spent payment account. `Contended` therefore always means that the receipt
/// is still in the caller's slot. Any other refusal is final for it.
async fn checkpoint_publication(
    state: &AppState,
    source: &Arc<Source>,
    local: &server_table::NativeMemberWork,
    receipt: &Arc<std::sync::Mutex<Option<PublicationReceipt>>>,
) -> Result<(), PublicationRefusal> {
    use PublicationRefusal::{Contended, Stopped};
    // Always queue, even in a burst: the message has already been sent.
    let checkpoint_guard = local.foreground(source.negative()).await.ok_or(Stopped)?;
    let original = capture_publication(state, source).await?;
    let (work, receipt) = (source.clone(), receipt.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _local = checkpoint_guard;
        // Attempts run one at a time, so nothing else wants this slot. A
        // poisoned one means an earlier checkpoint panicked part way through.
        let mut receipt = receipt.lock().map_err(|_| Stopped)?;
        let result = match (original, receipt.take()) {
            (PublicationSource::Founder(original), Some(PublicationReceipt::Founder(sent))) => {
                let mut sent = Some(sent);
                let result = original.checkpoint_founder_member_publication(&mut sent, &work.scope);
                *receipt = sent.map(PublicationReceipt::Founder);
                result
            }
            (PublicationSource::Joined(original, _), Some(PublicationReceipt::Joined(sent))) => {
                let mut sent = Some(sent);
                let result = original.checkpoint_member_publication(
                    &mut sent,
                    &work.scope,
                    &mut OsCryptoRng,
                );
                *receipt = sent.map(PublicationReceipt::Joined);
                result
            }
            _ => return Err(Stopped),
        };
        match result {
            Ok(_) => Ok(()),
            Err(V2MemberSaveRefusal::Busy) if receipt.is_some() => Err(Contended),
            Err(_) => Err(Stopped),
        }
    })
    .await
    .unwrap_or(Err(Stopped))
}

/// What is known about the checkpoint of a message that was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Checkpoint {
    /// It is on disk.
    Recorded,
    /// Nothing was written, and the receipt is still unused.
    NotRecorded,
    /// The receipt was spent, but the step ended with an error. A check after
    /// the write can fail, so the outbox may have moved on.
    Unknown,
}

/// Finish a turn whose message was sent.
///
/// The window shows its own message with the state it last read. Nothing else
/// tells it that the outbox moved on, so without this notice an open chat goes
/// on showing the old state until its next slow poll. The notice only asks for a
/// new read of that one message, so it is also right when the outcome is not
/// known. It is sent at most once per publication attempt, never before the
/// checkpoint was tried, and does not claim that anybody received the message.
pub(super) async fn finish_checkpoint<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Source,
    message: Option<catcoms_replication::chat::ActionId>,
    checkpoint: Checkpoint,
) -> PublicationTurn {
    // Every attempt has returned its row permit by now, so waiting for the UI
    // guards inside this notice blocks nobody.
    if let (Some(message), true) = (message, checkpoint != Checkpoint::NotRecorded) {
        source.notify_own(app, state, message).await;
    }
    match checkpoint {
        Checkpoint::Recorded => PublicationTurn::Checkpointed,
        Checkpoint::NotRecorded | Checkpoint::Unknown => PublicationTurn::Retry,
    }
}

/// Send the oldest saved message and record that it was sent. Both local steps
/// wait out short contention, and neither holds the row while it waits.
pub(super) async fn publish_debt<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Arc<Source>,
    local: &server_table::NativeMemberWork,
    turn: (PublicationTurn, bool),
) -> PublicationTurn {
    let prepared = match retry_publication(source.negative(), &SystemClock, || {
        prepare_publication(state, source, local, turn)
    })
    .await
    {
        Some(Some(prepared)) => prepared,
        Some(None) => {
            return match &source.selection {
                server_table::NativeSelection::Joined(_) => PublicationTurn::JoinedIdle,
                server_table::NativeSelection::Founder(_) => PublicationTurn::FounderIdle,
            };
        }
        None => return PublicationTurn::Retry,
    };
    #[cfg(test)]
    let traced = match &prepared {
        Publication::Founder(_) => None,
        Publication::Joined(prepared) => prepared
            .item_for_test()
            .map(|(action, send)| (action, hex::encode(action.as_bytes()), send)),
    };
    #[cfg(test)]
    if let Some((_, action, send)) = &traced {
        eprintln!("chat publication row {local:p} prepared {action}, send {send}");
    }
    #[cfg(test)]
    if let Some((action, _, true)) = &traced {
        let probe = state
            .native_text
            .founder_archive_probe
            .lock()
            .unwrap()
            .clone();
        if let Some(probe) = probe.filter(|probe| probe.live_action.set(*action).is_ok()) {
            // The original send is fully prepared and holds no local row
            // or file guard while the fixture waits for the archive request.
            let mut scope = source.negative();
            tokio::select! {
                biased;
                _ = scope.cancelled() => return PublicationTurn::Retry,
                _ = probe.live_publish.wait_once() => {}
            }
        }
    }
    let submitted = match prepared {
        Publication::Founder(prepared) => prepared
            .submit()
            .await
            .map(|receipt| receipt.map(PublicationReceipt::Founder)),
        Publication::Joined(prepared) => prepared
            .submit()
            .await
            .map(|receipt| receipt.map(PublicationReceipt::Joined)),
    };
    #[cfg(test)]
    if let Some((_, action, _)) = &traced {
        eprintln!(
            "chat publication row {local:p} submitted {action}: {:?}",
            submitted.as_ref().map(Option::is_some)
        );
    }
    let Ok(Some(receipt)) = submitted else {
        return PublicationTurn::Retry;
    };
    // A confirmed send already owns an exact receipt. Wait for the user
    // operation to release local work so this receipt can be checkpointed.
    // The receipt stays here across every retry. Dropping it would leave the
    // sent message in the outbox, to be sent again ahead of newer ones.
    let message = receipt.projection_target_data();
    let receipt = Arc::new(std::sync::Mutex::new(Some(receipt)));
    let checkpointed = retry_publication(source.negative(), &SystemClock, || {
        checkpoint_publication(state, source, local, &receipt)
    })
    .await
    .is_some();
    #[cfg(test)]
    if let Some((_, action, _)) = &traced {
        eprintln!("chat publication row {local:p} checkpointed {action}: {checkpointed}");
    }
    let checkpoint = if checkpointed {
        Checkpoint::Recorded
    } else if receipt.lock().is_ok_and(|unused| unused.is_some()) {
        Checkpoint::NotRecorded
    } else {
        Checkpoint::Unknown
    };
    finish_checkpoint(app, state, source, message, checkpoint).await
}

async fn capture_admitted_joined_request(
    state: &AppState,
    source: &Source,
    waiting: &dyn catcoms_rt::RequestAuthority,
    #[cfg(test)] probe_dependency: bool,
) -> Option<(tokio::sync::OwnedMutexGuard<()>, JoinedPreparation)> {
    let mut scope = source.negative();
    // One original responder owns the wait. A contended table releases the
    // row and retries under the same lower request and row authority.
    loop {
        let permit = source
            .member_work
            .foreground_for_request(scope.clone(), waiting);
        #[cfg(test)]
        let permit = super::tests::observe_queued_turn(
            permit,
            if probe_dependency {
                &state.native_text.join_dependency_pending
            } else {
                &state.native_text.join_governing_pending
            },
        );
        let local = permit.await?;
        let prepared = tokio::select! {
            biased;
            _ = waiting.revoked() => return None,
            prepared = source.try_capture_joined(state) => prepared,
        };
        let prepared = prepared.and_then(|(original, row)| {
            if original.is_capture_busy_cached() {
                Err(JoinedCaptureRefusal::Busy)
            } else {
                Ok((original, row))
            }
        });
        match prepared {
            Ok(prepared) => return Some((local, prepared)),
            Err(JoinedCaptureRefusal::Stale) => return None,
            Err(_refusal @ (JoinedCaptureRefusal::TableBusy | JoinedCaptureRefusal::Busy)) => {
                drop(local);
                #[cfg(test)]
                if matches!(_refusal, JoinedCaptureRefusal::TableBusy) {
                    let probe = if probe_dependency {
                        &state.native_text.join_dependency_table_busy
                    } else {
                        &state.native_text.join_governing_table_busy
                    };
                    if let Some(entered) = probe.lock().unwrap().take() {
                        let _ = entered.send(());
                    }
                }
                tokio::select! {
                    biased;
                    _ = waiting.revoked() => return None,
                    _ = scope.cancelled() => return None,
                    _ = SystemClock.sleep(Duration::from_millis(25)) => {}
                }
            }
        }
    }
}

async fn serve_dependencies<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source: Arc<Source>,
    mut provider: NativeTextJoinedDependencyProvider,
) {
    let state = app.state::<AppState>();
    loop {
        while let Some(request) = provider.next().await {
            let waiting = request.cancellation_authority();
            #[cfg(test)]
            let probe = {
                let probe = state
                    .native_text
                    .founder_archive_probe
                    .lock()
                    .unwrap()
                    .clone();
                if let Some(probe) = &probe {
                    let exact = request.current_data().is_some_and(|(_, wire)| {
                        catcoms_sync::owner_v2::OpenedV2MemberDependencyRequest::recognizes_archive_relay(wire)
                    });
                    if exact && probe.waiting.set(waiting.clone()).is_ok() {
                        tokio::select! {
                            _ = waiting.revoked() => {}
                            _ = probe.exact.wait_once() => {}
                        }
                    }
                }
                probe
            };
            let mut retained = Some(request);
            for retried in [false, true] {
                #[cfg(test)]
                let queued = SystemClock.monotonic_ms();
                let Some((local, (original, row))) = capture_admitted_joined_request(
                    &state,
                    &source,
                    waiting.as_ref(),
                    #[cfg(test)]
                    true,
                )
                .await
                else {
                    break;
                };
                let work = source.clone();
                #[cfg(test)]
                let probe = probe.clone();
                let result = tauri::async_runtime::spawn_blocking(move || {
                    let _local = local;
                    let mut request = retained;
                    #[cfg(test)]
                    let serving = SystemClock.monotonic_ms();
                    #[cfg(test)]
                    let purpose = request
                        .as_ref()
                        .and_then(|request| request.current_data())
                        .map(|(_, wire)| {
                            use catcoms_sync::owner_v2::{
                                OpenedV2ArchiveHistoryRequest, OpenedV2MemberDependencyRequest,
                                OpenedV2MemberHistoryRequest, OpenedV2RemovedReviewRequest,
                            };
                            if OpenedV2ArchiveHistoryRequest::recognizes(wire) {
                                "archive inventory"
                            } else if OpenedV2MemberDependencyRequest::recognizes_archive_relay(
                                wire,
                            ) {
                                "archive original"
                            } else if OpenedV2MemberHistoryRequest::recognizes(wire) {
                                "own-outbox inventory"
                            } else if OpenedV2RemovedReviewRequest::recognizes(wire) {
                                "removed-post review"
                            } else {
                                "own original"
                            }
                        });
                    let result = original.serve_retained_dependency_request(
                        &row,
                        work.channel,
                        &mut request,
                        work.scope.clone(),
                        &mut OsCryptoRng,
                    );
                    drop(_local);
                    #[cfg(test)]
                    eprintln!("joined dependency row {:p} {purpose:?} queued {queued}, serving {serving}, finished {} ms, retry {retried}, success {}", Arc::as_ptr(work.member_work()), SystemClock.monotonic_ms(), result.is_ok());
                    #[cfg(test)]
                    if let Err(ref failure) = result {
                        eprintln!("joined dependency provider refused {purpose:?}: {failure:?}");
                        if purpose == Some("archive inventory")
                            && *failure == V2MemberSaveRefusal::Stale
                        {
                            if let Some(probe) = probe {
                                probe.denied.notify_one();
                            }
                        }
                    }
                    (result, request)
                })
                .await;
                let Ok((Err(V2MemberSaveRefusal::Busy), Some(request))) = result else {
                    break;
                };
                if retried {
                    break;
                }
                // App has issued no reply and holds no receiver guard. Keep
                // the original lower responder through one short local retry.
                retained = Some(request);
                let mut scope = source.negative();
                tokio::select! {
                    biased;
                    _ = waiting.revoked() => break,
                    _ = scope.cancelled() => break,
                    _ = SystemClock.sleep(std::time::Duration::from_millis(25)) => {}
                }
            }
        }
        // Membership selection revokes the old scope and its queued replies.
        // Capture the current original row before registering a new provider.
        drop(provider);
        #[cfg(test)]
        {
            let edge = state
                .native_text
                .join_dependency_reopen_edge
                .lock()
                .unwrap()
                .take();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let Some(current) =
            attach_joined_dependency_provider(&state, &source, ProviderPhase::Replacement, || {})
                .await
        else {
            return;
        };
        provider = current;
    }
}

async fn wait_to_retry_join(source: &Source, responder: &catcoms_rt::Responder) -> bool {
    let mut scope = source.negative();
    tokio::select! {
        biased;
        _ = responder.cancelled() => false,
        _ = scope.cancelled() => false,
        _ = SystemClock.sleep(std::time::Duration::from_millis(100)) => true,
    }
}

async fn capture_pending_join(
    state: &AppState,
    source: &Source,
    responder: &catcoms_rt::Responder,
    mut same_turn: Option<tokio::sync::OwnedMutexGuard<()>>,
    #[cfg(test)] probe: Option<&super::tests::FounderJoinCaptureProbe>,
) -> Option<(tokio::sync::OwnedMutexGuard<()>, Preparation)> {
    if !responder.is_current() {
        return None;
    }
    loop {
        let local = match same_turn.take() {
            Some(local) => local,
            None => {
                source
                    .founder_join
                    .take_join_turn(
                        &source.member_work,
                        source.negative(),
                        responder.cancellation_authority(),
                    )
                    .await?
            }
        };
        #[cfg(test)]
        if let Some(probe) = probe {
            tokio::select! {
                biased;
                _ = responder.cancelled() => return None,
                _ = probe.before.wait_once() => {}
            }
        }
        let prepared = tokio::select! {
            biased;
            _ = responder.cancelled() => return None,
            prepared = source.try_capture_founder(state) => prepared,
        };
        match prepared {
            Ok(prepared) if responder.is_current() => return Some((local, prepared)),
            Err(AttachFounder::Contended) => {
                // Local capture has no App effect. Keep the original
                // responder while another row operation gets its turn.
                drop(local);
                #[cfg(test)]
                if let Some(probe) = probe {
                    probe.busy.notify_one();
                }
                if !wait_to_retry_join(source, responder).await {
                    return None;
                }
            }
            _ => return None,
        }
    }
}

enum JoinTurn {
    Continue(tokio::sync::OwnedMutexGuard<()>),
    Finished,
}

async fn serve<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Source,
    mut requests: catcoms_net::NativeChatJoinRequests,
) {
    while let Some(TransportEvent::Request {
        from: requester,
        proto,
        data,
        responder,
        ..
    }) = requests.next().await
    {
        let connection = responder.original_connection();
        let state = app.state::<AppState>();
        let (turn, mut roster_dirty) =
            serve_join(&state, source, requester, proto, &data, responder, None).await;
        if let JoinTurn::Continue(local) = turn {
            #[cfg(test)]
            let probe = state
                .native_text
                .founder_join_continuation_probe
                .lock()
                .unwrap()
                .clone();
            #[cfg(test)]
            if probe.is_some() {
                // The fixture controls when the second TCP request is
                // buffered. The production continuation never waits here.
                tokio::time::timeout(std::time::Duration::from_secs(5), async {
                    while requests.pending_count_for_test() == 0 {
                        SystemClock.sleep(std::time::Duration::from_millis(5)).await;
                    }
                })
                .await
                .expect("the exact retry reached the original paid inbox");
            }
            // Never wait for the retry with the row held. A different or
            // absent request leaves the next turn to the normal row FIFO.
            // Release the retired first frame before the next handler can
            // block. The replacement holds only its own transport credit.
            if let Some(TransportEvent::Request {
                from,
                proto,
                data,
                responder,
            }) =
                connection.and_then(|lease| requests.try_take_same_join(requester, &lease, data))
            {
                let (_, dirty) =
                    serve_join(&state, source, from, proto, &data, responder, Some(local)).await;
                roster_dirty |= dirty;
            }
        } else {
            drop(data);
        }
        // The local Add can commit before either lower request receives a Welcome.
        // Refresh even when the same connection has no continuation to deliver it.
        if roster_dirty {
            source.member_work.publication_wake.notify_one();
            source.notify_membership(app, &state, false).await;
        }
        if source.scope.is_cancelled() {
            return;
        }
    }
}

async fn serve_join(
    state: &AppState,
    source: &Source,
    _requester: catcoms_rt::PeerId,
    proto: catcoms_rt::ProtocolId,
    data: &bytes::Bytes,
    responder: catcoms_rt::Responder,
    mut same_turn: Option<tokio::sync::OwnedMutexGuard<()>>,
) -> (JoinTurn, bool) {
    let mut roster_dirty = false;
    if !responder.is_current() {
        return (JoinTurn::Finished, false);
    }
    // A continuation can try its original operation once before other
    // row users. It cannot confer the same preference on a third packet.
    let may_continue = same_turn.is_none();
    #[cfg(test)]
    let probe = may_continue
        .then(|| {
            state
                .native_text
                .founder_join_capture_probe
                .lock()
                .unwrap()
                .take()
        })
        .flatten();
    #[cfg(test)]
    let mut refusal = None;
    let mut pending = Some(responder);
    for attempt in 0..2 {
        let Some(original) = pending.as_ref() else {
            break;
        };
        let Some((local, prepared)) = capture_pending_join(
            state,
            source,
            original,
            same_turn.take(),
            #[cfg(test)]
            probe.as_deref().filter(|probe| !probe.before_app),
        )
        .await
        else {
            break;
        };
        #[cfg(test)]
        if let Some(probe) = probe.as_ref().filter(|probe| probe.before_app) {
            tokio::select! {
                biased;
                _ = original.cancelled() => break,
                _ = probe.before.wait_once() => {}
            }
        }
        let scope = source.negative();
        let original_row = scope.clone();
        let body = data.clone();
        let waiting = original.cancellation_authority();
        #[cfg(test)]
        let continuation_probe = state
            .native_text
            .founder_join_continuation_probe
            .lock()
            .unwrap()
            .clone();
        #[cfg(test)]
        let recovery_probe = state
            .native_text
            .founder_join_recovery_probe
            .lock()
            .unwrap()
            .clone();
        #[cfg(test)]
        let attempt_refusal = {
            if attempt == 0 && may_continue {
                refusal = state.native_text.first_join_refusal.lock().unwrap().take();
            }
            refusal.clone()
        };
        #[cfg(test)]
        let started = SystemClock.monotonic_ms();
        // One blocking handler runs at a time. App takes the responder
        // before entering either Join writer. A refusal after that cut
        // cannot cause another job for this request.
        let served = tauri::async_runtime::spawn_blocking(move || {
            let mut pending = pending;
            #[cfg(test)]
            let continued = continuation_probe.clone().filter(|_| !may_continue);
            let serve = move || {
                let mut dirty = false;
                let (result, retained_request) = prepared
                    .serve_connected_join_observing_membership(
                        proto,
                        &body,
                        &mut pending,
                        scope,
                        &mut dirty,
                    );
                #[cfg(test)]
                if let Some(probe) = continued.filter(|_| result.is_ok()) {
                    // Record actual App reply admission while the row
                    // still belongs to this retry.
                    probe.joined_same_turn.store(true, Ordering::SeqCst);
                }
                let continuation = (may_continue
                    && retained_request
                    && matches!(result, Err(V2MemberSaveRefusal::Cancelled))
                    && !original_row.is_cancelled()
                    && !waiting.authorized())
                .then_some(local);
                (result, pending, continuation, dirty)
            };
            #[cfg(test)]
            if let Some(probe) = recovery_probe {
                return Preparation::with_join_delivery_hook_for_test(
                    move |delivery, cancellation| probe.observe(delivery, cancellation),
                    serve,
                );
            }
            #[cfg(test)]
            if let Some(probe) = continuation_probe.filter(|_| may_continue && attempt == 0) {
                if probe.before_cover {
                    return catcoms_app::store::PreparedV2TextHost::<
                        catcoms_net::MeshService,
                        OsCryptoRng,
                    >::with_join_preparation_hook_for_test(
                        move |cancellation| probe.wait_for_first_request(cancellation),
                        serve,
                    );
                }
                return Preparation::with_join_delivery_hook_for_test(
                    move |delivery, cancellation| {
                        *probe.first_reply.lock().unwrap() = Some(blake3::hash(delivery));
                        probe.wait_for_first_request(cancellation);
                    },
                    serve,
                );
            }
            #[cfg(test)]
            if let Some(probe) = attempt_refusal {
                use super::tests::FirstJoinRefusalCut;
                use catcoms_app::store::NativeTextColdFounderSource;
                let (result, reached) = match probe.cut {
                    FirstJoinRefusalCut::Reserved => {
                        NativeTextColdFounderSource::with_first_join_reservation_refusal_for_test(
                            serve,
                        )
                    }
                    FirstJoinRefusalCut::LaterReserved => {
                        NativeTextColdFounderSource::with_later_join_reservation_refusal_for_test(
                            serve,
                        )
                    }
                    FirstJoinRefusalCut::Staged { archive_covered } => {
                        NativeTextColdFounderSource::with_staged_add_refusal_for_test(
                            archive_covered,
                            serve,
                        )
                    }
                    cut => NativeTextColdFounderSource::with_first_join_refusal_for_test(
                        matches!(cut, FirstJoinRefusalCut::BeforeFence),
                        serve,
                    ),
                };
                if reached {
                    probe.reached.notify_one();
                }
                return result;
            }
            serve()
        })
        .await;
        #[cfg(test)]
        governing_trace(
            source,
            "founder Join handler",
            started,
            (
                _requester,
                served.as_ref().map(|(result, pending, local, _)| {
                    (result, pending.is_some(), local.is_some())
                }),
            ),
        );
        if let Ok((_, _, _, dirty)) = &served {
            roster_dirty |= dirty;
        }
        match served {
            Ok((Ok(()), _, _, _)) => return (JoinTurn::Finished, roster_dirty),
            Ok((Err(V2MemberSaveRefusal::Cancelled), _, Some(local), _)) => {
                return (JoinTurn::Continue(local), roster_dirty);
            }
            Ok((Err(V2MemberSaveRefusal::Busy), Some(original), None, _)) if attempt == 0 => {
                // Only a proven pre-entry Busy can return the original
                // responder. The blocking call released its row first.
                #[cfg(test)]
                if let Some(probe) = probe.as_ref().filter(|probe| probe.before_app) {
                    probe.busy.notify_one();
                }
                if !wait_to_retry_join(source, &original).await {
                    break;
                }
                pending = Some(original);
            }
            _ => break,
        }
    }
    (JoinTurn::Finished, roster_dirty)
}

async fn serve_governing<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Source,
    mut requests: catcoms_net::NativeChatJoinRequests,
) {
    while let Some(TransportEvent::Request {
        from: _requester,
        proto,
        data,
        responder,
        ..
    }) = requests.next().await
    {
        #[cfg(test)]
        let started = SystemClock.monotonic_ms();
        if !responder.is_current() {
            continue;
        }
        let at_tip = || {
            source.selection.founder().is_some_and(|original| {
                !source.scope.is_cancelled() && original.is_at_cached_governing_tip(proto, &data)
            })
        };
        if at_tip() {
            #[cfg(test)]
            governing_trace(source, "founder tip", started, (_requester, "no successor"));
            continue;
        }
        #[cfg(test)]
        let probe = app
            .state::<AppState>()
            .native_text
            .founder_governing_reply_probe
            .lock()
            .unwrap()
            .clone()
            .filter(|probe| probe.peer == _requester);
        #[cfg(test)]
        if let Some(probe) = &probe {
            probe.requests.fetch_add(1, Ordering::SeqCst);
            probe.hold.wait_once().await;
        }
        let waiting = responder.cancellation_authority();
        #[cfg(test)]
        let batch_probe = probe.as_ref().and_then(|probe| probe.batch.as_ref());
        #[cfg(test)]
        if let Some(probe) = batch_probe {
            tokio::select! {
                _ = waiting.revoked() => continue,
                _ = async {
                    while requests.pending_count_for_test() < probe.expected {
                        SystemClock.sleep(std::time::Duration::from_millis(5)).await;
                    }
                } => {}
            }
        }
        let mut extra = [const { None }; catcoms_net::NATIVE_CHAT_GOVERNING_BATCH - 1];
        let mut source_scope = source.negative();
        let row_turn = source.member_work.foreground(source_scope.clone());
        tokio::pin!(row_turn);
        #[cfg(test)]
        let mut row_turn = std::pin::pin!(std::future::poll_fn(|cx| {
            let outcome = std::future::Future::poll(row_turn.as_mut(), cx);
            if outcome.is_pending() {
                if let Some(probe) = batch_probe {
                    probe.queued.notify_one();
                }
            }
            outcome
        }));
        let mut live_waiter = waiting.clone();
        let local = loop {
            // Keep the original FIFO turn if another paid, byte-identical
            // request is already queued when the current waiter retires.
            // Each pickup uses one extra slot for the rest of this turn.
            tokio::select! {
                biased;
                _ = source_scope.cancelled() => break None,
                _ = live_waiter.revoked() => {
                    let Some(slot) = extra.iter_mut().find(|slot| slot.is_none()) else {
                        break None;
                    };
                    let Some(pending) = requests.try_take_same_governing(proto, &data) else {
                        break None;
                    };
                    let Some(next) = pending.cancellation_authority() else {
                        break None;
                    };
                    *slot = Some(pending);
                    live_waiter = next;
                    #[cfg(test)]
                    if let Some(probe) = batch_probe {
                        probe.continued.notify_one();
                    }
                }
                local = &mut row_turn => break local,
            }
        };
        let Some(local) = local else {
            #[cfg(test)]
            governing_trace(
                source,
                "founder row wait",
                started,
                (_requester, "request or row retired"),
            );
            continue;
        };
        // The warm runtime may have been loaned out when the request was
        // dequeued. Recheck this suppression-only observation now that this
        // request owns the original row, before entering another disk proof.
        if at_tip() {
            drop(local);
            #[cfg(test)]
            governing_trace(
                source,
                "founder tip after wait",
                started,
                (_requester, "no successor"),
            );
            continue;
        }
        #[cfg(test)]
        governing_trace(source, "founder permit", started, "admitted");
        requests.collect_same_governing(proto, &data, &mut extra);
        let extra_wait = extra.each_ref().map(|request| {
            request
                .as_ref()
                .and_then(|pending| pending.cancellation_authority())
        });
        let retire_extras = || async {
            for waiting in extra_wait.iter().flatten() {
                waiting.revoked().await;
            }
        };
        #[cfg(test)]
        if let Some(probe) = batch_probe {
            assert_eq!(extra_wait.iter().flatten().count(), probe.expected);
            probe.admitted.wait_once().await;
        }
        let all_retired = async {
            tokio::join!(waiting.revoked(), retire_extras());
        };
        #[cfg(test)]
        let capture_start = SystemClock.monotonic_ms();
        let state = app.state::<AppState>();
        let prepared = tokio::select! {
            biased;
            _ = all_retired => {
                #[cfg(test)]
                {
                    drop(local);
                    governing_trace(source, "founder capture", started, "request retired");
                }
                continue;
            },
            prepared = source.capture(&state) => prepared,
        };
        let Some(prepared) = prepared else {
            #[cfg(test)]
            {
                drop(local);
                governing_trace(source, "founder capture", started, "unavailable");
            }
            continue;
        };
        #[cfg(test)]
        governing_trace(source, "founder capture", capture_start, "ready");
        // A pending warm Add can leave no installed Head for any reply.
        // The checked capture can establish this refusal locally. Release
        // the row without waiting for an unnecessary blocking task.
        if prepared.can_omit_governing_reply() {
            drop(local);
            #[cfg(test)]
            governing_trace(
                source,
                "founder governing omission",
                started,
                (_requester, "no installed Head"),
            );
            continue;
        }
        #[cfg(test)]
        let reply_start = SystemClock.monotonic_ms();
        let scope = source.negative();
        let _served = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.serve_connected_governing_requests(proto, &data, responder, extra, scope)
        })
        .await;
        #[cfg(test)]
        governing_trace(
            source,
            "founder reply admission",
            reply_start,
            (_requester, _served),
        );
    }
}
