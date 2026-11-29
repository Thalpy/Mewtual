//! Capability for a second native joined incarnation using the original pin.
//! An exact catalog insertion sets the old-reader fence before any A2 key
//! work. These codecs do not settle a mount or authorize a rejoin.
use super::{
    archive_current_namespace_codec::CurrentLayoutData, catalog_declaration,
    pending_join_codec as catalog, refused,
};
use crate::AppError;
use catcoms_wire::{Decoder, Encoder};
use zeroize::Zeroizing;

mod replay;
#[cfg(any(test, feature = "native-chat-test-hooks"))]
pub(in crate::store) use replay::seal_test_linked_review_catalog;
pub(in crate::store) use replay::{InstalledCatalogBindingData, inspect_installed_catalog_binding};
pub(in crate::store::critical_namespaces) use replay::{
    LINKED_REVIEW_VERSION, ReviewPredecessorData, prepare_linked_review_catalog,
    require_linked_review_pair,
};

pub(super) const ID: u32 = 9;
pub(super) const VERSION: u32 = 1;
const TAG: &[u8] = b"catcoms/private-chat-v2-same-vault-rejoin/v1\0";
pub(super) const RANGES_VERSION: u32 = 2;
const RANGES_TAG: &[u8] = b"catcoms/private-chat-v2-same-vault-range-rejoin/v2\0";

fn fields(
    layout: CurrentLayoutData,
    (current, pin, registry, history): (&[u8], &[u8], &[u8], &[u8]),
) -> [[u8; 32]; 6] {
    [
        layout.vault,
        layout.root,
        blake3::derive_key("catcoms/rejoin-namespace/current/v1", current),
        blake3::derive_key("catcoms/rejoin-namespace/pin/v1", pin),
        blake3::derive_key("catcoms/rejoin-namespace/registry/v1", registry),
        blake3::derive_key("catcoms/rejoin-namespace/history/v1", history),
    ]
}

fn expected(prior: &catalog::Parsed<'_>) -> Result<[[u8; 32]; 6], AppError> {
    Ok(fields(
        prior.current_layout.ok_or_else(refused)?,
        (
            prior.current_payload.ok_or_else(refused)?,
            prior.joined_pin_payload.ok_or_else(refused)?,
            prior.native_registry_payload.ok_or_else(refused)?,
            prior.shared_history_payload.ok_or_else(refused)?,
        ),
    ))
}

fn encode(fields: [[u8; 32]; 6]) -> Result<Zeroizing<Vec<u8>>, AppError> {
    encode_descriptor(TAG, VERSION, &fields)
}

fn encode_descriptor(
    tag: &[u8],
    version: u32,
    fields: &[[u8; 32]],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let mut encoder = Encoder::with_capacity(4 + tag.len() + 2 + fields.len() * 36);
    let invalid = |_| refused();
    encoder.put_bytes(tag).map_err(invalid)?;
    encoder.put_u16(version as u16);
    for field in fields {
        encoder.put_bytes(field).map_err(invalid)?;
    }
    Ok(Zeroizing::new(encoder.finish()))
}

pub(super) fn verify_selected_descriptor(
    raw: &[u8],
    layout: CurrentLayoutData,
    leaves: (&[u8], &[u8], &[u8], &[u8]),
) -> Result<(), AppError> {
    require_exact(raw, fields(layout, leaves))
}

fn require_exact(raw: &[u8], fields: [[u8; 32]; 6]) -> Result<(), AppError> {
    require_descriptor(raw, TAG, VERSION, &fields)
}

fn require_descriptor(
    raw: &[u8],
    tag: &[u8],
    version: u32,
    fields: &[[u8; 32]],
) -> Result<(), AppError> {
    if raw.len() != 4 + tag.len() + 2 + fields.len() * 36 {
        return Err(refused());
    }
    let mut decoder = Decoder::new(raw);
    let invalid = |_| refused();
    if decoder.get_bytes().map_err(invalid)? != tag
        || decoder.get_u16().map_err(invalid)? != version as u16
    {
        return Err(refused());
    }
    for field in fields {
        if decoder.get_bytes().map_err(invalid)? != field {
            return Err(refused());
        }
    }
    decoder.finish().map_err(invalid)
}

fn expected_ranges(prior: &catalog::Parsed<'_>) -> Result<[[u8; 32]; 7], AppError> {
    let [vault, root, current, pin, registry, history] = expected(prior)?;
    let indexed = prior.indexed_history_payload.ok_or_else(refused)?;
    Ok([
        vault,
        root,
        current,
        pin,
        registry,
        history,
        blake3::derive_key("catcoms/rejoin-namespace/indexed-ranges/v2", indexed),
    ])
}

pub(super) fn verify_selected_ranges_descriptor(
    parsed: &catalog::Parsed<'_>,
) -> Result<(), AppError> {
    ranges_parent_frame(parsed).map(|_| ())
}

