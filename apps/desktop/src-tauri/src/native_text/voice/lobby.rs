//! Local room enrollment is separate from a replaceable set of media links.
//! Joining an empty room cannot start a microphone or consume the media slot.
use super::*;

#[derive(Clone, PartialEq, Eq)]
struct Address {
    server: u64,
    context: [u8; 32],
    channel: u128,
    token: [u8; 16],
    video: bool,
}

fn parse_address(body: &InvokeBody) -> Result<(Address, bool), &'static str> {
    let InvokeBody::Json(body) = body else {
        return Err(INVALID);
    };
    let fields = body.as_object().ok_or(INVALID)?;
    let text = |key: &str| fields.get(key).and_then(|v| v.as_str()).ok_or(INVALID);
    let video = match fields.get("video") {
        None => false,
        Some(v) if v.as_bool() == Some(true) => true,
        _ => return Err(INVALID),
    };
    let leaving = match text("action")? {
        "room" => false,
        "leave" => true,
        _ => return Err(INVALID),
    };
    let channel = text("channel")?.parse::<u128>().map_err(|_| INVALID)?;
    let address = Address {
        server: fields
            .get("server")
            .and_then(|v| v.as_u64())
            .ok_or(INVALID)?,
        context: membership::decode_exact_hex(text("expectedContext")?)?,
        channel,
        token: membership::decode_exact_hex(text("attempt")?)?,
        video,
    };
    if fields.len() != 5 + usize::from(video)
        || channel.to_string() != text("channel")?
        || address.server == 0
        || address.context == [0; 32]
        || address.token == [0; 16]
    {
        return Err(INVALID);
    }
    Ok((address, leaving))
}

pub(super) struct Joined {
    address: Address,
    room: Arc<room::Room>,
}

impl Calls {
    pub(super) fn room(&self) -> Option<Arc<room::Room>> {
        self.joined
            .lock()
            .ok()?
            .as_ref()
            .map(|j| j.room.clone())
            .filter(|r| r.live())
    }

    // A renderer token never substitutes for the original mounted row or a
    // locally challenged, still-present set of remote devices.
    pub(super) fn permits(&self, call: &Call, source: &connected::Source) -> bool {
        self.binding(&call.key, source) == Ok(call.cohort)
    }

