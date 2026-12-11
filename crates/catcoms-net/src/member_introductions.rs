//! One-hop address exchange over existing Noise streams. A current group member
//! may tell another member how to reach a third. This creates transport
//! candidates only. The new connection must pass ordinary bilateral Discovery
//! before it can serve files, messages or workspace documents.
use super::*;
use libp2p::identity;
use std::collections::BTreeMap;

mod lan;
mod reconnect;
/// Opt-in from a live, multi-member MLS subscription. The LAN key is distinct
/// from its visible gossip topic and never crosses renderer or logging APIs.
#[derive(Clone)]
pub struct MemberDiscovery {
    pub(super) scheduler: catcoms_discovery::EndpointDialScheduler,
    lan_key: zeroize::Zeroizing<[u8; 32]>,
    scope: Scope,
    card: [u8; CARD],
    verify: MemberCardVerifier,
    #[cfg(test)]
    simulated_public: Option<Arc<BTreeMap<Id, SocketAddr>>>,
    recovery: Arc<std::sync::Mutex<reconnect::Cache>>,
}
pub type MemberCardVerifier = Arc<dyn Fn(&[u8], PeerId) -> Option<u16> + Send + Sync>;
const CARD: usize = 256;
catcoms_rt::redacted_debug! {MemberDiscovery;}
impl MemberDiscovery {
    pub fn new(
        scheduler: catcoms_discovery::EndpointDialScheduler,
        lan_key: zeroize::Zeroizing<Scope>,
        raw: &[u8],
        verify: MemberCardVerifier,
    ) -> Option<Self> {
        let mut card = [0; CARD];
        card[0] = raw.len().try_into().ok()?;
        card[1..1 + raw.len()].copy_from_slice(raw);
        let scope = blake3::derive_key("mewtual/member-introductions/public-binding/v1", &*lan_key);
        Some(Self {
            scheduler,
            lan_key,
            card,
            scope,
            verify,
            #[cfg(test)]
            simulated_public: None,
            recovery: Default::default(),
        })
    }
    fn public_route(&self, subject: Id, socket: SocketAddr) -> bool {
        // The real-socket test models exactly three public addresses on its
        // own loopback listeners. The production build has no override.
        #[cfg(test)]
        if let Some(lab) = &self.simulated_public {
            return lab.get(&subject) == Some(&socket);
        }
        let _ = subject;
        public(socket.ip())
    }
    fn listener(&self, card: &[u8], peer: Id) -> Option<u16> {
        let count = usize::from(*card.first()?);
        if card.len() != CARD || card[1 + count..].iter().any(|b| *b != 0) {
            return None;
        }
        (self.verify)(&card[1..1 + count], to_peer(&peer))
    }
}
type Id = libp2p::PeerId;
type Scope = [u8; 32];
const PROTOCOL: &str = "/mewtual/member-introductions/1";
const DOMAIN: &str = "mewtual/member-introductions/signed-tcp-offer/v1";
pub(super) const TURN: Duration = Duration::from_secs(2);
// Unseen referrals must be recent. The owner also consents to one day of
// reconnects by people who independently completed Noise on that exact socket.
const LIFE_MS: u64 = 24 * 60 * 60 * 1000;
const FRESH_MS: u64 = 180_000;
const MAX_OFFERS: usize = 64;
// ed25519 public key, address family, 16 address bytes, port, expiry, signature.
const SIGNED: usize = 59 + CARD;
const OFFER: usize = SIGNED + 64;
const QUERY: usize = 32 + 32; // group binding and pagination cursor

