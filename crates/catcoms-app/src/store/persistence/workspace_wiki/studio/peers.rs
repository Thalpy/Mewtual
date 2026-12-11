//! Cooperative pulls share the existing admission's P1 store. The detached
//! graph carries public context only. Each use checks the current original
//! wrapper again before retaining plaintext or committing an inbound page.
use super::*;
use crate::store::epoch_studio::PreparedStudioSource;
use catcoms_replication::studio::{
    catchup::{StudioPageOutcome, StudioPageProvider},
    StudioKind, StudioProjection, StudioTarget,
};
use catcoms_rt::{Clock, RequestCancellation};
use catcoms_sync::owner_v2::{
    OpenedWorkspaceStudioQuery, WorkspaceStudioPixel as Pixel, WorkspaceStudioPull,
};

catcoms_rt::redacted_debug! {NativeStudioPeerAction; NativeStudioPager; NativeStudioPeerResult; NativeStudioAnswer;}
pub struct NativeStudioAnswer(
    pub(in crate::store) Arc<OpenedWorkspaceStudioQuery>,
    pub(in crate::store) StudioPageOutcome,
    pub(in crate::store) Option<Zeroizing<Vec<u8>>>,
    pub(super) Option<RequestCancellation>,
);
impl NativeStudioAnswer {
    pub(in crate::store) fn scope(&self, scope: RequestCancellation) -> RequestCancellation {
        match &self.3 {
            Some(changes) => scope.require_also(Arc::new(changes.clone())),
            None => scope,
        }
    }
    pub(in crate::store) fn bytes(&self) -> Option<&[u8]> {
        self.2.as_ref().map(|v| v.as_slice())
    }
}
/// Online receiver grant and paid original network waiter. The member runtime
/// reselects this same grant before any prepared answer can leave the node.
pub struct NativeStudioInbound {
    pub(in crate::store) request: catcoms_net::NativeChatMemberDependencyIncoming,
    pub(in crate::store) proof: StudioQueryGrant,
}

/// Only the outer membership turn can bind this proof to the original
/// one-shot responder, after its final identity and cancellation checks.
pub(in crate::store) struct StudioQueryGrant {
    pub(in crate::store) opened: Arc<OpenedWorkspaceStudioQuery>,
    pub(in crate::store) grant: Arc<dyn crate::store::persistence::v2_member_transport::founder_history::workspace_files::FilePeer>,
    pub(in crate::store) scope: RequestCancellation,
    pub(in crate::store) fee:Arc<crate::store::critical_namespaces::read_pool::CatalogReadReservation>,
}
catcoms_rt::redacted_debug! {NativeStudioInbound; StudioQueryGrant;}

