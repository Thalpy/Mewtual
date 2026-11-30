//! Authenticated catalog DATA for a local Text Chat V2 departure. This
//! record closes one device admission. It carries no governing Remove.
#[cfg(test)]
use super::catalog_envelope;
use super::{catalog_declaration, governance_layout::codec, refused};
use crate::store::{frame, unframe};
use crate::AppError;
use catcoms_crypto::keystore::{seal, unseal};
use catcoms_rt::CryptoRngCore;
use catcoms_wire::{Decoder, Encoder};
use zeroize::Zeroizing;

pub(super) const ID: u32 = 14;
const VERSION: u32 = 1;
const PAYLOAD_BYTES: usize = 1 + 8 + 5 * 32;
const CLAIM_TAG: &[u8] = b"catcoms/private-chat-v2-local-departure-claim/v1\0";
const VERSIONED_PAIR_OVERHEAD: usize = 4 + CLAIM_TAG.len() + 2 + 8;
const _: () =
    assert!(VERSIONED_PAIR_OVERHEAD + 2 * codec::MAX_CATALOG_FRAME <= codec::MAX_SEED_PLAIN);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::store) enum Role {
    Founder,
    Joined,
    Replacement,
}

/// The original admission and physical files selected when the departure
/// was admitted. The physical owner supplies these from its checked row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::store) struct Departure {
    pub role: Role,
    pub row: u64,
    pub identity: [u8; 32],
    pub context: [u8; 32],
    pub registry: [u8; 32],
    pub replacement: [u8; 32],
    pub catalog_frame: [u8; 32],
}

/// Values contributed by the actual registered runtime. Registry and catalog
/// digests come from the authenticated storage reader, separately.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct DepartureTarget {
    pub role: Role,
    pub row: u64,
    pub identity: [u8; 32],
    pub context: [u8; 32],
}

impl Departure {
    pub(in crate::store) fn target(self) -> DepartureTarget {
        DepartureTarget {
            role: self.role,
            row: self.row,
            identity: self.identity,
            context: self.context,
        }
    }

    fn require_shape(self) -> Result<Self, AppError> {
        if self.row == 0
            || self.identity == [0; 32]
            || self.context == [0; 32]
            || self.registry == [0; 32]
            || self.catalog_frame == [0; 32]
            || (self.role == Role::Replacement) != (self.replacement != [0; 32])
        {
            return Err(refused());
        }
        Ok(self)
    }

    fn encode(self) -> Result<[u8; PAYLOAD_BYTES], AppError> {
        let valid = self.require_shape()?;
        let mut bytes = [0; PAYLOAD_BYTES];
        bytes[0] = match valid.role {
            Role::Founder => 1,
            Role::Joined => 2,
            Role::Replacement => 3,
        };
        bytes[1..9].copy_from_slice(&valid.row.to_be_bytes());
        for (slot, value) in bytes[9..].chunks_exact_mut(32).zip([
            valid.identity,
            valid.context,
            valid.registry,
            valid.replacement,
            valid.catalog_frame,
        ]) {
            slot.copy_from_slice(&value);
        }
        Ok(bytes)
    }

    fn decode(raw: &[u8]) -> Result<Self, AppError> {
        let bytes: &[u8; PAYLOAD_BYTES] = raw.try_into().map_err(|_| refused())?;
        let role = match bytes[0] {
            1 => Role::Founder,
            2 => Role::Joined,
            3 => Role::Replacement,
            _ => return Err(refused()),
        };
        let mut digests = bytes[9..].chunks_exact(32);
        let mut digest = || {
            digests
                .next()
                .and_then(|part| part.try_into().ok())
                .ok_or_else(refused)
        };
        Self {
            role,
            row: u64::from_be_bytes(bytes[1..9].try_into().map_err(|_| refused())?),
            identity: digest()?,
            context: digest()?,
            registry: digest()?,
            replacement: digest()?,
            catalog_frame: digest()?,
        }
        .require_shape()
    }
}

