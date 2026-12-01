//! Actual source-read account -> independently paid provider/metadata and SDK graph. This
//! owning DATA capsule cannot expose a raw owned seed while silently releasing those fees.
//! All decode/partial cleanup occurs outside admission/pin/Root/SDK host writers.
use super::*;
mod current;
use crate::store::critical_namespaces::archive_bootstrap::founder::{
    plan::WarmSavedSourceSdkReopenEvidence, NativeFounderKeys,
};
use catcoms_mls::persist::{
    OwnerSdkGraphReservation, OwnerSdkRestoreAdmission, OwnerSdkRestoreLimits,
};
use catcoms_sync::owner_v2::{
    prepare_v2_genesis_seed, FounderSnapshotLimits, OriginalV2GenesisSeedObservation,
    PreparedV2FounderRecoveredGenesis, UnboundV2GenesisSeed, V2GenesisSeedData,
    V2GenesisSeedLimits, V2GenesisSourceFields, V2_GENESIS_SEED_METADATA_BYTES,
};
pub(in crate::store) use current::settlement::GenesisCurrentOwnerRef;
pub(in crate::store) use current::{
    prepare_joined_member_history, prepare_recovered_founder_history, JoinedMemberLane,
    JoinedMemberSource, OriginalV2TextResidentObservation, OriginalV2UnsignedPlanObservation,
    PreparedV2NextUnsignedAppend, PreparedV2TextResidentProjection,
    PreparedV2UnsignedOriginalCustody, RecoveredFounderInvite, RecoveredMemberLane,
    RecoveredMemberSource, V2AdvancedAppendBasis,
};
pub use current::{
    MemberSaveJob, MemberSaveJobReport, MemberSaveNativeAdmission, PreparedColdV2GenesisCurrent,
    PreparedColdV2GenesisInitializing, PreparedColdV2GenesisPreInitializing,
    PreparedV2GenesisCurrent, PreparedV2TextHost, PreparedV2TextRead,
    UnexposedColdV2GenesisCurrent, UnexposedRepairedV2GenesisCurrent, UnexposedV2GenesisCurrent,
    V2MemberDependency, V2MemberSaveOutcome, V2MemberSaveRefusal, V2MemberSignRequest,
    V2TextHostPolicy,
};
#[cfg(all(test, windows))]
pub(in crate::store) use current::{PreparedV2TextSourceObserver, V2_TEXT_SOURCE_OBSERVER_BYTES};
pub(in crate::store) use current::{
    V2TextOwnedCurrent, V2TextOwnerRef, V2TextSourceNegativeObserver,
};
#[cfg(test)]
thread_local! { static SDK_ENTRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Trusted local negative caps, never source authority or payment. A larger host allowance
/// cannot widen the original source's declared grammar; Sync checks both before SDK entry.
#[derive(Clone, Copy, Debug)]
pub struct GenesisSeedBudget {
    source: FounderSnapshotLimits,
    sdk: OwnerSdkRestoreLimits,
}
impl GenesisSeedBudget {
    /// Negative compatibility check for a closed fresh producer before any
    /// creation/source grant is spent. These caps do not pay for SDK work.
    pub(in crate::store) fn supports_founder_limits(
        &self,
        required: FounderSnapshotLimits,
    ) -> bool {
        self.source.max_snapshot_bytes() >= required.max_snapshot_bytes()
            && self.source.max_mls_bytes() >= required.max_mls_bytes()
            && self.source.max_provider_backing_bytes() >= required.max_provider_backing_bytes()
    }

    pub fn new(
        snapshot: usize,
        mls: usize,
        backing: usize,
        sdk_bytes: usize,
        sdk_work: usize,
    ) -> Result<Self, AppError> {
        use critical_namespaces::refused;
        let source = FounderSnapshotLimits::new(snapshot, mls, backing).map_err(|_| refused())?;
        if sdk_bytes == 0
            || sdk_bytes > 16 * 1024 * 1024
            || sdk_work == 0
            || sdk_work > 64 * 1024 * 1024
        {
            return Err(refused());
        }
        let budget = Self {
            source,
            sdk: OwnerSdkRestoreLimits {
                max_typed_bytes: sdk_bytes,
                max_work: sdk_work,
            },
        };
        budget.metadata_bytes()?;
        Ok(budget)
    }
    fn metadata_bytes(self) -> Result<usize, AppError> {
        self.source
            .max_mls_bytes()
            .checked_mul(2)
            .and_then(|n| n.checked_add(self.source.max_provider_backing_bytes()))
            .and_then(|n| n.checked_add(V2_GENESIS_SEED_METADATA_BYTES))
            .and_then(|n| n.checked_add(std::mem::size_of::<RetainedBootstrapGenesisSeed>()))
            .and_then(|n| n.checked_add(std::mem::size_of::<ReturnedBootstrapSourceData>()))
            .and_then(|n| {
                n.checked_add(crate::store::persistence::ORIGINAL_BOOTSTRAP_READ_OBSERVATION_BYTES)
            })
            .and_then(|n| {
                n.checked_add(std::mem::size_of::<OriginalV2GenesisSeedObservation>() + 64)
            })
            .and_then(|n| n.checked_add(16 * 1024)) // bounded wrapper/verification/return scratch
            .ok_or_else(critical_namespaces::refused)
    }
    fn seed_limits(self) -> Result<V2GenesisSeedLimits, AppError> {
        Ok(V2GenesisSeedLimits::new(
            self.source.max_snapshot_bytes(),
            self.source.max_mls_bytes(),
            self.source.max_provider_backing_bytes(),
        )?)
    }
}

/// Fixed diagnostic class. It carries no growing SDK/I/O error, secret source text or proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenesisSeedRefusal {
    SourceUnavailable,
    CapacityUnavailable,
    ResourcesBusy,
    SeedUnavailable,
}

