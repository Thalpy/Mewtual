//! Pull the channel Index and creative objects over the installed member's
//! authenticated connection. Network suspension and source reconstruction
//! happen outside the chat turn. Only durable P1 admission refreshes the UI.
use super::{
    connected::Source,
    files::{remote::joined_turn, wait_for_workspace, workspace_turn_scoped},
    AppState,
};
use catcoms_app::store::{
    NativeStudioAnswer, NativeStudioInbound, NativeStudioPager, NativeStudioPeerAction as Action,
    NativeStudioPeerResult as ResultView, NativeStudioRequest, NativeStudioResult,
    NativeTextJoinedDiscovery, NativeWikiReply, NativeWorkspaceFileProvider, NativeWorkspacePage,
    NativeWorkspaceQuery, V2MemberSaveRefusal,
};
use catcoms_replication::studio::{
    catchup::{StudioFrontier, StudioPageOutcome},
    StudioTarget,
};
use catcoms_rt::{Clock, OsCryptoRng, PeerId, RequestCancellation, SystemClock};
use catcoms_sync::owner_v2::WorkspaceStudioPull;
use std::{sync::Arc, time::Duration};
use tauri::Manager;

// Keep transient network and storage details in native diagnostics. They are
// expected while a peer closes its connection or the row changes generation.
fn stage<T, E: std::fmt::Debug>(result: Result<T, E>, phase: &'static str) -> Option<T> {
    result
        .map_err(|_error| {
            tracing::debug!(target:"catcoms_app", phase, "Studio peer operation deferred");
            #[cfg(test)]
            eprintln!("Studio peer {phase}: {_error:?}");
        })
        .ok()
}

/// A busy fence has not entered its closure. Keep the original paid graph job
/// through that short conflict, so taking an answer never rebuilds its cursor.
async fn take_studio_result(
    gate: NativeWikiReply,
    job: NativeStudioRequest,
    scope: &RequestCancellation,
) -> Option<NativeStudioResult> {
    let mut job = Some(job);
    let mut delay = Duration::from_millis(25);
    loop {
        if scope.is_cancelled() {
            return None;
        }
        match gate.with_current(|| {
            job.take()
                .expect("a published job returns immediately")
                .take()
        }) {
            Ok(result) => return stage(result, "take result"),
            Err(V2MemberSaveRefusal::Busy) => wait_for_workspace(scope, &mut delay).await.ok()?,
            Err(_) => return None,
        }
    }
}

async fn work(
    source: &Source,
    state: &AppState,
    founder: bool,
    action: Action,
    scope: RequestCancellation,
) -> Option<ResultView> {
    if scope.is_cancelled() {
        return None;
    }
    #[cfg(test)]
    let installing = matches!(&action, Action::InstallPixel(_));
    let phase = match &action {
        Action::Frontier(_) => "read frontier",
        Action::NextPixel(..) => "find missing frame",
        Action::InstallPixel(_) => "save verified pixels",
        Action::Respond(_, _) => "prepare reply",
        Action::Ingest(_) => "accept page",
    };
    let lifetime = source.negative().require_also(Arc::new(scope.clone()));
    let mut waiting = lifetime.clone();
    let prepare = NativeStudioRequest::prepare_peer(&action);
    let (gate, job) = stage(
        tokio::select! {
            biased;
            _ = waiting.cancelled() => return None,
            turn = workspace_turn_scoped(source, founder, state, prepare, lifetime.clone()) => turn,
        },
        "prepare turn",
    )?;
    let original = match take_studio_result(gate, job, &waiting).await? {
        NativeStudioResult::Preparation(original) => original,
        NativeStudioResult::Peer(answer) => return Some(answer),
        _ => return None,
    };
    let job = stage(original.peer(action, scope, OsCryptoRng).await.inspect_err(|_| {
        tracing::debug!(target: "catcoms_app", founder, phase, "Studio source could not be prepared");
        #[cfg(test)]
        eprintln!("Studio source founder={founder} could not {phase}");
    }), "rebuild")?;
    let (gate, job) = stage(
        tokio::select! {
            biased;
            _ = waiting.cancelled() => return None,
            turn = workspace_turn_scoped(source, founder, state, job, lifetime) => turn,
        },
        "commit turn",
    )?;
    let result = take_studio_result(gate, job, &waiting).await?;
    #[cfg(test)]
    let complete = {
        let probe = installing
            .then(|| state.native_text.pixel_disk_probe.lock().unwrap().take())
            .flatten();
        result
            .finish_physical_with_probe(OsCryptoRng, move || {
                if let Some(probe) = probe {
                    probe.wait_once();
                }
            })
            .await
    };
    #[cfg(not(test))]
    let complete = result.finish_physical(OsCryptoRng).await;
    match stage(complete, "complete pixel work")? {
        NativeStudioResult::Peer(view) => Some(view),
        _ => None,
    }
}
pub(super) async fn run<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    discovery: &Arc<NativeTextJoinedDiscovery>,
) {
    let state = app.state::<AppState>();
    let scope = source.negative();
    let mut stop = scope.clone();
    let requests = loop {
        let Some((turn, (ready, row))) = joined_turn(source, &state).await else {
            return;
        };
        let current = scope.clone();
        let discovery = discovery.clone();
        match tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            ready.open_workspace_studio(&row, &current, &discovery)
        })
        .await
        {
            Ok(Ok(receiver)) => break receiver,
            _ => {
                tokio::select! {_=stop.cancelled()=>return,_=SystemClock.sleep(Duration::from_secs(1))=>{}}
            }
        }
    };
    tokio::select! {biased;_=stop.cancelled()=>{},_=serve(app,source,requests,None)=>{},_=scan(app,&state,source,Some(discovery))=>{}}
}

