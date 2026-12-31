//! Presence for an explicitly joined channel. A direct request can prompt a
//! reciprocal check but cannot enroll anyone. Only a reply echoing a fresh
//! local challenge on the original signed holder connection counts. This
//! worker never creates a media session and carries no SDP.
use super::*;
use catcoms_app::store::NativeTextRoster;
use catcoms_rt::{RequestAuthority, RequestCancellation};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{watch, Notify};

type Endpoint = (DeviceId, OwnerBodyId);
type Nonce = [u8; 32];
const EMPTY: Nonce = [0; 32];
const PREFIX: &[u8] = b"MV2R\x01";
const STAMP: usize = 5 + 32 + 32 + 8 + 16;
const QUERY: usize = STAMP + 64 + 64 + 1 + 32 + 32;
const LEASE: u64 = 20_000;
const PROBE: u64 = 6_000;

fn nonce() -> Option<Nonce> {
    let mut value = EMPTY;
    OsCryptoRng.fill_bytes(&mut value);
    (value != EMPTY).then_some(value)
}

// The local server id and UI context never travel. Both installations
// independently resolve this selected profile, governing tip and channel.
fn stamp(channel: u128, pair: &NativeVoicePair) -> Vec<u8> {
    let (profile, tip, epoch) = pair.selection();
    let mut bytes = Vec::with_capacity(STAMP);
    bytes.extend_from_slice(PREFIX);
    bytes.extend_from_slice(profile.as_bytes());
    bytes.extend_from_slice(tip.as_bytes());
    bytes.extend_from_slice(&epoch.to_be_bytes());
    bytes.extend_from_slice(&channel.to_be_bytes());
    bytes
}

fn endpoint(out: &mut Vec<u8>, (device, admission): Endpoint) {
    out.extend_from_slice(device.as_bytes());
    out.extend_from_slice(admission.as_bytes());
}

#[derive(Clone, Copy)]
struct Join {
    id: Endpoint,
    nonce: Nonce,
    video: bool,
}

#[derive(Clone, Copy)]
struct Seen {
    joined: Join,
    at: u64,
    view: Nonce,
    full: bool,
}

struct Candidate {
    id: Endpoint,
    seen: Option<Seen>,
    probed: Option<u64>,
    hinted: bool,
    answered: Option<u64>,
}

impl Candidate {
    fn new(id: Endpoint) -> Self {
        Self {
            id,
            seen: None,
            probed: None,
            hinted: false,
            answered: None,
        }
    }

    fn current(&self, at: u64) -> Option<Seen> {
        self.seen.filter(|s| at.saturating_sub(s.at) < LEASE)
    }
}

struct Probe {
    id: Endpoint,
    wire: Vec<u8>,
    attempt: NativeVoiceAttempt,
}

struct View {
    stamp: Vec<u8>,
    me: Join,
    candidates: Vec<Candidate>,
    queued: [Option<Probe>; 2],
    running: [Option<Endpoint>; 2],
    // Once three have independently confirmed this exact set, an arrival
    // must wait for a departure, even if it sorts before an incumbent.
    occupied: Option<Nonce>,
}

struct Cohort {
    members: Vec<Seen>,
    digest: Nonce,
    agreed: bool,
    full: bool,
}

// This digest compares views. It supplies no authority. Each included
// device and admission must have independently answered our own challenge.
fn digest(me: Join, members: &[Seen]) -> Nonce {
    let mut all = vec![me];
    all.extend(members.iter().map(|seen| seen.joined));
    all.sort_unstable_by_key(|join| join.id.0);
    let mut h = blake3::Hasher::new();
    h.update(b"MV2R/view/1");
    for join in all {
        h.update(join.id.0.as_bytes());
        h.update(join.id.1.as_bytes());
        h.update(&join.nonce);
        h.update(&[u8::from(join.video)]);
    }
    *h.finalize().as_bytes()
}