/// Every refusal returns the SAME complete source and original read fee. A retry may acquire
/// NEW SDK/provider credits without another large read or another source-write unit.
pub struct ReturnedBootstrapSourceData {
    source: RetainedBootstrapSourceData,
    reason: GenesisSeedRefusal,
}
// Never box an error AFTER an actual quota refusal. Its source already owns the prepaid
// metadata Box, so the complete original can move through this fixed owning return envelope.
const _: () = assert!(std::mem::size_of::<ReturnedBootstrapSourceData>() <= 128);
impl ReturnedBootstrapSourceData {
    pub fn into_parts(self) -> (RetainedBootstrapSourceData, GenesisSeedRefusal) {
        (self.source, self.reason)
    }
}
impl std::fmt::Debug for ReturnedBootstrapSourceData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReturnedBootstrapSourceData")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

/// Real graph resource only: no Store/key/provider/source/sender. The SDK caches limits once
/// before locks and retains its SAME internal Arc LAST in both actual device and group.
struct GraphReservation {
    limits: OwnerSdkRestoreLimits,
    _fee: critical_namespaces::read_pool::CatalogReadReservation,
}
impl OwnerSdkGraphReservation for GraphReservation {
    fn limits(&self) -> OwnerSdkRestoreLimits {
        self.limits
    }
}

/// Opaque source + closed genesis graph/metadata and actual independent payments. No owned
/// seed extractor, mutable SDK, Server, runtime attach, Current or native result exists here.
/// The actual Current factory must carry this complete resource capsule through its node
/// transition, with separately prepaid generic runtime layouts before creating those parts.
pub struct RetainedBootstrapGenesisSeed {
    seed: UnboundV2GenesisSeed,
    resources: BootstrapGenesisResources,
}

/// The original paid genesis graph. Its initial read grants no signing
/// permission. Only the installed founder path can bind its member role.
pub(in crate::store) struct RetainedPromotedGenesisSdk {
    readable: Option<UnboundV2GenesisSeed>,
    member: Option<PreparedV2FounderRecoveredGenesis>,
    _metadata: critical_namespaces::read_pool::CatalogReadReservation,
}

impl RetainedPromotedGenesisSdk {
    pub(in crate::store) fn require_source(
        &self,
        source: &RetainedBootstrapSourceData,
    ) -> Result<catcoms_replication::chat::owner_header::OwnerHeaderId, AppError> {
        if let Some(seed) = &self.readable {
            seed.check_opened_source_data(source.data())?;
            return Ok(seed.data().header.id());
        }
        Ok(self
            .member
            .as_ref()
            .ok_or_else(critical_namespaces::refused)?
            .require_original_source(source.data())?)
    }

