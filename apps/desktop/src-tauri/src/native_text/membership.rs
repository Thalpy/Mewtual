//! Inspect and remove exact published admissions through the native row.
use super::*;
use catcoms_app::store::{
    NativeTextFounderRouteGesture, NativeTextInvitePacketData, NativeTextJoinedContactConsent,
    MAX_NATIVE_TEXT_INVITE_PACKET_BYTES,
};
use catcoms_replication::chat::owner_facts::OwnerFactId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use catcoms_sync::V2_MEMBER_CONTACT_BYTES;
use std::{net::IpAddr, time::Duration};
use tauri::ipc::InvokeResponseBody;
use zeroize::Zeroizing;

mod review;
mod review_decision;

pub(super) const BUSY: &str = "Chat membership is busy. Retry the request.";
const FAILED: &str = "Chat membership is unavailable for this conversation.";
const CONTACT_PREPARATION_WAIT: Duration = Duration::from_secs(5);
const CONTACT_PREPARATION_RETRY: Duration = Duration::from_millis(100);
const MEMBERSHIP_REPLY_WAIT: Duration = Duration::from_secs(2);
const CONTACT_REPLY_EXPIRED: &str = "Couldn't return the contact. Try sharing it again.";
const CONNECT_REPLY_EXPIRED: &str = "The contact connected. The app couldn't show the result.";
const REMOVE_REPLY_EXPIRED: &str = "The removal was saved. Refresh the member list to confirm.";
const LIST_REPLY_EXPIRED: &str = "Couldn't show the member list. Refresh to try again.";
const REVIEW_REPLY_EXPIRED: &str =
    "The check finished. Refresh Held posts to see any saved results.";
pub(super) const COMMANDS: &[&str] = &[
    "get_native_chat_members",
    "remove_native_chat_member",
    "share_native_chat_contact",
    "connect_native_chat_contact",
    "forget_native_chat_contacts",
    "check_native_chat_removed_posts",
    "decide_native_chat_held_post",
    "remember_native_chat_founder_route",
    "forget_native_chat_founder_route",
];
const LIST: &str = COMMANDS[0];
const REMOVE: &str = COMMANDS[1];
const SHARE: &str = COMMANDS[2];
const CONNECT: &str = COMMANDS[3];
const FORGET: &str = COMMANDS[4];
const REVIEW: &str = COMMANDS[5];
const DECIDE: &str = COMMANDS[6];
const REMEMBER_FOUNDER: &str = COMMANDS[7];
const FORGET_FOUNDER: &str = COMMANDS[8];
const FOUNDER_FAILED: &str = "Could not save the founder's address. Use the original invitation and an address your device can connect to directly.";

enum Operation {
    List,
    Remove(OwnerBodyId),
    Share,
    Connect([u8; V2_MEMBER_CONTACT_BYTES], IpAddr, bool),
    Forget,
    RememberFounder(Zeroizing<Vec<u8>>, IpAddr),
    ForgetFounder,
    Review {
        admission: OwnerFactId,
        contact: [u8; V2_MEMBER_CONTACT_BYTES],
        deadline: review::Deadline,
    },
    Decide(review_decision::Input),
}