impl View {
    fn cohort(&self, at: u64) -> Cohort {
        // Candidates are sorted by device. Break simultaneous fourth-join
        // ties consistently. Never trust an individual peer's assertion that
        // the room is full. Two different incumbents must corroborate it.
        let mut members = Vec::new();
        let mut blocked = Vec::new();
        let mut full = false;
        for seen in self.candidates.iter().filter_map(|entry| entry.current(at)) {
            if seen.full {
                full |= blocked.contains(&seen.view);
                blocked.push(seen.view);
            } else if members.len() < 2 {
                members.push(seen);
            } else if seen.joined.id.0 < self.me.id.0 {
                full = true;
            }
        }
        let digest = digest(self.me, &members);
        let agreed = !full
            && blocked.is_empty()
            && !members.is_empty()
            && members.iter().all(|s| s.view == digest);
        Cohort {
            members,
            digest,
            agreed,
            full,
        }
    }

    fn locked(&mut self, at: u64) -> bool {
        let current = self.cohort(at);
        if current.members.len() != 2 || self.occupied != Some(current.digest) {
            self.occupied = None;
        }
        self.occupied.is_some()
    }

    // Preserve a lane for a current participant while the other tries a
    // silent member. Two live members can refresh independently. No peer
    // gets two in-flight probes even when schedules race a reply.
    fn pick(
        &self,
        current: &Cohort,
        locked: bool,
        at: u64,
        connected: impl Fn(Endpoint) -> bool,
    ) -> Option<(Endpoint, usize)> {
        self.candidates
            .iter()
            .filter_map(|entry| {
                let known = current.members.iter().any(|s| s.joined.id == entry.id);
                if (locked && !known)
                    || !connected(entry.id)
                    || self.running.contains(&Some(entry.id))
                {
                    return None;
                }
                let lane = (0..2).find(|&i| {
                    self.running[i].is_none() && (known || current.members.is_empty() || i == 1)
                })?;
                let delay = if entry.hinted {
                    900
                } else if known {
                    2_700
                } else {
                    8_000
                };
                if entry
                    .probed
                    .is_some_and(|last| at.saturating_sub(last) < delay)
                {
                    return None;
                }
                let rank = if known
                    && entry
                        .current(at)
                        .is_some_and(|s| at.saturating_sub(s.at) >= 4_000)
                {
                    0
                } else if entry.hinted {
                    1
                } else if known {
                    2
                } else {
                    3
                };
                Some(((rank, entry.probed), (entry.id, lane)))
            })
            .min_by_key(|item| item.0)
            .map(|item| item.1)
    }

    fn query(&self, id: Endpoint, challenge: Nonce) -> Vec<u8> {
        let mut out = self.stamp.clone();
        endpoint(&mut out, self.me.id);
        endpoint(&mut out, id);
        out.push(u8::from(self.me.video));
        out.extend_from_slice(&self.me.nonce);
        out.extend_from_slice(&challenge);
        out
    }

    fn incoming(&self, wire: &[u8], at: u64) -> Option<Endpoint> {
        if wire.len() != QUERY
            || !wire.starts_with(&self.stamp)
            || wire[STAMP + 64..STAMP + 96] != self.me.id.0.as_bytes()[..]
            || wire[STAMP + 96..STAMP + 128] != self.me.id.1.as_bytes()[..]
            || wire[QUERY - 65] > 1
            || wire[QUERY - 64..QUERY - 32] == EMPTY
            || wire[QUERY - 32..] == EMPTY
        {
            return None;
        }
        self.candidates
            .iter()
            .find(|entry| {
                wire[STAMP..STAMP + 32] == entry.id.0.as_bytes()[..]
                    && wire[STAMP + 32..STAMP + 64] == entry.id.1.as_bytes()[..]
                    && !entry
                        .answered
                        .is_some_and(|last| at.saturating_sub(last) < 750)
            })
            .map(|entry| entry.id)
    }

