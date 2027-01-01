//! Direct, mutually selected audio or video on a native row. Only the lower device
//! polls. Nothing received from a peer can create a local attempt.
use super::*;
use catcoms_app::store::{NativeVoiceAttempt, NativeVoicePair};
use catcoms_app::DeviceId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use std::time::Duration;

mod group;
mod lobby;
mod protocol;
mod room;
mod session;
use protocol::{now, valid_sdp, Handshake};
use session::Session;

pub(super) const COMMANDS: &[&str] = &["native_voice_call"];
const BUSY: &str = "Voice busy.";
const ENDED: &str = "Voice ended.";
const INVALID: &str = "Invalid voice request.";

#[derive(Clone, PartialEq, Eq)]
struct Key {
    room: Option<[u8; 16]>,
    other: Option<(DeviceId, OwnerBodyId)>,
    video: bool,
    server: u64,
    context: [u8; 32],
    channel: u128,
    peer: DeviceId,
    admission: OwnerBodyId,
    // Renderer correlation only. The independent wire nonce is native.
    attempt: [u8; 16],
}

enum Action {
    Start,
    Poll,
    Offer(String),
    Answer(String),
    End,
}

fn parse(body: &InvokeBody) -> Result<(Key, usize, Action), &'static str> {
    let InvokeBody::Json(body) = body else {
        return Err(INVALID);
    };
    let fields = body.as_object().ok_or(INVALID)?;
    let text = |name: &str| fields.get(name).and_then(|v| v.as_str()).ok_or(INVALID);
    let channel = text("channel")?.parse::<u128>().map_err(|_| INVALID)?;
    // Absence is the original audio profile. Never silently downgrade
    // malformed or unsupported video consent to a microphone-only call.
    let video = match fields.get("video") {
        None => false,
        Some(v) if v.as_bool() == Some(true) => true,
        Some(_) => return Err(INVALID),
    };
    // Canonicalize the same three participants on both renderer legs.
    // Both commands carry the entire selection and share one attempt id.
    let other = if fields.contains_key("otherPeer") || fields.contains_key("otherAdmission") {
        Some((
            DeviceId::from_bytes(membership::decode_exact_hex(text("otherPeer")?)?),
            OwnerBodyId::from_bytes(membership::decode_exact_hex(text("otherAdmission")?)?),
        ))
    } else {
        None
    };
    let room = if fields.contains_key("room") {
        Some(membership::decode_exact_hex(text("room")?)?)
    } else {
        None
    };
    let mut key = Key {
        room,
        other,
        video,
        server: fields
            .get("server")
            .and_then(|n| n.as_u64())
            .ok_or(INVALID)?,
        context: membership::decode_exact_hex(text("expectedContext")?)?,
        channel,
        peer: DeviceId::from_bytes(membership::decode_exact_hex(text("peer")?)?),
        admission: OwnerBodyId::from_bytes(membership::decode_exact_hex(text("admission")?)?),
        attempt: membership::decode_exact_hex(text("attempt")?)?,
    };
    if room == Some([0; 16])
        || room == Some(key.attempt)
        || key.server == 0
        || key.context == [0; 32]
        || key.attempt == [0; 16]
        || channel.to_string() != text("channel")?
    {
        return Err(INVALID);
    }
    let action = match (
        text("action")?,
        fields.len()
            - usize::from(room.is_some())
            - usize::from(video)
            - 2 * usize::from(other.is_some()),
    ) {
        ("start", 7) => Action::Start,
        ("poll", 7) => Action::Poll,
        ("end", 7) => Action::End,
        (kind @ ("offer" | "answer"), 8) if valid_sdp(text("sdp")?, video) => {
            let sdp = text("sdp")?.to_owned();
            if kind == "offer" {
                Action::Offer(sdp)
            } else {
                Action::Answer(sdp)
            }
        }
        _ => return Err(INVALID),
    };
    let mut edge = 0;
    if let Some((peer, admission)) = key.other {
        if peer == key.peer || admission == key.admission {
            return Err(INVALID);
        }
        if peer < key.peer {
            key.other = Some((key.peer, key.admission));
            key.peer = peer;
            key.admission = admission;
            edge = 1;
        }
    }
    Ok((key, edge, action))
}

#[derive(Default)]
struct Slot {
    pending: Option<Key>,
    current: Option<Arc<Call>>,
}

