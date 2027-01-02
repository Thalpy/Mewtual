//! Discover IDs in an approved connected member's own durable outbox.
//! Applying those originals still goes through exact dependency fetch and
//! the signed-action receiver. Cursor progress alone never covers a write.
use super::dependencies::{
    DependencyProvenance, NativeTextJoinedArchiveDependency, NativeTextJoinedDependencyExchange,
    ReplyPayment, ScopeAuthority, REPLY_FEE,
};
use super::*;
use crate::store::persistence::v2_member_outbox::{DispositionCode, MemberEntryStatus};
use catcoms_net::{
    NativeChatMemberDependencyExchange, NativeChatMemberDependencyIncoming,
    NativeChatMemberDependencyObservation, NativeChatMemberInventoryExchange,
    NativeWorkspaceFileExchange, NativeWorkspaceStudioExchange,
};
use catcoms_replication::chat::Body;
use catcoms_rt::{ConnectionLease, TransportError};
use catcoms_sync::owner_v2::{
    PreparedAuthorCopyRequest, PreparedV2ArchiveHistoryRequest, PreparedV2MemberHistoryRequest,
    PreparedWorkspaceFilePage, PreparedWorkspaceStudioPage, V2ArchiveHistoryCursor,
    V2ArchiveHistoryPage, V2MemberHistoryCursor, V2MemberHistoryEntry, V2MemberHistoryPage,
    VerifiedAuthorCopy, WorkspaceFilePage, WorkspaceFileWindow, WorkspaceStudioPage,
    WorkspaceStudioPull, V2_MEMBER_HISTORY_PAGE_SPAN,
};

catcoms_rt::redacted_debug! {
    NativeTextJoinedHistoryExchange;
    NativeTextJoinedHistoryResponse;
    NativeTextJoinedHistoryPage;
}

// A page can wait between turns. Pay for its bounded IDs, approval, and
// row/lease observations without retaining the departed wire buffers.
const PARKED_PAGE_FEE: usize = 8 * 1024;
// Archive pages also pay for the worker's bounded stack of exact signed
// identities while it drops a child's paid ledger to ask for a parent.
const ARCHIVE_ANCESTRY_FEE: usize = 4 * 1024;

enum ConnectedExchange {
    AuthorCopy(NativeChatMemberDependencyExchange),
    Inventory(NativeChatMemberInventoryExchange),
    File(NativeWorkspaceFileExchange),
    Studio(NativeWorkspaceStudioExchange),
}

pub struct NativeTextJoinedHistoryExchange {
    transport: ConnectedExchange,
    request: HistoryRequest,
    source: HistoryQuery,
    wire_scope: HistoryWireScope,
}

enum HistoryCursor {
    AuthorCopy(ActionId, crate::store::NativeTextCopyHolder),
    File(WorkspaceFileWindow),
    Studio(WorkspaceStudioPull),
    Own(V2MemberHistoryCursor),
    Archive {
        cursor: Option<V2ArchiveHistoryCursor>,
        after: Option<ActionId>,
    },
}

enum HistoryRequest {
    AuthorCopy(PreparedAuthorCopyRequest),
    File(PreparedWorkspaceFilePage),
    Studio(PreparedWorkspaceStudioPage),
    Own(PreparedV2MemberHistoryRequest),
    Archive(PreparedV2ArchiveHistoryRequest, Option<ActionId>),
}

impl HistoryRequest {
    fn wire_data(&self) -> &[u8] {
        match self {
            Self::AuthorCopy(request) => request.wire_data(),
            Self::File(request) => request.wire_data(),
            Self::Studio(request) => request.wire_data(),
            Self::Own(request) => request.wire_data(),
            Self::Archive(request, _) => request.wire_data(),
        }
    }
}

enum HistoryPage {
    AuthorCopy(Option<VerifiedAuthorCopy>),
    File(WorkspaceFilePage),
    Studio(WorkspaceStudioPage),
    Own(V2MemberHistoryPage),
    Archive {
        page: V2ArchiveHistoryPage,
        highest: Option<ActionId>,
        proof: Arc<ArchivePageProof>,
    },
}

/// Identity of one opened archive page. Ancestry tickets retain this
/// identity without retaining wire buffers or an active native command.
pub(super) struct ArchivePageProof(());

impl HistoryPage {
    fn contains(&self, action: ActionId) -> bool {
        match self {
            Self::AuthorCopy(_) | Self::File(_) | Self::Studio(_) => false,
            Self::Own(page) => page.entries().iter().any(|entry| entry.action == action),
            Self::Archive { page, .. } => page.actions().binary_search(&action).is_ok(),
        }
    }

    fn continuation(&self) -> Option<HistoryCursor> {
        match self {
            Self::AuthorCopy(_) | Self::File(_) | Self::Studio(_) => None,
            Self::Own(page) => page.continuation().map(HistoryCursor::Own),
            Self::Archive { page, highest, .. } => Some(HistoryCursor::Archive {
                cursor: Some(page.continuation()?),
                after: *highest,
            }),
        }
    }
}

struct HistoryQuery {
    row: NativeTextJoinedRowSelection,
    peer: PeerId,
    admission: OwnerBodyId,
    channel: u128,
    observation: NativeChatMemberDependencyObservation,
    connection: ConnectionLease,
    sweep_approval: RequestCancellation,
    signal: RequestCancellation,
    _fee: CatalogReadReservation,
}

// Only a live request/response holds a captured native command and the
// maximum wire reservation. Parked pages keep row and selection observations.
struct HistoryWireScope {
    signal: RequestCancellation,
    _invocation: watch::Sender<bool>,
}

catcoms_rt::redacted_debug! { HistoryContactScope; }

pub(super) struct HistoryContactScope {
    approval: RequestCancellation,
    caller: RequestCancellation,
}

impl HistoryContactScope {
    pub(super) fn constrain(
        approval: RequestCancellation,
        caller: RequestCancellation,
    ) -> RequestCancellation {
        caller
            .clone()
            .with_authority(Arc::new(Self { approval, caller }))
    }
}