    // Called only after opening the authenticated request against the live
    // selected roster. A request is at most a scheduling hint, never a join.
    fn answer(&mut self, (peer, admission): Endpoint, wire: &[u8], at: u64) -> Option<Vec<u8>> {
        let locked = self.locked(at);
        let cohort = self.cohort(at);
        let full = locked
            && !cohort
                .members
                .iter()
                .any(|s| s.joined.id == (peer, admission));
        let entry = self
            .candidates
            .iter_mut()
            .find(|entry| entry.id == (peer, admission))?;
        entry.answered = Some(at);
        if !full && entry.current(at).is_none() {
            entry.hinted = true;
        }
        let mut reply = wire.to_vec();
        reply.extend_from_slice(&self.me.nonce);
        reply.push(if full { 2 } else { u8::from(self.me.video) });
        // Include the requester's proposed participation in this reply
        // only. Otherwise two first probes each report an empty room and
        // both need a second round. Never populate our own view this way.
        let digest = if !locked
            && cohort.members.len() < 2
            && !cohort
                .members
                .iter()
                .any(|s| s.joined.id == (peer, admission))
        {
            let proposed = Join {
                id: (peer, admission),
                nonce: wire[QUERY - 64..QUERY - 32].try_into().ok()?,
                video: wire[QUERY - 65] == 1,
            };
            let mut peers = cohort.members;
            peers.push(Seen {
                joined: proposed,
                at,
                view: EMPTY,
                full: false,
            });
            digest(self.me, &peers)
        } else {
            cohort.digest
        };
        reply.extend_from_slice(&digest);
        Some(reply)
    }

    fn record(&mut self, id: Endpoint, query: &[u8], reply: &[u8], at: u64) {
        if !query.starts_with(&self.stamp) || query.len() != QUERY {
            return;
        }
        let Some(data) = reply.strip_prefix(query) else {
            return;
        };
        if data.len() != 65 || data[32] > 2 {
            return;
        }
        let nonce: Nonce = data[..32].try_into().unwrap();
        if nonce == EMPTY || nonce == self.me.nonce {
            return;
        }
        // A discovery probe can have been submitted before the other
        // worker confirmed the third incumbent. A late fourth reply must
        // not displace it, even if that device sorts earlier.
        if self.locked(at) && !self.cohort(at).members.iter().any(|s| s.joined.id == id) {
            return;
        }
        let Some(entry) = self.candidates.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        entry.seen = Some(Seen {
            joined: Join {
                id,
                nonce,
                video: data[32] == 1,
            },
            at,
            view: data[33..].try_into().unwrap(),
            full: data[32] == 2,
        });
        let current = self.cohort(at);
        if current.members.len() == 2 && current.agreed {
            self.occupied = Some(current.digest);
        }
    }
}

#[derive(Debug)]
struct Until(AtomicU64);

#[async_trait::async_trait]
impl RequestAuthority for Until {
    fn authorized(&self) -> bool {
        now() < self.0.load(Ordering::Acquire)
    }
    async fn revoked(&self) {
        loop {
            let ms = self.0.load(Ordering::Acquire).saturating_sub(now());
            if ms == 0 {
                return;
            }
            SystemClock.sleep(Duration::from_millis(ms)).await;
        }
    }
}

pub(super) struct Room {
    source: connected::Source,
    token: [u8; 16],
    nonce: Nonce,
    video: bool,
    ui: Arc<Until>,
    stop: watch::Sender<bool>,
    scope: RequestCancellation,
    view: StdMutex<Option<View>>,
    work: [Notify; 2],
}

impl Room {
    pub(super) fn new(
        source: connected::Source,
        video: bool,
        token: [u8; 16],
    ) -> Option<Arc<Self>> {
        let (stop, rx) = watch::channel(false);
        let ui = Arc::new(Until(AtomicU64::new(now().saturating_add(LEASE))));
        let scope = source
            .negative()
            .require_also(Arc::new(RequestCancellation::new(rx, None)))
            .require_also(ui.clone());
        if scope.is_cancelled() || token == [0; 16] {
            return None;
        }
        Some(Arc::new(Self {
            source,
            token,
            nonce: nonce()?,
            video,
            ui,
            stop,
            scope,
            view: StdMutex::default(),
            work: [Notify::new(), Notify::new()],
        }))
    }

    pub(super) fn token(&self) -> [u8; 16] {
        self.token
    }
    pub(super) fn source(&self) -> &connected::Source {
        &self.source
    }
    pub(super) fn live(&self) -> bool {
        !self.scope.is_cancelled()
    }
    pub(super) fn end(&self) {
        self.stop.send_replace(true);
    }

