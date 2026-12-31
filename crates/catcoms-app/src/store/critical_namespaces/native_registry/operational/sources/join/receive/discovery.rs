//! Ordinary history eligibility from a successful passive proof on this
//! row's existing native peer connection. It never supplies a dial address
//! or an approval for governing history or removed-member review.
use super::dependencies::{ReplyPayment, ScopeAuthority};
use super::history_discovery::HistoryContactScope;
use super::*;
use crate::store::persistence::v2_member_transport::founder_history::workspace_files::{
    FilePeer, PageRate,
};
use catcoms_net::{
    NativeChatDiscovery, NativeChatDiscoveryExchange, NativeChatMemberDependencyIncoming,
    NativeChatMemberDependencyRequests,
};
use catcoms_replication::chat::owner_profile::AdmissionOrigin;
use catcoms_rt::TransportError;
use catcoms_sync::owner_v2::{
    DiscoveredV2Member, OpenedV2MemberDiscovery, PreparedV2MemberDiscovery,
    V2MemberDependencyRoute, V2MemberPublicationObservation,
};
use catcoms_sync::{V2MemberContactData, V2_MEMBER_CONTACT_BYTES};

pub(in crate::store) const PASSIVE_DISCOVERY_PEERS: usize = 64;
const DISCOVERY_FEE: usize = 8 * 1024;
const DISCOVERY_REPROBE_MS: u64 = 15_000;
type DiscoveryRefusal = V2MemberSaveRefusal;

pub(in crate::store) struct PassiveHistoryPeers {
    entries: [Option<PassiveHistoryEntry>; PASSIVE_DISCOVERY_PEERS],
    founder_outbox: Option<PassiveHistoryEntry>,
    // A cold row can lack its historical founder transport pin. The current
    // signed genesis holder can still exchange workspace traffic on its own
    // live connection. Archive, copy and governing lookups never see this slot.
    workspace_founder: Option<PassiveHistoryEntry>,
}

impl Default for PassiveHistoryPeers {
    fn default() -> Self {
        Self {
            entries: std::array::from_fn(|_| None),
            founder_outbox: None,
            workspace_founder: None,
        }
    }
}

struct PassiveHistoryEntry {
    signal: RequestCancellation,
    authority: Arc<PassiveHistoryGrant>,
    last_outbound_confirmation_ms: Option<u64>,
}

impl Drop for PassiveHistoryEntry {
    fn drop(&mut self) {
        self.authority.active.store(false, Ordering::SeqCst);
    }
}

struct PassiveHistoryGrant {
    copy_generation: Arc<()>,
    pages: Mutex<PageRate>,
    studio_pages: Mutex<PageRate>,
    copy_pages: Mutex<PageRate>,
    remote: DiscoveredV2Member,
    local: V2MemberPublicationObservation,
    connection: ConnectionLease,
    original: Arc<PassiveDiscoverySession>,
    // Valid only while this exact mounted row has no historical Noise pin.
    // Acquiring a pin retires the provisional grant before the next fresh proof.
    absent_pin: Option<Weak<OnceLock<PeerId>>>,
    active: AtomicBool,
}

catcoms_rt::redacted_debug! { PassiveHistoryGrant; }

impl FilePeer for PassiveHistoryGrant {
    fn remote(&self) -> &DiscoveredV2Member {
        &self.remote
    }
    fn copy_pages(&self) -> &Mutex<PageRate> {
        &self.copy_pages
    }
    fn studio_pages(&self) -> &Mutex<PageRate> {
        &self.studio_pages
    }
    fn pages(&self) -> &Mutex<PageRate> {
        &self.pages
    }
}

#[async_trait::async_trait]
impl RequestAuthority for PassiveHistoryGrant {
    fn authorized(&self) -> bool {
        self.active.load(Ordering::SeqCst)
            && self
                .absent_pin
                .as_ref()
                .is_none_or(|pin| pin.upgrade().is_some_and(|pin| pin.get().is_none()))
            && self.connection.is_live()
            && self.local.is_current_cached()
            && self.remote.is_live_cached()
            && self.original.authorized()
    }

