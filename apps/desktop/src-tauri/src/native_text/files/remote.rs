//! Authenticated, on-demand transfer of an unavailable encrypted chunk. A
//! single bounded source reader runs independently of chat and its member turn.
use super::*;
use catcoms_app::store::{
    NativeMissingFileChunk, NativeWikiReply, NativeWorkspaceFileProvider, NativeWorkspacePage,
    NativeWorkspaceSourceRead, V2MemberSaveRefusal,
};
use catcoms_net::NativeChatMemberDependencyRequests;
use catcoms_rt::{Clock, RequestAuthority};
use catcoms_sync::owner_v2::WorkspaceFileWindow;

pub(in crate::native_text) async fn serve<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<connected::Source>,
    mut requests: NativeChatMemberDependencyRequests,
    provider: Option<NativeWorkspaceFileProvider<OsCryptoRng>>,
) {
    let state = app.state::<AppState>();
    let mut stop = source.negative();
    let provider = provider.map(Arc::new);
    let mut cached: Option<Arc<NativeWorkspaceSourceRead>> = None;
    loop {
        let remaining = cached.as_ref().map_or(0, |read| {
            read.cache_deadline_ms()
                .saturating_sub(SystemClock.monotonic_ms())
        });
        if remaining == 0 {
            cached = None;
        }
        let request = tokio::select! {biased;
            _=stop.cancelled()=>return,
            // A revoked or disconnected contact releases its paid physical read
            // even if the original founder row stays open and no new request arrives.
            _=async {if let Some(read)=&cached {read.revoked().await} else {std::future::pending().await}}=>{cached=None;continue;},
            _=SystemClock.sleep(Duration::from_millis(remaining)),if cached.is_some()=>{cached=None;continue;},
            request=requests.next()=>match request{Some(r)=>r,None=>return}
        };
        let waiting = request.cancellation_authority();
        let mut incoming = Some(request);
        while incoming.is_some() && waiting.authorized() {
            let Some(turn) = (tokio::select! {biased;_=waiting.revoked()=>None,
            turn=source.member_work().foreground(stop.clone())=>turn}) else {
                break;
            };
            // Retain precisely the selected provider while preparing or completing this read.
            // Both roles use the same bounded disk cache, grant checks and egress limits.
            let read = cached.take();
            let returned = if let Some(service) = provider.clone() {
                let Some(prepared) = source.capture(&state).await else {
                    cached = read;
                    break;
                };
                tauri::async_runtime::spawn_blocking(move || {
                    let _turn = turn;
                    let step = prepared.workspace_file_page(&service, &mut incoming, read.as_ref());
                    (incoming, read, step)
                })
                .await
            } else {
                let Some((prepared, row)) = source.capture_joined(&state).await else {
                    cached = read;
                    break;
                };
                let caller = stop.clone();
                let channel = source.channel();
                tauri::async_runtime::spawn_blocking(move || {
                    let _turn = turn;
                    let step = prepared.joined_workspace_file_page(
                        &row,
                        channel,
                        &caller,
                        &mut incoming,
                        read.as_ref(),
                        &mut OsCryptoRng,
                    );
                    (incoming, read, step)
                })
                .await
            };
            let Ok((request, previous, step)) = returned else {
                break;
            };
            incoming = request;
            match step {
                Ok(Some(task)) => {
                    drop(previous);
                    cached = tauri::async_runtime::spawn_blocking(move || task.read())
                        .await
                        .ok()
                        .flatten();
                    if cached.is_none() {
                        break;
                    }
                }
                Ok(None) if incoming.is_some() => {
                    drop(previous);
                }
                Ok(None) => {
                    cached = previous;
                    break;
                }
                Err(V2MemberSaveRefusal::Busy) => {
                    cached = previous;
                    tokio::select! {biased;_=waiting.revoked()=>break,_=stop.cancelled()=>return,_=SystemClock.sleep(Duration::from_millis(50))=>{}}
                }
                Err(_) => {
                    cached = previous;
                    break;
                }
            }
        }
    }
}

/// A joined worker shares its existing Discovery session. It cannot introduce an address
/// or open another connection when a remote peer asks for a file.
pub(in crate::native_text) async fn serve_joined<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<connected::Source>,
    session: &Arc<catcoms_app::store::NativeTextJoinedDiscovery>,
) {
    let state = app.state::<AppState>();
    let scope = source.negative();
    let mut delay = Duration::from_millis(75);
    while !scope.is_cancelled() {
        if let Some((turn, (prepared, row))) = joined_turn(source, &state).await {
            let original = session.clone();
            let caller = scope.clone();
            let requests = tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                prepared.open_workspace_files(&row, &caller, &original)
            })
            .await;
            if let Ok(Ok(requests)) = requests {
                serve(app, source, requests, None).await;
            }
        }
        if wait_for_workspace(&scope, &mut delay).await.is_err() {
            break;
        }
    }
}

