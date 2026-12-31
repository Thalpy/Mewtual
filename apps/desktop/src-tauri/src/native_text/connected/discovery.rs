//! Passive member discovery belongs to the original native joined worker.
//! Its bounded network waits do not occupy ordinary history or review work.
use super::*;
use catcoms_app::store::NativeTextJoinedDiscovery;
use catcoms_net::NativeChatMemberDependencyRequests;
use catcoms_rt::{PeerId, TransportError};
use catcoms_sync::owner_v2::OpenedV2MemberDiscovery;
use std::time::Duration;

const TURN: Duration = Duration::from_millis(750);
const INGRESS_TURN: Duration = Duration::from_millis(100);

pub(super) async fn run<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    routes: &NetworkChangeSignal,
) {
    // A receiver may retire with its current mesh attachment while the row
    // remains mounted. Recreate the paid session so passive discovery and the
    // Files and Studio services recover together on the replacement attachment.
    let row = source.negative();
    while !row.is_cancelled() {
        run_attachment(app, source, routes).await;
    }
}

/// A row turn serializes foreground work, but a different service can still
/// own the physical preparation slot. Retry a few times with a fresh capture,
/// releasing the row each time. An authenticated waiter may cancel the whole
/// future. Only its original paid request or reply waits. The delay holds
/// no row lock or signing authority.
pub(super) async fn capture_turn(
    state: &AppState,
    source: &Source,
    mut scope: RequestCancellation,
) -> Option<(tokio::sync::OwnedMutexGuard<()>, JoinedPreparation)> {
    for _ in 0..4 {
        let turn = source.member_work().foreground(scope.clone()).await?;
        match source.try_capture_joined(state).await {
            Ok(pair) if !pair.0.is_capture_busy_cached() => return Some((turn, pair)),
            Err(JoinedCaptureRefusal::Stale) => return None,
            _ => {}
        }
        drop(turn);
        tokio::select! { biased; _ = scope.cancelled() => return None, _ = SystemClock.sleep(INGRESS_TURN) => {} }
    }
    None
}

async fn run_attachment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    routes: &NetworkChangeSignal,
) {
    let state = app.state::<AppState>();
    let mut stop = source.negative();
    // Only this already installed native Text V2 row opts in. Every
    // authenticated peer on its own attached TCP actor is a candidate.
    // This policy makes no address or sibling-socket distinction.
    let (session, requests) = loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = SystemClock.sleep(TURN) => {},
        }
        // An installed row gets a turn even when another periodic worker
        // repeatedly owns the local permit at the start of the cadence.
        let Some((local, (prepared, row))) = capture_turn(&state, source, stop.clone()).await
        else {
            continue;
        };
        let caller = stop.clone();
        let attached = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.open_member_discovery(&row, &caller)
        })
        .await;
        match attached {
            Ok(Ok(value)) => break value,
            Err(_) => return,
            Ok(Err(_)) => {}
        }
    };
    let session = Arc::new(session);
    tokio::select! {
        biased;
        _ = stop.cancelled() => {},
        _ = serve(&state, source, session.clone(), requests) => {},
        _ = super::super::files::remote::serve_joined(app,source,&session) => {},
        _ = super::super::studio_peers::run(app,source,&session) => {},
        _ = super::super::voice_routes::run_joined(app,source,&session) => {},
        _ = scan(&state, source, session.clone(), routes) => {},
    }
}

async fn serve(
    state: &AppState,
    source: &Arc<Source>,
    session: Arc<NativeTextJoinedDiscovery>,
    mut requests: NativeChatMemberDependencyRequests,
) {
    while let Some(incoming) = requests.next().await {
        if !incoming
            .current_data()
            .is_some_and(|(_, wire)| OpenedV2MemberDiscovery::recognizes(wire))
        {
            continue;
        }
        SystemClock.sleep(INGRESS_TURN).await;
        if incoming.current_data().is_none() {
            continue;
        }
        // One authenticated probe can wait behind local work. Keep the
        // original network waiter in both waits before entering App.
        let waiting = incoming.cancellation_authority();
        #[cfg(test)]
        {
            let probe = state
                .native_text
                .join_discovery_turn_probe
                .lock()
                .unwrap()
                .clone()
                .filter(|probe| {
                    incoming
                        .current_data()
                        .is_some_and(|(peer, _)| peer == probe.requester)
                });
            if let Some(probe) = probe {
                tokio::select! {
                    biased;
                    _ = waiting.revoked() => continue,
                    _ = async {
                        let _ = probe.held_attempt.set(probe.attempts.load(Ordering::SeqCst));
                        probe.received.wait_once().await;
                    } => {},
                }
            }
        }
        let caller = source.negative();
        let turn = tokio::select! {
            biased;
            _ = waiting.revoked() => continue,
            turn = capture_turn(state, source, caller.clone()) => turn,
        };
        let Some((local, (prepared, row))) = turn else {
            continue;
        };
        let session = session.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.serve_discovery_probe(&row, &session, incoming, caller, &mut OsCryptoRng)
        })
        .await;
    }
}

