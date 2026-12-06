//! Original file-index schema shared by the legacy replica and the V2 workspace.
use automerge::{
    transaction::Transactable, AutoCommit, AutomergeError, ObjId, ObjType, ReadDoc, ScalarValue,
    Value, ROOT,
};
use catcoms_crypto::verify_with_public_bytes;
use catcoms_storage::{filecrypto::file_entry_attestation_payload, Cid, FileManifest};

pub const FILES: &str = "files";

pub const F_NAME: &str = "name";
pub const F_AUTHOR: &str = "author";
// 10c: a virtual folder path for organisation (e.g. "", "docs", "embed/<fp>", "wiki/<page>",
// "emoji"). The blob itself is still content-addressed; the path is mutable index metadata.
pub const F_PATH: &str = "path";
// 9h: the encoded FileRef (ciphertext CID + wrapped per-file key + plaintext CID + size +
// mime). The file's bytes are stored/shared as ciphertext keyed by the ciphertext CID; only
// members with the group file-wrap key can open it. Size/mime/cid are read back from here.
pub const F_REF: &str = "ref";
// Optional v2 origin attestation. Older listings remain readable but are not eligible for
// specific-uploader automatic media trust, because their author label was only CRDT metadata.
pub const F_SIGNER_KEY: &str = "signer_key";
pub const F_SIGNATURE: &str = "signature";
// Circulation expiry for THIS listing (see [`FileExpiry`]): absent = never recorded (a listing
// written before expiry existed), an explicit `null` = keep forever, an integer = the absolute
// ms-epoch deadline. Additive: a reader that predates the field ignores it, and a listing
// written by such a peer simply decodes as "not recorded".
pub const F_EXPIRES: &str = "exp";

pub const MAX_FILE_NAME_BYTES: usize = 255;
pub const MAX_FILE_AUTHOR_BYTES: usize = 128;
pub const MAX_FILE_PATH_BYTES: usize = 2048;
pub const MAX_FILE_MIME_BYTES: usize = 255;
pub const MAX_FILE_REF_BYTES: usize = 64 * 1024;

/// Maximum number of file-index rows this implementation publishes or materializes. A current
/// malicious member can still append CRDT rows, but rows beyond this deterministic boundary do
/// not trigger unbounded manifest parsing or Ed25519 verification on every file-list refresh.
pub const MAX_FILE_ENTRIES: usize = 256;
/// Per-listing circulation metadata. An absent legacy deadline is distinct from explicitly keeping a file forever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileExpiry {
    /// No deadline was ever recorded; a listing written before this field existed, or by a peer
    /// that predates it. Distinct from [`FileExpiry::Never`]: we do not know what was intended,
    /// so the UI says "not recorded (older share)" rather than promising anything.
    Unrecorded,
    /// Explicitly "never expires" (the Properties button, formerly "Keep forever"): never drops
    /// out of circulation. Not a cache pin; see the type docs.
    Never,
    /// Drops out of circulation at this absolute ms-epoch instant.
    At(u64),
}

impl FileExpiry {
    /// The deadline in ms epoch, if one is recorded. Both [`FileExpiry::Unrecorded`] and
    /// [`FileExpiry::Never`] answer `None`; use the variant itself to tell them apart.
    pub fn deadline_ms(self) -> Option<u64> {
        match self {
            FileExpiry::At(ms) => Some(ms),
            _ => None,
        }
    }
    /// Whether a deadline (or an explicit keep-forever) was ever recorded for this listing.
    pub fn is_recorded(self) -> bool {
        !matches!(self, FileExpiry::Unrecorded)
    }
}

