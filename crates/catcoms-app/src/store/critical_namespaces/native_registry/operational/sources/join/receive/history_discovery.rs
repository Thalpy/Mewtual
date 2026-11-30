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
};
use catcoms_replication::chat::Body;
use catcoms_rt::{ConnectionLease, TransportError};
use catcoms_sync::owner_v2::{
    PreparedV2ArchiveHistoryRequest, PreparedV2MemberHistoryRequest, V2ArchiveHistoryCursor,
    V2ArchiveHistoryPage, V2MemberHistoryCursor, V2MemberHistoryEntry, V2MemberHistoryPage,
    V2_MEMBER_HISTORY_PAGE_SPAN,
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

pub struct NativeTextJoinedHistoryExchange {
    transport: NativeChatMemberInventoryExchange,
    request: HistoryRequest,
    source: HistoryQuery,
    wire_scope: HistoryWireScope,
}

enum HistoryCursor {
    Own(V2MemberHistoryCursor),
    Archive {
        cursor: Option<V2ArchiveHistoryCursor>,
        after: Option<ActionId>,
    },
}

enum HistoryRequest {
    Own(PreparedV2MemberHistoryRequest),
    Archive(PreparedV2ArchiveHistoryRequest, Option<ActionId>),
}

impl HistoryRequest {
    fn wire_data(&self) -> &[u8] {
        match self {
            Self::Own(request) => request.wire_data(),
            Self::Archive(request, _) => request.wire_data(),
        }
    }
}

enum HistoryPage {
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
            Self::Own(page) => page.entries().iter().any(|entry| entry.action == action),
            Self::Archive { page, .. } => page.actions().binary_search(&action).is_ok(),
        }
    }

    fn continuation(&self) -> Option<HistoryCursor> {
        match self {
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

impl NativeTextJoinedHistoryPage {
    /// Observation of the actual originally captured TCP generation only.
    /// Test DATA cannot mint a connection, rebind a page or authorize a fetch.
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn original_connection_live_for_test(
        &self,
    ) -> bool {
        self.query.connection.is_live()
    }

    pub fn data(&self) -> Option<&V2MemberHistoryPage> {
        match &self.page {
            HistoryPage::Own(page) if self.is_current_cached() => Some(page),
            _ => None,
        }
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

    pub fn action_at(&self, index: usize) -> Option<ActionId> {
        if !self.is_current_cached() {
            return None;
        }
        match &self.page {
            HistoryPage::Own(page) => page.entries().get(index).map(|entry| entry.action),
            HistoryPage::Archive { page, .. } => page.actions().get(index).copied(),
        }
    }
}

impl NativeTextJoinedHistoryExchange {
    pub async fn receive(self) -> Result<NativeTextJoinedHistoryResponse, TransportError> {
        let wire = self
            .transport
            .request(self.request.wire_data(), self.wire_scope.signal.clone())
            .await?;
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
            .map_err(|_| Refusal::Busy)?
        {
            return Err(Refusal::Unavailable);
        }
        let record = self
            .store
            .read_shared_history_record(self.history_scope(page.query.channel), action)
            .map_err(|_| Refusal::Failed)?;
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
    fn offered_provenance(&self) -> DependencyProvenance {
        match &self.page {
            HistoryPage::Own(_) => DependencyProvenance::ApprovedAuthor(self.query.admission),
            HistoryPage::Archive { proof, .. } => DependencyProvenance::ArchivePage {
                proof: proof.clone(),
                own_author: None,
            },
        }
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

    fn prepare_history_page(
        self,
        selection: &NativeTextJoinedRowSelection,
        (channel, provider, cursor): (u128, PeerId, HistoryCursor),
        previous: Option<&HistoryQuery>,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedHistoryExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let transport = self
            .dependency_lane()?
            .capture_inventory(provider)
            .ok_or(Refusal::Unavailable)?;
        let observation = transport.observe_route();
        let connection = transport.observe_connection();
        // Preparing a page reads the selected row and creates only an
        // outbound request. Hold the original A1 inventory through that
        // proof, then recheck its named files before the request can escape.
        // Rejoined rows keep the full registered-member proof.
        let (request, admission, approval, observed, parked, auth, wire_fee, page_fee) = self
            .with_held_registry_receiver(selection, &caller, |source| {
                if !observation.is_current_cached() {
                    return Err(Refusal::Stale);
                }
                let (admission, approval) = if matches!(&cursor, HistoryCursor::Own(_)) {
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
                    .reserve_join_node(REPLY_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let ancestry_fee = if matches!(&cursor, HistoryCursor::Archive { .. }) {
                    ARCHIVE_ANCESTRY_FEE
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
        let provenance = page.offered_provenance();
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
            action,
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
        self.prepare_uncovered_discovered_actions(selection, page, first, following, caller, rng)
    }

    fn prepare_uncovered_discovered_actions(
        self,
        selection: &NativeTextJoinedRowSelection,
        page: &NativeTextJoinedHistoryPage,
        first: ActionId,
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
                Ok(true)
            }),
            selection,
            (page.query.channel, first),
            (None, Some(&page.query.signal), page.offered_provenance()),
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
                    .map_err(|_| Refusal::Failed)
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
            let (admission, _) = if matches!(&response.request, HistoryRequest::Own(_)) {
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
