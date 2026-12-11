//! General V2 ordinary authority, independently of owner certification availability.
//!
//! The caller's ORIGINAL mounted pin and selected-save proof supply the explicit HOST
//! expectations. Signed replay authenticates the complete governing prefix; it does not
//! turn downloaded self-signatures, an MLS roster, or negative lifetime owners into trust.
//! Ordinary actions need no new owner signature after their exact Admission is authenticated.
//! Native source selection, durable fork escrow and cold complete-prefix repair remain host
//! obligations. This separate implementation does not relax the Founder-only verifier.
use super::*;
use crate::chat::acceptance_tree::{verify_inclusion, TreeContext, TreeHash, TreeTip};
use crate::chat::authority::SemanticConstraint;
use crate::chat::owner_bodies::AcceptanceRecord;
use crate::chat::owner_header::{OwnerHeaderId, SignedOwnerHeader};
use crate::chat::owner_profile::AdmissionBody;
use crate::chat::owner_state::transition::{FrozenCutData, ReplayBody, ReplayMath, StepData};
use std::collections::BTreeSet;

// None of these diagnostic implementations expose action bodies, roster/key material,
// scope identities or contradiction payloads. Callers use explicit immutable DATA loans.
macro_rules! redacted_debug {
    ($($name:ty),+ $(,)?) => { $(impl std::fmt::Debug for $name {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct(stringify!($name)).finish_non_exhaustive()
        }
    })+ };
}
mod late_review;
mod ordinary;
mod selected_history;
mod signing;
pub use late_review::{
    V2CheckedReviewedCreate, V2RemovedCreateEvidence, V2RemovedCreateRecord, V2ReviewedCreateCheck,
    MAX_REMOVED_CREATE_RECORD_BYTES,
};
pub use ordinary::{
    V2GeneralAcceptanceSource, V2LocalArchiveOriginal, V2OrdinaryDependency,
    V2OrdinaryReceiveStatus,
};
pub use selected_history::{
    V2ArchivedHeaderRefusal, V2PreparedSelectedHistoryData, V2SelectedHistoryHashData,
    V2SelectedHistoryNodeData, V2SelectedHistoryTipData, V2SelectedParentProof,
    MAX_SELECTED_HISTORY_PROOF_HASHES,
};
pub use signing::{
    OriginalV2OrdinarySigningPlanObservation, V2OrdinaryKeyCall, V2OrdinarySigningGuard,
    V2OrdinarySigningPlan,
};

const MAX_ADMISSIONS: usize = crate::chat::owner_profile::MAX_CURRENT_MEMBERS as usize;

/// Independent original HOST trust decision, never inferred from a candidate Profile.
pub struct V2GeneralExpectation(V2FounderExpectation);
impl V2GeneralExpectation {
    pub fn from_trusted_host(anchor: FounderGenesisAnchorData) -> Result<Self, ChatError> {
        Ok(Self(V2FounderExpectation::from_trusted_host(anchor)?))
    }
}

struct AdmissionLife {
    closed: AtomicBool,
}
#[derive(Debug)]
struct AdmissionNegative {
    life: Arc<AdmissionLife>,
    original: V2ProjectionOrigin,
}
impl std::fmt::Debug for AdmissionLife {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("V2AdmissionLife").finish_non_exhaustive()
    }
}
impl V2OriginNegative for AdmissionNegative {
    fn is_live(&self) -> bool {
        !self.life.closed.load(Ordering::Acquire) && self.original.live()
    }
}
struct AdmissionCore {
    body: AdmissionBody,
    identity: Arc<()>,
    life: Arc<AdmissionLife>,
    open_origin: V2ProjectionOrigin,
}

/// Opaque actual selected Admission provenance. No decoder, arbitrary-body constructor or
/// fixture-witness adapter exists. Historical handles may outlive removal; they never reopen
/// their original incarnation. The archive/host separately pays each retained handle/body.
#[derive(Clone)]
pub struct V2AuthenticatedAdmission {
    core: Arc<AdmissionCore>,
}

