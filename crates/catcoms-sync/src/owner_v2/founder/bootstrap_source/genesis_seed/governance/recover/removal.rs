//! Remove on the original paid SDK restored for a governed founder.
use super::super::removal::{RemovalLiveParent, RemoveDestination};
use super::*;
use crate::owner_v2::V2MemberSignRefusal;
use catcoms_replication::chat::{
    owner_header::OwnerBodyId, V2GeneralCandidate, V2GeneralPrefixVerifier, V2LiveMemberObservation,
};
use catcoms_rt::{NativeChatKeyEnds, NativeChatPreparedKeyCut, NativeChatSourceObservation};

impl PreparedV2FounderRecoveredAdd {
    /// Retained plan, unsigned outcome and temporary install metadata used
    /// by the same Remove primitive as the warm founder. The host pays this
    /// while it holds the owning transaction, before asking for a plan.
    pub const fn recovered_removal_metadata_bytes() -> usize {
        super::super::removal::METADATA_BYTES
    }

    /// Release a plan whose physical writer did not enter its intent. Sync
    /// also refuses to release any plan that reached either key primitive.
    pub fn discard_unentered_recovered_removal(&mut self) -> bool {
        if self
            .removal
            .as_ref()
            .is_some_and(|pending| !pending.has_no_key_attempt())
        {
            return false;
        }
        drop(self.removal.take());
        true
    }

    fn require_removal_parent(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
        original: &NativeChatSourceObservation,
    ) -> Result<V2LiveMemberObservation, SyncError> {
        self.bound_member(verifier)?;
        if self.pending.is_some()
            || self.source != source.source_id_data()
            || !self.group.is_designated_committer(&self.device)
            || !self
                .native_origin
                .as_ref()
                .is_some_and(|bound| bound.same_original(original))
        {
            return Err(unavailable());
        }
        verifier
            .observe_live_member(self.founder)
            .map_err(|_| unavailable())
    }

    /// Freeze one exact target before entering any private SDK work. Root
    /// separately proves the physical parent and covers the Remove intent.
    pub fn prepare_recovered_removal(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        admission: OwnerBodyId,
        original: &NativeChatSourceObservation,
        member_cut: &NativeChatPreparedKeyCut,
    ) -> Result<(), SyncError> {
        self.bind_native_member_source(verifier, original, member_cut)
            .map_err(|_: V2MemberSignRefusal| unavailable())?;
        self.require_removal_parent(verifier, source, original)?;
        if let Some(pending) = self.removal.as_deref() {
            return pending.require_original(self.expected, admission, original);
        }
        self.removal = Some(PendingRemoval::new(
            verifier,
            self.expected,
            admission,
            original.clone(),
        )?);
        Ok(())
    }

    /// Enter the original Remove SDK cut only after Root covers its exact
    /// intent and SDK entry. Retrying can only complete this same candidate.
    pub fn execute_recovered_removal_native(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        admission: OwnerBodyId,
        payment: &mut Option<TextCurrentAddAdmission>,
        (original, cut, ends): (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
    ) -> Result<(), SyncError> {
        self.require_removal_parent(verifier, source, original)?;
        let pending = self.removal.as_deref_mut().ok_or_else(unavailable)?;
        pending.require_original(self.expected, admission, original)?;
        pending.execute(
            verifier,
            (&self.device, &self.group),
            (original, cut, ends),
            payment,
        )
    }

    pub fn recovered_removal_outcome(&self) -> Result<V2FounderRemoveOutcomeData<'_>, SyncError> {
        self.removal.as_deref().ok_or_else(unavailable)?.outcome()
    }

    /// Borrow a Header signer for the separately covered signing attempt.
    pub fn recovered_removal_signing(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        original: &NativeChatSourceObservation,
    ) -> Result<V2FounderRemoveSigning<'_>, SyncError> {
        let selected = self.require_removal_parent(verifier, source, original)?;
        Ok(self
            .removal
            .as_deref_mut()
            .ok_or_else(unavailable)?
            .signing(
                &self.device,
                self.signer,
                RemovalLiveParent::Recovered(selected),
            ))
    }

    pub fn materialize_recovered_removal(&mut self) -> Result<(), SyncError> {
        self.removal
            .as_deref_mut()
            .ok_or_else(unavailable)?
            .materialize_header()
            .map(drop)
    }

    pub fn recovered_removal_header(&self) -> Result<&SignedOwnerHeader, SyncError> {
        self.removal
            .as_deref()
            .and_then(PendingRemoval::signed_header)
            .ok_or_else(unavailable)
    }

    pub fn derive_recovered_removal_selection(
        &self,
        (verifier, source): (&mut V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        original: &NativeChatSourceObservation,
    ) -> Result<V2GeneralCandidate, SyncError> {
        self.require_removal_parent(verifier, source, original)?;
        self.removal
            .as_deref()
            .ok_or_else(unavailable)?
            .derive_selection(verifier)
    }

    /// Lend the already prepared SDK replacement and corresponding live
    /// Core parent. Only the host's selected covered Head permits install.
    pub fn prepare_recovered_removal_install(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        original: &NativeChatSourceObservation,
    ) -> Result<PreparedV2FounderRemoveInstall<'_>, SyncError> {
        let selected = self.require_removal_parent(verifier, source, original)?;
        self.removal
            .as_deref_mut()
            .ok_or_else(unavailable)?
            .prepare_install(
                (&mut self.device, &mut self.group),
                RemovalLiveParent::Recovered(selected),
                RemoveDestination::Recovered(&mut self.expected),
                self.member.as_ref().ok_or_else(unavailable)?,
            )
    }

    pub fn take_retired_recovered_removal(
        &mut self,
    ) -> Result<RetiredV2FounderRemoveInstall, SyncError> {
        PendingRemoval::take_retired(&mut self.removal)
    }
}
