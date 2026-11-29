//! Use the retained epoch-zero device with the original first invite journal.
use super::super::invite::{InviteOrigin, PreparedV2FounderInviteData, V2FounderInviteRequestData};
use super::*;

impl PreparedV2FounderRecoveredGenesis {
    fn require_first_invite_source(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
        native: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
    ) -> Result<(), SyncError> {
        self.require_original_source(source)?;
        self.selected_member_admission(verifier)
            .map_err(|_| unavailable())?;
        if !self.original.same_original(native)
            || !self
                .seed
                .body
                .group
                .is_designated_committer(&self.seed.body.device)
        {
            return Err(unavailable());
        }
        cut.preflight(native, NativeChatKeyPurpose::JoinInvite)
            .map_err(|_| unavailable())
    }

    /// The original policy for a signed result already held by the first
    /// journal. The caller verifies that covering journal independently.
    pub fn read_first_invite_policy(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
        native: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
    ) -> Result<Vec<u8>, SyncError> {
        self.require_first_invite_source(verifier, source, native, cut)?;
        source.recovered_invite_policy_data()
    }

    /// Retain the original first invite before its first draw. Only an
    /// empty checked journal may start a different operation.
    pub fn prepare_first_invite_data(
        &self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        request: V2FounderInviteRequestData,
        (native, cut): (&NativeChatSourceObservation, &NativeChatPreparedKeyCut),
        (clock, rng): (&dyn Clock, &mut impl CryptoRngCore),
        slot: &mut Option<PreparedV2FounderInviteData>,
    ) -> Result<(), SyncError> {
        request.validate()?;
        self.require_first_invite_source(verifier, source, native, cut)?;
        let prepared = slot.get_or_insert_with(|| {
            PreparedV2FounderInviteData::captured(
                request,
                None,
                InviteOrigin::Genesis(self.seed.observe_original_seed_data()),
                native,
            )
        });
        prepared.require_first_genesis(&self.seed, native)?;
        if prepared.request_data() != request {
            return Err(unavailable());
        }
        prepared.draw_and_encode(clock, rng, || self.seed.body.invite_metadata())?;
        self.require_first_invite_source(verifier, source, native, cut)
    }

    /// The host first covers the exact intent and distinct JoinInvite
    /// attempt before using this native signing edge.
    pub fn sign_first_invite_native(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
        prepared: &mut PreparedV2FounderInviteData,
        (native, cut, ends): (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
    ) -> Result<(), SyncError> {
        self.require_first_invite_source(verifier, source, native, cut)?;
        prepared.require_first_genesis(&self.seed, native)?;
        prepared.sign_retained_device(
            &self.seed.body.device,
            self.seed.data().context.spec_data().signer,
            cut,
            ends,
        )
    }
}
