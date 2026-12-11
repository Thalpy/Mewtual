//! Resolve randomized encryptions without trusting a member's whole-file CID as byte identity.
use std::collections::BTreeMap;

use super::{file_manifest_version, Cid, FileEntry, FileManifest, MAX_FILE_BYTES};
use super::{AppError, CryptoRngCore, MeshTransport, RequestCancellation, Server};

/// Bound authentication and provider attempts per chunk independently of the index row limit.
pub(super) const MAX_MANIFEST_VARIANTS: usize = 4;

pub(super) struct ResolvedFile {
    /// Sorted by exact manifest digest, independent of replicated row arrival order.
    pub variants: Vec<(FileEntry, FileManifest)>,
    /// Binds the entire admitted set, so adding/removing even a fallback invalidates caches.
    pub version: [u8; 32],
}

/// Only encryption may differ. Chunk plaintext hashes are checked again by `open_file`; this
/// comparison never makes an alternative wrapped key or ciphertext implicitly authenticated.
pub(super) fn equivalent(a: &FileManifest, b: &FileManifest) -> bool {
    a.plaintext_cid == b.plaintext_cid
        && a.total_size == b.total_size
        && a.mime == b.mime
        && a.chunks.len() == b.chunks.len()
        && a.chunks.iter().zip(&b.chunks).all(|(a, b)| {
            a.plaintext_cid == b.plaintext_cid && a.size == b.size && a.mime == b.mime
        })
}

/// A fresh encryption can repair one compatible slot. When another filename
/// retains its old encryption, that variant still counts towards the same cap.
pub(super) fn admit_upload_variant(
    listed: &[FileEntry],
    manifest: &FileManifest,
    old: Option<&[u8]>,
) -> Result<(), AppError> {
    if !listed
        .iter()
        .any(|entry| entry.cid == manifest.plaintext_cid.as_bytes())
    {
        return Ok(());
    }
    let resolved = resolve(listed, &manifest.plaintext_cid)
        .ok_or_else(|| AppError::Invalid("conflicting file manifests prevent repair".into()))?;
    if !equivalent(&resolved.variants[0].1, manifest) {
        return Err(AppError::Invalid(
            "repair upload differs from the listed chunk layout or MIME".into(),
        ));
    }
    let replaces_last = old
        .is_some_and(|previous| listed.iter().filter(|row| row.file_ref == previous).count() == 1);
    if resolved.variants.len() >= MAX_MANIFEST_VARIANTS && !replaces_last {
        return Err(AppError::Invalid(
            "too many encrypted variants to publish a repair".into(),
        ));
    }
    Ok(())
}

/// Reject an index-authored size/chunk plan before any local I/O. Otherwise a peer can claim a
/// tiny upload's whole CID while referencing the same large held donor chunk hundreds of times,
/// making a small user action trigger file-sized repeated decryption. MIME inheritance remains
/// the existing dedup behavior; plaintext chunk identities and sizes come from this upload.
pub(super) fn reusable_upload_entry(
    entries: &[FileEntry],
    cid: &Cid,
    total_size: u64,
    chunk_identities: &[(Cid, u64)],
    mut verify: impl FnMut(&FileManifest) -> bool,
) -> Option<FileEntry> {
    matching_uploads(entries, cid, total_size, chunk_identities)
        .into_iter()
        .find(|(_, manifest)| verify(manifest))
        .map(|(entry, _)| entry)
}

