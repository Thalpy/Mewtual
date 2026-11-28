//! Critical companion to the original received-history entry. Existing
//! moderation and membership descriptors continue to bind the exact ID8
//! bytes they were originally issued under.
use super::{
    archive_current_namespace_codec::CurrentLayoutData, catalog_declaration,
    pending_join_codec as catalog, refused,
};
use crate::AppError;
use zeroize::Zeroizing;

pub(in crate::store) mod bootstrap;

pub(super) const ID: u32 = 13;
pub(super) const VERSION: u32 = 1;
pub(super) const RANGES_VERSION: u32 = 2;

/// Constructor-selected archive grammar. Decoding this label is DATA and
/// cannot install a handler, replace a selected mount or authorize migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::store) enum IndexedArchiveFormat {
    ActionV1,
    RangesV2,
}
impl IndexedArchiveFormat {
    pub(in crate::store) fn version(self) -> u32 {
        match self {
            Self::ActionV1 => VERSION,
            Self::RangesV2 => RANGES_VERSION,
        }
    }
    pub(in crate::store) fn from_version(version: u32) -> Result<Self, AppError> {
        match version {
            VERSION => Ok(Self::ActionV1),
            RANGES_VERSION => Ok(Self::RangesV2),
            _ => Err(refused()),
        }
    }
}

fn descriptor(layout: CurrentLayoutData, original_history: &[u8]) -> [u8; 32] {
    descriptor_for(IndexedArchiveFormat::ActionV1, layout, original_history)
}
fn descriptor_for(
    format: IndexedArchiveFormat,
    layout: CurrentLayoutData,
    original_history: &[u8],
) -> [u8; 32] {
    let mut hash = blake3::Hasher::new_derive_key(match format {
        IndexedArchiveFormat::ActionV1 => {
            "catcoms/private-chat-v2-indexed-shared-history-namespace/v1"
        }
        IndexedArchiveFormat::RangesV2 => {
            "catcoms/private-chat-v2-indexed-shared-history-namespace/v2"
        }
    });
    hash.update(&layout.vault);
    hash.update(&layout.root);
    hash.update(blake3::hash(original_history).as_bytes());
    *hash.finalize().as_bytes()
}

pub(super) fn require_descriptor_for(
    format: IndexedArchiveFormat,
    raw: &[u8],
    layout: CurrentLayoutData,
    original_history: &[u8],
) -> Result<(), AppError> {
    if format == IndexedArchiveFormat::ActionV1 {
        return require_descriptor(raw, layout, original_history);
    }
    if raw != descriptor_for(format, layout, original_history) {
        return Err(refused());
    }
    Ok(())
}

pub(super) fn require_descriptor(
    raw: &[u8],
    layout: CurrentLayoutData,
    original_history: &[u8],
) -> Result<(), AppError> {
    if raw != descriptor(layout, original_history) {
        return Err(refused());
    }
    Ok(())
}

pub(in crate::store) fn marker_data(
    vault_key: &[u8; 32],
    selected: &[u8],
) -> Result<[u8; 32], AppError> {
    marker_data_for(IndexedArchiveFormat::ActionV1, vault_key, selected)
}
pub(in crate::store) fn marker_data_for(
    format: IndexedArchiveFormat,
    vault_key: &[u8; 32],
    selected: &[u8],
) -> Result<[u8; 32], AppError> {
    if selected.len() != 32 {
        return Err(refused());
    }
    let key = Zeroizing::new(blake3::derive_key(
        match format {
            IndexedArchiveFormat::ActionV1 => {
                "catcoms/private-chat-v2-indexed-shared-history-marker-key/v1"
            }
            IndexedArchiveFormat::RangesV2 => {
                "catcoms/private-chat-v2-indexed-shared-history-marker-key/v2"
            }
        },
        vault_key,
    ));
    Ok(*blake3::keyed_hash(&key, selected).as_bytes())
}

pub(super) fn prepare_declaration(
    original: &[u8],
    domain: &[u8; 32],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    prepare_declaration_for(IndexedArchiveFormat::ActionV1, original, domain)
}
pub(super) fn prepare_declaration_for(
    format: IndexedArchiveFormat,
    original: &[u8],
    domain: &[u8; 32],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    // The fresh declaration runs before another namespace depends on the
    // complete encrypted catalog. A previously started rejoin keeps it.
    let parent = catalog::parse_shared_history_native_registry_layout(original, domain, true)?;
    let value = descriptor_for(
        format,
        parent.current_layout.ok_or_else(refused)?,
        parent.shared_history_payload.ok_or_else(refused)?,
    );
    let candidate =
        catalog_declaration::insert_entry_data(original, domain, ID, format.version(), &value)?;
    verify_declaration_for(format, original, &candidate, domain)?;
    Ok(candidate)
}

pub(super) fn verify_declaration(
    original: &[u8],
    candidate: &[u8],
    domain: &[u8; 32],
) -> Result<(), AppError> {
    verify_declaration_for(IndexedArchiveFormat::ActionV1, original, candidate, domain)
}
pub(super) fn verify_declaration_for(
    format: IndexedArchiveFormat,
    original: &[u8],
    candidate: &[u8],
    domain: &[u8; 32],
) -> Result<(), AppError> {
    catalog::parse_shared_history_native_registry_layout(original, domain, true)?;
    catalog_declaration::validate_insert_pair_data(
        original,
        candidate,
        domain,
        ID,
        format.version(),
    )?;
    catalog::parse_indexed_shared_history_format(candidate, domain, true, format)?;
    Ok(())
}