    pub(super) fn accepts(&self, source: &connected::Source, wire: &[u8]) -> Option<OwnerBodyId> {
        if !self.live() || !self.source.same_voice_row(source) {
            return None;
        }
        Some(self.view.lock().ok()?.as_ref()?.incoming(wire, now())?.1)
    }

    pub(super) fn respond(
        &self,
        source: &connected::Source,
        peer: DeviceId,
        admission: OwnerBodyId,
        wire: &[u8],
        trust: &RequestCancellation,
        selected: &NativeVoicePair,
    ) -> Option<(Vec<u8>, RequestCancellation)> {
        if !self.live() || !self.source.same_voice_row(source) || trust.is_cancelled() {
            return None;
        }
        if !selected.endpoints().contains(&(peer, admission)) {
            return None;
        }
        let mut state = self.view.lock().ok()?;
        let view = state.as_mut()?;
        let at = now();
        if view.incoming(wire, at)? != (peer, admission)
            || !selected.endpoints().contains(&view.me.id)
            || view.stamp != stamp(source.channel(), selected)
        {
            return None;
        }
        let reply = view.answer((peer, admission), wire, at)?;
        #[cfg(test)]
        eprintln!("native room: replying");
        if !self.live() || trust.is_cancelled() {
            return None;
        }
        Some((reply, self.scope.clone()))
    }

    // One snapshot queues at most one probe, never an unbounded per-member
    // task. The holder list is only a scheduling hint. The exchange verifies
    // the real lease and fresh governing roster before and after the request.
    fn queue(&self, view: &mut View, roster: &NativeTextRoster, at: u64) -> Option<()> {
        let holders = self.source.copy_holders()?;
        #[cfg(test)]
        if holders.is_empty() {
            eprintln!("native room: awaiting holder");
        }
        let locked = view.locked(at);
        let current = view.cohort(at);
        let (id, lane) = view.pick(&current, locked, at, |id| {
            holders.iter().any(|h| h.admission == *id.1.as_bytes())
        })?;
        let target = view.candidates.iter_mut().find(|entry| entry.id == id)?;
        let attempt = NativeVoiceAttempt::begin(
            self.scope.clone(),
            self.source.channel(),
            roster,
            id.0,
            id.1,
        )?;
        target.probed = Some(at);
        target.hinted = false;
        view.queued[lane] = Some(Probe {
            id,
            wire: view.query(id, nonce()?),
            attempt,
        });
        view.running[lane] = Some(id);
        #[cfg(test)]
        eprintln!("native room: queued");
        self.work[lane].notify_one();
        Some(())
    }

    // Only an explicit UI poll, backed by a fresh roster on this installation,
    // renews room presence. A new governing selection drops all observations.
    pub(super) fn snapshot(&self, roster: &NativeTextRoster) -> Option<serde_json::Value> {
        if !self.live() || roster.pending_removal().is_some() {
            return None;
        }
        let mut locals = roster.members().iter().filter(|member| member.you);
        let own = locals.next()?;
        if locals.next().is_some() {
            return None;
        }
        let me = Join {
            id: (own.device_id(), own.admission),
            nonce: self.nonce,
            video: self.video,
        };
        let mut peers: Vec<_> = roster
            .members()
            .iter()
            .filter(|member| !member.you)
            .map(|member| (member.device_id(), member.admission))
            .collect();
        peers.sort_unstable_by_key(|entry| entry.0);
        let stamp = match peers.first() {
            Some(&(device, admission)) => stamp(
                self.source.channel(),
                &roster.voice_pair(device, admission)?,
            ),
            None => Vec::new(),
        };
        let mut state = self.view.lock().ok()?;
        if state.as_ref().is_none_or(|v| {
            v.stamp != stamp
                || v.me.id != me.id
                || !v
                    .candidates
                    .iter()
                    .map(|entry| entry.id)
                    .eq(peers.iter().copied())
        }) {
            *state = Some(View {
                stamp,
                me,
                candidates: peers.into_iter().map(Candidate::new).collect(),
                queued: [None, None],
                running: [None, None],
                occupied: None,
            });
        }
        let view = state.as_mut()?;
        let at = now();
        if !self.live() {
            return None;
        }
        self.ui.0.store(at.saturating_add(LEASE), Ordering::Release);
        let _ = self.queue(view, roster, at);
        let cohort = view.cohort(at);
        let members: Vec<_> = cohort
            .members
            .iter()
            .filter(|_| cohort.agreed)
            .map(|seen| {
                let join = seen.joined;
                serde_json::json!({
                    "peer": hex::encode(join.id.0.as_bytes()),
                    "admission": hex::encode(join.id.1.as_bytes()),
                    "video": join.video, "nonce": hex::encode(join.nonce),
                })
            })
            .collect();
        self.live()
            .then(|| serde_json::json!({"phase":"room","members":members,"full":cohort.full}))
    }

