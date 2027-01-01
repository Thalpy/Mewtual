//! Founder-side requests to ordinary archive holders. The original signed
//! Discovery only identifies a connected holder. That holder independently
//! checks its own ordinary contact approval, both for its received archive
//! and for the separate list of posts in its own outbox.
use super::*;
use catcoms_net::NativeChatMemberInventoryExchange;
use catcoms_sync::owner_v2::{
    PreparedV2ArchiveHistoryRequest, PreparedV2MemberHistoryRequest, V2ArchiveHistoryCursor,
};
use std::sync::Weak;

catcoms_rt::redacted_debug! {
    NativeTextFounderArchivePeers;
    NativeTextFounderArchivePeer;
    NativeTextFounderArchiveInventory;
    NativeTextFounderArchiveInventoryReply;
    NativeTextFounderArchivePage;
    NativeTextFounderArchiveContinuation;
}

/// The two lists one approved holder can offer. Its own posts are not in its
/// received archive, so an author who is alone online needs the second list.
#[derive(Clone, Copy)]
enum InventoryCursor {
    Archive(Option<V2ArchiveHistoryCursor>),
    OwnOutbox(V2MemberHistoryCursor),
}

/// The exact request that a reply must answer, for either list.
enum PreparedInventory {
    Archive(PreparedV2ArchiveHistoryRequest),
    OwnOutbox(PreparedV2MemberHistoryRequest),
}

impl PreparedInventory {
    fn wire_data(&self) -> &[u8] {
        match self {
            Self::Archive(request) => request.wire_data(),
            Self::OwnOutbox(request) => request.wire_data(),
        }
    }
}

/// A bounded observation of the original attached Discovery provider.
/// Holding it does not keep the provider or founder runtime installed.
#[derive(Clone)]
pub struct NativeTextFounderArchivePeers {
    state: Weak<FounderHistoryProvider>,
    // A weak observer keeps the Arc allocation alive after its fields drop.
    _payment: Arc<CatalogReadReservation>,
}

impl NativeTextFounderArchivePeers {
    pub(in crate::store) fn observe(state: &Arc<FounderHistoryProvider>) -> Self {
        Self {
            state: Arc::downgrade(state),
            _payment: state.payment.clone(),
        }
    }

    pub fn is_current_cached(&self) -> bool {
        self.state
            .upgrade()
            .is_some_and(|state| !state.original.is_cancelled())
    }

    pub(in crate::store) fn workspace_contact(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Option<Arc<dyn RequestAuthority>> {
        Some(self.state.upgrade()?.approved(peer, connection).ok()?)
    }
    /// None describes contention or retirement, not an empty roster.
    pub fn candidates(&self) -> Option<Vec<NativeTextFounderArchivePeer>> {
        let state = self.state.upgrade()?;
        let contacts = state.contacts.try_lock().ok()?;
        Some(
            contacts
                .iter()
                .filter(|grant| grant.authorized())
                .map(|grant| NativeTextFounderArchivePeer(grant.clone()))
                .collect(),
        )
    }
}

/// An exact signed holder on the connection that delivered its proof.
#[derive(Clone)]
pub struct NativeTextFounderArchivePeer(Arc<Grant>);

impl NativeTextFounderArchivePeer {
    pub fn same_original(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn is_current_cached(&self) -> bool {
        self.0.authorized()
    }

    /// The other admission authenticated on the original active connection.
    pub fn copy_holder(&self) -> NativeTextCopyHolder {
        NativeTextCopyHolder::current(self.peer(), self.admission(), &self.0.copy_generation)
    }

    pub fn admission(&self) -> [u8; 32] {
        *self.remote().admission_data().as_bytes()
    }

    pub fn peer(&self) -> PeerId {
        self.0.remote.peer_data()
    }

    pub(in crate::store) fn remote(&self) -> &DiscoveredV2Member {
        &self.0.remote
    }

    pub(in crate::store) fn require_connection(
        &self,
        connection: &ConnectionLease,
    ) -> Result<(), Refusal> {
        if !self.0.authorized() || !self.0.connection.is_same(connection) {
            return Err(Refusal::Stale);
        }
        Ok(())
    }

    pub(super) fn constrain(&self, caller: RequestCancellation) -> RequestCancellation {
        caller.clone().with_authority(Arc::new(ArchiveHolderScope {
            caller,
            holder: self.0.clone(),
        }))
    }
}

#[derive(Debug)]
struct ArchiveHolderScope {
    caller: RequestCancellation,
    holder: Arc<Grant>,
}

#[async_trait::async_trait]
impl RequestAuthority for ArchiveHolderScope {
    fn authorized(&self) -> bool {
        !self.caller.is_cancelled() && self.holder.authorized()
    }