/// Reading from a peer needs an authenticated outbound grant. The receiver
/// for incoming Studio requests can retire or reattach independently.
pub(super) async fn scan_founder<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
) {
    let state = app.state::<AppState>();
    scan(app, &state, source, None).await;
}

const _: () =
    assert!(size_of::<InboundStage>() <= super::NativeUiInvocationBudget::metadata_bytes());

/// Transport admission and submission are affine. Keep the actual waiter in
/// the stage until its authenticated row has completed every fallible check.
#[expect(
    clippy::large_enum_variant,
    reason = "keep the bounded request inline across local retries"
)]
enum InboundStage {
    Open(Option<catcoms_net::NativeChatMemberDependencyIncoming>),
    Seal(Option<NativeStudioInbound>, NativeStudioAnswer),
}

impl InboundStage {
    fn founder(
        &mut self,
        ready: catcoms_app::store::NativeTextMemberPreparation<
            catcoms_net::MeshService,
            OsCryptoRng,
        >,
        service: &NativeWorkspaceFileProvider<OsCryptoRng>,
    ) -> Result<Option<NativeStudioInbound>, V2MemberSaveRefusal> {
        match self {
            Self::Open(request) => ready
                .open_founder_studio_request(service, request)
                .map(Some),
            Self::Seal(ticket, answer) => ready
                .finish_founder_studio_request(service, ticket, answer)
                .map(|()| None),
        }
    }

    fn joined(
        &mut self,
        (ready, row): super::connected::JoinedPreparation,
        channel: u128,
        scope: &RequestCancellation,
    ) -> Result<Option<NativeStudioInbound>, V2MemberSaveRefusal> {
        match self {
            Self::Open(request) => ready
                .open_studio_peer_request(&row, channel, scope, request)
                .map(Some),
            Self::Seal(ticket, answer) => ready
                .finish_studio_peer_request(&row, channel, ticket, answer, &mut OsCryptoRng)
                .map(|()| None),
        }
    }
}

/// Retry a transient pre-publication failure on the same waiter. The original
/// transport deadline and source revocation interrupt both FIFO wait and backoff.
/// An unopened frame gets a short allowance. An admitted answer has already
/// paid for its work and may retry until its original transport deadline.
async fn retry_studio_stage<T, R, F>(
    mut original: T,
    scope: &RequestCancellation,
    retry_limit: Option<usize>,
    mut run: impl FnMut(T) -> F,
) -> Option<R>
where
    F: std::future::Future<Output = Option<(T, Result<R, V2MemberSaveRefusal>)>>,
{
    let mut delay = Duration::from_millis(40);
    let mut remaining = retry_limit;
    loop {
        if scope.is_cancelled() {
            return None;
        }
        let (retained, result) = run(original).await?;
        match result {
            Ok(value) => return Some(value),
            Err(V2MemberSaveRefusal::Busy) if remaining != Some(0) => {
                remaining = remaining.map(|n| n - 1);
                original = retained;
                wait_for_workspace(scope, &mut delay).await.ok()?;
            }
            Err(error) => return stage(Err(error), "inbound turn"),
        }
    }
}