pub(super) fn prepare_declaration(
    previous: &[u8],
    domain: &[u8; 32],
    departure: Departure,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    catalog_declaration::insert_entry_data(previous, domain, ID, VERSION, &departure.encode()?)
}

/// Requires the literal immediately preceding catalog bytes. No other
/// namespace can be removed, inserted or changed by this transaction.
pub(super) fn selected_declaration(
    previous: &[u8],
    selected: &[u8],
    domain: &[u8; 32],
) -> Result<Departure, AppError> {
    Departure::decode(catalog_declaration::validate_insert_pair_data(
        previous, selected, domain, ID, VERSION,
    )?)
}

/// Inspect only authenticated catalog plaintext. Appearance in an
/// untrusted frame or filesystem path cannot manufacture a departure.
#[cfg(test)]
pub(super) fn read_selected(
    plaintext: &[u8],
    domain: &[u8; 32],
) -> Result<Option<Departure>, AppError> {
    let parsed = catalog_envelope::parse(plaintext, domain, catalog_envelope::MAX_ENVELOPE_PLAIN)?;
    for index in 0..parsed.count {
        let entry = parsed.entry(index)?;
        if entry.id == ID {
            if entry.version != VERSION || parsed.parent.is_none() {
                return Err(refused());
            }
            return Departure::decode(entry.payload).map(Some);
        }
    }
    Ok(None)
}

/// Fully authenticated old and new catalog frames for one departure. The
/// old bytes remain necessary for later verified A2 recovery and audit.
pub(in crate::store) struct Claim {
    pub departure: Departure,
    pub previous: Zeroizing<Vec<u8>>,
    pub selected: Zeroizing<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::store) enum Selection {
    Original,
    Staged,
    Departed,
}

impl Claim {
    pub(in crate::store) fn prepare(
        key: &[u8; 32],
        domain: &[u8; 32],
        previous: &[u8],
        departure: Departure,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        if *blake3::hash(previous).as_bytes() != departure.catalog_frame {
            return Err(refused());
        }
        let original = open_catalog(key, previous)?;
        let next = prepare_declaration(&original, domain, departure)?;
        let selected = Zeroizing::new(frame(&seal(key, &next, rng)?));
        require_frame_len(&selected)?;
        let mut carrier =
            Encoder::with_capacity(VERSIONED_PAIR_OVERHEAD + previous.len() + selected.len());
        carrier.put_bytes(CLAIM_TAG).map_err(|_| refused())?;
        carrier.put_u16(1);
        carrier.put_bytes(previous).map_err(|_| refused())?;
        carrier.put_bytes(&selected).map_err(|_| refused())?;
        let plain = Zeroizing::new(carrier.finish());
        codec::seal_local_departure_carrier(key, &plain, rng)
    }

    /// Recognize only this exact kind in a previously authenticated shared
    /// carrier. Another kind stays in the existing declaration handler.
    pub(in crate::store) fn decode(
        key: &[u8; 32],
        domain: &[u8; 32],
        carrier: &[u8],
    ) -> Result<Option<Self>, AppError> {
        let mut decoder = Decoder::new(carrier);
        if !matches!(decoder.get_bytes(), Ok(tag) if tag == CLAIM_TAG) {
            return Ok(None);
        }
        if decoder.get_u16().map_err(|_| refused())? != 1 {
            return Err(refused());
        }
        let previous = decoder.get_bytes().map_err(|_| refused())?;
        let selected = decoder.get_bytes().map_err(|_| refused())?;
        decoder.finish().map_err(|_| refused())?;
        let departure = verify_frames(key, domain, previous, selected)?;
        Ok(Some(Self {
            departure,
            previous: Zeroizing::new(previous.to_vec()),
            selected: Zeroizing::new(selected.to_vec()),
        }))
    }

