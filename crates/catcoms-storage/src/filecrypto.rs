//! Per-file encryption.
//!
//! Each file gets a fresh random content key; the ciphertext is what is stored
//! and content-addressed. The content key is then **wrapped** under a channel
//! wrap key with its own **per-file wrap nonce**; the review fix: because the
//! wrap key is shared per channel-epoch, reusing a nonce across files would be a
//! catastrophic AEAD misuse, so every file's wrap gets a unique random nonce.

use catcoms_crypto::{seal, unseal, SealedBlob};
use catcoms_rt::CryptoRngCore;
use catcoms_wire::{Decoder, Encoder};

use crate::cid::Cid;
use crate::pad::{self, CHUNK_PAD_CEILING, CHUNK_PAD_FLOOR};
use crate::StorageError;

/// Metadata describing an encrypted file: its content addresses, its wrapped
/// content key, and basic attributes. This is what travels in the channel CRDT;
/// the ciphertext blob itself is fetched by `ciphertext_cid`.
#[derive(Clone, Debug)]
pub struct FileRef {
    /// Address of the plaintext (stable identity of the file's content).
    pub plaintext_cid: Cid,
    /// Address of the stored/transferred ciphertext blob.
    pub ciphertext_cid: Cid,
    /// The content key sealed under the channel wrap key (with a per-file nonce).
    pub wrapped_key: SealedBlob,
    /// Plaintext size in bytes.
    pub size: u64,
    /// MIME type.
    pub mime: String,
}

const FILE_ENTRY_ATTEST_DOMAIN: &[u8] = b"catcoms/file-entry-attestation/v1";

fn push_attested_part(out: &mut Vec<u8>, part: &[u8]) {
    out.extend_from_slice(&(part.len() as u64).to_be_bytes());
    out.extend_from_slice(part);
}

/// Canonical, group-bound statement proving which device created one exact file listing.
pub fn file_entry_attestation_payload(
    group_id: &[u8],
    name: &str,
    author: &str,
    path: &str,
    file_ref: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        FILE_ENTRY_ATTEST_DOMAIN.len()
            + group_id.len()
            + name.len()
            + author.len()
            + path.len()
            + file_ref.len()
            + 5 * 8,
    );
    out.extend_from_slice(FILE_ENTRY_ATTEST_DOMAIN);
    for part in [
        group_id,
        name.as_bytes(),
        author.as_bytes(),
        path.as_bytes(),
        file_ref,
    ] {
        push_attested_part(&mut out, part);
    }
    out
}

fn encode_blob(blob: &SealedBlob) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + blob.ciphertext.len());
    out.extend_from_slice(&blob.nonce);
    out.extend_from_slice(&blob.ciphertext);
    out
}

fn decode_blob(bytes: &[u8]) -> Result<SealedBlob, StorageError> {
    if bytes.len() < 24 {
        return Err(StorageError::Malformed);
    }
    let mut nonce = [0u8; 24];
    nonce.copy_from_slice(&bytes[..24]);
    Ok(SealedBlob {
        nonce,
        ciphertext: bytes[24..].to_vec(),
    })
}

/// Encrypt `plaintext` for storage. Returns its [`FileRef`] and the ciphertext
/// blob to store (named by `ciphertext_cid`). `wrap_key` is the channel's
/// file-wrap key for the current epoch.
///
/// The plaintext is **size-quantized before it is sealed** ([`crate::pad`], the chunk ladder),
/// so the blob a forwarder measures is one of a dozen sizes rather than the file's exact length.
/// The padding is inside the AEAD, so it cannot be stripped; `plaintext_cid` and `size` still
/// describe the **true** plaintext, so the file's identity, whole-file reassembly and the index's
/// dedup are all untouched.
pub fn seal_file(
    plaintext: &[u8],
    mime: &str,
    wrap_key: &[u8; 32],
    rng: &mut impl CryptoRngCore,
) -> Result<(FileRef, Vec<u8>), StorageError> {
    let mut content_key = [0u8; 32];
    rng.fill_bytes(&mut content_key);

    let padded = pad::pad(plaintext, CHUNK_PAD_FLOOR, CHUNK_PAD_CEILING)?;
    let content = seal(&content_key, &padded, rng)?; // random per-file content nonce
    let stored = encode_blob(&content);
    let ciphertext_cid = Cid::of(&stored);
    let plaintext_cid = Cid::of(plaintext);

    let wrapped_key = seal(wrap_key, &content_key, rng)?; // random per-file wrap nonce

    Ok((
        FileRef {
            plaintext_cid,
            ciphertext_cid,
            wrapped_key,
            size: plaintext.len() as u64,
            mime: mime.to_string(),
        },
        stored,
    ))
}

