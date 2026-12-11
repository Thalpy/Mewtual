//! Immutable Studio media belongs to the exact admission that published it.
//! A single flat child inventory charges published and unreferenced media alike.
//! The one fixed stage can be discarded after a crash: only a synced final name
//! can have been acknowledged or referenced by a committed Studio operation.
use super::*;
use crate::store::persistence::v2_member_outbox::fs::{remove_listed, Removal};
use crate::{creative, Cid};
use catcoms_replication::studio::{FlipnoteOp, StudioTarget};
use catcoms_sync::owner_v2::WorkspaceStudioPixel as Pixel;
use std::io::Read;

pub enum NativeStudioMedia {
    PublishPix(Zeroizing<Vec<u8>>),
    PublishPixa(Zeroizing<Vec<u8>>),
    Read(Cid, usize),
}

catcoms_rt::redacted_debug! {NativeStudioMedia;}

const MAX_ITEMS: usize = 8192;
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;
const FRAME_OVERHEAD: usize = 40;

pub(super) enum PhysicalAction {
    Inspect(catcoms_sync::owner_v2::WorkspaceStudioPull, usize),
    Local(Option<StudioView>),
    Rejected(AppError, [u8; 32]),
    Serve(
        Arc<catcoms_sync::owner_v2::OpenedWorkspaceStudioQuery>,
        catcoms_rt::RequestCancellation,
        Option<[u8; 32]>,
    ),
    Install(Arc<crate::store::NativeWorkspacePage>),
}
catcoms_rt::redacted_debug! {NativeStudioPhysical;}
pub struct NativeStudioPhysical {
    prepared: Arc<NativeStudioPreparation>,
    scope: catcoms_rt::RequestCancellation,
    target: StudioTarget,
    doc: u128,
    pixel: Pixel,
    action: PhysicalAction,
}
impl NativeStudioPhysical {
    pub(super) fn job(
        prepared: Arc<NativeStudioPreparation>,
        scope: catcoms_rt::RequestCancellation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        action: PhysicalAction,
    ) -> NativeStudioResult {
        NativeStudioResult::Physical(Box::new(Self {
            prepared,
            scope,
            target,
            doc,
            pixel,
            action,
        }))
    }
    pub(super) fn finish(
        self,
        mut rng: impl CryptoRngCore,
        probe: impl FnOnce(),
    ) -> Result<NativeStudioResult, AppError> {
        let Self {
            prepared,
            scope,
            target,
            doc,
            pixel,
            action,
        } = self;
        let current = || {
            prepared.current()?;
            if scope.is_cancelled() {
                return Err(refused());
            }
            Ok(())
        };
        current()?;
        let mut slot = prepared.slot.lock().map_err(|_| refused())?;
        let child = slot.as_mut().ok_or_else(refused)?;
        child.current_members()?;
        current()?;
        probe();
        current()?;
        if let PhysicalAction::Rejected(error, digest) = action {
            // Every native signature is preceded by the durable local intent.
            // Missing intent proves this request did not sign. Preserve the
            // candidate on read errors or any still-ambiguous operation.
            let number = u64::from_be_bytes(prepared.binding[..8].try_into().unwrap());
            if let Ok(document) = target.document(&prepared.context.group) {
                if let Ok(ledger) = child.store.load_epoch_intents_structural(number, &document) {
                    if !ledger.pending().any(|(id, _)| *id == pixel.operation) {
                        child
                            .media
                            .discard_pending(&prepared, target, doc, pixel, digest)?;
                    }
                }
            }
            return Err(error);
        }
        let media = &mut child.media;
        media.write_scope = Some(scope.clone());
        let result = (|| match action {
            PhysicalAction::Rejected(..) => unreachable!("handled before media I/O"),
            PhysicalAction::Inspect(query, next) => {
                // Names and lengths survive restart even if a cached file was
                // damaged. Only an authenticated read can postpone peer repair.
                let valid = media
                    .published_frame(&prepared, target, doc, pixel)
                    .is_ok_and(|v| v.is_some());
                let now = catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock);
                if valid {
                    media.note_verified(&prepared, target, doc, pixel, now)?;
                }
                Ok(NativeStudioResult::Peer(
                    NativeStudioPeerResult::PixelQuery((!valid).then_some(query), next),
                ))
            }
            PhysicalAction::Local(view) => {
                media.mark(&prepared, target, doc, pixel, &mut rng)?;
                Ok(NativeStudioResult::View(view))
            }
            PhysicalAction::Serve(query, changes, committed_candidate) => {
                if let Some(digest) = committed_candidate {
                    if media.pending(&prepared, target, doc, pixel)? == Some(digest) {
                        let cid = Cid::from_bytes(pixel.cid);
                        let bytes = media
                            .read(&prepared, &cid, pixel.bytes as usize)?
                            .ok_or_else(refused)?;
                        validate_frame(&bytes, pixel)?;
                        media.mark(&prepared, target, doc, pixel, &mut rng)?;
                    }
                }
                let bytes = media.published_frame(&prepared, target, doc, pixel)?;
                Ok(NativeStudioResult::Peer(NativeStudioPeerResult::Answer(
                    NativeStudioAnswer(
                        query,
                        catcoms_replication::studio::catchup::StudioPageOutcome::Restart,
                        bytes,
                        Some(changes),
                    ),
                )))
            }
            PhysicalAction::Install(page) => {
                let (selected, bytes) = page
                    .studio_page()
                    .and_then(|p| p.pixel.as_ref())
                    .ok_or_else(refused)?;
                if *selected != pixel {
                    return Err(refused());
                }
                validate_frame(bytes, pixel)?;
                media.require_room(&prepared, target, doc, pixel)?;
                media.install_verified(&prepared, target, doc, pixel, bytes, &mut rng)?;
                Ok(NativeStudioResult::Peer(
                    NativeStudioPeerResult::PixelInstalled(true),
                ))
            }
        })();
        media.write_scope = None;
        current()?;
        child.current_members()?;
        result
    }
}