pub(super) fn handles(command: &str) -> bool {
    COMMANDS.contains(&command)
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(FAILED);
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let captured = (|| {
        let state = app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        if ui_session_closed(&state) || state.native_text.sources.is_closing_cached() {
            return Err(listing::STALE);
        }
        let target = state
            .native_text
            .ui_state
            .original_target()
            .ok_or(listing::STALE)?;
        let account = keep_session::current(&state, generation).ok_or(listing::STALE)?;
        let command = invoke.message.command();
        // These requests wait on a peer between short local turns. Keep
        // the ordinary slot available for chat and a concurrent Forget.
        let lane = match command {
            REVIEW => &state.native_text.removed_post_checks,
            REMEMBER_FOUNDER => &state.native_text.founder_route_requests,
            _ => &state.native_text.inflight,
        };
        let permit = lane.clone().try_acquire_owned().map_err(|_| BUSY)?;
        let mut source_payment = Some(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
        let founder_packet_payment = (command == REMEMBER_FOUNDER)
            .then(|| state.native_text.ui_budget.prepare().map_err(|_| BUSY))
            .transpose()?;
        let (server, context, operation) = parse(command, invoke.message.payload())?;
        let table = state.servers.try_lock().map_err(|_| BUSY)?;
        let row = table.native(&server).ok_or(listing::STALE)?;
        if row.data().request != context {
            return Err(listing::STALE);
        }
        let founder = matches!(
            &row.data().selection,
            server_table::NativeSelection::Founder(_)
        );
        if (!founder
            && matches!(
                operation,
                Operation::Remove(_) | Operation::Review { .. } | Operation::Decide(_)
            ))
            || (founder
                && matches!(
                    operation,
                    Operation::Connect(..)
                        | Operation::Forget
                        | Operation::RememberFounder(..)
                        | Operation::ForgetFounder
                ))
        {
            return Err(FAILED);
        }
        if let Operation::Decide(decision) = &operation {
            if decision.channel != row.data().channel {
                return Err(listing::STALE);
            }
        }
        let consent = match (&operation, &row.data().selection) {
            (Operation::Connect(_, _, true), server_table::NativeSelection::Joined(selection)) => {
                Some(selection.capture_contact_consent().map_err(|_| BUSY)?)
            }
            _ => None,
        };
        let founder_gesture = match (&operation, &row.data().selection) {
            (Operation::RememberFounder(..), server_table::NativeSelection::Joined(selection)) => {
                Some(
                    selection
                        .capture_founder_route_gesture()
                        .map_err(|_| BUSY)?,
                )
            }
            _ => None,
        };
        let source = connected::Source::for_installed(
            generation,
            &target,
            row,
            account,
            &mut source_payment,
        )
        .ok_or(listing::STALE)?;
        Ok((
            source,
            operation,
            founder,
            consent,
            founder_gesture,
            permit,
            founder_packet_payment,
        ))
    })();
    let (source, operation, founder, consent, founder_gesture, permit, founder_packet_payment) =
        match captured {
            Ok(value) => value,
            Err(error) => {
                #[cfg(test)]
                if error == BUSY
                    && matches!(invoke.message.command(), SHARE | CONNECT | LIST | REVIEW)
                {
                    eprintln!("{} was busy at native admission", invoke.message.command());
                }
                invoke.resolver.reject(error);
                return true;
            }
        };
    let resolver = invoke.resolver;
    drop(invoke.message);
    spawn(Box::pin(async move {
        let _permit = permit;
        let _founder_packet_payment = founder_packet_payment;
        let state = app.state::<AppState>();
        let founder_share = founder && matches!(operation, Operation::Share);
        let reply_expiry = match &operation {
            Operation::Share => Some(CONTACT_REPLY_EXPIRED),
            Operation::Connect(..) => Some(CONNECT_REPLY_EXPIRED),
            Operation::Remove(_) => Some(REMOVE_REPLY_EXPIRED),
            Operation::List => Some(LIST_REPLY_EXPIRED),
            Operation::Review { .. } => Some(REVIEW_REPLY_EXPIRED),
            _ => None,
        };
        #[cfg(test)]
        let read_command = match &operation {
            Operation::List => Some(LIST),
            Operation::Review { .. } => Some(REVIEW),
            _ => None,
        };
        #[cfg(test)]
        let probe = match &operation {
            Operation::Share => state.native_text.share_reply_probe.lock().unwrap().clone(),
            Operation::Connect(..) => state
                .native_text
                .connect_reply_probe
                .lock()
                .unwrap()
                .clone(),
            Operation::Remove(_) => state.native_text.remove_reply_probe.lock().unwrap().clone(),
            Operation::List => state.native_text.list_reply_probe.lock().unwrap().clone(),
            Operation::Review { .. } => {
                state.native_text.review_reply_probe.lock().unwrap().clone()
            }
            _ => None,
        };
        let result = perform(
            &state,
            &source,
            operation,
            founder,
            consent,
            founder_gesture,
        )
        .await;
        #[cfg(test)]
        if let (Some(command), Err(BUSY)) = (read_command, &result) {
            eprintln!("{command} was busy during its original membership work");
        }
        let result = match (result, reply_expiry) {
            (Ok(body), Some(expired)) => {
                #[cfg(test)]
                if let Some(probe) = &probe {
                    probe.record_body(body.0.as_bytes());
                    probe.ready.wait_once().await;
                }
                // The result already describes completed work. Wait for
                // the original UI with no row, metadata or key guard held.
                // Review performs no further requests in this reply wait.
                let mut stop = source.negative();
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => Err(listing::STALE),
                    _ = SystemClock.sleep(MEMBERSHIP_REPLY_WAIT) => {
                        #[cfg(test)]
                        if let Some(command) = read_command {
                            eprintln!("{command} exhausted the completed reply wait");
                        }
                        Err(expired)
                    },
                    result = async {
                        let commit = state.ui_session_commit.lock().await;
                        let store = state.store.lock().await;
                        let table = state.servers.lock();
                        #[cfg(test)]
                        let table = match &probe {
                            Some(probe) => probe.observe_table_wait(table).await,
                            None => table.await,
                        };
                        #[cfg(not(test))]
                        let table = table.await;
                        Ok((body, commit, store, table))
                    } => result,
                }
            }
            (result, _) => result.and_then(|body| {
                let commit = state.ui_session_commit.try_lock().map_err(|_| BUSY)?;
                let store = state.store.try_lock().map_err(|_| BUSY)?;
                let table = state.servers.try_lock().map_err(|_| BUSY)?;
                Ok((body, commit, store, table))
            }),
        };
        match result {
            Ok(((body, _roster), _commit, store, table))
                if source.still_installed(&state, &store, &table) =>
            {
                if founder_share {
                    source.mark_founder_archive_interest();
                }
                resolver.resolve(InvokeResponseBody::Json(body))
            }
            Ok(_) => resolver.reject(listing::STALE),
            Err(error) => resolver.reject(error),
        }
    }));
    true
}