    /// The caller holds both the original registry row and the checked genesis
    /// member parts. Rebind neither the SDK nor the native key source on retry.
    pub(in crate::store) fn bind_member(
        &mut self,
        verifier: &catcoms_replication::chat::V2GeneralPrefixVerifier,
        source: &catcoms_rt::NativeChatSourceObservation,
        cut: &catcoms_rt::NativeChatPreparedKeyCut,
    ) -> Result<&PreparedV2FounderRecoveredGenesis, AppError> {
        let refused = critical_namespaces::refused;
        if self.member.is_none() {
            let seed = self.readable.take().ok_or_else(refused)?;
            match PreparedV2FounderRecoveredGenesis::bind(seed, verifier, source, cut) {
                Ok(member) => self.member = Some(member),
                Err((seed, _)) => {
                    self.readable = Some(seed);
                    return Err(refused());
                }
            }
        }
        let member = self.member.as_ref().ok_or_else(refused)?;
        member
            .member_signer_data(verifier, source, cut)
            .map_err(|_| refused())?;
        Ok(member)
    }

    pub(in crate::store) fn member_bound(&self) -> Option<&PreparedV2FounderRecoveredGenesis> {
        self.member.as_ref()
    }

    pub(in crate::store) fn member_bound_mut(
        &mut self,
    ) -> Option<&mut PreparedV2FounderRecoveredGenesis> {
        self.member.as_mut()
    }

    /// Move the exact installed graph. A refusal puts the original
    /// recovered SDK back in the capsule without drawing or restoring.
    pub(in crate::store) fn take_installed_first_add(
        &mut self,
    ) -> Result<catcoms_sync::owner_v2::PreparedV2FounderRecoveredAdd, AppError> {
        match self
            .member
            .take()
            .ok_or_else(critical_namespaces::refused)?
            .into_selected_first_add()
        {
            Ok(installed) => Ok(installed),
            Err(original) => {
                self.member = Some(*original);
                Err(critical_namespaces::refused())
            }
        }
    }
}
/// The SAME supporting ownership moves with the graph into its node. Its private constructor
/// captures both exact original read and SDK-seed identities, not just equal source labels.
struct BootstrapGenesisResources {
    original_seed: OriginalV2GenesisSeedObservation,
    original_read: crate::store::persistence::OriginalBootstrapReadObservation,
    source: RetainedBootstrapSourceData,
    // LAST: graph/raw provider and seed metadata/source copies drain before this refund.
    _metadata_fee: critical_namespaces::read_pool::CatalogReadReservation,
}

/// Borrow the actual immutable seed fields and the original supporting payments. Only
/// real paid owners in this module construct this view; no raw labels/adopter/trait can do so.
/// Later Node ownership uses the identical view for final checks AFTER pairing callbacks.
#[derive(Clone, Copy)]
pub(in crate::store) struct GenesisSourceDataRef<'owner> {
    seed: V2GenesisSourceFields<'owner>,
    resources: &'owner BootstrapGenesisResources,
}
impl<'owner> GenesisSourceDataRef<'owner> {
    pub(in crate::store) fn seed(&self) -> V2GenesisSourceFields<'owner> {
        self.seed
    }
    pub(in crate::store) fn data(&self) -> V2GenesisSeedData<'owner> {
        self.seed.data()
    }
    pub(in crate::store) fn source(&self) -> &'owner RetainedBootstrapSourceData {
        &self.resources.source
    }
    pub(in crate::store) fn require_original_negative(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        self.resources
            .original_seed
            .require_same_source_fields(self.seed)?;
        self.resources
            .original_read
            .require_same_original(self.source())?;
        self.source().require_original_negative(store)
    }
    pub(in crate::store) fn validate_original(&self, store: &ServerStore) -> Result<(), AppError> {
        self.require_original_negative(store)?;
        self.source().validate_original(store)
    }
}
impl std::fmt::Debug for RetainedBootstrapGenesisSeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetainedBootstrapGenesisSeed")
            .finish_non_exhaustive()
    }
}
impl RetainedBootstrapGenesisSeed {
    /// Borrowed DATA only; the opaque seed has no run/Server/SDK getter. Rust borrowing keeps
    /// this capsule's separate non-SDK fees alive through every use of this reference.
    pub fn seed(&self) -> &UnboundV2GenesisSeed {
        &self.seed
    }
    pub fn data(&self) -> V2GenesisSeedData<'_> {
        self.borrow_source_data().data()
    }
    pub fn source(&self) -> &RetainedBootstrapSourceData {
        self.borrow_source_data().source()
    }
    pub fn validate_original(&self, store: &ServerStore) -> Result<(), AppError> {
        self.borrow_source_data().validate_original(store)
    }
    /// Closed original-read lifetime checks for an ALREADY-held host writer. This grants no
    /// Saved/Current authority and never acquires Root/pool/SDK locks or touches the filesystem.
    /// Runtime consumers use the same check through their concrete borrowed source view.
    #[cfg(test)]
    pub(in crate::store) fn require_original_negative(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        self.borrow_source_data().require_original_negative(store)
    }
    pub(in crate::store) fn borrow_source_data(
        &self,
    ) -> crate::store::persistence::GenesisSourceDataRef<'_> {
        GenesisSourceDataRef {
            seed: self.seed.source_fields(),
            resources: &self.resources,
        }
    }
}

