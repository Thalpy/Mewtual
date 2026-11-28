//! Exact claim DATA for selecting ID12 after an installed A2. The physical
//! owner must independently reprove every stored fingerprint to use it.
use super::*;
use crate::store::critical_namespaces::{
    archive_bootstrap, archive_current_namespace_codec, governance_layout::codec as carrier,
    rejoin_namespace,
};

const TAG: &[u8] = b"catcoms/private-chat-v2-linked-review-declaration/v1\0";
const SEED_DOMAIN: &str = "catcoms/private-chat-v2-linked-review-declaration-key/v1";
const MAX_EPOCH: u64 = catcoms_sync::MAX_V2_GOVERNING_JOIN_STEPS as u64;

// Linked Current excludes JOIN. Its bounded envelope contains Archive,
// Current and up to seven fixed descriptors (ID4–9 and ID12). Leave room
// for outer fields and every entry prefix as well as AEAD framing.
pub(in crate::store) const MAX_LINKED_CATALOG_FRAME: usize = 256
    + archive_bootstrap::MAX_DESCRIPTOR_BYTES
    + archive_current_namespace_codec::MAX_LAYOUT_PLAIN
    + 7 * 512;
const MAX_INNER_PLAIN: usize = 4
    + TAG.len()
    + 3 * 36
    + 2 * (2 * 36 + 2 * 8)
    + 3 * 4
    + 2 * MAX_LINKED_CATALOG_FRAME
    + MAX_INITIAL_MANIFEST;
pub(in crate::store) const MAX_INNER_FRAME: usize = MAX_INNER_PLAIN + 40;

/// Closed transcript labels, independent of paths and of the claim's own
/// file identity. The role reader owns both positive and absent role proofs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct ChainCut {
    pub(in crate::store) original_pending: [u8; 32],
    pub(in crate::store) birth_epoch: u64,
    pub(in crate::store) selected_epoch: u64,
    pub(in crate::store) transcript: [u8; 32],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct ParentFootprint {
    pub(in crate::store) layout: CurrentLayoutData,
    pub(in crate::store) fixed_roles: [u8; 32],
    pub(in crate::store) a1: ChainCut,
    pub(in crate::store) a2: ChainCut,
}

impl ParentFootprint {
    fn require_order(&self) -> Result<(), AppError> {
        let [a1, a2] = [self.a1, self.a2];
        if a1.original_pending == a2.original_pending
            || a1.birth_epoch == 0
            || a1.birth_epoch >= a1.selected_epoch
            || a1.selected_epoch >= a2.birth_epoch
            || a2.birth_epoch > a2.selected_epoch
            || a2.selected_epoch > MAX_EPOCH
        {
            return Err(refused());
        }
        Ok(())
    }
}

pub(in crate::store) struct LinkedReviewSeed(Zeroizing<Vec<u8>>);

pub(in crate::store) struct LinkedReviewClaim<'a> {
    pub(in crate::store) footprint: ParentFootprint,
    pub(in crate::store) original: &'a [u8],
    pub(in crate::store) candidate: &'a [u8],
    pub(in crate::store) initial: &'a [u8],
    pub(in crate::store) marker: [u8; 32],
}