fn ranges_parent_frame(parsed: &catalog::Parsed<'_>) -> Result<[u8; 32], AppError> {
    let raw = parsed.rejoin_payload.ok_or_else(refused)?;
    // The last field binds the exact encrypted A1 Current frame. A selected
    // A2 catalog no longer carries that frame at Current, so only the
    // authorized Stage verifier can compare it to the original.
    let expected = expected_ranges(parsed)?;
    let prefix_len = 4 + RANGES_TAG.len() + 2 + expected.len() * 36;
    let (descriptor, parent) = raw.split_at_checked(prefix_len).ok_or_else(refused)?;
    require_descriptor(descriptor, RANGES_TAG, RANGES_VERSION, &expected)?;
    let mut decoder = Decoder::new(parent);
    let invalid = |_| refused();
    let digest = decoder.get_bytes().map_err(invalid)?;
    decoder.finish().map_err(invalid)?;
    digest.try_into().map_err(|_| refused())
}

/// Prepare the range successor's data only. The caller must still own and
/// reprove the physical predecessor, its A1 removal, and the archive Head.
#[cfg(test)]
fn prepare_ranges_declaration(
    original: &[u8],
    domain: &[u8; 32],
    parent_frame: [u8; 32],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let prior = catalog::parse_ranges_review_family(original, domain, true)?;
    let [vault, root, current, pin, registry, history, indexed] = expected_ranges(&prior)?;
    let descriptor = encode_descriptor(
        RANGES_TAG,
        RANGES_VERSION,
        &[
            vault,
            root,
            current,
            pin,
            registry,
            history,
            indexed,
            parent_frame,
        ],
    )?;
    let next =
        catalog_declaration::insert_entry_data(original, domain, ID, RANGES_VERSION, &descriptor)?;
    verify_ranges_declaration(original, &next, domain, parent_frame)?;
    Ok(next)
}

#[cfg(test)]
fn verify_ranges_declaration(
    original: &[u8],
    candidate: &[u8],
    domain: &[u8; 32],
    parent_frame: [u8; 32],
) -> Result<(), AppError> {
    catalog::parse_ranges_review_family(original, domain, true)?;
    catalog_declaration::validate_insert_pair_data(
        original,
        candidate,
        domain,
        ID,
        RANGES_VERSION,
    )?;
    let selected = catalog::parse_ranges_rejoin_family(candidate, domain)?;
    if ranges_parent_frame(&selected)? != parent_frame {
        return Err(refused());
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::store) fn prepare_framed_ranges_declaration(
    key: &[u8; 32],
    original: &[u8],
    domain: &[u8; 32],
    rng: &mut dyn catcoms_rt::CryptoRngCore,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let plain = open_framed_catalog(key, original)?;
    let next = prepare_ranges_declaration(&plain, domain, *blake3::hash(original).as_bytes())?;
    seal_framed_catalog(key, &next, rng)
}

#[cfg(test)]
pub(in crate::store) fn verify_framed_ranges_declaration(
    key: &[u8; 32],
    original: &[u8],
    candidate: &[u8],
    domain: &[u8; 32],
) -> Result<(), AppError> {
    let old = open_framed_catalog(key, original)?;
    let new = open_framed_catalog(key, candidate)?;
    verify_ranges_declaration(&old, &new, domain, *blake3::hash(original).as_bytes())
}

/// Insert only the new critical capability into the exact fully supported
/// joined-history catalog. Native registry and all historical roles are left
/// byte-for-byte identical through the declaration.
pub(super) fn prepare_declaration(
    original: &[u8],
    domain: &[u8; 32],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let prior = parse_joined_history(original, domain, false)?;
    let descriptor = encode(expected(&prior)?)?;
    let candidate =
        catalog_declaration::insert_entry_data(original, domain, ID, VERSION, &descriptor)?;
    verify_declaration(original, &candidate, domain)?;
    Ok(candidate)
}

/// Prove the single closed insertion against the exact selected parent.
/// The owning physical opener must independently hold both catalog objects
/// and the surviving pinned/current leaves before taking this declaration.
pub(super) fn verify_declaration(
    original: &[u8],
    declaration: &[u8],
    domain: &[u8; 32],
) -> Result<(), AppError> {
    let prior = parse_joined_history(original, domain, false)?;
    catalog_declaration::validate_insert_pair_data(original, declaration, domain, ID, VERSION)?;
    let next = parse_joined_history(declaration, domain, true)?;
    require_exact(next.rejoin_payload.ok_or_else(refused)?, expected(&prior)?)
}

/// Keep the original rejoin grammar closed. A recipient journal may already
/// be selected in an updated vault, so only the physical rejoin owner accepts
/// that additional dialect. The caller still binds the entire sealed frame.
fn parse_joined_history<'a>(
    plain: &'a [u8],
    domain: &[u8; 32],
    rejoin_selected: bool,
) -> Result<catalog::Parsed<'a>, AppError> {
    let parsed = if rejoin_selected {
        catalog::parse_rejoin_native_registry_layout(plain, domain, true)
    } else {
        catalog::parse_shared_history_native_registry_layout(plain, domain, true)
    }
    .or_else(|_| catalog::parse_review_receive_family(plain, domain, true))?;
    if parsed.rejoin_payload.is_some() != rejoin_selected {
        return Err(refused());
    }
    Ok(parsed)
}