pub(super) struct Calls {
    #[cfg(test)]
    pub(super) force_start_busy: std::sync::atomic::AtomicBool,
    slot: StdMutex<Slot>,
    joined: StdMutex<Option<lobby::Joined>>,
    presence: Arc<Semaphore>,
    room_driver: Arc<Semaphore>,
    // Never queue renderer-controlled SDP or wait behind a network turn.
    command: Arc<Semaphore>,
    driver: Arc<Semaphore>,
}
impl Default for Calls {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            force_start_busy: Default::default(),
            slot: StdMutex::new(Slot::default()),
            joined: StdMutex::default(),
            presence: Arc::new(Semaphore::new(1)),
            room_driver: Arc::new(Semaphore::new(1)),
            command: Arc::new(Semaphore::new(1)),
            driver: Arc::new(Semaphore::new(1)),
        }
    }
}

struct Call {
    // Pin the exact enrollments, including a restart on the same device.
    cohort: Option<[u8; 32]>,
    key: Key,
    source: connected::Source,
    attempts: Vec<NativeVoiceAttempt>,
    stop: RequestCancellation,
    handshake: Arc<StdMutex<Session>>,
}

impl Call {
    fn heartbeat(&self, calls: &Calls, peer: (DeviceId, OwnerBodyId)) {
        if self.stop.is_cancelled() {
            return;
        }
        if let (Some(digest), Some(token)) = (self.cohort, self.key.room) {
            if let Some(room) = calls
                .room()
                .filter(|room| room.token() == token && self.source.same_voice_row(room.source()))
            {
                room.heartbeat(peer, digest);
            }
        }
    }

    fn recheck(
        &self,
        roster: &catcoms_app::store::NativeTextRoster,
    ) -> Option<RequestCancellation> {
        for attempt in &self.attempts {
            attempt.recheck(self.key.channel, Some(roster))?;
        }
        Some(self.stop.clone())
    }

    fn end(&self) {
        for attempt in &self.attempts {
            attempt.end();
        }
    }

    fn live(&self) -> bool {
        !self.stop.is_cancelled() && self.handshake.lock().is_ok_and(|h| h.live(now()))
    }

    fn retire(&self, state: &AppState) {
        self.end();
        let mut slot = state
            .native_text
            .voice
            .slot
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot
            .current
            .as_ref()
            .is_some_and(|c| std::ptr::eq(c.as_ref(), self))
        {
            slot.current.take();
        }
    }
}

impl Calls {
    #[cfg(test)]
    pub(super) fn has_attempt(&self) -> bool {
        let slot = self.slot.lock().unwrap();
        slot.pending.is_some() || slot.current.is_some()
    }

    #[cfg(test)]
    pub(super) fn has_enrollment(&self) -> bool {
        self.joined.lock().unwrap().is_some()
    }

    fn current(&self) -> Option<Arc<Call>> {
        self.slot.lock().ok()?.current.clone()
    }

    fn end(&self, key: &Key) {
        let retired = {
            let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
            if slot.pending.as_ref() == Some(key) {
                slot.pending.take();
            }
            if slot.current.as_ref().is_some_and(|c| c.key == *key) {
                slot.current.take()
            } else {
                None
            }
        };
        if let Some(call) = retired {
            call.end();
        }
    }
}

pub(super) fn accepts(
    state: &AppState,
    source: &connected::Source,
    request: &catcoms_net::NativeChatMemberDependencyIncoming,
) -> Option<OwnerBodyId> {
    let (_, wire) = request.current_data()?;
    let calls = &state.native_text.voice;
    if let Some(id) = calls.room().and_then(|room| room.accepts(source, wire)) {
        return Some(id);
    }
    let call = calls.current()?;
    if !calls.permits(&call, source)
        || !call.source.same_voice_row(source)
        || call.stop.is_cancelled()
    {
        return None;
    }
    let h = call.handshake.lock().ok()?;
    let at = now();
    if h.accepts(0, at, wire) {
        return Some(call.key.admission);
    }
    let (_, admission) = call.key.other?;
    h.accepts(1, at, wire).then_some(admission)
}