    async fn revoked(&self) {
        let mut caller = self.caller.clone();
        tokio::select! {
            _ = caller.cancelled() => {},
            _ = self.holder.revoked() => {},
        }
    }
}

#[derive(Clone)]
struct ArchiveInventoryScope {
    holder: NativeTextFounderArchivePeer,
    session: Arc<()>,
    signal: RequestCancellation,
}

impl ArchiveInventoryScope {
    fn require_current(&self, session: &FounderReceiveSession) -> Result<(), Refusal> {
        if !Arc::ptr_eq(&self.session, &session.identity)
            || self.signal.is_cancelled()
            || session.signal.is_cancelled()
        {
            return Err(Refusal::Stale);
        }
        Ok(())
    }
}

/// Paid request for one page of either list of an already connected holder.
pub struct NativeTextFounderArchiveInventory {
    exchange: NativeChatMemberInventoryExchange,
    prepared: PreparedInventory,
    scope: ArchiveInventoryScope,
    fee: Arc<DependencyPayment>,
}

impl NativeTextFounderArchiveInventory {
    /// Wait in line for the shared archive slot. The caller limits the wait.
    pub async fn admit(&mut self) -> Result<(), TransportError> {
        self.exchange.admit(&self.scope.signal).await
    }

    /// The wire wait retains the exact grant, scope and original payment.
    pub async fn receive(self) -> Result<NativeTextFounderArchiveInventoryReply, TransportError> {
        let signal = self.scope.signal.clone().retain_custody(self.fee.clone());
        let wire = self
            .exchange
            .request(self.prepared.wire_data(), signal)
            .await?;
        if self.scope.signal.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        Ok(NativeTextFounderArchiveInventoryReply {
            prepared: self.prepared,
            scope: self.scope,
            wire,
            _fee: self.fee,
            deadline: SystemClock
                .monotonic_ms()
                .saturating_add(FOUNDER_ARCHIVE_LOCAL_MS),
        })
    }
}

/// A reply that still needs the original founder's checked open.
pub struct NativeTextFounderArchiveInventoryReply {
    prepared: PreparedInventory,
    scope: ArchiveInventoryScope,
    wire: bytes::Bytes,
    _fee: Arc<DependencyPayment>,
    deadline: u64,
}

impl NativeTextFounderArchiveInventoryReply {
    /// Monotonic local deadline stamped at receipt. Queue admission can wait
    /// only inside this window; opening still rechecks the original scope.
    pub fn local_deadline_ms(&self) -> u64 {
        self.deadline
    }

    /// The paid reply may only be opened under its original routing and
    /// local processing window.
    pub fn is_current_cached(&self) -> bool {
        !self.scope.signal.is_cancelled() && SystemClock.monotonic_ms() < self.deadline
    }
}

/// A bounded page of candidate IDs, tied to the holder's original route.
pub struct NativeTextFounderArchivePage {
    // At most eight IDs. Both Sync decoders enforce their page size.
    actions: Vec<ActionId>,
    next: Option<InventoryCursor>,
    // Present when these IDs came from the holder's own outbox, not from its
    // archive. It keeps the end of that outbox as the page authenticated it.
    own_outbox: Option<V2MemberHistoryPage>,
    scope: ArchiveInventoryScope,
    _fee: Arc<DependencyPayment>,
}

impl NativeTextFounderArchivePage {
    /// IDs alone grant no permission to show, trust or persist a message.
    pub fn actions(&self) -> &[ActionId] {
        &self.actions
    }

    pub fn into_continuation(self) -> Option<NativeTextFounderArchiveContinuation> {
        Some(NativeTextFounderArchiveContinuation {
            cursor: self.next?,
            scope: self.scope,
            _fee: self._fee,
        })
    }

    /// First position read, first position after this page, and the outbox end
    /// the holder gave with it. Present only for the holder's own outbox.
    pub fn own_outbox_span(&self) -> Option<(u64, u64, u64)> {
        self.own_outbox.as_ref().map(V2MemberHistoryPage::span)
    }

    /// Read another part of the same outbox next, such as its newest posts.
    /// The start only orders requests. It cannot pass the end that this page
    /// authenticated, and the holder checks its approval again.
    pub fn into_own_outbox_window(
        self,
        start: u64,
    ) -> Option<NativeTextFounderArchiveContinuation> {
        let cursor = self.own_outbox.as_ref()?.window(start)?;
        Some(NativeTextFounderArchiveContinuation {
            cursor: InventoryCursor::OwnOutbox(cursor),
            scope: self.scope,
            _fee: self._fee,
        })
    }