/// Decrypt a stored ciphertext blob given its [`FileRef`] and the channel wrap
/// key. Verifies both content addresses.
///
/// The sealed payload is a padded frame ([`seal_file`]); a blob sealed **before** padding was
/// introduced is not, so the frame is peeled only when peeling it yields the plaintext the
/// `FileRef` names. `plaintext_cid` is the arbiter, which is what makes that fallback safe: a
/// frame that unpads to the wrong bytes, and raw bytes that are not the right file, both end at
/// the same `CidMismatch` rather than at a silently truncated payload.
pub fn open_file(
    stored: &[u8],
    file_ref: &FileRef,
    wrap_key: &[u8; 32],
) -> Result<Vec<u8>, StorageError> {
    if Cid::of(stored) != file_ref.ciphertext_cid {
        return Err(StorageError::CidMismatch);
    }
    let content_key_bytes = unseal(wrap_key, &file_ref.wrapped_key)?;
    let content_key: [u8; 32] = content_key_bytes
        .as_slice()
        .try_into()
        .map_err(|_| StorageError::Malformed)?;

    let content = decode_blob(stored)?;
    let sealed_payload = unseal(&content_key, &content)?;
    if let Ok(body) = pad::unpad(&sealed_payload, CHUNK_PAD_FLOOR, CHUNK_PAD_CEILING) {
        if Cid::of(body) == file_ref.plaintext_cid {
            return checked_len(body.to_vec(), file_ref);
        }
    }
    // Pre-padding blob (or a frame that does not describe this file). The address check below is
    // the only thing that decides.
    if Cid::of(&sealed_payload) != file_ref.plaintext_cid {
        return Err(StorageError::CidMismatch);
    }
    checked_len(sealed_payload, file_ref)
}

/// Hold a decrypted chunk to the length its [`FileRef`] declares.
///
/// The address check above pins *which* bytes these are, but not how many the ref claimed they
/// were, and `size` is the field a manifest's layout is checked against. Without this, a member
/// can declare a small size on a large chunk and every size-derived bound upstream (the file's
/// total, a range request, a progress total) describes something other than what was decrypted.
/// An honestly sealed ref always carries the true plaintext length, so this only ever rejects a
/// ref that was authored to disagree with its own content.
fn checked_len(plaintext: Vec<u8>, file_ref: &FileRef) -> Result<Vec<u8>, StorageError> {
    if plaintext.len() as u64 != file_ref.size {
        return Err(StorageError::Malformed);
    }
    Ok(plaintext)
}

impl FileRef {
    /// Canonical encoding for embedding in the channel CRDT / wire.
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Encoder::new();
        e.put_bytes(self.plaintext_cid.as_bytes()).expect("32 fits");
        e.put_bytes(self.ciphertext_cid.as_bytes())
            .expect("32 fits");
        e.put_bytes(&self.wrapped_key.nonce).expect("24 fits");
        e.put_bytes(&self.wrapped_key.ciphertext)
            .expect("wrapped key fits");
        e.put_u64(self.size);
        e.put_str(&self.mime).expect("mime fits");
        e.finish()
    }

    /// Parse a [`FileRef`] produced by [`FileRef::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let mut d = Decoder::new(bytes);
        let plaintext_cid: [u8; 32] = d
            .get_bytes()
            .map_err(|_| StorageError::Malformed)?
            .try_into()
            .map_err(|_| StorageError::Malformed)?;
        let ciphertext_cid: [u8; 32] = d
            .get_bytes()
            .map_err(|_| StorageError::Malformed)?
            .try_into()
            .map_err(|_| StorageError::Malformed)?;
        let nonce: [u8; 24] = d
            .get_bytes()
            .map_err(|_| StorageError::Malformed)?
            .try_into()
            .map_err(|_| StorageError::Malformed)?;
        let ciphertext = d.get_bytes().map_err(|_| StorageError::Malformed)?.to_vec();
        let size = d.get_u64().map_err(|_| StorageError::Malformed)?;
        let mime = d
            .get_str()
            .map_err(|_| StorageError::Malformed)?
            .to_string();
        d.finish().map_err(|_| StorageError::Malformed)?;
        Ok(Self {
            plaintext_cid: Cid::from_bytes(plaintext_cid),
            ciphertext_cid: Cid::from_bytes(ciphertext_cid),
            wrapped_key: SealedBlob { nonce, ciphertext },
            size,
            mime,
        })
    }
}