/// Seal the one catalog successor. No rejoin output is admissible before
/// its actual named selection and parent directory have been covered.
pub(in crate::store) fn prepare_framed_declaration(
    key: &[u8; 32],
    original: &[u8],
    domain: &[u8; 32],
    rng: &mut dyn catcoms_rt::CryptoRngCore,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let plain = open_framed_catalog(key, original)?;
    let next = prepare_declaration(&plain, domain)?;
    seal_framed_catalog(key, &next, rng)
}

fn seal_framed_catalog(
    key: &[u8; 32],
    catalog: &[u8],
    rng: &mut dyn catcoms_rt::CryptoRngCore,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    Ok(Zeroizing::new(crate::store::frame(&catcoms_crypto::seal(
        key, catalog, rng,
    )?)))
}

/// An authenticated full Stage can finish the same Catalog-only declaration
/// from its original named parent. A partial or unrelated frame grants no
/// authority to settle either name.
pub(in crate::store) fn verify_framed_declaration(
    key: &[u8; 32],
    original: &[u8],
    candidate: &[u8],
    domain: &[u8; 32],
) -> Result<(), AppError> {
    let old = open_framed_catalog(key, original)?;
    let new = open_framed_catalog(key, candidate)?;
    verify_declaration(&old, &new, domain)
}

/// Inspect an authenticated frame for the old-reader fence before an
/// ordinary recovery branch can process any unrelated temporary names.
pub(super) fn has_rejoin_descriptor(
    key: &[u8; 32],
    frame: &[u8],
    domain: &[u8; 32],
) -> Result<bool, AppError> {
    let plain = open_framed_catalog(key, frame)?;
    let envelope = super::catalog_envelope::parse(
        &plain,
        domain,
        super::catalog_envelope::MAX_ENVELOPE_PLAIN,
    )?;
    for index in 0..envelope.count {
        if envelope.entry(index)?.id == ID {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Authenticate the entire selected ID9 dialect and bind further private
/// records to this particular encrypted catalog.
pub(in crate::store) fn selected_frame_digest(
    key: &[u8; 32],
    frame: &[u8],
    domain: &[u8; 32],
) -> Result<[u8; 32], AppError> {
    let plain = open_framed_catalog(key, frame)?;
    parse_joined_history(&plain, domain, true)?;
    Ok(*blake3::hash(frame).as_bytes())
}

/// Authenticate a selected ranges successor and bind its A2 journal to
/// the encrypted birth frame. Callers must separately prove the registered
/// retired row and the held selected catalog. Ordinary ID9 is refused here.
pub(in crate::store) fn selected_ranges_frame_digest(
    key: &[u8; 32],
    frame: &[u8],
    domain: &[u8; 32],
) -> Result<[u8; 32], AppError> {
    let plain = open_framed_catalog(key, frame)?;
    catalog::parse_ranges_rejoin_family(&plain, domain)?;
    Ok(*blake3::hash(frame).as_bytes())
}

fn open_framed_catalog(key: &[u8; 32], frame: &[u8]) -> Result<Zeroizing<Vec<u8>>, AppError> {
    if !(41..=catalog::MAX_CATALOG_FRAMED).contains(&frame.len()) {
        return Err(refused());
    }
    Ok(Zeroizing::new(catcoms_crypto::unseal(
        key,
        &crate::store::unframe(frame)?,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_vault_rejoin_namespace_requires_every_exact_original_descriptor() {
        let layout = CurrentLayoutData {
            vault: [1; 32],
            root: [2; 32],
        };
        let leaves = (
            b"current bytes".as_slice(),
            b"pin bytes".as_slice(),
            b"registry bytes".as_slice(),
            b"history bytes".as_slice(),
        );
        let agreed = fields(layout, leaves);
        let wire = encode(agreed).unwrap();
        require_exact(&wire, agreed).unwrap();
        assert!(require_exact(&wire[..wire.len() - 1], agreed).is_err());
        for index in 0..agreed.len() {
            let mut wrong = agreed;
            wrong[index][0] ^= 1;
            assert!(require_exact(&wire, wrong).is_err());
        }
        let mut extra = wire.to_vec();
        extra.push(0);
        assert!(require_exact(&extra, agreed).is_err());
    }
}
