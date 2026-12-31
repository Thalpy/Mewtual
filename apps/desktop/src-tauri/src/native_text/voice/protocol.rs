//! One offer/answer per bilateral attempt over the *direct* authenticated
//! carrier. No actor, gossip, replay store, renderer token or forwarding.
//! The sender and holder must already have been verified on this lease.
use super::*;

const TTL: u64 = 15_000;
const WAIT: u64 = 120_000;
const MAX: usize = 8192;
fn limit(video: bool) -> usize {
    if video {
        16_384
    } else {
        MAX
    }
}
fn domain(video: bool) -> &'static [u8; 5] {
    if video {
        b"MV2V\x01"
    } else {
        b"MV2A\x01"
    }
}
type Nonce = [u8; 32];
const EMPTY: Nonce = [0; 32];
pub(super) fn now() -> u64 {
    SystemClock.monotonic_ms()
}

// The browser also validates the full negotiated profile before applying
// remote SDP. Refuse extra media sections and trickled messages here.
pub(super) fn valid_sdp(s: &str, video: bool) -> bool {
    let mut media = s.lines().filter(|l| l.starts_with("m="));
    s.len() <= limit(video)
        && s.starts_with("v=0\r\n")
        && !s.contains('\0')
        && media.next().is_some_and(|l| l.starts_with("m=audio "))
        && (!video || media.next().is_some_and(|l| l.starts_with("m=video ")))
        && media.next().is_none()
}

struct Packet<'a> {
    nonce: Nonce,
    echo: Nonce,
    seq: u64,
    received: bool,
    sdp: &'a str,
}

pub(super) struct Handshake {
    // Fixed-width domain, profile, selected tip, epoch, channel, ordered
    // (device, admission) pairs. No ambiguity from local server numbers.
    binding: Vec<u8>,
    video: bool,
    low: bool,
    own: Nonce,
    other: Nonce,
    seq: u64,
    awaiting: bool,
    sent: Option<String>,
    remote: Option<String>,
    acknowledged: bool,
    ui_at: u64,
    peer_at: Option<u64>,
    started: u64,
}

impl Handshake {
    // Keep direct and room consent disjoint, even for the same pair.
    // Apply before any packets exist, preserving the original media mode.
    pub(super) fn bind_room(&mut self, view: [u8; 32]) {
        self.binding = [b"MV2C\x01".as_slice(), &view, &self.binding].concat();
    }

    pub(super) fn new(
        channel: u128,
        peer: DeviceId,
        pair: &NativeVoicePair,
        own: Nonce,
        at: u64,
        video: bool,
    ) -> Self {
        let (profile, tip, epoch) = pair.selection();
        let mut binding = domain(video).to_vec();
        binding.extend_from_slice(profile.as_bytes());
        binding.extend_from_slice(tip.as_bytes());
        binding.extend_from_slice(&epoch.to_be_bytes());
        binding.extend_from_slice(&channel.to_be_bytes());
        for (device, admission) in pair.endpoints() {
            binding.extend_from_slice(device.as_bytes());
            binding.extend_from_slice(admission.as_bytes());
        }
        Self::fresh(binding, pair.endpoints()[1].0 == peer, own, at)
    }

    pub(super) fn peer_nonce(&self) -> Option<[u8; 32]> {
        (self.other != EMPTY).then_some(self.other)
    }

    pub(super) fn group_packet(&self, wire: &[u8]) -> Option<([u8; 32], [u8; 32], bool)> {
        self.decode(wire)
            .map(|p| (p.nonce, p.echo, !p.sdp.is_empty() || p.received))
    }

    pub(super) fn fresh(binding: Vec<u8>, low: bool, own: Nonce, at: u64) -> Self {
        Self {
            video: binding.starts_with(domain(true)),
            binding,
            low,
            own,
            other: EMPTY,
            seq: 0,
            awaiting: false,
            sent: None,
            remote: None,
            acknowledged: false,
            ui_at: at,
            peer_at: None,
            started: at,
        }
    }

