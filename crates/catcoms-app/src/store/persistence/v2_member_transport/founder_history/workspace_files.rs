//! Two short founder turns surround the source worker. Only a still-listed and
//! attested ciphertext can be read. The read owns the physical account lease
//! and cache owner, but never owns an MLS device or the member turn.
use super::*;
use crate::store::persistence::workspace_wiki::{WikiBinding, WorkspaceBlobs};
use catcoms_storage::{Cid, VaultPhysicalWorkLease};
use catcoms_sync::file_service::read::{FileReadCompletion, FileReadTask};
use catcoms_sync::owner_v2::WorkspaceFileWindow;
use std::sync::atomic::{AtomicU64, Ordering};

pub(in crate::store) const REPLY_BYTES: usize =
    4 * catcoms_rt::WORKSPACE_FILE_RESPONSE_MAX_BYTES + 4096;
pub(in crate::store) struct PageTurn<'a> {
    pub incoming: &'a NativeChatMemberDependencyIncoming,
    pub grants: &'a FounderHistoryProvider,
    pub cached: Option<&'a Arc<NativeWorkspaceSourceRead>>,
}

/// Fixed one-second admission windows count sealed 256 KiB pages. The process
/// budget survives reconnects. A rejected grant never consumes a process slot.
#[derive(Default)]
pub(in crate::store) struct PageRate {
    start: u64,
    used: u32,
}
impl PageRate {
    fn available(&mut self, now: u64, limit: u32) -> bool {
        if now.saturating_sub(self.start) >= 1000 {
            self.start = now;
            self.used = 0;
        }
        self.used < limit
    }
}
fn reserve_page(now: u64, grant: &mut PageRate, process: &mut PageRate) -> Result<(), Refusal> {
    if !grant.available(now, 16) || !process.available(now, 64) {
        return Err(Refusal::Busy);
    }
    grant.used += 1;
    process.used += 1;
    Ok(())
}
static PROCESS_PAGES: Mutex<PageRate> = Mutex::new(PageRate { start: 0, used: 0 });

/// Only new verified offsets extend the idle lease. Replays and progress at
/// the end of the absolute lease cannot pin a paid source chunk indefinitely.
struct CacheLife {
    born: u64,
    last_progress: u64,
    high_water: usize,
}
impl CacheLife {
    fn new(now: u64) -> Self {
        Self {
            born: now,
            last_progress: now,
            high_water: 0,
        }
    }
    fn until(&self) -> u64 {
        self.born
            .saturating_add(120_000)
            .min(self.last_progress.saturating_add(30_000))
    }
    fn advanced(&mut self, end: usize, now: u64) {
        if end > self.high_water && now < self.until() {
            self.high_water = end;
            self.last_progress = now;
        }
    }
}

/// Both provider roles retain an exact signed, session-bound Discovery grant. The grant
/// allocation itself identifies reuse across page windows, including a reconnect at the same IP.
pub(in crate::store) trait FilePeer: RequestAuthority {
    fn remote(&self) -> &DiscoveredV2Member;
    fn pages(&self) -> &Mutex<PageRate>;
    fn studio_pages(&self) -> &Mutex<PageRate>;
    fn copy_pages(&self) -> &Mutex<PageRate>;
}
impl FilePeer for Grant {
    fn remote(&self) -> &DiscoveredV2Member {
        &self.remote
    }
    fn copy_pages(&self) -> &Mutex<PageRate> {
        &self.copy_pages
    }
    fn studio_pages(&self) -> &Mutex<PageRate> {
        &self.studio_pages
    }
    fn pages(&self) -> &Mutex<PageRate> {
        &self.pages
    }
}

/// Charge authenticated pulls before preparing a physical P1 source. One slow
/// member cannot spend all of the process allowance or the separate file credits.
pub(in crate::store) fn reserve_studio_pull(grant: &dyn FilePeer, now: u64) -> Result<(), Refusal> {
    static PROCESS: Mutex<PageRate> = Mutex::new(PageRate { start: 0, used: 0 });
    charge_studio_page(grant.studio_pages(), &PROCESS, now)
}

