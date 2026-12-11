//! Encrypted CRDT replication engine (Phase 4); the data plane.
//!
//! Every channel, wiki page, status feed and calendar is an [`doc::EncryptedDoc`]:
//! an automerge document plus an append-only log of inner-signed operations. The
//! design-review fixes that live here:
//!
//! - **Inner per-op signatures** ([`op::SignedOp`]); authorship is verified
//!   independently of transport encryption, so re-sealed history cannot be forged.
//! - **Snapshot/log catch-up re-sealed under the current epoch**; a latecomer
//!   converges without ever holding old epoch keys, preserving forward secrecy.
//! - **Per-document keys from the MLS epoch exporter**; confidentiality and
//!   access control come from group membership; no separate ACL is trusted.
//!
//! Out-of-order delivery, de-duplication and concurrent merge are handled by
//! automerge's change DAG; this layer adds authentication, encryption and the
//! signed-op log.
//!
//! Deferred to the mesh phase (where partitions can be simulated): the
//! proposal/commit linearization of MLS membership changes and the anti-entropy
//! sync protocol over the network.

pub mod authority;
mod bounded_change;
mod catchup_index;
pub mod chat;
pub mod checkpoint;
pub mod doc;
pub mod document_fields;
pub mod epoch;
pub mod history_inspection;
pub mod member_profile;
pub mod op;
pub mod registry;
pub mod registry_epoch;
pub mod studio;
/// Documents from the original workspace that can be mounted on a V2 group.
/// Keep the list closed; channel chat and registry records have different
/// authorization, wire and persistence rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceDocument {
    Wiki,
    Calendar,
    Announcements,
    Files,
    Profiles,
}
impl WorkspaceDocument {
    /// A peer cannot use the workspace subscription to request chat, governance or Studio keys.
    pub const REPLICATED: [Self; 4] =
        [Self::Wiki, Self::Calendar, Self::Announcements, Self::Files];

    /// Profiles use replaceable signed records on the same mesh as the four CRDT journals.
    pub const ON_MESH: [Self; 5] = [
        Self::Wiki,
        Self::Calendar,
        Self::Announcements,
        Self::Files,
        Self::Profiles,
    ];

    /// Index into per-document delivery cursors and paid journal caches.
    pub fn index(self) -> usize {
        match self {
            Self::Wiki => 0,
            Self::Calendar => 1,
            Self::Announcements => 2,
            Self::Files => 3,
            Self::Profiles => 4,
        }
    }

    pub fn from_doc_type(doc_type: catcoms_wire::DocType) -> Option<Self> {
        Self::REPLICATED
            .into_iter()
            .find(|kind| kind.doc_type() == doc_type)
    }

    pub fn doc_type(self) -> catcoms_wire::DocType {
        match self {
            Self::Files => catcoms_wire::DocType::FileIndex,
            Self::Profiles => catcoms_wire::DocType::Profile,
            Self::Wiki => catcoms_wire::DocType::Wiki,
            Self::Announcements => catcoms_wire::DocType::Status,
            Self::Calendar => catcoms_wire::DocType::Calendar,
        }
    }
    pub fn origin(self, group: &[u8], profile: &[u8; 32]) -> String {
        match self {
            Self::Wiki => wiki::workspace_origin(group, profile),
            kind => {
                let domain = match kind {
                    Self::Calendar => "mewtual/workspace/calendar/origin/v1",
                    Self::Announcements => "mewtual/workspace/announcements/origin/v1",
                    Self::Files => "mewtual/workspace/file-index/origin/v1",
                    Self::Profiles => "mewtual/workspace/server-profile/origin/v1",
                    Self::Wiki => unreachable!(),
                };
                let mut hash = blake3::Hasher::new_derive_key(domain);
                hash.update(profile)
                    .update(group)
                    .finalize()
                    .to_hex()
                    .to_string()
            }
        }
    }
}

pub mod announcements;
pub mod calendar;
pub mod file_index;
pub mod wiki;

use thiserror::Error;

