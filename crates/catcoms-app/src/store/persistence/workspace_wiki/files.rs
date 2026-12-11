//! Original-vault file operations. Host-owned upload tokens retain only a staging
//! cleanup handle and the original member binding, never the group wrapping key.
use super::{WikiBinding, WorkspaceBlobs};
use crate::{
    file_resolution, normalize_path, read_file_rows, read_file_size_limit, Cid, CidHasher,
    FileManifest, FileRef,
};
use catcoms_replication::file_index::*;
use catcoms_sync::owner_v2::WorkspaceFileWindow;
use catcoms_sync::{
    workspace_wiki::files::{FileAccess, FileOperation},
    SyncError,
};
use std::sync::{Arc, OnceLock};
use zeroize::Zeroizing;

/// Captured at begin. The same native membership and physical blob owner must
/// still select each subsequent chunk. Cleanup can only touch unpublished chunks.
#[derive(Clone)]
pub struct NativeUploadOrigin {
    binding: [u8; 32],
    blobs: WorkspaceBlobs,
}
catcoms_rt::redacted_debug! { NativeUploadOrigin; }
impl NativeUploadOrigin {
    pub fn discard(&self, chunks: &[FileRef]) {
        if let Ok(mut blobs) = self.blobs.lock() {
            for chunk in chunks {
                let _ = blobs.drop_staged(&chunk.ciphertext_cid);
            }
        }
    }
}

/// Detached publication plan. Only authenticated opens under the original
/// file key can advance this proof. A dropped or replayed step never signs.
#[derive(Clone)]
pub struct NativeUploadPlan(Arc<std::sync::Mutex<Verification>>);
catcoms_rt::redacted_debug! { NativeUploadPlan; }
struct Verification {
    origin: NativeUploadOrigin,
    heads: Vec<[u8; 32]>,
    name: String,
    path: String,
    // Old compatible variants first, with the incoming upload last for repair.
    variants: Vec<FileManifest>,
    variant: usize,
    chunk: usize,
    whole: CidHasher,
    ready: bool,
}
impl NativeUploadPlan {
    pub fn verify(&self) -> NativeFileRequest {
        NativeFileRequest::new(Input::Verify(self.clone()))
    }
    pub fn commit(&self) -> NativeFileRequest {
        NativeFileRequest::new(Input::Commit(self.clone()))
    }
}
use crate::store::critical_namespaces::read_pool::CriticalCatalogReadPool;
// A fetched chunk stays live while a sealed-cache duplicate is verified.
// The source reader's buffer quote also covers this full at-rest AEAD pass.
const FETCH_WORK: usize = catcoms_sync::file_service::read::SOURCE_READ_BYTES;
const CHUNK_WORK: usize = 3 * (catcoms_storage::CHUNK_PAD_CEILING + 128);

/// A full private list can be simultaneously decoded, encoded, sealed and
/// framed. Allow another full bound for readback validation and per-entry
/// metadata before the encrypted replacement is installed.
fn saved_list_write_bytes() -> usize {
    5 * catcoms_storage::kept::SavedLimit::LARGEST.read_bound() + 1024 * 1024
}