    async fn revoked(&self) {
        // The cached verifier/UI negatives are synchronous. Wait on the
        // actual peer lifetime and poll other negatives only for paid work
        // that still holds this grant.
        while self.authorized() {
            tokio::select! {
                _ = self.connection.revoked() => return,
                _ = SystemClock.sleep(Duration::from_millis(25)) => {},
            }
        }
    }
}

struct PassiveDiscoverySession {
    row: Weak<JoinedRowSelection>,
    scope: Arc<Scope>,
    retired: Arc<AtomicBool>,
    life: watch::Receiver<bool>,
    authentication: AuthenticationNegative,
    ui: UiEffectNegative,
}

catcoms_rt::redacted_debug! {
    PassiveDiscoverySession;
    NativeTextJoinedDiscovery;
    NativeTextJoinedDiscoveryExchange;
    NativeTextJoinedDiscoveryReply;
}

#[async_trait::async_trait]
impl RequestAuthority for PassiveDiscoverySession {
    fn authorized(&self) -> bool {
        self.life.has_changed().is_ok()
            && self.authentication.is_live_cached()
            && self.ui.is_current_cached()
            && self.scope.is_open()
            && !self.retired.load(Ordering::SeqCst)
    }

    async fn revoked(&self) {
        let mut life = self.life.clone();
        while self.authorized() {
            tokio::select! {
                _ = life.changed() => return,
                _ = SystemClock.sleep(Duration::from_millis(25)) => {},
            }
        }
    }
}

struct DiscoveryCard {
    head: (OwnerHeaderId, u64),
    signed: [u8; V2_MEMBER_CONTACT_BYTES],
}

/// One source worker on the attached row. All cached grants share this one
/// original UI observation instead of pinning a command fee per discovered
/// peer. The session owns the closure edge and has no dial capability.
pub struct NativeTextJoinedDiscovery {
    _life: watch::Sender<bool>,
    original: Arc<PassiveDiscoverySession>,
    lane: NativeChatDiscovery,
    card: Mutex<Option<DiscoveryCard>>,
    refresh: Mutex<()>,
}

impl NativeTextJoinedDiscovery {
    pub(super) fn for_file_row(&self, row: &NativeTextJoinedRowSelection) -> bool {
        self.original.authorized() && self.original.row.ptr_eq(&Arc::downgrade(&row.original))
    }
    pub(super) fn file_authority(&self) -> Arc<dyn RequestAuthority> {
        self.original.clone()
    }

    pub fn next_connected_after(&self, peer: Option<PeerId>) -> Option<PeerId> {
        self.original
            .authorized()
            .then(|| self.lane.next_connected_after(peer))
            .flatten()
    }

    /// A recent outbound success can defer a routine probe. A remote
    /// provider can restart without closing TCP, so the local grant alone
    /// never defers forever. This supplies no new history authority.
    pub fn can_defer_probe(&self, peer: PeerId, now_ms: u64) -> bool {
        if !self.original.authorized() {
            return false;
        }
        let Some(row) = self.original.row.upgrade() else {
            return false;
        };
        let Ok(peers) = row.passive_history_peers.try_lock() else {
            return false;
        };
        peers.has_recent_outbound_confirmation(&self.original, peer, now_ms)
    }

    fn require_row(
        &self,
        selection: &NativeTextJoinedRowSelection,
    ) -> Result<(), DiscoveryRefusal> {
        if self
            .original
            .row
            .ptr_eq(&Arc::downgrade(&selection.original))
            && self.original.authorized()
        {
            return Ok(());
        }
        Err(DiscoveryRefusal::Stale)
    }

    fn constrain(&self, caller: RequestCancellation) -> RequestCancellation {
        let life = RequestCancellation::new(self.original.life.clone(), None)
            .with_authority(self.original.clone());
        HistoryContactScope::constrain(life, caller)
    }
}

struct DiscoveryQuery {
    request: PreparedV2MemberDiscovery,
    route: V2MemberDependencyRoute,
    connection: ConnectionLease,
    signal: RequestCancellation,
    _invocation: watch::Sender<bool>,
    discovery: Arc<PassiveDiscoverySession>,
}