/// Closed entry routes. The native warm variant can be constructed only inside
/// Store, from a real completed handoff; it never falls back to library decode.
enum GenesisSeedEntry<'a> {
    Library,
    NativeWarm {
        evidence: &'a WarmSavedSourceSdkReopenEvidence<'a>,
        keys: &'a mut NativeFounderKeys,
    },
}

impl ServerStore {
    /// Root decoder calls, not proof of native entry or a successful SDK load.
    /// Sync's own primitive tests independently count actual loader entries.
    #[cfg(test)]
    pub(in crate::store) fn genesis_decode_calls_for_test() -> usize {
        SDK_ENTRIES.with(|entries| entries.get())
    }
    /// Actual owning source→SDK DATA consumer. Invoke OUTSIDE all host writers: the bounded
    /// SDK decoder and every partial/refused graph can release payments only after its locks
    /// drain. Caller-supplied negative caps do not stand in for the two real debits below.
    pub fn prepare_genesis_seed(
        &self,
        source: RetainedBootstrapSourceData,
        budget: GenesisSeedBudget,
    ) -> Result<RetainedBootstrapGenesisSeed, ReturnedBootstrapSourceData> {
        self.prepare_genesis_seed_with_entry(source, budget, GenesisSeedEntry::Library)
    }

    /// The owning warm driver MUST cache the returned graph before any late
    /// source/UI observation. This function performs no late native validation
    /// after SDK return, so a successful graph cannot be lost to that check and
    /// decoded again on a subsequent command. No public native constructor.
    pub(in crate::store) fn prepare_warm_native_genesis_seed(
        &self,
        source: RetainedBootstrapSourceData,
        budget: GenesisSeedBudget,
        evidence: &WarmSavedSourceSdkReopenEvidence<'_>,
        keys: &mut NativeFounderKeys,
    ) -> Result<RetainedBootstrapGenesisSeed, ReturnedBootstrapSourceData> {
        self.prepare_genesis_seed_with_entry(
            source,
            budget,
            GenesisSeedEntry::NativeWarm { evidence, keys },
        )
    }

    fn prepare_seed_restore_resources(
        &self,
        budget: GenesisSeedBudget,
    ) -> Result<
        (
            critical_namespaces::read_pool::CatalogReadReservation,
            OwnerSdkRestoreAdmission,
            V2GenesisSeedLimits,
        ),
        GenesisSeedRefusal,
    > {
        let pool = &self
            .archive_bootstrap_policy
            .as_ref()
            .ok_or(GenesisSeedRefusal::SourceUnavailable)?
            .pending
            .pool;
        let metadata_bytes = budget
            .metadata_bytes()
            .map_err(|_| GenesisSeedRefusal::CapacityUnavailable)?;
        if metadata_bytes
            .checked_add(budget.sdk.max_typed_bytes)
            .is_none_or(|total| total > pool.capacity())
        {
            return Err(GenesisSeedRefusal::CapacityUnavailable);
        }
        let classify = |error| match error {
            AppError::ChatV2ArchiveBusy => GenesisSeedRefusal::ResourcesBusy,
            _ => GenesisSeedRefusal::CapacityUnavailable,
        };
        // Declare this independent fee BEFORE the SDK/seed locals. All partial graphs
        // drain first on every refusal, without any host writer being held.
        let metadata = pool
            .try_reserve_classified(metadata_bytes, || AppError::ChatV2ArchiveBusy)
            .map_err(classify)?;
        let graph = pool
            .try_reserve_classified(budget.sdk.max_typed_bytes, || AppError::ChatV2ArchiveBusy)
            .map_err(classify)?;
        let sdk = OwnerSdkRestoreAdmission::new(GraphReservation {
            limits: budget.sdk,
            _fee: graph,
        })
        .map_err(|_| GenesisSeedRefusal::SeedUnavailable)?;
        let limits = budget
            .seed_limits()
            .map_err(|_| GenesisSeedRefusal::SeedUnavailable)?;
        Ok((metadata, sdk, limits))
    }

