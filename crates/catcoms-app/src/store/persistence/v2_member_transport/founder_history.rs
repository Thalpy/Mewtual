//! Ephemeral authorization for reading the original founder's own outbox.
use super::*;
use crate::store::persistence::v2_member_outbox::{
    DispositionCode, MemberEntryStatus, MemberOutboxContextId,
};
use catcoms_replication::chat::owner_header::OwnerHeaderId;
use catcoms_rt::{
    Clock, ConnectionLease, NativeChatKeyEnds, NativeChatPreparedKeyCut,
    NativeChatSourceObservation, PeerId, RequestAuthority, SystemClock,
};
use catcoms_sync::owner_v2::{
    DiscoveredV2Member, V2MemberHistoryCursor, V2MemberHistoryEntry, V2MemberHistoryPage,
    V2_MEMBER_HISTORY_PAGE_SPAN,
};
use catcoms_sync::{V2MemberContactData, V2_MEMBER_CONTACT_BYTES};
use std::{sync::Mutex, time::Duration};

pub(in crate::store) mod recovery;
pub(in crate::store) mod workspace_files;
pub(in crate::store) mod workspace_pull;
pub(in crate::store) mod workspace_studio;

// Only one proof for a device Admission and a live connected peer.
const MAX_CONTACTS: usize = 64;
// The extra 256 bytes per grant retain the native worker's bounded peer
// queue and candidate snapshots. A checked page and its cursor pay separately.
pub(in crate::store) const FOUNDER_DISCOVERY_STATE_FEE: usize = MAX_CONTACTS * (1024 + 256) + 8192;
pub(in crate::store) const FOUNDER_DISCOVERY_REPLY_FEE: usize = 8 * 1024;

pub(in crate::store) type MemberContactKeys<'a> = (
    &'a NativeChatSourceObservation,
    &'a mut NativeChatPreparedKeyCut,
    &'a mut NativeChatKeyEnds,
);

type Listener = ([u8; 38], u16);

pub(in crate::store) struct FounderHistoryProvider {
    pub(in crate::store) listener: Listener,
    original: RequestCancellation,
    contacts: Mutex<Vec<Arc<Grant>>>,
    card: Mutex<Option<Card>>,
    // This state owns no issuer, network, outbox, vault or native runtime.
    payment: Arc<CatalogReadReservation>,
}

struct Card {
    position: (OwnerHeaderId, u64),
    signed: [u8; V2_MEMBER_CONTACT_BYTES],
}

struct Grant {
    // A first responder-side reply can race the reader installing its grant.
    // Its first subsequent successful request gets a second, coalesced wake.
    workspace_replay_stage: std::sync::atomic::AtomicU8,
    copy_generation: Arc<()>,
    original: RequestCancellation,
    connection: ConnectionLease,
    pages: Mutex<workspace_files::PageRate>,
    studio_pages: Mutex<workspace_files::PageRate>,
    copy_pages: Mutex<workspace_files::PageRate>,
    remote: DiscoveredV2Member,
    _payment: Arc<CatalogReadReservation>,
}

catcoms_rt::redacted_debug! { Grant; }

#[async_trait::async_trait]
impl RequestAuthority for Grant {
    fn authorized(&self) -> bool {
        !self.original.is_cancelled() && self.connection.is_live() && self.remote.is_live_cached()
    }

    async fn revoked(&self) {
        let mut original = self.original.clone();
        while self.authorized() {
            tokio::select! {
                _ = self.connection.revoked() => return,
                _ = original.cancelled() => return,
                _ = SystemClock.sleep(Duration::from_millis(25)) => {}
            }
        }
    }
}

impl FounderHistoryProvider {
    pub(in crate::store) fn file_scope(&self) -> RequestCancellation {
        self.original.clone()
    }
    pub(in crate::store) fn new(
        listener: Listener,
        original: RequestCancellation,
        payment: CatalogReadReservation,
    ) -> Self {
        Self {
            listener,
            original,
            contacts: Mutex::new(Vec::with_capacity(MAX_CONTACTS)),
            card: Mutex::new(None),
            payment: Arc::new(payment),
        }
    }