pub use authority::{CapturedOwnerAuthority, OwnerAuthority};
pub use checkpoint::{CheckpointOrigin, CheckpointSeed, VerifiedCheckpoint, MAX_CHECKPOINT_BYTES};
pub use doc::{AppliedOp, EncryptedDoc, MAX_DELIVERY_TARGETS};
pub use doc::{AuthenticatedEdit, WikiReviewClock, WitnessedWorkspaceEdit};
pub use doc::{
    MemberCalendarEdit, MemberFileFields, MemberPost, MemberReaction, ReactionFields,
    VerifiedFounderWorkspace, VerifiedMemberFile,
};
pub use doc::{MemberWikiSave, WikiBodyFields, MAX_WORKSPACE_BODY_BYTES};
pub use epoch::{
    conflicting_receipt_pair, epoch_id, epoch_zero_id, tenure_id, Admission, AdmittedOperation,
    CloseRecord, ClosureStats, DomainOp, EpochGate, EpochPhase, InheritedCheckpoint, IntentLedger,
    JournalRepairEffect, LocalIntent, LogicalDocument, OwnerReceiptJournal, Receipt, ReceiptBook,
    ReceiptHeadProof, ReceiptIngest, ReceiptRepair, ReceiptRepairIngest, ReceiptRepairPlan,
    RecoveryConflict, RecoveryConflictValue, RecoveryElement, RecoveryReason, RecoverySlots,
    RecoverySnapshot, RecoveryTombstone, RecoveryTransition, RepairDisposition, RepairHold,
    SourceRepairOutcome, SourceRepairState, VerifiedReceipt,
};
pub use op::{SealedOp, SignedOp};

/// Decode a bounded observer projection of an already parsed/authenticated legacy change. Raw
/// bytes, action count and expanded RLE cells/predecessors/strings are capped BEFORE expansion.
/// This does not change historical operation admission; callers must close their ephemeral
/// authority on refusal and must never use this as an alternate signature/semantic validator.
pub fn decode_change_projection(
    change: &automerge::Change,
) -> Result<automerge::ExpandedChange, ReplError> {
    if change.raw_bytes().len() > 64 * 1024 || change.len() > 512 {
        return Err(ReplError::EpochBound);
    }
    bounded_change::check_projection(change.raw_bytes(), 512)?;
    Ok(change.decode())
}

/// Errors from the replication engine.
#[derive(Debug, Error)]
pub enum ReplError {
    /// An error from the MLS layer (e.g. deriving the channel key).
    #[error(transparent)]
    Mls(#[from] catcoms_mls::MlsError),
    /// An error sealing/opening (wrong key or tampered ciphertext).
    #[error(transparent)]
    Keystore(#[from] catcoms_crypto::KeystoreError),
    /// An op's inner signature did not verify.
    #[error("op signature is invalid")]
    BadSignature,
    /// A legacy change tried to use another device's modern 32-byte Automerge writer namespace.
    /// Old implementation-generated actors remain compatible; see the admission rule in `doc`.
    #[error("op writer does not match its signed author")]
    ActorMismatch,
    /// An op was for a different document than the one ingesting it.
    #[error("op is for a different document")]
    WrongDocument,
    /// An op was sealed under an epoch whose key is not available (needs catch-up).
    #[error("op sealed under unavailable epoch {0}")]
    EpochUnavailable(u64),
    /// The automerge document rejected a change.
    #[error("automerge error: {0}")]
    Automerge(String),
    /// A local edit produced no change to sign.
    #[error("local edit produced no change")]
    NoChange,
    /// An op or sealed op was malformed.
    #[error("malformed op")]
    Malformed,
    /// An epoch-close record exceeded a hard pre-parse or semantic bound.
    #[error("epoch-close record exceeds its bound")]
    EpochBound,
    /// An epoch-close record was for another server or logical document.
    #[error("epoch-close record has the wrong scope")]
    EpochScope,
    /// An epoch-close signature or signer authority check failed.
    #[error("epoch-close signature or authority is invalid")]
    EpochAuthority,
    /// An operation targeted an epoch that is already closing or settled.
    #[error("epoch does not accept operations")]
    EpochClosed,
    /// A receipt conflicts with already-persisted owner or peer state.
    #[error("conflicting epoch-close receipt")]
    ReceiptConflict,
    /// The current owner's tenure has consumed every non-zero repair sequence.
    #[error("repair sequence exhausted for this owner tenure")]
    RepairSequenceExhausted,
    /// A recovery transition is already waiting in the one staged slot.
    #[error("recovery staging slot is occupied")]
    RecoveryPending,
    /// A device reused one domain-operation nonce with different canonical bytes.
    #[error("domain-operation nonce was reused with conflicting bytes")]
    IntentConflict,
}
