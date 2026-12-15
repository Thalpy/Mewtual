//! Restore only the retained standing consent for this exact joined row.
//! Dial submission and passive matching are separate and both recheck the
//! current source before installing a live approval.
use super::*;
use std::time::Duration;

const PEER_TURN: Duration = Duration::from_millis(500);
const EVENT_FLOOR: Duration = Duration::from_secs(3);

struct Refresh {
    network: tokio::sync::watch::Receiver<u64>,
    routes: tokio::sync::watch::Receiver<u64>,
    delay: Duration,
    failures: u8,
}

impl Refresh {
    fn new(network: &NetworkChangeSignal, routes: &NetworkChangeSignal) -> Self {
        Self {
            network: network.subscribe(),
            routes: routes.subscribe(),
            delay: PEER_TURN,
            failures: 0,
        }
    }

    // Coalesce changes even during a scan. Neither interface churn nor
    // repeated verified connections may cause a tight disk or dial loop.
    async fn wait(&mut self, clock: &impl Clock, mut scope: RequestCancellation) -> bool {
        let floor = self.delay.min(EVENT_FLOOR);
        tokio::select! {
            biased;
            _ = scope.cancelled() => return false,
            _ = clock.sleep(floor) => {}
        }
        if self.delay > floor {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return false,
                _ = self.network.changed() => {}
                _ = self.routes.changed() => {}
                _ = clock.sleep(self.delay - floor) => {}
            }
        }
        self.network.borrow_and_update();
        self.routes.borrow_and_update();
        true
    }

    fn finished(&mut self, failed: bool) {
        // After a failed dial try again at 5, 10, then the ordinary 15
        // seconds. Successful and empty passes take the quiet interval.
        self.failures = if failed {
            (self.failures + 1).min(3)
        } else {
            0
        };
        let base = match self.failures {
            1 => 5_000,
            2 => 10_000,
            _ => 15_000,
        };
        self.delay = jittered_delay(base, 1_000);
    }
}

/// Periodic maintenance takes one immediate turn. Both restoration loops
/// share this gate and coalesce misses into their next refresh. Never join
/// the interactive FIFO or wait for a physical slot while holding the row.
async fn maintenance_turn(
    state: &AppState,
    source: &Source,
) -> Option<(tokio::sync::OwnedMutexGuard<()>, JoinedPreparation)> {
    let turn = source.member_work().try_background()?;
    let pair = source.try_capture_joined(state).await.ok()?;
    if pair.0.is_capture_busy_cached() {
        return None;
    }
    Some((turn, pair))
}

pub(super) async fn restore_founder<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    routes: &NetworkChangeSignal,
) {
    let server_table::NativeSelection::Joined(row) = &source.selection else {
        return;
    };
    let scope = source.negative();
    let mut refresh = Refresh::new(&app.state::<AppState>().network_changes, routes);
    while refresh.wait(&SystemClock, scope.clone()).await {
        if row.knows_founder_restore_disabled(&scope) {
            refresh.finished(false);
            continue;
        }
        let state = app.state::<AppState>();
        let Some((local, (prepared, selection))) = maintenance_turn(&state, source).await else {
            refresh.finished(true);
            continue;
        };
        let caller = scope.clone();
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.prepare_saved_founder_reconnect(&selection, caller)
        })
        .await;
        #[cfg(test)]
        let started = SystemClock.monotonic_ms();
        let Ok(Ok(Some(attempt))) = prepared else {
            refresh.finished(matches!(prepared, Ok(Err(V2MemberSaveRefusal::Busy))));
            #[cfg(test)]
            governing_trace(
                source,
                "founder reconnect preparation",
                started,
                prepared.map(|result| result.map(|attempt| attempt.is_some())),
            );
            continue;
        };
        let _connected = attempt.connect(&state.endpoint_dials).await;
        refresh.finished(_connected.is_err());
        #[cfg(test)]
        governing_trace(source, "founder reconnect transport", started, _connected);
    }
}

pub(super) async fn restore<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    routes: &NetworkChangeSignal,
) {
    let mut scope = source.negative();
    let mut refresh = Refresh::new(&app.state::<AppState>().network_changes, routes);
    while refresh.wait(&SystemClock, scope.clone()).await {
        let state = app.state::<AppState>();
        let Some((local, (prepared, selection))) = maintenance_turn(&state, source).await else {
            refresh.finished(true);
            continue;
        };
        let caller = scope.clone();
        let Ok(Ok(saved)) = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared.read_member_contact_approvals(&selection, &caller)
        })
        .await
        else {
            refresh.finished(true);
            continue;
        };
        if saved.is_empty() {
            refresh.finished(false);
            continue;
        }
        let mut failed = false;
        let saved = Arc::new(saved);
        for index in 0..saved.len() {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = SystemClock.sleep(PEER_TURN) => {}
            }
            // Skip this peer until the next pass if the row is in use.
            // Preparation still checks the saved consent and selected row.
            let Some((local, (prepared, selection))) = maintenance_turn(&state, source).await
            else {
                failed = true;
                continue;
            };
            let caller = scope.clone();
            let saved = saved.clone();
            let prepared = tauri::async_runtime::spawn_blocking(move || {
                let _local = local;
                prepared.prepare_saved_member_contact(&selection, &saved, index, caller)
            })
            .await;
            match prepared {
                Ok(Ok(Some(attempt))) => {
                    failed |= attempt.connect(&state.endpoint_dials).await.is_err()
                }
                Ok(Err(V2MemberSaveRefusal::Busy)) => failed = true,
                _ => {}
            }
        }
        refresh.finished(failed);
    }
}

#[cfg(test)]
#[tokio::test]
async fn changes_coalesce_behind_a_floor_and_cancellation_beats_a_wake() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let clock = catcoms_rt::ManualClock::new(0);
    let network = NetworkChangeSignal::default();
    let routes = NetworkChangeSignal::default();
    let (cancel, signal) = tokio::sync::watch::channel(false);
    let scope = RequestCancellation::new(signal, None);
    let mut refresh = Refresh::new(&network, &routes);
    refresh.delay = Duration::from_secs(15);
    let mut cx = Context::from_waker(Waker::noop());
    for event in [&network, &routes] {
        let mut wait = std::pin::pin!(refresh.wait(&clock, scope.clone()));
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(3_000);
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        event.notify();
        event.notify();
        assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(true));
    }
    let mut wait = std::pin::pin!(refresh.wait(&clock, scope));
    routes.notify();
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    cancel.send_replace(true);
    clock.advance_ms(3_000);
    assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(false));
}