async fn perform(
    state: &AppState,
    source: &connected::Source,
    operation: Operation,
    founder: bool,
    consent: Option<NativeTextJoinedContactConsent>,
    founder_gesture: Option<NativeTextFounderRouteGesture>,
) -> Result<(String, Option<catcoms_app::store::NativeTextRoster>), &'static str> {
    if let Operation::Review {
        admission,
        contact,
        deadline,
    } = &operation
    {
        // The main-window invocation captures this exact signed contact,
        // selected row and former Admission before scheduling any work.
        return review::check(state, source, *admission, *contact, deadline)
            .await
            .map(|body| (body, None));
    }
    if matches!(operation, Operation::Share) && !founder {
        return share_contact(state, source).await.map(|body| (body, None));
    }
    let negative = source.negative();
    let local = source
        .member_work()
        .foreground(negative.clone())
        .await
        .ok_or(listing::STALE)?;
    if founder {
        let prepared = source.capture(state).await.ok_or(listing::STALE)?;
        let channel = source.channel();
        return tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            match operation {
                Operation::List => encode(prepared.governed_roster(&negative).map_err(refusal)?),
                Operation::Share => {
                    let card = prepared
                        .sign_founder_contact(channel, &negative)
                        .map_err(refusal)?;
                    serde_json::to_string(&hex::encode(card))
                        .map(|body| (body, None))
                        .map_err(|_| FAILED)
                }
                Operation::Remove(target) => {
                    prepared
                        .remove_governed_admission(target, &negative)
                        .map_err(refusal)?;
                    Ok(("null".into(), None))
                }
                Operation::Decide(input) => {
                    review_decision::select(prepared, input, &negative).map(|body| (body, None))
                }
                _ => Err(FAILED),
            }
        })
        .await
        .map_err(|_| FAILED)?;
    }
    let (prepared, selection) =
        capture_joined_command(state, source)
            .await
            .inspect_err(|error| {
                if matches!(&operation, Operation::Connect(..)) {
                    note_connect_busy("capturing the row for the dial", error);
                }
            })?;
    if let Operation::RememberFounder(raw, host) = operation {
        let gesture = founder_gesture.ok_or(listing::STALE)?;
        let attempt = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            let invite = NativeTextInvitePacketData::decode(&raw).map_err(|_| FOUNDER_FAILED)?;
            prepared
                .prepare_remember_founder_route(&selection, &invite, host, gesture, negative)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FOUNDER_FAILED)??;
        #[cfg(test)]
        {
            let edge = state.native_text.founder_route_edge.lock().unwrap().take();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let proof = attempt
            .connect_for_approval(&state.endpoint_dials)
            .await
            .map_err(|_| FOUNDER_FAILED)?;
        let caller = source.negative();
        let local = source
            .member_work()
            .foreground(caller.clone())
            .await
            .ok_or(listing::STALE)?;
        let (prepared, selection) = capture_joined_command(state, source).await?;
        let commit = contact_commit(state, source, &caller)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .remember_founder_route(&selection, proof, &caller, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FOUNDER_FAILED)??;
        return Ok(("null".into(), None));
    }
    if matches!(operation, Operation::ForgetFounder) {
        let commit = contact_commit(state, source, &negative)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .forget_founder_route(&selection, &negative, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)??;
        return Ok(("null".into(), None));
    }
    if let Operation::Connect(raw, host, remember) = operation {
        let attempt = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared
                .prepare_member_contact(&selection, &raw, host, negative)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)?
        .inspect_err(|error| note_connect_busy("checking the contact for the dial", error))?;
        if remember {
            let proof = attempt
                .connect_for_contact_approval(&state.endpoint_dials, consent.ok_or(listing::STALE)?)
                .await
                .map_err(|_| FAILED)?;
            let caller = source.negative();
            let local = source
                .member_work()
                .foreground(caller.clone())
                .await
                .ok_or(listing::STALE)?;
            let (prepared, selection) =
                capture_joined_command(state, source)
                    .await
                    .inspect_err(|error| {
                        note_connect_busy("capturing the row after the dial", error)
                    })?;
            let commit = contact_commit(state, source, &caller)
                .inspect_err(|error| note_connect_busy("starting the approval save", error))?;
            tauri::async_runtime::spawn_blocking(move || {
                let (_local, _commit) = (local, commit);
                prepared
                    .remember_member_contact(&selection, raw, proof, &caller, &mut OsCryptoRng)
                    .map_err(refusal)
            })
            .await
            .map_err(|_| FAILED)?
            .inspect_err(|error| note_connect_busy("preparing the approval write", error))?;
        } else {
            attempt
                .connect(&state.endpoint_dials)
                .await
                .map_err(|_| FAILED)?;
        }
        return Ok(("null".into(), None));
    }
    if matches!(operation, Operation::Forget) {
        let commit = contact_commit(state, source, &negative)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .forget_member_contact_approvals(&selection, &negative, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)??;
        return Ok(("null".into(), None));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _local = local;
        match operation {
            Operation::List => encode(
                prepared
                    .governed_roster(&selection, &negative)
                    .map_err(refusal)?,
            ),
            _ => Err(FAILED),
        }
    })
    .await
    .map_err(|_| FAILED)?
}

