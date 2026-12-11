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
use catcoms_rt::PeerId;
use std::{sync::Arc, time::Duration};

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
    let holder = source
        .founder_archive_candidates()?
        .into_iter()
        .find(|p| p.peer() == peer)?;
    let scope = source.negative();
    let channel = source.channel();
    let mut delay = Duration::from_millis(40);
    let exchange = loop {
        let turn = source.member_work().foreground(scope.clone()).await?;
        let (turn, ready) = source.foreground_founder(state, turn).await.ok()?;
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
        .ok()?;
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
                return None;
            }
        }
        wait_for_workspace(&source.negative(), &mut delay)
            .await
            .ok()?;
    };
    let mut reply = exchange
        .receive()
        .await
        .inspect_err(|_reason| {
            tracing::debug!("workspace holder reply unavailable");
            #[cfg(test)]
            eprintln!("founder workspace receive: {_reason:?}");
        })
        .ok()?;
    loop {
        let turn = source.member_work().foreground(scope.clone()).await?;
        let (turn, ready) = source.foreground_founder(state, turn).await.ok()?;
        let caller = scope.clone();
        let (result, held) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            let result = ready.open_founder_workspace_reply(channel, &reply, &caller);
            (result, reply)
        })
        .await
        .ok()?;
        match result {
            Ok(page) => return Some(page),
            Err(Refusal::Busy) => reply = held,
            Err(reason) => {
                tracing::debug!(
                    reason = super::membership::refusal(reason),
                    "workspace holder reply authentication deferred"
                );
                #[cfg(test)]
                eprintln!("founder workspace open: {reason:?}");
                return None;
            }
        }
        wait_for_workspace(&scope, &mut delay).await.ok()?;
    }
}