async fn inbound_turn(
    source: &Source,
    state: &AppState,
    provider: Option<&Arc<NativeWorkspaceFileProvider<OsCryptoRng>>>,
    step: InboundStage,
    scope: &RequestCancellation,
) -> Option<Option<NativeStudioInbound>> {
    let channel = source.channel();
    let retries = matches!(&step, InboundStage::Open(_)).then_some(4);
    retry_studio_stage(step, scope, retries, |mut step| async move {
        let mut stop = scope.clone();
        let turn = if let Some(service) = provider.cloned() {
            let turn = source.member_work().foreground(stop.clone()).await?;
            let (turn, ready) = tokio::select! {
                biased;
                _ = stop.cancelled() => return None,
                ready = source.foreground_founder(state, turn) => ready.ok()?,
            };
            tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                let result = step.founder(ready, &service);
                (step, result)
            })
            .await
            .ok()?
        } else {
            let (turn, ready) = tokio::select! {
                biased;
                _ = stop.cancelled() => return None,
                ready = joined_turn(source, state) => ready?,
            };
            // The egress grant must survive successful submission. Only the
            // preparation wait additionally depends on the transport responder.
            let source_scope = source.negative();
            tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                let result = step.joined(ready, channel, &source_scope);
                (step, result)
            })
            .await
            .ok()?
        };
        Some(turn)
    })
    .await
}

/// The same detached graph worker answers both roles. An admitted query
/// executes its pager once, independently of contention while sealing its reply.
pub(super) async fn serve<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    mut requests: catcoms_net::NativeChatMemberDependencyRequests,
    provider: Option<NativeWorkspaceFileProvider<OsCryptoRng>>,
) {
    let state = app.state::<AppState>();
    let scope = source.negative();
    let mut stop = scope.clone();
    let provider = provider.map(Arc::new);
    let pager = Arc::new(NativeStudioPager::new(Arc::new(SystemClock)));
    loop {
        let request = tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            request = requests.next() => match request { Some(request) => request, None => return },
        };
        let wait = scope.clone().require_also(request.cancellation_authority());
        let Some(Some(ticket)) = inbound_turn(
            source,
            &state,
            provider.as_ref(),
            InboundStage::Open(Some(request)),
            &wait,
        )
        .await
        else {
            continue;
        };
        let wait = ticket.scope();
        let Some(ResultView::Answer(answer)) = work(
            source,
            &state,
            provider.is_some(),
            ticket.action(pager.clone()),
            wait.clone(),
        )
        .await
        else {
            continue;
        };
        let _ = inbound_turn(
            source,
            &state,
            provider.as_ref(),
            InboundStage::Seal(Some(ticket), answer),
            &wait,
        )
        .await;
    }
}

struct PendingPull {
    // Restart and continuation cursors must always get an opportunity to advance.
    fresh: bool,
    query: WorkspaceStudioPull,
    grant: Option<Arc<NativeWorkspacePage>>,
    common: Option<[u8; 32]>,
    entries: usize,
}
// A single object cannot keep the other 63 behind a long prefix or repeated
// Restart answers. Only the current cursor retains a network grant. Displaced
// objects retain a small, already committed common head for their next turn.
const OBJECT_PAGE_QUANTUM: usize = 4;
struct ObjectResume {
    target: StudioTarget,
    doc_id: u128,
    seed: Option<[u8; 32]>,
    head: [u8; 32],
}
struct QuietPull {
    target: StudioTarget,
    doc_id: u128,
    fingerprint: [u8; 32],
    until: u64,
}

/// Each holder remembers only its index and most recent object. An authenticated
/// empty response briefly yields inbound capacity to peers that still need data.
/// Changed local heads or a new peer can request immediately.
#[derive(Default)]
struct QuietPulls([Option<QuietPull>; 2]);

impl QuietPulls {
    const INTERVAL_MS: u64 = 15_000;

    fn slot(query: &WorkspaceStudioPull) -> usize {
        usize::from(!matches!(query.target, StudioTarget::Index { .. }))
    }

    fn fingerprint(query: &WorkspaceStudioPull) -> [u8; 32] {
        let mut hash = blake3::Hasher::new();
        hash.update(&[u8::from(query.frontier.seed.is_some())]);
        if let Some(seed) = &query.frontier.seed {
            hash.update(seed);
        }
        for head in &query.frontier.heads {
            hash.update(head);
        }
        *hash.finalize().as_bytes()
    }

    fn waiting(&self, pass: &PendingPull, now: u64) -> bool {
        pass.fresh
            && self.0[Self::slot(&pass.query)]
                .as_ref()
                .is_some_and(|last| {
                    now < last.until
                        && last.target == pass.query.target
                        && last.doc_id == pass.query.doc_id
                        && last.fingerprint == Self::fingerprint(&pass.query)
                })
    }

