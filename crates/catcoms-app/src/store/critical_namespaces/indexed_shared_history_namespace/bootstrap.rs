//! Exact one-entry declaration and empty indexed archive anchor. These
//! commitments must be reproved against the held files by the physical owner.
use super::*;
use crate::store::{frame, persistence::v2_shared_history::INDEXED_HEAD_CAP, unframe};
use catcoms_crypto::{seal, unseal};
use catcoms_rt::CryptoRngCore;
use catcoms_wire::{Decoder, Encoder};

const TAG: &[u8] = b"catcoms/private-chat-v2-indexed-shared-history-declaration/v1\0";
const SEED_KEY: &str = "catcoms/private-chat-v2-indexed-shared-history-declaration-key/v1";
const FRAME_TAG: &[u8] = b"CV2-IN-HIST\x01";
const FRAME_HEADER: usize = FRAME_TAG.len() + 4;
const OVERHEAD: usize = 4 + TAG.len() + 2 + 5 * 36 + 4 * 4 + 32;
const MAX_SEALED: usize = OVERHEAD + 2 * catalog::MAX_CATALOG_FRAMED + INDEXED_HEAD_CAP + 40;
pub(in crate::store) const MAX_SEED: usize = FRAME_HEADER + MAX_SEALED;
const RANGES_TAG: &[u8] = b"catcoms/private-chat-v2-indexed-shared-history-declaration/v2\0";
const RANGES_SEED_KEY: &str = "catcoms/private-chat-v2-indexed-shared-history-declaration-key/v2";
// A different FIRST byte keeps a v1 torn-scratch classifier from treating
// an interrupted v2 private claim as its own incomplete prefix.
const RANGES_FRAME_TAG: &[u8] = b"RV2-IN-HIST\x02";
const _: () = assert!(FRAME_TAG.len() == RANGES_FRAME_TAG.len());
pub(in crate::store) const MAX_RANGES_SEED: usize = MAX_SEED - INDEXED_HEAD_CAP
    + crate::store::persistence::v2_shared_history::INDEXED_RANGES_HEAD_CAP;
fn head_cap(format: IndexedArchiveFormat) -> usize {
    match format {
        IndexedArchiveFormat::ActionV1 => INDEXED_HEAD_CAP,
        IndexedArchiveFormat::RangesV2 => {
            crate::store::persistence::v2_shared_history::INDEXED_RANGES_HEAD_CAP
        }
    }
}
fn seed_cap(format: IndexedArchiveFormat) -> usize {
    match format {
        IndexedArchiveFormat::ActionV1 => MAX_SEED,
        IndexedArchiveFormat::RangesV2 => MAX_RANGES_SEED,
    }
}
fn frame_tag(format: IndexedArchiveFormat) -> &'static [u8] {
    match format {
        IndexedArchiveFormat::ActionV1 => FRAME_TAG,
        IndexedArchiveFormat::RangesV2 => RANGES_FRAME_TAG,
    }
}
fn seed_key(format: IndexedArchiveFormat) -> &'static str {
    match format {
        IndexedArchiveFormat::ActionV1 => SEED_KEY,
        IndexedArchiveFormat::RangesV2 => RANGES_SEED_KEY,
    }
}
fn tag(format: IndexedArchiveFormat) -> &'static [u8] {
    match format {
        IndexedArchiveFormat::ActionV1 => TAG,
        IndexedArchiveFormat::RangesV2 => RANGES_TAG,
    }
}

#[derive(Clone, Copy)]
pub(in crate::store) struct IndexedArchiveParent {
    pub(in crate::store) layout: CurrentLayoutData,
    pub(in crate::store) native_registry: [u8; 32],
    pub(in crate::store) joined_pins: [u8; 32],
    pub(in crate::store) original_archive: [u8; 32],
}

impl IndexedArchiveParent {
    fn fields(self) -> [[u8; 32]; 5] {
        [
            self.layout.vault,
            self.layout.root,
            self.native_registry,
            self.joined_pins,
            self.original_archive,
        ]
    }
}

pub(in crate::store) struct PreparedArchiveDeclaration {
    pub(in crate::store) seed: Zeroizing<Vec<u8>>,
    pub(in crate::store) format: IndexedArchiveFormat,
}

pub(in crate::store) struct AuthenticatedArchiveSeed(Zeroizing<Vec<u8>>, IndexedArchiveFormat);

pub(in crate::store) struct IndexedArchiveDeclaration<'a> {
    pub(in crate::store) original: &'a [u8],
    pub(in crate::store) candidate: &'a [u8],
    pub(in crate::store) marker: [u8; 32],
    pub(in crate::store) initial_head: &'a [u8],
}