pub(super) struct MediaStore {
    verified: BTreeMap<String, u64>,
    write_scope: Option<catcoms_rt::RequestCancellation>,
    dir: HeldDirectory,
    sizes: BTreeMap<String, u64>,
    used: u64,
}

impl MediaStore {
    pub(super) fn open(
        parent: &HeldDirectory,
        scope: &NativeStudioPreparation,
    ) -> Result<Self, AppError> {
        let path = parent.child("media");
        ensure_directory(&path)?;
        let dir = HeldDirectory::open(path.clone())?;
        let mut sizes = BTreeMap::new();
        let mut used = 0u64;
        for entry in std::fs::read_dir(&path).map_err(disk)? {
            scope.current()?;
            let entry = entry.map_err(disk)?;
            let name = entry.file_name().into_string().map_err(|_| refused())?;
            if name == "publish.tmp" {
                continue;
            }
            if sizes.len() >= MAX_ITEMS
                || name.len() != 64
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(refused());
            }
            let pin = JournalFile::pin(&entry.path())?;
            let size = pin.file.metadata().map_err(disk)?.len();
            if size > (creative::MAX_BOUNDED_BLOB_BYTES + FRAME_OVERHEAD) as u64 {
                return Err(refused());
            }
            used = used
                .checked_add(size)
                .filter(|n| *n <= MAX_TOTAL)
                .ok_or_else(refused)?;
            sizes.insert(name, size);
        }
        dir.sync()?;
        parent.sync()?;
        Ok(Self {
            dir,
            sizes,
            used,
            verified: Default::default(),
            write_scope: None,
        })
    }
    fn keys(scope: &NativeStudioPreparation, cid: &Cid) -> (String, Zeroizing<[u8; 32]>) {
        // Separate admissions cannot use a known public CID to read prior private bytes.
        let seed = Zeroizing::new(
            blake3::keyed_hash(&scope.seed, &scope.binding)
                .as_bytes()
                .to_owned(),
        );
        let key = Zeroizing::new(blake3::derive_key(
            "mewtual/studio/media/content/v1",
            &*seed,
        ));
        let name_key = Zeroizing::new(blake3::derive_key("mewtual/studio/media/name/v1", &*seed));
        (
            blake3::keyed_hash(&name_key, cid.as_bytes())
                .to_hex()
                .to_string(),
            key,
        )
    }
    /// The mounted inventory is only a scheduling hint. Serving and rendering
    /// independently authenticate the actual file and digest at the point of use.
    pub(super) fn recently_verified(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        now: u64,
    ) -> Result<bool, AppError> {
        let receipt = Self::receipt_keys(scope, target, doc, pixel)?.0;
        let name = Self::keys(scope, &Cid::from_bytes(pixel.cid)).0;
        Ok([&receipt, &name].iter().all(|k| {
            self.verified
                .get(*k)
                .is_some_and(|at| now.saturating_sub(*at) < 60_000)
        }))
    }
    fn note_verified(
        &mut self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        now: u64,
    ) -> Result<(), AppError> {
        for name in [
            Self::receipt_keys(scope, target, doc, pixel)?.0,
            Self::keys(scope, &Cid::from_bytes(pixel.cid)).0,
        ] {
            // Only entries already charged to the physical inventory earn memoization.
            if self.sizes.contains_key(&name) {
                self.verified.insert(name, now);
            }
        }
        Ok(())
    }
    fn read(
        &self,
        scope: &NativeStudioPreparation,
        cid: &Cid,
        limit: usize,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        self.read_record(scope, Self::keys(scope, cid), cid, limit)
    }
    fn read_record(
        &self,
        scope: &NativeStudioPreparation,
        keys: (String, Zeroizing<[u8; 32]>),
        cid: &Cid,
        limit: usize,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        let bytes = self.read_clear(scope, keys, limit)?;
        if bytes.as_ref().is_some_and(|v| Cid::of(v) != *cid) {
            return Err(refused());
        }
        Ok(bytes)
    }
    fn read_clear(
        &self,
        scope: &NativeStudioPreparation,
        keys: (String, Zeroizing<[u8; 32]>),
        limit: usize,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        if limit > creative::MAX_BOUNDED_BLOB_BYTES {
            return Err(refused());
        }
        self.dir.require()?;
        scope.current()?;
        let (name, key) = keys;
        let path = self.dir.child(&name);
        if observe(&path)? == Presence::Absent {
            return Ok(None);
        }
        let pin = JournalFile::pin(&path)?;
        let cap = limit + FRAME_OVERHEAD;
        let length =
            usize::try_from(pin.file.metadata().map_err(disk)?.len()).map_err(|_| refused())?;
        if length > cap {
            return Err(refused());
        }
        let mut sealed = Zeroizing::new(Vec::with_capacity(length));
        (&pin.file)
            .take((cap + 1) as u64)
            .read_to_end(&mut sealed)
            .map_err(disk)?;
        if sealed.len() != length || !pin.current(&path) {
            return Err(refused());
        }
        let bytes = Zeroizing::new(unseal(&key, &unframe(&sealed)?)?);
        if bytes.len() > limit {
            return Err(refused());
        }
        scope.current()?;
        self.dir.require()?;
        Ok(Some(bytes))
    }
    pub(super) fn perform(
        &mut self,
        scope: &NativeStudioPreparation,
        request: NativeStudioMedia,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeStudioResult, AppError> {
        let bytes = match request {
            NativeStudioMedia::Read(cid, max) => {
                let result = self.read(scope, &cid, max);
                if !matches!(result, Ok(Some(_))) {
                    self.verified.remove(&Self::keys(scope, &cid).0);
                }
                return result.map(NativeStudioResult::Bytes);
            }
            NativeStudioMedia::PublishPix(bytes) => {
                creative::validate_pix(&bytes)?;
                bytes
            }
            NativeStudioMedia::PublishPixa(bytes) => {
                creative::validate_pixa(&bytes)?;
                bytes
            }
        };
        let cid = Cid::of(&bytes);
        if self.read(scope, &cid, bytes.len())?.is_none() {
            self.put_record(scope, Self::keys(scope, &cid), &bytes, rng)?;
        } else {
            self.dir.sync()?;
        }
        scope.current()?;
        Ok(NativeStudioResult::Published(cid, bytes.len()))
    }
    fn put_record(
        &mut self,
        scope: &NativeStudioPreparation,
        keys: (String, Zeroizing<[u8; 32]>),
        bytes: &[u8],
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        let (name, key) = keys;
        let cancellation = self.write_scope.clone();
        let size = (bytes.len() + FRAME_OVERHEAD) as u64;
        self.write_accounted(name, size, |dir, path| {
            let stage = dir.child("publish.tmp");
            let sealed = Zeroizing::new(frame(&seal(&key, bytes, rng)?));
            dir.require()?;
            scope.current()?;
            super::super::super::cleanup_owner_fixed_stage(
                &stage,
                path.parent().ok_or_else(refused)?,
            )?;
            super::super::super::write_owner_fixed_record(
                path,
                &stage,
                &sealed,
                |_, _| {
                    dir.require()?;
                    if cancellation.as_ref().is_some_and(|c| c.is_cancelled()) {
                        return Err(refused());
                    }
                    scope.current()
                },
                sync_directory,
            )
        })?;
        self.dir.sync()?;
        scope.current()
    }

    // This namespace is disjoint from private uploads. A shared CID, a signed
    // remote operation, or a replay under the same device cannot mint a receipt.
    fn receipt_keys(
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<(String, Zeroizing<[u8; 32]>), AppError> {
        let StudioTarget::Flipnote { channel, object } = target else {
            return Err(refused());
        };
        let mut data = blake3::Hasher::new_derive_key("mewtual/studio/pixel-publication/v1");
        data.update(&scope.binding);
        data.update(&channel);
        data.update(&object);
        data.update(&doc.to_be_bytes());
        data.update(&pixel.frame);
        data.update(&pixel.operation);
        data.update(&pixel.cid);
        data.update(&pixel.bytes.to_be_bytes());
        let key =
            Zeroizing::new(*blake3::keyed_hash(&scope.seed, data.finalize().as_bytes()).as_bytes());
        let name = blake3::keyed_hash(&key, b"physical-name")
            .to_hex()
            .to_string();
        Ok((name, key))
    }
    fn receipt(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<bool, AppError> {
        Ok(self
            .read_clear(scope, Self::receipt_keys(scope, target, doc, pixel)?, 33)?
            .as_deref()
            .is_some_and(|v| v.as_slice() == [1]))
    }
    pub(super) fn pending(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<Option<[u8; 32]>, AppError> {
        let value = self.read_clear(scope, Self::receipt_keys(scope, target, doc, pixel)?, 33)?;
        Ok(value
            .as_ref()
            .and_then(|v| v.strip_prefix(&[2]))
            .and_then(|v| v.try_into().ok()))
    }
    /// Reserve the single receipt name before signing. A crash can retain only
    /// a candidate, which cannot serve pixels. To promote it after restart the
    /// peer worker needs this admission's exact local intent AND its signed operation.
    pub(super) fn stage_local(
        &mut self,
        scope: &NativeStudioPreparation,
        request: &StudioRequest,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        let actor = scope.context.actor;
        let Some((target, doc, pixel)) = Self::local_reference(request, actor)? else {
            return Ok(());
        };
        if self.receipt(scope, target, doc, pixel)? {
            return Ok(());
        }
        let digest = Self::request_digest(request)?;
        if let Some(existing) = self.pending(scope, target, doc, pixel)? {
            return (existing == digest).then_some(()).ok_or_else(refused);
        }
        let mut proposal = [0; 33];
        proposal[0] = 2;
        proposal[1..].copy_from_slice(&digest);
        self.put_record(
            scope,
            Self::receipt_keys(scope, target, doc, pixel)?,
            &proposal,
            rng,
        )
    }
    pub(super) fn has_reserved_receipt(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<bool, AppError> {
        Ok(self
            .sizes
            .contains_key(&Self::receipt_keys(scope, target, doc, pixel)?.0))
    }
    pub(super) fn request_digest(request: &StudioRequest) -> Result<[u8; 32], AppError> {
        let StudioRequest::Apply {
            target,
            nonce,
            body,
            ..
        } = request
        else {
            return Err(refused());
        };
        let op = crate::studio::domain(*target, *nonce, body.clone());
        Ok(*blake3::hash(&op.encode().map_err(|_| refused())?).as_bytes())
    }
    fn discard_pending(
        &mut self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        digest: [u8; 32],
    ) -> Result<(), AppError> {
        if self.pending(scope, target, doc, pixel)? != Some(digest) {
            return Ok(());
        }
        let name = Self::receipt_keys(scope, target, doc, pixel)?.0;
        let path = self.dir.child(&name);
        let pin = JournalFile::pin(&path)?;
        self.dir.require()?;
        scope.current()?;
        if !pin.current(&path) {
            return Err(refused());
        }
        // The directory, scope and exact pending receipt were checked above.
        // Refuse an intervening disappearance before updating the inventory.
        if remove_listed(&path)? != Removal::Removed {
            return Err(refused());
        }
        if let Some(size) = self.sizes.remove(&name) {
            self.used -= size;
        }
        self.verified.remove(&name);
        self.dir.sync()?;
        scope.current()
    }
    pub(super) fn mark(
        &mut self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        if !self.receipt(scope, target, doc, pixel)? {
            self.put_record(
                scope,
                Self::receipt_keys(scope, target, doc, pixel)?,
                &[1],
                rng,
            )?;
        }
        self.note_verified(
            scope,
            target,
            doc,
            pixel,
            catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock),
        )
    }
    pub(super) fn published_frame(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        if !self.receipt(scope, target, doc, pixel)? {
            return Ok(None);
        }
        let bytes = self.read(scope, &Cid::from_bytes(pixel.cid), pixel.bytes as usize)?;
        if let Some(bytes) = bytes.as_ref() {
            validate_frame(bytes, pixel)?;
        }
        Ok(bytes)
    }
    // Both records must fit before a signed edit or an incoming publication
    // spends durable capacity. The mounted child stays exclusively held across
    // this check and commit. An existing exact retry consumes no further space.
    pub(super) fn require_room(
        &self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
    ) -> Result<(), AppError> {
        let content = Self::keys(scope, &Cid::from_bytes(pixel.cid)).0;
        let receipt = Self::receipt_keys(scope, target, doc, pixel)?.0;
        let records = [
            (content, pixel.bytes as usize + FRAME_OVERHEAD),
            (receipt, 1 + FRAME_OVERHEAD),
        ];
        let mut items = self.sizes.len();
        let mut total = self.used;
        for (name, size) in records {
            if let Some(existing) = self.sizes.get(&name) {
                total = total.saturating_sub(*existing).saturating_add(size as u64);
            } else {
                items += 1;
                total = total.saturating_add(size as u64);
            }
        }
        if items > MAX_ITEMS || total > MAX_TOTAL {
            return Err(AppError::Invalid("Studio media storage is full.".into()));
        }
        Ok(())
    }
    /// Only a local apply with actual validated bytes may earn a share receipt
    /// after its signed commit. A remote operation or replay with missing media
    /// never grants this authority even when the same device has been readmitted.
    pub(super) fn local_reference(
        request: &StudioRequest,
        actor: catcoms_crypto::DeviceId,
    ) -> Result<Option<(StudioTarget, u128, Pixel)>, AppError> {
        let StudioRequest::Apply {
            target: target @ StudioTarget::Flipnote { .. },
            epoch_id,
            nonce,
            body,
        } = request
        else {
            return Ok(None);
        };
        let (frame, cid, bytes) = match FlipnoteOp::decode(body).map_err(|_| refused())? {
            FlipnoteOp::InsertFrame {
                frame, cid, bytes, ..
            }
            | FlipnoteOp::ReplaceFrame { frame, cid, bytes } => (frame, cid, bytes),
            _ => return Ok(None),
        };
        let operation = crate::studio::domain(*target, *nonce, body.clone()).id(&actor);
        Ok(Some((
            *target,
            *epoch_id,
            Pixel {
                frame,
                operation,
                cid,
                bytes: u32::try_from(bytes).map_err(|_| refused())?,
            },
        )))
    }
    fn install_verified(
        &mut self,
        scope: &NativeStudioPreparation,
        target: StudioTarget,
        doc: u128,
        pixel: Pixel,
        bytes: &[u8],
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        let content = Self::keys(scope, &Cid::from_bytes(pixel.cid));
        let receipt = Self::receipt_keys(scope, target, doc, pixel)?;
        // The pair may fit only after a corrupt oversized record shrinks. At
        // the quota boundary shrink first. A ready marker by itself can never
        // release bytes: the content still has to authenticate to the exact PIX.
        if self
            .sizes
            .get(&receipt.0)
            .is_some_and(|size| *size > (1 + FRAME_OVERHEAD) as u64)
        {
            self.put_record(scope, receipt, &[1], rng)?;
            self.put_record(scope, content, bytes, rng)?;
        } else {
            self.put_record(scope, content, bytes, rng)?;
            self.put_record(scope, receipt, &[1], rng)?;
        }
        self.note_verified(
            scope,
            target,
            doc,
            pixel,
            catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock),
        )
    }
    /// The mounted store is exclusively borrowed for this write. Charge an
    /// ambiguous rename, and immediately release capacity for a definite failure
    /// before publication, even if an earlier attempt left this name uncertain.
    fn write_accounted(
        &mut self,
        name: String,
        size: u64,
        write: impl FnOnce(&HeldDirectory, &std::path::Path) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let prior = self.sizes.get(&name).copied();
        if (prior.is_none() && self.sizes.len() >= MAX_ITEMS)
            || self
                .used
                .saturating_sub(prior.unwrap_or(0))
                .saturating_add(size)
                > MAX_TOTAL
        {
            return Err(AppError::Invalid("Studio media storage is full.".into()));
        }
        let path = self.dir.child(&name);
        let result = write(&self.dir, &path);
        let absent = result.is_err()
            && self.dir.require().is_ok()
            && matches!(observe(&path), Ok(Presence::Absent))
            && self.dir.require().is_ok();
        if absent {
            if let Some(previous) = self.sizes.remove(&name) {
                self.used -= previous;
            }
        } else {
            // A failed flush/rename may leave either physical version. Retain
            // the larger debit until a successful verified write settles it.
            let charge = if result.is_ok() {
                size
            } else {
                prior.unwrap_or(0).max(size)
            };
            self.sizes.insert(name, charge);
            self.used = self.used - prior.unwrap_or(0) + charge;
        }
        result
    }

    /// Missing bytes can only acknowledge an already accepted exact signed operation.
    /// The writer checks that exception after reacquiring the original group's turn.
    pub(super) fn reference(
        &self,
        scope: &NativeStudioPreparation,
        request: &StudioRequest,
    ) -> Result<bool, AppError> {
        let StudioRequest::Apply {
            target: StudioTarget::Flipnote { .. },
            body,
            ..
        } = request
        else {
            return Ok(false);
        };
        let op = FlipnoteOp::decode(body).map_err(|_| refused())?;
        let (cid, count, frame) = match op {
            FlipnoteOp::InsertFrame { cid, bytes, .. }
            | FlipnoteOp::ReplaceFrame { cid, bytes, .. } => (cid, bytes, true),
            FlipnoteOp::SetExport { cid, bytes, .. } => (cid, bytes, false),
            _ => return Ok(false),
        };
        let max = usize::try_from(count).map_err(|_| refused())?;
        let Some(bytes) = self.read(scope, &Cid::from_bytes(cid), max)? else {
            return Ok(false);
        };
        if bytes.len() != max {
            return Err(refused());
        }
        if frame {
            creative::validate_pix(&bytes)?;
            if bytes[4] != 191 || bytes[5] != 143 {
                return Err(refused());
            }
        } else {
            creative::validate_pixa(&bytes)?;
        }
        Ok(true)
    }
}

pub(super) fn validate_frame(bytes: &[u8], pixel: Pixel) -> Result<(), AppError> {
    if bytes.len() != pixel.bytes as usize || Cid::of(bytes).as_bytes() != &pixel.cid {
        return Err(refused());
    }
    creative::validate_pix(bytes)?;
    if bytes[4..6] != [191, 143] {
        return Err(refused());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_exact_committed_frame_can_release_a_private_upload() {
        use catcoms_sync::workspace_wiki::studio::StudioMemberContext;
        use rand_chacha::ChaCha20Rng;
        use rand_core::SeedableRng;
        let root = tempfile::tempdir().unwrap();
        let pin = acquire_vault_session(root.path()).unwrap();
        let (alive, rx) = tokio::sync::watch::channel(false);
        let scope = NativeStudioPreparation {
            approved_query: None,
            context: StudioMemberContext {
                group: vec![4; 16],
                actor: DeviceId::from_bytes([8; 32]),
                owner: DeviceId::from_bytes([9; 32]),
                mls_epoch: 2,
            },
            slot: Default::default(),
            root: HeldDirectory::open(root.path().to_owned()).unwrap(),
            seed: Zeroizing::new([12; 32]),
            binding: [13; 32],
            mount: catcoms_rt::RequestCancellation::new(rx.clone(), None),
            caller: catcoms_rt::RequestCancellation::new(rx, None),
            _physical: pin.retain_for_physical_work(),
        };
        let mut store = MediaStore::open(&scope.root, &scope).unwrap();
        let mut pix = b"PIX1".to_vec();
        pix.extend([
            191, 143, 3, 0, 0, 0, 0, 1, 16, 16, 16, 2, 64, 64, 64, 3, 255, 255, 255,
        ]);
        for _ in 0..108 {
            pix.extend([255, 0]);
        }
        let cid = Cid::of(&pix);
        let mut rng = ChaCha20Rng::seed_from_u64(25);
        store
            .perform(
                &scope,
                NativeStudioMedia::PublishPix(Zeroizing::new(pix.clone())),
                &mut rng,
            )
            .unwrap();
        let target = StudioTarget::Flipnote {
            channel: [11; 16],
            object: [3; 16],
        };
        let pixel = Pixel {
            frame: [4; 16],
            operation: [5; 32],
            cid: *cid.as_bytes(),
            bytes: pix.len() as u32,
        };
        assert!(store.read(&scope, &cid, pix.len()).unwrap().is_some());
        assert!(store
            .published_frame(&scope, target, 31, pixel)
            .unwrap()
            .is_none());
        let proposal = StudioRequest::Apply {
            target,
            epoch_id: 31,
            nonce: [72; 16],
            body: FlipnoteOp::InsertFrame {
                frame: pixel.frame,
                after: None,
                cid: pixel.cid,
                bytes: pixel.bytes as u64,
            }
            .encode()
            .unwrap(),
        };
        let (_, _, candidate) = MediaStore::local_reference(&proposal, scope.context.actor)
            .unwrap()
            .unwrap();
        store.stage_local(&scope, &proposal, &mut rng).unwrap();
        assert!(store
            .pending(&scope, target, 31, candidate)
            .unwrap()
            .is_some());
        assert!(store
            .published_frame(&scope, target, 31, candidate)
            .unwrap()
            .is_none());
        let count = store.sizes.len();
        store
            .discard_pending(
                &scope,
                target,
                31,
                candidate,
                MediaStore::request_digest(&proposal).unwrap(),
            )
            .unwrap();
        assert_eq!(store.sizes.len() + 1, count);
        for n in 73..90 {
            let stale = StudioRequest::Apply {
                target,
                epoch_id: 999,
                nonce: [n; 16],
                body: FlipnoteOp::InsertFrame {
                    frame: pixel.frame,
                    after: None,
                    cid: pixel.cid,
                    bytes: pixel.bytes as u64,
                }
                .encode()
                .unwrap(),
            };
            let (_, doc, refused_frame) = MediaStore::local_reference(&stale, scope.context.actor)
                .unwrap()
                .unwrap();
            store.stage_local(&scope, &stale, &mut rng).unwrap();
            store
                .discard_pending(
                    &scope,
                    target,
                    doc,
                    refused_frame,
                    MediaStore::request_digest(&stale).unwrap(),
                )
                .unwrap();
        }
        let cold = MediaStore::open(&scope.root, &scope).unwrap();
        assert_eq!(cold.sizes.len() + 1, count);
        store.mark(&scope, target, 31, pixel, &mut rng).unwrap();
        drop(store);
        let store = MediaStore::open(&scope.root, &scope).unwrap();
        assert_eq!(
            store
                .published_frame(&scope, target, 31, pixel)
                .unwrap()
                .unwrap()
                .as_slice(),
            pix
        );
        for other in [
            Pixel {
                frame: [6; 16],
                ..pixel
            },
            Pixel {
                operation: [7; 32],
                ..pixel
            },
            Pixel { bytes: 5, ..pixel },
        ] {
            assert!(store
                .published_frame(&scope, target, 31, other)
                .unwrap()
                .is_none());
        }
        assert!(store
            .published_frame(&scope, target, 32, pixel)
            .unwrap()
            .is_none());
        let other = StudioTarget::Flipnote {
            channel: [11; 16],
            object: [8; 16],
        };
        assert!(store
            .published_frame(&scope, other, 31, pixel)
            .unwrap()
            .is_none());
        // Inventory-only startup cannot vouch for a same-size corrupt record.
        let content = store.dir.child(&MediaStore::keys(&scope, &cid).0);
        let receipt = store.dir.child(
            &MediaStore::receipt_keys(&scope, target, 31, pixel)
                .unwrap()
                .0,
        );
        drop(store);
        let length = std::fs::metadata(&content).unwrap().len() as usize;
        std::fs::write(&content, vec![0; length]).unwrap();
        let mut store = MediaStore::open(&scope.root, &scope).unwrap();
        assert!(!store
            .recently_verified(&scope, target, 31, pixel, 0)
            .unwrap());
        assert!(store.published_frame(&scope, target, 31, pixel).is_err());
        validate_frame(&pix, pixel).unwrap();
        store
            .install_verified(&scope, target, 31, pixel, &pix, &mut rng)
            .unwrap();
        assert_eq!(
            store
                .published_frame(&scope, target, 31, pixel)
                .unwrap()
                .unwrap()
                .as_slice(),
            pix
        );
        std::fs::remove_file(&content).unwrap();
        assert!(matches!(
            store
                .perform(&scope, NativeStudioMedia::Read(cid, pix.len()), &mut rng)
                .unwrap(),
            NativeStudioResult::Bytes(None)
        ));
        assert!(!store
            .recently_verified(&scope, target, 31, pixel, 0)
            .unwrap());
        std::fs::write(&receipt, [0; 41]).unwrap();
        store
            .install_verified(&scope, target, 31, pixel, &pix, &mut rng)
            .unwrap();
        assert_eq!(
            store
                .published_frame(&scope, target, 31, pixel)
                .unwrap()
                .unwrap()
                .as_slice(),
            pix
        );
        // The pair fits exactly only when the oversized receipt is replaced first.
        let content_key = MediaStore::keys(&scope, &cid).0;
        let receipt_key = MediaStore::receipt_keys(&scope, target, 31, pixel)
            .unwrap()
            .0;
        *store.sizes.get_mut(&content_key).unwrap() -= 8;
        *store.sizes.get_mut(&receipt_key).unwrap() += 8;
        store.used = MAX_TOTAL;
        store.require_room(&scope, target, 31, pixel).unwrap();
        store
            .install_verified(&scope, target, 31, pixel, &pix, &mut rng)
            .unwrap();
        assert_eq!(store.used, MAX_TOTAL);
        let mut readmitted = scope;
        readmitted.binding = [33; 32];
        assert!(store
            .published_frame(&readmitted, target, 31, pixel)
            .unwrap()
            .is_none());
        alive.send_replace(true);
        assert!(store
            .published_frame(&readmitted, target, 31, pixel)
            .is_err());
    }
    #[test]
    fn media_quota_releases_absent_failed_writes_and_counts_an_uncertain_rename_once() {
        let root = tempfile::tempdir().unwrap();
        let mut store = MediaStore {
            dir: HeldDirectory::open(root.path().to_owned()).unwrap(),
            sizes: BTreeMap::new(),
            used: 0,
            verified: Default::default(),
            write_scope: None,
        };
        for name in ["failed-a", "failed-b", "failed-c"] {
            assert!(store
                .write_accounted(name.into(), 9, |_, _| Err(refused()))
                .is_err());
        }
        assert_eq!((store.used, store.sizes.len()), (0, 0));
        assert!(store
            .write_accounted("linked".into(), 9, |_, path| {
                std::fs::write(path, [7; 9]).unwrap();
                Err(refused())
            })
            .is_err());
        assert_eq!((store.used, store.sizes.len()), (9, 1));
        store
            .write_accounted("linked".into(), 9, |_, _| Ok(()))
            .unwrap();
        store
            .write_accounted("next".into(), 4, |_, path| {
                std::fs::write(path, [8; 4]).map_err(disk)
            })
            .unwrap();
        assert_eq!((store.used, store.sizes.len()), (13, 2));
    }
}