/// Detached, signed candidates for exactly one unavailable chunk of this selected file.
pub struct NativeMissingFileChunk {
    manifest: Option<[u8; 32]>,
    binding: [u8; 32],
    version: [u8; 32],
    windows: Vec<WorkspaceFileWindow>,
}
impl NativeMissingFileChunk {
    pub fn windows(&self) -> &[WorkspaceFileWindow] {
        &self.windows
    }
    pub fn install(
        self,
        bytes: Vec<u8>,
        page: crate::store::NativeWorkspacePage,
        mut original: super::NativeWikiReply,
    ) -> Result<NativeFileRequest, crate::AppError> {
        if !original.is_current() {
            return Err(super::refused());
        }
        original._payment = original._payment.retain_bytes(FETCH_WORK)?;
        Ok(NativeFileRequest::new(Input::Install(
            self,
            bytes,
            Box::new(page),
            Box::new(original),
        )))
    }
}
fn missing_chunk(
    manifest: Option<[u8; 32]>,
    binding: [u8; 32],
    selected: &file_resolution::ResolvedFile,
    index: usize,
) -> Result<NativeFileResult, SyncError> {
    let mut windows = Vec::new();
    for (entry, manifest) in &selected.variants {
        if entry.author_verified {
            let chunk = manifest.chunks.get(index).ok_or(SyncError::Malformed)?;
            windows.push(WorkspaceFileWindow {
                file: *manifest.plaintext_cid.as_bytes(),
                manifest: file_manifest_version(&entry.file_ref),
                index: u32::try_from(index).map_err(|_| SyncError::Malformed)?,
                ciphertext: *chunk.ciphertext_cid.as_bytes(),
                offset: 0,
            });
        }
    }
    if windows.is_empty() {
        return Err(SyncError::Malformed);
    }
    Ok(NativeFileResult::Missing(NativeMissingFileChunk {
        manifest,
        binding,
        version: selected.version,
        windows,
    }))
}
enum Input {
    Authority,
    Install(
        NativeMissingFileChunk,
        Vec<u8>,
        Box<crate::store::NativeWorkspacePage>,
        Box<super::NativeWikiReply>,
    ),
    Transfers,
    RecordSaved(catcoms_storage::kept::SavedFile),
    ForgetSaved(catcoms_storage::kept::SavedFileId),
    Begin(u64),
    Seal(NativeUploadOrigin, Zeroizing<Vec<u8>>, String),
    Plan(NativeUploadOrigin, String, String, FileManifest),
    Verify(NativeUploadPlan),
    Commit(NativeUploadPlan),
    Read(Cid, u64),
    Head(Cid),
    Range(Cid, [u8; 32], usize),
    Listing(Cid, [u8; 32], Option<(String, FileExpiry, [u8; 32])>),
}