/// A distinct negotiated protocol keeps older peers' ordinary sync inboxes
/// untouched. Every length is checked before allocating the body.
#[derive(Clone, Default, Debug)]
pub struct Codec;
impl request_response::Codec for Codec {
    type Protocol = StreamProtocol;
    type Request = Vec<u8>;
    type Response = Vec<u8>;
    async fn read_request<T: AsyncRead + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
    ) -> io::Result<Vec<u8>> {
        read_frame(io, QUERY + OFFER).await
    }
    async fn read_response<T: AsyncRead + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
    ) -> io::Result<Vec<u8>> {
        read_frame(io, OFFER).await
    }
    async fn write_request<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
        data: Vec<u8>,
    ) -> io::Result<()> {
        write_frame(io, &data, QUERY + OFFER).await
    }
    async fn write_response<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
        data: Vec<u8>,
    ) -> io::Result<()> {
        write_frame(io, &data, OFFER).await
    }
}

pub(super) fn behaviour() -> request_response::Behaviour<Codec> {
    request_response::Behaviour::with_codec(
        Codec,
        [(
            StreamProtocol::new(PROTOCOL),
            request_response::ProtocolSupport::Full,
        )],
        request_response::Config::default()
            .with_request_timeout(Duration::from_secs(5))
            .with_max_concurrent_streams(8),
    )
}

/// Take only one literal TCP socket. Never resolve names, follow circuits or
/// use the source port of an inbound connection as a listening port.
fn socket(addr: &Multiaddr) -> Option<SocketAddr> {
    let mut parts = addr.iter();
    let ip = match parts.next()? {
        Protocol::Ip4(ip) => IpAddr::V4(ip),
        Protocol::Ip6(ip) => IpAddr::V6(ip),
        _ => return None,
    };
    let Protocol::Tcp(port) = parts.next()? else {
        return None;
    };
    if port == 0 {
        return None;
    }
    match (parts.next(), parts.next()) {
        (None | Some(Protocol::P2p(_)), None) => Some(SocketAddr::new(ip, port)),
        _ => None,
    }
}
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ipv4_is_globally_routable(&ip),
        IpAddr::V6(ip) => ipv6_is_globally_routable(&ip),
    }
}

#[derive(Clone)]
struct Offer {
    owner: Id,
    socket: SocketAddr,
    until: u64,
    wire: [u8; OFFER],
}
impl Offer {
    fn digest(scope: &Scope, payload: &[u8]) -> blake3::Hash {
        let mut h = blake3::Hasher::new_derive_key(DOMAIN);
        h.update(scope);
        h.update(payload);
        h.finalize()
    }
    fn issue(
        key: &identity::Keypair,
        scope: &Scope,
        address: SocketAddr,
        card: &[u8; CARD],
        now: u64,
    ) -> Option<Self> {
        let pk = key.public();
        let mut wire = [0u8; OFFER];
        wire[..32].copy_from_slice(&pk.clone().try_into_ed25519().ok()?.to_bytes());
        match address.ip() {
            IpAddr::V4(ip) => {
                wire[32] = 4;
                wire[33..37].copy_from_slice(&ip.octets());
            }
            IpAddr::V6(ip) => {
                wire[32] = 6;
                wire[33..49].copy_from_slice(&ip.octets());
            }
        }
        wire[49..51].copy_from_slice(&address.port().to_be_bytes());
        let until = now.checked_add(LIFE_MS)?;
        wire[51..59].copy_from_slice(&until.to_be_bytes());
        wire[59..SIGNED].copy_from_slice(card);
        let signature = key
            .sign(Self::digest(scope, &wire[..SIGNED]).as_bytes())
            .ok()?;
        wire[SIGNED..].copy_from_slice(&signature);
        Some(Self {
            owner: pk.to_peer_id(),
            socket: address,
            until,
            wire,
        })
    }
    fn verify(discovery: &MemberDiscovery, input: &[u8], now: u64) -> Option<Self> {
        let offer = Self::verify_saved(discovery, input, now)?;
        (now < offer.referral_end()).then_some(offer)
    }
    fn referral_end(&self) -> u64 {
        self.until.saturating_sub(LIFE_MS - FRESH_MS)
    }
    fn verify_saved(discovery: &MemberDiscovery, input: &[u8], now: u64) -> Option<Self> {
        let wire: [u8; OFFER] = input.try_into().ok()?;
        let until = u64::from_be_bytes(wire[51..59].try_into().ok()?);
        if until <= now || until > now.saturating_add(LIFE_MS + 15_000) {
            return None;
        }
        let port = u16::from_be_bytes(wire[49..51].try_into().ok()?);
        let ip = match wire[32] {
            4 if wire[37..49] == [0; 12] => {
                IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(&wire[33..37]).ok()?))
            }
            6 => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(&wire[33..49]).ok()?)),
            _ => return None,
        };
        if port == 0 {
            return None;
        }
        let key = identity::ed25519::PublicKey::try_from_bytes(&wire[..32]).ok()?;
        if !key.verify(
            Self::digest(&discovery.scope, &wire[..SIGNED]).as_bytes(),
            &wire[SIGNED..],
        ) {
            return None;
        }
        let owner = identity::PublicKey::from(key).to_peer_id();
        discovery.listener(&wire[59..SIGNED], owner)?;
        Some(Self {
            owner,
            socket: SocketAddr::new(ip, port),
            until,
            wire,
        })
    }
    fn address(&self) -> Multiaddr {
        let mut a = Multiaddr::from(self.socket.ip());
        a.push(Protocol::Tcp(self.socket.port()));
        a.push(Protocol::P2p(self.owner));
        a
    }
}