    pub(super) fn original_holder(
        &self,
        action: ActionId,
        session: &FounderReceiveSession,
    ) -> Result<&NativeTextFounderArchivePeer, Refusal> {
        self.scope.require_current(session)?;
        // An own-outbox page follows its ordinals, so its IDs are not sorted.
        if !self.actions.contains(&action) {
            return Err(Refusal::Stale);
        }
        Ok(&self.scope.holder)
    }
}

/// Opaque continuation of the same checked inventory. It keeps the original
/// holder and its page payment but no reply buffer or earlier page history.
pub struct NativeTextFounderArchiveContinuation {
    cursor: InventoryCursor,
    scope: ArchiveInventoryScope,
    _fee: Arc<DependencyPayment>,
}

pub(in crate::store) enum FounderArchiveOperation<'a> {
    StartInventory(&'a NativeTextFounderArchivePeer),
    /// The first page also proves where the holder's outbox ends, so the
    /// caller can go on from any position with a window of that page.
    StartOwnOutbox(&'a NativeTextFounderArchivePeer),
    ContinueInventory(&'a NativeTextFounderArchiveContinuation),
    OpenInventory(&'a NativeTextFounderArchiveInventoryReply),
    PrepareOriginal(&'a NativeTextFounderArchivePage, ActionId, bool),
    CheckCopy(&'a NativeTextFounderDependencyResponse),
}

impl FounderArchiveOperation<'_> {
    pub(in crate::store) fn work_bytes(&self) -> usize {
        match self {
            // The shared dependency lane admits full wire replies before
            // Sync verifies the narrower page grammar.
            Self::StartInventory(_)
            | Self::StartOwnOutbox(_)
            | Self::ContinueInventory(_)
            | Self::PrepareOriginal(..)
            | Self::CheckCopy(_) => FOUNDER_DEPENDENCY_REPLY_FEE,
            Self::OpenInventory(_) => FOUNDER_DISCOVERY_REPLY_FEE,
        }
    }

    pub(in crate::store) fn run(
        self,
        (access, verifier): (
            V2FounderMemberDependencyAccess<'_>,
            &V2GeneralPrefixVerifier,
        ),
        (session, lane): (&FounderReceiveSession, &NativeChatMemberDependencies),
        already_selected: impl FnOnce(ActionId) -> Result<bool, Refusal>,
        fee: CatalogReadReservation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderReceiveOutcome, Refusal> {
        match self {
            Self::StartInventory(holder) => prepare_archive_inventory(
                access,
                verifier,
                lane,
                (holder, InventoryCursor::Archive(None), None),
                session,
                fee,
                rng,
            )
            .map(FounderReceiveOutcome::ArchiveInventoryRequest),
            Self::StartOwnOutbox(holder) => prepare_archive_inventory(
                access,
                verifier,
                lane,
                (
                    holder,
                    InventoryCursor::OwnOutbox(V2MemberHistoryCursor::first()),
                    None,
                ),
                session,
                fee,
                rng,
            )
            .map(FounderReceiveOutcome::ArchiveInventoryRequest),
            Self::ContinueInventory(previous) => {
                previous.scope.require_current(session)?;
                prepare_archive_inventory(
                    access,
                    verifier,
                    lane,
                    (
                        &previous.scope.holder,
                        previous.cursor,
                        Some(&previous.scope),
                    ),
                    session,
                    fee,
                    rng,
                )
                .map(FounderReceiveOutcome::ArchiveInventoryRequest)
            }
            Self::OpenInventory(reply) => {
                open_archive_inventory(access, verifier, reply, session, fee)
                    .map(FounderReceiveOutcome::ArchiveInventoryPage)
            }
            Self::CheckCopy(reply) => {
                let holder = reply.archive_holder.as_ref().ok_or(Refusal::Stale)?;
                let original = reply.open(access, verifier, session)?;
                // An author's own signed post is no evidence of a second copy.
                if original.as_ref().is_some_and(|original| {
                    original.admission_data() == holder.remote().admission_data()
                }) {
                    return Err(Refusal::Stale);
                }
                let copy = original
                    .as_ref()
                    .map(|original| NativeTextArchiveCopy::checked(holder.admission(), original));
                reply.require_current(session)?;
                Ok(FounderReceiveOutcome::ArchiveCopy(copy))
            }
            Self::PrepareOriginal(page, action, check_copy) => {
                let holder = page.original_holder(action, session)?;
                // The author's own outbox cannot confirm that a second member
                // keeps a copy.
                if check_copy && page.own_outbox.is_some() {
                    return Err(Refusal::Stale);
                }
                // A local copy can satisfy catch-up; only the holder's exact
                // answer can corroborate a recent local revision. Both paths
                // still require the live grant and this page's offer.
                let covered = already_selected(action)?;
                if !check_copy && covered {
                    page.scope.require_current(session)?;
                    return Ok(FounderReceiveOutcome::ArchiveOriginalRequest(None, true));
                }
                prepare_archive_original(
                    access,
                    verifier,
                    lane,
                    (holder, page, action),
                    session,
                    fee,
                    rng,
                )
                .map(|request| {
                    FounderReceiveOutcome::ArchiveOriginalRequest(Some(request), covered)
                })
            }
        }
    }
}

fn prepare_archive_inventory(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    lane: &NativeChatMemberDependencies,
    (holder, cursor, previous): (
        &NativeTextFounderArchivePeer,
        InventoryCursor,
        Option<&ArchiveInventoryScope>,
    ),
    session: &FounderReceiveSession,
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<NativeTextFounderArchiveInventory, Refusal> {
    let exchange = lane
        .capture_inventory(holder.peer())
        .ok_or(Refusal::Unavailable)?;
    holder.require_connection(&exchange.observe_connection())?;
    let prepared = match cursor {
        InventoryCursor::Archive(cursor) => access
            .prepare_archive_page(verifier, holder.remote(), cursor, rng)
            .map(PreparedInventory::Archive),
        InventoryCursor::OwnOutbox(cursor) => access
            .prepare_holder_history_page(verifier, holder.remote(), cursor, rng)
            .map(PreparedInventory::OwnOutbox),
    }
    .map_err(|_| Refusal::Stale)?;
    // Continuations keep the same original negative, independent of the
    // previous page's buffers and their payment.
    let scope = previous.cloned().unwrap_or_else(|| ArchiveInventoryScope {
        holder: holder.clone(),
        session: session.identity.clone(),
        signal: holder.constrain(access.into_observation().constrain(session.signal.clone())),
    });
    scope.require_current(session)?;
    Ok(NativeTextFounderArchiveInventory {
        exchange,
        prepared,
        scope,
        fee: Arc::new(DependencyPayment { _fee: fee }),
    })
}

fn open_archive_inventory(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    reply: &NativeTextFounderArchiveInventoryReply,
    session: &FounderReceiveSession,
    fee: CatalogReadReservation,
) -> Result<NativeTextFounderArchivePage, Refusal> {
    if !reply.is_current_cached() {
        return Err(Refusal::Stale);
    }
    reply.scope.require_current(session)?;
    let holder = reply.scope.holder.remote();
    let (actions, next, own_outbox) = match &reply.prepared {
        PreparedInventory::Archive(request) => {
            let page = access
                .open_archive_page_reply(verifier, holder, request, &reply.wire)
                .map_err(|_| Refusal::Failed)?;
            let next = page
                .continuation()
                .map(|cursor| InventoryCursor::Archive(Some(cursor)));
            (page.actions().to_vec(), next, None)
        }
        PreparedInventory::OwnOutbox(request) => {
            let page = access
                .open_holder_history_page_reply(verifier, holder, request, &reply.wire)
                .map_err(|_| Refusal::Failed)?;
            // One outbox covers every channel, so a page can name nothing in
            // this one and still continue.
            let actions: Vec<ActionId> = page.entries().iter().map(|entry| entry.action).collect();
            let next = page.continuation().map(InventoryCursor::OwnOutbox);
            (actions, next, Some(page))
        }
    };
    reply.scope.require_current(session)?;
    if !reply.is_current_cached() {
        return Err(Refusal::Stale);
    }
    Ok(NativeTextFounderArchivePage {
        actions,
        next,
        own_outbox,
        scope: reply.scope.clone(),
        _fee: Arc::new(DependencyPayment { _fee: fee }),
    })
}

fn prepare_archive_original(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    lane: &NativeChatMemberDependencies,
    (holder, page, action): (
        &NativeTextFounderArchivePeer,
        &NativeTextFounderArchivePage,
        ActionId,
    ),
    session: &FounderReceiveSession,
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<NativeTextFounderDependencyExchange, Refusal> {
    let exchange = lane
        .capture_archive_recovery(holder.peer())
        .ok_or(Refusal::Unavailable)?;
    holder.require_connection(&exchange.observe_connection())?;
    let (requester, provider) = exchange.route_data();
    let route = V2MemberDependencyRoute {
        requester,
        provider,
    };
    // Each list has its own exact request. The holder answers an archive
    // request from received posts only, so its own post would be a miss.
    let request = if page.own_outbox.is_some() {
        access.prepare_holder_original(verifier, holder.remote(), action, rng)
    } else {
        access.prepare_archive_original(verifier, holder.remote(), action, rng)
    }
    .map_err(|_| Refusal::Stale)?;
    let signal = access
        .into_observation()
        .constrain(page.scope.signal.clone())
        .retain_custody(Arc::new(DependencyPayment { _fee: fee }));
    if signal.is_cancelled() || !exchange.observe_route().is_current_cached() {
        return Err(Refusal::Cancelled);
    }
    Ok(NativeTextFounderDependencyExchange {
        exchange,
        route,
        request,
        session: session.identity.clone(),
        depth: 1,
        signal,
        archive_holder: Some(holder.clone()),
    })
}