    /// Classify data captured at the fixed names. The writer must still
    /// hold and revalidate the actual files across sync and rename.
    pub(in crate::store) fn position(
        &self,
        current: &[u8],
        stage: Option<&[u8]>,
        retained: Option<&[u8]>,
    ) -> Result<Selection, AppError> {
        let original = self.previous.as_slice();
        let selected = self.selected.as_slice();
        if retained.is_some_and(|frame| frame != original) {
            return Err(refused());
        }
        match (current, stage, retained) {
            (frame, None, _) if frame == original => Ok(Selection::Original),
            (frame, Some(stage), Some(_)) if frame == original && stage == selected => {
                Ok(Selection::Staged)
            }
            (frame, None, Some(_)) if frame == selected => Ok(Selection::Departed),
            _ => Err(refused()),
        }
    }
}

/// A selected departure must still have the exact encrypted predecessor,
/// separate from its public digest. In particular an equal-plaintext new
/// ciphertext cannot replace the archive's original rejoin anchor.
pub(in crate::store) fn verify_frames(
    key: &[u8; 32],
    domain: &[u8; 32],
    previous: &[u8],
    selected: &[u8],
) -> Result<Departure, AppError> {
    let original = open_catalog(key, previous)?;
    let proposed = open_catalog(key, selected)?;
    let departure = selected_declaration(&original, &proposed, domain)?;
    if *blake3::hash(previous).as_bytes() != departure.catalog_frame {
        return Err(refused());
    }
    Ok(departure)
}

fn require_frame_len(raw: &[u8]) -> Result<(), AppError> {
    (41..=codec::MAX_CATALOG_FRAME)
        .contains(&raw.len())
        .then_some(())
        .ok_or_else(refused)
}