pub enum NativeFileResult {
    Authorized,
    Missing(NativeMissingFileChunk),
    Fetched,
    InstallContended,
    ListingChanged,
    Transfers {
        saved: crate::store::SavedFilesLoad,
        downloads: Vec<(
            catcoms_storage::kept::DownloadStatus,
            Option<catcoms_storage::kept::ExportJournal>,
        )>,
    },
    Recorded(bool),
    Cleared,
    SavedListUnreadable,
    SavedListWriteFailed,
    Begin(NativeUploadOrigin),
    Chunk(FileRef),
    Plan(NativeUploadPlan),
    Checked(bool),
    IndexChanged,
    Published(Cid),
    Head(crate::FileMediaHead),
    Read(Zeroizing<Vec<u8>>),
}
catcoms_rt::redacted_debug! { NativeMissingFileChunk; NativeFileResult; NativeFileRequest; BoundFileJob<'_>; }

/// A single host-owned operation. The caller consumes its result only after
/// publication through the original member gate and desktop generation checks.
pub struct NativeFileRequest {
    manifest: Option<[u8; 32]>,
    input: Input,
    result: OnceLock<NativeFileResult>,
}
impl NativeFileRequest {
    fn new(input: Input) -> Self {
        Self {
            manifest: None,
            input,
            result: OnceLock::new(),
        }
    }
    /// Select an exact group-attested encryption when the user opened a row.
    pub fn with_manifest(mut self, manifest: Option<[u8; 32]>) -> Self {
        self.manifest = manifest;
        self
    }
    /// Capture the live member fence for a local export of already-held renderer bytes.
    pub fn export_authority() -> Self {
        Self::new(Input::Authority)
    }
    pub fn transfers() -> Self {
        Self::new(Input::Transfers)
    }
    pub(super) fn independent_of_index(&self) -> bool {
        matches!(
            self.input,
            Input::Authority
                | Input::Verify(_)
                | Input::Seal(..)
                | Input::Transfers
                | Input::ForgetSaved(_)
        )
    }
    /// Reserve the maximum live result plus the ciphertext, opened chunk and encoder
    /// scratch before entering the selected key. The main-window inline IPC can hold
    /// both base64 and JSON copies until its synchronous resolver publishes the result.
    pub(super) fn work_bytes(&self) -> usize {
        match self.input {
            Input::Read(_, max) => 4 * (max.min(16 * 1024 * 1024) as usize) + FETCH_WORK,
            Input::Install(..) => 1024, // The input owns the original chunk working-set payment.
            Input::Range(..) => FETCH_WORK,
            Input::Seal(..) | Input::Verify(_) => CHUNK_WORK,
            Input::Transfers => {
                catcoms_storage::kept::SavedLimit::LARGEST.read_bound() + 1024 * 1024
            }
            Input::RecordSaved(_) | Input::ForgetSaved(_) => saved_list_write_bytes(),
            _ => 1024 * 1024,
        }
    }
    pub(super) fn validate_input_payment(
        &self,
        pool: &CriticalCatalogReadPool,
    ) -> Result<(), crate::AppError> {
        if let Input::Install(_, _, _, original) = &self.input {
            original._payment.validate(pool, FETCH_WORK)?;
        }
        Ok(())
    }
    /// A safe retry is constructed only for an unchanged, read-only user request.
    pub fn retry_read(&self) -> Option<Self> {
        match self.input {
            Input::Read(cid, max) => Some(Self::read(cid, max).with_manifest(self.manifest)),
            Input::Range(cid, version, index) => {
                Some(Self::range(cid, version, index).with_manifest(self.manifest))
            }
            _ => None,
        }
    }
    pub fn reads_transfers(&self) -> bool {
        matches!(self.input, Input::Transfers)
    }
    /// Forget this membership's private Transfers entry. The saved file and its
    /// published listing remain available independently of this local record.
    pub fn forget_saved(id: catcoms_storage::kept::SavedFileId) -> Self {
        Self::new(Input::ForgetSaved(id))
    }

    /// The native exporter alone supplies a verified publication and its actual destination.
    pub fn record_saved(entry: catcoms_storage::kept::SavedFile) -> Self {
        Self::new(Input::RecordSaved(entry))
    }
    pub fn begin(size: u64) -> Self {
        Self::new(Input::Begin(size))
    }
    pub fn seal(origin: NativeUploadOrigin, bytes: Vec<u8>, mime: String) -> Self {
        Self::new(Input::Seal(origin, Zeroizing::new(bytes), mime))
    }
    pub fn publish(
        origin: NativeUploadOrigin,
        name: String,
        path: String,
        mime: String,
        cid: Cid,
        total_size: u64,
        chunks: Vec<FileRef>,
    ) -> Self {
        Self::new(Input::Plan(
            origin,
            name,
            normalize_path(&path),
            FileManifest {
                plaintext_cid: cid,
                total_size,
                mime,
                chunks,
            },
        ))
    }
    pub fn remove_listing(cid: Cid, version: [u8; 32]) -> Self {
        Self::new(Input::Listing(cid, version, None))
    }
    pub fn change_expiry(
        cid: Cid,
        version: [u8; 32],
        path: &str,
        expires: Option<u64>,
        listing: [u8; 32],
    ) -> Self {
        Self::new(Input::Listing(
            cid,
            version,
            Some((
                normalize_path(path),
                expires.map_or(FileExpiry::Never, FileExpiry::At),
                listing,
            )),
        ))
    }
    pub fn head(cid: Cid) -> Self {
        Self::new(Input::Head(cid))
    }
    pub fn range(cid: Cid, version: [u8; 32], index: usize) -> Self {
        Self::new(Input::Range(cid, version, index))
    }
    pub fn read(cid: Cid, max_bytes: u64) -> Self {
        Self::new(Input::Read(cid, max_bytes))
    }
    /// A transient admission refusal can safely repeat only a job that never ran.
    pub fn completed(&self) -> bool {
        self.result.get().is_some()
    }
    /// Reuse the paid ciphertext across an ordinary publication-fence conflict.
    /// A completed or retired Install cannot be rearmed.
    pub fn retry_contended_install(&mut self) -> bool {
        if matches!(self.result.get(), Some(NativeFileResult::InstallContended)) {
            self.result.take();
            return true;
        }
        false
    }

    pub fn take(mut self) -> Option<NativeFileResult> {
        self.result.take()
    }
}
impl Drop for NativeFileRequest {
    fn drop(&mut self) {
        // The selection may close between staging and returning its FileRef to
        // the upload map. In that case the detached owner removes its own chunk.
        if let (Input::Seal(origin, ..), Some(NativeFileResult::Chunk(chunk))) =
            (&self.input, self.result.get())
        {
            origin.discard(std::slice::from_ref(chunk));
        }
    }
}

pub(super) struct BoundFileJob<'a> {
    pub caller: &'a catcoms_rt::RequestCancellation,
    pub request: &'a NativeFileRequest,
    pub binding: &'a WikiBinding,
    pub blobs: WorkspaceBlobs,
    pub store: &'a crate::store::ServerStore,
    pub now: u64,
    pub saved: Option<crate::store::SavedFilesLoad>,
}
// A bounded original encrypted chunk includes the padding footer and the AEAD nonce/tag.
const MAX_CIPHER: usize =
    catcoms_storage::CHUNK_PAD_CEILING + catcoms_storage::PAD_FOOTER_BYTES + 40;