#[async_trait::async_trait]
impl RequestAuthority for HistoryContactScope {
    fn authorized(&self) -> bool {
        !self.caller.is_cancelled() && !self.approval.is_cancelled()
    }

    async fn revoked(&self) {
        let (mut caller, mut approval) = (self.caller.clone(), self.approval.clone());
        tokio::select! {
            _ = caller.cancelled() => {},
            _ = approval.cancelled() => {},
        }
    }
}

impl HistoryQuery {
    fn constrain_turn(
        previous: Option<&RequestCancellation>,
        current: RequestCancellation,
        caller: RequestCancellation,
    ) -> (RequestCancellation, RequestCancellation) {
        let signal = HistoryContactScope::constrain(current.clone(), caller);
        match previous {
            Some(first) => (
                first.clone(),
                HistoryContactScope::constrain(first.clone(), signal),
            ),
            None => (current, signal),
        }
    }

    fn is_current(&self, selection: &NativeTextJoinedRowSelection) -> bool {
        selection.same_original(&self.row)
            && selection.is_current_cached()
            && self.observation.is_current_cached()
            && !self.signal.is_cancelled()
    }
}

/// One paid reply. Opening it requires the actual original native row again.
pub struct NativeTextJoinedHistoryResponse {
    wire: bytes::Bytes,
    request: HistoryRequest,
    source: HistoryQuery,
    wire_scope: HistoryWireScope,
}

impl NativeTextJoinedHistoryResponse {
    /// Negative observation for the owning local retry. The complete
    /// opener still checks the exact selection, approval, and reply.
    pub fn is_current_cached(&self) -> bool {
        !self.wire_scope.signal.is_cancelled() && self.source.is_current(&self.source.row)
    }
}

/// Bounded hints from the original request. The caller keeps the same
/// connection and row live while turning any ID into an exact fetch.
pub struct NativeTextJoinedHistoryPage {
    page: HistoryPage,
    query: HistoryQuery,
}

#[async_trait::async_trait]
impl RequestAuthority for NativeTextJoinedHistoryPage {
    fn authorized(&self) -> bool {
        self.is_current_cached()
    }
    async fn revoked(&self) {
        self.retired().await
    }
}

impl NativeTextJoinedHistoryPage {
    /// Observation of the actual originally captured TCP generation only.
    /// Test DATA cannot mint a connection, rebind a page or authorize a fetch.
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn original_connection_live_for_test(
        &self,
    ) -> bool {
        self.query.connection.is_live()
    }

    /// The archived IDs belong to this exact holder grant. An inventory and
    /// its admission alone cannot confirm possession of any signed bytes.
    pub fn archive_holder(&self) -> Option<[u8; 32]> {
        (matches!(self.page, HistoryPage::Archive { .. }) && self.is_current_cached())
            .then(|| *self.query.admission.as_bytes())
    }

    pub(super) fn holder_for_response(&self, source: &DependencyProvenance) -> Option<[u8; 32]> {
        match (&self.page, source) {
            (
                HistoryPage::Archive { proof, .. },
                DependencyProvenance::ArchivePage {
                    proof: from,
                    own_author: None,
                },
            ) if Arc::ptr_eq(proof, from) => self.archive_holder(),
            _ => None,
        }
    }

    pub fn data(&self) -> Option<&V2MemberHistoryPage> {
        match &self.page {
            HistoryPage::Own(page) if self.is_current_cached() => Some(page),
            _ => None,
        }
    }

    /// The scanned start, next start and proven end of an own-outbox page.
    /// The worker uses them to order later slices, never to accept an action.
    pub fn own_span(&self) -> Option<(u64, u64, u64)> {
        self.data().map(V2MemberHistoryPage::span)
    }

    pub fn is_current_cached(&self) -> bool {
        self.query.is_current(&self.query.row)
    }

    /// Wait for the original contact approval, request scope or connection
    /// to retire. A new connection to the same peer cannot wake this page.
    pub async fn retired(&self) {
        if !self.is_current_cached() {
            return;
        }
        let mut signal = self.query.signal.clone();
        tokio::select! {
            _ = signal.cancelled() => {},
            _ = self.query.connection.revoked() => {},
        }
    }

    #[cfg(feature = "native-chat-test-hooks")]
    #[doc(hidden)]
    pub fn current_checks_for_test(&self) -> (bool, bool, bool) {
        (
            self.query.row.is_current_cached(),
            self.query.observation.is_current_cached(),
            !self.query.signal.is_cancelled(),
        )
    }

    /// Only a successfully opened page on this still-live registered row exposes bytes.
    pub fn file_page(&self) -> Option<&WorkspaceFilePage> {
        match &self.page {
            HistoryPage::File(page) if self.is_current_cached() => Some(page),
            _ => None,
        }
    }

    pub fn author_copy(&self) -> Option<&VerifiedAuthorCopy> {
        match &self.page {
            HistoryPage::AuthorCopy(copy) if self.is_current_cached() => copy.as_ref(),
            _ => None,
        }
    }

    pub fn studio_page(&self) -> Option<&WorkspaceStudioPage> {
        match &self.page {
            HistoryPage::Studio(page) if self.is_current_cached() => Some(page),
            _ => None,
        }
    }

    /// A fair background sweep parks only the exact grant and P1 continuation.
    /// Release every decoded operation and its payment before visiting another peer.
    pub fn into_studio_continuation(mut self) -> Option<Self> {
        if !self.is_current_cached() {
            return None;
        }
        let HistoryPage::Studio(page) = &mut self.page else {
            return None;
        };
        let catcoms_replication::studio::catchup::StudioPageOutcome::Page(batch) =
            &mut page.outcome
        else {
            return None;
        };
        batch.next.as_ref()?;
        batch.operations = Vec::new();
        self.query._fee = self.query._fee.retain_bytes(PARKED_PAGE_FEE).ok()?;
        Some(self)
    }