/// Cached negatives of the exact verifier group and its current Admission.
/// The owning transport still checks the concrete node and native authority.
pub struct V2LiveMemberObservation {
    group: Arc<GroupViewLife>,
    admission: V2AuthenticatedAdmission,
    selected_sequence: Arc<AtomicU64>,
    sequence: u64,
}

impl V2LiveMemberObservation {
    /// Publish an already prepared projection while a Remove or group close
    /// must still wait for the original group's admitted readers to drain.
    pub fn with_publication<T>(&self, publish: impl FnOnce() -> T) -> Result<T, ChatError> {
        let _reader = self.group.gate.try_read().map_err(|_| ChatError::Scope)?;
        if !self.is_live_cached() {
            return Err(ChatError::Scope);
        }
        Ok(publish())
    }
    pub fn is_live_cached(&self) -> bool {
        self.selected_sequence.load(Ordering::Acquire) == self.sequence
            && self.group.live()
            && self.admission.is_open_data()
    }

    /// Check that this observation belongs to the exact current verifier.
    /// A separately restored verifier can have identical signed history.
    pub fn is_current_in(&self, verifier: &V2GeneralPrefixVerifier) -> bool {
        Arc::ptr_eq(&self.group, &verifier.group)
            && Arc::ptr_eq(&self.selected_sequence, &verifier.selected_sequence)
            && self.is_live_cached()
    }
}
impl std::fmt::Debug for V2LiveMemberObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("V2LiveMemberObservation")
            .finish_non_exhaustive()
    }
}
impl std::fmt::Debug for V2AuthenticatedAdmission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("V2AuthenticatedAdmission")
            .finish_non_exhaustive()
    }
}
impl V2AuthenticatedAdmission {
    pub fn same_original(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.core, &other.core)
    }

    pub fn admission_data(&self) -> &AdmissionBody {
        &self.core.body
    }
    /// Negative observation of THIS Admission's original OPEN life: false once a selected
    /// Remove closed it or the issuing verifier's original origin stopped. Like every Core
    /// origin probe it is atomic loads only (no lock, allocation, SDK or callback beyond the
    /// host's own nonblocking negative) and it latches a false observation, so a later `true`
    /// from the host cannot reopen it.
    ///
    /// Not authority and not a fence: a `true` read can be stale the moment it returns. A
    /// caller that acts on it (for example final member-save admission) must order it under
    /// its own live source fence; there it is only an additional refusal.
    ///
    /// It does NOT reflect a verifier fork fence: that closes the verifier's group view, not
    /// this Admission's life. A caller holding a Plan must also check
    /// `V2OrdinarySigningPlan::require_open_data`, which covers the group view.
    pub fn is_open_data(&self) -> bool {
        self.core.open_origin.live()
    }
}

/// ONE known governing parent and at most TWO valid semantic children. This escrow is
/// produced only by actual selected replay. Retain it in the paid archive after advancement;
/// no cache of unknown parents or recursive whole-prefix owner chain is created.
pub struct V2KnownGoverningParent {
    identity: Arc<()>,
    parent: SignedOwnerHeader,
    first: Option<SignedOwnerHeader>,
    second: Option<SignedOwnerHeader>,
}
impl std::fmt::Debug for V2KnownGoverningParent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("V2KnownGoverningParent")
            .finish_non_exhaustive()
    }
}
impl V2KnownGoverningParent {
    pub fn parent_data(&self) -> &SignedOwnerHeader {
        &self.parent
    }
    pub fn contradiction_data(&self) -> Option<(&SignedOwnerHeader, &SignedOwnerHeader)> {
        Some((self.first.as_ref()?, self.second.as_ref()?))
    }
    fn observe(&mut self, header: &SignedOwnerHeader) -> Result<bool, ChatError> {
        // Verify EVERY signature representation before CID comparison. A bad same-CID
        // representation and a valid foreign/unknown-parent header cannot poison this source.
        header.verify_successor_of(&self.parent)?;
        if let Some(first) = &self.first {
            if first.id() != header.id() {
                if self.second.is_none() {
                    self.second = Some(header.clone());
                }
                return Ok(true);
            }
        } else {
            self.first = Some(header.clone());
        }
        Ok(self.second.is_some())
    }
}

