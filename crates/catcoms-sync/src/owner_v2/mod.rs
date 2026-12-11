//! Actual private V2 source producers, distinct from public replay and mounted Saved authority.
//! No production dispatcher, publisher, root acquisition, archive saver or positive issuer is
//! enabled here. Public codec frames remain DATA until the actual host covers their originals.
mod founder;
#[cfg(not(target_arch = "wasm32"))]
mod recovered_member;
#[cfg(not(target_arch = "wasm32"))]
pub use founder::{
    PreparedV2FounderAddInstall, PreparedV2FounderGovernanceNode, PreparedV2FounderInviteData,
    PreparedV2FounderRecoveredAdd, PreparedV2FounderRecoveredGenesis,
    PreparedV2FounderRemoveInstall, PreparedV2RecoveredAddInstall, RetiredV2FounderAddInstall,
    RetiredV2FounderAddNativeCustody, RetiredV2FounderRemoveInstall, V2FounderAddNativeStage,
    V2FounderAddOutcomeData, V2FounderAddPreparationRefusal, V2FounderAddRequestData,
    V2FounderAddSigning, V2FounderGovernanceNegative, V2FounderInviteRequestData,
    V2FounderRemoveOutcomeData, V2FounderRemoveSigning, V2FounderReviewSignOutcome,
    V2InstalledFounderAddData, V2RecoveredFounderAddSigning, FOUNDER_GOVERNANCE_DATA_BYTES,
    FOUNDER_INVITE_DATA_BYTES, MAX_FOUNDER_ADD_KEY_PACKAGE_BYTES, MAX_FOUNDER_INVITE_LIFETIME_MS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use recovered_member::V2RecoveredFounderMember;
// The live ordered source fence of a joined node: finalized transitions, contest/merge state
// and final-admission custody. Observation and ordering only; it issues no authority.
mod joined_fence;
// Join FACTS of a genuinely joined node, captured at its verified Welcome for the App's
// joined-member source. DATA only: no pin provenance, membership, signing or publication.
mod joined_source;
// Ordinary-member signing seams (founder genesis node and joined ChannelSync). No owner
// certification, Append lane, export or publication is reachable through them.
mod member;
mod member_dependencies;
mod member_envelope;
pub use founder::{
    open_bootstrap_source_data, prepare_v2_genesis_seed, prepare_v2_genesis_seed_native_warm,
    ArchiveSourceRefusal, BootstrapSourceContextData, BootstrapSourceContextSpec,
    BootstrapSourceDataView, BootstrapSourceId, BootstrapSourceRefusal, DetachedV2AppendData,
    DetachedV2CreateData, FounderArchivePreparation, FounderBootstrapPreparation, FounderDataView,
    FounderPrivateSnapshotView, FounderSnapshotDigest, FounderSnapshotLimits, FrozenFounder,
    GenesisArchiveView, OpenedBootstrapSourceData, OriginalV2GenesisSeedObservation,
    PreparedBootstrapSource, PreparedFounder, PreparedUnboundV2GenesisNode, PreparedV2AppendData,
    PreparedV2CreateData, RetainedFounderSigning, ReturnedV2GenesisAttach, UnboundV2GenesisNode,
    UnboundV2GenesisSeed, V2AppendDataView, V2AppendPlanObservation, V2CreateDataView,
    V2CreatePacketId, V2CreateRefusal, V2CreateRequest, V2GenesisRuntimeParts,
    V2GenesisRuntimeRefusal, V2GenesisSeedData, V2GenesisSeedLimits, V2GenesisSourceFields,
    V2UnsignedAppendDataView, APPEND_DATA_BUFFER_BYTES, BOOTSTRAP_SOURCE_NESTED_DATA_INVOICE,
    BOOTSTRAP_SOURCE_OPEN_BUFFER_BYTES, BOOTSTRAP_SOURCE_SEAL_BUFFER_BYTES,
    CREATE_DATA_BUFFER_BYTES, FOUNDER_PRIVATE_INVOICE, GENESIS_ARCHIVE_PRIVATE_INVOICE,
    MAX_BOOTSTRAP_SOURCE_FRAME_BYTES, MAX_BOOTSTRAP_SOURCE_PLAIN_BYTES, MAX_CREATE_ACTION_BYTES,
    MAX_CREATE_CIPHERTEXT_BYTES, MAX_CREATE_ENCRYPTED_PAYLOAD_BYTES, MAX_CREATE_ENVELOPE_BYTES,
    MAX_CREATE_PADDED_BYTES, RETAINED_FOUNDER_SIGNING_INVOICE, V2_GENESIS_SEED_METADATA_BYTES,
};
#[cfg(test)]
pub(crate) use joined_fence::faults as joined_fence_faults;
pub(crate) use joined_fence::{JoinedFenceNode, V2JoinedPublicationFence, V2MergeResult};
pub use joined_fence::{
    V2AppliedTransition, V2JoinedFenceAdmission, V2JoinedFenceObservation, V2JoinedFenceRefusal,
    V2JoinedFenceTerminal, V2JoinedSourceFence, V2TransitionDelta, V2_JOINED_TRANSITION_CAPACITY,
};
pub(crate) use joined_source::JoinFactsSlot;
pub use joined_source::V2JoinFacts;
pub use member::{V2MemberDraftInputs, V2MemberSignRefusal};
pub use member_dependencies::archive_history::{
    OpenedV2ArchiveHistoryRequest, PreparedV2ArchiveHistoryRequest, V2ArchiveHistoryCursor,
    V2ArchiveHistoryPage, V2_ARCHIVE_HISTORY_PAGE_SIZE,
};
pub use member_dependencies::author_copy::{
    AuthorCopyEndpoint, OpenedAuthorCopyRequest, PreparedAuthorCopyRequest, VerifiedAuthorCopy,
};
pub(crate) use member_dependencies::discovery::DiscoveryEndpoint;
pub use member_dependencies::discovery::{
    DiscoveredV2Member, OpenedV2MemberDiscovery, PreparedV2MemberDiscovery,
};
pub use member_dependencies::file_page::{
    OpenedWorkspaceFilePage, PreparedWorkspaceFilePage, WorkspaceFilePage, WorkspaceFileWindow,
    WorkspacePeerResponder, WORKSPACE_PAGE_BYTES,
};
pub use member_dependencies::history::{
    OpenedV2MemberHistoryRequest, PreparedV2MemberHistoryRequest, V2JoinedMemberHistoryAccess,
    V2MemberHistoryCursor, V2MemberHistoryEntry, V2MemberHistoryPage, V2_MEMBER_HISTORY_PAGE_SPAN,
};
pub use member_dependencies::removed_review::{
    OpenedV2RemovedReviewRequest, PreparedV2RemovedReviewRequest, V2RemovedReviewOriginal,
    V2RemovedReviewPage, V2RemovedReviewQuery, V2RemovedReviewTarget,
};
pub(crate) use member_dependencies::require_live_relay_author;
pub(crate) use member_dependencies::review_delivery::ReviewEndpoint;
pub use member_dependencies::review_delivery::{
    OpenedV2ReviewDelivery, PreparedV2ReviewDelivery, V2ReviewDeliveryData, REVIEW_STREAM_CARRIER,
};
pub use member_dependencies::studio_page::{
    OpenedWorkspaceStudioQuery, PreparedWorkspaceStudioPage, WorkspaceStudioPage,
    WorkspaceStudioPixel, WorkspaceStudioPull,
};
pub use member_dependencies::{
    OpenedV2MemberDependencyRequest, PreparedV2MemberDependencyRequest,
    V2FounderMemberDependencyAccess, V2MemberDependencyRoute, MAX_V2_DEPENDENCY_REPLY_BYTES,
    MAX_V2_DEPENDENCY_REQUEST_BYTES,
};
pub(crate) use member_envelope::workspace_route;
pub(crate) use member_envelope::MemberTransportFence;
pub use member_envelope::{
    open_v2_member_envelope_data, seal_v2_member_envelope_data, v2_member_envelope_topic_data,
    workspace_topic, OpenedV2MemberEnvelopeData, PreparedV2MemberSubmission,
    SelectedV2MemberEnvelope, SubscriptionRoute, V2MemberEnvelopeScopeData,
    V2MemberPublicationObservation, MAX_V2_MEMBER_TRANSPORT_BYTES,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const V2_JOIN_ROUTING_DOMAIN: &[u8] = b"mewtual/chat/join-routing-plain/v2\0";
