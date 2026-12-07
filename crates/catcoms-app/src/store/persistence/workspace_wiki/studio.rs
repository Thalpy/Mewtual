//! Account-wide physical Studio storage. Admission controls which documents are
//! visible, while the original five-family scanner accounts for every admission.
//! This child derives its DEK from the authenticated parent. It has no password,
//! chat registry, working MLS clone, network node or independently openable vault.
use super::*;
mod media;
mod peers;
use super::super::v2_member_outbox::fs::{
    ensure_exact, observe_directory, read_bounded, HeldDirectory,
};
use crate::store::{
    epoch_recovery::inventory::EpochStorageInventory, governance_open::CatalogPolicies,
};
use crate::studio::{StudioRequest, StudioView};
use catcoms_storage::{acquire_vault_session, VaultPhysicalWorkLease, VaultSessionGuard};
use catcoms_sync::workspace_wiki::studio::{StudioAccess, StudioOperation};
pub use media::NativeStudioMedia;
use media::NativeStudioPhysical;
pub(in crate::store) use peers::StudioQueryGrant;
pub use peers::{
    NativeStudioAnswer, NativeStudioInbound, NativeStudioPager, NativeStudioPeerAction,
    NativeStudioPeerResult,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

pub(in crate::store) type MountSlot = Arc<Mutex<Option<Box<StudioMount>>>>;
pub(in crate::store) struct StudioMount {
    store: ServerStore,
    parent: HeldDirectory,
    directory: HeldDirectory,
    records: HeldDirectory,
    members_pin: Option<JournalFile>,
    identity_pin: JournalFile,
    ready_pin: JournalFile,
    media: media::MediaStore,
    pixel_generation: tokio::sync::watch::Sender<bool>,
    members: BTreeMap<u64, [u8; 32]>,
}
impl StudioMount {
    /// A prepared outbound frame loses authority before any graph mutation can
    /// remove, replace or hide it, including mutations that commit only a prefix.
    fn retire_pixel_reads(&mut self) {
        self.pixel_generation.send_replace(true);
        self.pixel_generation = tokio::sync::watch::channel(false).0;
    }

    fn current(&self) -> Result<(), AppError> {
        self.parent.require()?;
        self.directory.require()?;
        self.records.require()?;
        if !self.identity_pin.current(&self.directory.child("identity"))
            || !self
                .ready_pin
                .current(&self.parent.child("studio-v2.ready"))
        {
            return Err(refused());
        }
        Ok(())
    }
    fn current_members(&self) -> Result<(), AppError> {
        self.current()?;
        self.members_pin
            .as_ref()
            .is_some_and(|pin| pin.current(&self.directory.child("members")))
            .then_some(())
            .ok_or_else(refused)
    }
}
/// One UI operation's parent-owned custody. Detached inventory work holds a
/// physical lease, but only the original member can later read or edit an epoch.
pub struct NativeStudioPreparation {
    approved_query: Option<(
        Arc<catcoms_sync::owner_v2::OpenedWorkspaceStudioQuery>,
        Arc<NativeStudioPager>,
    )>,
    context: catcoms_sync::workspace_wiki::studio::StudioMemberContext,
    slot: MountSlot,
    root: HeldDirectory,
    seed: Zeroizing<[u8; 32]>,
    binding: [u8; 32],
    mount: catcoms_rt::RequestCancellation,
    caller: catcoms_rt::RequestCancellation,
    _physical: VaultPhysicalWorkLease,
}
catcoms_rt::redacted_debug! {NativeStudioPreparation; NativeStudioRequest; NativeStudioResult; StudioJob<'_>;}
enum Command {
    ReadOrPrepare(catcoms_replication::studio::StudioTarget),
    Peer(Box<peers::PeerJob>),
    Prepare(
        Option<(
            Arc<catcoms_sync::owner_v2::OpenedWorkspaceStudioQuery>,
            Arc<NativeStudioPager>,
        )>,
    ),
    Document(
        Arc<NativeStudioPreparation>,
        StudioRequest,
        Mutex<Option<EpochStorageInventory>>,
        bool,
    ),
    Media(Box<PreparedMedia>),
}
struct PreparedMedia {
    original: NativeStudioPreparation,
    channel: [u8; 16],
    result: Mutex<Option<NativeStudioResult>>,
}
pub enum NativeStudioResult {
    Physical(Box<NativeStudioPhysical>),
    Peer(NativeStudioPeerResult),
    Preparation(NativeStudioPreparation),
    View(Option<StudioView>),
    Published(crate::Cid, usize),
    Bytes(Option<Zeroizing<Vec<u8>>>),
}
impl NativeStudioResult {
    /// The signed group turn has ended before any detached pixel reads or
    /// file flushes start. The affine task retains its original paid authority.
    pub async fn finish_physical(
        self,
        rng: impl CryptoRngCore + Send + 'static,
    ) -> Result<Self, AppError> {
        self.finish_after(rng, || {}).await
    }
    #[cfg(feature = "native-chat-test-hooks")]
    pub async fn finish_physical_with_probe(
        self,
        rng: impl CryptoRngCore + Send + 'static,
        probe: impl FnOnce() + Send + 'static,
    ) -> Result<Self, AppError> {
        self.finish_after(rng, probe).await
    }
    async fn finish_after(
        self,
        rng: impl CryptoRngCore + Send + 'static,
        probe: impl FnOnce() + Send + 'static,
    ) -> Result<Self, AppError> {
        match self {
            Self::Physical(task) => tokio::task::spawn_blocking(move || task.finish(rng, probe))
                .await
                .map_err(|_| refused())?,
            value => Ok(value),
        }
    }
}
pub struct NativeStudioRequest {
    command: Command,
    result: OnceLock<Result<NativeStudioResult, AppError>>,
}
/// Carries the exact immutable user operation through a new authorization check after inventory work.
impl NativeStudioRequest {
    fn new(command: Command) -> Self {
        Self {
            command,
            result: OnceLock::new(),
        }
    }
    pub fn prepare() -> Self {
        Self::new(Command::Prepare(None))
    }
    /// A mounted document can be read in the same authenticated turn. A cold
    /// physical store still opens off the member turn and returns for authorization.
    pub fn read_or_prepare(target: catcoms_replication::studio::StudioTarget) -> Self {
        Self::new(Command::ReadOrPrepare(target))
    }
    pub fn prepare_peer(action: &NativeStudioPeerAction) -> Self {
        match action {
            NativeStudioPeerAction::Respond(query, pager) => {
                Self::new(Command::Prepare(Some((query.clone(), pager.clone()))))
            }
            _ => Self::prepare(),
        }
    }
    /// A transient admission refusal can safely repeat only a job that never ran.
    pub fn completed(&self) -> bool {
        self.result.get().is_some()
    }
    pub fn take(mut self) -> Result<NativeStudioResult, AppError> {
        self.result.take().unwrap_or_else(|| Err(refused()))
    }
}
impl NativeStudioPreparation {
    fn current(&self) -> Result<(), AppError> {
        if self.mount.is_cancelled() || self.caller.is_cancelled() {
            return Err(refused());
        }
        self.root.require()
    }
    /// Opening the P1 scope and scanning its files may be slow on real disks.
    /// The desktop calls this on a blocking worker with no chat/member permit.
    pub fn document(
        self,
        request: StudioRequest,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeStudioRequest, AppError> {
        request.validate()?;
        let (inventory, media_held) = {
            self.current()?;
            let mut slot = self.slot.lock().map_err(|_| refused())?;
            if slot.is_none() {
                *slot = Some(Box::new(self.open()?));
            }
            let child = slot.as_mut().ok_or_else(refused)?;
            child.current()?;
            self.bind(child, rng)?;
            let media_held = child.media.reference(&self, &request)?;
            let inventory = if request.changes_state() {
                let mut scan = child.store.scan_epoch_storage_with_studio()?;
                while !scan.step()?.complete {
                    self.current()?;
                }
                Some(scan.finish()?)
            } else {
                None
            };
            if media_held {
                child.media.stage_local(&self, &request, rng)?;
            }
            (inventory, media_held)
        };
        self.current()?;
        Ok(NativeStudioRequest::new(Command::Document(
            Arc::new(self),
            request,
            Mutex::new(inventory),
            media_held,
        )))
    }
    /// Validates, seals or reads immutable creative bytes on the physical worker.
    /// The selected member must still authorize the result on a new turn.
    pub fn media(
        self,
        channel: [u8; 16],
        request: NativeStudioMedia,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeStudioRequest, AppError> {
        self.current()?;
        let result = {
            let mut slot = self.slot.lock().map_err(|_| refused())?;
            if slot.is_none() {
                *slot = Some(Box::new(self.open()?));
            }
            let child = slot.as_mut().ok_or_else(refused)?;
            self.bind(child, rng)?;
            child.current_members()?;
            let result = child.media.perform(&self, request, rng)?;
            child.current_members()?;
            result
        };
        self.current()?;
        Ok(NativeStudioRequest::new(Command::Media(Box::new(
            PreparedMedia {
                original: self,
                channel,
                result: Mutex::new(Some(result)),
            },
        ))))
    }
    fn bind(&self, child: &mut StudioMount, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        let number = u64::from_be_bytes(self.binding[..8].try_into().unwrap());
        if let Some(original) = child.members.get(&number) {
            child.current_members()?;
            return if original == &self.binding {
                Ok(())
            } else {
                Err(refused())
            };
        }
        let path = child.directory.child("members");
        let key = Zeroizing::new(blake3::derive_key("mewtual/studio/members/v1", &*self.seed));
        child.current()?;
        let pin = JournalFile::pin(&path)?;
        child.members = read_members(&path, &key)?;
        if !pin.current(&path) {
            return Err(refused());
        }
        child.members_pin = Some(pin);
        if let Some(original) = child.members.get(&number) {
            child.directory.sync()?;
            return if original == &self.binding {
                Ok(())
            } else {
                Err(refused())
            };
        }
        if child.members.len() >= 4096 {
            return Err(refused());
        }
        let mut members = child.members.clone();
        members.insert(number, self.binding);
        let plain = Zeroizing::new(
            members
                .values()
                .flat_map(|id| id.iter().copied())
                .collect::<Vec<_>>(),
        );
        let bytes = frame(&seal(&key, &plain, rng)?);
        // Publishing the binding precedes its first epoch or intent. On an uncertain
        // return the next attempt reads the actual durable map before extending it.
        atomic_write_checked(
            &path,
            &bytes,
            |_, _| {},
            |_| {
                child.current()?;
                self.current()
            },
            sync_directory,
        )?;
        let pin = JournalFile::pin(&path)?;
        if read_members(&path, &key)? != members || !pin.current(&path) {
            return Err(refused());
        }
        child.members_pin = Some(pin);
        child.members = members;
        Ok(())
    }
    fn open(&self) -> Result<StudioMount, AppError> {
        let child = self.root.child("studio-v2");
        let preparing = self.root.child("studio-v2.prepared");
        let ready = self.root.child("studio-v2.ready");
        let stamp = |domain: &str| blake3::derive_key(domain, &*self.seed);
        let prepare_stamp = stamp("mewtual/studio/prepare/v1");
        let ready_stamp = stamp("mewtual/studio/ready/v1");
        let child_stamp = stamp("mewtual/studio/child/v1");
        let ready_bytes = match observe(&ready)? {
            Presence::Present => Some(read_bounded(&ready, 32, true)?),
            Presence::Absent => None,
        };
        let installed = ready_bytes
            .as_deref()
            .is_some_and(|s| s.as_slice() == ready_stamp);
        if ready_bytes
            .as_deref()
            .is_some_and(|s| !ready_stamp.starts_with(s))
        {
            return Err(refused());
        }
        if observe(&preparing)? == Presence::Absent
            && (ready_bytes.is_some() || observe_directory(&child)? == Presence::Present)
        {
            return Err(refused());
        }
        if installed {
            if read_bounded(&preparing, 32, false)?.as_slice() != prepare_stamp {
                return Err(refused());
            }
        } else {
            ensure_exact(&preparing, &prepare_stamp)?;
            self.root.sync()?;
            ensure_directory(&child)?;
        }
        let directory = HeldDirectory::open(child.clone())?;
        let session = if installed {
            VaultSessionGuard::acquire_existing(&child)?
        } else {
            if observe(&directory.child(".vault.session.lock"))? == Presence::Present {
                VaultSessionGuard::acquire_existing(&child)?
            } else {
                acquire_vault_session(&child)?
            }
        };
        let records_path = directory.child("servers");
        let members_path = directory.child("members");
        let key = Zeroizing::new(stamp("mewtual/studio/members/v1"));
        if !installed {
            // Only this short, known layout can be the interrupted first creation.
            // Existing Studio records without the completed parent declaration are preserved.
            for entry in std::fs::read_dir(&child).map_err(disk)? {
                let name = entry.map_err(disk)?.file_name();
                if !matches!(
                    name.to_str(),
                    Some(".vault.session.lock" | "servers" | "identity" | "members")
                ) {
                    return Err(refused());
                }
            }
            ensure_directory(&records_path)?;
            if std::fs::read_dir(&records_path)
                .map_err(disk)?
                .next()
                .is_some()
            {
                return Err(refused());
            }
            ensure_exact(&directory.child("identity"), &child_stamp)?;
            // Empty membership has a fixed authenticated representation. A crash
            // after any byte can be completed from the parent's exact key.
            ensure_exact(&members_path, &empty_members(&key))?;
        }
        let records = HeldDirectory::open(records_path)?;
        if read_bounded(&directory.child("identity"), 32, false)?.as_slice() != child_stamp {
            return Err(refused());
        }
        let members_pin = JournalFile::pin(&members_path)?;
        let members = read_members(&members_path, &key)?;
        if !members_pin.current(&members_path) {
            return Err(refused());
        }
        if !installed && !members.is_empty() {
            return Err(refused());
        }
        records.sync()?;
        directory.sync()?;
        self.root.sync()?;
        self.current()?;
        if !installed {
            ensure_exact(&ready, &ready_stamp)?;
            self.root.sync()?;
        }
        let keys = catcoms_crypto::KeyHierarchy::new(catcoms_crypto::Dek::from_bytes(stamp(
            "mewtual/studio/physical-dek/v1",
        )));
        let identity_pin = JournalFile::pin(&directory.child("identity"))?;
        let ready_pin = JournalFile::pin(&ready)?;
        if read_bounded(&directory.child("identity"), 32, false)?.as_slice() != child_stamp
            || read_bounded(&ready, 32, false)?.as_slice() != ready_stamp
        {
            return Err(refused());
        }
        let media = media::MediaStore::open(&directory, self)?;
        let store = ServerStore::from_authenticated_catalog(
            child,
            keys,
            CatalogPolicies {
                catalog_read_pool: None,
                pending_join_policy: None,
                archive_bootstrap_policy: None,
                current_layout_policy: None,
                governance_layout_policy: None,
            },
            session,
        );
        Ok(StudioMount {
            pixel_generation: tokio::sync::watch::channel(false).0,
            store,
            parent: self.root.try_clone()?,
            directory,
            records,
            members,
            members_pin: Some(members_pin),
            identity_pin,
            ready_pin,
            media,
        })
    }
}
fn empty_members(key: &[u8; 32]) -> [u8; 32] {
    blake3::derive_key("mewtual/studio/empty-members/v1", key)
}

fn read_members(path: &Path, key: &[u8; 32]) -> Result<BTreeMap<u64, [u8; 32]>, AppError> {
    let raw = read_bounded(path, 4096 * 32 + 40, false)?;
    if raw.as_slice() == empty_members(key) {
        return Ok(BTreeMap::new());
    }
    let plain = Zeroizing::new(unseal(key, &unframe(&raw)?)?);
    if !plain.len().is_multiple_of(32) {
        return Err(refused());
    }
    let mut members = BTreeMap::new();
    for id in plain.chunks_exact(32) {
        let id: [u8; 32] = id.try_into().unwrap();
        if members
            .insert(u64::from_be_bytes(id[..8].try_into().unwrap()), id)
            .is_some()
        {
            return Err(refused());
        }
    }
    Ok(members)
}
fn disk(e: std::io::Error) -> AppError {
    AppError::Io(e.to_string())
}
fn ensure_directory(path: &Path) -> Result<(), AppError> {
    match observe_directory(path)? {
        Presence::Present => {}
        Presence::Absent => super::super::v2_member_outbox::fs::create_namespace(path)?,
    }
    HeldDirectory::open(path.to_owned())?.require()
}
/// Tracks contention only at locks acquired before consuming a graph, cursor or
/// inventory. A Busy result from later work is terminal for that exact request.
#[derive(Default)]
pub(super) struct BeforeStudioUse(OnceLock<()>);

impl BeforeStudioUse {
    pub(super) fn deferred(&self) -> bool {
        self.0.get().is_some()
    }

    fn lock<'a, T>(&self, mutex: &'a Mutex<T>) -> Result<std::sync::MutexGuard<'a, T>, AppError> {
        mutex.try_lock().map_err(|err| match err {
            std::sync::TryLockError::WouldBlock => {
                self.0.get_or_init(|| ());
                AppError::ChatV2RegistryBusy
            }
            std::sync::TryLockError::Poisoned(_) => refused(),
        })
    }

    fn finish(
        &self,
        request: &NativeStudioRequest,
        result: Result<NativeStudioResult, AppError>,
    ) -> Result<(), catcoms_sync::SyncError> {
        if self.deferred() {
            return Ok(());
        }
        request
            .result
            .set(result)
            .map_err(|_| catcoms_sync::SyncError::Malformed)
    }
}

pub(super) struct StudioJob<'a> {
    pub(super) before_use: BeforeStudioUse,
    pub(super) request: &'a NativeStudioRequest,
    pub(super) store: &'a ServerStore,
    pub(super) binding: &'a WikiBinding,
    pub(super) caller: &'a catcoms_rt::RequestCancellation,
    pub(super) now: u64,
}
impl StudioJob<'_> {
    fn physical_preparation(
        &self,
        access: &StudioAccess<'_>,
        id: [u8; 32],
        approved_query: Option<(
            Arc<catcoms_sync::owner_v2::OpenedWorkspaceStudioQuery>,
            Arc<NativeStudioPager>,
        )>,
    ) -> Result<NativeStudioResult, AppError> {
        let parent_key = Zeroizing::new(self.store.keys.db_key()?);
        Ok(NativeStudioResult::Preparation(NativeStudioPreparation {
            approved_query,
            context: access.member_context()?,
            slot: self.store.workspace_studio.clone(),
            root: HeldDirectory::open(self.store.dir.clone())?,
            seed: Zeroizing::new(blake3::derive_key(
                "mewtual/studio/physical-scope/v1",
                &*parent_key,
            )),
            binding: id,
            mount: self.store.chat_mount.observer(),
            caller: self.caller.clone(),
            _physical: self.store._session.retain_for_physical_work(),
        }))
    }
    fn run_typed(&self, access: &mut StudioAccess<'_>) -> Result<NativeStudioResult, AppError> {
        if self.binding.group != access.group() || self.binding.device != access.device_id() {
            return Err(refused());
        }
        let id = blake3::derive_key("mewtual/studio/admission/v1", &self.binding.id);
        match &self.request.command {
            Command::Peer(peer) => peer.run(self, id, access),
            Command::ReadOrPrepare(target) => {
                // A read has no inventory scan, blob write, or membership-map update.
                // Never wait for disk preparation while holding a member turn.
                let mut slot = self.before_use.lock(&self.store.workspace_studio)?;
                let number = u64::from_be_bytes(id[..8].try_into().unwrap());
                if let Some(child) = slot.as_mut() {
                    if child.members.get(&number) == Some(&id) {
                        // A missing object has no snapshot to authenticate via restore().
                        // Check the live Studio member even for that negative answer.
                        access.member_context()?;
                        child.current_members()?;
                        let request = StudioRequest::Read { target: *target };
                        let view = crate::studio::native_document(
                            &mut child.store,
                            number,
                            &request,
                            None,
                            access,
                            self.now,
                            false,
                        )?;
                        child.current_members()?;
                        return Ok(NativeStudioResult::View(view));
                    }
                }
                drop(slot);
                self.physical_preparation(access, id, None)
            }
            Command::Prepare(preflight) => {
                if let Some((query, pager)) = preflight {
                    if !pager.preflight(access, query, &self.before_use)? {
                        return Ok(NativeStudioResult::Peer(NativeStudioPeerResult::Answer(
                            NativeStudioAnswer(
                                query.clone(),
                                catcoms_replication::studio::catchup::StudioPageOutcome::Restart,
                                None,
                                None,
                            ),
                        )));
                    }
                }
                self.physical_preparation(access, id, preflight.clone())
            }
            Command::Media(media) => {
                let prepared = &media.original;
                let result = &media.result;
                if prepared.binding != id
                    || !Arc::ptr_eq(&prepared.slot, &self.store.workspace_studio)
                {
                    return Err(refused());
                }
                prepared.current()?;
                let slot = prepared
                    .slot
                    .try_lock()
                    .map_err(|_| AppError::ChatV2RegistryBusy)?;
                let child = slot.as_ref().ok_or_else(refused)?;
                child.current_members()?;
                result
                    .lock()
                    .map_err(|_| refused())?
                    .take()
                    .ok_or_else(refused)
            }
            Command::Document(prepared, request, inventory, media_held) => {
                if prepared.binding != id
                    || !Arc::ptr_eq(&prepared.slot, &self.store.workspace_studio)
                {
                    return Err(refused());
                }
                prepared.current()?;
                let mut slot = prepared
                    .slot
                    .try_lock()
                    .map_err(|_| AppError::ChatV2RegistryBusy)?;
                let child = slot.as_mut().ok_or_else(refused)?;
                let number = u64::from_be_bytes(id[..8].try_into().unwrap());
                child.current_members()?;
                if child.members.get(&number) != Some(&id) {
                    return Err(refused());
                }
                let share = if *media_held {
                    media::MediaStore::local_reference(request, access.device_id())?
                } else {
                    None
                };
                if let Some((target, doc, pixel)) = share {
                    if !child
                        .media
                        .has_reserved_receipt(prepared, target, doc, pixel)?
                    {
                        return Err(AppError::ChatV2RegistryBusy);
                    }
                    child.media.require_room(prepared, target, doc, pixel)?;
                }
                let inventory = inventory.lock().map_err(|_| refused())?.take();
                child.store.studio_write_scope = Some(self.caller.clone());
                if request.changes_state() {
                    child.retire_pixel_reads();
                }
                let view = crate::studio::native_document(
                    &mut child.store,
                    number,
                    request,
                    inventory.as_ref(),
                    access,
                    self.now,
                    *media_held,
                );
                child.store.studio_write_scope = None;
                let view = match view {
                    Ok(view) => view,
                    Err(error) => {
                        if let Some((target, doc, pixel)) = share {
                            return Ok(NativeStudioPhysical::job(
                                prepared.clone(),
                                prepared.caller.clone(),
                                target,
                                doc,
                                pixel,
                                media::PhysicalAction::Rejected(
                                    error,
                                    media::MediaStore::request_digest(request)?,
                                ),
                            ));
                        }
                        return Err(error);
                    }
                };
                child.current_members()?;
                prepared.current()?;
                if let Some((target, doc, pixel)) = share {
                    return Ok(NativeStudioPhysical::job(
                        prepared.clone(),
                        prepared.caller.clone(),
                        target,
                        doc,
                        pixel,
                        media::PhysicalAction::Local(view),
                    ));
                }
                Ok(NativeStudioResult::View(view))
            }
        }
    }
}
impl StudioOperation for StudioJob<'_> {
    fn channel(&self) -> [u8; 16] {
        match &self.request.command {
            Command::ReadOrPrepare(target) => target.channel(),
            Command::Peer(peer) => peer.channel(),
            Command::Document(_, r, ..) => r.target().channel(),
            Command::Media(media) => media.channel,
            Command::Prepare(Some((query, _))) => query.target().channel(),
            Command::Prepare(None) => [0; 16],
        }
    }
    fn run(&self, access: &mut StudioAccess<'_>) -> Result<(), catcoms_sync::SyncError> {
        let result = self.run_typed(access);
        self.before_use.finish(self.request, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn only_a_busy_lock_before_studio_work_leaves_the_original_job_retryable() {
        let request = NativeStudioRequest::prepare();
        let before = BeforeStudioUse::default();
        let mutex = Mutex::new(());
        let held = mutex.lock().unwrap();
        let err = before.lock(&mutex).unwrap_err();
        before.finish(&request, Err(err)).unwrap();
        assert!(before.deferred());
        assert!(!request.completed());
        drop(held);

        // Another full authorization turn can acquire the lock. An identically
        // spelled downstream error after admission cannot replay a used graph.
        let next = BeforeStudioUse::default();
        let _lock = next.lock(&mutex).unwrap();
        next.finish(&request, Err(AppError::ChatV2RegistryBusy))
            .unwrap();
        assert!(!next.deferred());
        assert!(request.completed());
        assert!(matches!(request.take(), Err(AppError::ChatV2RegistryBusy)));
    }

    #[test]
    fn studio_completes_torn_bootstrap_and_refuses_replaced_members_on_an_active_mount() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(81);
        let store = ServerStore::open_with_catalog_read_pool(
            dir.path(),
            b"studio fixture",
            &mut rng,
            crate::store::CriticalCatalogReadPool::new(32 * 1024 * 1024).unwrap(),
        )
        .unwrap();
        let test_actor = catcoms_crypto::DeviceId::from_public_key_bytes(&[3; 32]);
        let prepared = NativeStudioPreparation {
            approved_query: None,
            context: catcoms_sync::workspace_wiki::studio::StudioMemberContext {
                group: vec![5; 16],
                actor: test_actor,
                owner: test_actor,
                mls_epoch: 0,
            },
            slot: store.workspace_studio.clone(),
            root: HeldDirectory::open(dir.path().into()).unwrap(),
            seed: Zeroizing::new([52; 32]),
            binding: [1; 32],
            mount: store.chat_mount.observer(),
            caller: store.chat_mount.observer(),
            _physical: store._session.retain_for_physical_work(),
        };
        let key = blake3::derive_key("mewtual/studio/members/v1", &*prepared.seed);
        let start = blake3::derive_key("mewtual/studio/prepare/v1", &*prepared.seed);
        ensure_exact(&prepared.root.child("studio-v2.prepared"), &start).unwrap();
        let child = prepared.root.child("studio-v2");
        std::fs::create_dir(&child).unwrap();
        let members = child.join("members");
        std::fs::write(&members, &empty_members(&key)[..11]).unwrap();
        let mut mount = prepared.open().unwrap();
        prepared.bind(&mut mount, &mut rng).unwrap();
        let other = child.join("untrusted");
        std::fs::write(&other, empty_members(&key)).unwrap();
        std::fs::rename(&other, &members).unwrap();
        assert!(mount.current_members().is_err());
        assert!(prepared.bind(&mut mount, &mut rng).is_err());
        drop(mount);
        // An established child without its original identity cannot be recreated.
        std::fs::remove_file(child.join("identity")).unwrap();
        assert!(prepared.open().is_err());
    }
}
