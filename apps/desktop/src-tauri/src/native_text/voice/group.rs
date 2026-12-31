//! Three independently consenting devices on three direct connections.
//! Each local edge keeps the bilateral sequence, echo and SDP rules. The
//! outer envelope adds the missing third endpoint and its nonce. No peer
//! can supply the nonce used to authenticate another peer's direct edge.
use super::*;

type Endpoint = (DeviceId, OwnerBodyId);
type Nonce = [u8; 32];
const EMPTY: Nonce = [0; 32];
const DOMAIN: &[u8] = b"MV2G\x01";

#[derive(Default, Clone, Copy)]
struct Report {
    third: Nonce,
    confirmed: bool,
}

pub(super) struct Group {
    peers: [Endpoint; 2],
    legs: [Handshake; 2],
    own: Nonce,
    reports: [Report; 2],
}

// Both pairs must resolve to the same *local* endpoint, including its
// admission. Comparing devices alone would allow mixing different tenures.
fn local(pair: &[Endpoint; 2], remote: Endpoint) -> Option<Endpoint> {
    match [pair[0] == remote, pair[1] == remote] {
        [true, false] => Some(pair[1]),
        [false, true] => Some(pair[0]),
        _ => None,
    }
}

impl Group {
    pub(super) fn confirmed_edge(&self, i: usize) -> bool {
        self.legs
            .get(i)
            .is_some_and(|leg| leg.peer_nonce().is_some())
    }

    pub(super) fn bind_room(&mut self, view: Nonce) {
        for leg in &mut self.legs {
            leg.bind_room(view);
        }
    }

    pub(super) fn new(
        channel: u128,
        peers: [Endpoint; 2],
        pairs: [NativeVoicePair; 2],
        own: Nonce,
        at: u64,
        video: bool,
    ) -> Option<Self> {
        let me = local(pairs[0].endpoints(), peers[0])?;
        if own == EMPTY
            || peers[0].0 >= peers[1].0
            || peers[0].1 == peers[1].1
            || peers.iter().any(|p| p.0 == me.0 || p.1 == me.1)
            || pairs[0].selection() != pairs[1].selection()
            || local(pairs[1].endpoints(), peers[1])? != me
        {
            return None;
        }
        let legs =
            std::array::from_fn(|i| Handshake::new(channel, peers[i].0, &pairs[i], own, at, video));
        Some(Self {
            peers,
            legs,
            own,
            reports: [Report::default(); 2],
        })
    }

    // There is no automatic fallback to a smaller call. Both UI leases and
    // both direct peer leases have to stay live for every operation.
    pub(super) fn remaining(&self, at: u64) -> u64 {
        self.legs[0].remaining(at).min(self.legs[1].remaining(at))
    }

    fn confirmed(&self) -> bool {
        (0..2).all(|i| self.legs[i].peer_nonce() == Some(self.reports[1 - i].third))
    }

    fn agreed(&self) -> bool {
        self.confirmed() && self.reports.iter().all(|report| report.confirmed)
    }

    // The inner frame binds the actual edge, channel, profile, tip, epoch
    // and mode. In that frame the sender nonce and echo identify two slots
    // in the triple. Send the third nonce only after learning both directly.
    fn wrap(&self, i: usize, edge: &[u8]) -> Vec<u8> {
        let (device, admission) = self.peers[1 - i];
        let third = match (self.legs[i].peer_nonce(), self.legs[1 - i].peer_nonce()) {
            (Some(_), Some(other)) => other,
            _ => EMPTY,
        };
        let mut wire = Vec::with_capacity(DOMAIN.len() + 97 + edge.len());
        wire.extend_from_slice(DOMAIN);
        wire.extend_from_slice(device.as_bytes());
        wire.extend_from_slice(admission.as_bytes());
        wire.extend_from_slice(&third);
        wire.push(u8::from(self.confirmed()));
        wire.extend_from_slice(edge);
        wire
    }

