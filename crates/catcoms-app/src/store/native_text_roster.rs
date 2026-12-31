//! Public membership data from one checked native selected prefix.
catcoms_rt::redacted_debug! {
    NativeTextRoster;
    NativeTextReviewRemoval;
}

use super::*;
mod voice;
use catcoms_replication::chat::{
    owner_facts::OwnerFactId, owner_header::OwnerBodyId, owner_profile::MAX_CURRENT_MEMBERS,
    owner_state::transition::ReplayMath, V2FrozenAdmission, V2GeneralPrefixVerifier,
};
use critical_namespaces::{read_pool::CatalogReadReservation, refused};
pub use voice::{NativeVoiceAttempt, NativeVoicePair};

#[derive(Clone, Copy, Debug)]
pub struct NativeTextRosterMember {
    pub admission: OwnerBodyId,
    pub signer: [u8; 32],
    pub founder: bool,
    pub you: bool,
}

impl NativeTextRosterMember {
    pub fn device_id(&self) -> catcoms_crypto::DeviceId {
        catcoms_crypto::DeviceId::from_public_key_bytes(&self.signer)
    }
}

pub struct NativeTextRoster {
    // Only selected prefixes carry call comparison data. Genesis-only rows
    // and any roster read during an unfinished Remove cannot form a pair.
    selection: Option<voice::Selection>,
    members: Vec<NativeTextRosterMember>,
    review_removals: Vec<NativeTextReviewRemoval>,
    can_remove: bool,
    can_remember_founder_route: bool,
    pending_removal: Option<OwnerBodyId>,
    _payment: CatalogReadReservation,
}

/// Display data for an exact removed incarnation. The founder's review
/// operation must still verify the selected Remove and the holder's contact.
pub struct NativeTextReviewRemoval {
    pub admission: OwnerFactId,
    pub epoch: u64,
    pub device: catcoms_crypto::DeviceId,
}

impl NativeTextRoster {
    pub fn members(&self) -> &[NativeTextRosterMember] {
        &self.members
    }

    pub fn can_remove(&self) -> bool {
        self.can_remove
    }

    /// Only the checked founder roster carries removal choices.
    pub fn review_removals(&self) -> &[NativeTextReviewRemoval] {
        &self.review_removals
    }

    /// One original Remove awaiting the current founder's explicit retry.
    /// A response carrying this field does not assert a selected roster.
    pub fn pending_removal(&self) -> Option<OwnerBodyId> {
        self.pending_removal
    }

    pub(super) fn for_pending_removal(
        store: &ServerStore,
        target: OwnerBodyId,
    ) -> Result<Self, AppError> {
        Ok(Self {
            selection: None,
            members: Vec::new(),
            review_removals: Vec::new(),
            can_remove: false,
            can_remember_founder_route: false,
            pending_removal: Some(target),
            _payment: Self::pay(store, 0, 0)?,
        })
    }

    /// Whether this is an eligible original A1 row. The actual consent
    /// command still proves the selected invite and exact outbound route.
    pub fn can_remember_founder_route(&self) -> bool {
        self.can_remember_founder_route
    }

    pub(super) fn with_founder_route_option(mut self, available: bool) -> Self {
        self.can_remember_founder_route = available;
        self
    }

    pub(super) fn with_founder_removal(mut self) -> Self {
        self.can_remove = true;
        self
    }

    /// Withhold voice pairs while a live founder has an unfinished Remove.
    ///
    /// Until the new Head is selected, the previous prefix still lists the
    /// departing member, and that member derives an equal pair from the same
    /// old tip. Comparing the two sides therefore cannot catch it. The rows
    /// stay visible so the founder can see the group and retry the Remove.
    pub(super) fn withholding_voice(mut self, removal_unfinished: bool) -> Self {
        if removal_unfinished {
            self.selection = None;
        }
        self
    }