impl StudioQueryGrant {
    pub(in crate::store) fn admit(
        self,
        incoming: &mut Option<catcoms_net::NativeChatMemberDependencyIncoming>,
    ) -> Result<NativeStudioInbound, crate::store::V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_transport::founder_history::workspace_files::reserve_studio_pull;
        use crate::store::V2MemberSaveRefusal as Refusal;
        if self.scope.is_cancelled() || incoming.as_ref().and_then(|r| r.current_data()).is_none() {
            return Err(Refusal::Cancelled);
        }
        // Row postchecks and the large reservation precede this charge. There
        // are no retryable steps between spending it and taking the responder.
        reserve_studio_pull(&*self.grant, catcoms_rt::SystemClock.monotonic_ms())?;
        Ok(NativeStudioInbound {
            request: incoming.take().ok_or(Refusal::Cancelled)?,
            proof: self,
        })
    }
}
impl NativeStudioInbound {
    pub fn scope(&self) -> RequestCancellation {
        // Waiting authorizes detached page preparation. The waiter retires when
        // the mesh receives the prepared reply, before its final send check.
        // Keep mount, membership and grant in the independent egress scope.
        self.proof
            .scope
            .clone()
            .require_also(self.request.cancellation_authority())
    }
    pub fn action(&self, pager: Arc<NativeStudioPager>) -> NativeStudioPeerAction {
        NativeStudioPeerAction::Respond(self.proof.opened.clone(), pager)
    }
}
pub enum NativeStudioPeerAction {
    Frontier(StudioTarget),
    /// Page through the open editor's playable frames. Never download every
    /// indexed object's media merely because someone opened the Studio tab.
    NextPixel(StudioTarget, usize),
    InstallPixel(Arc<crate::store::NativeWorkspacePage>),
    Respond(Arc<OpenedWorkspaceStudioQuery>, Arc<NativeStudioPager>),
    Ingest(Arc<crate::store::NativeWorkspacePage>),
}
impl NativeStudioPeerAction {
    fn target(&self) -> Result<StudioTarget, AppError> {
        match self {
            Self::Frontier(t) | Self::NextPixel(t, ..) => Ok(*t),
            Self::Respond(q, _) => Ok(q.target()),
            Self::Ingest(p) | Self::InstallPixel(p) => {
                p.studio_page().map(|p| p.target).ok_or_else(refused)
            }
        }
    }
}
/// A new installed service remints its cursor MAC. No source, device, or
/// writable group secret lives in the network worker.
pub struct NativeStudioPager {
    clock: Arc<dyn Clock>,
    provider: Mutex<Option<StudioPageProvider>>,
}
impl NativeStudioPager {
    pub(super) fn preflight(
        &self,
        access: &mut StudioAccess<'_>,
        query: &Arc<OpenedWorkspaceStudioQuery>,
        before_use: &BeforeStudioUse,
    ) -> Result<bool, AppError> {
        let mut slot = before_use.lock(&self.provider)?;
        let provider = slot.get_or_insert_with(|| {
            StudioPageProvider::new(
                access.device_id(),
                self.clock.clone(),
                &mut access.storage_rng(),
            )
        });
        Ok(access.preflight_page(provider, query)?)
    }
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            provider: Mutex::new(None),
        }
    }
}
pub enum NativeStudioPeerResult {
    Frontier(WorkspaceStudioPull, Vec<StudioTarget>),
    PixelQuery(Option<WorkspaceStudioPull>, usize),
    PixelInstalled(bool),
    Answer(NativeStudioAnswer),
    Applied((usize, Option<[u8; 32]>)),
}
pub(super) struct PeerJob {
    prepared: Arc<NativeStudioPreparation>,
    target: StudioTarget,
    action: NativeStudioPeerAction,
    scope: RequestCancellation,
    source: Mutex<Option<PreparedStudioSource>>,
    pending_local: Option<([u8; 32], catcoms_replication::LocalIntent)>,
    inventory: Option<EpochStorageInventory>,
    // One graph per worker. Keep this debit through durable ingress and never
    // release it just because the caller detached from a blocking task.
    _slot: Arc<tokio::sync::OwnedSemaphorePermit>,
}
impl NativeStudioPreparation {
    /// Each selected row has at most one scan and one incoming Studio request.
    /// Queue those already-paid jobs fairly, release the row while waiting, and
    /// keep the graph slot through commit even if a blocking task detaches.
    pub async fn peer(
        self,
        action: NativeStudioPeerAction,
        scope: RequestCancellation,
        mut rng: impl CryptoRngCore + Send + 'static,
    ) -> Result<NativeStudioRequest, AppError> {
        if let NativeStudioPeerAction::Respond(query, pager) = &action {
            if !self
                .approved_query
                .as_ref()
                .is_some_and(|(q, p)| Arc::ptr_eq(q, query) && Arc::ptr_eq(p, pager))
            {
                return Err(refused());
            }
        }
        static SLOTS: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
        let slots = SLOTS.get_or_init(|| Arc::new(tokio::sync::Semaphore::new(2)));
        let mut scope = graph_scope(scope, &self.caller, &self.mount);
        let paid = wait_for_graph(slots, &mut scope).await?;
        tokio::task::spawn_blocking(move || self.rebuild_peer(action, scope, paid, &mut rng))
            .await
            .map_err(|_| refused())?
    }