    fn remember(&mut self, pass: &PendingPull, now: u64) {
        if pass.fresh {
            let query = &pass.query;
            self.0[Self::slot(query)] = Some(QuietPull {
                target: query.target,
                doc_id: query.doc_id,
                fingerprint: Self::fingerprint(query),
                until: now.saturating_add(Self::INTERVAL_MS),
            });
        }
    }
}

#[derive(Default)]
struct PeerScan {
    // Each holder advances independently: an unavailable frame on one peer
    // cannot permanently hide a later frame on that peer or an earlier one elsewhere.
    pixel_cursor: usize,
    quiet: QuietPulls,
    object_slot: usize,
    prioritize_focus: bool,
    index_first_next: bool,
    consecutive: usize,
    pending: Vec<PendingPull>,
    resumes: Vec<ObjectResume>,
}
impl PeerScan {
    /// Once an object is indexed locally it can be fetched from this holder
    /// immediately. Alternate the first request so a slow index refresh does
    /// not always stand between the reader and the document they opened.
    fn pull_order(
        &mut self,
        index: StudioTarget,
        objects: &[StudioTarget],
        watched: StudioTarget,
    ) -> [Option<StudioTarget>; 2] {
        let Some(object) = self.object(objects, watched) else {
            self.index_first_next = false;
            return [Some(index), None];
        };
        let index_first = self.index_first_next;
        self.index_first_next = !index_first;
        if index_first {
            [Some(index), Some(object)]
        } else {
            [Some(object), Some(index)]
        }
    }

    fn object(&mut self, objects: &[StudioTarget], watched: StudioTarget) -> Option<StudioTarget> {
        self.pending.retain(|p| {
            matches!(p.query.target, StudioTarget::Index { .. })
                || objects.contains(&p.query.target)
        });
        self.resumes.retain(|r| objects.contains(&r.target));
        if objects.is_empty() {
            return None;
        }
        let pending = self
            .pending
            .iter()
            .position(|p| !matches!(p.query.target, StudioTarget::Index { .. }));
        let active = pending.map(|pos| self.pending[pos].query.target);
        if let Some(target) = active {
            if self.consecutive < OBJECT_PAGE_QUANTUM || objects.len() == 1 {
                self.consecutive = self.consecutive.saturating_add(1);
                return Some(target);
            }
        }
        self.consecutive = 1;
        self.prioritize_focus = !self.prioritize_focus;
        let next = if self.prioritize_focus && Some(watched) != active && objects.contains(&watched)
        {
            watched
        } else {
            loop {
                let target = objects[self.object_slot % objects.len()];
                self.object_slot = self.object_slot.wrapping_add(1);
                if Some(target) != active {
                    break target;
                }
            }
        };
        if let Some(pos) = pending {
            let previous = self.pending.swap_remove(pos);
            if let Some(head) = previous.common {
                self.resumes.push(ObjectResume {
                    target: previous.query.target,
                    doc_id: previous.query.doc_id,
                    seed: previous.query.frontier.seed,
                    head,
                });
            }
        }
        Some(next)
    }
    fn take(&mut self, fresh: WorkspaceStudioPull) -> PendingPull {
        if let Some(i) = self
            .pending
            .iter()
            .position(|p| p.query.target == fresh.target)
        {
            let mut held = self.pending.swap_remove(i);
            if held.query.doc_id == fresh.doc_id && held.query.frontier.seed == fresh.frontier.seed
            {
                if held.grant.as_ref().is_some_and(|p| !p.is_current_cached()) {
                    held.restart();
                }
                return held;
            }
        }
        let resume = self
            .resumes
            .iter()
            .position(|r| r.target == fresh.target)
            .map(|i| self.resumes.swap_remove(i))
            .filter(|r| r.doc_id == fresh.doc_id && r.seed == fresh.frontier.seed);
        let mut pass = PendingPull {
            fresh: true,
            query: fresh,
            grant: None,
            common: None,
            entries: 0,
        };
        if let Some(resume) = resume {
            pass.common = Some(resume.head);
            pass.restart();
        }
        pass
    }
    fn park(&mut self, next: Option<PendingPull>) {
        self.pending.extend(next);
    }
}
impl PendingPull {
    fn restart(&mut self) {
        self.fresh = false;
        self.query.frontier = Arc::new(StudioFrontier {
            heads: self.common.into_iter().collect(),
            seed: self.query.frontier.seed,
        });
        self.query.cursor = None;
        self.grant = None;
        self.entries = 0;
    }
}

