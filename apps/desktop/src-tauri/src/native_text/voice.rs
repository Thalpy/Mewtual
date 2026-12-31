//! Direct, mutually selected audio or video on a native row. Only the lower device
//! polls. Nothing received from a peer can create a local attempt.
use super::*;
use catcoms_app::store::{NativeVoiceAttempt, NativeVoicePair};
use catcoms_crypto::DeviceId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use std::time::Duration;

mod protocol;
use protocol::{now, valid_sdp, Handshake};

pub(super) const COMMANDS: &[&str] = &["native_voice_call"];
const BUSY: &str = "Voice busy.";
const ENDED: &str = "Voice ended.";
const INVALID: &str = "Invalid voice request.";

#[derive(Clone, PartialEq, Eq)]
struct Key {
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

fn parse(body: &InvokeBody) -> Result<(Key, Action), &'static str> {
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
    let key = Key {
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
    if key.server == 0
        || key.context == [0; 32]
        || key.attempt == [0; 16]
        || channel.to_string() != text("channel")?
    {
        return Err(INVALID);
    }
    let action = match (text("action")?, fields.len() - usize::from(video)) {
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
    Ok((key, action))
}

#[derive(Default)]
struct Slot {
    pending: Option<Key>,
    current: Option<Arc<Call>>,
}

pub(super) struct Calls {
    slot: StdMutex<Slot>,
    // Never queue renderer-controlled SDP or wait behind a network turn.
    command: Arc<Semaphore>,
    driver: Arc<Semaphore>,
}
impl Default for Calls {
    fn default() -> Self {
        Self {
            slot: StdMutex::new(Slot::default()),
            command: Arc::new(Semaphore::new(1)),
            driver: Arc::new(Semaphore::new(1)),
        }
    }
}

struct Call {
    key: Key,
    source: connected::Source,
    attempt: NativeVoiceAttempt,
    stop: RequestCancellation,
    handshake: Arc<StdMutex<Handshake>>,
}

impl Call {
    fn live(&self) -> bool {
        !self.stop.is_cancelled() && self.handshake.lock().is_ok_and(|h| h.live(now()))
    }

    fn retire(&self, state: &AppState) {
        self.attempt.end();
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
            call.attempt.end();
        }
    }
}

pub(super) fn accepts(
    state: &AppState,
    source: &connected::Source,
    request: &catcoms_net::NativeChatMemberDependencyIncoming,
) -> Option<OwnerBodyId> {
    let call = state.native_text.voice.current()?;
    if !call.source.same_voice_row(source) || call.stop.is_cancelled() {
        return None;
    }
    let (_, wire) = request.current_data()?;
    let h = call.handshake.lock().ok()?;
    h.accepts(now(), wire).then_some(call.key.admission)
}

/// Keep the live deadline through the actual transport write without
/// retaining SDP. A successful UI poll can renew it during a member turn.
#[derive(Debug)]
struct Deadline(std::sync::Weak<StdMutex<Handshake>>);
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
/// have been checked. Reacquire membership before each response, including
/// heartbeat-only replies. The returned scope still gates the lower write.
pub(super) async fn receive(
    state: &AppState,
    source: &connected::Source,
    peer: DeviceId,
    admission: OwnerBodyId,
    wire: &[u8],
    trust: &RequestCancellation,
) -> Option<(Vec<u8>, RequestCancellation)> {
    let call = state.native_text.voice.current()?;
    if !call.source.same_voice_row(source)
        || !call.attempt.matches_peer(peer, admission)
        || !call.live()
    {
        return None;
    }
    let roster = match voice_routes::roster(state, source).await {
        Ok(v) => v,
        Err(membership::BUSY) => return None,
        Err(_) => {
            call.retire(state);
            return None;
        }
    };
    let scope = call.attempt.recheck(source.channel(), Some(&roster))?;
    let mut h = call.handshake.lock().ok()?;
    if trust.is_cancelled() || scope.is_cancelled() {
        return None;
    }
    let reply = h.respond(now(), wire)?;
    drop(h);
    Some((
        reply,
        scope.require_also(Arc::new(Deadline(Arc::downgrade(&call.handshake)))),
    ))
}

fn capture(state: &AppState, key: &Key) -> Result<connected::Source, &'static str> {
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if ui_session_closed(state) || state.native_text.sources.is_closing_cached() {
        return Err(ENDED);
    }
    let target = state.native_text.ui_state.original_target().ok_or(ENDED)?;
    let account = keep_session::current(state, generation).ok_or(ENDED)?;
    let mut payment = Some(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
    let table = state.servers.try_lock().map_err(|_| BUSY)?;
    let row = table.native(&key.server).ok_or(ENDED)?;
    if row.data().request != key.context || row.data().channel != key.channel {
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

async fn start<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: connected::Source,
    key: &Key,
) -> Result<Arc<Call>, &'static str> {
    let calls = &state.native_text.voice;
    let driver = calls.driver.clone().try_acquire_owned().map_err(|_| BUSY)?;
    let roster = voice_routes::roster(state, &source)
        .await
        .map_err(refusal)?;
    let pair = roster.voice_pair(key.peer, key.admission).ok_or(ENDED)?;
    let attempt = NativeVoiceAttempt::begin(
        source.negative(),
        key.channel,
        &roster,
        key.peer,
        key.admission,
    )
    .ok_or(ENDED)?;
    let stop = attempt.recheck(key.channel, Some(&roster)).ok_or(ENDED)?;
    let mut nonce = [0; 32];
    OsCryptoRng.fill_bytes(&mut nonce);
    if nonce == [0; 32] {
        return Err(ENDED);
    }
    let handshake = Handshake::new(key.channel, key.peer, &pair, nonce, now(), key.video);
    let call = Arc::new(Call {
        key: key.clone(),
        source,
        attempt,
        stop,
        handshake: Arc::new(StdMutex::new(handshake)),
    });
    {
        let mut slot = calls.slot.lock().map_err(|_| ENDED)?;
        if slot.pending.as_ref() != Some(key) || slot.current.is_some() || call.stop.is_cancelled()
        {
            return Err(ENDED);
        }
        slot.pending = None;
        slot.current = Some(call.clone());
    }
    drop(tauri::async_runtime::spawn(drive(
        app.clone(),
        call.clone(),
        driver,
    )));
    Ok(call)
}

async fn drive<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    call: Arc<Call>,
    _permit: OwnedSemaphorePermit,
) {
    let state = app.state::<AppState>();
    let mut stop = call.stop.clone();
    while call.live() {
        let request = call
            .handshake
            .lock()
            .ok()
            .and_then(|mut h| h.request(now()));
        if let Some(request) = request {
            let exchange = voice_routes::exchange(
                &state,
                &call.source,
                &call.attempt,
                call.key.peer,
                call.key.admission,
                &request,
                Arc::new(Deadline(Arc::downgrade(&call.handshake))),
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
                    if !h.accept(now(), &reply) {
                        break;
                    }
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
    call.retire(&state);
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(INVALID);
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let (key, action) = match parse(invoke.message.payload()) {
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
        let source = if matches!(action, Action::Start) {
            let source = capture(&state, &key)?;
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
            let call = if let Some(source) = source {
                start(&app, &state, source, &key).await?
            } else {
                let call = state
                    .native_text
                    .voice
                    .current()
                    .filter(|c| c.key == key && c.live())
                    .ok_or(ENDED)?;
                let roster = match voice_routes::roster(&state, &call.source).await {
                    Ok(v) => v,
                    Err(membership::BUSY) => return Err(BUSY),
                    Err(_) => {
                        call.retire(&state);
                        return Err(ENDED);
                    }
                };
                call.attempt
                    .recheck(key.channel, Some(&roster))
                    .ok_or(ENDED)?;
                call
            };
            let commit = state
                .ui_session_commit
                .clone()
                .try_lock_owned()
                .map_err(|_| BUSY)?;
            let store = state.store.try_lock().map_err(|_| BUSY)?;
            let table = state.servers.try_lock().map_err(|_| BUSY)?;
            if !call.source.still_installed(&state, &store, &table) || call.stop.is_cancelled() {
                return Err(ENDED);
            }
            let mut handshake = call.handshake.lock().map_err(|_| ENDED)?;
            let body = handshake.ui(now(), action)?;
            if call.stop.is_cancelled() {
                return Err(ENDED);
            }
            Ok((body, commit, store, table))
        }
        .await;
        match result {
            Ok((body, _commit, _store, _table)) => resolver.resolve(body),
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