async fn share_contact(
    state: &AppState,
    source: &connected::Source,
) -> Result<String, &'static str> {
    let mut stop = source.negative();
    let mut retry_until = None;
    loop {
        if stop.is_cancelled() {
            return Err(listing::STALE);
        }
        let capture = async {
            let local = source
                .member_work()
                .foreground(source.negative())
                .await
                .ok_or(listing::STALE)?;
            let (prepared, selection) = capture_joined_command(state, source).await?;
            Ok((local, prepared, selection))
        };
        let captured = match retry_until {
            Some(until) => {
                let now = SystemClock.monotonic_ms();
                if now >= until {
                    return Err(BUSY);
                }
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => return Err(listing::STALE),
                    _ = SystemClock.sleep(Duration::from_millis(until - now)) => return Err(BUSY),
                    captured = capture => captured,
                }
            }
            None => capture.await,
        };
        let result = match captured {
            Ok((local, prepared, selection)) => {
                if stop.is_cancelled() {
                    return Err(listing::STALE);
                }
                if retry_until.is_some_and(|until| SystemClock.monotonic_ms() >= until) {
                    return Err(BUSY);
                }
                let caller = source.negative();
                // Once admitted, this blocking attempt owns the row and
                // returns its actual result. The retry timer cannot abandon it.
                tauri::async_runtime::spawn_blocking(move || {
                    let _local = local;
                    let result = prepared
                        .sign_member_contact(&selection, &caller)
                        .map_err(refusal);
                    #[cfg(test)]
                    if matches!(result, Err(BUSY)) {
                        eprintln!("share contact was busy before signing");
                    }
                    result
                })
                .await
                .map_err(|_| FAILED)?
            }
            Err(error) => {
                #[cfg(test)]
                if error == BUSY {
                    eprintln!(
                        "share contact row {:p} was busy while capturing the original row",
                        Arc::as_ptr(source.member_work())
                    );
                }
                Err(error)
            }
        };
        match result {
            Ok(raw) => return serde_json::to_string(&hex::encode(raw)).map_err(|_| FAILED),
            Err(BUSY) => {}
            Err(error) => return Err(error),
        }
        // Both Busy paths precede first signature use. The old row permit
        // and preparation have dropped before the same IPC joins the FIFO again.
        let now = SystemClock.monotonic_ms();
        let until = *retry_until
            .get_or_insert_with(|| now.saturating_add(CONTACT_PREPARATION_WAIT.as_millis() as u64));
        #[cfg(test)]
        {
            let pause = state.native_text.share_prepare_busy.lock().unwrap().take();
            if let Some(pause) = pause {
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => return Err(listing::STALE),
                    _ = pause.wait_once() => {}
                }
            }
        }
        let delay = CONTACT_PREPARATION_RETRY.min(Duration::from_millis(until.saturating_sub(now)));
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Err(listing::STALE),
            _ = SystemClock.sleep(delay) => {}
        }
    }
}

