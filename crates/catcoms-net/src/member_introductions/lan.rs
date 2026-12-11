//! Same-link bootstrap and recovery, including when every saved peer is offline
//! at launch. An MLS-scoped multicast probe is followed by two unicast return
//! challenges. The only dialable IP is the observed UDP source that answered
//! an unpredictable unicast challenge. No packet contains a dialable IP.
use super::*;
use catcoms_crypto::{seal, unseal, SealedBlob};
use catcoms_rt::{OsCryptoRng, RngCore};
use socket2::{Domain, Protocol as SocketProtocol, Socket, Type};
use std::net::UdpSocket as Datagram;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 86);
const PORT: u16 = 45986;
const MAX_INTERFACES: usize = 6;
const MAX_HANDSHAKES: usize = 12;
const MAX_READS: usize = 12;
const LIFETIME: u64 = 18_000;
const PROBE_INTERVAL: u64 = 12_000;
const REFRESH: u64 = 30_000;
type Nonce = [u8; 16];
const ID_LEN: usize = 38; // inline Ed25519 multihash, as on the native member card
const FIELDS: usize = 1 + 16 + 16 + ID_LEN + 2;
const AUTH: usize = FIELDS + CARD;
const PAYLOAD: usize = AUTH + 64;
struct Keys<'a> {
    group: &'a MemberDiscovery,
    signer: &'a identity::Keypair,
}
const WIRE: usize = PAYLOAD + 24 + 16;

fn private(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback()
}
fn nonce() -> Nonce {
    let mut n = [0; 16];
    OsCryptoRng.fill_bytes(&mut n);
    n
}
struct Packet {
    kind: u8,
    echo: Nonce,
    next: Nonce,
    peer: Id,
    port: u16,
}
impl Packet {
    fn bytes(&self, key: &Keys<'_>) -> Option<Vec<u8>> {
        let mut p = [0; PAYLOAD];
        p[0] = self.kind;
        p[1..17].copy_from_slice(&self.echo);
        p[17..33].copy_from_slice(&self.next);
        let id: [u8; ID_LEN] = self.peer.to_bytes().try_into().ok()?;
        p[33..33 + ID_LEN].copy_from_slice(&id);
        p[33 + ID_LEN..FIELDS].copy_from_slice(&self.port.to_be_bytes());
        p[FIELDS..AUTH].copy_from_slice(&key.group.card);
        let sig = key.signer.sign(&p[..AUTH]).ok()?;
        p[AUTH..].copy_from_slice(&sig);
        let blob = seal(&key.group.lan_key, &p, &mut OsCryptoRng).ok()?;
        let mut v = blob.nonce.to_vec();
        v.extend(blob.ciphertext);
        Some(v)
    }
    fn open(key: &Keys<'_>, wire: &[u8]) -> Option<Self> {
        if wire.len() != WIRE {
            return None;
        }
        let p = unseal(
            &key.group.lan_key,
            &SealedBlob {
                nonce: wire[..24].try_into().ok()?,
                ciphertext: wire[24..].to_vec(),
            },
        )
        .ok()?;
        let peer = Id::from_bytes(&p[33..33 + ID_LEN]).ok()?;
        let port = u16::from_be_bytes(p[33 + ID_LEN..FIELDS].try_into().ok()?);
        let public = identity::PublicKey::try_decode_protobuf(peer.as_ref().digest()).ok()?;
        if public.to_peer_id() != peer
            || !public.verify(&p[..AUTH], &p[AUTH..])
            || key.group.listener(&p[FIELDS..AUTH], peer) != Some(port)
        {
            return None;
        }
        if port < 1024 || p[0] > 3 {
            return None;
        }
        Some(Self {
            kind: p[0],
            echo: p[1..17].try_into().ok()?,
            next: p[17..33].try_into().ok()?,
            peer,
            port,
        })
    }
}

struct Interface {
    prefix: u8,
    tcp: SocketAddrV4,
    udp: Datagram,
    probe: Option<(Nonce, u64)>,
}
struct Wait {
    remote: SocketAddrV4,
    local: SocketAddrV4,
    peer: Id,
    tcp: u16,
    expected_kind: u8,
    nonce: Nonce,
    end: u64,
}
#[derive(Default)]
pub(super) struct Directory {
    listen: Option<Datagram>,
    ports: Vec<Interface>,
    pending: Vec<Wait>,
    next_refresh: u64,
    next_probe: u64,
    cursor: usize,
}