impl PreparedArchiveDeclaration {
    pub(in crate::store) fn prepare(
        key: &[u8; 32],
        parent: IndexedArchiveParent,
        original: &[u8],
        prepare_empty_head: impl FnOnce(
            &[u8; 32],
            &mut dyn CryptoRngCore,
        ) -> Result<Zeroizing<Vec<u8>>, AppError>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        Self::prepare_for(
            IndexedArchiveFormat::ActionV1,
            key,
            parent,
            original,
            prepare_empty_head,
            rng,
        )
    }
    pub(in crate::store) fn prepare_for(
        format: IndexedArchiveFormat,
        key: &[u8; 32],
        parent: IndexedArchiveParent,
        original: &[u8],
        prepare_empty_head: impl FnOnce(
            &[u8; 32],
            &mut dyn CryptoRngCore,
        ) -> Result<Zeroizing<Vec<u8>>, AppError>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        let old = open_catalog(key, original)?;
        let next = if format == IndexedArchiveFormat::ActionV1 {
            prepare_declaration(&old, &parent.layout.vault)?
        } else {
            prepare_declaration_for(format, &old, &parent.layout.vault)?
        };
        let target = selected_descriptor(format, &next, parent.layout)?;
        let marker = if format == IndexedArchiveFormat::ActionV1 {
            marker_data(key, &target)?
        } else {
            marker_data_for(format, key, &target)?
        };
        let initial_head = prepare_empty_head(&target, rng)?;
        require_head_size(format, &initial_head)?;
        let candidate = Zeroizing::new(frame(&seal(key, &next, rng)?));
        let mut plain = Encoder::with_capacity(
            OVERHEAD + original.len() + candidate.len() + initial_head.len(),
        );
        plain.put_bytes(tag(format)).map_err(|_| refused())?;
        plain.put_u16(format.version() as u16);
        for value in parent.fields() {
            plain.put_bytes(&value).map_err(|_| refused())?;
        }
        for value in [
            original,
            candidate.as_slice(),
            &marker,
            initial_head.as_slice(),
        ] {
            plain.put_bytes(value).map_err(|_| refused())?;
        }
        let seed_key = Zeroizing::new(blake3::derive_key(seed_key(format), key));
        let sealed = Zeroizing::new(frame(&seal(
            &seed_key,
            &Zeroizing::new(plain.finish()),
            rng,
        )?));
        if !(41..=seed_cap(format) - FRAME_HEADER).contains(&sealed.len()) {
            return Err(refused());
        }
        let mut seed = Zeroizing::new(Vec::with_capacity(FRAME_HEADER + sealed.len()));
        seed.extend_from_slice(frame_tag(format));
        seed.extend_from_slice(&(sealed.len() as u32).to_le_bytes());
        seed.extend_from_slice(&sealed);
        Ok(Self { seed, format })
    }
}

impl AuthenticatedArchiveSeed {
    pub(in crate::store) fn open(key: &[u8; 32], raw: &[u8]) -> Result<Self, AppError> {
        Self::open_for(IndexedArchiveFormat::ActionV1, key, raw)
    }
    pub(in crate::store) fn open_for(
        format: IndexedArchiveFormat,
        key: &[u8; 32],
        raw: &[u8],
    ) -> Result<Self, AppError> {
        let expected = seed_length(format, raw).ok_or_else(refused)?;
        if raw.len() != expected {
            return Err(refused());
        }
        open_sealed(format, key, &raw[FRAME_HEADER..]).map(|plain| Self(plain, format))
    }
    pub(in crate::store) fn is_known_family(raw: &[u8]) -> bool {
        raw.starts_with(FRAME_TAG) || raw.starts_with(RANGES_FRAME_TAG)
    }

    /// Only the private scratch can use this negative indication. A
    /// complete corrupt frame or another version remains preserved.
    pub(in crate::store) fn is_incomplete_scratch(key: &[u8; 32], raw: &[u8]) -> bool {
        Self::is_incomplete_scratch_for(IndexedArchiveFormat::ActionV1, key, raw)
    }
    pub(in crate::store) fn is_incomplete_scratch_for(
        format: IndexedArchiveFormat,
        key: &[u8; 32],
        raw: &[u8],
    ) -> bool {
        let prefix = frame_tag(format);
        if raw.len() < prefix.len() {
            return prefix.starts_with(raw);
        }
        if raw.len() < FRAME_HEADER {
            return raw.starts_with(prefix);
        }
        seed_length(format, raw).is_some_and(|length| raw.len() < length)
            // A damaged outer length can make a complete ciphertext appear
            // short. Authenticate solely to preserve it for inspection.
            && open_sealed(format, key, &raw[FRAME_HEADER..]).is_err()
    }