/// Ordered, bounded candidates that agree with the upload's actual chunk identities.
pub(super) fn matching_uploads(
    entries: &[FileEntry],
    cid: &Cid,
    total_size: u64,
    chunk_identities: &[(Cid, u64)],
) -> Vec<(FileEntry, FileManifest)> {
    resolve(entries, cid)
        .map(|selected| {
            selected
                .variants
                .into_iter()
                .filter(|(_, manifest)| {
                    manifest.total_size == total_size
                        && manifest.chunks.len() == chunk_identities.len()
                        && manifest.chunks.iter().zip(chunk_identities).all(
                            |(chunk, (cid, size))| {
                                chunk.plaintext_cid == *cid && chunk.size == *size
                            },
                        )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Stable identity of an already validated, nonempty, strictly ordered manifest set. Saved V4
/// ownership uses this same function at resume; adding/removing candidates cannot preserve it.
pub(super) fn manifest_set_version(versions: impl ExactSizeIterator<Item = [u8; 32]>) -> [u8; 32] {
    let count = versions.len();
    if count == 1 {
        return versions.into_iter().next().expect("nonempty validated set");
    }
    let mut hash = blake3::Hasher::new();
    hash.update(b"mewtual-file-media-variants/v1");
    hash.update(&(count as u64).to_be_bytes());
    for version in versions {
        hash.update(&version);
    }
    *hash.finalize().as_bytes()
}

/// A V2 page request already names one exact, group-attested manifest. Inspect
/// only that variant. Other listings of the same plaintext can have different
/// MIME claims, randomized keys or chunk layouts, and confer no authority here.
/// The caller obtained these rows from the selected group's bounded projection.
pub(super) fn attested_variant(
    entries: &[FileEntry],
    cid: &Cid,
    version: &[u8; 32],
) -> Option<FileManifest> {
    let entry = entries.iter().find(|entry| {
        entry.author_verified
            && entry.cid == cid.as_bytes()
            && &file_manifest_version(&entry.file_ref) == version
    })?;
    let manifest = FileManifest::decode_or_legacy(&entry.file_ref).ok()?;
    (manifest.plaintext_cid == *cid && manifest.total_size <= MAX_FILE_BYTES as u64)
        .then_some(manifest)
}

/// A Files pane row selects its attested manifest independently of other rows
/// advertising the same plaintext CID. Older links that name only a CID still
/// require the entire candidate set to agree on MIME and chunk layout.
pub(super) fn resolve_selection(
    entries: &[FileEntry],
    cid: &Cid,
    manifest: Option<[u8; 32]>,
) -> Option<ResolvedFile> {
    let Some(version) = manifest else {
        return resolve(entries, cid);
    };
    let checked = attested_variant(entries, cid, &version)?;
    let row = entries.iter().find(|row| {
        row.author_verified
            && row.cid == cid.as_bytes()
            && file_manifest_version(&row.file_ref) == version
    })?;
    Some(ResolvedFile {
        variants: vec![(row.clone(), checked)],
        version,
    })
}
/// Metadata-only, fail-closed resolution shared by uploads, downloads, previews and inventory.
/// Legacy chunk layouts and differing MIME claims remain conflicts unless they agree exactly.
pub(super) fn resolve(entries: &[FileEntry], cid: &Cid) -> Option<ResolvedFile> {
    let mut variants = BTreeMap::new();
    for entry in entries.iter().filter(|entry| entry.cid == cid.as_bytes()) {
        let version = file_manifest_version(&entry.file_ref);
        if variants.contains_key(&version) {
            continue;
        }
        if variants.len() == MAX_MANIFEST_VARIANTS {
            return None;
        }
        let manifest = FileManifest::decode_or_legacy(&entry.file_ref).ok()?;
        if manifest.total_size > MAX_FILE_BYTES as u64 {
            return None;
        }
        if let Some((_, first)) = variants.values().next() {
            if !equivalent(first, &manifest) {
                return None;
            }
        }
        variants.insert(version, (entry.clone(), manifest));
    }
    variants.keys().next()?;
    let version = manifest_set_version(variants.keys().copied());
    Some(ResolvedFile {
        variants: variants.into_values().collect(),
        version,
    })
}

impl<T: MeshTransport, R: CryptoRngCore> Server<T, R> {
    /// Exhaust local alternatives before waiting for any provider. Every returned byte is opened
    /// against its own exact reference; equivalence only establishes which plaintext is allowed.
    pub(super) async fn fetch_resolved_chunk(
        &mut self,
        resolved: &ResolvedFile,
        index: usize,
        cancellation: Option<RequestCancellation>,
    ) -> Result<(Vec<u8>, Option<String>), AppError> {
        if index >= resolved.variants[0].1.chunks.len() {
            return Err(AppError::Invalid(format!("chunk {index} is out of range")));
        }
        let cancelled = || {
            cancellation
                .as_ref()
                .is_some_and(RequestCancellation::is_cancelled)
        };
        if cancelled() {
            return Err(AppError::Invalid("file download cancelled".into()));
        }
        let mut missing = Vec::new();
        let mut last_error = AppError::Invalid(format!(
            "file not available yet; no connected peer has chunk {index}"
        ));
        for (_, manifest) in &resolved.variants {
            let reference = &manifest.chunks[index];
            if let Some(ciphertext) = self.sync.get_blob(&reference.ciphertext_cid) {
                match self.sync.open_file(&ciphertext, reference) {
                    Ok(plaintext) => return Ok((plaintext, None)),
                    Err(error) => {
                        last_error = AppError::Invalid(format!(
                            "chunk {index} could not be decrypted: {error}"
                        ))
                    }
                }
                // The content-addressed ciphertext is already readable. Fetching the same CID
                // cannot repair this bad exact key/reference, and reopening it would double work.
            } else {
                missing.push(reference);
            }
        }
        for reference in missing {
            if cancelled() {
                return Err(AppError::Invalid("file download cancelled".into()));
            }
            match self
                .fetch_and_open_chunk_cancellable(reference, index, cancellation.clone())
                .await
            {
                Ok(chunk) => return Ok(chunk),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }
}