/// Original admission close debt. Its monotone close has already happened; this object
/// reports drain only after probing the SAME actual group's publication writer. Abandoning
/// it cannot reopen anything, but is not an acknowledgment that old callbacks finished.
#[must_use = "retain and poll the original admission publication drain"]
pub struct V2AdmissionCloseCompletion {
    group: Arc<GroupViewLife>,
    life: Arc<AdmissionLife>,
    complete: bool,
}
impl V2AdmissionCloseCompletion {
    pub fn try_complete(&mut self) -> bool {
        if self.complete {
            return true;
        }
        if !self.life.closed.load(Ordering::Acquire) {
            return false;
        }
        // A completed drain of the SAME original group already covers all of
        // this Admission's readers. Re-probing the shared flat gate would make
        // old debt wait forever behind unrelated replacement-view traffic.
        if self.group.has_completed_drain() {
            self.complete = true;
            return true;
        }
        self.complete = match self.group.gate.try_write() {
            Ok(_writer) => true,
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Poisoned(error)) => {
                drop(error.into_inner());
                true
            }
        };
        self.complete
    }
}

/// Opaque whole derived candidate. No caller next-model setter or Clone exists. The actual
/// HOST must select the exact header/state before consuming this same candidate once.
pub struct V2GeneralCandidate {
    identity: Arc<()>,
    parent: OwnerHeaderId,
    step: StepData,
    admissions: Vec<V2AuthenticatedAdmission>,
    removed: Option<V2AuthenticatedAdmission>,
    next_parent: V2KnownGoverningParent,
    history: V2PreparedSelectedHistoryData,
    _claim: CandidateClaim,
}
struct CandidateClaim(Arc<AtomicBool>);
impl Drop for CandidateClaim {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl V2GeneralCandidate {
    pub fn selected_history_append_data(&self) -> &V2PreparedSelectedHistoryData {
        &self.history
    }
    pub fn header_data(&self) -> &SignedOwnerHeader {
        self.step.next.header()
    }
    pub fn image_data(&self) -> &[u8] {
        self.step.next.image()
    }
}

/// Whole old math/escrow/output owners for outside-writer disposal or paid archive handoff.
/// Keeping a cut is NOT itself proof that an arbitrary late action was included in that cut.
pub struct V2GeneralRetiredData {
    math: ReplayMath,
    parent: Option<V2KnownGoverningParent>,
    admissions: Vec<V2AuthenticatedAdmission>,
    append: Option<crate::chat::acceptance_tree::PreparedAppend>,
    frozen: Option<V2FrozenAdmission>,
    closed: Option<V2AdmissionCloseCompletion>,
    history: Box<selected_history::HistoryFrontier>,
    history_nodes: Vec<V2SelectedHistoryNodeData>,
    // A next candidate cannot create a THIRD model while this actual old math is held.
    // Drop this whole old owner outside writers after taking separately paid archive DATA.
    _claim: CandidateClaim,
}
impl V2GeneralRetiredData {
    pub fn prior_selected_history_tip_data(&self) -> V2SelectedHistoryTipData {
        self.history.tip()
    }
    pub fn selected_history_nodes_data(&self) -> &[V2SelectedHistoryNodeData] {
        &self.history_nodes
    }
    pub fn parent_data(&self) -> &ReplayMath {
        &self.math
    }
    pub fn known_parent_data_mut(&mut self) -> Option<&mut V2KnownGoverningParent> {
        self.parent.as_mut()
    }
    pub fn take_known_parent_data(&mut self) -> Option<V2KnownGoverningParent> {
        self.parent.take()
    }
    pub fn frozen_data(&self) -> Option<&V2FrozenAdmission> {
        self.frozen.as_ref()
    }
    pub fn take_close_completion(&mut self) -> Option<V2AdmissionCloseCompletion> {
        self.closed.take()
    }
    /// The caller may move this opaque actual frozen proof into its independently paid
    /// archive. There is no constructor from a TreeTip, count, roster or removal label.
    pub fn take_frozen_data(&mut self) -> Option<V2FrozenAdmission> {
        self.frozen.take()
    }
    pub fn append_data(&self) -> Option<&crate::chat::acceptance_tree::PreparedAppend> {
        self.append.as_ref()
    }
    pub fn retained_admission_count_data(&self) -> usize {
        self.admissions.len()
    }
}

/// Exact whole cut derived by the real selected Remove. It retains the original
/// admission/subject/tip-header/frontier DATA for paid archive handoff, never a whole
/// prior model or source chain. The fixed frontier has no heap allocation; retaining
/// it preserves the complete replay output instead of reconstructing omitted fields.
/// Accepted-action verification must still check exact inclusion.
pub struct V2FrozenAdmission {
    admission: V2AuthenticatedAdmission,
    cut: FrozenCutData,
    // The accepted-log tip in the cut predates the actual closing Header.
    removal: (OwnerHeaderId, u64),
}

impl V2FrozenAdmission {
    /// Address this exact retired incarnation. Same-key membership after
    /// rejoin has a different Admission. Verification still requires the
    /// original checked cut and this verifier's selected prefix.
    pub fn admission_id_data(&self) -> crate::chat::owner_facts::OwnerFactId {
        self.admission.admission_data().admission_id()
    }