/// Socket observations are per physical connection, including on peers with
/// several simultaneous paths. All group-derived entries retire on unmount.
pub(super) struct Directory {
    key: identity::Keypair,
    links: BTreeMap<(Id, ConnectionId), IpAddr>,
    offers: BTreeMap<Id, Offer>,
    received: BTreeMap<Id, u64>,
    next_query: BTreeMap<Id, u64>,
    cursors: BTreeMap<Id, [u8; 32]>,
    previous: Option<Id>,
    outstanding: Option<(OutboundRequestId, Id, Scope)>,
    rotation: BTreeMap<Id, usize>,
    lan: lan::Directory,
}
impl Directory {
    pub(super) fn new(key: identity::Keypair) -> Self {
        Self {
            key,
            links: Default::default(),
            offers: Default::default(),
            received: Default::default(),
            next_query: Default::default(),
            cursors: Default::default(),
            previous: None,
            outstanding: None,
            rotation: Default::default(),
            lan: Default::default(),
        }
    }
    pub(super) fn retire(&mut self) {
        self.lan = Default::default();
        self.rotation.clear();
        self.offers.clear();
        self.received.clear();
        self.next_query.clear();
        self.cursors.clear();
        self.outstanding = None;
        self.previous = None;
    }
    pub(super) fn connected(&mut self, peer: Id, id: ConnectionId, point: &ConnectedPoint) {
        if !point.is_relayed() {
            if let Some(s) = socket(point.get_remote_address()) {
                self.links.insert((peer, id), s.ip());
            }
        }
    }
    pub(super) fn closed(&mut self, peer: Id, id: ConnectionId) {
        self.links.remove(&(peer, id));
        if !self.links.keys().any(|(p, _)| *p == peer) {
            self.rotation.remove(&peer);
            self.offers.remove(&peer);
            self.received.remove(&peer);
            self.next_query.remove(&peer);
            self.cursors.remove(&peer);
        }
    }
}

impl Actor {
    pub(super) fn introduction_registration(&self) -> Option<&native_chat_members::Registration> {
        let r = self.native_member_gossip[native_chat_members::GossipLane::Workspace.index()]
            .as_ref()?;
        r.introduction_scheduler()?;
        Some(r)
    }
    fn introduction_contact(&self, peer: Id) -> bool {
        let id = to_peer(&peer);
        self.introduction_registration().is_some_and(|r| {
            connection_leases::current(&self.connection_leases.table, id)
                .is_some_and(|live| r.introduction_contact(id, &live))
        })
    }

