//! A named relay is an explicit founder setting. Keep both the configured
//! name and every resolved socket behind dial-only checks. Wrapping the
//! whole swarm in DNS would also enable names supplied by unrelated peers.
use super::*;
use libp2p::core::{
    muxing::StreamMuxerBox,
    transport::{Boxed, DialOpts, ListenerId, TransportError, TransportEvent},
};

type Stream = Boxed<(libp2p::PeerId, StreamMuxerBox)>;

/// A sealed creation request cannot change the optional relay on retry.
/// Omit bad input without logging its contents or changing the request.
/// Mixed named routes must never fall through to the raw TCP parser.
pub(super) fn parse_relay(input: &str) -> Option<Multiaddr> {
    if input.is_empty() {
        return None;
    }
    let relay = input
        .parse::<Multiaddr>()
        .ok()
        .filter(|addr| !crate::addr::addr_has_dns(addr) || named_tcp(addr));
    if relay.is_none() {
        tracing::warn!(
            "Invalid or unsupported configured relay omitted. Direct TCP remains available."
        );
    }
    relay
}

/// A single DNS host, fixed nonzero port and mandatory Noise identity.
/// WebSocket needs a bounded client-side frame reader before it can join
/// this path. DNSADDR, additional hosts and relay circuits are not names.
fn named_tcp(addr: &Multiaddr) -> bool {
    let mut parts = addr.iter();
    let Some(Protocol::Dns(host) | Protocol::Dns4(host) | Protocol::Dns6(host)) = parts.next()
    else {
        return false;
    };
    if host.len() > 253
        || !host.contains('.')
        || !host.bytes().any(|b| b.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || !matches!(parts.next(), Some(Protocol::Tcp(1..)))
    {
        return false;
    }
    matches!(parts.next(), Some(Protocol::P2p(_))) && parts.next().is_none()
}

enum Destination {
    Configured(Multiaddr),
    PublicSocket,
    #[cfg(test)]
    Probe(Arc<std::sync::Mutex<Vec<Multiaddr>>>),
}

impl Destination {
    /// Match the original before making the query absolute. Otherwise
    /// system search domains could receive a private relay name or add
    /// unintended destinations after a failed lookup.
    fn dial_address(&self, addr: &Multiaddr) -> Option<Multiaddr> {
        if !self.allows(addr) {
            return None;
        }
        match self {
            Self::PublicSocket => Some(addr.clone()),
            #[cfg(test)]
            Self::Probe(dials) => {
                // Record only addresses that passed the real socket filter.
                // No test answer is ever sent to a public network.
                dials.lock().unwrap().push(addr.clone());
                addr.replace(0, |_| Some(Protocol::Ip4(std::net::Ipv4Addr::LOCALHOST)))
            }
            Self::Configured(_) => addr.replace(0, |host| match host {
                Protocol::Dns(name) => Some(Protocol::Dns(format!("{name}.").into())),
                Protocol::Dns4(name) => Some(Protocol::Dns4(format!("{name}.").into())),
                Protocol::Dns6(name) => Some(Protocol::Dns6(format!("{name}.").into())),
                _ => None,
            }),
        }
    }

    fn allows(&self, addr: &Multiaddr) -> bool {
        match self {
            Self::Configured(original) => addr == original,
            #[cfg(test)]
            Self::Probe(_) => Self::PublicSocket.allows(addr),
            Self::PublicSocket => {
                let mut parts = addr.iter();
                // Use the stricter global-unicast IPv6 policy used for
                // pinholes, excluding mapped, transition and special ranges.
                let public = match parts.next() {
                    Some(Protocol::Ip4(ip)) => crate::addr::ipv4_is_globally_routable(&ip),
                    Some(Protocol::Ip6(ip)) => crate::addr::ipv6_is_pcp_pinhole_candidate(&ip),
                    _ => false,
                };
                public
                    && matches!(parts.next(), Some(Protocol::Tcp(1..)))
                    && matches!(parts.next(), Some(Protocol::P2p(_)))
                    && parts.next().is_none()
            }
        }
    }
}

struct DialOnly<T> {
    inner: T,
    destination: Destination,
}

impl<T: Transport + Unpin> Transport for DialOnly<T> {
    type Output = T::Output;
    type Error = T::Error;
    type Dial = T::Dial;
    type ListenerUpgrade = T::ListenerUpgrade;

    fn listen_on(
        &mut self,
        _: ListenerId,
        addr: Multiaddr,
    ) -> Result<(), TransportError<T::Error>> {
        Err(TransportError::MultiaddrNotSupported(addr))
    }

    fn remove_listener(&mut self, _: ListenerId) -> bool {
        false
    }

    fn dial(
        &mut self,
        addr: Multiaddr,
        opts: DialOpts,
    ) -> Result<T::Dial, TransportError<T::Error>> {
        let Some(checked) = self.destination.dial_address(&addr) else {
            return Err(TransportError::MultiaddrNotSupported(addr));
        };
        self.inner.dial(checked, opts)
    }

    fn poll(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<TransportEvent<T::ListenerUpgrade, T::Error>> {
        Pin::new(&mut self.get_mut().inner).poll(cx)
    }
}

pub(super) fn transport(
    key: &libp2p::identity::Keypair,
    relay: Option<&Multiaddr>,
) -> Result<Stream, crate::infra_transport::BuildError> {
    with_resolver(key, relay, libp2p::dns::tokio::Transport::system)
}

#[cfg(test)]
pub(super) fn test_transport(
    key: &libp2p::identity::Keypair,
    relay: Option<&Multiaddr>,
    resolver: Result<std::net::SocketAddr, std::io::ErrorKind>,
) -> Result<Stream, crate::infra_transport::BuildError> {
    with_resolver(key, relay, |tcp| {
        let addr = resolver?;
        assert!(addr.ip().is_loopback());
        let mut server = hickory_resolver::config::NameServerConfig::udp(addr.ip());
        server.connections[0].port = addr.port();
        let config = libp2p::dns::ResolverConfig::from_name_servers(vec![server]);
        let mut opts = libp2p::dns::ResolverOpts::default();
        opts.use_hosts_file = hickory_resolver::config::ResolveHosts::Never;
        Ok(libp2p::dns::tokio::Transport::custom(tcp, config, opts))
    })
}

type CheckedTcp = DialOnly<libp2p::tcp::tokio::Transport>;

fn with_resolver(
    key: &libp2p::identity::Keypair,
    relay: Option<&Multiaddr>,
    resolve: impl FnOnce(CheckedTcp) -> std::io::Result<libp2p::dns::tokio::Transport<CheckedTcp>>,
) -> Result<Stream, crate::infra_transport::BuildError> {
    let tcp = || libp2p::tcp::tokio::Transport::new(libp2p::tcp::Config::default());
    let direct = tcp()
        .upgrade(Version::V1Lazy)
        .authenticate(noise::Config::new(key)?)
        .multiplex(yamux::Config::default())
        .map(|(peer, muxer), _| (peer, StreamMuxerBox::new(muxer)))
        .boxed();
    let Some(addr) = relay else {
        return Ok(direct);
    };
    // The resolver owns only a public, numeric TCP dialer. Device keys
    // remain outside it, in the original Actor and Swarm executor futures.
    let Ok(dns) = resolve(DialOnly {
        inner: tcp(),
        destination: Destination::PublicSocket,
    }) else {
        tracing::warn!("Configured relay DNS unavailable. Direct TCP remains available.");
        return Ok(direct);
    };
    let named = dns
        .upgrade(Version::V1Lazy)
        .authenticate(noise::Config::new(key)?)
        .multiplex(yamux::Config::default())
        .map(|(peer, muxer), _| (peer, StreamMuxerBox::new(muxer)));
    Ok(direct
        .or_transport(DialOnly {
            inner: named,
            destination: Destination::Configured(addr.clone()),
        })
        .map(|either, _| either.into_inner())
        .boxed())
}

#[cfg(test)]
mod resolver_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_optional_relay_is_omitted() {
        for relay in [
            "",
            "relay",
            "/dns4/relay.example/tcp/443/p2p/bad-id",
            "/dns4/relay.example/ip4/127.0.0.1/tcp/443",
        ] {
            assert!(parse_relay(relay).is_none());
        }
        let literal = "/ip4/127.0.0.1/tcp/443";
        assert_eq!(parse_relay(literal), Some(literal.parse().unwrap()));
    }

    #[test]
    fn named_relay_is_exact_and_does_not_enable_other_hosts_or_websockets() {
        let id = keypair_from_seed([77; 32]).unwrap().public().to_peer_id();
        let address = |prefix: &str| format!("{prefix}/p2p/{id}").parse::<Multiaddr>().unwrap();
        let original = address("/dns4/relay.example/tcp/443");
        let configured = Destination::Configured(original.clone());
        assert_eq!(parse_relay(&original.to_string()).as_ref(), Some(&original));
        let other = keypair_from_seed([75; 32]).unwrap().public().to_peer_id();
        assert!(!configured.allows(
            &format!("/dns4/relay.example/tcp/443/p2p/{other}")
                .parse()
                .unwrap()
        ));
        assert!(configured.allows(&original));
        assert!(named_tcp(&original));
        assert!(named_tcp(&address("/dns6/relay.example/tcp/443")));
        assert!(named_tcp(&address("/dns/relay.example/tcp/443")));
        assert!(!configured.allows(&address("/dns4/other.example/tcp/443")));
        assert!(!configured.allows(&address("/dns4/relay.example/tcp/444")));
        for prefix in [
            "/dnsaddr/relay.example/tcp/443",
            "/dns4/relay.example/tcp/443/ws",
            "/dns4/relay.example/tcp/443/tls/ws",
            "/dns4/relay.example/ip4/127.0.0.1/tcp/443",
            "/dns4/relay.example/tcp/0",
            "/dns4/localhost/tcp/443",
        ] {
            assert!(!named_tcp(&address(prefix)));
        }
        assert!(!named_tcp(&"/dns4/relay.example/tcp/443".parse().unwrap()));
    }

    #[test]
    fn relay_query_is_absolute_and_preserves_the_family_port_and_peer() {
        let id = keypair_from_seed([76; 32]).unwrap().public().to_peer_id();
        for family in ["dns", "dns4", "dns6"] {
            let input: Multiaddr = format!("/{family}/relay.example/tcp/4040/p2p/{id}")
                .parse()
                .unwrap();
            let absolute: Multiaddr = format!("/{family}/relay.example./tcp/4040/p2p/{id}")
                .parse()
                .unwrap();
            let destination = Destination::Configured(input.clone());
            assert_eq!(destination.dial_address(&input).as_ref(), Some(&absolute));
            assert!(destination.dial_address(&absolute).is_none());
        }
    }

    #[test]
    fn each_resolved_relay_socket_must_be_public() {
        let id = keypair_from_seed([78; 32]).unwrap().public().to_peer_id();
        let eligible = |host: &str| {
            Destination::PublicSocket.allows(&format!("{host}/tcp/443/p2p/{id}").parse().unwrap())
        };
        assert!(eligible("/ip4/45.79.12.34"));
        assert!(eligible("/ip6/2606:4700::1"));
        for host in [
            "/ip4/127.0.0.1",
            "/ip4/10.0.0.1",
            "/ip4/169.254.1.1",
            "/ip6/::1",
            "/ip6/fc00::1",
            "/ip6/fec0::1",
            "/ip6/3fff::1",
            "/ip6/::ffff:127.0.0.1",
            "/dns4/relay.example",
        ] {
            assert!(!eligible(host));
        }
    }
}
