//! Operational text persistence DATA and immutable candidates.
//!
//! Declared with the paired original Current, resource and first-promotion work consumers.
//! A decoder or sealed candidate here supplies no selection, scratch disposal, deletion,
//! signing or cold-resume permission. Ordinary posting and later-head recovery are separate.

mod accepted_query;
mod archive;
mod artifacts;
mod capture;
mod common;
mod context;
mod control;
mod head;
mod index;
mod invite_context;
mod io;
mod ordinary_data;
pub(in crate::store::persistence) mod private_index;
mod promotion;
mod query;
mod records;
mod request;
mod resources;
mod retain;
mod retirement;
mod sdk_admission;
mod transaction;
mod wal;
mod workspace;

#[cfg(all(test, any(windows, target_os = "linux")))]
thread_local! {
    // Fault cut after actual cold Welcome packing, before the immutable files
    // are compared with the authenticated predecessor digests one last time.
    pub(in crate::store) static BEFORE_PACKED_GOVERNING_REPLY_RECHECK: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
}

pub(in crate::store) use accepted_query::{
    CapturedV2TextAcceptedQuery, OriginalV2TextAcceptedQueryObservation,
    PreparedV2TextAcceptedQuery, V2TextAcceptedQueryCaptureClaim, V2TextAcceptedQueryReaderClaim,
    V2TextAcceptedQueryResources, V2TextAcceptedQueryResultData,
};
#[cfg(all(test, windows))]
pub(in crate::store) use archive::TextArchiveData;
#[cfg(all(test, windows))]
pub(in crate::store) use artifacts::TextArtifactRoleData;
pub(in crate::store) use capture::{PreparedV2TextParentCapture, SelectedV2TextHead};
pub(in crate::store) use capture::{V2TextFounderAnchorData, V2_TEXT_FOUNDER_ANCHOR_LAYOUT_BYTES};
pub(in crate::store::persistence) use common::TextContextIdData;
pub(in crate::store) use common::{
    TextHeadIdData, TextRetirementPlanIdData, TextTransactionIdData,
};
pub(in crate::store) use context::TextContextData;
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) use control::governed_add::held::{
    GovernedAddHeaderRecoveryState, GovernedAddRecoveryState, GovernedAddWelcomeRecoveryState,
    HeldGovernedAddFence,
};
pub(in crate::store) use control::governed_add::held::{
    PreparedColdGovernedAdd, PreparedColdGovernedRemove, PreparedGovernedAddFence,
    PreparedGovernedRemoveFence,
};
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) use control::governed_add::HeldGovernedArchiveRead;
pub(in crate::store) use control::governed_add::{
    ColdAddParent, ColdInviteParent, HeldColdFounderAdd, HeldColdFounderGenesis,
};
pub(in crate::store) use head::{TextPendingData, TextRootData};
pub(in crate::store) use invite_context::invite_base_context;
#[cfg(all(test, windows))]
pub(in crate::store) use ordinary_data::{
    encode_unsigned_intent_data, TextUnsignedIntentBindingsData, TextUnsignedIntentFrameData,
    TEXT_TRANSACTION_METADATA_FEE,
};
pub(in crate::store) use ordinary_data::{
    OriginalV2RetainObservation, PreparedV2RetainData, PreparedV2RetainOriginalCustody,
    V2TextTransactionMetadataResources,
};
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) use promotion::V2TextPromotionTestCut;
pub(in crate::store) use promotion::{
    CapturedV2TextPromotionScratch, CapturedV2TextPromotionSeedRepair,
    OriginalV2TextPromotionObservation, PreparedV2TextPromotion, PreparedV2TextPromotionCapture,
    PreparedV2TextPromotionScratch, PreparedV2TextPromotionSeedRepair,
    ReadyV2TextPromotionSelection, SavedV2TextPromotion, V2TextPromotionRecoveryClassData,
    V2TextPromotionRecoveryResources, V2TextQuotaPolicy,
};
pub(in crate::store) use query::{
    CapturedV2TextTokenQuery, OriginalV2TextTokenQueryObservation, PreparedV2TextTokenQuery,
    V2TextTokenQueryCaptureClaim, V2TextTokenQueryReaderClaim, V2TextTokenQueryResources,
};
pub(in crate::store) use request::TextRequestDigestData;
#[cfg(all(test, windows))]
pub(in crate::store) use request::TextTokenKeyData;
pub(in crate::store) use resources::V2TextReadResources;
pub(in crate::store) use sdk_admission::prepare_sdk_admission;
#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextRetainTestCut;
pub(in crate::store) use transaction::V2_TEXT_RETAIN_ROOT_PHASE_BYTES;
pub(in crate::store) use transaction::{
    OriginalV2TextRetainTransactionObservation, PreparedV2TextRetainTransaction,
    ReadyV2TextRetainSelection,
};
pub(in crate::store) use workspace::{
    CapturedV2TextWorkspace, PreparedV2TextWorkspaceCapture, ReadyV2TextWorkspaceClear,
    V2TextWorkspaceCaptureClaim,
};

#[cfg(all(test, windows))]
pub(in crate::store) use retirement::{
    RetirementCarryData, RetirementEntryData, RetirementKindData,
};
#[cfg(all(test, windows))]
pub(in crate::store) use wal::{TextWalFrameData, TextWorkWalCleanupData};

#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextRetainRecoveryTestCut;
pub(in crate::store) use transaction::{
    CapturedV2TextRetainRecovery, OriginalV2TextRetainRecoveryObservation,
    PreparedV2TextRetainRecovery, ReadyV2TextRetainRepair, ReadyV2TextRetainScratch,
    V2TextRetainRecoveryCaptureClaim, V2TextRetainStageFence, V2TextRetainWarmRecoveryClassData,
};

#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextIntentTestCut;
pub(in crate::store) use transaction::{
    OriginalV2TextUnsignedIntentObservation, PreparedV2TextUnsignedIntent,
    ReadyV2TextUnsignedIntentSelection, SavedV2UnsignedAppendIntent,
};

#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextRawSignatureTestCut;
pub(in crate::store) use transaction::{
    OriginalV2TextRawSignatureObservation, PreparedV2TextRawSignature,
    ReadyV2TextRawSignatureSelection, SavedV2RawAppendSignature,
};

#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextAcceptedCreateTestCut;
pub(in crate::store) use transaction::{
    OriginalV2TextAcceptedCreateObservation, PreparedV2TextAcceptedCreate,
    ReadyV2TextAcceptedCreateSelection, SavedV2AcceptedCreate,
};

pub(in crate::store) use transaction::V2TextRetirementRootsClaim;

#[cfg(all(test, windows))]
pub(in crate::store) use transaction::V2TextRetirementTestCut;
pub(in crate::store) use transaction::{
    ReadyV2TextRetirementCompletion, SavedV2TextRetirementCompletion,
};

pub(in crate::store) use transaction::CompletedV2TextRetirementSourceData;

mod completed_workspace;
pub(in crate::store) use completed_workspace::{
    CapturedV2TextCompletedWorkspace, OriginalV2TextCompletedWorkspaceObservation,
    PreparedV2TextCompletedWorkspaceCapture, ReadyV2TextCompletedWorkspace,
    V2TextCompletedWorkspaceCaptureClaim,
};