    fn rebuild_peer(
        self,
        action: NativeStudioPeerAction,
        scope: RequestCancellation,
        paid: tokio::sync::OwnedSemaphorePermit,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeStudioRequest, AppError> {
        self.current()?;
        if scope.is_cancelled() {
            return Err(refused());
        }
        let target = action.target()?;
        let number = u64::from_be_bytes(self.binding[..8].try_into().unwrap());
        let (capture, inventory, pending_local) = {
            let mut guard = self.slot.lock().map_err(|_| refused())?;
            if guard.is_none() {
                *guard = Some(Box::new(self.open()?));
            }
            let child = guard.as_mut().ok_or_else(refused)?;
            self.bind(child, rng)?;
            child.current_members()?;
            let source = child
                .store
                .capture_native_studio_source(number, &self.context, target)?;
            let inventory = if matches!(action, NativeStudioPeerAction::Ingest(_)) {
                let mut scan = child.store.scan_epoch_storage_with_studio()?;
                while !scan.step()?.complete {
                    if scope.is_cancelled() {
                        return Err(refused());
                    }
                    self.current()?;
                }
                Some(scan.finish()?)
            } else {
                None
            };
            let mut pending_local = None;
            if let NativeStudioPeerAction::Respond(query, _) = &action {
                if let Some(pixel) = query.pixel {
                    if let Some(digest) =
                        child
                            .media
                            .pending(&self, target, query.request().doc_id, pixel)?
                    {
                        let document = target
                            .document(&self.context.group)
                            .map_err(|_| refused())?;
                        let ledger = child
                            .store
                            .load_epoch_intents_structural(number, &document)?;
                        if !ledger.is_overlay(&pixel.operation) {
                            if let Some((_, intent)) =
                                ledger.pending().find(|(id, _)| **id == pixel.operation)
                            {
                                let exact = intent.operation.encode().map_err(|_| refused())?;
                                if intent.author == self.context.actor
                                    && blake3::hash(&exact).as_bytes() == &digest
                                {
                                    pending_local = Some((digest, intent.clone()));
                                }
                            }
                        }
                    }
                }
            }
            (source, inventory, pending_local)
        };
        let source = capture.map(|c| c.rebuild()).transpose()?;
        if scope.is_cancelled() {
            return Err(refused());
        }
        self.current()?;
        Ok(NativeStudioRequest::new(Command::Peer(Box::new(PeerJob {
            prepared: Arc::new(self),
            target,
            action,
            scope,
            source: Mutex::new(source),
            inventory,
            pending_local,
            _slot: Arc::new(paid),
        }))))
    }
}
impl PeerJob {
    pub(super) fn channel(&self) -> [u8; 16] {
        self.target.channel()
    }
    pub(super) fn run(
        &self,
        job: &StudioJob<'_>,
        id: [u8; 32],
        access: &mut StudioAccess<'_>,
    ) -> Result<NativeStudioResult, AppError> {
        let original = &self.prepared;
        if self.scope.is_cancelled()
            || original.binding != id
            || !Arc::ptr_eq(&original.slot, &job.store.workspace_studio)
            || access.member_context()? != original.context
        {
            return Err(refused());
        }
        original.current()?;
        let mut slot = job.before_use.lock(&original.slot)?;
        let child = slot.as_mut().ok_or_else(refused)?;
        child.current_members()?;
        let number = u64::from_be_bytes(id[..8].try_into().unwrap());
        if child.members.get(&number) != Some(&id) {
            return Err(refused());
        }
        // Reserve the cursor provider before taking the rebuilt graph. Either
        // lock can yield the same affine job to a later membership turn.
        let mut provider_slot = match &self.action {
            NativeStudioPeerAction::Respond(_, pager) => {
                Some(job.before_use.lock(&pager.provider)?)
            }
            _ => None,
        };
        let rebuilt = self.source.lock().map_err(|_| refused())?.take();
        let mut held =
            child
                .store
                .select_native_studio_source(number, access, self.target, rebuilt)?;
        let result = match &self.action {
            NativeStudioPeerAction::Frontier(target) => {
                let mut empty;
                let unit = if let Some(state) = &mut held {
                    state.native_unit()
                } else {
                    empty = access.restore(*target, None)?;
                    &mut empty
                };
                let mut objects = Vec::new();
                if matches!(target, StudioTarget::Index { .. }) {
                    if let StudioProjection::Index(index) =
                        unit.projection().map_err(|_| refused())?
                    {
                        for (object, entry) in index.objects {
                            let Some(creation) = entry.creations.first() else {
                                continue;
                            };
                            objects.push(match creation.value.kind {
                                StudioKind::Score => StudioTarget::Score {
                                    channel: target.channel(),
                                    object,
                                },
                                StudioKind::Flipnote => StudioTarget::Flipnote {
                                    channel: target.channel(),
                                    object,
                                },
                            });
                        }
                    }
                }
                NativeStudioPeerResult::Frontier(
                    WorkspaceStudioPull {
                        pixel: None,
                        target: *target,
                        doc_id: unit.doc_id(),
                        frontier: Arc::new(unit.catchup_frontier()),
                        cursor: None,
                    },
                    objects,
                )
            }
            NativeStudioPeerAction::NextPixel(target, start) => {
                let mut next = 0;
                let mut found = None;
                if let Some(state) = &held {
                    if state.phase() == catcoms_replication::EpochPhase::Open {
                        if let StudioProjection::Flipnote(view) = state.projection()? {
                            let count = view.timeline.len();
                            for offset in 0..count.min(64) {
                                let i = (start % count + offset) % count;
                                next = (i + 1) % count;
                                let Some(pixel) = playable_pixel(&view, view.timeline[i]) else {
                                    continue;
                                };
                                if child.media.recently_verified(
                                    original,
                                    *target,
                                    state.doc_id(),
                                    pixel,
                                    catcoms_rt::SystemClock.monotonic_ms(),
                                )? {
                                    continue;
                                }
                                found = Some(WorkspaceStudioPull {
                                    pixel: Some(Arc::new(pixel)),
                                    target: *target,
                                    doc_id: state.doc_id(),
                                    frontier: Arc::new(
                                        catcoms_replication::studio::catchup::StudioFrontier {
                                            heads: Vec::new(),
                                            seed: None,
                                        },
                                    ),
                                    cursor: None,
                                });
                                break;
                            }
                        }
                    }
                }
                if let Some(query) = found {
                    let pixel = *query.pixel.as_deref().ok_or_else(refused)?;
                    let changes =
                        RequestCancellation::new(child.pixel_generation.subscribe(), None);
                    let scope = self
                        .scope
                        .clone()
                        .require_also(Arc::new(changes))
                        .retain_custody(self._slot.clone());
                    return Ok(NativeStudioPhysical::job(
                        original.clone(),
                        scope,
                        *target,
                        query.doc_id,
                        pixel,
                        media::PhysicalAction::Inspect(query, next),
                    ));
                }
                NativeStudioPeerResult::PixelQuery(None, next)
            }
            NativeStudioPeerAction::InstallPixel(original_page) => {
                let page = original_page.studio_page().ok_or_else(refused)?;
                let (pixel, bytes) = page.pixel.as_ref().ok_or_else(refused)?;
                let authorized = if let Some(state) = &held {
                    state.doc_id() == page.doc_id && selects_pixel(state, *pixel)?
                } else {
                    false
                };
                if authorized && !bytes.is_empty() {
                    let changes =
                        RequestCancellation::new(child.pixel_generation.subscribe(), None);
                    let scope = self
                        .scope
                        .clone()
                        .require_also(Arc::new(changes))
                        .retain_custody(self._slot.clone());
                    return Ok(NativeStudioPhysical::job(
                        original.clone(),
                        scope,
                        page.target,
                        page.doc_id,
                        *pixel,
                        media::PhysicalAction::Install(original_page.clone()),
                    ));
                } else {
                    NativeStudioPeerResult::PixelInstalled(false)
                }
            }
            NativeStudioPeerAction::Respond(query, pager) => {
                if let Some(pixel) = query.pixel {
                    if let Some(state) = &held {
                        if state.doc_id() == query.request().doc_id && selects_pixel(state, pixel)?
                        {
                            let changes =
                                RequestCancellation::new(child.pixel_generation.subscribe(), None);
                            let scope = self
                                .scope
                                .clone()
                                .require_also(Arc::new(changes.clone()))
                                .retain_custody(self._slot.clone());
                            return Ok(NativeStudioPhysical::job(
                                original.clone(),
                                scope,
                                self.target,
                                state.doc_id(),
                                pixel,
                                media::PhysicalAction::Serve(
                                    query.clone(),
                                    changes,
                                    match &self.pending_local {
                                        Some((digest, intent))
                                            if state.contains_exact_operation(
                                                intent.author,
                                                &intent.operation,
                                            )? =>
                                        {
                                            Some(*digest)
                                        }
                                        _ => None,
                                    },
                                ),
                            ));
                        }
                    }
                    return Ok(NativeStudioResult::Peer(NativeStudioPeerResult::Answer(
                        NativeStudioAnswer(query.clone(), StudioPageOutcome::Restart, None, None),
                    )));
                }
                let answer = if let Some(state) = &mut held {
                    let provider = provider_slot
                        .as_mut()
                        .ok_or_else(refused)?
                        .get_or_insert_with(|| {
                            StudioPageProvider::new(
                                access.device_id(),
                                pager.clock.clone(),
                                &mut access.storage_rng(),
                            )
                        });
                    access.serve_page(state.native_unit(), provider, query)?
                } else {
                    StudioPageOutcome::Restart
                };
                NativeStudioPeerResult::Answer(NativeStudioAnswer(
                    query.clone(),
                    answer,
                    None,
                    None,
                ))
            }
            NativeStudioPeerAction::Ingest(original_page) => {
                let page = original_page.studio_page().ok_or_else(refused)?;
                let inventory = self.inventory.as_ref().ok_or_else(refused)?;
                let mut budget = child.store.studio_storage_budget_for_group(
                    number,
                    access.group(),
                    inventory,
                    true,
                )?;
                child.retire_pixel_reads();
                child.store.studio_write_scope = Some(self.scope.clone());
                let result =
                    child
                        .store
                        .ingest_native_studio_page(number, access, page, held, &mut budget);
                child.store.studio_write_scope = None;
                NativeStudioPeerResult::Applied(result?)
            }
        };
        original.current()?;
        child.current_members()?;
        if self.scope.is_cancelled() {
            return Err(refused());
        }
        Ok(NativeStudioResult::Peer(result))
    }
}

/// Only the visible, playable selection of an open, checked P1 source can
/// authorize a transfer. Hidden frames, tombstones and conflicting alternatives
/// remain in the projection for editing but cannot turn a CID into a vault read.
fn selects_pixel(state: &crate::store::EpochStudioState, pixel: Pixel) -> Result<bool, AppError> {
    if state.phase() != catcoms_replication::EpochPhase::Open {
        return Ok(false);
    }
    let StudioProjection::Flipnote(view) = state.projection()? else {
        return Ok(false);
    };
    Ok(playable_pixel(&view, pixel.frame) == Some(pixel))
}
fn playable_pixel(
    view: &catcoms_replication::studio::FlipnoteFrameProjection,
    frame: [u8; 16],
) -> Option<Pixel> {
    if view.tombstones.contains_key(&frame) || view.over_cap.contains_key(&frame) {
        return None;
    }
    let value = &view.frames.get(&frame)?.pixels.selected;
    let bytes = u32::try_from(value.value.bytes).ok()?;
    if bytes == 0 || bytes as usize > crate::creative::PIX_MAX_BYTES {
        return None;
    }
    Some(Pixel {
        frame,
        operation: value.source.op_id,
        cid: value.value.cid,
        bytes,
    })
}

// A mounted row can outlive its selected MLS prefix while another vault holds
// both graph slots. Revoke its queued physical lease on any original loss.
fn graph_scope(
    scope: RequestCancellation,
    caller: &RequestCancellation,
    mount: &RequestCancellation,
) -> RequestCancellation {
    scope
        .require_also(Arc::new(caller.clone()))
        .require_also(Arc::new(mount.clone()))
}

async fn wait_for_graph(
    slots: &Arc<tokio::sync::Semaphore>,
    scope: &mut RequestCancellation,
) -> Result<tokio::sync::OwnedSemaphorePermit, AppError> {
    tokio::select! {
        biased;
        _ = scope.cancelled() => Err(refused()),
        paid = slots.clone().acquire_owned() => paid.map_err(|_| refused()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn retired_studio_page_leaves_the_graph_queue_before_active_work_finishes() {
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let active = slots.clone().acquire_owned().await.unwrap();
        for lost in 0..3 {
            let (action, action_rx) = tokio::sync::watch::channel(false);
            let (caller, caller_rx) = tokio::sync::watch::channel(false);
            let (mount, mount_rx) = tokio::sync::watch::channel(false);
            let mut scope = graph_scope(
                RequestCancellation::new(action_rx, None),
                &RequestCancellation::new(caller_rx, None),
                &RequestCancellation::new(mount_rx, None),
            );
            let mut waiting = std::pin::pin!(wait_for_graph(&slots, &mut scope));
            std::future::poll_fn(|cx| {
                assert!(std::future::Future::poll(waiting.as_mut(), cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            [&action, &caller, &mount][lost].send_replace(true);
            assert!(waiting.await.is_err());
            assert_eq!(slots.available_permits(), 0);
        }
        drop(active);
        assert_eq!(slots.available_permits(), 1);
    }
}