const OFFLINE: &str = "The file is waiting for a connected member who holds it.";
/// A bounded retry retains only the paid file result during discovery or I/O.
/// Re-enter the selected member for installation, then retry the original user read.
pub(in crate::native_text) async fn read_or_perform(
    source: &connected::Source,
    founder: bool,
    state: &AppState,
    mut request: NativeFileRequest,
) -> Result<(NativeWikiReply, NativeFileResult), &'static str> {
    let mut previous = None;
    loop {
        let retry = request.retry_read();
        let (gate, done) = workspace_turn(source, founder, state, request).await?;
        let value = done.take().ok_or(listing::STALE)?;
        let NativeFileResult::Missing(missing) = value else {
            return Ok((gate, value));
        };
        let first = *missing.windows().first().ok_or(OFFLINE)?;
        if previous == Some(first) {
            return Err(OFFLINE);
        }
        previous = Some(first);
        let mut install = fetch(source, state, founder, missing, gate).await?;
        let mut delay = Duration::from_millis(40);
        loop {
            let (_gate, mut installed) = workspace_turn(source, founder, state, install).await?;
            if installed.retry_contended_install() {
                install = installed;
                wait_for_workspace(&source.negative(), &mut delay).await?;
                continue;
            }
            if !matches!(installed.take(), Some(NativeFileResult::Fetched)) {
                return Err(OFFLINE);
            }
            break;
        }
        request = retry.ok_or(OFFLINE)?;
    }
}

async fn fetch(
    source: &connected::Source,
    state: &AppState,
    founder: bool,
    missing: NativeMissingFileChunk,
    gate: NativeWikiReply,
) -> Result<NativeFileRequest, &'static str> {
    let mut scope = source.negative();
    let discovery_end = SystemClock.monotonic_ms().saturating_add(30_000);
    let mut delay = Duration::from_millis(75);
    loop {
        if !gate.is_current() {
            return Err(listing::STALE);
        }
        let remaining = discovery_end.saturating_sub(SystemClock.monotonic_ms());
        let holders = tokio::select! {biased;
            _=scope.cancelled()=>return Err(listing::STALE),
            _=gate.retired(&SystemClock)=>return Err(listing::STALE),
            _=SystemClock.sleep(Duration::from_millis(remaining))=>return Err(OFFLINE),
            holders=workspace_peer::holders(source,state,founder)=>holders
        };
        let holders = match holders {
            Ok(peers) => peers,
            Err(V2MemberSaveRefusal::Busy) => Vec::new(),
            Err(_) => return Err(OFFLINE),
        };
        // Give each discovered holder one bounded attempt before retrying. Never splice two
        // peers' pages: a new peer or manifest starts a new chunk at byte zero.
        let mut pending = holders.len().saturating_mul(missing.windows().len());
        for &candidate in missing.windows() {
            for &peer in &holders {
                if !gate.is_current() {
                    return Err(listing::STALE);
                }
                let remaining = discovery_end.saturating_sub(SystemClock.monotonic_ms());
                if remaining == 0 {
                    return Err(OFFLINE);
                }
                // Reserve a fair share of the remaining time for each complete chunk attempt.
                // Starting a second window cannot spend another holder's time.
                let budget = Duration::from_millis(remaining / pending.max(1) as u64);
                pending -= 1;
                let attempt = verified_attempt(
                    &SystemClock,
                    budget,
                    &candidate.ciphertext,
                    fetch_chunk(source, state, founder, peer, candidate),
                );
                let result = tokio::select! {biased;
                    _=scope.cancelled()=>return Err(listing::STALE),
                    _=gate.retired(&SystemClock)=>return Err(listing::STALE),
                    result=attempt=>result,
                };
                if let Some((bytes, last)) = result {
                    return missing
                        .install(bytes, last, gate)
                        .map_err(|_| listing::STALE);
                }
            }
        }
        if SystemClock.monotonic_ms() >= discovery_end {
            return Err(OFFLINE);
        }
        wait_for_workspace(&scope, &mut delay).await?;
    }
}

/// A bad or incomplete source costs one bounded attempt. Keep the paid
/// installation plan available until a holder supplies the requested ciphertext.
async fn verified_attempt<T>(
    clock: &impl Clock,
    budget: Duration,
    expected: &[u8; 32],
    fetch: impl std::future::Future<Output = Option<(Vec<u8>, T)>>,
) -> Option<(Vec<u8>, T)> {
    tokio::select! {biased;
        _ = clock.sleep(budget) => None,
        result = fetch => result.filter(|(bytes, _)| Cid::of(bytes).as_bytes() == expected),
    }
}