    /// Device key of this frozen Admission for a checked history display.
    /// Reading it confers no permission to act for that device.
    pub fn subject_data(&self) -> [u8; 32] {
        self.admission.admission_data().spec().subject
    }

    /// Compare the actual closed Core cut with authenticated host removal
    /// coordinates. A match does not make the old Admission live.
    pub fn matches_removal_data(
        &self,
        (header, admission, epoch): (OwnerHeaderId, crate::chat::owner_facts::OwnerFactId, u64),
    ) -> bool {
        self.removal == (header, epoch) && self.admission_id_data() == admission
    }

    /// Conservative custody charge for the cut and the full retired Admission
    /// allocation. The active verifier is free to refill its slots after removal.
    pub const fn retained_layout_bytes() -> usize {
        std::mem::size_of::<Self>()
            + std::mem::size_of::<AdmissionCore>()
            + std::mem::size_of::<AdmissionLife>()
            + std::mem::size_of::<AdmissionNegative>()
            + V2ProjectionOrigin::retained_layout_bytes()
            + crate::chat::owner_profile::MAX_ADMISSION_BYTES
            + 16 * std::mem::size_of::<usize>()
    }
}

/// General selected governing prefix. At most 64 CURRENT Admission owners are retained;
/// removed historical handles/cuts belong to the separately bounded paid archive. No
/// wall-clock, transport epoch, membership boolean or owner private key enters issuance.
pub struct V2GeneralPrefixVerifier {
    math: ReplayMath,
    genesis_anchor: [u8; 32],
    admissions: Vec<V2AuthenticatedAdmission>,
    known: V2KnownGoverningParent,
    identity: Arc<()>,
    group: Arc<GroupViewLife>,
    origin: V2ProjectionOrigin,
    fork_close: Option<ProjectionGroupCloseCompletion>,
    candidate_live: Arc<AtomicBool>,
    selected_sequence: Arc<AtomicU64>,
    history: Box<selected_history::HistoryFrontier>,
    archived_conflict: Option<Box<V2KnownGoverningParent>>,
}
impl Drop for V2GeneralPrefixVerifier {
    fn drop(&mut self) {
        // Abandoning the selected governor is proof loss, not a replacement trust decision.
        // O(1) cancellation takes no publication writer and acknowledges no completed drain.
        drop(GroupViewLife::request_close(&self.group));
    }
}
redacted_debug!(
    V2GeneralExpectation,
    V2AdmissionCloseCompletion,
    V2GeneralCandidate,
    V2GeneralRetiredData,
    V2FrozenAdmission,
    V2GeneralPrefixVerifier
);

impl V2GeneralPrefixVerifier {
    pub fn observe_live_member(
        &self,
        id: crate::chat::owner_facts::OwnerFactId,
    ) -> Result<V2LiveMemberObservation, ChatError> {
        let admission = self.admission(id)?;
        let original = V2LiveMemberObservation {
            group: self.group.clone(),
            admission,
            selected_sequence: self.selected_sequence.clone(),
            sequence: self.math.header().spec().sequence,
        };
        if !original.is_live_cached() {
            return Err(ChatError::Scope);
        }
        Ok(original)
    }
    /// Metadata ADDITIONAL to the existing complete ReplayMath1MiB invoice, ordinary action
    /// buffers/ledger slots, host observers and archive escrow. This is a named layout only,
    /// not a paid quota or a claim that the Founder/Root metadata allowance covers this type.
    pub const fn metadata_layout_bytes() -> usize {
        2 * std::mem::size_of::<Self>()
            + 2 * (std::mem::size_of::<AtomicU64>() + 2 * std::mem::size_of::<usize>())
            + 2 * MAX_ADMISSIONS
                * (std::mem::size_of::<V2AuthenticatedAdmission>()
                    + std::mem::size_of::<AdmissionCore>()
                    + std::mem::size_of::<AdmissionLife>()
                    + std::mem::size_of::<AdmissionNegative>()
                    + V2ProjectionOrigin::retained_layout_bytes()
                    + crate::chat::owner_profile::MAX_ADMISSION_BYTES
                    + 16 * std::mem::size_of::<usize>())
            + 4 * crate::chat::owner_header::MAX_HEADER_BYTES
            + 2 * std::mem::size_of::<V2GeneralCandidate>()
            + 2 * std::mem::size_of::<V2GeneralRetiredData>()
            + selected_history::retained_layout_bytes()
            + 2 * (std::mem::size_of::<AtomicBool>() + 4 * std::mem::size_of::<usize>())
    }

