//! A linked ID12 descriptor understood only by the explicit linked A2 reader
//! and installed replay. General admission and ordinary ID9 writers refuse it.
use super::*;

pub(in crate::store::critical_namespaces) const LINKED_REVIEW_VERSION: u32 = 2;
const LINKED_REVIEW_TAG: &[u8] = b"catcoms/chat-v2/review-receiver-rejoin-parent/v1\0";
const LINKED_REVIEW_BYTES: usize = 4 + LINKED_REVIEW_TAG.len() + 36 + 8 + 36;

pub(in crate::store) enum InstalledCatalogBindingData {
    Direct,
    ReviewSuccessor(ReviewPredecessorData),
}

/// Descriptor data only. Reopen the exact original ciphertext and check its
/// single typed insertion before deriving the historical rejoin digest.
#[derive(PartialEq, Eq)]
pub(in crate::store) struct ReviewPredecessorData {
    generation: u64,
    framed: [u8; 32],
    descriptor: [u8; 32],
}

impl ReviewPredecessorData {
    pub(in crate::store::critical_namespaces) fn decode(raw: &[u8]) -> Result<Self, AppError> {
        if raw.len() != LINKED_REVIEW_BYTES {
            return Err(refused());
        }
        let mut input = Decoder::new(raw);
        let bad = |_| refused();
        if input.get_bytes().map_err(bad)? != LINKED_REVIEW_TAG {
            return Err(refused());
        }
        let descriptor = input
            .get_bytes()
            .map_err(bad)?
            .try_into()
            .map_err(|_| refused())?;
        let generation = input.get_u64().map_err(bad)?;
        let framed = input
            .get_bytes()
            .map_err(bad)?
            .try_into()
            .map_err(|_| refused())?;
        input.finish().map_err(bad)?;
        Ok(Self {
            generation,
            framed,
            descriptor,
        })
    }

    pub(in crate::store::critical_namespaces) fn require_descriptor(
        &self,
        generation: u64,
        layout: CurrentLayoutData,
        leaves: (&[u8], &[u8], &[u8]),
    ) -> Result<(), AppError> {
        if generation.checked_sub(1) != Some(self.generation) {
            return Err(refused());
        }
        super::super::review_receive_namespace::require_descriptor(&self.descriptor, layout, leaves)
    }

    /// Reopen the exact installed predecessor. The caller retains its actual
    /// file and Current independently throughout the covered replay.
    pub(in crate::store) fn verify_installed_parent(
        &self,
        key: &[u8; 32],
        older_frame: &[u8],
        selected_frame: &[u8],
        domain: &[u8; 32],
    ) -> Result<[u8; 32], AppError> {
        if !(41..=catalog::MAX_CATALOG_FRAMED).contains(&older_frame.len())
            || blake3::hash(older_frame).as_bytes() != &self.framed
        {
            return Err(refused());
        }
        let older = open_framed_catalog(key, older_frame)?;
        let selected = open_framed_catalog(key, selected_frame)?;
        let original = parse_joined_history(&older, domain, true)?;
        let (generation, link) = inspect_link(&selected, domain)?;
        if link.as_ref() != Some(self) || generation.checked_sub(1) != Some(self.generation) {
            return Err(refused());
        }
        catalog_declaration::validate_insert_pair_data(
            &older,
            &selected,
            domain,
            super::super::review_receive_namespace::ID,
            LINKED_REVIEW_VERSION,
        )?;
        super::super::review_receive_namespace::require_descriptor(
            &self.descriptor,
            original.current_layout.ok_or_else(refused)?,
            (
                original.joined_pin_payload.ok_or_else(refused)?,
                original.native_registry_payload.ok_or_else(refused)?,
                original.shared_history_payload.ok_or_else(refused)?,
            ),
        )?;
        Ok(self.framed)
    }
}

pub(in crate::store) fn inspect_installed_catalog_binding(
    key: &[u8; 32],
    frame: &[u8],
    domain: &[u8; 32],
) -> Result<InstalledCatalogBindingData, AppError> {
    let plain = open_framed_catalog(key, frame)?;
    let (generation, link) = inspect_link(&plain, domain)?;
    match link {
        Some(parent) if generation.checked_sub(1) == Some(parent.generation) => {
            Ok(InstalledCatalogBindingData::ReviewSuccessor(parent))
        }
        Some(_) => Err(refused()),
        None => {
            parse_joined_history(&plain, domain, true)?;
            Ok(InstalledCatalogBindingData::Direct)
        }
    }
}