    pub(in crate::store) fn restore_promoted_genesis_sdk(
        &self,
        original: &mut crate::store::persistence::v2_text::HeldColdFounderGenesis,
        source: &RetainedBootstrapSourceData,
        budget: GenesisSeedBudget,
    ) -> Result<RetainedPromotedGenesisSdk, AppError> {
        use critical_namespaces::refused;
        let selected = original.require_current(self, source)?;
        let (metadata, sdk, limits) =
            self.prepare_seed_restore_resources(budget)
                .map_err(|error| match error {
                    GenesisSeedRefusal::ResourcesBusy => AppError::ChatV2ArchiveBusy,
                    _ => refused(),
                })?;
        original.require_current(self, source)?;
        let seed = prepare_v2_genesis_seed(source.data(), limits, sdk)?;
        seed.check_opened_source_data(source.data())?;
        if seed.data().header.id() != selected
            || original.require_current(self, source)? != selected
        {
            return Err(refused());
        }
        Ok(RetainedPromotedGenesisSdk {
            readable: Some(seed),
            member: None,
            _metadata: metadata,
        })
    }

    fn prepare_genesis_seed_with_entry(
        &self,
        source: RetainedBootstrapSourceData,
        budget: GenesisSeedBudget,
        mut entry: GenesisSeedEntry<'_>,
    ) -> Result<RetainedBootstrapGenesisSeed, ReturnedBootstrapSourceData> {
        let result = (|| {
            source
                .validate_original(self)
                .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?;
            // Keep the original metadata charge before the independently paid SDK graph.
            let (metadata, sdk, limits) =
                self.prepare_seed_restore_resources(budget)
                    .map_err(|reason| match reason {
                        GenesisSeedRefusal::ResourcesBusy => {
                            GenesisSeedRefusal::CapacityUnavailable
                        }
                        other => other,
                    })?;
            #[cfg(test)]
            let hook = self
                .genesis_before_sdk
                .lock()
                .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?
                .take();
            #[cfg(test)]
            if let Some(hook) = hook {
                hook();
            }
            // Resource acquisition can wait. Do not lend its earlier successful source
            // observation to a NEW expensive decode after the original became unavailable.
            source
                .validate_original(self)
                .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?;
            if let GenesisSeedEntry::NativeWarm { evidence, keys } = &entry {
                evidence
                    .require_read(&source)
                    .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?;
                keys.preflight(evidence.origin())
                    .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?;
            }
            #[cfg(test)]
            SDK_ENTRIES.with(|entries| entries.set(entries.get() + 1));
            let seed = match &mut entry {
                GenesisSeedEntry::Library => prepare_v2_genesis_seed(source.data(), limits, sdk),
                GenesisSeedEntry::NativeWarm { evidence, keys } => {
                    let (original, cut, ends) = keys.warm_sdk_entry();
                    catcoms_sync::owner_v2::prepare_v2_genesis_seed_native_warm(
                        source.data(),
                        limits,
                        sdk,
                        original,
                        cut,
                        ends,
                        [
                            evidence.negative(),
                            &source.capture.negative,
                            &source.capture.root_negative,
                        ],
                    )
                }
            }
            .map_err(|_| GenesisSeedRefusal::SeedUnavailable)?;
            #[cfg(test)]
            let hook = self
                .genesis_after_sdk
                .lock()
                .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?
                .take();
            #[cfg(test)]
            if let Some(hook) = hook {
                hook();
            }
            // A source/control/mount may change while decoding. A paid graph is not enough
            // for a stale source return, much less a Current/head/scope admission.
            if matches!(entry, GenesisSeedEntry::Library) {
                source
                    .validate_original(self)
                    .map_err(|_| GenesisSeedRefusal::SourceUnavailable)?;
            }
            Ok((seed, metadata))
        })();
        match result {
            Ok((seed, metadata)) => Ok(RetainedBootstrapGenesisSeed {
                resources: BootstrapGenesisResources {
                    original_seed: seed.observe_original_seed_data(),
                    original_read: source.observe_original(),
                    source,
                    _metadata_fee: metadata,
                },
                seed,
            }),
            Err(reason) => Err(ReturnedBootstrapSourceData { source, reason }),
        }
    }
}

#[cfg(test)]
mod tests;