    pub fn action_at(&self, index: usize) -> Option<ActionId> {
        if !self.is_current_cached() {
            return None;
        }
        match &self.page {
            HistoryPage::AuthorCopy(_) | HistoryPage::File(_) | HistoryPage::Studio(_) => None,
            HistoryPage::Own(page) => page.entries().get(index).map(|entry| entry.action),
            HistoryPage::Archive { page, .. } => page.actions().get(index).copied(),
        }
    }
}

impl NativeTextJoinedHistoryExchange {
    pub async fn receive(self) -> Result<NativeTextJoinedHistoryResponse, TransportError> {
        let data = self.request.wire_data();
        let scope = self.wire_scope.signal.clone();
        let wire = match self.transport {
            ConnectedExchange::AuthorCopy(lane) => lane.request(data, scope).await?,
            ConnectedExchange::Inventory(lane) => lane.request(data, scope).await?,
            ConnectedExchange::File(lane) => lane.request(data, scope).await?,
            ConnectedExchange::Studio(lane) => lane.request(data, scope).await?,
        };
        if self.wire_scope.signal.is_cancelled() || !self.source.is_current(&self.source.row) {
            return Err(TransportError::Cancelled);
        }
        Ok(NativeTextJoinedHistoryResponse {
            wire,
            request: self.request,
            source: self.source,
            wire_scope: self.wire_scope,
        })
    }
}

impl<R: CryptoRngCore> ReceiverSource<'_, R> {
    fn selected_discovered_target(
        &self,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
    ) -> Result<Option<ActionId>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self
            .store
            .has_mounted_shared_history()
            .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?
        {
            return Err(Refusal::Unavailable);
        }
        let record = self
            .store
            .read_shared_history_record(self.history_scope(page.query.channel), action)
            .map_err(|error| Refusal::from_store(&error, Refusal::Failed))?;
        let Some(record) = record else {
            return Ok(None);
        };
        match page.page {
            HistoryPage::Own(_)
                if record.admission.as_bytes() != page.query.admission.as_bytes() =>
            {
                return Err(Refusal::Stale);
            }
            HistoryPage::Archive { .. } => {
                let verifier = self
                    .prefix
                    .selected_member_verifier()
                    .map_err(|_| Refusal::Stale)?;
                verifier
                    .observe_live_member(record.admission)
                    .map_err(|_| Refusal::Stale)?;
                verifier
                    .admission(record.admission)
                    .and_then(|author| {
                        author
                            .admission_data()
                            .matches_action_delegation(record.original.action())
                    })
                    .map_err(|_| Refusal::Stale)?;
            }
            HistoryPage::AuthorCopy(_) | HistoryPage::File(_) | HistoryPage::Studio(_) => {
                return Err(Refusal::Stale)
            }
            HistoryPage::Own(_) => {}
        }
        Ok(Some(
            record
                .original
                .action()
                .spec()
                .body
                .create()
                .unwrap_or(action),
        ))
    }

    fn covers_discovered_own_create(
        &self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
    ) -> Result<bool, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !matches!(&page.page, HistoryPage::Archive { .. }) {
            return Ok(false);
        }
        let Some(saved) = self.read_selected_own_history_action(selection, action) else {
            return Ok(false);
        };
        let admission = self.registration.selected_data().1;
        if saved.receipt().admission != admission
            || saved.action().spec().realm.channel() != page.query.channel
            || !matches!(saved.action().spec().body, Body::Create { .. })
            || saved.status() == MemberEntryStatus::Settled(DispositionCode::Held)
        {
            return Ok(false);
        }
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Stale)?;
        verifier
            .observe_live_member(admission)
            .map_err(|_| Refusal::Stale)?;
        Ok(verifier
            .admission(admission)
            .and_then(|author| {
                author
                    .admission_data()
                    .matches_action_delegation(saved.action())
            })
            .is_ok())
    }
}

impl NativeTextJoinedHistoryPage {
    fn offered_provenance(&self) -> Result<DependencyProvenance, V2MemberSaveRefusal> {
        Ok(match &self.page {
            HistoryPage::AuthorCopy(_) | HistoryPage::File(_) | HistoryPage::Studio(_) => {
                return Err(V2MemberSaveRefusal::Stale)
            }
            HistoryPage::Own(_) => DependencyProvenance::ApprovedAuthor(self.query.admission),
            HistoryPage::Archive { proof, .. } => DependencyProvenance::ArchivePage {
                proof: proof.clone(),
                own_author: None,
            },
        })
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// Select an already authenticated archive entry before sending an exact
    /// fetch. A successful lookup supplies its Create target for UI invalidation.
    pub fn selected_discovered_target(
        &self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<ActionId>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !page.query.is_current(selection) || !page.page.contains(action) {
            return Err(Refusal::Stale);
        }
        let selected = self.with_member_receiver(selection, caller, |source| {
            source.selected_discovered_target(page, action)
        })?;
        if !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        Ok(selected)
    }

    /// A clean own outbox can cover an offered archive Create for this sweep.
    /// The semantic ID proves local custody of the operation. Archive custody,
    /// the holder's signature bytes, and delivery remain independent.
    pub fn covers_discovered_own_create(
        &self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<bool, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !page.query.is_current(selection) || !page.page.contains(action) {
            return Err(Refusal::Stale);
        }
        if !matches!(&page.page, HistoryPage::Archive { .. }) {
            return Ok(false);
        }
        let covered = self.with_member_receiver(selection, caller, |source| {
            source.covers_discovered_own_create(selection, page, action)
        })?;
        if !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        Ok(covered)
    }

    /// Request one page from a previously approved signed contact. This
    /// captures an existing connection only and does not initiate dialing.
    pub fn prepare_history_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        provider: PeerId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        self.prepare_history_page(
            selection,
            (
                channel,
                provider,
                HistoryCursor::Own(V2MemberHistoryCursor::first()),
            ),
            None,
            caller,
            rng,
        )
    }