fn note_connect_busy(_phase: &str, _error: &str) {
    #[cfg(test)]
    if _error == BUSY {
        eprintln!("connect contact was busy while {_phase}");
    }
}

fn contact_commit(
    state: &AppState,
    source: &connected::Source,
    caller: &RequestCancellation,
) -> Result<tokio::sync::OwnedMutexGuard<()>, &'static str> {
    // The row permit is already held. Never wait on the UI fence in this
    // order. A successful guard covers the entire physical save.
    let commit = state
        .ui_session_commit
        .clone()
        .try_lock_owned()
        .map_err(|_| BUSY)?;
    if state.ui_session_generation.load(Ordering::SeqCst) != source.generation_data()
        || ui_session_closed(state)
        || state.native_text.sources.is_closing_cached()
        || caller.is_cancelled()
    {
        return Err(listing::STALE);
    }
    Ok(commit)
}

async fn capture_joined_command(
    state: &AppState,
    source: &connected::Source,
) -> Result<connected::JoinedPreparation, &'static str> {
    let captured = source
        .try_capture_joined(state)
        .await
        .map_err(joined_capture_refusal)?;
    // The preparation still owns the paid UI observation when the physical
    // metadata slot was busy. Don't ask it to enter a signing cut.
    if captured.0.is_capture_busy_cached() {
        return Err(BUSY);
    }
    Ok(captured)
}

fn joined_capture_refusal(error: connected::JoinedCaptureRefusal) -> &'static str {
    match error {
        connected::JoinedCaptureRefusal::TableBusy | connected::JoinedCaptureRefusal::Busy => BUSY,
        connected::JoinedCaptureRefusal::Stale => listing::STALE,
    }
}

fn refusal(error: catcoms_app::store::V2MemberSaveRefusal) -> &'static str {
    use catcoms_app::store::V2MemberSaveRefusal;
    match error {
        V2MemberSaveRefusal::Busy => BUSY,
        V2MemberSaveRefusal::Cancelled | V2MemberSaveRefusal::Stale => listing::STALE,
        _ => FAILED,
    }
}

fn encode(
    roster: catcoms_app::store::NativeTextRoster,
) -> Result<(String, Option<catcoms_app::store::NativeTextRoster>), &'static str> {
    let data: Vec<_> = roster
        .members()
        .iter()
        .map(|member| {
            let identity = member.device_id();
            let full = hex::encode(identity.as_bytes());
            serde_json::json!({
                "fingerprint": &full[..16], "identity": full, "you": member.you,
                "founder": member.founder, "admission": hex::encode(member.admission.as_bytes()),
            })
        })
        .collect();
    let review_removals: Vec<_> = roster
        .review_removals()
        .iter()
        .map(|removed| {
            let fingerprint = hex::encode(removed.device.as_bytes());
            serde_json::json!({
                "admission": hex::encode(removed.admission.as_bytes()),
                "epoch": removed.epoch.to_string(),
                "fingerprint": &fingerprint[..16],
            })
        })
        .collect();
    let body = serde_json::to_string(&serde_json::json!({
        "members": data,
        "canRemove": roster.can_remove(),
        "pendingRemoval": roster.pending_removal().map(|id| hex::encode(id.as_bytes())),
        "canRememberFounderRoute": roster.can_remember_founder_route(),
        "reviewRemovals": review_removals,
    }))
    .map_err(|_| FAILED)?;
    Ok((body, Some(roster)))
}