/// Keep the live deadline through the actual transport write without
/// retaining SDP. A successful UI poll can renew it during a member turn.
#[derive(Debug)]
struct Deadline(std::sync::Weak<StdMutex<Session>>);
impl Deadline {
    fn remaining(&self) -> u64 {
        self.0
            .upgrade()
            .and_then(|h| h.lock().ok().map(|h| h.remaining(now())))
            .unwrap_or(0)
    }
}
#[async_trait::async_trait]
impl catcoms_rt::RequestAuthority for Deadline {
    fn authorized(&self) -> bool {
        self.remaining() > 0
    }
    async fn revoked(&self) {
        loop {
            let ms = self.remaining();
            if ms == 0 {
                return;
            }
            SystemClock.sleep(Duration::from_millis(ms)).await;
        }
    }
}

/// Invoked only after the original carrier and authenticated member grant
/// have been checked. Consume the fresh selection from the same paid
/// opening turn, with no suspension or second trip through its FIFO.
/// The returned scope still gates the lower write.
pub(super) fn receive(
    state: &AppState,
    source: &connected::Source,
    peer: DeviceId,
    admission: OwnerBodyId,
    wire: &[u8],
    trust: &RequestCancellation,
    selected: &NativeVoicePair,
) -> Option<(Vec<u8>, RequestCancellation)> {
    let calls = &state.native_text.voice;
    if let Some(room) = calls
        .room()
        .filter(|room| room.accepts(source, wire) == Some(admission))
    {
        return room.respond(source, peer, admission, wire, trust, selected);
    }
    let call = calls.current()?;
    if !calls.permits(&call, source) || !call.source.same_voice_row(source) || !call.live() {
        return None;
    }
    let edge = call
        .attempts
        .iter()
        .position(|a| a.matches_peer(peer, admission))?;
    // Both legs were captured together. Any governing edit changes the
    // exact tip and a pending Remove prevents opening *either* leg.
    call.attempts[edge].recheck_pair(source.channel(), selected)?;
    let scope = call.stop.clone();
    let mut h = call.handshake.lock().ok()?;
    if trust.is_cancelled() || scope.is_cancelled() {
        return None;
    }
    let reply = h.respond(edge, now(), wire)?;
    // A hello without the local nonce echo does not count as a heartbeat.
    let confirmed = match &*h {
        Session::Pair(h) => h.peer_nonce().is_some(),
        Session::Group(g) => g.confirmed_edge(edge),
    };
    drop(h);
    if confirmed {
        call.heartbeat(calls, (peer, admission));
    }
    Some((
        reply,
        scope.require_also(Arc::new(Deadline(Arc::downgrade(&call.handshake)))),
    ))
}

fn capture(
    state: &AppState,
    server: u64,
    context: [u8; 32],
    channel: u128,
) -> Result<connected::Source, &'static str> {
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if ui_session_closed(state) || state.native_text.sources.is_closing_cached() {
        return Err(ENDED);
    }
    let target = state.native_text.ui_state.original_target().ok_or(ENDED)?;
    let account = keep_session::current(state, generation).ok_or(ENDED)?;
    let mut payment = Some(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
    let table = state.servers.try_lock().map_err(|_| BUSY)?;
    let row = table.native(&server).ok_or(ENDED)?;
    if row.data().request != context || row.data().channel != channel {
        return Err(ENDED);
    }
    connected::Source::for_installed(generation, &target, row, account, &mut payment).ok_or(ENDED)
}