    pub(super) fn remaining(&self, at: u64) -> u64 {
        let ui = TTL.saturating_sub(at.saturating_sub(self.ui_at));
        // Before receiving an answer the offerer has no microphone or remote playback.
        let (since, limit) = match self.peer_at {
            Some(last) if self.low && self.remote.is_none() => (last, 30_000),
            Some(last) => (last, TTL),
            None => (self.started, WAIT),
        };
        ui.min(limit.saturating_sub(at.saturating_sub(since)))
    }
    pub(super) fn live(&self, at: u64) -> bool {
        self.remaining(at) > 0
    }

    /// Cheap rejection before any local membership work. Never grants authority.
    pub(super) fn accepts(&self, at: u64, wire: &[u8]) -> bool {
        !self.low && self.live(at) && self.decode(wire).is_some_and(|p| p.seq > self.seq)
    }

    fn encode(&self, seq: u64, echo: Nonce) -> Vec<u8> {
        let mut bytes = self.binding.clone();
        bytes.push(u8::from(self.low));
        bytes.extend_from_slice(&self.own);
        bytes.extend_from_slice(&echo);
        bytes.extend_from_slice(&seq.to_be_bytes());
        bytes.push(u8::from(self.remote.is_some()));
        if let Some(description) = self.sent.as_ref().filter(|_| !self.acknowledged) {
            bytes.extend_from_slice(description.as_bytes());
        }
        bytes
    }