fn multicast_listener() -> io::Result<Datagram> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    s.set_reuse_address(true)?;
    s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT).into())?;
    s.set_nonblocking(true)?;
    Ok(s.into())
}
fn bound_interface(addr: SocketAddrV4, prefix: u8, listener: &Datagram) -> io::Result<Interface> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    s.bind(&SocketAddrV4::new(*addr.ip(), 0).into())?;
    s.set_multicast_if_v4(addr.ip())?;
    s.set_multicast_ttl_v4(1)?;
    s.set_multicast_loop_v4(true)?;
    s.set_nonblocking(true)?;
    listener.join_multicast_v4(&GROUP, addr.ip())?;
    Ok(Interface {
        prefix,
        tcp: addr,
        udp: s.into(),
        probe: None,
    })
}
impl Directory {
    fn refresh(&mut self, listeners: &HashSet<Multiaddr>, now: u64) {
        let previous = self.ports.len();
        let mut addrs: Vec<_> = listeners
            .iter()
            .filter_map(socket)
            .filter_map(|s| match s {
                SocketAddr::V4(s) if private(*s.ip()) && s.port() >= 1024 => Some(s),
                _ => None,
            })
            .collect();
        addrs.sort();
        addrs.dedup_by_key(|s| *s.ip());
        addrs.truncate(MAX_INTERFACES);
        let networks = getifs::interface_ipv4_addrs().unwrap_or_default();
        let prefix = |ip: Ipv4Addr| -> Option<u8> {
            if ip.is_loopback() {
                return Some(32);
            }
            networks
                .iter()
                .filter(|n| n.addr() == ip && n.prefix_len() > 0)
                .map(|n| n.prefix_len())
                .max()
        };
        if let Some(rx) = &self.listen {
            self.ports.retain(|p| {
                if addrs.contains(&p.tcp) && prefix(*p.tcp.ip()) == Some(p.prefix) {
                    true
                } else {
                    let _ = rx.leave_multicast_v4(&GROUP, p.tcp.ip());
                    false
                }
            });
        }
        self.next_refresh = now.saturating_add(REFRESH);
        if addrs.is_empty() {
            self.listen = None;
            self.pending.clear();
            return;
        }
        if self.listen.is_none() {
            self.listen = multicast_listener().ok()
        }
        let Some(rx) = &self.listen else { return };
        for addr in addrs {
            if !self.ports.iter().any(|p| p.tcp == addr) {
                let Some(bits) = prefix(*addr.ip()) else {
                    continue;
                };
                if let Ok(port) = bound_interface(addr, bits, rx) {
                    self.ports.push(port)
                }
            }
        }
        if previous != self.ports.len() {
            tracing::debug!(
                interfaces = self.ports.len(),
                "local member discovery listeners updated"
            );
        }
    }
    pub(super) fn turn(
        &mut self,
        listeners: &HashSet<Multiaddr>,
        group: &MemberDiscovery,
        signer: &identity::Keypair,
        connected: impl Fn(Id) -> bool,
        now: u64,
    ) -> Option<(Id, Multiaddr)> {
        let own = signer.public().to_peer_id();
        let key = &Keys { group, signer };
        if now >= self.next_refresh {
            self.refresh(listeners, now)
        }
        self.pending.retain(|w| now < w.end);
        let mut buf = [0; WIRE + 1];
        let rx = self.listen.as_ref()?;
        if now >= self.next_probe {
            for p in &mut self.ports {
                if !listening(listeners, p.tcp) {
                    continue;
                }
                let n = nonce();
                let probe = Packet {
                    kind: 0,
                    echo: [0; 16],
                    next: n,
                    peer: own,
                    port: p.tcp.port(),
                };
                if let Some(wire) = probe.bytes(key) {
                    let multicast = p.udp.send_to(&wire, SocketAddrV4::new(GROUP, PORT)).is_ok();
                    // A host can allow loopback unicast while its multicast
                    // interface is disabled. Reach its own discovery service
                    // on the fixed port; the same two challenges still apply.
                    let loopback = p.tcp.ip().is_loopback()
                        && p.udp
                            .send_to(&wire, SocketAddrV4::new(*p.tcp.ip(), PORT))
                            .is_ok();
                    if multicast || loopback {
                        p.probe = Some((n, now.saturating_add(LIFETIME)))
                    }
                }
            }
            self.next_probe =
                now.saturating_add(PROBE_INTERVAL + u64::from(OsCryptoRng.next_u32() % 3000));
        }

        // Consume a small fixed budget per turn even on a noisy LAN. Responses
        // are the same size as requests; only authenticated requests can elicit one.
        for _ in 0..MAX_READS {
            let Ok((n, SocketAddr::V4(src))) = rx.recv_from(&mut buf) else {
                break;
            };
            let Some(msg) = Packet::open(key, &buf[..n]) else {
                continue;
            };
            if msg.kind != 0
                || (msg.peer == own || connected(msg.peer))
                || self.pending.len() >= MAX_HANDSHAKES
                || self
                    .pending
                    .iter()
                    .any(|w| w.remote == src && w.peer == msg.peer && w.expected_kind == 2)
            {
                continue;
            }
            let Some(p) = local_port(&self.ports, src, listeners) else {
                continue;
            };
            let challenge = nonce();
            if send(
                p,
                src,
                key,
                Packet {
                    kind: 1,
                    echo: msg.next,
                    next: challenge,
                    peer: own,
                    port: p.tcp.port(),
                },
            ) {
                self.pending.push(Wait {
                    remote: src,
                    local: p.tcp,
                    peer: msg.peer,
                    tcp: msg.port,
                    expected_kind: 2,
                    nonce: challenge,
                    end: now.saturating_add(LIFETIME),
                });
            }
        }
        let count = self.ports.len();
        for i in 0..count {
            let p = &self.ports[(self.cursor + i) % count];
            if !listening(listeners, p.tcp) {
                continue;
            }
            for _ in 0..MAX_READS {
                let Ok((n, SocketAddr::V4(src))) = p.udp.recv_from(&mut buf) else {
                    break;
                };
                if !on_link(*p.tcp.ip(), p.prefix, *src.ip()) {
                    continue;
                }
                let Some(msg) = Packet::open(key, &buf[..n]) else {
                    continue;
                };
                if msg.peer == own || connected(msg.peer) {
                    continue;
                }
                if msg.kind == 1 {
                    if !p
                        .probe
                        .is_some_and(|(echo, end)| msg.echo == echo && end > now)
                        || self.pending.len() >= MAX_HANDSHAKES
                        || self
                            .pending
                            .iter()
                            .any(|w| w.remote == src && w.expected_kind == 3)
                    {
                        continue;
                    }
                    let challenge = nonce();
                    if send(
                        p,
                        src,
                        key,
                        Packet {
                            kind: 2,
                            echo: msg.next,
                            next: challenge,
                            peer: own,
                            port: p.tcp.port(),
                        },
                    ) {
                        self.pending.push(Wait {
                            remote: src,
                            local: p.tcp,
                            peer: msg.peer,
                            tcp: msg.port,
                            expected_kind: 3,
                            nonce: challenge,
                            end: now.saturating_add(LIFETIME),
                        });
                    }
                    continue;
                }
                let Some(index) = self.pending.iter().position(|w| {
                    w.local == p.tcp
                        && w.remote == src
                        && w.peer == msg.peer
                        && w.tcp == msg.port
                        && w.expected_kind == msg.kind
                        && w.nonce == msg.echo
                }) else {
                    continue;
                };
                self.pending.swap_remove(index);
                if msg.kind == 2 {
                    send(
                        p,
                        src,
                        key,
                        Packet {
                            kind: 3,
                            echo: msg.next,
                            next: [0; 16],
                            peer: own,
                            port: p.tcp.port(),
                        },
                    );
                }
                self.cursor = (self.cursor + i + 1) % count;
                let mut addr = Multiaddr::from(IpAddr::V4(*src.ip()));
                addr.push(Protocol::Tcp(msg.port));
                addr.push(Protocol::P2p(msg.peer));
                return Some((msg.peer, addr));
            }
        }
        None
    }
}
fn listening(listeners: &HashSet<Multiaddr>, tcp: SocketAddrV4) -> bool {
    listeners
        .iter()
        .any(|addr| socket(addr) == Some(SocketAddr::V4(tcp)))
}
fn local_port<'a>(
    ports: &'a [Interface],
    src: SocketAddrV4,
    listeners: &HashSet<Multiaddr>,
) -> Option<&'a Interface> {
    if !private(*src.ip()) {
        return None;
    }
    // An ambiguous multihomed private network cannot authorize a route. The
    // return challenge must land on the socket bound to this exact interface.
    let mut matches = ports
        .iter()
        .filter(|p| on_link(*p.tcp.ip(), p.prefix, *src.ip()) && listening(listeners, p.tcp));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}