/// Concurrent first uploads can create distinct List objects at ROOT/FILES. Preserve every such
/// list rather than treating Automerge's winning object as the whole index. Object-id ordering is
/// stable across replicas and survives save/load; it also defines the shared bounded row prefix.
///
/// Automerge 0.10 internally materializes all conflicting property values in both get/get_all.
/// This limits application-level list/row work, not the dependency's inherited history allocation.
pub fn file_index_lists(doc: &AutoCommit) -> Result<Vec<ObjId>, AutomergeError> {
    let values = doc.get_all(ROOT, FILES)?;
    if values.len() > MAX_FILE_ENTRIES {
        return Err(AutomergeError::Fail);
    }
    let mut lists: Vec<_> = values
        .into_iter()
        .filter_map(|(value, object)| {
            matches!(value, Value::Object(ObjType::List)).then_some(object)
        })
        .collect();
    lists.sort_by_key(ToString::to_string);
    Ok(lists)
}

/// Identity of one listing across merges and restarts. Display uses the operation counter
/// and full actor ID, omitting the replica-local actor index hint in the binary encoding.
pub fn file_listing_id(row: &ObjId) -> [u8; 32] {
    blake3::derive_key(
        "mewtual/workspace/files/listing/v1",
        row.to_string().as_bytes(),
    )
}

/// Snapshot locations before decoding or mutation. Malformed rows still consume the ONE shared
/// 256-row budget. Deletion walks this snapshot backwards, never newly revealed tail rows.
pub fn file_index_positions(
    doc: &AutoCommit,
) -> Result<Vec<(ObjId, usize, Option<ObjId>)>, AutomergeError> {
    let mut positions = Vec::new();
    for list in file_index_lists(doc)? {
        let limit = doc.length(&list).min(MAX_FILE_ENTRIES - positions.len());
        for index in 0..limit {
            let row = match doc.get(&list, index)? {
                Some((Value::Object(ObjType::Map), row)) => Some(row),
                _ => None,
            };
            positions.push((list.clone(), index, row));
        }
        if positions.len() == MAX_FILE_ENTRIES {
            break;
        }
    }
    Ok(positions)
}

/// Append a file entry (name + author + folder path + encoded `FileRef` + circulation expiry)
/// to the index doc.
pub fn write_file_entry(
    doc: &mut AutoCommit,
    name: &str,
    author: &str,
    path: &str,
    file_ref: &[u8],
    expires: FileExpiry,
    attestation: Option<(&[u8], &[u8])>,
) -> Result<(), AutomergeError> {
    let list = match file_index_lists(doc)?.pop() {
        Some(id) => id,
        None => doc.put_object(ROOT, FILES, ObjType::List)?,
    };
    let index = doc.length(&list);
    let entry = doc.insert_object(&list, index, ObjType::Map)?;
    doc.put(&entry, F_NAME, name)?;
    doc.put(&entry, F_AUTHOR, author)?;
    doc.put(&entry, F_PATH, path)?;
    doc.put(&entry, F_REF, ScalarValue::Bytes(file_ref.to_vec()))?;
    if let Some((public_key, signature)) = attestation {
        doc.put(
            &entry,
            F_SIGNER_KEY,
            ScalarValue::Bytes(public_key.to_vec()),
        )?;
        doc.put(&entry, F_SIGNATURE, ScalarValue::Bytes(signature.to_vec()))?;
    }
    put_expiry(doc, &entry, expires)?;
    Ok(())
}

/// Write a listing's circulation expiry. [`FileExpiry::Unrecorded`] leaves the key **absent**;
/// that is exactly what a legacy entry looks like, so it is the one state we never fabricate on
/// an entry that already has a deadline (`set_file_expiry` can only ask for the other two).
pub fn put_expiry(
    doc: &mut AutoCommit,
    entry: &ObjId,
    expires: FileExpiry,
) -> Result<(), AutomergeError> {
    match expires {
        FileExpiry::Unrecorded => {}
        // An explicit null is distinguishable from an absent key on read, which is what keeps
        // "keep forever" and "never recorded" apart across a merge.
        FileExpiry::Never => doc.put(entry, F_EXPIRES, ScalarValue::Null)?,
        FileExpiry::At(ms) => doc.put(entry, F_EXPIRES, ScalarValue::Uint(ms))?,
    }
    Ok(())
}