    fn decode<'a>(&self, wire: &'a [u8]) -> Option<Packet<'a>> {
        let data = wire.strip_prefix(self.binding.as_slice())?;
        if !(74..=74 + limit(self.video)).contains(&data.len())
            || data[0] != u8::from(!self.low)
            || data[73] > 1
        {
            return None;
        }
        let nonce = data[1..33].try_into().ok()?;
        let echo = data[33..65].try_into().ok()?;
        let seq = u64::from_be_bytes(data[65..73].try_into().ok()?);
        let sdp = std::str::from_utf8(&data[74..]).ok()?;
        if nonce == EMPTY
            || nonce == self.own
            || seq == 0
            || (!sdp.is_empty() && !valid_sdp(sdp, self.video))
        {
            return None;
        }
        Some(Packet {
            nonce,
            echo,
            seq,
            received: data[73] == 1,
            sdp,
        })
    }

    // Commit only after all peer, direction, sequence and description
    // checks. A retry can carry identical SDP but can never replace it.
    fn commit(&mut self, p: Packet<'_>, at: u64) -> Option<()> {
        if p.echo != self.own
            || (self.other != EMPTY && p.nonce != self.other)
            || (p.received && self.sent.is_none())
            || (self.acknowledged && !p.received)
            || (self.low && !p.sdp.is_empty() && !p.received)
        {
            return None;
        }
        if !p.sdp.is_empty() {
            if self.remote.as_deref().is_some_and(|old| old != p.sdp) {
                return None;
            }
            self.remote.get_or_insert_with(|| p.sdp.to_owned());
        }
        self.other = p.nonce;
        self.seq = p.seq;
        self.acknowledged = p.received;
        self.peer_at = Some(at);
        Some(())
    }

    pub(super) fn request(&mut self, at: u64) -> Option<Vec<u8>> {
        if !self.low || !self.live(at) {
            return None;
        }
        self.seq = self.seq.checked_add(1)?;
        self.awaiting = true;
        Some(self.encode(self.seq, self.other))
    }

    pub(super) fn respond(&mut self, at: u64, wire: &[u8]) -> Option<Vec<u8>> {
        if self.low || !self.live(at) {
            return None;
        }
        let p = self.decode(wire)?;
        if p.seq <= self.seq {
            return None;
        }
        if p.echo == EMPTY {
            // An unconfirmed hello never selects a remote attempt, renews
            // its lifetime, or reads an earlier answer.
            if self.other != EMPTY || !p.sdp.is_empty() || p.received {
                return None;
            }
            return Some(self.encode(p.seq, p.nonce));
        }
        self.commit(p, at)?;
        Some(self.encode(self.seq, self.other))
    }

    pub(super) fn accept(&mut self, at: u64, wire: &[u8]) -> bool {
        if !self.low || !self.live(at) {
            return false;
        }
        let Some(p) = self.decode(wire) else {
            return false;
        };
        if !self.awaiting || p.seq != self.seq || self.commit(p, at).is_none() {
            return false;
        }
        self.awaiting = false;
        true
    }

    pub(super) fn ui(
        &mut self,
        at: u64,
        action: Action,
    ) -> Result<serde_json::Value, &'static str> {
        if !self.live(at) {
            return Err(ENDED);
        }
        match action {
            Action::Start | Action::Poll => {}
            Action::Offer(s) if self.low && self.other != EMPTY && self.sent.is_none() => {
                self.sent = Some(s)
            }
            Action::Answer(s) if !self.low && self.remote.is_some() && self.sent.is_none() => {
                self.sent = Some(s)
            }
            _ => return Err(ENDED),
        }
        self.ui_at = at;
        let reply = match (self.low, self.sent.is_some(), self.remote.as_ref()) {
            (true, false, None) if self.other != EMPTY => serde_json::json!({"phase":"offer"}),
            (false, false, Some(sdp)) => serde_json::json!({"phase":"answer","sdp":sdp}),
            (true, true, Some(sdp)) => serde_json::json!({"phase":"accept","sdp":sdp}),
            (false, true, Some(_)) => serde_json::json!({"phase":"active"}),
            _ => serde_json::json!({"phase":"waiting"}),
        };
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFER: &str = "v=0\r\nm=audio 9 RTP/AVP 0\r\n";
    const ANSWER: &str = "v=0\r\nm=audio 7 RTP/AVP 0\r\n";

    fn pair() -> (Handshake, Handshake) {
        (
            Handshake::fresh(vec![1], true, [2; 32], 0),
            Handshake::fresh(vec![1], false, [3; 32], 0),
        )
    }

    #[test]
    fn native_voice_retry_keeps_one_description_and_never_renews_from_replays() {
        let (mut low, mut high) = pair();
        let hello = low.request(0).unwrap();
        let ready = high.respond(0, &hello).unwrap();
        assert_eq!(high.peer_at, None);
        assert!(low.accept(0, &ready));
        assert!(!low.accept(1, &ready));
        assert_eq!(low.peer_at, Some(0));
        low.ui(1, Action::Offer(OFFER.into())).unwrap();
        let offer = low.request(2).unwrap();
        let lost = high.respond(2, &offer).unwrap();
        assert!(high.respond(3, &offer).is_none());
        assert_eq!(high.ui(3, Action::Poll).unwrap()["sdp"], OFFER);
        high.ui(3, Action::Answer(ANSWER.into())).unwrap();
        let retry = low.request(4).unwrap();
        assert!(!low.accept(4, &lost));
        let mut changed = retry.clone();
        changed.truncate(changed.len() - OFFER.len());
        changed.extend_from_slice(ANSWER.as_bytes());
        assert!(high.respond(4, &changed).is_none());
        let answer = high.respond(4, &retry).unwrap();
        assert!(low.accept(4, &answer));
        assert_eq!(low.ui(5, Action::Poll).unwrap()["sdp"], ANSWER);
        let ack = low.request(6).unwrap();
        assert_eq!(ack.len(), 75);
        assert_eq!(high.respond(6, &ack).unwrap().len(), 75);
        assert!(high.respond(7, &hello).is_none());
        assert!(!low.live(TTL + 4));
    }

    #[test]
    fn native_voice_lost_offer_reply_can_retry_before_media_only() {
        let (mut low, mut high) = pair();
        let hello = low.request(0).unwrap();
        assert!(low.accept(0, &high.respond(0, &hello).unwrap()));
        low.ui(1, Action::Offer(OFFER.into())).unwrap();
        let lost = low.request(2).unwrap();
        high.respond(2, &lost).unwrap();
        high.ui(3, Action::Answer(ANSWER.into())).unwrap();
        low.ui(10_000, Action::Poll).unwrap();
        high.ui(10_000, Action::Poll).unwrap();
        let retry = low.request(TTL).unwrap();
        assert!(low.accept(TTL, &high.respond(TTL, &retry).unwrap()));
        low.ui(22_000, Action::Poll).unwrap();
        assert!(!low.live(TTL * 2));
    }

    #[test]
    fn native_voice_video_requires_separate_consent_and_exact_sections() {
        let mut video = Handshake::fresh(domain(true).to_vec(), true, [1; 32], 0);
        let mut audio = Handshake::fresh(domain(false).to_vec(), false, [2; 32], 0);
        assert!(audio.respond(0, &video.request(0).unwrap()).is_none());
        let av = format!("{OFFER}m=video 9 RTP/AVP 96\r\n");
        assert!(valid_sdp(&av, true));
        assert!(!valid_sdp(&av, false));
        assert!(!valid_sdp(OFFER, true));
        assert!(!valid_sdp(&format!("{av}m=application 9 SCTP 0\r\n"), true));
        assert!(!valid_sdp(
            &format!("{av}{}", "X".repeat(limit(true))),
            true
        ));
    }

    #[test]
    fn native_voice_preflight_and_parked_request_deadline() {
        let (mut low, high) = pair();
        let hello = low.request(TTL - 1).unwrap();
        assert_eq!(low.remaining(TTL - 1), 1);
        assert_eq!(low.remaining(TTL), 0);
        assert!(!low.accepts(0, &hello));
        assert!(high.accepts(0, &hello));
        assert!(!high.accepts(0, &hello[..40]));
        assert!(!high.accepts(TTL, &hello));
        let (mut renewed, _) = pair();
        renewed.request(TTL - 2).unwrap();
        renewed.ui(TTL - 1, Action::Poll).unwrap();
        assert_eq!(renewed.remaining(TTL), TTL - 1);
    }

    #[test]
    fn native_voice_room_requires_identical_enrollment_view() {
        let (mut low, mut high) = pair();
        low.bind_room([1; 32]);
        let hello = low.request(0).unwrap();
        assert!(high.respond(0, &hello).is_none());
        let (_, mut previous) = pair();
        previous.bind_room([2; 32]);
        assert!(previous.respond(0, &hello).is_none());
        high.bind_room([1; 32]);
        assert!(high.respond(0, &hello).is_some());
    }

    #[test]
    fn native_voice_binding_direction_and_attempt_fail_closed() {
        let (mut low, mut high) = pair();
        assert!(low.ui(0, Action::Offer(OFFER.into())).is_err());
        assert!(high.ui(0, Action::Answer(ANSWER.into())).is_err());
        let hello = low.request(0).unwrap();
        for i in [0, 1, 34, 74] {
            let mut malformed = hello.clone();
            malformed[i] ^= 1;
            assert!(high.respond(0, &malformed).is_none());
        }
        let reply = high.respond(0, &hello).unwrap();
        let mut next = Handshake::fresh(vec![1], true, [4; 32], 0);
        next.request(0).unwrap();
        assert!(!next.accept(0, &reply));
        assert!(!next.accept(TTL, &reply));
        assert!(high.ui(TTL, Action::Poll).is_err());
        assert!(!valid_sdp(
            &format!("{OFFER}m=video 9 RTP/AVP 0\r\n"),
            false
        ));
        assert!(!valid_sdp(&format!("{OFFER}{}", "X".repeat(MAX)), false));
    }
}