fn refusal(error: &'static str) -> &'static str {
    if error == membership::BUSY {
        BUSY
    } else {
        ENDED
    }
}

// Preparation is private. A Busy result must never publish a nonce.
async fn start(
    state: &AppState,
    source: connected::Source,
    key: &Key,
) -> Result<(Arc<Call>, Option<OwnedSemaphorePermit>, voice_routes::Turn), &'static str> {
    let calls = &state.native_text.voice;
    let cohort = calls.binding(key, &source)?;
    // Take the cancellation scope before the first suspension. A later
    // return to the same devices must not revive this attempt. Both send
    // and reply paths carry call.stop through transport admission.
    let view_scope = match (cohort, key.room) {
        (Some(view), Some(token)) => Some(
            calls
                .room()
                .filter(|r| r.token() == token && r.source().same_voice_row(&source))
                .and_then(|r| r.authority(view))
                .ok_or(ENDED)?,
        ),
        (None, None) => None,
        _ => return Err(ENDED),
    };
    let driver = calls.driver.clone().try_acquire_owned().map_err(|_| BUSY)?;
    let (roster, turn) = voice_routes::roster(state, &source)
        .await
        .map_err(refusal)?;
    let pair = roster.voice_pair(key.peer, key.admission).ok_or(ENDED)?;
    // Endpoints may survive a governing edit. Presence must have been
    // established under this exact profile, tip, epoch and channel.
    if cohort.is_some()
        && !calls
            .room()
            .is_some_and(|room| room.matches_selection(&pair))
    {
        return Err(ENDED);
    }
    let attempt = NativeVoiceAttempt::begin(
        source.negative(),
        key.channel,
        &roster,
        key.peer,
        key.admission,
    )
    .ok_or(ENDED)?;
    let mut stop = attempt.recheck(key.channel, Some(&roster)).ok_or(ENDED)?;
    if let Some(scope) = view_scope {
        stop = stop.require_also(Arc::new(scope));
        if stop.is_cancelled() {
            return Err(ENDED);
        }
    }
    let mut nonce = [0; 32];
    OsCryptoRng.fill_bytes(&mut nonce);
    if nonce == [0; 32] {
        return Err(ENDED);
    }
    let mut attempts = vec![attempt];
    let (mut handshake, stop) = if let Some((peer, admission)) = key.other {
        let next = roster.voice_pair(peer, admission).ok_or(ENDED)?;
        let additional =
            NativeVoiceAttempt::begin(source.negative(), key.channel, &roster, peer, admission)
                .ok_or(ENDED)?;
        let joint = stop.require_also(Arc::new(
            additional
                .recheck(key.channel, Some(&roster))
                .ok_or(ENDED)?,
        ));
        attempts.push(additional);
        let group = group::Group::new(
            key.channel,
            [(key.peer, key.admission), (peer, admission)],
            [pair, next],
            nonce,
            now(),
            key.video,
        )
        .ok_or(ENDED)?;
        (Session::Group(Box::new(group)), joint)
    } else {
        (
            Session::Pair(Handshake::new(
                key.channel,
                key.peer,
                &pair,
                nonce,
                now(),
                key.video,
            )),
            stop,
        )
    };
    if let Some(view) = cohort {
        match &mut handshake {
            Session::Pair(h) => h.bind_room(view),
            Session::Group(g) => g.bind_room(view),
        }
    }
    let call = Arc::new(Call {
        cohort,
        key: key.clone(),
        source,
        attempts,
        stop,
        handshake: Arc::new(StdMutex::new(handshake)),
    });
    Ok((call, Some(driver), turn))
}

async fn drive<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    call: Arc<Call>,
    _permit: OwnedSemaphorePermit,
) {
    let state = app.state::<AppState>();
    let first = drive_edge(&state, &call, 0, (call.key.peer, call.key.admission));
    // Independent response windows. Losing either leg retires the whole
    // session, including the other in-flight network request.
    if let Some(other) = call.key.other {
        tokio::select! {
            _=first=>{},
            _=drive_edge(&state,&call,1,other)=>{},
        }
    } else {
        first.await
    }
    call.retire(&state);
}