    // A report may arrive before the third device is reachable. Keep it
    // only as a comparison and require the direct handshake to corroborate
    // it. Reject disagreement and rollback before touching either edge.
    fn inspect<'a>(&self, i: usize, at: u64, wire: &'a [u8]) -> Option<(Report, &'a [u8])> {
        let leg = self.legs.get(i)?;
        if self.remaining(at) == 0 {
            return None;
        }
        let (device, admission) = self.peers[1 - i];
        let body = wire
            .strip_prefix(DOMAIN)?
            .strip_prefix(device.as_bytes().as_slice())?
            .strip_prefix(admission.as_bytes().as_slice())?;
        let third: Nonce = body.get(..32)?.try_into().ok()?;
        let confirmed = match body.get(32)? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let edge = &body[33..];
        let (sender, echo, media) = leg.group_packet(edge)?;
        let other = self.legs[1 - i].peer_nonce();
        let previous = self.reports[i];
        let expected = self.reports[1 - i].third;
        if (echo != EMPTY && echo != self.own)
            || leg.peer_nonce().is_some_and(|nonce| nonce != sender)
            || other == Some(sender)
            || (expected != EMPTY && expected != sender)
            || (previous.third != EMPTY && previous.third != third)
            || (previous.confirmed && !confirmed)
            || (confirmed && third == EMPTY)
            || (third != EMPTY
                && (echo != self.own
                    || third == self.own
                    || third == sender
                    || other.is_some_and(|nonce| nonce != third)))
            || (media && !(confirmed && self.confirmed()))
        {
            return None;
        }
        Some((Report { third, confirmed }, edge))
    }

    pub(super) fn accepts(&self, i: usize, at: u64, wire: &[u8]) -> bool {
        self.inspect(i, at, wire)
            .is_some_and(|(_, edge)| self.legs[i].accepts(at, edge))
    }

    pub(super) fn request(&mut self, i: usize, at: u64) -> Option<Vec<u8>> {
        if self.remaining(at) == 0 {
            return None;
        }
        let edge = self.legs.get_mut(i)?.request(at)?;
        Some(self.wrap(i, &edge))
    }

    pub(super) fn respond(&mut self, i: usize, at: u64, wire: &[u8]) -> Option<Vec<u8>> {
        let (report, edge) = self.inspect(i, at, wire)?;
        let reply = self.legs[i].respond(at, edge)?;
        self.reports[i] = report;
        Some(self.wrap(i, &reply))
    }

    pub(super) fn accept(&mut self, i: usize, at: u64, wire: &[u8]) -> bool {
        let Some((report, edge)) = self.inspect(i, at, wire) else {
            return false;
        };
        if !self.legs[i].accept(at, edge) {
            return false;
        }
        self.reports[i] = report;
        true
    }

    pub(super) fn ui(
        &mut self,
        i: usize,
        at: u64,
        action: Action,
    ) -> Result<serde_json::Value, &'static str> {
        if self.remaining(at) == 0 {
            return Err(ENDED);
        }
        let agreed = self.agreed();
        if !agreed && !matches!(action, Action::Start | Action::Poll) {
            return Err(ENDED);
        }
        let phase = self.legs.get_mut(i).ok_or(ENDED)?.ui(at, action)?;
        if !agreed {
            return Ok(serde_json::json!({"phase":"waiting"}));
        }
        Ok(phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(id: u8) -> Endpoint {
        (
            DeviceId::from_bytes([id; 32]),
            OwnerBodyId::from_bytes([id + 10; 32]),
        )
    }

    // Stand in only for the roster-derived, fixed edge binding. The three
    // actual state machines run independently with different local indices.
    fn participant(id: u8, remotes: [u8; 2], incarnation: u8, video: bool) -> Group {
        let own = [incarnation; 32];
        let legs = remotes.map(|peer| {
            let mut binding = if video {
                b"MV2V\x01".to_vec()
            } else {
                b"MV2A\x01".to_vec()
            };
            binding.extend_from_slice(&[id.min(peer), id.max(peer)]);
            Handshake::fresh(binding, id < peer, own, 0)
        });
        Group {
            peers: remotes.map(endpoint),
            legs,
            own,
            reports: [Report::default(); 2],
        }
    }

    fn trio(video: bool) -> [Group; 3] {
        [
            participant(1, [2, 3], 11, video),
            participant(2, [1, 3], 12, video),
            participant(3, [1, 2], 13, video),
        ]
    }

    fn exchange(low: &mut Group, l: usize, high: &mut Group, h: usize, at: u64) {
        let request = low.request(l, at).unwrap();
        assert!(high.accepts(h, at, &request));
        let reply = high.respond(h, at, &request).unwrap();
        assert!(low.accept(l, at, &reply));
    }

    fn settle([a, b, c]: &mut [Group; 3]) {
        for at in 1..=6 {
            exchange(a, 0, b, 0, at);
            exchange(a, 1, c, 0, at);
            exchange(b, 1, c, 1, at);
        }
        assert!(a.agreed() && b.agreed() && c.agreed());
    }

    #[test]
    fn native_voice_group_waits_for_all_three_then_negotiates_independent_edges() {
        for video in [false, true] {
            let [mut a, mut b, mut c] = trio(video);
            let description = |id: u8| {
                let extra = if video {
                    "m=video 9 RTP/AVP 96\r\n"
                } else {
                    ""
                };
                format!("v=0\r\ns={id}\r\nm=audio 9 RTP/AVP 0\r\n{extra}")
            };
            for _ in 0..4 {
                exchange(&mut a, 0, &mut b, 0, 0);
                exchange(&mut a, 1, &mut c, 0, 0);
            }
            // The founder-star topology has no B-C consent yet.
            for group in [&mut a, &mut b, &mut c] {
                for i in 0..2 {
                    assert_eq!(group.ui(i, 0, Action::Poll).unwrap()["phase"], "waiting");
                }
            }
            assert!(a.ui(0, 0, Action::Offer(description(1))).is_err());
            let mut calls = [a, b, c];
            settle(&mut calls);
            let [a, b, c] = &mut calls;
            let negotiate = |low: &mut Group, l, high: &mut Group, h, id| {
                let offer = description(id);
                let answer = description(id + 10);
                assert_eq!(low.ui(l, 7, Action::Poll).unwrap()["phase"], "offer");
                low.ui(l, 7, Action::Offer(offer.clone())).unwrap();
                exchange(low, l, high, h, 8);
                let incoming = high.ui(h, 8, Action::Poll).unwrap();
                assert_eq!(incoming["phase"], "answer");
                assert_eq!(incoming["sdp"], offer);
                high.ui(h, 8, Action::Answer(answer.clone())).unwrap();
                exchange(low, l, high, h, 9);
                let reply = low.ui(l, 9, Action::Poll).unwrap();
                assert_eq!(reply["phase"], "accept");
                assert_eq!(reply["sdp"], answer);
            };
            negotiate(a, 0, b, 0, 1);
            negotiate(a, 1, c, 0, 2);
            negotiate(b, 1, c, 1, 3);
            // A surviving link and its polls cannot extend the other link.
            exchange(a, 0, b, 0, 10_000);
            a.ui(0, 10_000, Action::Poll).unwrap();
            a.ui(1, 10_000, Action::Poll).unwrap();
            assert_eq!(a.remaining(15_009), 0);
            assert!(a.request(0, 15_009).is_none());
            assert!(a.ui(0, 15_009, Action::Poll).is_err());
        }
    }

    #[test]
    fn native_voice_group_requires_both_confirmations_and_recovers_after_lost_reply() {
        let [mut a, mut b, mut c] = trio(false);
        // First replies establish only challenges. On the next pass B sees
        // both peers' nonce vectors before A has seen C's confirmation.
        for at in 0..=1 {
            exchange(&mut a, 0, &mut b, 0, at);
            exchange(&mut a, 1, &mut c, 0, at);
            exchange(&mut b, 1, &mut c, 1, at);
        }
        assert!(b.confirmed() && !b.agreed());
        assert_eq!(b.ui(1, 1, Action::Poll).unwrap()["phase"], "waiting");
        let request = a.request(0, 2).unwrap();
        let lost = b.respond(0, 2, &request).unwrap();
        let retry = a.request(0, 3).unwrap();
        assert!(!a.accept(0, 3, &lost));
        let reply = b.respond(0, 3, &retry).unwrap();
        assert!(a.accept(0, 3, &reply));
        for at in 4..=7 {
            exchange(&mut b, 1, &mut c, 1, at);
            exchange(&mut a, 1, &mut c, 0, at);
            exchange(&mut a, 0, &mut b, 0, at);
        }
        assert!(a.agreed() && b.agreed() && c.agreed());
    }

    #[test]
    fn native_voice_group_refuses_different_triples_modes_and_unwrapped_frames() {
        let [mut a, mut b, mut c] = trio(false);
        let wrong_group = participant(2, [1, 4], 12, false);
        let mut wrong_mode = participant(2, [1, 3], 12, true);
        let request = a.request(0, 0).unwrap();
        assert!(!wrong_group.accepts(0, 0, &request));
        assert!(wrong_mode.respond(0, 0, &request).is_none());
        assert!(c.respond(0, 0, &request).is_none());
        assert!(b.respond(1, 0, &request).is_none());
        assert!(b.respond(0, 0, &request[DOMAIN.len() + 97..]).is_none());
        let mut changed = request.clone();
        changed[DOMAIN.len() + 32] ^= 1;
        assert!(b.respond(0, 0, &changed).is_none());
        for n in 0..request.len() {
            assert!(!b.accepts(0, 0, &request[..n]));
        }
        let reply = b.respond(0, 0, &request).unwrap();
        assert!(a.accept(0, 0, &reply));
        assert!(!a.accept(0, 0, &reply));
    }

    #[test]
    fn native_voice_group_never_merges_two_attempts_of_the_same_third_device() {
        let [mut a, mut b, mut c] = trio(false);
        let mut replacement = participant(3, [1, 2], 14, false);
        // Both A and B have valid direct edges, but each observed a
        // different fresh nonce from the same admitted device C.
        exchange(&mut a, 0, &mut b, 0, 0);
        exchange(&mut a, 1, &mut c, 0, 0);
        exchange(&mut b, 1, &mut replacement, 1, 0);
        let poll = a.request(0, 1).unwrap();
        assert!(!b.accepts(0, 1, &poll));
        assert!(b.respond(0, 1, &poll).is_none());
        assert!(!a.agreed() && !b.agreed());

        let mut calls = trio(false);
        settle(&mut calls);
        let [a, b, _] = &mut calls;
        let request = a.request(0, 7).unwrap();
        for offset in [64, 96] {
            let mut stale = request.clone();
            stale[DOMAIN.len() + offset] ^= 1;
            assert!(b.respond(0, 7, &stale).is_none());
        }
        let reply = b.respond(0, 7, &request).unwrap();
        assert!(a.accept(0, 7, &reply));
        assert!(b.respond(0, 7, &request).is_none());
        let mut restarted = participant(1, [2, 3], 15, false);
        for _ in 0..7 {
            restarted.request(0, 7).unwrap();
        }
        assert!(!restarted.accept(0, 7, &reply));
    }
}
