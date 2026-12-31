//! Founder-side requests to ordinary archive holders. The original signed
//! Discovery only identifies a connected holder. Its archive responder
//! independently checks its own ordinary contact approval.
use super::*;
use catcoms_net::NativeChatMemberInventoryExchange;
use catcoms_sync::owner_v2::{
    PreparedV2ArchiveHistoryRequest, V2ArchiveHistoryCursor, V2ArchiveHistoryPage,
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

    /// Model a proof retained from a different connection of the same key.
    /// Wait for the completed Discovery reply to release its actual grant.
    #[cfg(test)]
    pub(in crate::store) async fn replace_voice_lease_for_test(&self) -> ConnectionLease {
        let state = self.state.upgrade().unwrap();
        loop {
            {
                let mut contacts = state.contacts.try_lock().unwrap();
                assert_eq!(contacts.len(), 1);
                if let Some(grant) = Arc::get_mut(&mut contacts[0]) {
                    grant.connection = ConnectionLease::default();
                    return grant.connection.clone();
                }
            }
            tokio::task::yield_now().await;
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

impl FounderHistoryProvider {
    /// Resolve the same signed holder in the reverse direction. A reconnect
    /// under the same peer key must first obtain a new Discovery proof.
    pub(in crate::store) fn voice_holder(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Result<NativeTextFounderArchivePeer, Refusal> {
        self.approved(peer, connection)
            .map(NativeTextFounderArchivePeer)
    }
}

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

    pub(in crate::store) fn constrain(&self, caller: RequestCancellation) -> RequestCancellation {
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

/// Paid request to one already connected holder's ordinary archive.
pub struct NativeTextFounderArchiveInventory {
    exchange: NativeChatMemberInventoryExchange,
    prepared: PreparedV2ArchiveHistoryRequest,
    scope: ArchiveInventoryScope,
    fee: Arc<DependencyPayment>,
}

impl NativeTextFounderArchiveInventory {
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
    prepared: PreparedV2ArchiveHistoryRequest,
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
    page: V2ArchiveHistoryPage,
    scope: ArchiveInventoryScope,
    _fee: Arc<DependencyPayment>,
}

impl NativeTextFounderArchivePage {
    /// IDs alone grant no permission to show, trust or persist a message.
    pub fn actions(&self) -> &[ActionId] {
        self.page.actions()
    }

    pub fn into_continuation(self) -> Option<NativeTextFounderArchiveContinuation> {
        Some(NativeTextFounderArchiveContinuation {
            cursor: self.page.continuation()?,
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
        if self.page.actions().binary_search(&action).is_err() {
            return Err(Refusal::Stale);
        }
        Ok(&self.scope.holder)
    }
}

/// Opaque continuation of the same checked inventory. It keeps the original
/// holder and its page payment but no reply buffer or earlier page history.
pub struct NativeTextFounderArchiveContinuation {
    cursor: V2ArchiveHistoryCursor,
    scope: ArchiveInventoryScope,
    _fee: Arc<DependencyPayment>,
}

pub(in crate::store) enum FounderArchiveOperation<'a> {
    StartInventory(&'a NativeTextFounderArchivePeer),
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
                (holder, None, None),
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
                        Some(previous.cursor),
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
                let copy = original
                    .as_ref()
                    .map(|original| NativeTextArchiveCopy::checked(holder.admission(), original));
                reply.require_current(session)?;
                Ok(FounderReceiveOutcome::ArchiveCopy(copy))
            }
            Self::PrepareOriginal(page, action, check_copy) => {
                let holder = page.original_holder(action, session)?;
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
        Option<V2ArchiveHistoryCursor>,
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
    let prepared = access
        .prepare_archive_page(verifier, holder.remote(), cursor, rng)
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
    let page = access
        .open_archive_page_reply(
            verifier,
            reply.scope.holder.remote(),
            &reply.prepared,
            &reply.wire,
        )
        .map_err(|_| Refusal::Failed)?;
    reply.scope.require_current(session)?;
    if !reply.is_current_cached() {
        return Err(Refusal::Stale);
    }
    Ok(NativeTextFounderArchivePage {
        page,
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
    let request = access
        .prepare_archive_original(verifier, holder.remote(), action, rng)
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