/// Independent allowance for authenticated author-copy point lookups; exhausted
/// receipt work cannot spend a Studio or file allowance during normal catch-up.
pub(in crate::store) fn reserve_author_copy(grant: &dyn FilePeer, now: u64) -> Result<(), Refusal> {
    static PROCESS: Mutex<PageRate> = Mutex::new(PageRate { start: 0, used: 0 });
    charge_studio_page(grant.copy_pages(), &PROCESS, now)
}

fn charge_studio_page(
    contact: &Mutex<PageRate>,
    process: &Mutex<PageRate>,
    now: u64,
) -> Result<(), Refusal> {
    let mut local = contact.try_lock().map_err(|_| Refusal::Busy)?;
    let mut global = process.try_lock().map_err(|_| Refusal::Busy)?;
    if !local.available(now, 2) || !global.available(now, 12) {
        // An exhausted quota ends this request. A busy mutex took no credit
        // and can be retried briefly on the same transport waiter.
        return Err(Refusal::Pressure);
    }
    local.used += 1;
    global.used += 1;
    Ok(())
}

struct SourceScope {
    caller: RequestCancellation,
    grant: Arc<dyn FilePeer>,
    index: Arc<AtomicU64>,
    revision: u64,
    _blobs: WorkspaceBlobs,
    _physical: VaultPhysicalWorkLease,
}
catcoms_rt::redacted_debug! {SourceScope;NativeWorkspaceSourceRead;NativeWorkspaceSourceTask;}
#[async_trait::async_trait]
impl RequestAuthority for SourceScope {
    fn authorized(&self) -> bool {
        self.index.load(Ordering::SeqCst) == self.revision
            && self.grant.authorized()
            && !self.caller.is_cancelled()
    }
    async fn revoked(&self) {
        let mut scope = self.caller.clone();
        while self.authorized() {
            tokio::select! {_=scope.cancelled()=>return,_=self.grant.revoked()=>return,_=SystemClock.sleep(Duration::from_millis(50))=>{}}
        }
    }
}
/// A single paid ciphertext may answer consecutive windows on the same signed
/// connection. A manifest change invalidates it, even if the cache still has the bytes.
pub struct NativeWorkspaceSourceRead {
    window: WorkspaceFileWindow,
    scope: Arc<SourceScope>,
    read: FileReadCompletion,
    life: Mutex<CacheLife>,
}
impl NativeWorkspaceSourceRead {
    /// Monotonic release time for the source worker's single cached chunk.
    pub fn cache_deadline_ms(&self) -> u64 {
        self.life.lock().map(|life| life.until()).unwrap_or(0)
    }
}
#[async_trait::async_trait]
impl RequestAuthority for NativeWorkspaceSourceRead {
    fn authorized(&self) -> bool {
        self.scope.authorized() && self.read.storage_is_current()
    }
    async fn revoked(&self) {
        while self.authorized() {
            tokio::select! {_=self.scope.revoked()=>return,_=SystemClock.sleep(Duration::from_millis(50))=>{}}
        }
    }
}
pub struct NativeWorkspaceSourceTask {
    window: WorkspaceFileWindow,
    scope: Arc<SourceScope>,
    task: FileReadTask,
    waiting: Arc<dyn RequestAuthority>,
}
impl NativeWorkspaceSourceTask {
    /// The caller executes this on the blocking pool after releasing the member turn.
    pub fn read(self) -> Option<Arc<NativeWorkspaceSourceRead>> {
        if !self.waiting.authorized() {
            return None;
        }
        let read = self.task.run();
        if !self.waiting.authorized() || !self.scope.authorized() || !read.storage_is_current() {
            return None;
        }
        Some(Arc::new(NativeWorkspaceSourceRead {
            window: self.window,
            scope: self.scope,
            read,
            life: Mutex::new(CacheLife::new(SystemClock.monotonic_ms())),
        }))
    }
}
pub(in crate::store) fn serve(
    access: V2FounderMemberDependencyAccess<'_>,
    verifier: &V2GeneralPrefixVerifier,
    turn: PageTurn<'_>,
    owner: (&ServerStore, WikiBinding),
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<super::super::FounderReceiveOutcome, Refusal> {
    let (peer, _) = turn.incoming.current_data().ok_or(Refusal::Cancelled)?;
    let connection = turn
        .incoming
        .observe_connection()
        .ok_or(Refusal::Cancelled)?;
    let grant = turn.grants.approved(peer, &connection)?;
    let endpoint = access
        .peer_responder(verifier, grant.remote())
        .map_err(|_| Refusal::Stale)?;
    serve_selected(
        SelectedFilePeer {
            endpoint,
            grant,
            observed: access.into_observation(),
            scope: turn.grants.original.clone(),
        },
        turn.incoming,
        turn.cached,
        owner,
        fee,
        rng,
    )
}

pub(in crate::store) struct SelectedFilePeer<'a> {
    pub endpoint: catcoms_sync::owner_v2::WorkspacePeerResponder<'a>,
    pub grant: Arc<dyn FilePeer>,
    pub observed: V2MemberPublicationObservation,
    pub scope: RequestCancellation,
}