impl FileOperation for BoundFileJob<'_> {
    fn run(&self, access: &mut FileAccess<'_>) -> Result<(), SyncError> {
        if self.request.result.get().is_some() {
            return Err(SyncError::Malformed);
        }
        let mut blobs = self.blobs.lock().map_err(|_| SyncError::Malformed)?;
        let original = |origin: &NativeUploadOrigin| {
            if self.binding.id == origin.binding && Arc::ptr_eq(&origin.blobs, &self.blobs) {
                Ok(())
            } else {
                Err(SyncError::JoinRejected)
            }
        };
        let result = match &self.request.input {
            Input::Authority => NativeFileResult::Authorized,
            Input::Listing(cid, version, expiry) => {
                access.change_listing(
                    cid,
                    version,
                    expiry
                        .as_ref()
                        .map(|(path, value, id)| (path.as_str(), *value, *id)),
                )?;
                NativeFileResult::ListingChanged
            }
            Input::ForgetSaved(id) => {
                use crate::store::SavedFilesLoad;
                let number = u64::from_be_bytes(self.binding.id[..8].try_into().unwrap());
                match self.store.load_saved_files(number, &self.binding.id) {
                    SavedFilesLoad::Missing => NativeFileResult::Cleared,
                    SavedFilesLoad::Found(mut list) => {
                        if !list.forget(*id) {
                            NativeFileResult::Cleared
                        } else {
                            let mount = self.store.chat_mount.observer();
                            let written = self.store.save_saved_files_checked(
                                number,
                                &self.binding.id,
                                &list,
                                &mut access.storage_rng(),
                                || {
                                    if self.caller.is_cancelled() || mount.is_cancelled() {
                                        return Err(super::refused());
                                    }
                                    Ok(())
                                },
                            );
                            if written.is_ok() {
                                NativeFileResult::Cleared
                            } else {
                                NativeFileResult::SavedListWriteFailed
                            }
                        }
                    }
                    // Preserve a newer, damaged or unreadable list. Clear is
                    // idempotent and may never stand in for an explicit reset.
                    _ => NativeFileResult::SavedListUnreadable,
                }
            }
            Input::RecordSaved(entry) => {
                // The signed FileIndex still selects the published CID and size. The host
                // obtains the location only after its guarded link of the verified file.
                let rows = read_file_rows(access.doc(), access.group())
                    .map_err(|_| SyncError::Malformed)?
                    .into_iter()
                    .map(|(_, row)| row)
                    .collect::<Vec<_>>();
                if file_resolution::resolve(&rows, &entry.cid)
                    .is_none_or(|selection| selection.variants[0].1.total_size != entry.size)
                {
                    return Err(SyncError::Malformed);
                }
                let number = u64::from_be_bytes(self.binding.id[..8].try_into().unwrap());
                let limit = self
                    .store
                    .load_saved_files_limit(number, &self.binding.id)
                    .limit();
                use crate::store::SavedFilesLoad;
                let list = match self.store.load_saved_files(number, &self.binding.id) {
                    SavedFilesLoad::Missing => {
                        Some(catcoms_storage::kept::SavedFiles::new(&self.binding.id))
                    }
                    SavedFilesLoad::Found(list) => Some(list),
                    _ => None,
                };
                let saved = if let (Some(limit), Some(mut list)) = (limit, list) {
                    list.record(entry.clone(), limit)
                        && self
                            .store
                            .save_saved_files(
                                number,
                                &self.binding.id,
                                &list,
                                &mut access.storage_rng(),
                            )
                            .is_ok()
                } else {
                    false
                };
                NativeFileResult::Recorded(saved)
            }
            Input::Transfers => {
                let private = blobs.private_downloads().ok_or(SyncError::Malformed)?;
                let mut downloads = Vec::new();
                for row in private.downloads()? {
                    let journal = if row.export == catcoms_storage::kept::ExportView::Published {
                        match private.download_export_state(row.id)? {
                            Some(catcoms_storage::kept::ExportState::Published(journal)) => {
                                Some(journal)
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    downloads.push((row, journal));
                }
                NativeFileResult::Transfers {
                    saved: self.saved.clone().ok_or(SyncError::Malformed)?,
                    downloads,
                }
            }
            Input::Begin(size) => {
                if *size > read_file_size_limit(access.doc()) {
                    return Err(SyncError::Malformed);
                }
                NativeFileResult::Begin(NativeUploadOrigin {
                    binding: self.binding.id,
                    blobs: self.blobs.clone(),
                })
            }
            Input::Seal(origin, bytes, mime) => {
                original(origin)?;
                let (chunk, cipher) = access.seal_chunk(bytes, mime)?;
                if blobs.put_staged(&cipher)? != chunk.ciphertext_cid {
                    return Err(SyncError::Malformed);
                }
                NativeFileResult::Chunk(chunk)
            }
            Input::Plan(origin, name, path, manifest) => {
                original(origin)?;
                manifest.validate_layout()?;
                if manifest.total_size > read_file_size_limit(access.doc())
                    || name.len() > MAX_FILE_NAME_BYTES
                    || path.len() > MAX_FILE_PATH_BYTES
                    || manifest.mime.len() > MAX_FILE_MIME_BYTES
                {
                    return Err(SyncError::Malformed);
                }
                let listed = read_file_rows(access.doc(), access.group())
                    .map_err(|_| SyncError::Malformed)?
                    .into_iter()
                    .map(|(_, row)| row)
                    .collect::<Vec<_>>();
                let identities = manifest
                    .chunks
                    .iter()
                    .map(|chunk| (chunk.plaintext_cid, chunk.size))
                    .collect::<Vec<_>>();
                let mut variants = file_resolution::matching_uploads(
                    &listed,
                    &manifest.plaintext_cid,
                    manifest.total_size,
                    &identities,
                )
                .into_iter()
                .map(|(_, candidate)| candidate)
                .collect::<Vec<_>>();
                variants.push(manifest.clone());
                NativeFileResult::Plan(NativeUploadPlan(Arc::new(std::sync::Mutex::new(
                    Verification {
                        origin: origin.clone(),
                        heads: access.heads(),
                        name: name.clone(),
                        path: path.clone(),
                        variants,
                        variant: 0,
                        chunk: 0,
                        whole: CidHasher::new(),
                        ready: false,
                    },
                ))))
            }
            Input::Verify(plan) => {
                // One bounded original chunk per membership turn. Large uploads cannot
                // hold the workspace writer, the MLS owner or the chat queue for a full file.
                let mut proof = plan.0.lock().map_err(|_| SyncError::Malformed)?;
                original(&proof.origin)?;
                if !proof.ready {
                    let manifest = proof
                        .variants
                        .get(proof.variant)
                        .ok_or(SyncError::Malformed)?;
                    let fresh = proof.variant + 1 == proof.variants.len();
                    let chunk = manifest
                        .chunks
                        .get(proof.chunk)
                        .ok_or(SyncError::Malformed)?;
                    let expected = manifest.plaintext_cid;
                    let end = proof.chunk + 1 == manifest.chunks.len();
                    if fresh {
                        blobs.promote_staged_bounded(&chunk.ciphertext_cid, MAX_CIPHER)?;
                    }
                    let bytes = blobs
                        .get_bounded(&chunk.ciphertext_cid, MAX_CIPHER)
                        .ok()
                        .flatten()
                        .and_then(|cipher| access.open_chunk(&cipher, chunk).ok());
                    let valid = bytes.is_some_and(|bytes| {
                        proof.whole.update(&bytes);
                        !end || proof.whole.cid() == expected
                    });
                    if valid {
                        proof.chunk += 1;
                        proof.ready = end;
                    } else if fresh {
                        return Err(SyncError::Malformed);
                    } else {
                        proof.variant += 1;
                        proof.chunk = 0;
                        proof.whole = CidHasher::new();
                    }
                }
                NativeFileResult::Checked(proof.ready)
            }
            Input::Commit(plan) => {
                let proof = plan.0.lock().map_err(|_| SyncError::Malformed)?;
                original(&proof.origin)?;
                if !proof.ready {
                    return Err(SyncError::JoinRejected);
                }
                if proof.heads != access.heads() {
                    NativeFileResult::IndexChanged
                } else {
                    let manifest = &proof.variants[proof.variant];
                    let listed = read_file_rows(access.doc(), access.group())
                        .map_err(|_| SyncError::Malformed)?
                        .into_iter()
                        .map(|(_, row)| row)
                        .collect::<Vec<_>>();
                    let fresh = proof.variant + 1 == proof.variants.len();
                    let duplicate = !fresh
                        && listed.iter().any(|row| {
                            row.cid == manifest.plaintext_cid.as_bytes()
                                && row.name == proof.name
                                && row.path == proof.path
                        });
                    if !duplicate {
                        let slot = if fresh {
                            owned_slot(
                                access.doc(),
                                access.group(),
                                &access.signer(),
                                &access.author(),
                                &proof.name,
                                &proof.path,
                                &manifest.plaintext_cid,
                            )
                        } else {
                            None
                        };
                        if fresh {
                            let old = slot.as_ref().and_then(|row| {
                                bounded_file_bytes(access.doc(), row, F_REF, MAX_FILE_REF_BYTES)
                            });
                            file_resolution::admit_upload_variant(
                                &listed,
                                manifest,
                                old.as_deref(),
                            )
                            .map_err(|_| SyncError::Malformed)?;
                        }
                        access.publish(
                            &proof.name,
                            &proof.path,
                            manifest,
                            FileExpiry::At(self.now.saturating_add(crate::FILE_EXPIRY_DEFAULT_MS)),
                            slot,
                        )?;
                    }
                    NativeFileResult::Published(manifest.plaintext_cid)
                }
            }
            Input::Install(missing, bytes, page, original) => {
                if !original.is_current() {
                    return Err(SyncError::JoinRejected);
                }
                let last = page.file_page().ok_or(SyncError::JoinRejected)?;
                if last.total != bytes.len()
                    || last.window.offset as usize + last.bytes.len() != bytes.len()
                    || missing.binding != self.binding.id
                    || !missing.windows.contains(&WorkspaceFileWindow {
                        offset: 0,
                        ..last.window
                    })
                {
                    return Err(SyncError::JoinRejected);
                }
                let rows = read_file_rows(access.doc(), access.group())
                    .map_err(|_| SyncError::Malformed)?
                    .into_iter()
                    .map(|(_, row)| row)
                    .collect::<Vec<_>>();
                let selected = file_resolution::resolve_selection(
                    &rows,
                    &Cid::from_bytes(last.window.file),
                    missing.manifest,
                )
                .ok_or(SyncError::JoinRejected)?;
                if selected.version != missing.version {
                    return Err(SyncError::JoinRejected);
                }
                let chunk = selected
                    .variants
                    .iter()
                    .find_map(|(row, m)| {
                        if !row.author_verified
                            || file_manifest_version(&row.file_ref) != last.window.manifest
                        {
                            return None;
                        }
                        m.chunks.get(last.window.index as usize).filter(|chunk| {
                            chunk.ciphertext_cid.as_bytes() == &last.window.ciphertext
                        })
                    })
                    .ok_or(SyncError::JoinRejected)?;
                drop(access.open_chunk(bytes, chunk)?);
                // The selection that triggered the fetch must still authorize the
                // write even when this new turn selects the same listing and key.
                install_selected_chunk(
                    original,
                    || page.is_current_cached(),
                    blobs.as_mut(),
                    bytes,
                    &chunk.ciphertext_cid,
                )?
            }
            Input::Read(cid, _) | Input::Head(cid) | Input::Range(cid, ..) => {
                let rows = read_file_rows(access.doc(), access.group())
                    .map_err(|_| SyncError::Malformed)?
                    .into_iter()
                    .map(|(_, row)| row)
                    .collect::<Vec<_>>();
                let selected =
                    file_resolution::resolve_selection(&rows, cid, self.request.manifest)
                        .ok_or(SyncError::Malformed)?;
                let first = &selected.variants[0].1;
                let local = |index: usize| {
                    selected.variants.iter().find_map(|(_, candidate)| {
                        let chunk = candidate.chunks.get(index)?;
                        let stored = blobs
                            .get_bounded(&chunk.ciphertext_cid, MAX_CIPHER)
                            .ok()??;
                        access.open_chunk(&stored, chunk).ok()
                    })
                };
                match self.request.input {
                    Input::Range(_, version, index) => {
                        if version != selected.version {
                            return Err(SyncError::JoinRejected);
                        }
                        match local(index) {
                            Some(bytes) => NativeFileResult::Read(bytes),
                            None => missing_chunk(
                                self.request.manifest,
                                self.binding.id,
                                &selected,
                                index,
                            )?,
                        }
                    }
                    Input::Read(_, max) => {
                        if first.total_size > max.min(16 * 1024 * 1024) {
                            return Err(SyncError::Malformed);
                        }
                        let mut bytes =
                            Zeroizing::new(Vec::with_capacity(first.total_size as usize));
                        let mut missing = None;
                        for index in 0..first.chunks.len() {
                            if let Some(part) = local(index) {
                                bytes.extend_from_slice(&part);
                            } else {
                                missing = Some(index);
                                break;
                            }
                        }
                        if let Some(index) = missing {
                            missing_chunk(self.request.manifest, self.binding.id, &selected, index)?
                        } else if bytes.len() as u64 == first.total_size && Cid::of(&bytes) == *cid
                        {
                            NativeFileResult::Read(bytes)
                        } else {
                            return Err(SyncError::Malformed);
                        }
                    }
                    _ => NativeFileResult::Head(crate::FileMediaHead {
                        total_size: first.total_size,
                        mime: first.mime.clone(),
                        manifest_version: selected.version,
                    }),
                }
            }
        };
        self.request
            .result
            .set(result)
            .map_err(|_| SyncError::Malformed)
    }
}

fn install_selected_chunk(
    original: &super::NativeWikiReply,
    peer_current: impl Fn() -> bool,
    blobs: &mut dyn catcoms_storage::BlobStore,
    bytes: &[u8],
    expected: &Cid,
) -> Result<NativeFileResult, SyncError> {
    use crate::store::V2MemberSaveRefusal;
    let mut refusal = None;
    let stored = blobs.put_guarded(bytes, &mut |publish| match original.with_current(|| {
        if !peer_current() {
            return Err(catcoms_storage::StorageError::Malformed);
        }
        publish()
    }) {
        Ok(result) => result,
        Err(reason) => {
            refusal = Some(reason);
            Err(catcoms_storage::StorageError::Malformed)
        }
    });
    match refusal {
        Some(V2MemberSaveRefusal::Busy) => Ok(NativeFileResult::InstallContended),
        Some(_) => Err(SyncError::JoinRejected),
        None if &stored? == expected => Ok(NativeFileResult::Fetched),
        None => Err(SyncError::Malformed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_clear_prepays_the_full_saved_list_replacement() {
        let id = catcoms_storage::kept::SavedFileId::from_bytes([4; 16]);
        let quote = NativeFileRequest::forget_saved(id).work_bytes();
        assert!(quote >= 5 * catcoms_storage::kept::SavedLimit::LARGEST.read_bound());
        assert!(CriticalCatalogReadPool::new(quote - 1)
            .unwrap()
            .try_reserve(quote)
            .is_err());
        assert!(CriticalCatalogReadPool::new(quote)
            .unwrap()
            .try_reserve(quote)
            .is_ok());
    }

    #[test]
    fn full_chunk_install_and_retry_fit_the_prepaid_sealed_read_budget() {
        use catcoms_storage::{BlobReadPlan, BlobStore, SealingBlobStore};
        use rand_core::SeedableRng;
        assert!(BlobReadPlan::memory_bound(MAX_CIPHER).unwrap() <= FETCH_WORK);
        let too_small = CriticalCatalogReadPool::new(FETCH_WORK - 1).unwrap();
        assert!(too_small.try_reserve(FETCH_WORK).is_err());
        let pool = CriticalCatalogReadPool::new(FETCH_WORK).unwrap();
        let (_owner, signal) = tokio::sync::watch::channel(false);
        let original = super::super::NativeWikiReply {
            profile_slot: None,
            received_change: false,
            network: None,
            json: String::new(),
            read: None,
            membership: None,
            caller: catcoms_rt::RequestCancellation::new(signal.clone(), None),
            mount: catcoms_rt::RequestCancellation::new(signal, None),
            _payment: pool.try_reserve(FETCH_WORK).unwrap(),
        };
        let dir = tempfile::tempdir().unwrap();
        let mut cache = SealingBlobStore::open_cache(
            dir.path(),
            [7; 32],
            rand_chacha::ChaCha20Rng::seed_from_u64(4),
        )
        .unwrap();
        let chunk = vec![0xa1; MAX_CIPHER];
        let cid = Cid::of(&chunk);
        for pass in 0..3 {
            if pass == 2 {
                // A corrupt duplicate still has the correct filename and full disk length.
                use std::io::Write;
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(dir.path().join(cid.to_hex()))
                    .unwrap()
                    .write_all(&[0xff; 64])
                    .unwrap();
            }
            assert!(matches!(
                install_selected_chunk(&original, || true, &mut cache, &chunk, &cid),
                Ok(NativeFileResult::Fetched)
            ));
            assert!(cache
                .get_bounded(&cid, MAX_CIPHER)
                .unwrap()
                .is_some_and(|held| held == chunk));
            assert_eq!(pool.charged_for_test(), FETCH_WORK);
        }
    }

    #[test]
    fn fresh_peer_page_cannot_install_after_the_original_file_selection_retires() {
        let (caller_owner, caller) = tokio::sync::watch::channel(false);
        let (_mount_owner, mount) = tokio::sync::watch::channel(false);
        let pool = CriticalCatalogReadPool::new(FETCH_WORK).unwrap();
        let original = super::super::NativeWikiReply {
            profile_slot: None,
            received_change: false,
            network: None,
            json: String::new(),
            read: None,
            membership: None,
            caller: catcoms_rt::RequestCancellation::new(caller, None),
            mount: catcoms_rt::RequestCancellation::new(mount, None),
            _payment: pool.try_reserve(FETCH_WORK).unwrap(),
        };
        use catcoms_storage::{BlobStore, SealingBlobStore};
        let dir = tempfile::tempdir().unwrap();
        use rand_core::SeedableRng;
        let mut cache = SealingBlobStore::open_cache(
            dir.path(),
            [7; 32],
            rand_chacha::ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
        let bytes = b"verified file payload";
        let cid = Cid::of(bytes);
        assert!(install_selected_chunk(&original, || false, &mut cache, bytes, &cid).is_err());
        assert!(!cache.has(&cid));
        let other = b"healthy file";
        assert!(matches!(
            install_selected_chunk(&original, || true, &mut cache, other, &Cid::of(other)),
            Ok(NativeFileResult::Fetched)
        ));
        drop(caller_owner);
        assert!(install_selected_chunk(&original, || true, &mut cache, bytes, &cid).is_err());
        assert!(!cache.has(&cid));
    }
}
