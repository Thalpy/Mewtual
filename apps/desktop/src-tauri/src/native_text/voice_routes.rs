//! Installed-row adapter for two-party call control. The network lane
//! authenticates the connection. Only the native session can consent to a
//! particular call, and only on a fresh roster from this same live row.
use super::{
    connected::{JoinedPreparation, Preparation, Source},
    files::remote::joined_turn,
    listing, membership, voice, AppState,
};
use catcoms_app::store::{
    NativeTextJoinedDiscovery, NativeTextRoster, NativeVoiceAttempt, NativeWorkspaceFileProvider,
    V2MemberSaveRefusal,
};
use catcoms_app::DeviceId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use catcoms_rt::{Clock, OsCryptoRng, RequestCancellation, SystemClock};
use std::{sync::Arc, time::Duration};
use tauri::Manager;

pub(super) const OFFLINE: &str = "Waiting for the selected member's call connection.";

enum Local {
    Founder(Box<Preparation>),
    Joined(Box<JoinedPreparation>),
}

fn installed(state: &AppState, source: &Source) -> Result<(), &'static str> {
    let _commit = state
        .ui_session_commit
        .try_lock()
        .map_err(|_| membership::BUSY)?;
    let store = state.store.try_lock().map_err(|_| membership::BUSY)?;
    let table = state.servers.try_lock().map_err(|_| membership::BUSY)?;
    source
        .still_installed(state, &store, &table)
        .then_some(())
        .ok_or(listing::STALE)
}

pub(super) type Turn = tokio::sync::OwnedMutexGuard<()>;

// A turn covers the local paid read and its synchronous installation fence. A cancelled task may leave
// spawn_blocking finishing that read, but never frees its turn prematurely.
// No session callback or transport wait runs with a member guard held.
async fn local<T: Send + 'static>(
    state: &AppState,
    source: &Source,
    scope: RequestCancellation,
    work: impl FnOnce(Local, RequestCancellation) -> Result<T, &'static str> + Send + 'static,
) -> Result<(T, Turn), &'static str> {
    let turn = source
        .member_work()
        .foreground(scope.clone())
        .await
        .ok_or(listing::STALE)?;
    let ready = if source.is_founder() {
        Local::Founder(Box::new(source.voice_founder(state).await?))
    } else {
        Local::Joined(Box::new(
            membership::capture_joined_command(state, source).await?,
        ))
    };
    // Keep the paid turn through the immediate installation check. If the
    // blocking thread releases it first, the next queued reader can take the
    // store lock before this future wakes. Under sustained traffic that
    // discards even successful, already authenticated replies as Busy.
    // Cancellation drops the turn with the blocking result. No guard reaches
    // a network await or a session callback.
    let (result, turn) = tauri::async_runtime::spawn_blocking(move || {
        if scope.is_cancelled() {
            return Err(listing::STALE);
        }
        work(ready, scope).map(|result| (result, turn))
    })
    .await
    .map_err(|_| listing::STALE)??;
    installed(state, source)?;
    Ok((result, turn))
}

pub(super) async fn roster(
    state: &AppState,
    source: &Source,
) -> Result<(NativeTextRoster, Turn), &'static str> {
    local(state, source, source.negative(), |ready, scope| {
        match ready {
            Local::Founder(prepared) => prepared.governed_roster(&scope),
            Local::Joined(ready) => {
                let (prepared, row) = *ready;
                prepared.governed_roster(&row, &scope)
            }
        }
        .map_err(membership::refusal)
    })
    .await
}

// A grant can expire or a connection can disappear independently of the
// installed row. The session still has to revalidate membership on retry.
fn route_refusal(error: V2MemberSaveRefusal) -> &'static str {
    match error {
        V2MemberSaveRefusal::Busy => membership::BUSY,
        _ => OFFLINE,
    }
}

pub(super) async fn exchange(
    state: &AppState,
    source: &Source,
    attempts: &[NativeVoiceAttempt],
    endpoint: (DeviceId, OwnerBodyId),
    wire: &[u8],
    deadline: Arc<dyn catcoms_rt::RequestAuthority>,
) -> Result<Vec<u8>, &'static str> {
    let (peer, admission) = endpoint;
    let attempt = attempts
        .iter()
        .find(|a| a.matches_peer(peer, admission))
        .ok_or(listing::STALE)?;
    let holder = if source.is_founder() {
        Some(
            source
                .founder_archive_candidates()
                .ok_or(membership::BUSY)?
                .into_iter()
                .find(|grant| grant.admission() == *admission.as_bytes())
                .ok_or(OFFLINE)?,
        )
    } else {
        None
    };
    let (route, turn) = local(state, source, source.negative(), move |ready, scope| {
        match ready {
            Local::Founder(prepared) => {
                prepared.prepare_founder_voice(&holder.ok_or(OFFLINE)?, peer, admission, scope)
            }
            Local::Joined(ready) => {
                let (prepared, row) = *ready;
                prepared.prepare_joined_voice(&row, peer, admission, scope)
            }
        }
        .map_err(route_refusal)
    })
    .await?;
    // Every leg started on the same exact selected tip. Any membership
    // change changes that tip, and a pending Remove disables *all* pairs.
    let caller = attempt
        .recheck_pair(source.channel(), route.pair())
        .ok_or(listing::STALE)?;
    let caller = caller.require_also(deadline);
    if caller.is_cancelled() {
        return Err(listing::STALE);
    }
    drop(turn);
    let reply = route.request(wire, caller).await.map_err(route_refusal)?;
    // Remote suspension can span removal or readmission of the same device.
    // Recheck before the caller applies the reply to the local handshake.
    let (current, _turn) = match roster(state, source).await {
        Ok(current) => current,
        Err(membership::BUSY) => return Err(membership::BUSY),
        Err(_) => {
            attempt.end();
            return Err(listing::STALE);
        }
    };
    for leg in attempts {
        leg.recheck(source.channel(), Some(&current))
            .ok_or(listing::STALE)?;
    }
    Ok(reply)
}