    fn register(
        &self,
        connection: ConnectionLease,
        remote: DiscoveredV2Member,
    ) -> Result<Arc<Grant>, Refusal> {
        let mut contacts = self.contacts.try_lock().map_err(|_| Refusal::Busy)?;
        contacts.retain(|grant| grant.authorized());
        for grant in contacts.iter() {
            let same_peer = grant.remote.peer_data() == remote.peer_data();
            let same_admission = grant.remote.admission_data() == remote.admission_data();
            if same_peer || same_admission {
                // A current repeat leaves dependent work on the same
                // original proof. Ambiguous identities wait for revocation.
                return if same_peer && same_admission && grant.connection.is_same(&connection) {
                    Ok(grant.clone())
                } else {
                    Err(Refusal::Stale)
                };
            }
        }
        if contacts.len() == MAX_CONTACTS {
            return Err(Refusal::Busy);
        }
        let grant = Arc::new(Grant {
            workspace_replay_stage: std::sync::atomic::AtomicU8::new(0),
            copy_generation: Arc::new(()),
            original: self.original.clone(),
            connection,
            remote,
            pages: Mutex::default(),
            studio_pages: Mutex::default(),
            copy_pages: Mutex::default(),
            _payment: self.payment.clone(),
        });
        if !grant.authorized() {
            return Err(Refusal::Stale);
        }
        contacts.push(grant.clone());
        Ok(grant)
    }

    pub(in crate::store) fn take_workspace_replay(
        &self,
        peer: PeerId,
        connection: &ConnectionLease,
        discovery_reply: bool,
    ) -> bool {
        let Ok(grant) = self.approved(peer, connection) else {
            return false;
        };
        let stage = if discovery_reply { 1 } else { 2 };
        grant
            .workspace_replay_stage
            .fetch_max(stage, std::sync::atomic::Ordering::Relaxed)
            < stage
    }

    fn approved(&self, peer: PeerId, connection: &ConnectionLease) -> Result<Arc<Grant>, Refusal> {
        self.contacts
            .try_lock()
            .map_err(|_| Refusal::Busy)?
            .iter()
            .find(|grant| {
                grant.remote.peer_data() == peer
                    && grant.connection.is_same(connection)
                    && grant.authorized()
            })
            .cloned()
            .ok_or(Refusal::Stale)
    }
}