async fn fetch_chunk(
    source: &connected::Source,
    state: &AppState,
    founder: bool,
    peer: catcoms_rt::PeerId,
    window: WorkspaceFileWindow,
) -> Option<(Vec<u8>, NativeWorkspacePage)> {
    let mut previous = None;
    let mut bytes = Vec::new();
    let mut total = None;
    loop {
        let page = fetch_window(source, state, founder, peer, window, previous.clone()).await?;
        let data = page.file_page()?;
        if total.is_some_and(|n| n != data.total) || data.window.offset as usize != bytes.len() {
            return None;
        }
        if total.is_none() {
            bytes.try_reserve_exact(data.total).ok()?;
            total = Some(data.total);
        }
        bytes.extend_from_slice(&data.bytes);
        if bytes.len() == data.total {
            return Some((bytes, page));
        }
        previous = Some(Arc::new(page));
    }
}

pub(in crate::native_text) async fn joined_turn(
    source: &connected::Source,
    state: &AppState,
) -> Option<(
    tokio::sync::OwnedMutexGuard<()>,
    connected::JoinedPreparation,
)> {
    let scope = source.negative();
    let mut delay = Duration::from_millis(25);
    loop {
        let turn = source.member_work().foreground(scope.clone()).await?;
        match membership::capture_joined_command(state, source).await {
            Ok(selected) => return Some((turn, selected)),
            Err(membership::BUSY) => {
                drop(turn);
                wait_for_workspace(&scope, &mut delay).await.ok()?;
            }
            Err(_) => return None,
        }
    }
}

async fn fetch_window(
    source: &connected::Source,
    state: &AppState,
    founder: bool,
    peer: catcoms_rt::PeerId,
    window: WorkspaceFileWindow,
    previous: Option<Arc<NativeWorkspacePage>>,
) -> Option<NativeWorkspacePage> {
    if founder {
        return workspace_peer::founder_exchange(
            source,
            state,
            peer,
            catcoms_app::store::NativeWorkspaceQuery::File(window),
            previous,
            // Each attempt has its own budget, and a lost reply would cost
            // every window that this attempt has collected so far.
            workspace_peer::LocalWait::UntilCallerStops,
        )
        .await;
    }
    let mut delay = Duration::from_millis(40);
    let channel = source.channel();
    let scope = source.negative();
    let mut response = loop {
        let (turn, (prepared, row)) = joined_turn(source, state).await?;
        let prev = previous.clone();
        let caller = scope.clone();
        let result =
            tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                match prev {
                    Some(page) => match page.as_ref() {
                        NativeWorkspacePage::Joined(page) => prepared
                            .continue_workspace_file_exchange(&row, page, caller, &mut OsCryptoRng),
                        _ => Err(V2MemberSaveRefusal::Stale),
                    },
                    None => prepared.prepare_workspace_file_exchange(
                        &row,
                        channel,
                        peer,
                        window,
                        caller,
                        &mut OsCryptoRng,
                    ),
                }
            })
            .await
            .ok()?;
        match result {
            Ok(exchange) => match exchange.receive().await {
                Ok(response) => break Some(response),
                Err(_)
                    if previous
                        .as_ref()
                        .is_some_and(|page| page.is_current_cached()) => {}
                Err(_) => return None,
            },
            Err(V2MemberSaveRefusal::Busy) => {}
            Err(_) => return None,
        }
        wait_for_workspace(&scope, &mut delay).await.ok()?;
    };
    loop {
        let (turn, (prepared, row)) = joined_turn(source, state).await?;
        let caller = scope.clone();
        let (result, retained) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            let result = prepared.open_retained_history_response(&row, &mut response, &caller);
            (result, response)
        })
        .await
        .ok()?;
        match result {
            Ok(page) => return Some(NativeWorkspacePage::Joined(Box::new(page))),
            Err(V2MemberSaveRefusal::Busy) => {
                response = retained;
                wait_for_workspace(&scope, &mut delay).await.ok()?;
            }
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod holder_tests {
    use super::*;
    use catcoms_rt::ManualClock;

    #[tokio::test]
    async fn bad_bytes_and_a_stalled_second_window_leave_time_for_the_next_holder() {
        let clock = ManualClock::new(0);
        let good = b"expected verified content".to_vec();
        let cid = Cid::of(&good);
        let share = Duration::from_secs(10);

        let bad = verified_attempt(&clock, share, cid.as_bytes(), async {
            Some((b"incorrect full-length chunk".to_vec(), 1))
        })
        .await;
        assert!(bad.is_none());

        // The stalled holder supplied its first window immediately. Advancing
        // the clock after that progress must expire the same original attempt.
        let (progress, notified) = tokio::sync::oneshot::channel();
        let stalled = verified_attempt(&clock, share, cid.as_bytes(), async {
            progress.send(()).unwrap();
            std::future::pending::<Option<(Vec<u8>, u8)>>().await
        });
        tokio::pin!(stalled);
        tokio::select! { _=&mut stalled=>panic!("early expiry"), _=notified=>{} }
        clock.advance_ms(10_000);
        assert!(stalled.await.is_none());
        let healthy = verified_attempt(&clock, share, cid.as_bytes(), async {
            Some((good.clone(), 3))
        })
        .await;
        assert_eq!(healthy, Some((good, 3)));
    }
}
