//! Ordinary authoring for the original closed founder at epoch zero.
use super::*;
use crate::owner_v2::member::{sign_admitted_with_device_native, NativeMemberSigning};
use crate::owner_v2::{
    MemberTransportFence, V2MemberDraftInputs, V2MemberPublicationObservation, V2MemberSignRefusal,
};
use catcoms_replication::chat::{
    ActionDraft, V2AuthenticatedAdmission, V2GeneralPrefixVerifier, V2OrdinarySigningGuard,
    V2OrdinarySigningPlan,
};
use catcoms_rt::{
    NativeChatKeyEnds, NativeChatKeyPurpose, NativeChatPreparedKeyCut, NativeChatSourceObservation,
    RequestCancellation,
};

mod invite;

catcoms_rt::redacted_debug! {
    PreparedV2FounderRecoveredGenesis;
}

/// The original restored genesis graph bound to the selected founder
/// Admission and a native source. Its operations check the selected
/// epoch-zero graph and the native authorization for their own key purpose.
pub struct PreparedV2FounderRecoveredGenesis {
    pub(super) first_add: Option<Box<governance::PendingAdd>>,
    pub(super) first_installed: Option<governance::V2InstalledFounderAddData>,
    pub(super) member: V2AuthenticatedAdmission,
    pub(super) original: NativeChatSourceObservation,
    pub(super) seed: UnboundV2GenesisSeed,
}