async fn scan(
    state: &AppState,
    source: &Arc<Source>,
    session: Arc<NativeTextJoinedDiscovery>,
    routes: &NetworkChangeSignal,
) {
    let mut cursor = ProbeCursor::default();
    let scope = source.negative();
    loop {
        SystemClock.sleep(TURN).await;
        let Some(peer) = cursor.pick(|after| session.next_connected_after(after)) else {
            continue;
        };
        let now = SystemClock.monotonic_ms();
        if cursor.defers(peer, now) || session.can_defer_probe(peer, now) {
            cursor.complete();
            continue;
        }
        #[cfg(test)]
        let probe_observer = state
            .native_text
            .join_discovery_turn_probe
            .lock()
            .unwrap()
            .clone()
            .filter(|probe| probe.peer == peer);
        let mut refreshed = false;
        let probe = loop {
            let Some((local, (prepared, row))) = capture_turn(state, source, scope.clone()).await
            else {
                break None;
            };
            let original = session.clone();
            let caller = source.negative();
            #[cfg(test)]
            let preparation_observer = probe_observer.clone();
            let prepared = tauri::async_runtime::spawn_blocking(move || {
                let _local = local;
                let result = prepared.prepare_discovery_with_current_card(
                    &row,
                    &original,
                    peer,
                    caller,
                    &mut OsCryptoRng,
                );
                #[cfg(test)]
                if let Some(observer) =
                    preparation_observer.filter(|_| result.as_ref().is_ok_and(Option::is_some))
                {
                    observer.prepared.store(true, Ordering::SeqCst);
                }
                result
            })
            .await;
            #[cfg(test)]
            if std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some() {
                eprintln!(
                    "passive prepare {peer:?} result={:?}",
                    prepared
                        .as_ref()
                        .ok()
                        .map(|r| r.as_ref().map(Option::is_some))
                );
            }
            match prepared {
                Ok(Ok(Some(probe))) => break Some(probe),
                Ok(Ok(None)) if !refreshed => {}
                Ok(Err(V2MemberSaveRefusal::Busy)) => break None,
                Ok(Err(_)) | Ok(Ok(None)) => {
                    cursor.complete();
                    break None;
                }
                Err(_) => return,
            }

            // A checked missing card is the only reason to refresh. Use
            // one separate FIFO turn and release it before proving a fresh
            // route and current card for the next preparation.
            let Some((local, (prepared, row))) = capture_turn(state, source, scope.clone()).await
            else {
                break None;
            };
            let original = session.clone();
            let caller = source.negative();
            #[cfg(test)]
            let refresh_observer = probe_observer.clone();
            let Ok(Ok(())) = tauri::async_runtime::spawn_blocking(move || {
                let _local = local;
                #[cfg(test)]
                if let Some(observer) = &refresh_observer {
                    observer.refreshes.fetch_add(1, Ordering::SeqCst);
                }
                let result = prepared.refresh_discovery_card(&row, &original, &caller);
                #[cfg(test)]
                if let Some(observer) = refresh_observer.filter(|_| result.is_ok()) {
                    observer.refreshed.wait_once();
                }
                result
            })
            .await
            else {
                break None;
            };
            refreshed = true;
        };
        let Some(probe) = probe else {
            continue;
        };
        // No native row permit or metadata guard crosses the wait. Keep the
        // observer through the original transport bound. An earlier drop
        // loses a valid delayed reply while Net still owns the only slot.
        #[cfg(test)]
        let attempt = probe_observer
            .as_ref()
            .map(|observer| observer.attempts.fetch_add(1, Ordering::SeqCst) + 1);
        let started = SystemClock.monotonic_ms();
        let reply = tokio::time::timeout(catcoms_rt::REQUEST_TIMEOUT, probe.receive())
            .await
            .unwrap_or(Err(TransportError::Timeout(peer)));
        cursor.on_transport(&reply, started);
        #[cfg(test)]
        if std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some() {
            eprintln!(
                "passive probe {peer:?} transport={:?}",
                reply.as_ref().err()
            );
        }
        let Ok(reply) = reply else {
            continue;
        };
        // Keep this one paid reply while local work drains. App rechecks
        // its original lease, selected row and cancellation after the wait.
        let Some((local, (prepared, row))) = capture_turn(state, source, scope.clone()).await
        else {
            continue;
        };
        let original = session.clone();
        let caller = source.negative();
        let accepted = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.accept_discovery_reply(
                &row,
                &original,
                reply,
                &caller,
                SystemClock.monotonic_ms(),
            )
        })
        .await;
        #[cfg(test)]
        if std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some() {
            eprintln!("passive admit {peer:?} result={accepted:?}");
        }
        if matches!(accepted, Ok(Ok(true))) {
            source.member_work().request_workspace_replay();
            routes.notify();
        }
        #[cfg(test)]
        if let Some((observer, attempt)) = probe_observer
            .zip(attempt)
            .filter(|_| matches!(accepted, Ok(Ok(_))))
        {
            let _ = observer.first_verified.set(attempt);
            observer.verified.notify_one();
        }
    }
}

