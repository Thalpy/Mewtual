//! Shared peer selection for native workspace reads. Both roles capture only
//! already verified connections. Membership turns end before network suspension.
use super::{
    connected::Source,
    files::{remote::joined_turn, wait_for_workspace},
    AppState,
};
use catcoms_app::store::{
    NativeWorkspacePage, NativeWorkspaceQuery, V2MemberSaveRefusal as Refusal,
};
use catcoms_rt::{PeerId, TransportError};
use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

/// Why an exchange ended without a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExchangeMiss {
    /// Other local work held the row, its vault or the one outbound request
    /// slot. It says nothing about the peer, which may never have been asked.
    LocallyBusy,
    /// The peer was asked and gave no usable answer, or the route retired.
    Unanswered,
}

impl From<TransportError> for ExchangeMiss {
    fn from(error: TransportError) -> Self {
        match error {
            // The transport reports this only before a request enters its driver.
            TransportError::Busy => Self::LocallyBusy,
            _ => Self::Unanswered,
        }
    }
}

/// Tracks when an exchange is really waiting for its peer. The caller's own
/// deadline also covers local preparation and opening the reply. Running out
/// of time there must not look like a silent peer.
#[derive(Default)]
pub(super) struct PeerWait(AtomicBool);

impl PeerWait {
    pub(super) async fn answer<T>(
        &self,
        request: impl Future<Output = Result<T, TransportError>>,
    ) -> Result<T, ExchangeMiss> {
        // Dropping this future at the deadline leaves the flag set, which is
        // how `timed_out` can tell that the peer still owed an answer.
        self.0.store(true, Ordering::Relaxed);
        let answer = request.await;
        self.0.store(false, Ordering::Relaxed);
        answer.map_err(ExchangeMiss::from)
    }

    pub(super) fn timed_out(&self) -> ExchangeMiss {
        if self.0.load(Ordering::Relaxed) {
            ExchangeMiss::Unanswered
        } else {
            ExchangeMiss::LocallyBusy
        }
    }
}

pub(super) async fn holders(
    source: &Source,
    state: &AppState,
    founder: bool,
) -> Result<Vec<PeerId>, Refusal> {
    if founder {
        return source
            .founder_archive_candidates()
            .map(|entries| entries.iter().map(|p| p.peer()).collect())
            .ok_or(Refusal::Busy);
    }
    let scope = source.negative();
    let (turn, (ready, row)) = joined_turn(source, state).await.ok_or(Refusal::Stale)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        ready.workspace_file_holders(&row, &scope)
    })
    .await
    .map_err(|_| Refusal::Failed)?
}

/// The original contact grant, membership and TCP generation stay captured through
/// reply opening. A recovery reacquires the same selected founder after each wait.
pub(super) async fn founder_exchange(
    source: &Source,
    state: &AppState,
    peer: PeerId,
    query: NativeWorkspaceQuery,
    previous: Option<Arc<NativeWorkspacePage>>,
) -> Option<NativeWorkspacePage> {
    founder_exchange_observed(source, state, peer, query, previous, &PeerWait::default())
        .await
        .ok()
}

/// The same exchange for a caller that keeps a record of each peer's answers.
/// File and Studio reads keep no such record: any miss moves them on to their
/// next holder or pass, so they need only the page.
pub(super) async fn founder_exchange_observed(
    source: &Source,
    state: &AppState,
    peer: PeerId,
    query: NativeWorkspaceQuery,
    previous: Option<Arc<NativeWorkspacePage>>,
    waiting: &PeerWait,
) -> Result<NativeWorkspacePage, ExchangeMiss> {
    use ExchangeMiss::Unanswered;
    let holder = source
        .founder_archive_candidates()
        .and_then(|peers| peers.into_iter().find(|p| p.peer() == peer))
        .ok_or(Unanswered)?;
    let scope = source.negative();
    let channel = source.channel();
    let mut delay = Duration::from_millis(40);
    let exchange = loop {
        let turn = source
            .member_work()
            .foreground(scope.clone())
            .await
            .ok_or(Unanswered)?;
        let (turn, ready) = source
            .foreground_founder(state, turn)
            .await
            .map_err(|_| Unanswered)?;
        let (holder, query, pass, scope) = (
            holder.clone(),
            query.clone(),
            previous.clone(),
            scope.clone(),
        );
        let result = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            ready.prepare_founder_workspace_exchange(
                channel,
                &holder,
                query,
                pass.as_deref(),
                &scope,
            )
        })
        .await
        .map_err(|_| Unanswered)?;
        match result {
            Ok(exchange) => break exchange,
            Err(Refusal::Busy) => {}
            Err(reason) => {
                tracing::debug!(
                    reason = super::membership::refusal(reason),
                    "workspace holder request preparation deferred"
                );
                #[cfg(test)]
                eprintln!("founder workspace prepare: {reason:?}");
                return Err(Unanswered);
            }
        }
        wait_for_workspace(&source.negative(), &mut delay)
            .await
            .map_err(|_| Unanswered)?;
    };
    let mut reply = waiting
        .answer(exchange.receive())
        .await
        .inspect_err(|_reason| {
            tracing::debug!("workspace holder reply unavailable");
            #[cfg(test)]
            eprintln!("founder workspace receive: {_reason:?}");
        })?;
    loop {
        let turn = source
            .member_work()
            .foreground(scope.clone())
            .await
            .ok_or(Unanswered)?;
        let (turn, ready) = source
            .foreground_founder(state, turn)
            .await
            .map_err(|_| Unanswered)?;
        let caller = scope.clone();
        let (result, held) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            let result = ready.open_founder_workspace_reply(channel, &reply, &caller);
            (result, reply)
        })
        .await
        .map_err(|_| Unanswered)?;
        match result {
            Ok(page) => return Ok(page),
            Err(Refusal::Busy) => reply = held,
            Err(reason) => {
                tracing::debug!(
                    reason = super::membership::refusal(reason),
                    "workspace holder reply authentication deferred"
                );
                #[cfg(test)]
                eprintln!("founder workspace open: {reason:?}");
                return Err(Unanswered);
            }
        }
        wait_for_workspace(&scope, &mut delay)
            .await
            .map_err(|_| Unanswered)?;
    }
}

#[cfg(test)]
#[tokio::test]
async fn only_an_asked_peer_can_leave_an_exchange_unanswered() {
    use std::future::{pending, ready};
    let waiting = PeerWait::default();
    // The deadline passed while this device was still preparing.
    assert_eq!(waiting.timed_out(), ExchangeMiss::LocallyBusy);
    assert_eq!(
        waiting
            .answer(ready(Err::<(), _>(TransportError::Busy)))
            .await,
        Err(ExchangeMiss::LocallyBusy)
    );
    for silent in [TransportError::NoResponse, TransportError::Cancelled] {
        assert_eq!(
            waiting.answer(ready(Err::<(), _>(silent))).await,
            Err(ExchangeMiss::Unanswered)
        );
    }
    // A paid reply still waiting to be opened is local work again.
    assert_eq!(waiting.answer(ready(Ok(7))).await, Ok(7));
    assert_eq!(waiting.timed_out(), ExchangeMiss::LocallyBusy);

    let unanswered = waiting.answer(pending::<Result<(), TransportError>>());
    assert!(tokio::time::timeout(Duration::ZERO, unanswered)
        .await
        .is_err());
    assert_eq!(waiting.timed_out(), ExchangeMiss::Unanswered);
}