fn parse(command: &str, body: &InvokeBody) -> Result<(u64, [u8; 32], Operation), &'static str> {
    let InvokeBody::Json(value) = body else {
        return Err(FAILED);
    };
    let fields = value.as_object().ok_or(FAILED)?;
    let server = fields
        .get("server")
        .and_then(serde_json::Value::as_u64)
        .filter(|id| *id != 0)
        .ok_or(FAILED)?;
    let context = decode_exact_hex(
        fields
            .get("expectedContext")
            .and_then(serde_json::Value::as_str)
            .ok_or(FAILED)?,
    )?;
    if context == [0; 32] {
        return Err(FAILED);
    }
    let operation = match command {
        LIST if fields.len() == 2 => Operation::List,
        SHARE if fields.len() == 2 => Operation::Share,
        CONNECT if (4..=5).contains(&fields.len()) => {
            let contact = fields
                .get("contact")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            let host: IpAddr = fields
                .get("approvedHost")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?
                .parse()
                .map_err(|_| FAILED)?;
            if host.is_unspecified() || host.is_multicast() {
                return Err(FAILED);
            }
            let remember = if fields.len() == 5 {
                fields
                    .get("remember")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or(FAILED)?
            } else {
                false
            };
            Operation::Connect(decode_exact_hex(contact)?, host, remember)
        }
        FORGET if fields.len() == 2 => Operation::Forget,
        REMEMBER_FOUNDER if fields.len() == 4 => {
            const _: () = assert!(
                MAX_NATIVE_TEXT_INVITE_PACKET_BYTES + 512
                    <= catcoms_app::store::NativeUiInvocationBudget::metadata_bytes()
            );
            let hex = fields
                .get("inviteHex")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            if hex.is_empty()
                || hex.len() % 2 != 0
                || hex.len() > 2 * MAX_NATIVE_TEXT_INVITE_PACKET_BYTES
                || hex
                    .bytes()
                    .any(|byte| !byte.is_ascii_digit() && !(b'a'..=b'f').contains(&byte))
            {
                return Err(FAILED);
            }
            let host: IpAddr = fields
                .get("approvedHost")
                .and_then(serde_json::Value::as_str)
                .filter(|host| host.len() <= 45)
                .ok_or(FAILED)?
                .parse()
                .map_err(|_| FAILED)?;
            if host.is_unspecified() || host.is_multicast() {
                return Err(FAILED);
            }
            let mut packet = Zeroizing::new(vec![0; hex.len() / 2]);
            hex::decode_to_slice(hex, packet.as_mut_slice()).map_err(|_| FAILED)?;
            Operation::RememberFounder(packet, host)
        }
        FORGET_FOUNDER if fields.len() == 2 => Operation::ForgetFounder,
        REVIEW if fields.len() == 4 => {
            let raw = decode_exact_hex(
                fields
                    .get("expectedAdmission")
                    .and_then(serde_json::Value::as_str)
                    .ok_or(FAILED)?,
            )?;
            let contact = decode_exact_hex(
                fields
                    .get("contact")
                    .and_then(serde_json::Value::as_str)
                    .ok_or(FAILED)?,
            )?;
            if raw == [0; 32] {
                return Err(FAILED);
            }
            Operation::Review {
                admission: OwnerFactId::from_bytes(raw),
                contact,
                deadline: review::Deadline::new(Arc::new(SystemClock)),
            }
        }
        DECIDE => Operation::Decide(review_decision::parse(fields)?),
        REMOVE if fields.len() == 3 => {
            let label = fields
                .get("expectedAdmission")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            let id = decode_exact_hex(label)?;
            if id == [0; 32] {
                return Err(FAILED);
            }
            Operation::Remove(OwnerBodyId::from_bytes(id))
        }
        _ => return Err(FAILED),
    };
    Ok((server, context, operation))
}

