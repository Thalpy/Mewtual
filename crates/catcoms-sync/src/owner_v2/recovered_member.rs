//! The ordinary save lane can borrow either recovered founder selection.
use super::{
    PreparedV2FounderRecoveredAdd, PreparedV2FounderRecoveredGenesis, V2MemberDraftInputs,
    V2MemberSignRefusal,
};
use catcoms_replication::chat::{
    ActionDraft, V2AuthenticatedAdmission, V2GeneralPrefixVerifier, V2OrdinarySigningGuard,
    V2OrdinarySigningPlan,
};
use catcoms_rt::{
    Clock, CryptoRngCore, NativeChatKeyEnds, NativeChatPreparedKeyCut, NativeChatSourceObservation,
};

/// A checked caller still supplies the original native source and current
/// verifier. This borrowed selection does not grant control of either SDK.
#[derive(Clone, Copy, Debug)]
pub enum V2RecoveredFounderMember<'a> {
    Genesis(&'a PreparedV2FounderRecoveredGenesis),
    Governed(&'a PreparedV2FounderRecoveredAdd),
}

impl V2RecoveredFounderMember<'_> {
    pub fn selected_member_admission(
        &self,
        verifier: &V2GeneralPrefixVerifier,
    ) -> Result<&V2AuthenticatedAdmission, V2MemberSignRefusal> {
        match self {
            Self::Genesis(sdk) => sdk.selected_member_admission(verifier),
            Self::Governed(sdk) => sdk.selected_member_admission(verifier),
        }
    }

    pub fn require_member_save_plan_cached(
        &self,
        plan: &V2OrdinarySigningPlan,
    ) -> Result<(), V2MemberSignRefusal> {
        match self {
            Self::Genesis(sdk) => sdk.require_member_save_plan_cached(plan),
            Self::Governed(sdk) => sdk.require_member_save_plan_cached(plan),
        }
    }

    pub fn member_signer_data(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        original: &NativeChatSourceObservation,
        cut: &NativeChatPreparedKeyCut,
    ) -> Result<[u8; 32], V2MemberSignRefusal> {
        match self {
            Self::Genesis(sdk) => sdk.member_signer_data(verifier, original, cut),
            Self::Governed(sdk) => sdk.member_signer_data(verifier, original, cut),
        }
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
        match self {
            Self::Genesis(sdk) => {
                sdk.draw_member_draft_inputs(verifier, original, cut, inputs, clock, rng)
            }
            Self::Governed(sdk) => {
                sdk.draw_member_draft_inputs(verifier, original, cut, inputs, clock, rng)
            }
        }
    }

    pub fn sign_member_action_native<'a>(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        inputs: &V2MemberDraftInputs,
        draft: &'a ActionDraft,
        plan: &'a mut V2OrdinarySigningPlan,
        keys: (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
    ) -> Result<V2OrdinarySigningGuard<'a>, V2MemberSignRefusal> {
        match self {
            Self::Genesis(sdk) => {
                sdk.sign_member_action_native(verifier, inputs, draft, plan, keys)
            }
            Self::Governed(sdk) => {
                sdk.sign_member_action_native(verifier, inputs, draft, plan, keys)
            }
        }
    }
}