    pub(super) fn introduction_turn(&mut self) {
        let Some(r) = self.introduction_registration() else {
            return;
        };
        let Some(discovery) = r.discovery().cloned() else {
            return;
        };
        let group = discovery.scope;
        let d = self
            .introductions
            .as_mut()
            .expect("native introduction tick");
        #[cfg(test)]
        let use_lan = discovery.simulated_public.is_none();
        #[cfg(not(test))]
        let use_lan = true;
        let candidate = if use_lan {
            d.lan.turn(
                &self.active_listeners,
                &discovery,
                &d.key,
                |p| self.swarm.is_connected(&p),
                SystemClock.monotonic_ms(),
            )
        } else {
            None
        };
        if let Some((target, address)) = candidate {
            self.dial_introduction(target, address, &group, None, None);
        }
        if let Some(offer) = discovery.next_reconnect(
            |id| self.swarm.is_connected(&id),
            SystemClock.now_ms(),
            SystemClock.monotonic_ms(),
        ) {
            self.dial_introduction(
                offer.owner,
                offer.address(),
                &group,
                None,
                Some(offer.until),
            );
        }
        let d = self
            .introductions
            .as_ref()
            .expect("native introduction tick");
        if d.outstanding.is_some() {
            return;
        }
        let now = SystemClock.monotonic_ms();
        let mut peers = d
            .links
            .keys()
            .map(|(p, _)| *p)
            .filter(|p| {
                d.next_query.get(p).copied().unwrap_or(0) <= now && self.introduction_contact(*p)
            })
            .collect::<Vec<_>>();
        peers.sort_unstable();
        peers.dedup();
        let Some(peer) = peers
            .iter()
            .find(|p| d.previous.is_none_or(|last| **p > last))
            .or(peers.first())
            .copied()
        else {
            return;
        };
        let mut addresses = self
            .active_port_mappings
            .values()
            .chain(self.active_listeners.iter())
            .filter_map(socket)
            .filter(|s| discovery.public_route(*self.swarm.local_peer_id(), *s))
            .collect::<Vec<_>>();
        addresses.sort_unstable();
        addresses.dedup();
        let d = self.introductions.as_mut().unwrap();
        let mut request = group.to_vec();
        request.extend(d.cursors.get(&peer).unwrap_or(&[0; 32]));
        let rotation = d.rotation.entry(peer).or_default();
        if let Some(address) = addresses.get(*rotation % addresses.len().max(1)) {
            if let Some(offer) = Offer::issue(
                &d.key,
                &group,
                *address,
                &discovery.card,
                SystemClock.now_ms(),
            ) {
                request.extend(offer.wire);
            }
        }
        *rotation = rotation.wrapping_add(1);
        let rr = self
            .swarm
            .behaviour_mut()
            .member_introductions
            .as_mut()
            .expect("native introduction protocol");
        let id = rr.send_request(&peer, request);
        d.outstanding = Some((id, peer, group));
        d.previous = Some(peer);
        d.next_query.insert(peer, now.saturating_add(8_000));
    }