pub(super) fn decode_exact_hex<const N: usize>(text: &str) -> Result<[u8; N], &'static str> {
    if text.len() != 2 * N
        || text
            .bytes()
            .any(|b| !b.is_ascii_digit() && !(b'a'..=b'f').contains(&b))
    {
        return Err(FAILED);
    }
    let mut bytes = [0; N];
    hex::decode_to_slice(text, &mut bytes).map_err(|_| FAILED)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_founder_route_consent_requires_an_explicit_exact_operation() {
        let context = hex::encode([0x3c; 32]);
        let mut remember = serde_json::json!({
            "server": 7, "expectedContext": context,
            "inviteHex": "aabb", "approvedHost": "127.0.0.1",
        });
        assert!(matches!(
            parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())),
            Ok((7, _, Operation::RememberFounder(packet, host)))
                if packet.as_slice() == [0xaa, 0xbb] && host.is_loopback()
        ));
        assert!(parse(FORGET_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        for host in ["localhost", "0.0.0.0", "224.0.0.1", "127.0.0.1:1234"] {
            remember["approvedHost"] = host.into();
            assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        }
        remember["approvedHost"] = "127.0.0.1".into();
        for invite in ["", "a", "AABB", "111g"] {
            remember["inviteHex"] = invite.into();
            assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        }
        let short = serde_json::json!({"server": 7, "expectedContext": context});
        assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(short.clone())).is_err());
        assert!(matches!(
            parse(FORGET_FOUNDER, &InvokeBody::Json(short)),
            Ok((7, _, Operation::ForgetFounder))
        ));
    }

    #[test]
    fn native_membership_requires_the_exact_admission() {
        let original_context = [0x3c; 32];
        let body = |mut json: serde_json::Value| {
            json["expectedContext"] = serde_json::json!(hex::encode(original_context));
            InvokeBody::Json(json)
        };
        assert!(!handles("get_members"));
        assert!(!handles("remove_member"));
        assert!(matches!(
            parse(LIST, &body(serde_json::json!({"server": 1}))),
            Ok((1, context, Operation::List)) if context == original_context
        ));
        let label = "ab".repeat(32);
        let target = OwnerBodyId::from_bytes([0xab; 32]);
        assert!(
            matches!(parse(REMOVE, &body(serde_json::json!({"server": 1, "expectedAdmission": &label}))), Ok((1, context, Operation::Remove(actual))) if context == original_context && actual == target)
        );
        for invalid in [
            serde_json::json!({"server": 1}),
            serde_json::json!({"server": 1, "expectedContext": "00".repeat(32)}),
            serde_json::json!({"server": 1, "expectedContext": "3c".repeat(8)}),
        ] {
            assert!(parse(LIST, &InvokeBody::Json(invalid)).is_err());
        }
        for value in [
            serde_json::json!({"server": 1, "fp": &label}),
            serde_json::json!({"server": 1, "expectedAdmission": &label[..16]}),
            serde_json::json!({"server": 1, "expectedAdmission": label.to_ascii_uppercase()}),
            serde_json::json!({"server": 1, "expectedAdmission": "00".repeat(32)}),
            serde_json::json!({"server": 1, "expectedAdmission": &label, "force": true}),
            serde_json::json!({"server": 0, "expectedAdmission": &label}),
        ] {
            assert!(parse(REMOVE, &body(value)).is_err());
        }
        let contact = "ab".repeat(V2_MEMBER_CONTACT_BYTES);
        assert!(matches!(
            parse(REVIEW, &body(serde_json::json!({
                "server": 1, "expectedAdmission": &label, "contact": &contact,
            }))),
            Ok((1, context, Operation::Review { admission, .. }))
                if context == original_context && admission.as_bytes() == target.as_bytes()
        ));
        assert!(parse(
            REVIEW,
            &body(serde_json::json!({
                "server": 1, "expectedAdmission": &label, "contact": &contact,
                "approvedHost": "127.0.0.1",
            }))
        )
        .is_err());
        assert!(matches!(
            parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": "127.0.0.1",
                }))
            ),
            Ok((1, context, Operation::Connect(_, _, false))) if context == original_context
        ));
        assert!(matches!(
            parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": "127.0.0.1", "remember": true,
                }))
            ),
            Ok((1, context, Operation::Connect(_, _, true))) if context == original_context
        ));
        assert!(parse(
            CONNECT,
            &body(serde_json::json!({
                "server": 1, "contact": &contact, "approvedHost": "127.0.0.1", "remember": "true",
            }))
        )
        .is_err());
        for host in ["0.0.0.0", "localhost", "ff01::1", "::"] {
            assert!(parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": host,
                }))
            )
            .is_err());
        }
        assert!(parse(
            CONNECT,
            &body(serde_json::json!({
                "server": 1, "contact": &contact,
            }))
        )
        .is_err());
    }
}