pub(in crate::store) fn serve_selected(
    selected: SelectedFilePeer<'_>,
    incoming: &NativeChatMemberDependencyIncoming,
    cached: Option<&Arc<NativeWorkspaceSourceRead>>,
    owner: (&ServerStore, WikiBinding),
    fee: CatalogReadReservation,
    rng: &mut impl CryptoRngCore,
) -> Result<super::super::FounderReceiveOutcome, Refusal> {
    use super::super::FounderReceiveOutcome as Outcome;
    let SelectedFilePeer {
        endpoint,
        grant,
        observed,
        scope,
    } = selected;
    let (_, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
    let waiting = incoming.cancellation_authority();
    let request = endpoint
        .open_file_page_request(wire)
        .map_err(|_| Refusal::Stale)?;
    let window = request.window();
    if !waiting.authorized() {
        return Err(Refusal::Cancelled);
    }
    let now = SystemClock.monotonic_ms();
    if let Some(held) = cached.filter(|held| {
        let origin = WorkspaceFileWindow {
            offset: window.offset,
            ..held.window
        };
        now < held.cache_deadline_ms()
            && origin == window
            && Arc::ptr_eq(&held.scope.grant, &grant)
            && held.authorized()
    }) {
        let content = held.read.result().ok().flatten().ok_or(Refusal::Stale)?;
        let end = content
            .bytes()
            .len()
            .min(window.offset as usize + catcoms_sync::owner_v2::WORKSPACE_PAGE_BYTES);
        if end <= window.offset as usize {
            return Err(Refusal::Stale);
        }
        {
            let mut per_grant = grant.pages().try_lock().map_err(|_| Refusal::Busy)?;
            let mut aggregate = PROCESS_PAGES.try_lock().map_err(|_| Refusal::Busy)?;
            reserve_page(now, &mut per_grant, &mut aggregate)?;
        }
        let wire = endpoint
            .seal_file_page(&request, content, rng)
            .map_err(|_| Refusal::Stale)?;
        if !held.authorized() || !waiting.authorized() {
            return Err(Refusal::Cancelled);
        }
        held.life
            .lock()
            .map_err(|_| Refusal::Stale)?
            .advanced(end, now);
        return Ok(Outcome::Dependency(FounderDependencyReply {
            wire: wire.into(),
            observation: observed,
            requester: None,
            approval: Some(held.clone()),
            fee,
        }));
    }
    if cached.is_some() {
        return Ok(Outcome::ReleaseFileRead);
    }
    let (store, binding) = owner;
    // Independent of reconnects and request IDs. Charge a new physical read at
    // most four times a second on this original mount. Subsequent windows reuse it.
    store
        .workspace_file_next_read
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |next| {
            (next <= now).then_some(now.saturating_add(250))
        })
        .map_err(|_| Refusal::Busy)?;
    let caller = observed.constrain(scope);
    let (task, scope) = store
        .with_workspace_wiki(
            &binding,
            || {
                if waiting.authorized() && grant.authorized() {
                    Ok(())
                } else {
                    Err(refused())
                }
            },
            rng,
            |replica, _| {
                let cid = Cid::from_bytes(window.file);
                let rows = crate::read_file_rows(replica.doc.doc(), binding.group())
                    .map_err(|_| refused())?
                    .into_iter()
                    .map(|(_, row)| row)
                    .collect::<Vec<_>>();
                let manifest =
                    crate::file_resolution::attested_variant(&rows, &cid, &window.manifest)
                        .ok_or_else(refused)?;
                let reference = manifest
                    .chunks
                    .get(window.index as usize)
                    .filter(|r| r.ciphertext_cid.as_bytes() == &window.ciphertext)
                    .ok_or_else(refused)?;
                let blobs = store.workspace_file_store(&binding)?;
                let scope = Arc::new(SourceScope {
                    caller,
                    grant: grant.clone(),
                    index: store.workspace_file_generation.clone(),
                    revision: store.workspace_file_generation.load(Ordering::SeqCst),
                    _physical: store._session.retain_for_physical_work(),
                    _blobs: blobs.clone(),
                });
                let blobs = blobs.try_lock().map_err(|_| AppError::ChatV2RegistryBusy)?;
                let task = crate::file_source::runtime()
                    .prepare(
                        binding.group(),
                        &**blobs,
                        &reference.ciphertext_cid,
                        catcoms_sync::file_service::read::MAX_SOURCE_CHUNK,
                        scope.clone(),
                    )
                    .map_err(|e| match e {
                        catcoms_sync::file_service::read::SourceReadError::Busy => {
                            AppError::ChatV2RegistryBusy
                        }
                        _ => refused(),
                    })?;
                Ok(((task, scope), false))
            },
        )
        .map_err(|e| match e {
            AppError::ChatV2RegistryBusy => Refusal::Busy,
            _ => Refusal::Unavailable,
        })?;
    Ok(Outcome::FileRead(NativeWorkspaceSourceTask {
        window,
        scope,
        task,
        waiting,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_idle_lease_renews_only_on_progress_with_an_absolute_cap() {
        let mut life = CacheLife::new(100);
        life.advanced(1, 20_100);
        assert_eq!(life.until(), 50_100);
        life.advanced(1, 40_100);
        assert_eq!(life.until(), 50_100);
        for (end, now) in [(2, 49_100), (3, 75_100), (4, 99_100)] {
            life.advanced(end, now);
        }
        assert_eq!(life.until(), 120_100);
        life.advanced(5, 120_100);
        assert_eq!(life.high_water, 4);
    }

    #[test]
    fn studio_lock_contention_costs_nothing_and_exhaustion_leaves_the_next_peer_eligible() {
        let contact = Mutex::new(PageRate::default());
        let process = Mutex::new(PageRate::default());
        let locked = process.lock().unwrap();
        assert_eq!(
            charge_studio_page(&contact, &process, 100),
            Err(Refusal::Busy)
        );
        drop(locked);
        assert_eq!(contact.lock().unwrap().used, 0);
        charge_studio_page(&contact, &process, 100).unwrap();
        charge_studio_page(&contact, &process, 100).unwrap();
        assert_eq!(
            charge_studio_page(&contact, &process, 101),
            Err(Refusal::Pressure)
        );
        let another = Mutex::new(PageRate::default());
        charge_studio_page(&another, &process, 101).unwrap();
        assert_eq!(process.lock().unwrap().used, 3);
    }

    #[test]
    fn source_egress_caps_apply_to_both_the_contact_and_reconnected_process() {
        let mut process = PageRate::default();
        for _ in 0..4 {
            let mut grant = PageRate::default();
            for _ in 0..16 {
                reserve_page(10, &mut grant, &mut process).unwrap();
            }
            assert!(reserve_page(999, &mut grant, &mut process).is_err());
        }
        let mut new_grant = PageRate::default();
        assert!(reserve_page(999, &mut new_grant, &mut process).is_err());
        assert_eq!(new_grant.used, 0);
        assert!(reserve_page(1010, &mut new_grant, &mut process).is_ok());
    }
}