/// An initially empty index leaves the holder's second turn unused.
/// A newly committed local projection can supply that target. Never
/// displace an existing turn or use the index page as an object grant.
/// The scan still selects the object's own frontier and checks the peer.
fn fill_object_turn(
    sweep: &mut PeerScan,
    turns: &mut [Option<StudioTarget>; 2],
    index: StudioTarget,
    candidate: Option<StudioTarget>,
) {
    if *turns == [Some(index), None] {
        turns[1] = candidate.filter(|target| {
            !matches!(target, StudioTarget::Index { .. }) && target.channel() == index.channel()
        });
        if turns[1].is_some() {
            // The hint is always the first visible entry. Count its page
            // toward the same quantum as a normal round-robin selection.
            sweep.object_slot = 1;
            sweep.consecutive = 1;
        }
    }
}

async fn scan<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Source,
    discovery: Option<&NativeTextJoinedDiscovery>,
) {
    let index = StudioTarget::Index {
        channel: source.channel().to_be_bytes(),
    };
    let mut after_peer = None;
    let mut sweeps = std::collections::BTreeMap::<PeerId, PeerScan>::new();
    loop {
        tokio::select! {_=source.member_work().studio_wake.notified()=>{},_=SystemClock.sleep(Duration::from_secs(3))=>{}}
        let watched = source
            .member_work()
            .studio_watch
            .lock()
            .ok()
            .and_then(|v| *v);
        let Some(watched) = watched else {
            continue;
        };
        if discovery.is_some_and(|d| d.next_connected_after(None).is_none()) {
            sweeps.clear();
            continue;
        }
        let founder = discovery.is_none();
        let Ok(mut peers) = super::workspace_peer::holders(source, state, founder).await else {
            continue;
        };
        peers.sort_unstable();
        peers.dedup();
        sweeps.retain(|p, _| peers.binary_search(p).is_ok());
        let Some(peer) = peers
            .iter()
            .copied()
            .find(|p| Some(*p) > after_peer)
            .or_else(|| peers.first().copied())
        else {
            continue;
        };
        after_peer = Some(peer);
        let Some(ResultView::Frontier(query, objects)) = work(
            source,
            state,
            founder,
            Action::Frontier(index),
            source.negative(),
        )
        .await
        else {
            continue;
        };
        #[cfg(test)]
        eprintln!(
            "Studio peer scan founder={founder} {:?} observes {} indexed objects",
            peer,
            objects.len()
        );
        let sweep = sweeps.entry(peer).or_default();
        let mut turns = sweep.pull_order(index, &objects, watched);
        for slot in 0..2 {
            let Some(target) = turns[slot] else {
                continue;
            };
            let frontier = if target == index {
                query.clone()
            } else if let Some(ResultView::Frontier(object_query, _)) = work(
                source,
                state,
                founder,
                Action::Frontier(target),
                source.negative(),
            )
            .await
            {
                object_query
            } else {
                continue;
            };
            let pass = sweep.take(frontier);
            let first_object = pull(app, source, state, founder, peer, pass, sweep).await;
            if slot == 0 {
                fill_object_turn(sweep, &mut turns, index, first_object);
            }
        }
        if objects.is_empty() {
            continue;
        }
        let visit = state
            .native_text
            .pixel_visit
            .lock()
            .ok()
            .and_then(|current| {
                current
                    .as_ref()
                    .filter(|v| v.row.ptr_eq(&Arc::downgrade(source.member_work())))
                    .map(|v| {
                        (
                            v.target,
                            RequestCancellation::new(v.ended.subscribe(), None),
                        )
                    })
            });
        if let Some((drawing, visit)) = visit {
            let scope = source.negative().require_also(Arc::new(visit));
            if let Some(ResultView::PixelQuery(query, next)) = work(
                source,
                state,
                founder,
                Action::NextPixel(drawing, sweep.pixel_cursor),
                scope.clone(),
            )
            .await
            {
                sweep.pixel_cursor = next;
                if let Some(query) = query {
                    let mut wait = scope.clone();
                    let page = tokio::select! {biased;_=wait.cancelled()=>None,reply=exchange(source,state,founder,peer,query,None)=>reply};
                    if let Some(page) = page {
                        if page
                            .studio_page()
                            .is_some_and(|p| p.pixel.as_ref().is_some_and(|(_, b)| !b.is_empty()))
                            && matches!(
                                work(
                                    source,
                                    state,
                                    founder,
                                    Action::InstallPixel(page.clone()),
                                    scope.clone().require_also(page)
                                )
                                .await,
                                Some(ResultView::PixelInstalled(true))
                            )
                            && !scope.is_cancelled()
                        {
                            source.notify_studio(app, state, drawing).await;
                            source.member_work().studio_wake.notify_one();
                        }
                    }
                }
            }
        }
    }
}