    pub(super) fn introduction_event(&mut self, event: request_response::Event<Vec<u8>, Vec<u8>>) {
        use request_response::{Event, Message};
        match event {
            Event::Message {
                peer,
                connection_id,
                message:
                    Message::Request {
                        request, channel, ..
                    },
            } => {
                if let Some(data) = self.introduction_query(peer, connection_id, &request) {
                    if let Some(rr) = self.swarm.behaviour_mut().member_introductions.as_mut() {
                        let _ = rr.send_response(channel, data);
                    }
                }
            }
            Event::Message {
                peer,
                connection_id,
                message:
                    Message::Response {
                        request_id,
                        response,
                    },
            } => {
                let Some(d) = &mut self.introductions else {
                    return;
                };
                let Some((id, issuer, group)) = d.outstanding else {
                    return;
                };
                if id != request_id || peer != issuer {
                    return;
                }
                d.outstanding = None;
                if !d.links.contains_key(&(peer, connection_id)) || !self.introduction_contact(peer)
                {
                    return;
                }
                if response.is_empty() {
                    self.introductions.as_mut().unwrap().cursors.remove(&peer);
                    return;
                }
                let Some(discovery) = self
                    .introduction_registration()
                    .and_then(|r| r.discovery())
                    .filter(|d| d.scope == group)
                else {
                    return;
                };
                let Some(offer) = Offer::verify(discovery, &response, SystemClock.now_ms()) else {
                    return;
                };
                if !discovery.public_route(offer.owner, offer.socket)
                    || offer.owner == peer
                    || offer.owner == *self.swarm.local_peer_id()
                {
                    return;
                }
                self.introductions
                    .as_mut()
                    .unwrap()
                    .cursors
                    .insert(peer, *to_peer(&offer.owner).as_bytes());
                self.dial_introduction(
                    offer.owner,
                    offer.address(),
                    &group,
                    Some(peer),
                    Some(offer.referral_end()),
                );
            }
            Event::OutboundFailure {
                request_id, peer, ..
            } => {
                if let Some(d) = &mut self.introductions {
                    if d.outstanding
                        .is_some_and(|(id, original, _)| id == request_id && original == peer)
                    {
                        d.outstanding = None;
                        if d.links.keys().any(|(p, _)| *p == peer) {
                            d.next_query
                                .insert(peer, SystemClock.monotonic_ms().saturating_add(60_000));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn dial_introduction(
        &mut self,
        target: Id,
        addr: Multiaddr,
        group: &Scope,
        issuer: Option<Id>,
        expiry: Option<u64>,
    ) {
        if target == *self.swarm.local_peer_id() || self.swarm.is_connected(&target) {
            return;
        }
        let Some(r) = self.introduction_registration() else {
            return;
        };
        if r.discovery().is_none_or(|current| current.scope != *group) {
            return;
        }
        let Some(parsed) = catcoms_discovery::parse_peer_dial_route(
            &addr.to_string(),
            to_peer(&target).as_bytes(),
        ) else {
            return;
        };
        let Some(permit) = r
            .introduction_scheduler()
            .and_then(|s| s.reserve_permits(group, &[parsed.endpoint]).pop())
        else {
            return;
        };
        let introducing = if let Some(id) = issuer {
            let Some(lease) =
                connection_leases::current(&self.connection_leases.table, to_peer(&id))
            else {
                return;
            };
            let Some(grant) = r.introduction_grant(to_peer(&id), &lease) else {
                return;
            };
            Some((lease, grant))
        } else {
            None
        };
        let permit = ScopedDial {
            permit,
            scope: r.original.clone(),
            expiry,
            introducing,
        };
        let result = self.dial_gated(addr, Some(Box::new(permit)));
        tracing::debug!(?result, "automatic member connection attempt");
        #[cfg(feature = "native-chat-test-hooks")]
        if std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some() {
            eprintln!("automatic member dial {target:?} result={result:?}");
        }
        self.flush_dials();
    }

    fn introduction_query(
        &mut self,
        peer: Id,
        conn: ConnectionId,
        request: &[u8],
    ) -> Option<Vec<u8>> {
        if ![QUERY, QUERY + OFFER].contains(&request.len()) || !self.introduction_contact(peer) {
            return None;
        }
        let group = self.introduction_registration()?.discovery()?.scope;
        if request[..32] != group {
            return None;
        }
        let discovery = self.introduction_registration()?.discovery()?.clone();
        let cursor: [u8; 32] = request[32..QUERY].try_into().ok()?;
        let now = SystemClock.monotonic_ms();
        let wall = SystemClock.now_ms();
        let d = self.introductions.as_mut()?;
        let observed = *d.links.get(&(peer, conn))?;
        if d.received
            .get(&peer)
            .is_some_and(|last| now < last.saturating_add(1500))
        {
            return None;
        }
        d.received.insert(peer, now);
        d.offers.retain(|_, offer| offer.referral_end() > wall);
        if let Some(offer) = Offer::verify(&discovery, &request[QUERY..], wall) {
            // Bind the signed listener or router mapping to the IP actually
            // seen on this very Noise stream. A source port is never evidence.
            if offer.owner == peer
                && discovery.public_route(offer.owner, offer.socket)
                && offer.socket.ip() == observed
                && (d.offers.contains_key(&peer) || d.offers.len() < MAX_OFFERS)
            {
                if self.authenticated_routes.values().any(|route| {
                    route.peer == to_peer(&offer.owner)
                        && route.address == offer.address().to_string()
                }) {
                    discovery.remember(&offer, wall);
                }
                d.offers.insert(peer, offer);
            }
        }
        let d = self.introductions.as_ref()?;
        let next = d
            .offers
            .values()
            .filter(|o| {
                o.owner != peer
                    && *to_peer(&o.owner).as_bytes() > cursor
                    && d.links
                        .iter()
                        .any(|((p, _), ip)| *p == o.owner && *ip == o.socket.ip())
                    && self.introduction_contact(o.owner)
            })
            .min_by_key(|o| *to_peer(&o.owner).as_bytes());
        Some(next.map(|o| o.wire.to_vec()).unwrap_or_default())
    }
}

/// A row can retire on another thread while the actor checks transport policy.
/// Recheck its original negative at the actual scheduler debit.
struct ScopedDial {
    permit: catcoms_discovery::EndpointDialPermit,
    scope: Arc<native_chat_members::Original>,
    expiry: Option<u64>,
    introducing: Option<(
        catcoms_rt::ConnectionLease,
        Option<Arc<dyn catcoms_rt::RequestAuthority>>,
    )>,
}
catcoms_rt::redacted_debug! {ScopedDial;}
impl catcoms_rt::DialPermit for ScopedDial {
    fn address(&self) -> &str {
        self.permit.address()
    }
    fn commit_if_current(self: Box<Self>) -> Option<String> {
        if self.introducing.as_ref().is_some_and(|(lease, grant)| {
            !lease.is_live() || grant.as_ref().is_some_and(|g| !g.authorized())
        }) || !self.scope.is_current_cached()
            || self.expiry.is_some_and(|e| SystemClock.now_ms() >= e)
        {
            return None;
        }
        self.permit.start()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discovery(key: &identity::Keypair, realm: u8) -> MemberDiscovery {
        let subject = to_peer(&key.public().to_peer_id());
        MemberDiscovery::new(
            Default::default(),
            zeroize::Zeroizing::new([realm; 32]),
            b"member A",
            Arc::new(move |card, who| (card == b"member A" && who == subject).then_some(41732)),
        )
        .unwrap()
    }

    #[test]
    fn public_offer_is_bound_to_current_member_noise_key_realm_socket_and_expiry() {
        let a = keypair_from_seed([21; 32]).unwrap();
        let b = keypair_from_seed([22; 32]).unwrap();
        let current = discovery(&a, 4);
        let endpoint = "8.8.8.8:47122".parse().unwrap();
        // A router can map a different external port from the signed local listener.
        let offer = Offer::issue(&a, &current.scope, endpoint, &current.card, 1000).unwrap();
        let valid = Offer::verify(&current, &offer.wire, 1000).unwrap();
        assert_eq!(valid.socket, endpoint);
        assert_eq!(valid.owner, a.public().to_peer_id());
        assert!(Offer::verify(&current, &offer.wire, offer.until).is_none());
        assert!(Offer::verify(&discovery(&a, 5), &offer.wire, 1000).is_none());
        assert!(Offer::verify(&discovery(&b, 4), &offer.wire, 1000).is_none());
        let forged = Offer::issue(&b, &current.scope, endpoint, &current.card, 1000).unwrap();
        assert!(Offer::verify(&current, &forged.wire, 1000).is_none());
        let mut changed = offer.wire;
        changed[50] ^= 1;
        assert!(Offer::verify(&current, &changed, 1000).is_none());
    }
    /// Only the public referral transport runs here. The independent desktop
    /// fixture exercises the real membership card and document admission.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_current_ordinary_neighbor_introduces_two_tcp_members_without_lan_discovery() {
        use catcoms_rt::MeshTransport;
        #[derive(Debug)]
        struct Live;
        #[async_trait::async_trait]
        impl catcoms_rt::RequestAuthority for Live {
            fn authorized(&self) -> bool {
                true
            }
            async fn revoked(&self) {
                std::future::pending::<()>().await
            }
        }
        let mut services = Vec::new();
        let mut lab = BTreeMap::new();
        for seed in [61, 62, 63] {
            let mut prep = NativeTcpPreparation::new((), Arc::new(()));
            let (mesh, id, _) = prep
                .build(
                    keypair_from_seed([seed; 32]).unwrap(),
                    &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                    &[],
                )
                .unwrap();
            let address = tokio::time::timeout(Duration::from_secs(8), mesh.next_listen_addr())
                .await
                .unwrap()
                .unwrap();
            lab.insert(id, socket(&address).unwrap());
            services.push((mesh, id, address));
        }
        let lab = Arc::new(lab);
        let mut sessions = Vec::new();
        for (mesh, id, _) in &services {
            let peers = lab.clone();
            let verify = Arc::new(move |raw: &[u8], who| {
                let identity = Id::from_bytes(raw).ok()?;
                (to_peer(&identity) == who).then(|| peers.get(&identity).map(|s| s.port()))?
            });
            let mut cfg = MemberDiscovery::new(
                Default::default(),
                zeroize::Zeroizing::new([84; 32]),
                &id.to_bytes(),
                verify,
            )
            .unwrap();
            cfg.simulated_public = Some(lab.clone());
            let slot = Arc::new(std::sync::OnceLock::new());
            assert!(slot.set(cfg).is_ok());
            let (live, scope) = watch::channel(false);
            let authorized = lab.clone();
            let contacts = Arc::new(move |p, _: &catcoms_rt::ConnectionLease| {
                authorized
                    .keys()
                    .any(|id| to_peer(id) == p)
                    .then(|| Arc::new(Live) as Arc<dyn catcoms_rt::RequestAuthority>)
            });
            let open = mesh
                .native_workspace_ingress()
                .unwrap()
                .open_member_mesh(
                    Topic::new(vec![48; 32]),
                    4096,
                    catcoms_rt::RequestCancellation::new(scope, None),
                    None,
                    contacts,
                    Some(slot),
                )
                .await
                .unwrap();
            sessions.push((live, open));
        }
        let mut anchor = services[0].2.clone();
        anchor.push(Protocol::P2p(services[0].1));
        services[1].0.dial(anchor.clone()).await.unwrap();
        services[2].0.dial(anchor).await.unwrap();
        let target = services[2].0.local_peer();
        tokio::time::timeout(
            Duration::from_secs(55),
            services[1].0.wait_for_peer_connected(target),
        )
        .await
        .expect("common ordinary member supplies a new signed public route")
        .unwrap();
        drop(services.remove(0));
        drop(sessions.remove(0));
        assert!(services[0]
            .0
            .capture_connection_dial()
            .connection_lease(target)
            .is_some_and(|l| l.is_live()));
    }

    #[test]
    fn never_refer_private_addresses_names_or_circuits_as_public_sockets() {
        for bad in [
            "127.0.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public(bad.parse().unwrap()), "{bad}");
        }
        for bad in [
            "/dns/example.test/tcp/443",
            "/ip4/1.1.1.1/udp/4001",
            "/ip4/1.1.1.1/tcp/0",
            "/ip4/1.1.1.1/tcp/4001/p2p-circuit",
        ] {
            assert!(socket(&bad.parse().unwrap()).is_none(), "{bad}");
        }
    }
}