    /// Verify full signed genesis under an independent original HOST pin and original
    /// negative group/source custody. These negative owners supply no positive trust.
    pub fn from_genesis(
        expectation: V2GeneralExpectation,
        profile: &crate::chat::owner_profile::SignedOwnerProfile,
        founder: &AdmissionBody,
        header: &SignedOwnerHeader,
        image: &[u8],
        group: &ProjectionGroupView,
        origin: V2ProjectionOrigin,
    ) -> Result<Self, ChatError> {
        if !origin.live() || !group.life.live() || group.life.group.as_ref() != profile.spec().group
        {
            return Err(ChatError::Scope);
        }
        let math =
            v2_founder::verified_genesis_math(&expectation.0, profile, founder, header, image)?;
        let genesis_anchor = crate::chat::join_bindings::GenesisAnchorBindingData {
            group: profile.spec().group.clone(),
            founder: profile.spec().founder,
            profile: *profile.id().as_bytes(),
            admission: *founder.admission_id().as_bytes(),
            tenure: *profile.tenure().as_bytes(),
            header: *header.id().as_bytes(),
            state: *header.spec().state.as_bytes(),
        }
        .commitment_data()?;
        let identity = Arc::new(());
        let mut admissions = Vec::with_capacity(MAX_ADMISSIONS);
        admissions.push(Self::new_admission(founder, &identity, &origin));
        let known = V2KnownGoverningParent {
            identity: identity.clone(),
            parent: header.clone(),
            first: None,
            second: None,
        };
        let history = Box::new(selected_history::HistoryFrontier::new(profile, header));
        if !origin.live() || !group.life.live() {
            return Err(ChatError::Scope);
        }
        Ok(Self {
            math,
            genesis_anchor,
            admissions,
            known,
            identity,
            group: group.life.clone(),
            origin,
            fork_close: None,
            candidate_live: Arc::new(AtomicBool::new(false)),
            selected_sequence: Arc::new(AtomicU64::new(header.spec().sequence)),
            history,
            archived_conflict: None,
        })
    }
    fn new_admission(
        body: &AdmissionBody,
        identity: &Arc<()>,
        origin: &V2ProjectionOrigin,
    ) -> V2AuthenticatedAdmission {
        let life = Arc::new(AdmissionLife {
            closed: AtomicBool::new(false),
        });
        let open_origin = V2ProjectionOrigin::new(Arc::new(AdmissionNegative {
            life: life.clone(),
            original: origin.clone(),
        }));
        V2AuthenticatedAdmission {
            core: Arc::new(AdmissionCore {
                body: body.clone(),
                identity: identity.clone(),
                life,
                open_origin,
            }),
        }
    }
    fn live(&self) -> Result<(), ChatError> {
        if self.origin.live() && self.group.live() && self.fork_close.is_none() {
            Ok(())
        } else {
            Err(ChatError::Scope)
        }
    }
    /// Public mathematical planning DATA only. There is no adopting or mutable getter.
    pub fn replay_data(&self) -> &ReplayMath {
        &self.math
    }
    /// Compare an independently accepted genesis with this live replay.
    /// A matching digest grants no storage, source or membership authority.
    pub fn require_join_genesis_data(&self, anchor: [u8; 32]) -> Result<(), ChatError> {
        self.live()?;
        if self.genesis_anchor != anchor {
            return Err(ChatError::Scope);
        }
        Ok(())
    }
    pub fn admission(
        &self,
        id: crate::chat::owner_facts::OwnerFactId,
    ) -> Result<V2AuthenticatedAdmission, ChatError> {
        self.live()?;
        self.admissions
            .iter()
            .find(|a| a.core.body.admission_id() == id)
            .cloned()
            .ok_or(ChatError::Dependency)
    }
    pub fn current_contradiction_data(&self) -> Option<(&SignedOwnerHeader, &SignedOwnerHeader)> {
        self.known.contradiction_data()
    }
    pub fn fork_close_completion_mut(&mut self) -> Option<&mut ProjectionGroupCloseCompletion> {
        self.fork_close.as_mut()
    }
    fn fence_fork(&mut self) {
        // Both actual valid signed siblings are already cached BEFORE this irreversible
        // original-view close. Never choose arrival order/CID or clear historical ledger data.
        if self.fork_close.is_none() {
            self.fork_close = Some(GroupViewLife::request_close(&self.group));
        }
    }
    /// Negative known-parent processing precedes body availability. The opaque parent may
    /// come from an earlier actual selected step; a caller-supplied parsed header cannot
    /// assert that it belonged to this original verified prefix.
    pub fn observe_archived_header(
        &mut self,
        parent: &mut V2KnownGoverningParent,
        header: &SignedOwnerHeader,
    ) -> Result<(), ChatError> {
        if !Arc::ptr_eq(&self.identity, &parent.identity) {
            return Err(ChatError::Scope);
        }
        if parent.observe(header)? {
            self.fence_fork();
            return Err(ChatError::AuthorityConflict);
        }
        self.live()
    }
    pub fn observe_current_header(&mut self, header: &SignedOwnerHeader) -> Result<(), ChatError> {
        if self.known.observe(header)? {
            self.fence_fork();
            return Err(ChatError::AuthorityConflict);
        }
        self.live()
    }
    /// Real Add/Append/Remove replay. The first signed header remains cached on missing/bad
    /// body, and a different valid sibling fences the view BEFORE attempting either body.
    pub fn derive_successor(
        &mut self,
        header: &SignedOwnerHeader,
        body: ReplayBody<'_>,
        image: &[u8],
    ) -> Result<V2GeneralCandidate, ChatError> {
        self.observe_current_header(header)?;
        // Structurally at most one complete candidate per original verifier. Signature
        // contradiction processing still runs first while an earlier candidate is held.
        self.candidate_live
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ChatError::Capacity)?;
        let claim = CandidateClaim(self.candidate_live.clone());
        let admission_body = match &body {
            ReplayBody::Admission(a) => Some(*a),
            _ => None,
        };
        let step = self.math.derive_successor(header, body, image)?;
        let history = self
            .history
            .prepare(self.math.header(), step.next.header())?;
        let mut admissions = Vec::with_capacity(MAX_ADMISSIONS);
        let mut removed = None;
        for old in &self.admissions {
            if step.next.slot(old.core.body.id()).is_some() {
                admissions.push(old.clone());
            } else {
                removed = Some(old.clone());
            }
        }
        if let Some(body) = admission_body {
            admissions.push(Self::new_admission(body, &self.identity, &self.origin));
        }
        if admissions.len() != step.next.slots().len() || admissions.len() > MAX_ADMISSIONS {
            return Err(ChatError::Dependency);
        }
        let next_parent = V2KnownGoverningParent {
            identity: self.identity.clone(),
            parent: header.clone(),
            first: None,
            second: None,
        };
        self.live()?;
        Ok(V2GeneralCandidate {
            identity: self.identity.clone(),
            parent: self.math.header().id(),
            step,
            admissions,
            removed,
            next_parent,
            history,
            _claim: claim,
        })
    }
    /// Check the exact candidate before the Host can enter its physical save.
    /// Selection still repeats this check against the held live owner.
    pub fn check_host_selection_data(
        &self,
        selected: &V2HostSelectionExpectation,
        next: &V2GeneralCandidate,
    ) -> Result<(), ChatError> {
        self.live()?;
        if !Arc::ptr_eq(&self.identity, &next.identity)
            || next.parent != self.math.header().id()
            || !selected.matches_data(next.step.next.header())
            || next.history.old_tip_data() != self.history.tip()
        {
            return Err(ChatError::Scope);
        }
        match (&next.removed, &next.step.removal) {
            (Some(admission), Some(cut)) if admission.core.body.id() == cut.admission => Ok(()),
            (None, None) => Ok(()),
            _ => Err(ChatError::Dependency),
        }
    }