    pub(super) fn from_selected(
        store: &ServerStore,
        replay: &ReplayMath,
        own: OwnerBodyId,
    ) -> Result<Self, AppError> {
        Self::from_selected_with_removals(store, replay, own, std::iter::empty())
    }

    pub(super) fn from_selected_founder(
        store: &ServerStore,
        verifier: &V2GeneralPrefixVerifier,
        own: OwnerBodyId,
        retired: &[V2FrozenAdmission],
    ) -> Result<Self, AppError> {
        let replay = verifier.replay_data();
        if replay
            .slot(own)
            .is_none_or(|slot| slot.image.subject != replay.profile().spec().founder)
        {
            return Err(refused());
        }
        Self::from_selected_with_removals(
            store,
            replay,
            own,
            retired.iter().rev().map(|frozen| {
                let (_, epoch) = verifier
                    .removed_review_coordinates(frozen)
                    .map_err(|_| refused())?;
                Ok(NativeTextReviewRemoval {
                    admission: frozen.admission_id_data(),
                    epoch,
                    device: catcoms_crypto::DeviceId::from_public_key_bytes(&frozen.subject_data()),
                })
            }),
        )
    }

    fn from_selected_with_removals(
        store: &ServerStore,
        replay: &ReplayMath,
        own: OwnerBodyId,
        removals: impl ExactSizeIterator<Item = Result<NativeTextReviewRemoval, AppError>>,
    ) -> Result<Self, AppError> {
        replay.slot(own).ok_or_else(refused)?;
        let founder = replay.profile().spec().founder;
        let mut roster = Self::prepare_with_removals(
            store,
            replay.slots().map(|slot| NativeTextRosterMember {
                admission: slot.image.admission,
                signer: slot.image.subject,
                founder: slot.image.subject == founder,
                you: slot.image.admission == own,
            }),
            removals,
        )?;
        roster.selection = Some(voice::Selection {
            profile: replay.profile().id(),
            header: replay.header().id(),
            epoch: replay.mls_epoch_data(),
        });
        Ok(roster)
    }

    pub(super) fn prepare(
        store: &ServerStore,
        members: impl ExactSizeIterator<Item = NativeTextRosterMember>,
    ) -> Result<Self, AppError> {
        Self::prepare_with_removals(store, members, std::iter::empty())
    }

    fn prepare_with_removals(
        store: &ServerStore,
        members: impl ExactSizeIterator<Item = NativeTextRosterMember>,
        removals: impl ExactSizeIterator<Item = Result<NativeTextReviewRemoval, AppError>>,
    ) -> Result<Self, AppError> {
        let count = members.len();
        let removal_count = removals.len();
        if !(1..=usize::from(MAX_CURRENT_MEMBERS)).contains(&count)
            || removal_count > catcoms_sync::MAX_V2_GOVERNING_JOIN_STEPS
        {
            return Err(refused());
        }
        let payment = Self::pay(store, count, removal_count)?;
        let members: Vec<_> = members.collect();
        let review_removals = removals.collect::<Result<Vec<_>, _>>()?;
        if members.len() != count || review_removals.len() != removal_count {
            return Err(refused());
        }
        Ok(Self {
            selection: None,
            members,
            review_removals,
            can_remove: false,
            can_remember_founder_route: false,
            pending_removal: None,
            _payment: payment,
        })
    }

    fn pay(
        store: &ServerStore,
        count: usize,
        removal_count: usize,
    ) -> Result<CatalogReadReservation, AppError> {
        let pool = &store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?
            .current
            .archive
            .pending
            .pool;
        let bytes = 4
            * (count * std::mem::size_of::<NativeTextRosterMember>() + std::mem::size_of::<Self>())
            // Each removed choice has a typed row, decimal/hex strings
            // and their JSON map and reply buffers at the same time.
            + removal_count * 1024
            + 1024;
        let payment = pool.try_reserve_classified(bytes, || AppError::ChatV2ArchiveBusy)?;
        payment.validate(pool, bytes)?;
        Ok(payment)
    }
}