fn on_link(local: Ipv4Addr, prefix: u8, remote: Ipv4Addr) -> bool {
    if !private(remote) || prefix == 0 || prefix > 32 || local.is_loopback() != remote.is_loopback()
    {
        return false;
    }
    (u32::from(local) ^ u32::from(remote)).leading_zeros() >= u32::from(prefix)
}

fn send(port: &Interface, dst: SocketAddrV4, key: &Keys<'_>, msg: Packet) -> bool {
    msg.bytes(key)
        .is_some_and(|wire| port.udp.send_to(&wire, dst).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routed_private_and_ambiguous_remote_networks_do_not_become_on_link() {
        let local = Ipv4Addr::new(192, 168, 42, 10);
        assert!(on_link(local, 24, Ipv4Addr::new(192, 168, 42, 23)));
        assert!(!on_link(local, 24, Ipv4Addr::new(192, 168, 43, 23)));
        assert!(!on_link(local, 24, Ipv4Addr::new(10, 1, 2, 3)));
        assert!(!on_link(local, 0, Ipv4Addr::new(10, 1, 2, 3)));
        assert!(!on_link(local, 24, Ipv4Addr::LOCALHOST));
        assert!(!on_link(
            Ipv4Addr::LOCALHOST,
            32,
            Ipv4Addr::new(127, 0, 0, 2)
        ));
    }
    #[tokio::test]
    async fn two_independent_loopback_listeners_prove_their_own_tcp_ports() {
        let a = keypair_from_seed([71; 32]).unwrap();
        let b = keypair_from_seed([72; 32]).unwrap();
        let aid = a.public().to_peer_id();
        let bid = b.public().to_peer_id();
        let make = |raw: &[u8]| {
            MemberDiscovery::new(
                Default::default(),
                zeroize::Zeroizing::new([51; 32]),
                raw,
                Arc::new(move |card, id| {
                    if card == b"A" && id == to_peer(&aid) {
                        Some(44101)
                    } else if card == b"B" && id == to_peer(&bid) {
                        Some(44102)
                    } else {
                        None
                    }
                }),
            )
            .unwrap()
        };
        let config_a = make(b"A");
        let config_b = make(b"B");
        let addr_a = "/ip4/127.0.0.1/tcp/44101".parse().unwrap();
        let addr_b = "/ip4/127.0.0.1/tcp/44102".parse().unwrap();
        let a_listens = HashSet::from([addr_a]);
        let b_listens = HashSet::from([addr_b]);
        let mut x = Directory::default();
        let mut y = Directory::default();
        let mut a_found = false;
        let mut b_found = false;
        for tick in 0..80 {
            if let Some((id, addr)) = x.turn(&a_listens, &config_a, &a, |_| false, 1000 * tick) {
                assert_eq!((id, socket(&addr).unwrap().port()), (bid, 44102));
                a_found = true;
            }
            if let Some((id, addr)) = y.turn(&b_listens, &config_b, &b, |_| false, 1000 * tick) {
                assert_eq!((id, socket(&addr).unwrap().port()), (aid, 44101));
                b_found = true;
            }
            if a_found && b_found {
                return;
            }
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
        panic!(
            "loopback LAN discovery: interfaces {}/{}, pending {}/{}, found {}/{}",
            x.ports.len(),
            y.ports.len(),
            x.pending.len(),
            y.pending.len(),
            a_found,
            b_found
        );
    }

    #[test]
    fn a_member_cannot_replay_another_card_to_answer_a_fresh_lan_challenge() {
        let a = keypair_from_seed([53; 32]).unwrap();
        let b = keypair_from_seed([54; 32]).unwrap();
        let owner = a.public().to_peer_id();
        let group = MemberDiscovery::new(
            Default::default(),
            zeroize::Zeroizing::new([7; 32]),
            b"signed A",
            Arc::new(move |card, id| {
                (card == b"signed A" && id == to_peer(&owner)).then_some(41230)
            }),
        )
        .unwrap();
        let keys = Keys {
            group: &group,
            signer: &a,
        };
        let pkt = Packet {
            kind: 2,
            echo: [1; 16],
            next: [2; 16],
            peer: owner,
            port: 41230,
        };
        let wire = pkt.bytes(&keys).unwrap();
        assert!(Packet::open(&keys, &wire).is_some());
        let wrong = Keys {
            group: &group,
            signer: &b,
        };
        assert!(Packet::open(&keys, &pkt.bytes(&wrong).unwrap()).is_none());
        let mismatched = Packet { port: 41231, ..pkt };
        assert!(Packet::open(&keys, &mismatched.bytes(&keys).unwrap()).is_none());
    }
}