/// Leading byte distinguishing a [`FileManifest`] encoding from a legacy single [`FileRef`] in the
/// CRDT's opaque ref field. A `FileRef::encode` starts with a 4-byte length prefix (`0x00 …`), so a
/// `0xF1` first byte unambiguously marks a manifest.
const MANIFEST_TAG: u8 = 0xF1;

/// Hard upper bound on the chunk count a manifest may declare: the product's real maximum
/// (1 GiB files / 8 MiB chunks). This is a parse guard against a hostile count, so it must be
/// the true maximum and not a comfortable margin above it; a manifest is authored by a member, and
/// every extra chunk it is allowed to name is a chunk a reader will fetch, decrypt and write.
/// Raising the product's file-size limit means raising this in step (`catcoms-app` static-asserts
/// that its own `MAX_FILE_BYTES` still fits).
///
/// Raised from 32 (256 MiB) on 2026-09-04, because 256 MiB was too small for what people
/// actually share. What that costs is stated plainly: a member can now commit a downloader to
/// four times as much fetch, decrypt and write work in one listing. Two things bound it. The
/// work happens only for a file somebody chooses to download, and the default file-trust policy
/// fetches nothing passively; and a server's own limit ([`catcoms_app::Server::set_file_size_limit`])
/// is a separate, lower policy ceiling that an owner sets per server. This constant is only the
/// point past which a manifest is malformed rather than merely against policy.
pub const MAX_CHUNKS: u32 = 128;

/// The largest single blob a **legacy** (pre-chunking) entry could name: one blob-fetch response.
/// A legacy entry is one un-chunked `FileRef`, so it is the one shape allowed to exceed the chunk
/// size, and only up to here.
const LEGACY_MAX_SINGLE_BLOB: u64 = 16 * 1024 * 1024;

/// A file described as an ordered list of independently-sealed **chunks** plus the whole-file
/// identity, so a file larger than one blob-fetch response can be transferred chunk-by-chunk. The
/// common small-file case is a 1-chunk manifest. Each chunk is a full [`FileRef`] (its own content
/// key, wrapped under the channel file-wrap key); reusing the reviewed `seal_file`/`open_file`
/// primitives per chunk, no new crypto. Stored inline in the channel CRDT like a single `FileRef`.
#[derive(Clone, Debug)]
pub struct FileManifest {
    /// Address of the whole-file plaintext; the file's stable identity (UI/embeds use this).
    pub plaintext_cid: Cid,
    /// Whole-file plaintext size in bytes.
    pub total_size: u64,
    /// MIME type.
    pub mime: String,
    /// The chunks in order; concatenating each chunk's decrypted plaintext reconstructs the file.
    pub chunks: Vec<FileRef>,
}