    pub(super) fn binding(
        &self,
        peer: DeviceId,
        admission: OwnerBodyId,
        other: Option<Endpoint>,
        video: bool,
    ) -> Option<[u8; 32]> {
        if !self.live() {
            return None;
        }
        let state = self.view.lock().ok()?;
        let view = state.as_ref()?;
        let current = view.cohort(now());
        (current.agreed
            && current
                .members
                .iter()
                .map(|s| s.joined.id)
                .eq(std::iter::once((peer, admission)).chain(other))
            && video == (self.video && current.members.iter().all(|s| s.joined.video)))
        .then_some(current.digest)
    }
}

/// Two bounded workers independent of the media driver. Neither an
/// unanswered request nor losing the UI can retain the entire roster budget.
pub(super) async fn drive<R: tauri::Runtime>(app: tauri::AppHandle<R>, room: Arc<Room>) {
    tokio::join!(worker(&app, &room, 0), worker(&app, &room, 1));
}

async fn worker<R: tauri::Runtime>(app: &tauri::AppHandle<R>, room: &Room, lane: usize) {
    let state = app.state::<AppState>();
    let mut stop = room.scope.clone();
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = room.work[lane].notified() => {}
        }
        let Some(probe) = room
            .view
            .lock()
            .ok()
            .and_then(|mut state| state.as_mut()?.queued[lane].take())
        else {
            continue;
        };
        let until = Arc::new(Until(AtomicU64::new(now().saturating_add(PROBE))));
        let exchange = voice_routes::exchange(
            &state,
            &room.source,
            std::slice::from_ref(&probe.attempt),
            probe.id,
            &probe.wire,
            until.clone(),
        );
        let reply = tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = until.revoked() => {
                #[cfg(test)]
                eprintln!("native room: probe timeout");
                Err(voice_routes::OFFLINE)
            },
            result = exchange => result,
        };
        #[cfg(test)]
        eprintln!(
            "native room: {}",
            match &reply {
                Ok(_) => "received",
                Err(e) if *e == membership::BUSY => "busy",
                Err(e) if *e == voice_routes::OFFLINE => "offline",
                Err(_) => "stale",
            }
        );
        let Ok(mut state) = room.view.lock() else {
            return;
        };
        if let Some(view) = state.as_mut() {
            if !probe.wire.starts_with(&view.stamp) || view.running[lane] != Some(probe.id) {
                continue;
            }
            view.running[lane] = None;
            let Ok(reply) = reply else { continue };
            if room.live() && until.authorized() {
                view.record(probe.id, &probe.wire, &reply, now());
                #[cfg(test)]
                eprintln!(
                    "native room: {}",
                    if view.cohort(now()).agreed {
                        "agreed"
                    } else {
                        "seeking"
                    }
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Endpoint {
        (
            DeviceId::from_bytes([n; 32]),
            OwnerBodyId::from_bytes([n + 10; 32]),
        )
    }

    fn participant(n: u8) -> View {
        View {
            stamp: vec![5; STAMP],
            me: Join {
                id: id(n),
                nonce: [n; 32],
                video: n != 4,
            },
            candidates: (1..=4)
                .filter(|i| *i != n)
                .map(|i| Candidate::new(id(i)))
                .collect(),
            queued: [None, None],
            running: [None, None],
            occupied: None,
        }
    }

    fn probe(a: &mut View, b: &mut View, at: u64) {
        let request = a.query(b.me.id, [1 + (at % 250) as u8; 32]);
        assert!(b.incoming(&request, at) == Some(a.me.id));
        let answer = b.answer(a.me.id, &request, at).unwrap();
        a.record(b.me.id, &request, &answer, at);
    }

    #[test]
    fn native_room_only_fresh_matched_challenges_can_report_presence() {
        let (mut a, mut b) = (participant(1), participant(2));
        let request = a.query(b.me.id, [7; 32]);
        assert!(b.incoming(&request, 0) == Some(a.me.id));
        for offset in [0, STAMP - 1, STAMP, STAMP + 64, QUERY - 65] {
            let mut altered = request.clone();
            altered[offset] ^= 128;
            assert!(b.incoming(&altered, 0).is_none());
        }
        let reply = b.answer(a.me.id, &request, 0).unwrap();
        assert!(b.cohort(0).members.is_empty());
        assert!(b.incoming(&request, 1).is_none());
        let different = a.query(b.me.id, [8; 32]);
        a.record(b.me.id, &different, &reply, 0);
        assert!(a.cohort(0).members.is_empty());
        a.record(b.me.id, &request, &reply, 0);
        assert!(a.cohort(0).agreed);
        probe(&mut b, &mut a, 0);
        assert!(b.cohort(0).agreed);
        assert_eq!(a.cohort(0).digest, b.cohort(0).digest);
        assert!(a.cohort(LEASE).members.is_empty());
        a.stamp[0] ^= 1;
        a.record(b.me.id, &request, &reply, LEASE);
        assert!(a.cohort(LEASE).members.is_empty());
    }

    #[test]
    fn native_room_silent_discovery_does_not_starve_live_or_later_members() {
        let (mut a, mut b) = (participant(1), participant(2));
        probe(&mut a, &mut b, 0);
        let current = a.cohort(0);
        a.candidates[0].probed = Some(0);
        let (silent, lane) = a.pick(&current, false, 1_000, |_| true).unwrap();
        assert!(silent == id(3) && lane == 1);
        a.running[lane] = Some(silent);
        assert!(a.pick(&current, false, 4_000, |_| true) == Some((id(2), 0)));
        a.running[0] = Some(id(2));
        a.running[1] = None;
        a.candidates[1].probed = Some(1_000);
        assert!(a.pick(&current, false, 4_001, |_| true) == Some((id(4), 1)));
    }

    #[test]
    fn native_room_third_arrival_protects_incumbents_then_returns_to_a_pair() {
        let (mut a, mut b, mut c, mut d) = (
            participant(2),
            participant(3),
            participant(4),
            participant(1),
        );
        probe(&mut a, &mut b, 0);
        probe(&mut b, &mut a, 0);
        let original = a.cohort(0).digest;
        let pending = a.query(d.me.id, [77; 32]);
        let late = d.answer(a.me.id, &pending, 0).unwrap();
        for at in [1_000, 2_000, 3_000] {
            probe(&mut a, &mut c, at);
            probe(&mut c, &mut b, at);
            probe(&mut a, &mut b, at);
            probe(&mut b, &mut c, at);
            probe(&mut b, &mut a, at);
            probe(&mut c, &mut a, at);
        }
        assert!(a.locked(3_000) && b.locked(3_000) && c.locked(3_000));
        let trio = a.cohort(3_000).digest;
        assert_ne!(original, trio);
        assert_eq!(trio, c.cohort(3_000).digest);
        a.record(d.me.id, &pending, &late, 3_010);
        assert_eq!(a.cohort(3_010).digest, trio);
        probe(&mut d, &mut a, 4_000);
        assert!(!d.cohort(4_000).full);
        probe(&mut d, &mut c, 4_000);
        assert!(d.cohort(4_000).full);
        probe(&mut a, &mut b, 10_000);
        probe(&mut b, &mut a, 10_000);
        let after = 3_000 + LEASE;
        assert!(!a.cohort(after).agreed);
        probe(&mut a, &mut b, after);
        probe(&mut b, &mut a, after);
        assert!(a.cohort(after).agreed && b.cohort(after).agreed);
        assert_eq!(a.cohort(after).digest, original);
        b.me.nonce = [99; 32];
        probe(&mut a, &mut b, after + 1_000);
        assert_ne!(a.cohort(after + 1_000).digest, original);
    }
}