    /// Only existing, verified connections may be file sources. The initial
    /// snapshot is bounded by the fixed Discovery table. Each use rechecks the grant.
    pub fn workspace_file_holders(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<Vec<PeerId>, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |_| {
            let table = selection
                .original
                .passive_history_peers
                .try_lock()
                .map_err(|_| V2MemberSaveRefusal::Busy)?;
            Ok(table
                .founder_outbox_peer()
                .into_iter()
                .chain(table.live_peers())
                .collect())
        })
    }

    /// Pin a Studio pull to this already connected member. A provider-local
    /// continuation also retains the first approval and the original connection.
    pub fn prepare_workspace_studio_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        provider: PeerId,
        pull: WorkspaceStudioPull,
        previous: Option<&NativeTextJoinedHistoryPage>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        if let Some(previous) = previous {
            let page = previous.studio_page().ok_or(V2MemberSaveRefusal::Stale)?;
            let catcoms_replication::studio::catchup::StudioPageOutcome::Page(accepted) =
                &page.outcome
            else {
                return Err(V2MemberSaveRefusal::Stale);
            };
            if previous.query.peer != provider
                || page.target != pull.target
                || page.doc_id != pull.doc_id
                || accepted.next.is_none()
                || accepted.next.as_ref().map(|c| c.as_bytes())
                    != pull.cursor.as_ref().map(|c| c.as_slice())
            {
                return Err(V2MemberSaveRefusal::Stale);
            }
        } else if pull.cursor.is_some() {
            return Err(V2MemberSaveRefusal::Stale);
        }
        let channel = u128::from_be_bytes(pull.target.channel());
        self.prepare_history_page(
            selection,
            (channel, provider, HistoryCursor::Studio(pull)),
            previous.map(|p| &p.query),
            caller,
            rng,
        )
    }

    pub fn prepare_workspace_file_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        peer: PeerId,
        window: WorkspaceFileWindow,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        self.prepare_history_page(
            selection,
            (channel, peer, HistoryCursor::File(window)),
            None,
            caller,
            rng,
        )
    }

    pub fn continue_workspace_file_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        previous: &NativeTextJoinedHistoryPage,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        let page = previous.file_page().ok_or(V2MemberSaveRefusal::Stale)?;
        let offset = page.window.offset as usize + page.bytes.len();
        if offset >= page.total {
            return Err(V2MemberSaveRefusal::Stale);
        }
        let window = WorkspaceFileWindow {
            offset: u32::try_from(offset).map_err(|_| V2MemberSaveRefusal::Failed)?,
            ..page.window
        };
        self.prepare_history_page(
            selection,
            (
                previous.query.channel,
                previous.query.peer,
                HistoryCursor::File(window),
            ),
            Some(&previous.query),
            caller,
            rng,
        )
    }

    /// Discover eligible originals in a connected holder's shared archive.
    /// The separate own-outbox sweep retains its original wire contract.
    pub fn prepare_archive_history_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        provider: PeerId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        self.prepare_history_page(
            selection,
            (
                channel,
                provider,
                HistoryCursor::Archive {
                    cursor: None,
                    after: None,
                },
            ),
            None,
            caller,
            rng,
        )
    }

    /// Continue a sweep on its original connection and row after dealing with
    /// each offered ID. A dropped sweep can restart from the first page.
    pub fn prepare_history_continuation(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextJoinedHistoryExchange>, V2MemberSaveRefusal> {
        if !page.query.is_current(selection) {
            return Err(V2MemberSaveRefusal::Stale);
        }
        let Some(cursor) = page.page.continuation() else {
            return Ok(None);
        };
        self.prepare_history_page(
            selection,
            (page.query.channel, page.query.peer, cursor),
            Some(&page.query),
            caller,
            rng,
        )
        .map(Some)
    }

    /// Ask the same own outbox for a chosen slice, or refresh its end when
    /// `start` is `None`. The window comes from this verified page and keeps
    /// its end; the original approval, row and connection stay bound as in a
    /// continuation. The choice only orders requests, so no reply is trusted
    /// any further for having been asked for first.
    pub fn prepare_own_history_step(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        start: Option<u64>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        let HistoryPage::Own(own) = &page.page else {
            return Err(Refusal::Stale);
        };
        let cursor = match start {
            None => V2MemberHistoryCursor::first(),
            Some(start) => own.window(start).ok_or(Refusal::Stale)?,
        };
        self.prepare_history_page(
            selection,
            (
                page.query.channel,
                page.query.peer,
                HistoryCursor::Own(cursor),
            ),
            Some(&page.query),
            caller,
            rng,
        )
    }

    /// Request one locally selected outgoing revision from a currently discovered
    /// holder. The optional lane shares the inventory budget and has no continuation.
    pub fn prepare_author_copy_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        holder: crate::store::NativeTextCopyHolder,
        action: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        self.prepare_history_page(
            selection,
            (
                channel,
                holder.peer,
                HistoryCursor::AuthorCopy(action, holder),
            ),
            None,
            caller,
            rng,
        )
    }

    fn prepare_history_page(
        self,
        selection: &NativeTextJoinedRowSelection,
        (channel, provider, cursor): (u128, PeerId, HistoryCursor),
        previous: Option<&HistoryQuery>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let lane = self.dependency_lane()?;
        let (transport, observation, connection) = if matches!(cursor, HistoryCursor::File(_)) {
            let file = lane
                .capture_file_page(provider)
                .ok_or(Refusal::Unavailable)?;
            let current = (file.observe_route(), file.observe_connection());
            (ConnectedExchange::File(file), current.0, current.1)
        } else if matches!(cursor, HistoryCursor::AuthorCopy(..)) {
            let tx = self
                .dependency_lane()?
                .capture_archive_recovery(provider)
                .ok_or(Refusal::Unavailable)?;
            let route = tx.observe_route();
            let connection = tx.observe_connection();
            (ConnectedExchange::AuthorCopy(tx), route, connection)
        } else if matches!(cursor, HistoryCursor::Studio(_)) {
            let studio = lane
                .capture_studio_page(provider)
                .ok_or(Refusal::Unavailable)?;
            let route = studio.observe_route();
            let connection = studio.observe_connection();
            (ConnectedExchange::Studio(studio), route, connection)
        } else {
            let inventory = lane
                .capture_inventory(provider)
                .ok_or(Refusal::Unavailable)?;
            let current = (inventory.observe_route(), inventory.observe_connection());
            (
                ConnectedExchange::Inventory(inventory),
                current.0,
                current.1,
            )
        };
        // Preparing a page reads the selected row and creates only an
        // outbound request. Hold the original A1 inventory through that
        // proof, then recheck its named files before the request can escape.
        // Rejoined rows keep the full registered-member proof.
        let (request, admission, approval, observed, parked, auth, wire_fee, page_fee) = self
            .with_held_registry_receiver(selection, &caller, |source| {
                if !observation.is_current_cached() {
                    return Err(Refusal::Stale);
                }
                let (admission, approval) = if matches!(
                    &cursor,
                    HistoryCursor::AuthorCopy(..)
                        | HistoryCursor::File(_)
                        | HistoryCursor::Studio(_)
                ) {
                    source.require_file_holder(selection, provider, &connection)?
                } else if matches!(&cursor, HistoryCursor::Own(_)) {
                    source.require_own_history_peer(selection, provider, &connection)?
                } else {
                    source.require_history_peer(selection, provider, &connection)?
                };
                if previous.is_some_and(|previous| {
                    !previous.is_current(selection)
                        || previous.admission != admission
                        || !connection.is_same(&previous.connection)
                }) {
                    return Err(Refusal::Stale);
                }
                // The underlying dependency lane keeps its original reply
                // bound. Account for that overlap even for a small page.
                let wire_fee = source
                    .metadata
                    .reserve_join_node(if matches!(&cursor, HistoryCursor::Studio(_)) {
                        5 * catcoms_rt::WORKSPACE_STUDIO_RESPONSE_MAX_BYTES + PARKED_PAGE_FEE
                    } else {
                        REPLY_FEE
                    })
                    .map_err(|_| Refusal::Busy)?;
                let ancestry_fee = if matches!(&cursor, HistoryCursor::Archive { .. }) {
                    ARCHIVE_ANCESTRY_FEE
                } else if matches!(&cursor, HistoryCursor::File(_)) {
                    catcoms_rt::WORKSPACE_FILE_RESPONSE_MAX_BYTES
                } else if matches!(&cursor, HistoryCursor::Studio(_)) {
                    catcoms_rt::WORKSPACE_STUDIO_RESPONSE_MAX_BYTES
                } else {
                    0
                };
                let page_fee = source
                    .metadata
                    .reserve_join_node(PARKED_PAGE_FEE + ancestry_fee)
                    .map_err(|_| Refusal::Busy)?;
                let access = source
                    .node
                    .member_history_access(source.prefix, channel)
                    .map_err(|_| Refusal::Failed)?;
                let request = match cursor {
                    HistoryCursor::AuthorCopy(action, selected) => {
                        let verifier = source
                            .prefix
                            .selected_member_verifier()
                            .map_err(|_| Refusal::Stale)?;
                        let grant = selection
                            .original
                            .passive_history_peers
                            .try_lock()
                            .map_err(|_| Refusal::Busy)?
                            .copy_grant(&selected, &connection, verifier.replay_data())
                            .ok_or(Refusal::Stale)?;
                        source
                            .node
                            .author_copy_endpoint(source.prefix, channel, grant.remote())
                            .and_then(|endpoint| endpoint.request(action, rng))
                            .map(HistoryRequest::AuthorCopy)
                    }
                    HistoryCursor::Studio(pull) => access
                        .prepare_studio_pull(
                            provider,
                            &pull.query(),
                            pull.pixel.as_deref().copied(),
                            rng,
                        )
                        .map(HistoryRequest::Studio),
                    HistoryCursor::File(window) => access
                        .prepare_file_page(provider, window, rng)
                        .map(HistoryRequest::File),
                    HistoryCursor::Own(cursor) => access
                        .prepare_request(provider, cursor, rng)
                        .map(HistoryRequest::Own),
                    HistoryCursor::Archive { cursor, after } => access
                        .prepare_archive_page(provider, cursor, rng)
                        .map(|request| HistoryRequest::Archive(request, after)),
                }
                .map_err(|_| Refusal::Failed)?;
                let (observed, auth) = source.effect_data()?;
                let parked = source
                    .node
                    .observe_member_publication(source.prefix)
                    .map_err(|_| Refusal::Stale)?;
                Ok((
                    request, admission, approval, observed, parked, auth, wire_fee, page_fee,
                ))
            })?;
        // Preserve the grant which started the sweep at the lower transport
        // edge. Carry only that grant forward, so paging cannot accumulate
        // old deadlines, cancellation scopes or native custody.
        let (sweep_approval, caller) = HistoryQuery::constrain_turn(
            previous.map(|page| &page.sweep_approval),
            approval,
            caller,
        );
        let (wire, invocation) = self.dependency_signal(selection, caller.clone(), auth, observed);
        Ok(NativeTextJoinedHistoryExchange {
            transport,
            request,
            source: HistoryQuery {
                row: selection.clone(),
                peer: provider,
                admission,
                channel,
                observation,
                connection,
                sweep_approval,
                signal: parked.constrain(caller),
                _fee: page_fee,
            },
            wire_scope: HistoryWireScope {
                signal: wire.retain_custody(Arc::new(JoinFramePayment { _fee: wire_fee })),
                _invocation: invocation,
            },
        })
    }

    /// Fetch one ID offered on this live page using the frozen connection.
    /// An exact reply is still subject to Core and durable receiver checks.
    pub fn prepare_discovered_original(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedDependencyExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !page.query.is_current(selection) || !page.page.contains(action) {
            return Err(Refusal::Stale);
        }
        let provenance = page.offered_provenance()?;
        self.prepare_page_exact(selection, page, action, provenance, caller, rng)
    }

    /// Recheck local custody and prepare the exact fetch on one physical
    /// receiver. `None` means the current offer was already covered locally.
    /// Call the unconditional preparation when an ancestry proof requires
    /// replaying the original signed bytes even after a local archive hit.
    pub fn prepare_uncovered_discovered_original(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextJoinedDependencyExchange>, V2MemberSaveRefusal> {
        self.prepare_uncovered_discovered_actions(
            selection,
            page,
            (action, false),
            std::iter::empty(),
            caller,
            rng,
        )
        .map(|(_, exchange)| exchange)
    }

    /// Use one checked receiver for up to three contiguous offers. If the
    /// first offer is missing, return only its ordinary exact request. If a
    /// later offer is missing or its proof refuses, advance only the
    /// preceding verified offers. An already active ancestry bypasses this.
    pub fn prepare_uncovered_discovered_prefix(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        start: usize,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<
        (
            Option<std::num::NonZeroUsize>,
            Option<NativeTextJoinedDependencyExchange>,
        ),
        V2MemberSaveRefusal,
    > {
        const MAX_OFFERS: usize = 3;
        let first = page.action_at(start).ok_or(V2MemberSaveRefusal::Stale)?;
        let following =
            (1..MAX_OFFERS).map_while(|offset| page.action_at(start.checked_add(offset)?));
        self.prepare_uncovered_discovered_actions(
            selection,
            page,
            (first, false),
            following,
            caller,
            rng,
        )
    }

    /// Fetch the offered original either way. Only an already covered original
    /// may be consumed exclusively for possession evidence. A missing revision
    /// keeps its normal archive-selection path through this same paid response.
    pub fn prepare_archive_copy_candidate(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(NativeTextJoinedDependencyExchange, bool), V2MemberSaveRefusal> {
        let (covered, exchange) = self.prepare_uncovered_discovered_actions(
            selection,
            page,
            (action, true),
            std::iter::empty(),
            caller,
            rng,
        )?;
        Ok((
            exchange.ok_or(V2MemberSaveRefusal::Failed)?,
            covered.is_some(),
        ))
    }

    fn prepare_uncovered_discovered_actions(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        (first, fetch_covered): (ActionId, bool),
        following: impl Iterator<Item = ActionId>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<
        (
            Option<std::num::NonZeroUsize>,
            Option<NativeTextJoinedDependencyExchange>,
        ),
        V2MemberSaveRefusal,
    > {
        use V2MemberSaveRefusal as Refusal;
        if !page.query.is_current(selection) || !page.page.contains(first) {
            return Err(Refusal::Stale);
        }
        let route = self.capture_page_request(page);
        let authority = caller.clone();
        let mut covered = 0;
        let prepared = self.prepare_dependency_if_missing(
            (route, |source: &ReceiverSource<'_, R>| {
                let check = |action| {
                    if source.selected_discovered_target(page, action)?.is_some() {
                        return Ok(true);
                    }
                    source.covers_discovered_own_create(selection, page, action)
                };
                if !check(first)? {
                    return Ok(false);
                }
                covered = 1;
                for action in following {
                    if authority.is_cancelled() || !page.query.is_current(selection) {
                        return Err(Refusal::Stale);
                    }
                    if !matches!(check(action), Ok(true)) {
                        break;
                    }
                    covered += 1;
                }
                Ok(!fetch_covered)
            }),
            selection,
            (page.query.channel, first),
            (None, Some(&page.query.signal), page.offered_provenance()?),
            caller,
            rng,
        )?;
        if authority.is_cancelled() || !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        Ok((std::num::NonZeroUsize::new(covered), prepared))
    }

    /// Fetch the exact missing parent proved by a child on this archive page.
    /// An own-outbox fallback still requires the holder's original Admission.
    pub fn prepare_archive_parent_request(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        dependency: &NativeTextJoinedArchiveDependency,
        holder_outbox: bool,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedDependencyExchange, V2MemberSaveRefusal> {
        self.prepare_archive_parent_request_if_needed(
            selection,
            (page, dependency),
            (holder_outbox, false),
            caller,
            rng,
        )?
        .ok_or(V2MemberSaveRefusal::Failed)
    }

    /// Check for a durable parent and prepare any remaining fetch under the
    /// same physical receiver. A suspended child with an exact ancestry
    /// witness still needs its original bytes, even after an archive hit.
    pub fn prepare_archive_parent_request_if_needed(
        self,
        selection: &NativeTextJoinedRowSelection,
        (page, dependency): (
            &NativeTextJoinedHistoryPage,
            &NativeTextJoinedArchiveDependency,
        ),
        (holder_outbox, check_coverage): (bool, bool),
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextJoinedDependencyExchange>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let HistoryPage::Archive { proof, .. } = &page.page else {
            return Err(Refusal::Stale);
        };
        if !Arc::ptr_eq(proof, &dependency.page) || !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        let provenance = DependencyProvenance::ArchivePage {
            proof: proof.clone(),
            own_author: holder_outbox.then_some(page.query.admission),
        };
        let channel = page.query.channel;
        let action = dependency.parent;
        if !check_coverage {
            return self
                .prepare_page_exact(selection, page, action, provenance, caller, rng)
                .map(Some);
        }
        let route = self.capture_page_request(page);
        let prepared = self.prepare_dependency_if_missing(
            (route, |source: &ReceiverSource<'_, R>| {
                source
                    .store
                    .selected_shared_history_target(source.history_scope(channel), action)
                    .map(|value| value.is_some())
                    .map_err(|error| Refusal::from_store(&error, Refusal::Failed))
            }),
            selection,
            (channel, action),
            (None, Some(&page.query.signal), provenance),
            caller,
            rng,
        )?;
        if !page.query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        Ok(prepared)
    }

    fn prepare_page_exact(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        action: ActionId,
        provenance: DependencyProvenance,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedDependencyExchange, V2MemberSaveRefusal> {
        let exchange = self.capture_page_request(page)?;
        self.prepare_dependency_on(
            exchange,
            selection,
            (page.query.channel, action),
            (None, Some(&page.query.signal), provenance),
            caller,
            rng,
        )
    }

    fn capture_page_request(
        &self,
        page: &NativeTextJoinedHistoryPage,
    ) -> Result<NativeChatMemberDependencyExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let exchange = self
            .dependency_lane()?
            .capture_request(page.query.peer)
            .ok_or(Refusal::Unavailable)?;
        if !exchange
            .observe_connection()
            .is_same(&page.query.connection)
        {
            return Err(Refusal::Stale);
        }
        Ok(exchange)
    }

    pub fn open_history_response(
        self,
        selection: &NativeTextJoinedRowSelection,
        response: NativeTextJoinedHistoryResponse,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedHistoryPage, V2MemberSaveRefusal> {
        self.open_retained_history_response(selection, &mut Some(response), caller)
    }

    /// Consume the original paid reply only after its page has opened under
    /// the exact row. The caller may retry Busy with the same response and
    /// must retire it on terminal refusal or when its original wait expires.
    pub fn open_retained_history_response(
        self,
        selection: &NativeTextJoinedRowSelection,
        retained: &mut Option<NativeTextJoinedHistoryResponse>,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedHistoryPage, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let response = retained.as_ref().ok_or(Refusal::Stale)?;
        let query = &response.source;
        if response.wire_scope.signal.is_cancelled() || !query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        // Opening the paid reply only reads the original registered row.
        // Check the same held A1 files before releasing the decoded page.
        // Rejoined rows still perform their full registration proof.
        let page = self.with_held_registry_receiver(selection, caller, |source| {
            let (admission, _) = if matches!(
                &response.request,
                HistoryRequest::AuthorCopy(_) | HistoryRequest::File(_) | HistoryRequest::Studio(_)
            ) {
                source.require_file_holder(selection, query.peer, &query.connection)?
            } else if matches!(&response.request, HistoryRequest::Own(_)) {
                source.require_own_history_peer(selection, query.peer, &query.connection)?
            } else {
                source.require_history_peer(selection, query.peer, &query.connection)?
            };
            if admission != query.admission {
                return Err(Refusal::Stale);
            }
            let access = source
                .node
                .member_history_access(source.prefix, query.channel)
                .map_err(|_| Refusal::Failed)?;
            match &response.request {
                HistoryRequest::AuthorCopy(request) => {
                    let grant = source.copy_holder(selection, query.peer, &query.connection)?;
                    source
                        .node
                        .author_copy_endpoint(source.prefix, query.channel, grant.remote())
                        .and_then(|endpoint| endpoint.open_answer(request, &response.wire))
                        .map(HistoryPage::AuthorCopy)
                        .map_err(|_| Refusal::Stale)
                }
                HistoryRequest::Studio(request) => access
                    .open_studio_answer(query.peer, request, &response.wire)
                    .map(HistoryPage::Studio)
                    .map_err(|_| Refusal::Stale),
                HistoryRequest::File(request) => access
                    .open_file_page(query.peer, request, &response.wire)
                    .map(HistoryPage::File)
                    .map_err(|_| Refusal::Stale),
                HistoryRequest::Own(request) => access
                    .open_reply(query.peer, request, &response.wire)
                    .map(HistoryPage::Own)
                    .map_err(|_| Refusal::Failed),
                HistoryRequest::Archive(request, after) => {
                    let page = access
                        .open_archive_page_reply(query.peer, request, &response.wire)
                        .map_err(|_| Refusal::Failed)?;
                    if after
                        .zip(page.actions().first())
                        .is_some_and(|(previous, first)| *first <= previous)
                    {
                        return Err(Refusal::Failed);
                    }
                    let highest = page.actions().last().copied().or(*after);
                    Ok(HistoryPage::Archive {
                        page,
                        highest,
                        proof: Arc::new(ArchivePageProof(())),
                    })
                }
            }
        })?;
        if response.wire_scope.signal.is_cancelled() || !query.is_current(selection) {
            return Err(Refusal::Stale);
        }
        // Move the exact paid query only after every check passed. Busy
        // cannot discard the original wire, request, deadline or custody.
        let response = retained.take().ok_or(Refusal::Stale)?;
        Ok(NativeTextJoinedHistoryPage {
            page,
            query: response.source,
        })
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn hold_history_runtime_for_test<
        T,
    >(
        self,
        run: impl FnOnce(Self) -> T,
    ) -> T {
        let mounted = self.mounted.upgrade().unwrap();
        let _held = mounted.lock().unwrap();
        run(self)
    }

    pub(super) fn serve_history_request(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        retained: &mut Option<NativeChatMemberDependencyIncoming>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), MemberReceiverRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let request = retained.as_ref().ok_or(Refusal::Cancelled)?;
        let waiting = request.cancellation_authority();
        // This turn only reads a selected outbox page. Recheck the same
        // held A1 registry after preparing the reply, before taking the
        // original responder. A2 takes the full replacement proof path.
        let (reply, approval, observed, auth, fee) =
            self.try_member_receiver_with_registry(selection, &caller, true, |source| {
                let (requester, wire) = request.current_data().ok_or(Refusal::Cancelled)?;
                let connection = request.observe_connection().ok_or(Refusal::Cancelled)?;
                let (_, approval) =
                    source.require_history_peer(selection, requester, &connection)?;
                let fee = source
                    .metadata
                    .reserve_join_node(REPLY_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let access = source
                    .node
                    .member_history_access(source.prefix, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let original = access
                    .open_request(requester, wire)
                    .map_err(|_| Refusal::Failed)?;
                if !waiting.authorized() {
                    return Err(Refusal::Cancelled);
                }
                let page = source.read_history_page(selection, channel, original.cursor())?;
                let reply = access
                    .seal_reply(requester, &original, &page, rng)
                    .map_err(|_| Refusal::Failed)?;
                let (observed, auth) = source.effect_data()?;
                Ok((reply, approval, observed, auth, fee))
            })?;
        if !waiting.authorized() {
            return Err(Refusal::Cancelled.into());
        }
        let caller = HistoryContactScope::constrain(approval, caller);
        let (signal, invocation) = self.dependency_signal(selection, caller, auth, observed);
        retained
            .take()
            .ok_or(Refusal::Cancelled)?
            .respond(
                bytes::Bytes::from(reply),
                Arc::new(ScopeAuthority(signal)),
                Arc::new(ReplyPayment {
                    _invocation: invocation,
                    _fee: fee,
                }),
            )
            .map_err(|_| Refusal::Cancelled.into())
    }
}

impl<R: CryptoRngCore> ReceiverSource<'_, R> {
    fn copy_holder(&self, selection: &NativeTextJoinedRowSelection, peer: PeerId, connection: &ConnectionLease)
    -> Result<Arc<dyn crate::store::persistence::v2_member_transport::founder_history::workspace_files::FilePeer>, V2MemberSaveRefusal>{
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| V2MemberSaveRefusal::Stale)?;
        selection
            .original
            .passive_history_peers
            .try_lock()
            .map_err(|_| V2MemberSaveRefusal::Busy)?
            .file_holder(peer, connection, verifier.replay_data())
            .map(|(_, _, grant)| grant)
            .ok_or(V2MemberSaveRefusal::Stale)
    }
    fn require_file_holder(
        &self,
        selection: &NativeTextJoinedRowSelection,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Result<(OwnerBodyId, RequestCancellation), V2MemberSaveRefusal> {
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| V2MemberSaveRefusal::Unavailable)?;
        selection
            .original
            .passive_history_peers
            .try_lock()
            .map_err(|_| V2MemberSaveRefusal::Busy)?
            .file_holder(peer, connection, verifier.replay_data())
            .map(|(admission, signal, _)| (admission, signal))
            .ok_or(V2MemberSaveRefusal::Unavailable)
    }

    fn require_own_history_peer(
        &self,
        selection: &NativeTextJoinedRowSelection,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Result<(OwnerBodyId, RequestCancellation), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let replay = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Unavailable)?
            .replay_data();
        let founder = selection
            .original
            .passive_history_peers
            .try_lock()
            .ok()
            .and_then(|table| table.approved_founder_outbox(peer, connection, replay));
        if let Some(founder) = founder {
            return Ok(founder);
        }
        self.require_history_peer(selection, peer, connection)
    }

    fn read_selected_own_history_action(
        &self,
        selection: &NativeTextJoinedRowSelection,
        action: ActionId,
    ) -> Option<MemberSavedOriginal> {
        let mount = self.store.installed_member_outbox_mount().ok()??;
        let key = member_outbox_key(self.store).ok()?;
        // An unavailable point lookup leaves the ordinary exact-fetch path
        // open. It supplies no evidence of either coverage or absence.
        mount
            .read_selected_history_action(
                self.store,
                selection.original.member_outbox,
                &key,
                action,
            )
            .ok()?
    }

    pub(super) fn require_history_peer(
        &self,
        selection: &NativeTextJoinedRowSelection,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Result<(OwnerBodyId, RequestCancellation), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let replay = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Unavailable)?
            .replay_data();
        selection
            .approved_history_peer(peer, connection, replay)
            .ok_or(Refusal::Stale)
    }

    fn read_history_page(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        cursor: V2MemberHistoryCursor,
    ) -> Result<V2MemberHistoryPage, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let mount = self
            .store
            .installed_member_outbox_mount()
            .map_err(|_| Refusal::Failed)?
            .ok_or(Refusal::Busy)?;
        let key = member_outbox_key(self.store).map_err(|_| Refusal::Unavailable)?;
        let page = mount
            .read_selected_history_page(
                self.store,
                selection.original.member_outbox,
                &key,
                cursor.bounds(),
                V2_MEMBER_HISTORY_PAGE_SPAN,
            )
            .map_err(|error| V2MemberSaveRefusal::from(&error))?;
        let admission = self.registration.selected_data().1;
        let entries = page
            .items()
            .iter()
            .filter(|item| {
                item.receipt().admission == admission
                    && item.action().spec().realm.channel() == channel
                    && item.status() != MemberEntryStatus::Settled(DispositionCode::Held)
            })
            .map(|item| V2MemberHistoryEntry {
                ordinal: item.receipt().ordinal,
                action: item.receipt().action,
            })
            .collect();
        V2MemberHistoryPage::new(cursor, page.end_exclusive(), entries).map_err(|_| Refusal::Failed)
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    #[test]
    fn history_continuation_preserves_the_first_approval_without_old_turn_custody() {
        let (old_approval, old) = watch::channel(false);
        let (_new_approval, new) = watch::channel(false);
        let (old_turn, first_caller) = watch::channel(false);
        let (_new_turn, next_caller) = watch::channel(false);
        let new = RequestCancellation::new(new, None);
        let next_caller = RequestCancellation::new(next_caller, None);
        let (original, first) = HistoryQuery::constrain_turn(
            None,
            RequestCancellation::new(old, None),
            RequestCancellation::new(first_caller, None),
        );
        let (_, continuation) =
            HistoryQuery::constrain_turn(Some(&original), new.clone(), next_caller.clone());
        old_turn.send_replace(true);
        assert!(first.is_cancelled());
        assert!(!continuation.is_cancelled());

        old_approval.send_replace(true);
        assert!(continuation.is_cancelled());
        let (_, restarted) = HistoryQuery::constrain_turn(None, new, next_caller);
        assert!(!restarted.is_cancelled());
    }
}