impl FileManifest {
    /// Canonical encoding for embedding in the channel CRDT (tagged so it's distinguishable from a
    /// legacy single `FileRef`).
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Encoder::new();
        e.put_u8(MANIFEST_TAG);
        e.put_bytes(self.plaintext_cid.as_bytes()).expect("32 fits");
        e.put_u64(self.total_size);
        e.put_str(&self.mime).expect("mime fits");
        e.put_u32(self.chunks.len() as u32);
        for c in &self.chunks {
            e.put_bytes(&c.encode()).expect("chunk ref fits");
        }
        e.finish()
    }

    /// Parse a [`FileManifest`] produced by [`FileManifest::encode`]. Errors `Malformed` (and
    /// notably without consuming on a missing tag, so the caller can fall back to [`FileRef::decode`]
    /// for a legacy entry).
    pub fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let mut d = Decoder::new(bytes);
        if d.get_u8().map_err(|_| StorageError::Malformed)? != MANIFEST_TAG {
            return Err(StorageError::Malformed);
        }
        let plaintext_cid: [u8; 32] = d
            .get_bytes()
            .map_err(|_| StorageError::Malformed)?
            .try_into()
            .map_err(|_| StorageError::Malformed)?;
        let total_size = d.get_u64().map_err(|_| StorageError::Malformed)?;
        let mime = d
            .get_str()
            .map_err(|_| StorageError::Malformed)?
            .to_string();
        let count = d.get_u32().map_err(|_| StorageError::Malformed)?;
        // Bound the count BEFORE pre-allocating, so a hostile/corrupt manifest with a huge count
        // can't trigger a multi-GB `Vec::with_capacity` and OOM the reader (the bytes themselves
        // are bounded by `get_bytes`, but the outer capacity is not).
        if count > MAX_CHUNKS {
            return Err(StorageError::Malformed);
        }
        let mut chunks = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let raw = d.get_bytes().map_err(|_| StorageError::Malformed)?;
            chunks.push(FileRef::decode(raw)?);
        }
        d.finish().map_err(|_| StorageError::Malformed)?;
        let manifest = Self {
            plaintext_cid: Cid::from_bytes(plaintext_cid),
            total_size,
            mime,
            chunks,
        };
        // Decoding is where the layout is enforced, so no reader can forget to. See
        // [`validate_layout`](Self::validate_layout): `total_size` and `chunks` are two
        // member-authored fields describing one thing, and nothing else ties them together.
        manifest.validate_layout()?;
        Ok(manifest)
    }

    /// Check that the chunk list is the one and only layout `total_size` implies.
    ///
    /// `total_size` and `chunks.len()` are both written by whoever authored the listing, and they
    /// are used for different things: the declared size bounds the file and drives the UI, while
    /// the chunk count decides how much a reader actually fetches, decrypts and writes. Left
    /// independent, a member can declare one byte and attach 32 full chunks, and the whole-file
    /// address check does not catch it: the author simply computes that address over the expanded
    /// plaintext. The reader then does 256 MiB of work for a file its own UI called one byte.
    ///
    /// So the layout is not a range check, it is an equality: for a file of `total_size` there is
    /// exactly one legal chunk list, and this is it.
    pub fn validate_layout(&self) -> Result<(), StorageError> {
        // An empty file is still one (empty) chunk, so every manifest names at least one.
        let expected = (self.total_size.max(1)).div_ceil(CHUNK_PAD_CEILING as u64);
        if expected > MAX_CHUNKS as u64 || self.chunks.len() as u64 != expected {
            return Err(StorageError::Malformed);
        }
        for (i, chunk) in self.chunks.iter().enumerate() {
            // Every chunk but the last is full; the last carries the remainder (0 for an empty
            // file). Uniform chunks are also what lets the media reader turn a byte offset into a
            // chunk index by dividing.
            let start = i as u64 * CHUNK_PAD_CEILING as u64;
            let expected_len = (self.total_size - start).min(CHUNK_PAD_CEILING as u64);
            if chunk.size != expected_len {
                return Err(StorageError::Malformed);
            }
        }
        Ok(())
    }

    /// Read a ref field that is either a tagged `FileManifest` (new) or a legacy single `FileRef`
    /// (old): try the manifest, else decode one `FileRef` and present it as a 1-chunk manifest.
    ///
    /// The legacy shape predates chunking, when a whole file was one blob-fetch response, so it is
    /// the one entry allowed to name a single chunk larger than the chunk size. It is still bounded
    /// (one ref, at most one response), which is what keeps it out of the amplification the tagged
    /// layout check exists to stop.
    pub fn decode_or_legacy(bytes: &[u8]) -> Result<Self, StorageError> {
        match Self::decode(bytes) {
            Ok(m) => Ok(m),
            Err(_) => {
                let r = FileRef::decode(bytes)?;
                if r.size > LEGACY_MAX_SINGLE_BLOB {
                    return Err(StorageError::Malformed);
                }
                Ok(Self {
                    plaintext_cid: r.plaintext_cid,
                    total_size: r.size,
                    mime: r.mime.clone(),
                    chunks: vec![r],
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::{RngCore, SeedableRng};

    fn rng(seed: u64) -> ChaCha20Rng {
        ChaCha20Rng::seed_from_u64(seed)
    }

    #[test]
    fn seal_open_roundtrips() {
        let mut r = rng(1);
        let wrap = [5u8; 32];
        let (file_ref, stored) = seal_file(b"the file body", "text/plain", &wrap, &mut r).unwrap();
        assert_eq!(file_ref.ciphertext_cid, Cid::of(&stored));
        assert_eq!(file_ref.plaintext_cid, Cid::of(b"the file body"));
        assert_eq!(file_ref.size, 13);

        let plaintext = open_file(&stored, &file_ref, &wrap).unwrap();
        assert_eq!(plaintext, b"the file body");
    }

    #[test]
    fn manifest_round_trips_and_reassembles() {
        // A real multi-chunk file: full chunks and one short tail. The sizes matter, because a
        // manifest's layout has to be the one its declared total implies; a three-chunk manifest
        // of six-byte chunks is not a shape any file can have.
        let whole_len = CHUNK_PAD_CEILING * 2 + 7;
        let manifest = manifest_over(&whole_of(whole_len));
        let encoded = manifest.encode();
        // The tag distinguishes it from a legacy single FileRef.
        assert_eq!(encoded[0], MANIFEST_TAG);

        let decoded = FileManifest::decode(&encoded).unwrap();
        assert_eq!(decoded.total_size, whole_len as u64);
        assert_eq!(decoded.chunks.len(), 3);
        assert_eq!(decoded.plaintext_cid, Cid::of(&whole_of(whole_len)));
        // decode_or_legacy also accepts it.
        assert_eq!(
            FileManifest::decode_or_legacy(&encoded)
                .unwrap()
                .chunks
                .len(),
            3
        );
    }

    /// A position-dependent "file" of `len` bytes, so a mis-ordered chunk changes the result.
    fn whole_of(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    /// Seal `whole` the way `add_file` does: `CHUNK_PAD_CEILING` chunks with a short tail.
    fn manifest_over(whole: &[u8]) -> FileManifest {
        let mut r = rng(7);
        let wrap = [9u8; 32];
        let mut chunks = Vec::new();
        for part in whole.chunks(CHUNK_PAD_CEILING) {
            chunks.push(
                seal_file(part, "application/octet-stream", &wrap, &mut r)
                    .unwrap()
                    .0,
            );
        }
        if chunks.is_empty() {
            chunks.push(
                seal_file(&[], "application/octet-stream", &wrap, &mut r)
                    .unwrap()
                    .0,
            );
        }
        FileManifest {
            plaintext_cid: Cid::of(whole),
            total_size: whole.len() as u64,
            mime: "application/octet-stream".into(),
            chunks,
        }
    }

    #[test]
    fn a_manifest_with_an_absurd_chunk_count_is_rejected_before_allocating() {
        // A hostile/corrupt manifest declaring a huge chunk count must be rejected at the count
        // check, not pre-allocate a multi-GB Vec.
        let mut e = catcoms_wire::Encoder::new();
        e.put_u8(MANIFEST_TAG);
        e.put_bytes(&[0u8; 32]).unwrap();
        e.put_u64(0);
        e.put_str("x").unwrap();
        e.put_u32(u32::MAX); // absurd count
        let bytes = e.finish();
        assert!(matches!(
            FileManifest::decode(&bytes),
            Err(StorageError::Malformed)
        ));
    }

    #[test]
    fn a_manifest_cannot_declare_a_small_file_and_attach_a_large_one() {
        // The amplification a member gets if `total_size` and `chunks` are allowed to disagree.
        // One valid full chunk, repeated, under a one-byte declared size: the UI would show a
        // one-byte file, and the reader would fetch, decrypt and write 256 MiB of it. The
        // whole-file address is no defence, because the author computes it over the expansion.
        let mut hostile = manifest_over(&whole_of(CHUNK_PAD_CEILING));
        let chunk = hostile.chunks[0].clone();
        hostile.chunks = vec![chunk; MAX_CHUNKS as usize];
        hostile.total_size = 1;
        assert!(hostile.validate_layout().is_err());
        assert!(matches!(
            FileManifest::decode(&hostile.encode()),
            Err(StorageError::Malformed)
        ));
    }

    #[test]
    fn a_manifest_must_have_exactly_the_chunks_its_size_implies() {
        let legal = manifest_over(&whole_of(CHUNK_PAD_CEILING + 5));
        assert_eq!(legal.chunks.len(), 2);
        legal.validate_layout().unwrap();

        // One chunk too few, and one too many, for the same declared size.
        let mut short = legal.clone();
        short.chunks.pop();
        assert!(short.validate_layout().is_err());
        let mut long = legal.clone();
        long.chunks.push(legal.chunks[0].clone());
        assert!(long.validate_layout().is_err());

        // The right count, but the tail claims to be full: the sizes must add up to the total.
        let mut fat_tail = legal.clone();
        fat_tail.chunks[1].size = CHUNK_PAD_CEILING as u64;
        assert!(fat_tail.validate_layout().is_err());

        // A short chunk anywhere but the end shifts every later boundary.
        let mut short_head = legal.clone();
        short_head.chunks[0].size = 5;
        assert!(short_head.validate_layout().is_err());

        // A manifest with no chunks at all describes nothing.
        let mut none = legal;
        none.chunks.clear();
        assert!(none.validate_layout().is_err());
    }

    #[test]
    fn an_empty_file_is_exactly_one_empty_chunk() {
        let empty = manifest_over(&[]);
        assert_eq!(empty.chunks.len(), 1);
        assert_eq!(empty.chunks[0].size, 0);
        empty.validate_layout().unwrap();
        assert!(FileManifest::decode(&empty.encode()).is_ok());
    }

    #[test]
    fn a_chunk_that_decrypts_to_more_than_it_declared_is_refused() {
        // `size` is what the layout check is made of, so a ref that lies about it would let a
        // legal-looking manifest carry more data than it accounts for. The address check pins
        // *which* bytes these are; this pins how many the ref said there would be.
        let mut r = rng(11);
        let wrap = [6u8; 32];
        let plaintext = whole_of(4096);
        let (mut file_ref, stored) =
            seal_file(&plaintext, "application/octet-stream", &wrap, &mut r).unwrap();
        // Honest ref: opens.
        assert_eq!(open_file(&stored, &file_ref, &wrap).unwrap(), plaintext);
        // Same bytes, understated size: refused.
        file_ref.size = 1;
        assert!(matches!(
            open_file(&stored, &file_ref, &wrap),
            Err(StorageError::Malformed)
        ));
    }

    #[test]
    fn a_legacy_entry_is_bounded_by_one_blob_response() {
        // The legacy shape is the one entry allowed a chunk larger than the chunk size, because
        // it predates chunking. It is still one ref and still bounded, so it cannot amplify.
        let mut r = rng(5);
        let wrap = [4u8; 32];
        let (mut file_ref, _stored) = seal_file(b"old file", "text/plain", &wrap, &mut r).unwrap();
        file_ref.size = LEGACY_MAX_SINGLE_BLOB + 1;
        assert!(FileManifest::decode_or_legacy(&file_ref.encode()).is_err());
        file_ref.size = LEGACY_MAX_SINGLE_BLOB;
        assert!(FileManifest::decode_or_legacy(&file_ref.encode()).is_ok());
    }

    #[test]
    fn legacy_file_ref_reads_as_a_one_chunk_manifest() {
        let mut r = rng(3);
        let wrap = [4u8; 32];
        let (file_ref, _stored) =
            seal_file(b"old single-blob file", "text/plain", &wrap, &mut r).unwrap();
        let legacy = file_ref.encode(); // no manifest tag
        assert_ne!(legacy[0], MANIFEST_TAG);
        // A plain manifest decode rejects it...
        assert!(FileManifest::decode(&legacy).is_err());
        // ...but decode_or_legacy presents it as a 1-chunk manifest with the same identity.
        let m = FileManifest::decode_or_legacy(&legacy).unwrap();
        assert_eq!(m.chunks.len(), 1);
        assert_eq!(m.plaintext_cid, file_ref.plaintext_cid);
        assert_eq!(m.total_size, file_ref.size);
    }

    #[test]
    fn wrong_wrap_key_fails() {
        let mut r = rng(1);
        let (file_ref, stored) =
            seal_file(b"secret", "application/octet-stream", &[5u8; 32], &mut r).unwrap();
        assert!(open_file(&stored, &file_ref, &[6u8; 32]).is_err());
    }

    #[test]
    fn tampered_ciphertext_is_detected() {
        let mut r = rng(1);
        let (file_ref, mut stored) = seal_file(b"secret", "x", &[5u8; 32], &mut r).unwrap();
        stored[30] ^= 0xFF;
        assert!(matches!(
            open_file(&stored, &file_ref, &[5u8; 32]),
            Err(StorageError::CidMismatch)
        ));
    }

    #[test]
    fn each_file_has_a_unique_wrap_nonce_and_content_key() {
        let mut r = rng(1);
        let wrap = [5u8; 32];
        let (ref1, s1) = seal_file(b"same body", "x", &wrap, &mut r).unwrap();
        let (ref2, s2) = seal_file(b"same body", "x", &wrap, &mut r).unwrap();
        // Same plaintext, same wrap key -> the wrap nonces MUST differ (no reuse).
        assert_ne!(ref1.wrapped_key.nonce, ref2.wrapped_key.nonce);
        // ...and independent content keys -> different stored ciphertext.
        assert_ne!(s1, s2);
        // Plaintext address is still stable across both.
        assert_eq!(ref1.plaintext_cid, ref2.plaintext_cid);
    }

    // --- size quantization (P10) ---------------------------------------------------------

    /// The sealed blob a peer fetches, given a plaintext of `n` bytes.
    fn stored_len(n: usize) -> usize {
        let mut r = rng(11);
        let (_, stored) = seal_file(
            &vec![0u8; n],
            "application/octet-stream",
            &[1u8; 32],
            &mut r,
        )
        .unwrap();
        stored.len()
    }

    #[test]
    fn a_sub_chunk_file_is_stored_at_its_bucket_not_its_size() {
        // The leak this closes: a file smaller than one chunk has exactly one blob, so its blob
        // size WAS its file size. Now the blob size is the ladder value plus a fixed 44 bytes
        // (24-byte nonce + 4-byte pad footer + 16-byte Poly1305 tag).
        const OVERHEAD: usize = 24 + 4 + 16;
        assert_eq!(stored_len(0), 4 * 1024 + OVERHEAD);
        assert_eq!(stored_len(1), 4 * 1024 + OVERHEAD);
        assert_eq!(stored_len(4 * 1024), 4 * 1024 + OVERHEAD);
        assert_eq!(stored_len(4 * 1024 + 1), 8 * 1024 + OVERHEAD);
        assert_eq!(stored_len(200_000), 256 * 1024 + OVERHEAD);
    }

    #[test]
    fn two_different_files_in_one_bucket_are_the_same_size_on_the_wire() {
        // The property padding has to have, and the one a round-trip test would not catch.
        assert_eq!(stored_len(5_000), stored_len(8_000));
        assert_ne!(stored_len(5_000), stored_len(9_000));
    }

    #[test]
    fn a_full_chunk_is_not_inflated() {
        // A full chunk is already uniform with every other full chunk, so padding it would cost
        // 100% for nothing. The ladder ceiling is exactly the chunk size, so it is a fixed point
        // and pays only the 4-byte footer.
        let full = crate::pad::CHUNK_PAD_CEILING;
        assert_eq!(stored_len(full), full + 24 + 4 + 16);
        // ...and a short tail chunk pads UP to it, so it stops being an exact-size fingerprint.
        assert_eq!(stored_len(full - 1), stored_len(full));
    }

    #[test]
    fn a_padded_file_round_trips_to_exactly_the_original_bytes() {
        let mut r = rng(21);
        let wrap = [2u8; 32];
        for n in [0usize, 1, 4_095, 4_096, 4_097, 100_000] {
            let body: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            let (file_ref, stored) =
                seal_file(&body, "application/octet-stream", &wrap, &mut r).unwrap();
            // The identity and the size still describe the TRUE plaintext, so the whole-file
            // content address, the index's dedup and the UI's byte count are unaffected.
            assert_eq!(file_ref.plaintext_cid, Cid::of(&body));
            assert_eq!(file_ref.size, n as u64);
            assert_eq!(open_file(&stored, &file_ref, &wrap).unwrap(), body);
        }
    }

    #[test]
    fn a_blob_sealed_before_padding_existed_still_opens() {
        // Blobs are at rest on disk from before this change. `open_file` peels the frame only
        // when peeling yields the plaintext the ref names, and `plaintext_cid` is the arbiter.
        let mut r = rng(31);
        let wrap = [3u8; 32];
        let body = b"a pre-padding file body".to_vec();
        let mut content_key = [0u8; 32];
        r.fill_bytes(&mut content_key);
        let content = seal(&content_key, &body, &mut r).unwrap();
        let stored = encode_blob(&content);
        let legacy = FileRef {
            plaintext_cid: Cid::of(&body),
            ciphertext_cid: Cid::of(&stored),
            wrapped_key: seal(&wrap, &content_key, &mut r).unwrap(),
            size: body.len() as u64,
            mime: "text/plain".into(),
        };
        assert_eq!(open_file(&stored, &legacy, &wrap).unwrap(), body);
    }

    #[test]
    fn a_hostile_pad_inside_the_aead_fails_closed() {
        // The AEAD only proves the sender held the key. A member abusing that to seal a
        // non-canonical frame must get an error, never a truncated payload and never a panic.
        let mut r = rng(41);
        let wrap = [4u8; 32];
        let body = b"the real body".to_vec();
        let mut content_key = [0u8; 32];
        r.fill_bytes(&mut content_key);

        // A frame whose declared length runs past the frame.
        let mut hostile = vec![0u8; 4 * 1024 + 4];
        hostile[..body.len()].copy_from_slice(&body);
        hostile[4 * 1024..].copy_from_slice(&u32::MAX.to_be_bytes());
        for frame in [
            hostile.clone(),
            {
                // A frame padded to a bucket it does not belong in (the covert channel).
                let mut over = vec![0u8; 64 * 1024 + 4];
                over[..body.len()].copy_from_slice(&body);
                let n = body.len() as u32;
                over[64 * 1024..].copy_from_slice(&n.to_be_bytes());
                over
            },
            {
                // A frame with bits hidden in the fill.
                let mut noisy = crate::pad::pad(&body, 4 * 1024, 8 * 1024 * 1024).unwrap();
                noisy[3_000] = 0xAA;
                noisy
            },
        ] {
            let content = seal(&content_key, &frame, &mut r).unwrap();
            let stored = encode_blob(&content);
            let file_ref = FileRef {
                plaintext_cid: Cid::of(&body),
                ciphertext_cid: Cid::of(&stored),
                wrapped_key: seal(&wrap, &content_key, &mut r).unwrap(),
                size: body.len() as u64,
                mime: "text/plain".into(),
            };
            assert!(
                matches!(
                    open_file(&stored, &file_ref, &wrap),
                    Err(StorageError::CidMismatch)
                ),
                "a hostile frame must fail closed"
            );
        }
    }

    #[test]
    fn file_ref_encode_decode_roundtrips() {
        let mut r = rng(2);
        let (file_ref, _) = seal_file(b"body", "image/png", &[1u8; 32], &mut r).unwrap();
        let decoded = FileRef::decode(&file_ref.encode()).unwrap();
        assert_eq!(decoded.plaintext_cid, file_ref.plaintext_cid);
        assert_eq!(decoded.ciphertext_cid, file_ref.ciphertext_cid);
        assert_eq!(decoded.wrapped_key.nonce, file_ref.wrapped_key.nonce);
        assert_eq!(
            decoded.wrapped_key.ciphertext,
            file_ref.wrapped_key.ciphertext
        );
        assert_eq!(decoded.size, file_ref.size);
        assert_eq!(decoded.mime, file_ref.mime);
    }
}