/// Build only a fixture image. The production migration writer must cover
/// and recover the original exact file transaction before selecting this.
#[cfg(any(test, feature = "native-chat-test-hooks"))]
pub(in crate::store) fn seal_test_linked_review_catalog(
    key: &[u8; 32],
    original: &[u8],
    domain: &[u8; 32],
    rng: &mut impl catcoms_rt::CryptoRngCore,
) -> Result<(Zeroizing<Vec<u8>>, [u8; 32]), AppError> {
    let (frame, (_, marker)) = prepare_linked_review_catalog(key, original, domain, rng)?;
    Ok((frame, marker))
}

// Sealed successor catalog, then its layout and declaration marker.
type PreparedLinkedReviewCatalog = (Zeroizing<Vec<u8>>, (CurrentLayoutData, [u8; 32]));

pub(in crate::store::critical_namespaces) fn prepare_linked_review_catalog(
    key: &[u8; 32],
    original: &[u8],
    domain: &[u8; 32],
    rng: &mut impl catcoms_rt::CryptoRngCore,
) -> Result<PreparedLinkedReviewCatalog, AppError> {
    use super::super::review_receive_namespace as review;
    let plain = open_framed_catalog(key, original)?;
    let prior = catalog::parse_rejoin_native_registry_layout(&plain, domain, true)?;
    if prior.join_version.is_some() {
        return Err(refused());
    }
    let descriptor = review::descriptor(
        prior.current_layout.ok_or_else(refused)?,
        prior.joined_pin_payload.ok_or_else(refused)?,
        prior.native_registry_payload.ok_or_else(refused)?,
        prior.shared_history_payload.ok_or_else(refused)?,
    );
    let mut encoded = Encoder::with_capacity(LINKED_REVIEW_BYTES);
    let bad = |_| refused();
    encoded.put_bytes(LINKED_REVIEW_TAG).map_err(bad)?;
    encoded.put_bytes(&descriptor).map_err(bad)?;
    encoded.put_u64(prior.generation);
    encoded
        .put_bytes(blake3::hash(original).as_bytes())
        .map_err(bad)?;
    let descriptor = encoded.finish();
    let selected = catalog_declaration::insert_entry_data(
        &plain,
        domain,
        review::ID,
        LINKED_REVIEW_VERSION,
        &descriptor,
    )?;
    let frame = Zeroizing::new(crate::store::frame(&catcoms_crypto::seal(
        key, &selected, rng,
    )?));
    let checked = require_linked_review_pair(key, [original, &frame], domain)?;
    Ok((frame, checked))
}

/// Prove a single insertion and its exact encrypted A2 birth catalog before
/// trusting the selected layout or recovering its initial journal.
pub(in crate::store::critical_namespaces) fn require_linked_review_pair(
    key: &[u8; 32],
    [original, selected]: [&[u8]; 2],
    domain: &[u8; 32],
) -> Result<(CurrentLayoutData, [u8; 32]), AppError> {
    use super::super::review_receive_namespace as review;
    let plain = open_framed_catalog(key, selected)?;
    let parsed = catalog::parse_linked_review_receive_family(&plain, domain)?;
    let raw_link = parsed.review_receive_payload.ok_or_else(refused)?;
    ReviewPredecessorData::decode(raw_link)?
        .verify_installed_parent(key, original, selected, domain)?;
    Ok((
        parsed.current_layout.ok_or_else(refused)?,
        review::marker_data(key, raw_link)?,
    ))
}

fn inspect_link(
    plain: &[u8],
    domain: &[u8; 32],
) -> Result<(u64, Option<ReviewPredecessorData>), AppError> {
    use super::super::catalog_envelope::{parse, MAX_ENVELOPE_PLAIN};
    let envelope = parse(plain, domain, MAX_ENVELOPE_PLAIN)?;
    for n in 0..envelope.count {
        let entry = envelope.entry(n)?;
        if entry.id != super::super::review_receive_namespace::ID
            || entry.version != LINKED_REVIEW_VERSION
        {
            continue;
        }
        return Ok((
            envelope.generation,
            Some(ReviewPredecessorData::decode(entry.payload)?),
        ));
    }
    Ok((envelope.generation, None))
}