#[derive(Default)]
struct ProbeCursor {
    previous: Option<PeerId>,
    pending: Option<PeerId>,
    retry: Option<(PeerId, u64)>,
}

impl ProbeCursor {
    /// A timed-out observer can leave the lower slot occupied. Keep the
    /// actual next peer through Busy, even if the sorted snapshot changes.
    fn pick(&mut self, next: impl FnOnce(Option<PeerId>) -> Option<PeerId>) -> Option<PeerId> {
        self.pending = self.pending.or_else(|| next(self.previous));
        self.pending
    }

    fn complete(&mut self) {
        self.previous = self.pending.take();
    }

    fn defers(&mut self, peer: PeerId, now: u64) -> bool {
        let Some((previous, retry_at)) = self.retry else {
            return false;
        };
        if now >= retry_at {
            self.retry = None;
            return false;
        }
        previous == peer
    }

    fn on_transport<T>(&mut self, reply: &Result<T, TransportError>, started: u64) {
        if matches!(reply, Err(TransportError::Busy)) {
            return;
        }
        if matches!(
            reply,
            Err(TransportError::Timeout(_) | TransportError::NoResponse)
        ) {
            // A timeout can race lower retirement. Keep any remaining
            // cooldown specific to this peer and let other peers take turns.
            self.retry = self
                .pending
                .map(|peer| (peer, started.saturating_add(catcoms_rt::REQUEST_TIMEOUT_MS)));
        }
        self.complete();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_discovery_busy_lower_slot_cannot_skip_the_next_peer() {
        let silent = PeerId::from_u64(1);
        let healthy = PeerId::from_u64(3);
        let arriving = PeerId::from_u64(2);
        let mut cursor = ProbeCursor::default();
        assert_eq!(cursor.pick(|_| Some(silent)), Some(silent));
        let started = 0;
        let still_busy_at = catcoms_rt::REQUEST_TIMEOUT_MS - 1;
        cursor.on_transport::<()>(&Err(TransportError::Timeout(silent)), started);
        assert_eq!(cursor.pick(|_| Some(healthy)), Some(healthy));
        for _ in 0..50 {
            cursor.on_transport::<()>(&Err(TransportError::Busy), still_busy_at);
            assert_eq!(cursor.pick(|_| Some(arriving)), Some(healthy));
        }
        cursor.on_transport(&Ok(()), still_busy_at);
        assert_eq!(
            cursor.pick(|previous| {
                assert_eq!(previous, Some(healthy));
                Some(arriving)
            }),
            Some(arriving)
        );
    }

    #[test]
    fn omitted_discovery_defers_only_the_original_peer_until_its_request_window_ends() {
        let silent = PeerId::from_u64(1);
        let healthy = PeerId::from_u64(2);
        let started = 100;
        let deadline = started + catcoms_rt::REQUEST_TIMEOUT_MS;
        let mut cursor = ProbeCursor::default();
        assert_eq!(cursor.pick(|_| Some(silent)), Some(silent));
        cursor.on_transport::<()>(&Err(TransportError::Timeout(silent)), started);
        assert_eq!(cursor.pick(|_| Some(healthy)), Some(healthy));
        assert!(!cursor.defers(healthy, deadline - 1));
        cursor.on_transport(&Ok(()), deadline - 1);
        assert_eq!(cursor.pick(|_| Some(silent)), Some(silent));
        assert!(cursor.defers(silent, deadline - 1));
        cursor.complete();
        assert_eq!(cursor.pick(|_| Some(silent)), Some(silent));
        assert!(!cursor.defers(silent, deadline));
        cursor.on_transport::<()>(&Err(TransportError::NoResponse), deadline);
        assert!(cursor.defers(silent, deadline));
        assert!(!cursor.defers(healthy, deadline));
    }
}