pub(in crate::store) fn prepare_discovery_reply(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    (incoming, session): (&NativeChatMemberDependencyIncoming, &FounderHistoryProvider),
    keys: MemberContactKeys<'_>,
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<FounderDependencyReply, Refusal> {
    let waiting = incoming.cancellation_authority();
    let (requester, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
    let connection = incoming.observe_connection().ok_or(Refusal::Cancelled)?;
    let request = access
        .open_member_discovery_request(verifier, requester, wire)
        .map_err(|_| Refusal::Stale)?;
    if !waiting.authorized() || session.original.is_cancelled() {
        return Err(Refusal::Cancelled);
    }
    let replay = verifier.replay_data();
    let position = (replay.header().id(), replay.mls_epoch_data());
    let signed = {
        let mut cache = session.card.try_lock().map_err(|_| Refusal::Busy)?;
        if let Some(card) = cache.as_ref().filter(|card| card.position == position) {
            card.signed
        } else {
            let (peer, port) = &session.listener;
            let signed = access
                .sign_member_contact_native(verifier, (peer, *port), keys)
                .map_err(|_| Refusal::Failed)?;
            *cache = Some(Card { position, signed });
            signed
        }
    };
    let card = V2MemberContactData::decode(&signed).map_err(|_| Refusal::Failed)?;
    let reply = access
        .seal_member_discovery_reply(verifier, &request, &card, rng)
        .map_err(|_| Refusal::Stale)?;
    if !waiting.authorized() {
        return Err(Refusal::Cancelled);
    }
    // Reserve the actual grant before a success can reach the requester.
    // A failed or late enqueue cannot authorize a different connection.
    let grant = session.register(connection, request.into_requester())?;
    Ok(FounderDependencyReply {
        wire: bytes::Bytes::from(reply),
        observation: access.into_observation(),
        requester: None,
        approval: Some(grant),
        fee,
    })
}

pub(in crate::store) fn is_author_copy(incoming: &NativeChatMemberDependencyIncoming) -> bool {
    incoming
        .current_data()
        .is_some_and(|(_, wire)| catcoms_sync::owner_v2::OpenedAuthorCopyRequest::recognizes(wire))
}

pub(in crate::store) fn author_copy_reply(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    (incoming, session): (&NativeChatMemberDependencyIncoming, &FounderHistoryProvider),
    (store, scope): (&ServerStore, SharedHistoryScope),
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<FounderDependencyReply, Refusal> {
    let waiting = incoming.cancellation_authority();
    let (peer, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
    let connection = incoming.observe_connection().ok_or(Refusal::Cancelled)?;
    let grant = session.approved(peer, &connection)?;
    let endpoint = access
        .author_copy_endpoint(verifier, &grant.remote)
        .map_err(|_| Refusal::Stale)?;
    let answer = selected_author_copy(
        store,
        scope,
        &endpoint,
        grant.as_ref(),
        wire,
        || waiting.authorized(),
        rng,
    )?;
    Ok(FounderDependencyReply {
        wire: bytes::Bytes::from(answer),
        observation: access.into_observation(),
        requester: None,
        approval: Some(grant),
        fee,
    })
}

/// Both roles read only the exact ordinary archive. An unmounted or foreign
/// record has the same response shape as a miss. No remote query repairs a WAL.
pub(in crate::store) fn selected_author_copy(
    store: &ServerStore,
    scope: SharedHistoryScope,
    endpoint: &catcoms_sync::owner_v2::AuthorCopyEndpoint<'_>,
    grant: &dyn workspace_files::FilePeer,
    wire: &[u8],
    current: impl Fn() -> bool,
    rng: &mut impl CryptoRngCore,
) -> Result<Vec<u8>, Refusal> {
    let query = endpoint.open_request(wire).map_err(|_| Refusal::Stale)?;
    if !current() || !grant.authorized() {
        return Err(Refusal::Cancelled);
    }
    workspace_files::reserve_author_copy(grant, SystemClock.monotonic_ms())?;
    let selected = if store
        .has_mounted_shared_history()
        .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?
    {
        store
            .read_selected_shared_history_record(scope, query.action())
            .map_err(|_| Refusal::Failed)?
    } else {
        None
    };
    if !current() || !grant.authorized() {
        return Err(Refusal::Cancelled);
    }
    let answer = endpoint
        .answer(
            &query,
            selected
                .as_ref()
                .map(|r| (r.admission, r.original.original_bytes())),
            rng,
        )
        .map_err(|_| Refusal::Stale)?;
    if !current() || !grant.authorized() {
        return Err(Refusal::Cancelled);
    }
    Ok(answer)
}

pub(in crate::store) fn prepare_outbox_inventory_reply(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    (incoming, session): (&NativeChatMemberDependencyIncoming, &FounderHistoryProvider),
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
    read: impl FnOnce(V2MemberHistoryCursor) -> Result<V2MemberHistoryPage, Refusal>,
) -> Result<FounderDependencyReply, Refusal> {
    let waiting = incoming.cancellation_authority();
    let (requester, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
    let connection = incoming.observe_connection().ok_or(Refusal::Cancelled)?;
    let grant = session.approved(requester, &connection)?;
    let request = access
        .open_member_history_request(verifier, &grant.remote, wire)
        .map_err(|_| Refusal::Stale)?;
    if !grant.authorized() || !waiting.authorized() {
        return Err(Refusal::Cancelled);
    }
    let page = read(request.cursor())?;
    let reply = access
        .seal_member_history_reply(verifier, &grant.remote, &request, &page, rng)
        .map_err(|_| Refusal::Stale)?;
    if !grant.authorized() || !waiting.authorized() {
        return Err(Refusal::Cancelled);
    }
    Ok(FounderDependencyReply {
        wire: bytes::Bytes::from(reply),
        observation: access.into_observation(),
        requester: None,
        approval: Some(grant),
        fee,
    })
}

/// Read one clean, selected page. The local authoring/publication activity
/// owns opening or settling the outbox; no remote page can do either.
pub(in crate::store) fn read_selected_outbox_inventory(
    store: &ServerStore,
    context: MemberOutboxContextId,
    (admission, channel): (OwnerFactId, u128),
    cursor: V2MemberHistoryCursor,
) -> Result<V2MemberHistoryPage, Refusal> {
    let mount = store
        .installed_member_outbox_mount()
        .map_err(|_| Refusal::Failed)?
        .ok_or(Refusal::Busy)?;
    let key = member_outbox_key(store).map_err(|_| Refusal::Unavailable)?;
    let page = mount
        .read_selected_history_page(
            store,
            context,
            &key,
            cursor.bounds(),
            V2_MEMBER_HISTORY_PAGE_SPAN,
        )
        .map_err(|error| Refusal::from(&error))?;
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
