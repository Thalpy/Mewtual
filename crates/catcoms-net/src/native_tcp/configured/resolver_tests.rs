//! Local DNS answers exercise the pinned adapter, including its multiaddr
//! rewrite, before the checked socket is redirected to our own Noise peer.
use super::*;
use hickory_resolver::config::{NameServerConfig, ResolveHosts};
use libp2p::swarm::{dummy, DialError, SwarmEvent};
use tokio::net::UdpSocket;

fn swarm(stream: Stream, id: libp2p::PeerId) -> Swarm<dummy::Behaviour> {
    Swarm::new(
        stream,
        dummy::Behaviour,
        id,
        libp2p::swarm::Config::with_tokio_executor(),
    )
}

// Answer only the single absolute test name. Copy the transaction ID and
// question, omitting any optional records the resolver appended.
async fn answer(socket: &UdpSocket, answers: &[&[u8]]) {
    let mut buf = [0; 1024];
    loop {
        let (len, remote) = socket.recv_from(&mut buf).await.unwrap();
        let name = b"\x05relay\x07example\x00";
        let end = 12 + name.len() + 4;
        assert!(len >= end);
        assert!(buf[12..end - 4].eq_ignore_ascii_case(name));
        let kind = &buf[end - 4..end - 2];
        let mut reply = buf[..end].to_vec();
        reply[2..4].copy_from_slice(&[0x81, 0x80]);
        reply[6..12].copy_from_slice(&[0, answers.len() as u8, 0, 0, 0, 0]);
        for ip in answers {
            assert_eq!(kind, if ip.len() == 4 { &[0, 1] } else { &[0, 28] });
            reply.extend_from_slice(&[0xc0, 0x0c]);
            reply.extend_from_slice(kind);
            reply.extend_from_slice(&[0, 1, 0, 0, 0, 30, 0, ip.len() as u8]);
            reply.extend_from_slice(ip);
        }
        socket.send_to(&reply, remote).await.unwrap();
    }
}

#[tokio::test]
async fn named_relay_checks_resolved_sockets_and_noise_identity() {
    let server = keypair_from_seed([51; 32]).unwrap();
    let client = keypair_from_seed([52; 32]).unwrap();
    let peer = server.public().to_peer_id();
    let other = keypair_from_seed([53; 32]).unwrap().public().to_peer_id();
    let private = [10, 0, 0, 1];
    let local = [169, 254, 1, 2];
    let mapped = std::net::Ipv4Addr::LOCALHOST.to_ipv6_mapped().octets();
    let public = [8, 8, 8, 8];
    for (family, expected, answers, allowed) in [
        ("dns4", peer, vec![], false),
        ("dns4", peer, vec![&private[..], &local[..]], false),
        ("dns6", peer, vec![&mapped[..]], false),
        (
            "dns4",
            peer,
            vec![&private[..], &public[..], &local[..]],
            true,
        ),
        ("dns4", other, vec![&public[..]], true),
    ] {
        // The listener also proves that an unavailable optional resolver
        // leaves direct TCP usable.
        let fallback: Multiaddr = format!("/dns4/relay.example/tcp/443/p2p/{peer}")
            .parse()
            .unwrap();
        let mut listener = swarm(
            with_resolver(&server, Some(&fallback), |_| {
                Err(std::io::ErrorKind::NotFound.into())
            })
            .unwrap(),
            peer,
        );
        listener
            .listen_on("/ip4/127.0.0.1/tcp/0".parse().unwrap())
            .unwrap();
        let port = loop {
            if let SwarmEvent::NewListenAddr { address, .. } = listener.select_next_some().await {
                let Some(Protocol::Tcp(port)) = address.iter().last() else {
                    panic!("expected TCP")
                };
                break port;
            }
        };
        let route = parse_relay(&format!(
            "/{family}/relay.example/tcp/{port}/p2p/{expected}"
        ))
        .unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let mut ns = NameServerConfig::udp(addr.ip());
        ns.connections[0].port = addr.port();
        let config = libp2p::dns::ResolverConfig::from_name_servers(vec![ns]);
        let mut opts = libp2p::dns::ResolverOpts::default();
        opts.use_hosts_file = ResolveHosts::Never;
        let dials = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut stream = with_resolver(&client, Some(&route), |mut tcp| {
            assert!(matches!(tcp.destination, Destination::PublicSocket));
            tcp.destination = Destination::Probe(dials.clone());
            Ok(libp2p::dns::tokio::Transport::custom(tcp, config, opts))
        })
        .unwrap();
        let options = || libp2p::core::transport::DialOpts {
            role: Endpoint::Dialer,
            port_use: PortUse::New,
        };
        for foreign in [
            format!("/{family}/other.example/tcp/{port}/p2p/{expected}"),
            format!("/{family}/relay.example/tcp/{port}/ws/p2p/{expected}"),
            format!("{route}/p2p-circuit"),
        ] {
            assert!(stream.dial(foreign.parse().unwrap(), options()).is_err());
        }
        if answers.is_empty() {
            // Drop a lookup with an outstanding query. No connection work
            // may retain the instrumented socket after transport retirement.
            let pending = stream.dial(route.clone(), options()).unwrap();
            let mut query = [0; 1024];
            tokio::select! {
                _ = pending => panic!("dial completed without a DNS answer"),
                _ = SystemClock.sleep(std::time::Duration::from_secs(10)) => panic!("no DNS query"),
                received = socket.recv_from(&mut query) => { received.unwrap(); }
            }
            drop(stream);
            assert!(dials.lock().unwrap().is_empty());
            assert_eq!(Arc::strong_count(&dials), 1);
            continue;
        }
        let mut dialer = swarm(stream, client.public().to_peer_id());
        dialer
            .dial(
                libp2p::swarm::dial_opts::DialOpts::peer_id(expected)
                    .addresses(vec![route])
                    .build(),
            )
            .unwrap();
        let result = async {
            loop {
                tokio::select! {
                    _ = listener.select_next_some() => {}
                    event = dialer.select_next_some() => match event {
                        SwarmEvent::ConnectionEstablished { peer_id, .. } => break Ok(peer_id),
                        SwarmEvent::OutgoingConnectionError { error, .. } => break Err(error),
                        _ => {}
                    }
                }
            }
        };
        tokio::select! {
            _ = answer(&socket, &answers) => unreachable!(),
            _ = SystemClock.sleep(std::time::Duration::from_secs(10)) => panic!("named dial timed out"),
            outcome = result => {
                if !allowed {
                    assert!(matches!(outcome, Err(DialError::Transport(_))));
                } else if expected == other {
                    assert!(matches!(outcome, Err(DialError::WrongPeerId { obtained, .. }) if obtained == peer));
                } else {
                    assert_eq!(outcome.unwrap(), peer);
                }
            }
        }
        drop(dialer);
        let attempts = dials.lock().unwrap();
        if allowed {
            assert_eq!(attempts.len(), 1);
            assert_eq!(
                attempts[0].to_string(),
                format!("/ip4/8.8.8.8/tcp/{port}/p2p/{expected}")
            );
        } else {
            assert!(attempts.is_empty());
        }
    }
}