    /// Consume only this exact candidate after a separate actual HOST selected-save proof.
    /// All fallible predicates precede take. Removal closes its original incarnation before
    /// return; every old owner/cut and explicit close debt returns whole for outside disposal.
    pub fn advance_host_selected(
        &mut self,
        selected: &V2HostSelectionExpectation,
        candidate: &mut Option<V2GeneralCandidate>,
    ) -> Result<V2GeneralRetiredData, ChatError> {
        self.live()?;
        let next = candidate.as_ref().ok_or(ChatError::Dependency)?;
        self.check_host_selection_data(selected, next)?;
        let closed = next.removed.as_ref().map(|a| V2AdmissionCloseCompletion {
            group: self.group.clone(),
            life: a.core.life.clone(),
            complete: false,
        });
        let frozen_admission = next.removed.clone();
        self.live()?;
        self.selected_sequence
            .store(next.step.next.header().spec().sequence, Ordering::Release);
        let next = candidate.take().expect("checked same general candidate");
        // Every fallible predicate precedes take. Move the SAME original whole cut
        // into returned archive custody; copying only its tip would discard the
        // tip-header/subject/frontier that Root must durably retain. This is fixed
        // DATA, not a new allocation or a caller-reconstructed acceptance witness.
        let removal = (
            next.step.next.header().id(),
            next.step.next.mls_epoch_data(),
        );
        let frozen = frozen_admission
            .zip(next.step.removal)
            .map(|(admission, cut)| V2FrozenAdmission {
                admission,
                cut,
                removal,
            });
        if let Some(removed) = &next.removed {
            removed.core.life.closed.store(true, Ordering::Release);
        }
        let math = std::mem::replace(&mut self.math, next.step.next);
        let parent = std::mem::replace(&mut self.known, next.next_parent);
        let admissions = std::mem::replace(&mut self.admissions, next.admissions);
        let history = std::mem::replace(&mut self.history, next.history.next);
        Ok(V2GeneralRetiredData {
            math,
            parent: Some(parent),
            admissions,
            append: next.step.append,
            frozen,
            closed,
            history,
            history_nodes: next.history.nodes,
            _claim: next._claim,
        })
    }
}

#[cfg(test)]
mod tests;