async fn drive_edge(state: &AppState, call: &Call, edge: usize, peer: (DeviceId, OwnerBodyId)) {
    let mut stop = call.stop.clone();
    while call.live() && state.native_text.voice.permits(call, &call.source) {
        let request = call
            .handshake
            .lock()
            .ok()
            .and_then(|mut h| h.request(edge, now()));
        if let Some(request) = request {
            let exchange = voice_routes::exchange(
                state,
                &call.source,
                &call.attempts,
                peer,
                &request,
                Arc::new(
                    call.stop
                        .clone()
                        .require_also(Arc::new(Deadline(Arc::downgrade(&call.handshake)))),
                ),
            );
            let result = tokio::select! {
                biased;
                _=stop.cancelled()=>break,
                _=SystemClock.sleep(Duration::from_secs(6))=>Err(voice_routes::OFFLINE),
                result=exchange=>result,
            };
            match result {
                Ok(reply) => {
                    let Ok(mut h) = call.handshake.lock() else {
                        break;
                    };
                    // Revocation may have raced a completed network read or
                    // the post-response roster check. Do not advance stale SDP.
                    if call.stop.is_cancelled() || !h.accept(edge, now(), &reply) {
                        break;
                    }
                    drop(h);
                    call.heartbeat(&state.native_text.voice, peer);
                }
                Err(voice_routes::OFFLINE | membership::BUSY) => {}
                Err(_) => break,
            }
        }
        tokio::select! {
            _=stop.cancelled()=>break,
            _=SystemClock.sleep(Duration::from_millis(900))=>{}
        }
    }
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(INVALID);
        return true;
    }
    if matches!(invoke.message.payload(),InvokeBody::Json(body) if matches!(body.get("action").and_then(|v|v.as_str()),Some("room"|"leave")))
    {
        return lobby::route(invoke, spawn);
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let (key, edge, action) = match parse(invoke.message.payload()) {
        Ok(v) => v,
        Err(_) => {
            invoke.resolver.reject(INVALID);
            return true;
        }
    };
    let state = app.state::<AppState>();
    let calls = &state.native_text.voice;
    // End must overtake a parked roster read or a still-unpolled start.
    if matches!(action, Action::End) {
        calls.end(&key);
        invoke
            .resolver
            .resolve(serde_json::json!({"phase":"ended"}));
        return true;
    }
    let admitted = (|| {
        let permit = calls
            .command
            .clone()
            .try_acquire_owned()
            .map_err(|_| BUSY)?;
        let source = if matches!(action, Action::Start)
            && !(key.other.is_some() && calls.current().is_some_and(|c| c.key == key))
        {
            let source = capture(&state, key.server, key.context, key.channel)?;
            let mut slot = calls.slot.lock().map_err(|_| ENDED)?;
            if slot.current.is_some() {
                return Err(BUSY);
            }
            slot.pending = Some(key.clone());
            Some(source)
        } else {
            None
        };
        Ok((permit, source))
    })();
    let (permit, source) = match admitted {
        Ok(v) => v,
        Err(e) => {
            invoke.resolver.reject(e);
            return true;
        }
    };
    let resolver = invoke.resolver;
    drop(state);
    spawn(Box::pin(async move {
        let _permit = permit;
        let state = app.state::<AppState>();
        let starting = source.is_some();
        let result = async {
            let (call, driver, turn) = if let Some(source) = source {
                start(&state, source, &key).await?
            } else {
                let call = state
                    .native_text
                    .voice
                    .current()
                    .filter(|c| c.key == key && c.live())
                    .ok_or(ENDED)?;
                let (roster, turn) = match voice_routes::roster(&state, &call.source).await {
                    Ok(v) => v,
                    Err(membership::BUSY) => return Err(BUSY),
                    Err(_) => {
                        call.retire(&state);
                        return Err(ENDED);
                    }
                };
                call.recheck(&roster).ok_or(ENDED)?;
                (call, None, turn)
            };
            #[cfg(test)]
            if starting
                && state
                    .native_text
                    .voice
                    .force_start_busy
                    .swap(false, Ordering::SeqCst)
            {
                let slot = state.native_text.voice.slot.lock().unwrap();
                assert!(slot.current.is_none() && slot.pending.as_ref() == Some(&key));
                return Err(BUSY);
            }
            let commit = state
                .ui_session_commit
                .clone()
                .try_lock_owned()
                .map_err(|_| BUSY)?;
            let store = state.store.try_lock().map_err(|_| BUSY)?;
            let table = state.servers.try_lock().map_err(|_| BUSY)?;
            if !state.native_text.voice.permits(&call, &call.source)
                || !call.source.still_installed(&state, &store, &table)
                || call.stop.is_cancelled()
            {
                return Err(ENDED);
            }
            let mut handshake = call.handshake.lock().map_err(|_| ENDED)?;
            let body = handshake.ui(edge, now(), action)?;
            if call.stop.is_cancelled() {
                return Err(ENDED);
            }
            drop(handshake);
            if starting {
                // End can overtake any await in preparation. Check ownership
                // again with the slot locked, after all fallible UI work.
                let mut slot = state.native_text.voice.slot.lock().map_err(|_| ENDED)?;
                if slot.pending.as_ref() != Some(&key)
                    || slot.current.is_some()
                    || call.stop.is_cancelled()
                {
                    return Err(ENDED);
                }
                slot.pending = None;
                slot.current = Some(call.clone());
            }
            drop(turn);
            Ok((body, commit, store, table, call, driver))
        }
        .await;
        match result {
            Ok((body, commit, store, table, call, driver)) => {
                resolver.resolve(body);
                drop((table, store, commit));
                if let Some(driver) = driver {
                    drop(tauri::async_runtime::spawn(drive(
                        app.clone(),
                        call,
                        driver,
                    )));
                }
            }
            Err(reason) => {
                if starting || reason == ENDED {
                    state.native_text.voice.end(&key);
                }
                resolver.reject(reason)
            }
        }
    }));
    true
}