    pub(super) fn binding(
        &self,
        key: &Key,
        source: &connected::Source,
    ) -> Result<Option<[u8; 32]>, &'static str> {
        match (self.room(), key.room) {
            (Some(room), Some(token))
                if room.token() == token && room.source().same_voice_row(source) =>
            {
                room.binding(key.peer, key.admission, key.other, key.video)
                    .map(Some)
                    .ok_or(ENDED)
            }
            (None, None) => Ok(None),
            _ => Err(ENDED),
        }
    }

    fn leave(&self, address: &Address) {
        let removed = {
            let Ok(mut joined) = self.joined.lock() else {
                return;
            };
            if joined.as_ref().is_some_and(|j| j.address == *address) {
                joined.take()
            } else {
                None
            }
        };
        if let Some(joined) = removed {
            joined.room.end();
            if let Some(call) = self.current().filter(|c| c.key.room == Some(address.token)) {
                self.end(&call.key);
            }
        }
    }
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    let (address, leaving) = match parse_address(invoke.message.payload()) {
        Ok(v) => v,
        Err(_) => {
            invoke.resolver.reject(INVALID);
            return true;
        }
    };
    let app = invoke.message.webview_ref().app_handle().clone();
    let state = app.state::<AppState>();
    let calls = &state.native_text.voice;
    if leaving {
        calls.leave(&address);
        invoke
            .resolver
            .resolve(serde_json::json!({"phase":"ended"}));
        return true;
    }
    // Publish ownership synchronously so Leave can overtake an unpolled
    // command. No discovery targets exist until the first roster read.
    let admitted = (|| {
        let permit = calls
            .presence
            .clone()
            .try_acquire_owned()
            .map_err(|_| BUSY)?;
        let mut slot = calls.joined.try_lock().map_err(|_| BUSY)?;
        if let Some(j) = slot.as_ref().filter(|j| j.room.live()) {
            if j.address != address {
                return Err(BUSY);
            }
            return Ok((permit, j.room.clone()));
        }
        if calls.current().is_some() {
            return Err(BUSY);
        }
        // A burst of join/leave commands cannot queue unpolled background workers.
        let driver = calls
            .room_driver
            .clone()
            .try_acquire_owned()
            .map_err(|_| BUSY)?;
        let source = capture(&state, address.server, address.context, address.channel)?;
        let room = room::Room::new(source, address.video, address.token).ok_or(ENDED)?;
        *slot = Some(Joined {
            address: address.clone(),
            room: room.clone(),
        });
        let owner = app.clone();
        let original = room.clone();
        drop(tauri::async_runtime::spawn(async move {
            let _driver = driver;
            room::drive(owner.clone(), original.clone()).await;
            // Even when the window disappears without Leave, release the
            // original Source and its paid row metadata on expiry.
            original.end();
            let state = owner.state::<AppState>();
            let calls = &state.native_text.voice;
            let mut slot = calls.joined.lock().unwrap_or_else(|e| e.into_inner());
            if slot
                .as_ref()
                .is_some_and(|j| Arc::ptr_eq(&j.room, &original))
            {
                slot.take();
            }
        }));
        Ok((permit, room))
    })();
    let (permit, room) = match admitted {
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
        let result = async {
            let (roster, _turn) = voice_routes::roster(&state, room.source())
                .await
                .map_err(refusal)?;
            let commit = state
                .ui_session_commit
                .clone()
                .try_lock_owned()
                .map_err(|_| BUSY)?;
            let store = state.store.try_lock().map_err(|_| BUSY)?;
            let table = state.servers.try_lock().map_err(|_| BUSY)?;
            if !room.source().still_installed(&state, &store, &table) || !room.live() {
                return Err(ENDED);
            }
            let value = room.snapshot(&roster).ok_or(ENDED)?;
            if !room.live() {
                return Err(ENDED);
            }
            Ok((value, commit, store, table))
        }
        .await;
        match result {
            Ok((value, _commit, _store, _table)) => resolver.resolve(value),
            Err(e) => {
                if e == ENDED {
                    room.end();
                }
                resolver.reject(e)
            }
        }
    }));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_voice_room_is_a_channel_action_not_a_device_invitation() {
        let base = json!({"server":1,"channel":"1","expectedContext":"11".repeat(32),
            "attempt":"22".repeat(16),"action":"room"});
        let (address, leaving) = parse_address(&InvokeBody::Json(base.clone())).unwrap();
        assert!(!leaving && !address.video);
        for (name, value) in [
            ("action", json!("start")),
            ("attempt", json!("00".repeat(16))),
            ("channel", json!("01")),
            ("video", json!(false)),
            ("peer", json!("33".repeat(32))),
            ("sdp", json!("v=0")),
        ] {
            let mut bad = base.clone();
            bad[name] = value;
            assert!(parse_address(&InvokeBody::Json(bad)).is_err());
        }
        let mut video = base;
        video["video"] = json!(true);
        video["action"] = json!("leave");
        let (other, leaving) = parse_address(&InvokeBody::Json(video)).unwrap();
        assert!(leaving && other.video && other != address);
    }

    #[test]
    fn native_voice_room_media_token_is_separate_from_the_attempt() {
        let mut body = json!({"server":1,"channel":"1","expectedContext":"11".repeat(32),
            "attempt":"22".repeat(16),"action":"start","peer":"33".repeat(32),
            "admission":"44".repeat(32),"room":"55".repeat(16)});
        let (key, _, _) = parse(&InvokeBody::Json(body.clone())).unwrap();
        assert_eq!(key.room, Some([0x55; 16]));
        for token in ["00".repeat(16), "22".repeat(16), "01".repeat(17)] {
            body["room"] = json!(token);
            assert!(parse(&InvokeBody::Json(body.clone())).is_err());
        }
    }
}