impl PreparedV2FounderRecoveredGenesis {
    pub fn save_workspace_wiki(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        doc: Option<&mut catcoms_replication::EncryptedDoc>,
        edit: crate::workspace_wiki::WorkspaceEdit<'_>,
        keys: crate::workspace_wiki::WikiKeyEntry<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::workspace_wiki::WikiSaveResult, SyncError> {
        self.selected_member_admission(verifier)
            .map_err(|_| unavailable())?;
        if self.first_add.is_some()
            || self.first_installed.is_some()
            || !self.original.same_original(keys.0)
        {
            return Err(unavailable());
        }
        edit.apply(
            doc,
            (
                &self.seed.body.device,
                &self.seed.body.group,
                verifier.replay_data().profile().id().as_bytes(),
            ),
            Some(&self.seed.body.metadata._file_wrap_key),
            None,
            Some(verifier.replay_data()),
            keys,
            rng,
        )
    }
    /// Bind only after the owning host proves its physical promoted genesis,
    /// the still-installed native source, and the absence of an entered Add.
    /// Refusal leaves the original closed graph available to that host.
    pub fn bind(
        seed: UnboundV2GenesisSeed,
        verifier: &V2GeneralPrefixVerifier,
        original: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
    ) -> Result<Self, (UnboundV2GenesisSeed, V2MemberSignRefusal)> {
        let member = match selected_genesis_member(&seed, verifier) {
            Ok(member) => member,
            Err(refusal) => return Err((seed, refusal)),
        };
        if let Err(refusal) = cut.preflight(original, NativeChatKeyPurpose::MemberAction) {
            return Err((seed, V2MemberSignRefusal::Native(refusal)));
        }
        Ok(Self {
            first_add: None,
            first_installed: None,
            member,
            original: original.clone(),
            seed,
        })
    }

    pub fn require_original_source(
        &self,
        source: &OpenedBootstrapSourceData,
    ) -> Result<OwnerHeaderId, SyncError> {
        self.seed.check_opened_source_data(source)?;
        Ok(self.seed.data().header.id())
    }

    pub fn selected_member_admission(
        &self,
        verifier: &V2GeneralPrefixVerifier,
    ) -> Result<&V2AuthenticatedAdmission, V2MemberSignRefusal> {
        let selected = selected_genesis_member(&self.seed, verifier)?;
        self.member
            .same_original(&selected)
            .then_some(&self.member)
            .ok_or(V2MemberSignRefusal::Source)
    }

    pub fn require_member_save_plan_cached(
        &self,
        plan: &V2OrdinarySigningPlan,
    ) -> Result<(), V2MemberSignRefusal> {
        plan.require_original_selected_admission(&self.member)
            .map_err(|_| V2MemberSignRefusal::Source)
    }

    pub fn member_signer_data(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        original: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
    ) -> Result<[u8; 32], V2MemberSignRefusal> {
        self.selected_member_admission(verifier)?;
        if !self.original.same_original(original) {
            return Err(V2MemberSignRefusal::Source);
        }
        cut.preflight(original, NativeChatKeyPurpose::MemberAction)
            .map_err(V2MemberSignRefusal::Native)?;
        Ok(self.seed.data().context.spec_data().signer)
    }

    pub fn draw_member_draft_inputs(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        original: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
        inputs: &mut V2MemberDraftInputs,
        clock: &dyn Clock,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(u64, [u8; 16]), V2MemberSignRefusal> {
        self.member_signer_data(verifier, original, cut)?;
        inputs.bind_recovered_founder_origin(&self.seed.body.identity)?;
        if inputs.enter_clock()? {
            inputs.cache_time(clock.now_ms());
        }
        self.member_signer_data(verifier, original, cut)?;
        if inputs.enter_nonce()? {
            let mut nonce = [0; 16];
            rng.fill_bytes(&mut nonce);
            inputs.cache_nonce(nonce);
        }
        self.member_signer_data(verifier, original, cut)?;
        inputs.drawn()
    }

    pub fn sign_member_action_native<'a>(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        inputs: &V2MemberDraftInputs,
        draft: &'a ActionDraft,
        plan: &'a mut V2OrdinarySigningPlan,
        (original, cut, ends): (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
    ) -> Result<V2OrdinarySigningGuard<'a>, V2MemberSignRefusal> {
        let signer = self.member_signer_data(verifier, original, cut)?;
        inputs.require_recovered_founder_origin(&self.seed.body.identity)?;
        self.require_member_save_plan_cached(plan)?;
        let guard = plan
            .admit_signing(draft, &signer)
            .map_err(|_| V2MemberSignRefusal::Source)?;
        sign_admitted_with_device_native(
            &self.seed.body.device,
            inputs,
            guard,
            NativeMemberSigning {
                original,
                cut,
                ends,
            },
        )
    }

    /// This selected lifetime is also used by the ordinary save lane.
    /// The observation itself cannot construct a publication.
    pub fn observe_member_save(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        mount: RequestCancellation,
    ) -> Result<V2MemberPublicationObservation, V2MemberSignRefusal> {
        let member = self.selected_member_admission(verifier)?;
        if mount.is_cancelled() {
            return Err(V2MemberSignRefusal::Source);
        }
        Ok(V2MemberPublicationObservation {
            member: verifier
                .observe_live_member(member.admission_data().admission_id())
                .map_err(|_| V2MemberSignRefusal::Source)?,
            fence: MemberTransportFence::Founder {
                seed: Arc::downgrade(&self.seed.body.identity),
                scope: mount,
            },
        })
    }
}

fn selected_genesis_member(
    seed: &UnboundV2GenesisSeed,
    verifier: &V2GeneralPrefixVerifier,
) -> Result<V2AuthenticatedAdmission, V2MemberSignRefusal> {
    let data = seed.data();
    let context = data.context.spec_data();
    let replay = verifier.replay_data();
    let member = verifier
        .admission(data.admission.admission_id())
        .map_err(|_| V2MemberSignRefusal::Source)?;
    let group = &seed.body.group;
    if replay.header().id() != data.header.id()
        || replay.header().spec().state != data.header.spec().state
        || replay.profile().id() != data.profile.id()
        || replay.profile().spec().group != context.group
        || replay.profile().spec().founder != context.signer
        || replay.mls_epoch_data() != 0
        || member.admission_data().spec().subject != context.signer
        || !member.is_open_data()
        || !group.is_active()
        || group.group_id_ref() != context.group
        || group.epoch() != 0
        || !group.has_local_signer(&context.signer)
        || !seed
            .body
            .device
            .retained_ed25519_key_matches(&context.signer)
    {
        return Err(V2MemberSignRefusal::Source);
    }
    Ok(member)
}