/// Reattach on transient contention without tearing down other discovery
/// workers. The enclosing attachment owns and cancels this future.
pub(super) async fn run_joined<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    discovery: &Arc<NativeTextJoinedDiscovery>,
) {
    let state = app.state::<AppState>();
    let mut stop = source.negative();
    loop {
        let Some((turn, (ready, row))) = joined_turn(source, &state).await else {
            return;
        };
        let scope = source.negative();
        let discovery = discovery.clone();
        if let Ok(Ok(requests)) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            ready.open_voice_requests(&row, &scope, &discovery)
        })
        .await
        {
            serve(app, source, requests, None).await;
        }
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = SystemClock.sleep(Duration::from_secs(1)) => {}
        }
    }
}

// Receiving a reply retires the request waiter before the actual network
// send. Use it only to cancel queued work. The route must retain the original
// row, grant and session through delivery.
struct ReplyScopes {
    wait: RequestCancellation,
    delivery: RequestCancellation,
}

fn reply_scopes(
    row: RequestCancellation,
    request: Arc<dyn catcoms_rt::RequestAuthority>,
) -> ReplyScopes {
    ReplyScopes {
        wait: row.clone().require_also(request),
        delivery: row,
    }
}

/// One consumer per original attachment, with no per-request tasks. Dropping
/// an unsolicited request without responding leaves the remote free to retry.
pub(super) async fn serve<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    mut requests: catcoms_net::NativeChatMemberDependencyRequests,
    provider: Option<NativeWorkspaceFileProvider<OsCryptoRng>>,
) {
    let state = app.state::<AppState>();
    let mut stop = source.negative();
    let provider = provider.map(Arc::new);
    loop {
        let request = tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            request = requests.next() => match request { Some(request) => request, None => return },
        };
        // Even a syntactically plausible poll can be copied by an unrelated
        // member. Match its signed transport holder before taking a row turn.
        // No result from this preflight grants access to the session.
        let Some(selected) = voice::accepts(&state, source, &request) else {
            continue;
        };
        let matches = match &provider {
            Some(provider) => provider.matches_voice_holder(&request, selected),
            None => source.joined_voice_holder(&request, selected),
        };
        if !matches {
            continue;
        }
        let provider = provider.clone();
        let ReplyScopes {
            wait,
            delivery: scope,
        } = reply_scopes(source.negative(), request.cancellation_authority());
        let opened = local(&state, source, wait.clone(), move |ready, _| {
            match ready {
                Local::Founder(prepared) => {
                    prepared.open_founder_voice(provider.as_deref().ok_or(OFFLINE)?, request, scope)
                }
                Local::Joined(ready) => {
                    let (prepared, row) = *ready;
                    prepared.open_joined_voice(&row, request, scope)
                }
            }
            .map_err(route_refusal)
        })
        .await;
        let Ok((incoming, turn)) = opened else {
            continue;
        };
        // Acquire the final installation fence *before* mutating sequence
        // or cooldown state. No queued reader can take the store during
        // handoff. Only synchronous, nonblocking response admission follows.
        let Ok(_commit) = state.ui_session_commit.try_lock() else {
            continue;
        };
        let Ok(store) = state.store.try_lock() else {
            continue;
        };
        let Ok(table) = state.servers.try_lock() else {
            continue;
        };
        if !source.still_installed(&state, &store, &table) {
            continue;
        }
        drop(turn);
        let Some((peer, admission, bytes)) = incoming.data() else {
            continue;
        };
        let trust = wait.require_also(Arc::new(incoming.grant()));
        let Some((reply, caller)) = voice::receive(
            &state,
            source,
            peer,
            admission,
            bytes,
            &trust,
            incoming.pair(),
        ) else {
            continue;
        };
        if incoming.data().is_some() {
            let _ = incoming.respond(reply, caller);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reply_survives_waiter_consumption_until_the_original_row_retires() {
        let (close, row) = tokio::sync::watch::channel(false);
        let (responder, receiver) = catcoms_rt::Responder::channel();
        let scopes = reply_scopes(
            RequestCancellation::new(row, None),
            responder.cancellation_authority(),
        );
        assert!(!scopes.wait.is_cancelled());
        responder
            .try_respond_with_authority(vec![1].into(), Arc::new(scopes.delivery))
            .unwrap();
        let reply = receiver.recv_owned().await.unwrap();
        assert!(scopes.wait.is_cancelled());
        assert!(reply.is_current());
        close.send_replace(true);
        assert!(!reply.is_current());
    }
}