/// Read a listing's circulation expiry. Absent (or any unexpected scalar type) decodes as
/// [`FileExpiry::Unrecorded`], so a legacy entry; and any entry a future peer writes oddly;
/// round-trips without claiming a deadline it never had.
pub fn expiry_field(doc: &AutoCommit, obj: &ObjId) -> FileExpiry {
    match doc.get(obj, F_EXPIRES) {
        Ok(Some((Value::Scalar(s), _))) => match s.as_ref() {
            ScalarValue::Null => FileExpiry::Never,
            ScalarValue::Uint(u) => FileExpiry::At(*u),
            ScalarValue::Int(i) if *i >= 0 => FileExpiry::At(*i as u64),
            _ => FileExpiry::Unrecorded,
        },
        _ => FileExpiry::Unrecorded,
    }
}

/// Read a string without cloning a hostile oversized scalar out of the Automerge document.
/// Absent/wrong-type fields retain the legacy empty-string behavior; oversized fields reject the
/// row because they would make repeated materialization unbounded.
pub fn bounded_file_string(doc: &AutoCommit, obj: &ObjId, key: &str, max: usize) -> Option<String> {
    match doc.get(obj, key) {
        Ok(Some((Value::Scalar(value), _))) => match value.as_ref() {
            ScalarValue::Str(text) if text.len() <= max => Some(text.to_string()),
            ScalarValue::Str(_) => None,
            _ => Some(String::new()),
        },
        _ => Some(String::new()),
    }
}

/// Read bytes only after checking their borrowed length, avoiding an attacker-sized clone.
pub fn bounded_file_bytes(doc: &AutoCommit, obj: &ObjId, key: &str, max: usize) -> Option<Vec<u8>> {
    match doc.get(obj, key) {
        Ok(Some((Value::Scalar(value), _))) => match value.as_ref() {
            ScalarValue::Bytes(bytes) if bytes.len() <= max => Some(bytes.clone()),
            ScalarValue::Bytes(_) => None,
            _ => Some(Vec::new()),
        },
        _ => Some(Vec::new()),
    }
}

/// Locate only a listing with an intact attestation from this exact full signer.
pub fn owned_slot(
    doc: &AutoCommit,
    group: &[u8],
    key: &[u8],
    author: &str,
    name: &str,
    folder: &str,
    cid: &Cid,
) -> Option<ObjId> {
    for (_, _, row) in file_index_positions(doc).ok()? {
        let Some(row) = row else {
            continue;
        };
        if bounded_file_string(doc, &row, F_NAME, MAX_FILE_NAME_BYTES).as_deref() != Some(name)
            || bounded_file_string(doc, &row, F_PATH, MAX_FILE_PATH_BYTES).as_deref()
                != Some(folder)
            || bounded_file_string(doc, &row, F_AUTHOR, MAX_FILE_AUTHOR_BYTES).as_deref()
                != Some(author)
            || bounded_file_bytes(doc, &row, F_SIGNER_KEY, 32).as_deref() != Some(key)
        {
            continue;
        }
        let Some(reference) = bounded_file_bytes(doc, &row, F_REF, MAX_FILE_REF_BYTES) else {
            continue;
        };
        if !FileManifest::decode_or_legacy(&reference)
            .is_ok_and(|manifest| manifest.plaintext_cid == *cid)
        {
            continue;
        }
        let Some(signature) = bounded_file_bytes(doc, &row, F_SIGNATURE, 64) else {
            continue;
        };
        if signature
            .as_slice()
            .try_into()
            .is_ok_and(|signature: &[u8; 64]| {
                verify_with_public_bytes(
                    key,
                    &file_entry_attestation_payload(group, name, author, folder, &reference),
                    signature,
                )
            })
        {
            return Some(row);
        }
    }
    None
}

/// Stable identity of the exact original encrypted manifest selected by a file menu.
pub fn file_manifest_version(file_ref: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mewtual-file-media-manifest/v1");
    hasher.update(&(file_ref.len() as u64).to_be_bytes());
    hasher.update(file_ref);
    *hasher.finalize().as_bytes()
}