pub struct NativeTextJoinedDiscoveryExchange {
    transport: NativeChatDiscoveryExchange,
    query: DiscoveryQuery,
}

pub struct NativeTextJoinedDiscoveryReply {
    wire: bytes::Bytes,
    query: DiscoveryQuery,
}

impl NativeTextJoinedDiscoveryExchange {
    pub async fn receive(self) -> Result<NativeTextJoinedDiscoveryReply, TransportError> {
        let wire = self
            .transport
            .request(self.query.request.wire_data(), self.query.signal.clone())
            .await?;
        Ok(NativeTextJoinedDiscoveryReply {
            wire,
            query: self.query,
        })
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// Attach only after the trusted native worker authorizes discovery for
    /// this existing connected row. This never captures a pre-Join actor.
    pub fn open_member_discovery(
        self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<
        (
            NativeTextJoinedDiscovery,
            NativeChatMemberDependencyRequests,
        ),
        DiscoveryRefusal,
    > {
        let lane = self
            .original
            .tcp
            .upgrade()
            .ok_or(DiscoveryRefusal::Unavailable)?
            .capture_attached_discovery()
            .map_err(|_| DiscoveryRefusal::Unavailable)?;
        let authentication = self.with_member_receiver(selection, caller, |source| {
            source
                .metadata
                .authentication_negative()
                .map_err(|_| DiscoveryRefusal::Unavailable)
        })?;
        let (_life, life) = watch::channel(false);
        let original = Arc::new(PassiveDiscoverySession {
            row: Arc::downgrade(&selection.original),
            scope: selection.original.scope.clone(),
            retired: selection.original.retired.clone(),
            life,
            authentication,
            ui: self.original.command.ui.into_effect_negative(),
        });
        if caller.is_cancelled() {
            return Err(DiscoveryRefusal::Cancelled);
        }
        let requests = lane
            .try_attach(original.clone())
            .map_err(|_| DiscoveryRefusal::Busy)?;
        Ok((
            NativeTextJoinedDiscovery {
                _life,
                original,
                lane,
                card: Mutex::new(None),
                refresh: Mutex::new(()),
            },
            requests,
        ))
    }

    /// Refresh one local card on the paced native worker, never during a
    /// network request. Capture its head with the existing authorized key
    /// operation. Only the latest matching card can serve later exchanges.
    pub fn refresh_discovery_card(
        self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        caller: &RequestCancellation,
    ) -> Result<(), DiscoveryRefusal> {
        session.require_row(selection)?;
        let _refresh = session
            .refresh
            .try_lock()
            .map_err(|_| DiscoveryRefusal::Busy)?;
        let head =
            self.with_member_receiver(selection, caller, |source| source.discovery_head())?;
        if session
            .card
            .try_lock()
            .map_err(|_| DiscoveryRefusal::Busy)?
            .as_ref()
            .is_some_and(|card| card.head == head)
        {
            return Ok(());
        }
        let (signed, signed_head) = self.sign_contact_for_selected_head(selection, caller)?;
        session.require_row(selection)?;
        if caller.is_cancelled() {
            return Err(DiscoveryRefusal::Stale);
        }
        // Cache the exact head the signer held, including a valid successor
        // selected between the preflight and the actual signing operation.
        *session.card.lock().map_err(|_| DiscoveryRefusal::Failed)? = Some(DiscoveryCard {
            head: signed_head,
            signed,
        });
        Ok(())
    }

    pub fn prepare_discovery_probe(
        self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        peer: PeerId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedDiscoveryExchange, DiscoveryRefusal> {
        self.prepare_discovery_with_current_card(selection, session, peer, caller, rng)?
            .ok_or(DiscoveryRefusal::Unavailable)
    }

    /// Prepare on the original authenticated route when the cached card
    /// matches the checked head. An empty result allows the paced worker
    /// to refresh under a separate row turn before trying this route again.
    pub fn prepare_discovery_with_current_card(
        self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        peer: PeerId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextJoinedDiscoveryExchange>, DiscoveryRefusal> {
        session.require_row(selection)?;
        let caller = session.constrain(caller);
        let transport = session
            .lane
            .capture_request(peer)
            .ok_or(DiscoveryRefusal::Unavailable)?;
        let connection = transport.observe_connection();
        let (requester, provider) = transport.route_data();
        let route = V2MemberDependencyRoute {
            requester,
            provider,
        };
        let prepared = self.with_member_receiver(selection, &caller, |source| {
            if !connection.is_live() {
                return Err(DiscoveryRefusal::Stale);
            }
            let fee = source
                .metadata
                .reserve_join_node(DISCOVERY_FEE)
                .map_err(|_| DiscoveryRefusal::Busy)?;
            let Some(signed) = source.current_discovery_card(session)? else {
                return Ok(None);
            };
            let card =
                V2MemberContactData::decode(&signed).map_err(|_| DiscoveryRefusal::Failed)?;
            let request = source
                .node
                .prepare_member_discovery(source.prefix, route, &card, rng)
                .map_err(|_| DiscoveryRefusal::Stale)?;
            let (observed, auth) = source.effect_data()?;
            Ok(Some((request, observed, auth, fee)))
        })?;
        session.require_row(selection)?;
        let Some((request, observed, auth, fee)) = prepared else {
            return Ok(None);
        };
        let (signal, _invocation) = self.dependency_signal(selection, caller, auth, observed);
        let signal = signal.retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        Ok(Some(NativeTextJoinedDiscoveryExchange {
            transport,
            query: DiscoveryQuery {
                request,
                route,
                connection,
                signal,
                _invocation,
                discovery: session.original.clone(),
            },
        }))
    }

    /// Reports the first outbound confirmation on this exact grant. Its remote
    /// endpoint installed the requester before answering, so the caller may
    /// wake delayed document replay. Routine refreshes retain their original grant.
    pub fn accept_discovery_reply(
        self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        reply: NativeTextJoinedDiscoveryReply,
        caller: &RequestCancellation,
        now_ms: u64,
    ) -> Result<bool, DiscoveryRefusal> {
        let query = &reply.query;
        session.require_row(selection)?;
        if !Arc::ptr_eq(&query.discovery, &session.original)
            || query.signal.is_cancelled()
            || !query.connection.is_live()
        {
            return Err(DiscoveryRefusal::Stale);
        }
        self.with_member_receiver(selection, caller, |source| {
            let remote = source
                .node
                .open_member_discovery_reply(
                    source.prefix,
                    query.route,
                    &query.request,
                    &reply.wire,
                )
                .map_err(|_| DiscoveryRefusal::Stale)?;
            if query.signal.is_cancelled() || caller.is_cancelled() {
                return Err(DiscoveryRefusal::Cancelled);
            }
            source.install_passive_history_peer(
                selection,
                session,
                remote,
                query.connection.clone(),
            )
        })?;
        // The exact received reply passed the final physical check. An
        // incoming probe alone cannot postpone a confirmation of our own.
        let first = selection
            .original
            .passive_history_peers
            .try_lock()
            .is_ok_and(|mut peers| {
                peers.note_outbound_confirmation(
                    &session.original,
                    query.route.provider,
                    &query.connection,
                    now_ms,
                )
            });
        Ok(first)
    }

    pub fn serve_discovery_probe(
        self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        incoming: NativeChatMemberDependencyIncoming,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), DiscoveryRefusal> {
        session.require_row(selection)?;
        let caller = session.constrain(caller);
        let (requester, wire) = incoming.current_data().ok_or(DiscoveryRefusal::Cancelled)?;
        if !session.lane.owns_request(&incoming) || !OpenedV2MemberDiscovery::recognizes(wire) {
            return Err(DiscoveryRefusal::Stale);
        }
        let waiting = incoming.cancellation_authority();
        let connection = incoming
            .observe_connection()
            .ok_or(DiscoveryRefusal::Cancelled)?;
        let (reply, observed, auth, fee) =
            self.with_member_receiver(selection, &caller, |source| {
                let fee = source
                    .metadata
                    .reserve_join_node(DISCOVERY_FEE)
                    .map_err(|_| DiscoveryRefusal::Busy)?;
                let route = V2MemberDependencyRoute {
                    requester,
                    provider: source.node.local_peer_data(),
                };
                let request = source
                    .node
                    .open_member_discovery_request(source.prefix, route, wire)
                    .map_err(|_| DiscoveryRefusal::Stale)?;
                let signed = source.discovery_card(session)?;
                let card =
                    V2MemberContactData::decode(&signed).map_err(|_| DiscoveryRefusal::Failed)?;
                let reply = source
                    .node
                    .seal_member_discovery_reply(source.prefix, route, &request, &card, rng)
                    .map_err(|_| DiscoveryRefusal::Stale)?;
                if !waiting.authorized() || caller.is_cancelled() {
                    return Err(DiscoveryRefusal::Cancelled);
                }
                let (observed, auth) = source.effect_data()?;
                source.install_passive_history_peer(
                    selection,
                    session,
                    request.into_requester(),
                    connection,
                )?;
                Ok((reply, observed, auth, fee))
            })?;
        if !waiting.authorized() {
            return Err(DiscoveryRefusal::Cancelled);
        }
        let (signal, _invocation) = self.dependency_signal(selection, caller, auth, observed);
        incoming
            .respond(
                bytes::Bytes::from(reply),
                Arc::new(ScopeAuthority(signal)),
                Arc::new(ReplyPayment {
                    _invocation,
                    _fee: fee,
                }),
            )
            .map_err(|_| DiscoveryRefusal::Cancelled)
    }
}

impl<R: CryptoRngCore> ReceiverSource<'_, R> {
    fn discovery_head(&self) -> Result<(OwnerHeaderId, u64), DiscoveryRefusal> {
        let (head, _, epoch) = self
            .node
            .selected_join_data()
            .map_err(|_| DiscoveryRefusal::Stale)?;
        Ok((head, epoch))
    }

    fn discovery_card(
        &self,
        session: &NativeTextJoinedDiscovery,
    ) -> Result<[u8; V2_MEMBER_CONTACT_BYTES], DiscoveryRefusal> {
        self.current_discovery_card(session)?
            .ok_or(DiscoveryRefusal::Unavailable)
    }

    fn current_discovery_card(
        &self,
        session: &NativeTextJoinedDiscovery,
    ) -> Result<Option<[u8; V2_MEMBER_CONTACT_BYTES]>, DiscoveryRefusal> {
        let head = self.discovery_head()?;
        Ok(session
            .card
            .try_lock()
            .map_err(|_| DiscoveryRefusal::Busy)?
            .as_ref()
            .filter(|card| card.head == head)
            .map(|card| card.signed))
    }

    fn install_passive_history_peer(
        &self,
        selection: &NativeTextJoinedRowSelection,
        session: &NativeTextJoinedDiscovery,
        remote: DiscoveredV2Member,
        connection: ConnectionLease,
    ) -> Result<(), DiscoveryRefusal> {
        session.require_row(selection)?;
        let local = self
            .node
            .observe_member_publication(self.prefix)
            .map_err(|_| DiscoveryRefusal::Stale)?;
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| DiscoveryRefusal::Stale)?;
        let admission = OwnerBodyId::from_bytes(*remote.admission_data().as_bytes());
        let peer = remote.peer_data();
        // The joined Core verifier already proves the original invitation
        // pin. Only the genesis Admission can supply founder eligibility.
        let profile = verifier.replay_data().profile().spec();
        let selected = verifier
            .admission(remote.admission_data())
            .map_err(|_| DiscoveryRefusal::Stale)?;
        let spec = selected.admission_data().spec();
        let founder = self.founder.or(self.founder_hint.get().copied());
        let matches_founder_admission = spec.subject == profile.founder
            && matches!(spec.origin, AdmissionOrigin::Founder { creation } if creation == profile.creation);
        let kind = DiscoveryHolder::from_proof(founder, peer, matches_founder_admission)?;
        let explicit = selection
            .original
            .governing_peers
            .try_lock()
            .map_err(|_| DiscoveryRefusal::Busy)?;
        if explicit.iter().flatten().any(|entry| {
            let known = entry.contact;
            verifier.replay_data().slot(known.admission).is_some()
                && ((known.peer == peer) != (known.admission == admission))
        }) {
            return Err(DiscoveryRefusal::Stale);
        }
        selection
            .original
            .passive_history_peers
            .try_lock()
            .map_err(|_| DiscoveryRefusal::Busy)?
            .install(
                PassiveHistoryGrant {
                    copy_generation: Arc::new(()),
                    pages: Mutex::default(),
                    studio_pages: Mutex::default(),
                    copy_pages: Mutex::default(),
                    remote,
                    local,
                    connection,
                    original: session.original.clone(),
                    absent_pin: (kind == DiscoveryHolder::WorkspaceFounder)
                        .then(|| Arc::downgrade(self.founder_hint)),
                    active: AtomicBool::new(true),
                },
                kind,
            )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DiscoveryHolder {
    Ordinary,
    PinnedFounder,
    WorkspaceFounder,
}

impl DiscoveryHolder {
    /// The genesis admission was verified against this exact MLS profile and
    /// creation. It never enters the ordinary archive slots or replaces a pin.
    fn from_proof(
        pin: Option<PeerId>,
        peer: PeerId,
        genesis: bool,
    ) -> Result<Self, DiscoveryRefusal> {
        match (pin, genesis) {
            (None, true) => Ok(Self::WorkspaceFounder),
            (Some(expected), true) if expected == peer => Ok(Self::PinnedFounder),
            (expected, false) if expected != Some(peer) => Ok(Self::Ordinary),
            _ => Err(DiscoveryRefusal::Stale),
        }
    }
}

impl PassiveHistoryPeers {
    /// A signed contact supplies no dial authority. A recovered, unpinned
    /// founder has workspace-only access and cannot supply a call endpoint.
    pub(super) fn voice_contact(
        &self,
        matches: impl Fn(PeerId, OwnerBodyId) -> bool,
    ) -> Option<super::voice::VoiceContact> {
        self.entries
            .iter()
            .chain([&self.founder_outbox])
            .flatten()
            .find_map(|entry| {
                let grant = &entry.authority;
                let peer = grant.remote.peer_data();
                let admission = OwnerBodyId::from_bytes(*grant.remote.admission_data().as_bytes());
                (matches(peer, admission) && !entry.signal.is_cancelled()).then(|| {
                    super::voice::VoiceContact {
                        peer,
                        admission,
                        connection: grant.connection.clone(),
                        signal: entry.signal.clone(),
                    }
                })
            })
    }

    fn install(
        &mut self,
        authority: PassiveHistoryGrant,
        kind: DiscoveryHolder,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !authority.authorized() {
            return Err(Refusal::Stale);
        }
        self.prune();
        let peer = authority.remote.peer_data();
        let admission = authority.remote.admission_data();
        for original in self
            .entries
            .iter()
            .chain([&self.founder_outbox, &self.workspace_founder])
            .flatten()
        {
            let old = &original.authority;
            if old.remote.peer_data() == peer || old.remote.admission_data() == admission {
                // An exact repeat leaves the original grant and all existing
                // in-flight ordinary pages alive. Refuse ambiguous identities.
                return if old.remote.peer_data() == peer
                    && old.remote.admission_data() == admission
                    && old.connection.is_same(&authority.connection)
                {
                    Ok(())
                } else {
                    Err(Refusal::Stale)
                };
            }
        }
        let slot = match kind {
            DiscoveryHolder::Ordinary => self.entries.iter_mut().find(|slot| slot.is_none()),
            DiscoveryHolder::PinnedFounder => self
                .founder_outbox
                .is_none()
                .then_some(&mut self.founder_outbox),
            DiscoveryHolder::WorkspaceFounder => self
                .workspace_founder
                .is_none()
                .then_some(&mut self.workspace_founder),
        }
        .ok_or(Refusal::Busy)?;
        let lifetime = authority.original.life.clone();
        let authority = Arc::new(authority);
        let signal = RequestCancellation::new(lifetime, None).with_authority(authority.clone());
        *slot = Some(PassiveHistoryEntry {
            signal,
            authority,
            last_outbound_confirmation_ms: None,
        });
        Ok(())
    }

    fn note_outbound_confirmation(
        &mut self,
        session: &Arc<PassiveDiscoverySession>,
        peer: PeerId,
        connection: &ConnectionLease,
        now_ms: u64,
    ) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .chain([&mut self.founder_outbox, &mut self.workspace_founder])
            .flatten()
            .find(|entry| {
                entry.matches_session_peer(session, peer)
                    && entry.authority.connection.is_same(connection)
            })
        {
            return entry
                .last_outbound_confirmation_ms
                .replace(now_ms)
                .is_none();
        }
        false
    }

    fn has_recent_outbound_confirmation(
        &self,
        session: &Arc<PassiveDiscoverySession>,
        peer: PeerId,
        now_ms: u64,
    ) -> bool {
        self.entries
            .iter()
            .chain([&self.founder_outbox, &self.workspace_founder])
            .flatten()
            .any(|entry| {
                entry.matches_session_peer(session, peer)
                    && entry
                        .last_outbound_confirmation_ms
                        .and_then(|then| now_ms.checked_sub(then))
                        .is_some_and(|age| age < DISCOVERY_REPROBE_MS)
            })
    }

    pub(super) fn workspace_contact(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
    ) -> Option<Arc<dyn RequestAuthority>> {
        // A cold subscription can predate its founder hint. The founder must
        // still have proved the exact current carrier, like every ordinary peer.
        self.entries
            .iter()
            .chain([&self.founder_outbox, &self.workspace_founder])
            .flatten()
            .find_map(|entry| {
                let grant = &entry.authority;
                (grant.remote.peer_data() == peer
                    && grant.connection.is_same(connection)
                    && grant.authorized())
                .then(|| grant.clone() as Arc<dyn RequestAuthority>)
            })
    }
    /// File bytes require the live signed Discovery proof even on a manually approved route.
    pub(super) fn file_holder(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
        replay: &ReplayMath,
    ) -> Option<(OwnerBodyId, RequestCancellation, Arc<dyn FilePeer>)> {
        self.entries
            .iter()
            .chain([&self.founder_outbox])
            .flatten()
            .find_map(|entry| {
                let (admission, signal) = entry.approves(peer, connection, replay)?;
                Some((
                    admission,
                    signal,
                    entry.authority.clone() as Arc<dyn FilePeer>,
                ))
            })
    }
    pub(in crate::store) fn approved(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
        replay: &ReplayMath,
    ) -> Option<(OwnerBodyId, RequestCancellation)> {
        self.entries
            .iter()
            .flatten()
            .find_map(|entry| entry.approves(peer, connection, replay))
    }

    pub(in crate::store) fn approved_founder_outbox(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
        replay: &ReplayMath,
    ) -> Option<(OwnerBodyId, RequestCancellation)> {
        self.founder_outbox
            .as_ref()?
            .approves(peer, connection, replay)
    }

    pub(in crate::store) fn founder_outbox_peer(&self) -> Option<PeerId> {
        let grant = self.founder_outbox.as_ref()?;
        (!grant.signal.is_cancelled()).then(|| grant.authority.remote.peer_data())
    }

    pub(in crate::store) fn copy_holders(&self) -> Vec<crate::store::NativeTextCopyHolder> {
        self.entries
            .iter()
            .chain([&self.founder_outbox])
            .flatten()
            .filter(|entry| !entry.signal.is_cancelled())
            .map(|entry| {
                crate::store::NativeTextCopyHolder::current(
                    entry.authority.remote.peer_data(),
                    *entry.authority.remote.admission_data().as_bytes(),
                    &entry.authority.copy_generation,
                )
            })
            .collect()
    }

    pub(super) fn copy_grant(
        &self,
        selected: &crate::store::NativeTextCopyHolder,
        connection: &ConnectionLease,
        replay: &ReplayMath,
    ) -> Option<Arc<dyn FilePeer>> {
        self.entries
            .iter()
            .chain([&self.founder_outbox])
            .flatten()
            .find_map(|entry| {
                let (admission, _) = entry.approves(selected.peer, connection, replay)?;
                let actual = crate::store::NativeTextCopyHolder::current(
                    selected.peer,
                    *admission.as_bytes(),
                    &entry.authority.copy_generation,
                );
                selected
                    .same_grant(&actual)
                    .then(|| entry.authority.clone() as Arc<dyn FilePeer>)
            })
    }

    pub(in crate::store) fn live_peers(&self) -> impl Iterator<Item = PeerId> + '_ {
        self.entries
            .iter()
            .flatten()
            .filter(|entry| !entry.signal.is_cancelled())
            .map(|entry| entry.authority.remote.peer_data())
    }

    pub(in crate::store) fn prune(&mut self) {
        for slot in self
            .entries
            .iter_mut()
            .chain([&mut self.founder_outbox, &mut self.workspace_founder])
        {
            if slot
                .as_ref()
                .is_some_and(|entry| entry.signal.is_cancelled())
            {
                *slot = None;
            }
        }
    }

    pub(in crate::store) fn retire_conflicts(&mut self, peer: PeerId, admission: OwnerBodyId) {
        for slot in self
            .entries
            .iter_mut()
            .chain([&mut self.founder_outbox, &mut self.workspace_founder])
        {
            if slot.as_ref().is_some_and(|entry| {
                let remote = &entry.authority.remote;
                (remote.peer_data() == peer)
                    != (remote.admission_data().as_bytes() == admission.as_bytes())
            }) {
                *slot = None;
            }
        }
    }
}

impl PassiveHistoryEntry {
    fn matches_session_peer(&self, session: &Arc<PassiveDiscoverySession>, peer: PeerId) -> bool {
        // Last-socket loss revokes this exact lease. A same-key reconnect
        // cannot make the older grant eligible for deferral again.
        self.authority.remote.peer_data() == peer
            && Arc::ptr_eq(&self.authority.original, session)
            && !self.signal.is_cancelled()
    }

    fn approves(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
        replay: &ReplayMath,
    ) -> Option<(OwnerBodyId, RequestCancellation)> {
        let proof = &self.authority;
        if proof.remote.peer_data() != peer
            || !proof.connection.is_same(connection)
            || self.signal.is_cancelled()
        {
            return None;
        }
        let admission = OwnerBodyId::from_bytes(*proof.remote.admission_data().as_bytes());
        replay.slot(admission)?;
        Some((admission, self.signal.clone()))
    }
}

#[cfg(test)]
impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// Model a recovered row missing its optional in-memory pin, without
    /// disturbing its authenticated TCP or manufacturing a Discovery grant.
    pub(in crate::store) fn detach_founder_pin_for_voice_test(
        self,
    ) -> (PeerId, Arc<OnceLock<PeerId>>) {
        let mounted = self.mounted.upgrade().unwrap();
        let mut slot = mounted.try_lock().unwrap();
        let runtime = slot.as_mut().unwrap();
        let original = *runtime.founder_contact.get().unwrap();
        runtime.founder_contact = Arc::new(OnceLock::new());
        (original, runtime.founder_contact.clone())
    }
}

#[cfg(test)]
mod discovery_holder_tests {
    use super::*;

    #[test]
    fn genesis_member_without_a_pin_gets_only_connection_local_workspace_access() {
        let founder = PeerId::from_u64(1);
        let other = PeerId::from_u64(2);
        assert_eq!(
            DiscoveryHolder::from_proof(None, founder, true).unwrap(),
            DiscoveryHolder::WorkspaceFounder
        );
        assert_eq!(
            DiscoveryHolder::from_proof(Some(founder), founder, true).unwrap(),
            DiscoveryHolder::PinnedFounder
        );
        assert_eq!(
            DiscoveryHolder::from_proof(Some(founder), other, false).unwrap(),
            DiscoveryHolder::Ordinary
        );
        assert!(DiscoveryHolder::from_proof(Some(founder), founder, false).is_err());
        assert!(DiscoveryHolder::from_proof(Some(founder), other, true).is_err());
    }
}