async fn exchange(
    source: &Source,
    state: &AppState,
    founder: bool,
    peer: PeerId,
    pull: WorkspaceStudioPull,
    prior: Option<Arc<NativeWorkspacePage>>,
) -> Option<Arc<NativeWorkspacePage>> {
    if founder {
        return super::workspace_peer::founder_exchange(
            source,
            state,
            peer,
            NativeWorkspaceQuery::Studio(pull),
            prior,
        )
        .await
        .map(Arc::new);
    }
    let (turn, (ready, row)) = joined_turn(source, state).await?;
    let scope = source.negative();
    let exchange = stage(
        tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            ready.prepare_workspace_studio_exchange(
                &row,
                peer,
                pull,
                match prior.as_deref() {
                    Some(NativeWorkspacePage::Joined(p)) => Some(p.as_ref()),
                    Some(_) => return Err(V2MemberSaveRefusal::Stale),
                    None => None,
                },
                scope,
                &mut OsCryptoRng,
            )
        })
        .await
        .ok()?,
        "prepare exchange",
    )?;
    let mut reply = Some(stage(exchange.receive().await, "receive response")?);
    loop {
        let (turn, (ready, row)) = joined_turn(source, state).await?;
        let scope = source.negative();
        let (result, held) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            let result = ready.open_retained_history_response(&row, &mut reply, &scope);
            (result, reply)
        })
        .await
        .ok()?;
        match result {
            Ok(page) => return Some(Arc::new(NativeWorkspacePage::Joined(Box::new(page)))),
            Err(V2MemberSaveRefusal::Busy) => {
                reply = held;
                SystemClock.sleep(Duration::from_millis(80)).await;
            }
            Err(error) => return stage(Err(error), "open response"),
        }
    }
}
async fn pull<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Source,
    state: &AppState,
    founder: bool,
    peer: PeerId,
    mut pass: PendingPull,
    sweep: &mut PeerScan,
) -> Option<StudioTarget> {
    let mut first_object = None;
    if sweep.quiet.waiting(&pass, SystemClock.monotonic_ms()) {
        return None;
    }
    let Some(page) = exchange(
        source,
        state,
        founder,
        peer,
        pass.query.clone(),
        pass.grant.take(),
    )
    .await
    else {
        if pass.query.cursor.is_some() && pass.common.is_some() {
            pass.restart();
            sweep.park(Some(pass));
        }
        return None;
    };
    let result = page.studio_page()?;
    #[cfg(test)]
    eprintln!(
        "Studio peer founder={founder} {:?} returned {} for {:?}",
        peer,
        match &result.outcome {
            StudioPageOutcome::Page(b) => format!("{} entries", b.operations.len()),
            _ => "no page".into(),
        },
        pass.query.target
    );
    match &result.outcome {
        StudioPageOutcome::Restart
            if pass.query.cursor.is_some() || !pass.query.frontier.heads.is_empty() =>
        {
            if pass.query.cursor.is_none() {
                pass.common = None;
            }
            pass.restart();
        }
        StudioPageOutcome::Page(batch) => {
            if batch.operations.is_empty() {
                if batch.next.is_none() && page.is_current_cached() {
                    sweep.quiet.remember(&pass, SystemClock.monotonic_ms());
                }
                return None;
            }
            pass.fresh = false;
            let next = batch
                .next
                .as_ref()
                .and_then(|c| c.as_bytes().try_into().ok());
            pass.entries = pass.entries.checked_add(batch.operations.len())?;
            if pass.entries > catcoms_replication::epoch::MAX_EPOCH_OPERATIONS
                || (next.is_some() && next == pass.query.cursor)
            {
                return None;
            }
            let scope = source.negative().require_also(page.clone());
            let ResultView::Applied((added, common), hint) =
                work(source, state, founder, Action::Ingest(page.clone()), scope).await?
            else {
                return None;
            };
            // A changing opaque cursor cannot keep a source busy replaying
            // the same signed page. A real page advances its P1 change hash.
            if common.is_none() || common == pass.common {
                return None;
            }
            pass.common = common;
            if added > 0 {
                source.notify_studio(app, state, pass.query.target).await;
                // Re-select on the next sweep even if this holder cannot
                // supply the newly indexed object. No wake on replay.
                if matches!(pass.query.target, StudioTarget::Index { .. }) {
                    first_object = hint;
                    source.member_work().studio_wake.notify_one();
                }
            }
            // A complete index page needs no continuation and can still
            // leave a document to fetch on this turn.
            let Some(cursor) = next else {
                return first_object;
            };
            pass.query.cursor = Some(cursor);
            pass.grant = Some(Arc::new(
                Arc::try_unwrap(page).ok()?.into_studio_continuation()?,
            ));
        }
        _ => return None,
    }
    sweep.park(Some(pass));
    first_object
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn contention_preserves_one_answer_and_a_retired_or_over_quota_request_stops() {
        let (release, signal) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        // The same affine payload returns after Busy. No second page, cursor
        // or response allocation may take its place.
        let answer = Box::new(37u8);
        let identity = &*answer as *const u8 as usize;
        let mut turns = 0;
        let sent = retry_studio_stage(answer, &scope, None, |answer| {
            turns += 1;
            assert_eq!(&*answer as *const u8 as usize, identity);
            let result = if turns <= 6 {
                Err(V2MemberSaveRefusal::Busy)
            } else {
                Ok(*answer)
            };
            std::future::ready(Some((answer, result)))
        })
        .await;
        assert_eq!((sent, turns), (Some(37), 7));
        let mut calls = 0;
        let denied: Option<()> = retry_studio_stage((), &scope, Some(4), |()| {
            calls += 1;
            std::future::ready(Some(((), Err(V2MemberSaveRefusal::Pressure))))
        })
        .await;
        assert_eq!((denied, calls), (None, 1));
        let ended: Option<()> = retry_studio_stage((), &scope, Some(4), |()| {
            assert!(!scope.is_cancelled());
            release.send_replace(true);
            std::future::ready(Some(((), Err(V2MemberSaveRefusal::Busy))))
        })
        .await;
        assert_eq!(ended, None);
    }

    #[test]
    fn an_empty_studio_turn_yields_only_the_same_holders_unchanged_fresh_frontier() {
        let channel = [1; 16];
        let index = StudioTarget::Index { channel };
        let score = StudioTarget::Score {
            channel,
            object: [2; 16],
        };
        let mut holder = PeerScan::default();
        let fresh = |target, head| WorkspaceStudioPull {
            pixel: None,
            target,
            doc_id: 15,
            cursor: None,
            frontier: Arc::new(StudioFrontier {
                seed: None,
                heads: vec![head],
            }),
        };
        let mut first = holder.take(fresh(index, [1; 32]));
        let second = holder.take(fresh(score, [2; 32]));
        holder.quiet.remember(&first, 100);
        holder.quiet.remember(&second, 101);
        assert!(holder.quiet.waiting(&first, 102));
        assert!(holder.quiet.waiting(&second, 102));
        assert!(!PeerScan::default().quiet.waiting(&first, 102));
        let newer = holder.take(fresh(index, [3; 32]));
        assert!(!holder.quiet.waiting(&newer, 102));
        assert!(!holder.quiet.waiting(&first, 100 + QuietPulls::INTERVAL_MS));
        first.common = Some([1; 32]);
        first.restart();
        assert!(!holder.quiet.waiting(&first, 102));
    }

    #[test]
    fn only_a_new_local_object_can_fill_the_unused_turn() {
        let channel = [3; 16];
        let index = StudioTarget::Index { channel };
        let score = StudioTarget::Score {
            channel,
            object: [4; 16],
        };
        let other = StudioTarget::Score {
            channel: [5; 16],
            object: [4; 16],
        };
        let drawing = StudioTarget::Flipnote {
            channel,
            object: [6; 16],
        };
        let mut sweep = PeerScan::default();
        let mut turns = sweep.pull_order(index, &[], index);
        for invalid in [None, Some(index), Some(other)] {
            fill_object_turn(&mut sweep, &mut turns, index, invalid);
            assert_eq!(turns, [Some(index), None]);
            assert_eq!((sweep.object_slot, sweep.consecutive), (0, 0));
        }
        fill_object_turn(&mut sweep, &mut turns, index, Some(score));
        fill_object_turn(&mut sweep, &mut turns, index, Some(drawing));
        assert_eq!(turns, [Some(index), Some(score)]);
        let mut object_first = [Some(drawing), Some(index)];
        fill_object_turn(&mut sweep, &mut object_first, index, Some(score));
        assert_eq!(object_first, [Some(drawing), Some(index)]);
        assert_eq!((sweep.object_slot, sweep.consecutive), (1, 1));
        assert_eq!(
            sweep.pull_order(index, &[score, drawing], index),
            [Some(drawing), Some(index)]
        );
    }

    #[test]
    fn a_known_score_gets_a_turn_before_the_next_remote_index_refresh() {
        let channel = [3; 16];
        let index = StudioTarget::Index { channel };
        let score = StudioTarget::Score {
            channel,
            object: [7; 16],
        };
        let mut sweep = PeerScan::default();
        assert_eq!(sweep.pull_order(index, &[], index), [Some(index), None]);
        // A delayed index response cannot block the first request for the newly
        // listed Score. Retain a first turn for the index on the following pass.
        assert_eq!(
            sweep.pull_order(index, &[score], score),
            [Some(score), Some(index)]
        );
        assert_eq!(
            sweep.pull_order(index, &[score], score),
            [Some(index), Some(score)]
        );
        assert_eq!(
            sweep.pull_order(index, &[score], score),
            [Some(score), Some(index)]
        );
    }

    #[test]
    fn each_peer_visits_each_indexed_object_independently() {
        let channel = [1; 16];
        let index = StudioTarget::Index { channel };
        let objects = [
            StudioTarget::Score {
                channel,
                object: [2; 16],
            },
            StudioTarget::Flipnote {
                channel,
                object: [3; 16],
            },
        ];
        let mut a = PeerScan::default();
        let mut b = PeerScan::default();
        for expected in objects {
            assert_eq!(a.object(&objects, index), Some(expected));
            assert_eq!(b.object(&objects, index), Some(expected));
        }
        let only_second = &objects[1..];
        assert_eq!(a.object(only_second, objects[0]), Some(objects[1]));
        let mut focus = PeerScan::default();
        let sequence = (0..6)
            .map(|_| focus.object(&objects, objects[0]).unwrap())
            .collect::<Vec<_>>();
        assert!(sequence.contains(&objects[1]));
    }
    #[test]
    fn repeatedly_restarting_peer_still_advances_its_other_object() {
        let channel = [4; 16];
        let objects = [
            StudioTarget::Score {
                channel,
                object: [3; 16],
            },
            StudioTarget::Score {
                channel,
                object: [5; 16],
            },
        ];
        let fresh = |target| WorkspaceStudioPull {
            pixel: None,
            target,
            doc_id: 72,
            frontier: Arc::new(StudioFrontier {
                heads: vec![[2; 32]],
                seed: None,
            }),
            cursor: None,
        };
        let mut sweep = PeerScan::default();
        let mut pass = sweep.take(fresh(objects[0]));
        pass.common = Some([9; 32]);
        for _ in 0..OBJECT_PAGE_QUANTUM {
            pass.restart();
            sweep.park(Some(pass));
            assert_eq!(sweep.object(&objects, objects[0]), Some(objects[0]));
            pass = sweep.take(fresh(objects[0]));
        }
        sweep.park(Some(pass));
        assert_eq!(sweep.object(&objects, objects[0]), Some(objects[1]));
        assert!(sweep.pending.is_empty());
        let resumed = sweep.take(fresh(objects[0]));
        assert_eq!(resumed.query.frontier.heads, vec![[9; 32]]);
        assert!(resumed.grant.is_none());
    }

    #[test]
    fn continuation_keeps_its_object_turn_and_restarts_at_a_committed_common_head() {
        let channel = [1; 16];
        let index = StudioTarget::Index { channel };
        let targets = (0..64)
            .map(|n| StudioTarget::Score {
                channel,
                object: [n; 16],
            })
            .collect::<Vec<_>>();
        let mut pass = PendingPull {
            fresh: false,
            query: WorkspaceStudioPull {
                pixel: None,
                target: targets[17],
                doc_id: 8,
                frontier: Arc::new(StudioFrontier {
                    heads: vec![[6; 32], [7; 32]],
                    seed: Some([8; 32]),
                }),
                cursor: Some([1; catcoms_replication::studio::catchup::STUDIO_CURSOR_BYTES]),
            },
            grant: None,
            common: Some([9; 32]),
            entries: 32,
        };
        // The provider reported expiry after the 32-operation first page. The
        // next query preserves its proven prefix despite the extra local branch.
        pass.restart();
        assert_eq!(pass.query.frontier.heads, vec![[9; 32]]);
        assert_eq!(pass.query.frontier.seed, Some([8; 32]));
        assert!(pass.query.cursor.is_none());
        let mut sweep = PeerScan::default();
        sweep.park(Some(pass));
        assert_eq!(sweep.object(&targets, index), Some(targets[17]));
        // A deletion drops the pending history and unblocks other objects.
        assert_eq!(sweep.object(&targets[18..], targets[17]), Some(targets[18]));
        assert!(sweep.pending.is_empty());
    }
}