    pub(in crate::store) fn validate(
        &self,
        key: &[u8; 32],
        parent: IndexedArchiveParent,
        verify_empty_head: impl FnOnce(&[u8; 32], &[u8]) -> Result<(), AppError>,
    ) -> Result<IndexedArchiveDeclaration<'_>, AppError> {
        let mut decoder = self.decoder()?;
        for value in parent.fields() {
            if decoder.get_bytes().map_err(|_| refused())? != value {
                return Err(refused());
            }
        }
        let original = decoder.get_bytes().map_err(|_| refused())?;
        let candidate = decoder.get_bytes().map_err(|_| refused())?;
        let found_marker = decoder.get_bytes().map_err(|_| refused())?;
        let initial_head = decoder.get_bytes().map_err(|_| refused())?;
        decoder.finish().map_err(|_| refused())?;
        require_head_size(self.1, initial_head)?;
        let original_plain = open_catalog(key, original)?;
        let selected_plain = open_catalog(key, candidate)?;
        if self.1 == IndexedArchiveFormat::ActionV1 {
            verify_declaration(&original_plain, &selected_plain, &parent.layout.vault)?;
        } else {
            verify_declaration_for(
                self.1,
                &original_plain,
                &selected_plain,
                &parent.layout.vault,
            )?;
        }
        let target = selected_descriptor(self.1, &selected_plain, parent.layout)?;
        let marker = if self.1 == IndexedArchiveFormat::ActionV1 {
            marker_data(key, &target)?
        } else {
            marker_data_for(self.1, key, &target)?
        };
        if found_marker != marker {
            return Err(refused());
        }
        verify_empty_head(&target, initial_head)?;
        Ok(IndexedArchiveDeclaration {
            original,
            candidate,
            marker,
            initial_head,
        })
    }

    /// Extract the authenticated old catalog to locate its existing
    /// witnesses. A recovery owner must validate those witnesses before
    /// using any field of this seed to write.
    pub(in crate::store) fn original_catalog(&self) -> Result<&[u8], AppError> {
        let mut decoder = self.decoder()?;
        for _ in 0..5 {
            if decoder.get_bytes().map_err(|_| refused())?.len() != 32 {
                return Err(refused());
            }
        }
        let catalog = decoder.get_bytes().map_err(|_| refused())?;
        if !(41..=catalog::MAX_CATALOG_FRAMED).contains(&catalog.len()) {
            return Err(refused());
        }
        Ok(catalog)
    }

    fn decoder(&self) -> Result<Decoder<'_>, AppError> {
        let mut decoder = Decoder::new(&self.0);
        if decoder.get_bytes().map_err(|_| refused())? != tag(self.1)
            || decoder.get_u16().map_err(|_| refused())? != self.1.version() as u16
        {
            return Err(refused());
        }
        Ok(decoder)
    }
}

fn seed_length(format: IndexedArchiveFormat, raw: &[u8]) -> Option<usize> {
    if !raw.starts_with(frame_tag(format)) {
        return None;
    }
    let body =
        u32::from_le_bytes(raw.get(FRAME_TAG.len()..FRAME_HEADER)?.try_into().ok()?) as usize;
    (41..=seed_cap(format) - FRAME_HEADER)
        .contains(&body)
        .then_some(FRAME_HEADER + body)
}

fn open_sealed(
    format: IndexedArchiveFormat,
    key: &[u8; 32],
    raw: &[u8],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let seed_key = Zeroizing::new(blake3::derive_key(seed_key(format), key));
    Ok(Zeroizing::new(unseal(&seed_key, &unframe(raw)?)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn indexed_shared_history_damaged_seed_length_preserves_an_authentic_body() {
        let key = [29; 32];
        let seed_key = blake3::derive_key(SEED_KEY, &key);
        let mut rng = ChaCha20Rng::seed_from_u64(13);
        let body = frame(&seal(&seed_key, b"original indexed seed", &mut rng).unwrap());
        let mut raw = FRAME_TAG.to_vec();
        raw.extend_from_slice(&((body.len() + 1) as u32).to_le_bytes());
        raw.extend_from_slice(&body);

        assert!(AuthenticatedArchiveSeed::open(&key, &raw).is_err());
        assert!(!AuthenticatedArchiveSeed::is_incomplete_scratch(&key, &raw));
        raw.pop();
        assert!(AuthenticatedArchiveSeed::is_incomplete_scratch(&key, &raw));
    }
}

fn selected_descriptor(
    format: IndexedArchiveFormat,
    plain: &[u8],
    layout: CurrentLayoutData,
) -> Result<[u8; 32], AppError> {
    let parsed = catalog::parse_indexed_shared_history_format(plain, &layout.vault, true, format)?;
    if parsed.current_layout != Some(layout) {
        return Err(refused());
    }
    parsed
        .indexed_history_payload
        .and_then(|payload| payload.try_into().ok())
        .ok_or_else(refused)
}

fn open_catalog(key: &[u8; 32], raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, AppError> {
    if !(41..=catalog::MAX_CATALOG_FRAMED).contains(&raw.len()) {
        return Err(refused());
    }
    Ok(Zeroizing::new(unseal(key, &unframe(raw)?)?))
}

fn require_head_size(format: IndexedArchiveFormat, frame: &[u8]) -> Result<(), AppError> {
    if !(41..=head_cap(format)).contains(&frame.len()) {
        return Err(refused());
    }
    Ok(())
}