fn open_catalog(key: &[u8; 32], raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, AppError> {
    require_frame_len(raw)?;
    Ok(Zeroizing::new(unseal(key, &unframe(raw)?)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    const DOMAIN: [u8; 32] = [0x41; 32];

    fn original() -> Vec<u8> {
        let mut data = Encoder::new();
        data.put_str(catalog_envelope::TAG_V2).unwrap();
        data.put_bytes(&DOMAIN).unwrap();
        data.put_u64(12);
        data.put_bytes(&[0x42; 32]).unwrap();
        let ids = [2, 3, 4, 5, 7, 8, 9, 11, 13];
        data.put_u32(ids.len() as u32);
        for id in ids {
            data.put_u32(id).put_u32(1);
            data.put_bytes(&[id as u8]).unwrap();
        }
        data.finish()
    }

    fn departure(role: Role) -> Departure {
        Departure {
            role,
            row: 2,
            identity: [0x43; 32],
            context: [0x44; 32],
            registry: [0x45; 32],
            replacement: if role == Role::Replacement {
                [0x46; 32]
            } else {
                [0; 32]
            },
            catalog_frame: [0x47; 32],
        }
    }

    #[test]
    fn exact_terminal_successor_has_no_effect_on_prior_entries() {
        let original = original();
        let envelope =
            catalog_envelope::parse(&original, &DOMAIN, catalog_envelope::MAX_ENVELOPE_PLAIN)
                .unwrap();
        assert_eq!(read_selected(&original, &DOMAIN).unwrap(), None);
        for role in [Role::Founder, Role::Joined, Role::Replacement] {
            let expected = departure(role);
            let next = prepare_declaration(&original, &DOMAIN, expected).unwrap();
            assert_eq!(
                selected_declaration(&original, &next, &DOMAIN).unwrap(),
                expected
            );
            assert_eq!(read_selected(&next, &DOMAIN).unwrap(), Some(expected));
            let selected =
                catalog_envelope::parse(&next, &DOMAIN, catalog_envelope::MAX_ENVELOPE_PLAIN)
                    .unwrap();
            assert_eq!(selected.parent, Some(envelope.digest));
            assert_eq!(selected.count, envelope.count + 1);
            for index in 0..envelope.count {
                let (before, after) = (
                    envelope.entry(index).unwrap(),
                    selected.entry(index).unwrap(),
                );
                assert_eq!(
                    (before.id, before.version, before.payload),
                    (after.id, after.version, after.payload)
                );
            }
            assert!(prepare_declaration(&next, &DOMAIN, expected).is_err());
            assert!(read_selected(&next, &[0x40; 32]).is_err());
        }
    }

    #[test]
    fn wrong_original_format_or_missing_selected_row_refuses() {
        let original = original();
        let expected = departure(Role::Joined);
        let next = prepare_declaration(&original, &DOMAIN, expected).unwrap();
        let alternate =
            catalog_declaration::insert_entry_data(&original, &DOMAIN, 15, 1, &[1]).unwrap();
        assert!(selected_declaration(&alternate, &next, &DOMAIN).is_err());
        assert!(prepare_declaration(&original, &DOMAIN, Departure { row: 0, ..expected }).is_err());
        assert!(prepare_declaration(
            &original,
            &DOMAIN,
            Departure {
                role: Role::Replacement,
                ..expected
            }
        )
        .is_err());

        let raw = expected.encode().unwrap();
        let future =
            catalog_declaration::insert_entry_data(&original, &DOMAIN, ID, VERSION + 1, &raw)
                .unwrap();
        assert!(read_selected(&future, &DOMAIN).is_err());
        let partial =
            catalog_declaration::insert_entry_data(&original, &DOMAIN, ID, VERSION, &raw[1..])
                .unwrap();
        assert!(read_selected(&partial, &DOMAIN).is_err());
    }

    #[test]
    fn authenticated_claim_retains_the_exact_old_ciphertext_and_catalog_pair() {
        let key = [0x57; 32];
        let raw = original();
        let mut rng = ChaCha20Rng::seed_from_u64(51);
        let previous = frame(&seal(&key, &raw, &mut rng).unwrap());
        let leave = Departure {
            catalog_frame: *blake3::hash(&previous).as_bytes(),
            ..departure(Role::Replacement)
        };
        let frame = Claim::prepare(&key, &DOMAIN, &previous, leave, &mut rng).unwrap();
        let plain = codec::open_native_seed(&key, &frame).unwrap();
        // The real predecessor classifier sees authenticated data, but its
        // old native governance grammar cannot consume the Leave kind.
        assert!(codec::parse_native_seed(&key, &DOMAIN, &plain).is_err());
        let claim = Claim::decode(&key, &DOMAIN, &plain).unwrap().unwrap();
        assert_eq!(claim.departure, leave);
        assert_eq!(claim.previous.as_slice(), previous);
        let selected = open_catalog(&key, &claim.selected).unwrap();
        assert_eq!(read_selected(&selected, &DOMAIN).unwrap(), Some(leave));

        let verify = |current, stage, retained| claim.position(current, stage, retained);
        let previous = claim.previous.as_slice();
        let selected = claim.selected.as_slice();
        assert_eq!(verify(previous, None, None).unwrap(), Selection::Original);
        assert_eq!(
            verify(previous, Some(selected), Some(previous)).unwrap(),
            Selection::Staged
        );
        assert_eq!(
            verify(selected, None, Some(previous)).unwrap(),
            Selection::Departed
        );
        assert!(verify(selected, None, None).is_err());
        assert!(verify(selected, Some(selected), Some(previous)).is_err());
        assert!(verify(
            previous,
            Some(&selected[..selected.len() - 1]),
            Some(previous)
        )
        .is_err());
        assert!(verify(previous, None, Some(selected)).is_err());

        let swapped = super::frame(&seal(&key, &raw, &mut rng).unwrap());
        assert!(Claim::prepare(&key, &DOMAIN, &swapped, leave, &mut rng).is_err());
        assert!(verify_frames(&key, &DOMAIN, &swapped, &claim.selected).is_err());
        assert!(Claim::decode(&[0x58; 32], &DOMAIN, &plain).is_err());
        assert!(Claim::decode(&key, &DOMAIN, &plain[..plain.len() - 1]).is_err());
    }
}