impl LinkedReviewSeed {
    /// The caller retains the independently verified original physical cut.
    /// Returning bytes is not permission to write a shared claim or Current.
    pub(in crate::store) fn prepare(
        key: &[u8; 32],
        footprint: ParentFootprint,
        original: &[u8],
        make_initial: impl FnOnce(
            &[u8; 32],
            &mut dyn CryptoRngCore,
        ) -> Result<Zeroizing<Vec<u8>>, AppError>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        footprint.require_order()?;
        require_catalog_frame(original)?;
        let domain = &footprint.layout.vault;
        let (candidate, (layout, marker)) =
            rejoin_namespace::prepare_linked_review_catalog(key, original, domain, rng)?;
        if layout != footprint.layout {
            return Err(refused());
        }
        require_catalog_frame(&candidate)?;
        let initial = make_initial(&marker, rng)?;
        require_initial(&initial)?;
        let mut writer = Encoder::with_capacity(MAX_INNER_PLAIN);
        let bad = |_| refused();
        writer.put_bytes(TAG).map_err(bad)?;
        writer.put_bytes(domain).map_err(bad)?;
        writer.put_bytes(&footprint.layout.root).map_err(bad)?;
        writer.put_bytes(&footprint.fixed_roles).map_err(bad)?;
        for cut in [footprint.a1, footprint.a2] {
            writer.put_bytes(&cut.original_pending).map_err(bad)?;
            writer.put_u64(cut.birth_epoch).put_u64(cut.selected_epoch);
            writer.put_bytes(&cut.transcript).map_err(bad)?;
        }
        for raw in [original, candidate.as_slice(), initial.as_slice()] {
            writer.put_bytes(raw).map_err(bad)?;
        }
        let plain = Zeroizing::new(writer.finish());
        let seed_key = Zeroizing::new(blake3::derive_key(SEED_DOMAIN, key));
        let inner = Zeroizing::new(crate::store::frame(&catcoms_crypto::seal(
            &seed_key, &plain, rng,
        )?));
        carrier::seal_linked_review_carrier(key, &inner, rng)
    }

    pub(in crate::store) fn open(key: &[u8; 32], raw: &[u8]) -> Result<Self, AppError> {
        let inner = carrier::open_linked_review_carrier(key, raw)?;
        let seed_key = Zeroizing::new(blake3::derive_key(SEED_DOMAIN, key));
        let plain = Zeroizing::new(catcoms_crypto::unseal(
            &seed_key,
            &crate::store::unframe(&inner)?,
        )?);
        Ok(Self(plain))
    }

    pub(in crate::store) fn data(
        &self,
        key: &[u8; 32],
        domain: &[u8; 32],
    ) -> Result<LinkedReviewClaim<'_>, AppError> {
        let mut read = Decoder::new(&self.0);
        let bad = |_| refused();
        if read.get_bytes().map_err(bad)? != TAG {
            return Err(refused());
        }
        let footprint = ParentFootprint {
            layout: CurrentLayoutData {
                vault: digest(&mut read)?,
                root: digest(&mut read)?,
            },
            fixed_roles: digest(&mut read)?,
            a1: read_cut(&mut read)?,
            a2: read_cut(&mut read)?,
        };
        footprint.require_order()?;
        if footprint.layout.vault != *domain {
            return Err(refused());
        }
        let original = read.get_bytes().map_err(bad)?;
        let candidate = read.get_bytes().map_err(bad)?;
        let initial = read.get_bytes().map_err(bad)?;
        read.finish().map_err(bad)?;
        require_catalog_frame(original)?;
        require_catalog_frame(candidate)?;
        require_initial(initial)?;
        let (layout, marker) =
            rejoin_namespace::require_linked_review_pair(key, [original, candidate], domain)?;
        if layout != footprint.layout {
            return Err(refused());
        }
        Ok(LinkedReviewClaim {
            footprint,
            original,
            candidate,
            initial,
            marker,
        })
    }
}

fn digest(input: &mut Decoder<'_>) -> Result<[u8; 32], AppError> {
    input
        .get_bytes()
        .map_err(|_| refused())?
        .try_into()
        .map_err(|_| refused())
}

fn read_cut(input: &mut Decoder<'_>) -> Result<ChainCut, AppError> {
    let bad = |_| refused();
    Ok(ChainCut {
        original_pending: digest(input)?,
        birth_epoch: input.get_u64().map_err(bad)?,
        selected_epoch: input.get_u64().map_err(bad)?,
        transcript: digest(input)?,
    })
}

fn require_catalog_frame(raw: &[u8]) -> Result<(), AppError> {
    (41..=MAX_LINKED_CATALOG_FRAME)
        .contains(&raw.len())
        .then_some(())
        .ok_or_else(refused)
}

fn require_initial(raw: &[u8]) -> Result<(), AppError> {
    (41..=MAX_INITIAL_MANIFEST)
        .contains(&raw.len())
        .then_some(())
        .ok_or_else(refused)
}
