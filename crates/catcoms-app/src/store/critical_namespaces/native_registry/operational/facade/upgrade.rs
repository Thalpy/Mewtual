//! Owning native factory continuation. The genuine index2 owner moves through
//! its existing paid upgrade and becomes selected3 before any Source or SDK is
//! created. Errors retain this SAME original; no alternate opener is attempted.
catcoms_rt::redacted_debug! {
    NativeTextJoinedVaultUpgrade;
}

use super::super::upgrade_source::{self, owning};
use super::*;
use crate::store::critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat;
use crate::store::critical_namespaces::native_registry::lifecycle::preparation;
use crate::store::persistence::governance_layout::joined::{
    indexed_history_declaration::IndexedHistoryDeclaration,
    shared_history::SharedHistoryDeclaration, JoinedPinDeclaration,
};
use catcoms_rt::CryptoRngCore;

#[cfg(test)]
mod governance_tests;

enum Phase {
    Index2(mount::NativeIndexStore),
    Source(upgrade_source::UpgradeSource),
    Prepared(Box<upgrade_source::PreparedUpgrade>),
    Writing(Box<owning::Upgrade>),
    Selected3(owning::Store),
}

/// Retain outside native/Root guards. This performs local storage migration
/// only; supplied host atomics establish no Tauri caller or UI authorization.
/// Closing/dropping this whole continuation retires its original physical
/// owner. An uncertain attempt must retry this value, never another opener.
pub struct NativeTextVaultUpgrade {
    // UI admission closes before actual index file/policy owners are destroyed.
    ui: Option<UiAdmissionOwner>,
    sources: Option<super::super::source_admission::SourceAdmission>,
    phase: Option<Phase>,
    policy: preparation::Policy,
    // LAST: pays this controller/phase boxes independently until they retire.
    _metadata: CatalogReadReservation,
}

/// Same whole unexposed native3 owner through its governance declaration. No
/// arbitrary empty facade can be adopted and no ordinary-vault fallback exists
/// after this constructor has consumed the original Selected3 continuation.
pub struct NativeTextGovernanceUpgrade {
    original: Option<NativeTextVaultUpgrade>,
    receiver: Box<crate::store::critical_namespaces::governance_layout::native::Startup>,
    // Independent outer payment LAST. Dropping the original must close its
    // admissions first, but may not refund the receiver box while it still
    // holds declaration evidence and finite physical-session work.
    _metadata: CatalogReadReservation,
}
impl std::fmt::Debug for NativeTextGovernanceUpgrade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextGovernanceUpgrade")
            .finish_non_exhaustive()
    }
}
impl NativeTextGovernanceUpgrade {
    /// Continue this original unexposed mount into joined-aware native
    /// storage. Only the exact completed governed receiver can enter.
    pub fn prepare_joined_vault(self) -> Result<NativeTextJoinedVaultUpgrade, Self> {
        let Some(Phase::Selected3(index)) = self
            .original
            .as_ref()
            .and_then(|original| original.phase.as_ref())
        else {
            return Err(self);
        };
        if !self.receiver.is_complete()
            || !index.native_row_count_data().is_ok_and(|count| count == 0)
            || index.require_governance_completion(&self.receiver).is_err()
        {
            return Err(self);
        }
        let invoice = 2 * std::mem::size_of::<NativeTextJoinedVaultUpgrade>() + 4096;
        let Ok(metadata) =
            CriticalCatalogReadPool::new(invoice).and_then(|pool| pool.try_reserve(invoice))
        else {
            return Err(self);
        };
        Ok(NativeTextJoinedVaultUpgrade {
            joined: None,
            history: None,
            indexed: None,
            indexed_requested: None,
            indexed_base_ready: false,
            complete: false,
            original: self,
            _metadata: metadata,
        })
    }

    /// Advance this original declaration outside native writers. Any refusal
    /// keeps its cached outputs, files, payments and close owners in this value;
    /// retry it rather than reopening or preparing a replacement declaration.
    pub fn retry(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        match self
            .original
            .as_mut()
            .and_then(|original| original.phase.as_mut())
        {
            Some(Phase::Selected3(index)) => index.advance_governance(&mut self.receiver, rng),
            _ => Err(refused()),
        }
    }
    /// Reprove the original completed selection after all final metadata reads
    /// and move the whole owner. Refusal returns this same continuation. The
    /// returned facade does not itself grant a signer, SDK or native caller.
    pub fn into_vault(mut self) -> Result<NativeTextVault, Self> {
        if !self.receiver.is_complete() {
            return Err(self);
        }
        let ready = match self.original.as_ref().and_then(|o| o.phase.as_ref()) {
            Some(Phase::Selected3(index)) => {
                index.native_row_count_data().is_ok()
                    && index.require_governance_completion(&self.receiver).is_ok()
            }
            _ => false,
        };
        if !ready {
            return Err(self);
        }
        let Some(original) = self.original.take() else {
            return Err(self);
        };
        // All fallible index/marker work and final ORIGINAL witness checks
        // precede this move. Do not call ordinary into_vault and repeat IO.
        Ok(original.take_ready_vault())
    }
}

/// Constructor-only handoff over the same keystore, physical vault, native
/// index and UI admission. The governed facade has never been exposed.
pub struct NativeTextJoinedVaultUpgrade {
    joined: Option<JoinedPinDeclaration>,
    history: Option<SharedHistoryDeclaration>,
    indexed: Option<Box<IndexedHistoryDeclaration>>,
    indexed_requested: Option<(IndexedArchiveFormat, bool)>,
    indexed_base_ready: bool,
    complete: bool,
    original: NativeTextGovernanceUpgrade,
    _metadata: CatalogReadReservation,
}

impl NativeTextJoinedVaultUpgrade {
    /// Finish the original declaration outside all native guards.
    pub fn retry(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        self.advance_joined_pin(rng)?;
        self.require_complete()
    }

    fn advance_joined_pin(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        if !self.complete {
            let Some(Phase::Selected3(index)) = self
                .original
                .original
                .as_mut()
                .and_then(|original| original.phase.as_mut())
            else {
                return Err(refused());
            };
            index.advance_joined_pin_layout(
                &mut self.joined,
                Some(&mut self.original.receiver),
                rng,
            )?;
            self.complete = true;
        }
        Ok(())
    }

    /// Fresh desktop vaults select their archive before making any native
    /// row available. Both declarations keep the same owning vault session.
    pub fn retry_with_shared_history(
        &mut self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        if self.indexed_requested.is_some() {
            return Err(refused());
        }
        self.advance_shared_history(rng)
    }

    fn advance_shared_history(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        let starting = self.history.is_none();
        if starting {
            self.advance_joined_pin(rng)?;
        }
        let Some(Phase::Selected3(index)) = self
            .original
            .original
            .as_mut()
            .and_then(|original| original.phase.as_mut())
        else {
            return Err(refused());
        };
        if starting {
            if index.native_row_count_data()? != 0 {
                return Err(refused());
            }
            index.require_joined_pin_layout(self.joined.as_ref().ok_or_else(refused)?)?;
        }
        index.advance_shared_history_layout(&mut self.joined, &mut self.history, rng)?;
        if index.native_row_count_data()? != 0 {
            return Err(refused());
        }
        index.require_shared_history_layout(self.history.as_ref().ok_or_else(refused)?)
    }

    /// Continue the same unexposed empty vault into the indexed archive.
    /// The normal desktop creation uses the original archive until the
    /// indexed family has passed native archive, moderation and relay gates.
    pub fn retry_with_indexed_history(
        &mut self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        self.retry_with_indexed_format((IndexedArchiveFormat::ActionV1, false), rng)
    }
    /// Fresh-only explicit range archive. No exposed owner, selected v1
    /// archive, populated ID8 or installed A2 can be upgraded by this path.
    pub fn retry_with_indexed_ranges(
        &mut self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        self.retry_with_indexed_format((IndexedArchiveFormat::RangesV2, false), rng)
    }

    /// Select the fresh range archive and its A1 recipient review profile
    /// on the original exclusive owner before it can publish a native row.
    pub fn retry_with_ranges_review_archive(
        &mut self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        self.retry_with_indexed_format((IndexedArchiveFormat::RangesV2, true), rng)
    }

    fn retry_with_indexed_format(
        &mut self,
        profile: (IndexedArchiveFormat, bool),
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        if self.indexed_requested.is_some_and(|old| old != profile) {
            return Err(refused());
        }
        // A failure preparing ID8 must leave this same private owner tied
        // to the chosen profile. After handing ID8 off to the indexed plan,
        // a missing declaration must never regenerate the lower plan.
        self.indexed_requested = Some(profile);
        if !self.indexed_base_ready {
            self.advance_shared_history(rng)?;
            self.indexed_base_ready = true;
        }
        let Some(Phase::Selected3(index)) = self
            .original
            .original
            .as_mut()
            .and_then(|original| original.phase.as_mut())
        else {
            return Err(refused());
        };
        index.advance_indexed_history_layout(&mut self.history, &mut self.indexed, profile, rng)?;
        self.require_complete()
    }

    fn require_complete(&self) -> Result<(), AppError> {
        if !self.complete {
            return Err(refused());
        }
        let Some(Phase::Selected3(index)) = self
            .original
            .original
            .as_ref()
            .and_then(|original| original.phase.as_ref())
        else {
            return Err(refused());
        };
        if index.native_row_count_data()? != 0 {
            return Err(refused());
        }
        if let Some((format, ranges_review)) = self.indexed_requested {
            if self
                .indexed
                .as_ref()
                .is_none_or(|declaration| declaration.format() != format)
            {
                return Err(refused());
            }
            return index.require_indexed_history_layout(
                self.indexed.as_deref().ok_or_else(refused)?,
                ranges_review,
            );
        }
        if let Some(history) = &self.history {
            return index.require_shared_history_layout(history);
        }
        index.require_joined_pin_layout(self.joined.as_ref().ok_or_else(refused)?)
    }

    /// Reprove the held new catalog and move the same native owner.
    #[expect(
        clippy::result_large_err,
        reason = "The original upgrade and its paid reservations return intact on refusal."
    )]
    pub fn into_vault(mut self) -> Result<NativeTextVault, Self> {
        if self.require_complete().is_err() {
            return Err(self);
        }
        let Some(original) = self.original.original.take() else {
            return Err(self);
        };
        Ok(original.take_ready_vault())
    }
}

/// Pre-effect refusal keeps the caller's genuine opaque index2 owner. A caller
/// can retry the same startup plan without reopening files or replacing custody.
pub struct NativeTextVaultUpgradeRefusal {
    original: mount::NativeIndexStore,
    error: AppError,
}
impl NativeTextVaultUpgradeRefusal {
    pub fn into_parts(self) -> (mount::NativeIndexStore, AppError) {
        (self.original, self.error)
    }
}
impl std::fmt::Debug for NativeTextVaultUpgradeRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextVaultUpgradeRefusal")
            .finish_non_exhaustive()
    }
}

impl NativeTextVaultUpgrade {
    /// No writes, SDK or device generation. The index is an actual consumed
    /// opaque owner; serialized status and an arbitrary directory cannot stand
    /// in for it. The distinct3 account is created before upgrade preparation.
    pub fn prepare(
        index: mount::NativeIndexStore,
        generation: Arc<AtomicU64>,
        authorized: Arc<AtomicU64>,
        requested: Arc<AtomicBool>,
        budget: NativeUiInvocationBudget,
    ) -> Result<Self, NativeTextVaultUpgradeRefusal> {
        let prepare = (|| -> Result<_, AppError> {
            // Conservative fixed control overlap, separate from the existing
            // upgrade's paid decoded/frame/IO and physical-wrapper terms.
            const METADATA: usize = 4096
                + 16 * (std::mem::size_of::<NativeTextVaultUpgrade>()
                    + std::mem::size_of::<Phase>()
                    + std::mem::size_of::<NativeTextGovernanceUpgrade>()
                    + std::mem::size_of::<
                        crate::store::critical_namespaces::governance_layout::native::Startup,
                    >());
            let metadata = CriticalCatalogReadPool::new(METADATA)?.try_reserve(METADATA)?;
            let ui = UiAdmissionOwner::new(generation, authorized, requested, budget)?;
            let sources = super::super::source_admission::SourceAdmission::new(ui.observe_mount())?;
            let policy = preparation::Policy::new(
                CriticalCatalogReadPool::new(preparation::PREPARATION_FEE)?,
                preparation::Policy::required_persistent_capacity(),
            )?;
            Ok((metadata, ui, sources, policy))
        })();
        match prepare {
            Ok((metadata, ui, sources, policy)) => Ok(Self {
                ui: Some(ui),
                sources: Some(sources),
                phase: Some(Phase::Index2(index)),
                policy,
                _metadata: metadata,
            }),
            Err(error) => Err(NativeTextVaultUpgradeRefusal {
                original: index,
                error,
            }),
        }
    }

    /// All reads, sealing and writes happen outside native/operation writers.
    /// Every returned refusal caches the original owner BEFORE reporting it.
    /// After preparation, retries never generate a replacement upgrade frame.
    pub fn retry(&mut self, rng: &mut impl CryptoRngCore) -> Result<(), AppError> {
        loop {
            match self.phase.take().ok_or_else(refused)? {
                Phase::Index2(index) => match index.into_upgrade_source() {
                    Ok(source) => self.phase = Some(Phase::Source(source)),
                    Err(index) => {
                        self.phase = Some(Phase::Index2(index));
                        return Err(refused());
                    }
                },
                Phase::Source(source) => match source.prepare(self.policy.clone(), rng) {
                    Ok(prepared) => self.phase = Some(Phase::Prepared(Box::new(prepared))),
                    Err(source) => {
                        self.phase = Some(Phase::Source(source));
                        return Err(refused());
                    }
                },
                Phase::Prepared(prepared) => match (*prepared).admit() {
                    Ok(writing) => self.phase = Some(Phase::Writing(Box::new(writing))),
                    Err(prepared) => {
                        self.phase = Some(Phase::Prepared(prepared));
                        return Err(refused());
                    }
                },
                Phase::Writing(mut writing) => {
                    if let Err(error) = writing.retry() {
                        self.phase = Some(Phase::Writing(writing));
                        return Err(error);
                    }
                    match (*writing).into_store() {
                        Ok(index) => self.phase = Some(Phase::Selected3(index)),
                        Err(writing) => {
                            self.phase = Some(Phase::Writing(writing));
                            return Err(refused());
                        }
                    }
                }
                Phase::Selected3(index) => {
                    self.phase = Some(Phase::Selected3(index));
                    return Ok(());
                }
            }
        }
    }

    /// This moves the whole mounted owner. No borrowed Store/Current, raw
    /// index, Source, signing key or preconstructed backend can escape.
    pub fn into_vault(self) -> Result<NativeTextVault, Self> {
        let ready = matches!(self.phase.as_ref(), Some(Phase::Selected3(index)) if index.native_row_count_data().is_ok());
        if !ready {
            return Err(self);
        }
        Ok(self.take_ready_vault())
    }

    /// Private infallible move after the caller's exact readiness proof. No
    /// lookup, IO, allocation, callback or replacement owner is introduced.
    fn take_ready_vault(mut self) -> NativeTextVault {
        let Some(Phase::Selected3(index)) = self.phase.take() else {
            unreachable!()
        };
        NativeTextVault {
            ui: self.ui.take().expect("whole native UI owner"),
            sources: self
                .sources
                .take()
                .expect("original native source admission"),
            index: IndexOwner::Version3(index),
        }
    }
    /// Enter governance only before the ordinary facade/source API is ever
    /// exposed. A row count is an additional negative, not provenance: the
    /// private Selected3 phase and original UI/source owners supply that.
    pub fn prepare_governance(self) -> Result<NativeTextGovernanceUpgrade, Self> {
        if !matches!(self.phase.as_ref(),Some(Phase::Selected3(index))if index.native_row_count_data().is_ok_and(|n|n==0))
        {
            return Err(self);
        }
        const OUTER: usize = 4096
            + 16 * (std::mem::size_of::<NativeTextGovernanceUpgrade>()
                + std::mem::size_of::<
                    crate::store::critical_namespaces::governance_layout::native::Startup,
                >());
        let payment = CriticalCatalogReadPool::new(OUTER).and_then(|pool| pool.try_reserve(OUTER));
        let Ok(metadata) = payment else {
            return Err(self);
        };
        Ok(NativeTextGovernanceUpgrade {
            original: Some(self),
            receiver: Box::default(),
            _metadata: metadata,
        })
    }
}
impl std::fmt::Debug for NativeTextVaultUpgrade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextVaultUpgrade")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(in crate::store::critical_namespaces::native_registry) mod tests {
    use super::*;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, initialize, records, SECRET,
    };
    use crate::store::persistence::native_registry::operational as cuts;
    use crate::store::{
        NativeIndexPolicy, NativeIndexUpgrade, NativeRegistryInstallation, NativeRegistryPolicy,
    };
    use rand_chacha::ChaCha20Rng;
    use rand_core::{CryptoRng, RngCore, SeedableRng};
    use std::{fs, path::Path, sync::atomic::Ordering};

    struct NeverRng;
    impl CryptoRng for NeverRng {}
    impl RngCore for NeverRng {
        fn next_u32(&mut self) -> u32 {
            panic!("retained factory drew RNG")
        }
        fn next_u64(&mut self) -> u64 {
            panic!("retained factory drew RNG")
        }
        fn fill_bytes(&mut self, _: &mut [u8]) {
            panic!("retained factory drew RNG")
        }
        fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), rand_core::Error> {
            panic!("retained factory drew RNG")
        }
    }
    pub(in crate::store::critical_namespaces::native_registry) fn index2(
        path: &Path,
        rng: &mut ChaCha20Rng,
    ) -> mount::NativeIndexStore {
        index2_with_policy(path, rng, current_policy())
    }
    pub(in crate::store::critical_namespaces::native_registry) fn index2_with_policy(
        path: &Path,
        rng: &mut ChaCha20Rng,
        current: crate::store::V2CurrentLayoutPolicy,
    ) -> mount::NativeIndexStore {
        initialize(path, Some(&records()), rng);
        let policy = NativeRegistryPolicy::new(
            CriticalCatalogReadPool::new(NativeRegistryPolicy::required_capacity()).unwrap(),
            NativeRegistryPolicy::required_persistent_capacity(),
        )
        .unwrap();
        let mut first =
            NativeRegistryInstallation::prepare(path, SECRET, rng, current, policy).unwrap();
        first.retry().unwrap();
        let policy = NativeIndexPolicy::new(
            CriticalCatalogReadPool::new(NativeIndexPolicy::required_capacity()).unwrap(),
            NativeIndexPolicy::required_persistent_capacity(),
        )
        .unwrap();
        let mut second =
            NativeIndexUpgrade::prepare(first.into_native_registry().unwrap(), policy, rng)
                .unwrap();
        second.retry().unwrap();
        second.into_index_store().unwrap()
    }
    fn ui() -> NativeUiInvocationBudget {
        NativeUiInvocationBudget::new(
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity()).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn native_factory_upgrade_retains_same_index_and_ui_across_uncertain_writes() {
        // These real files and host atoms are Rust storage/lifecycle evidence;
        // no fixture claims to authenticate a Tauri caller or issue an SDK.
        for cut in [
            cuts::Fault::UpgradeIndexRename,
            cuts::Fault::UpgradeCatalogRename,
            // Normal3 retires its seed here; fence-unlink cuts belong
            // exclusively to cold first-torn cleanup, not this writer.
            cuts::Fault::UpgradeSeedUnlink,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut rng = ChaCha20Rng::seed_from_u64(0xcc01);
            let index = index2(dir.path(), &mut rng);
            let generation = Arc::new(AtomicU64::new(7));
            let authorized = Arc::new(AtomicU64::new(7));
            let requested = Arc::new(AtomicBool::new(false));
            let budget = ui();
            let mut plan = NativeTextVaultUpgrade::prepare(
                index,
                generation.clone(),
                authorized.clone(),
                requested,
                budget.clone(),
            )
            .unwrap();
            cuts::arm_fault(cut);
            assert!(plan.retry(&mut rng).is_err(), "actual normal3 cut {cut:?}");
            assert!(cuts::take_fault_seen());
            plan.retry(&mut NeverRng).unwrap();
            let vault = plan.into_vault().unwrap();
            assert_eq!(vault.row_count_data().unwrap(), records().len());
            assert!(vault
                .lookup_creation_data([1; 32], [2; 32])
                .unwrap()
                .is_none());
            let mut candidate = vault
                .capture_ui(7, budget.prepare().unwrap())
                .finish()
                .unwrap();
            let capture = vault.admit_ui(&mut candidate).unwrap();
            vault.require_ui(&capture).unwrap();
            authorized.store(0, Ordering::SeqCst);
            generation.store(8, Ordering::SeqCst);
            assert!(vault.require_ui(&capture).is_err());
            drop(vault);
            let mut cold = mount::NativeIndexStore::open_lifecycle3_for_test(
                dir.path(),
                SECRET,
                &mut NeverRng,
                current_policy(),
            )
            .unwrap();
            assert_eq!(cold.row_count_data().unwrap(), records().len());
        }
    }

    #[test]
    fn native_factory_upgrade_unready_transfer_retains_owner_and_close_fences_selected3() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0xcc11);
        let index = index2(dir.path(), &mut rng);
        let generation = Arc::new(AtomicU64::new(7));
        let mut plan = NativeTextVaultUpgrade::prepare(
            index,
            generation,
            Arc::new(AtomicU64::new(7)),
            Arc::new(AtomicBool::new(false)),
            ui(),
        )
        .unwrap()
        .into_vault()
        .unwrap_err();
        plan.retry(&mut rng).unwrap();
        let vault = plan.into_vault().unwrap();
        assert_eq!(vault.row_count_data().unwrap(), records().len());
        vault.close_admission();
        assert!(vault.row_count_data().is_err());
        assert!(vault.lookup_creation_data([1; 32], [2; 32]).is_err());
        drop(vault);
        let mut cold = mount::NativeIndexStore::open_lifecycle3_for_test(
            dir.path(),
            SECRET,
            &mut NeverRng,
            current_policy(),
        )
        .unwrap();
        assert_eq!(cold.row_count_data().unwrap(), records().len());
    }

    struct AuthFixture {
        vault: NativeTextVault,
        budget: NativeUiInvocationBudget,
        pool: CriticalCatalogReadPool,
        generation: Arc<AtomicU64>,
        authorized: Arc<AtomicU64>,
        requested: Arc<AtomicBool>,
    }
    fn auth_fixture(path: &Path, seed: u64) -> AuthFixture {
        let mut rng = ChaCha20Rng::seed_from_u64(seed);
        let pool =
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity()).unwrap();
        let budget = NativeUiInvocationBudget::new(pool.clone()).unwrap();
        let generation = Arc::new(AtomicU64::new(7));
        let authorized = Arc::new(AtomicU64::new(7));
        let requested = Arc::new(AtomicBool::new(false));
        let mut plan = NativeTextVaultUpgrade::prepare(
            index2(path, &mut rng),
            generation.clone(),
            authorized.clone(),
            requested.clone(),
            budget.clone(),
        )
        .unwrap();
        plan.retry(&mut rng).unwrap();
        AuthFixture {
            vault: plan.into_vault().unwrap(),
            budget,
            pool,
            generation,
            authorized,
            requested,
        }
    }
    fn original_index(
        vault: &NativeTextVault,
    ) -> &super::super::super::upgrade_source::owning::Store {
        match &vault.index {
            IndexOwner::Version3(index) => index,
            _ => panic!("real selected3 control"),
        }
    }
    fn wrapper_calls() -> usize {
        super::super::AUTH_VERIFY_CALLS.with(|count| count.replace(0))
    }

    #[test]
    fn native_auth_check_releases_original_slot_and_session_without_retaining_physical_store() {
        let dir = tempfile::tempdir().unwrap();
        let f = auth_fixture(dir.path(), 0xcd01);
        let baseline = f.pool.charged_for_test();
        let prepared = f
            .vault
            .prepare_native_authentication(f.budget.prepare().unwrap());
        assert!(original_index(&f.vault).capture_metadata_work().is_none());
        assert_eq!(
            f.pool.charged_for_test(),
            baseline + super::super::super::native_ui::INVOCATION_BYTES
        );
        wrapper_calls();
        let check = prepared.verify(SECRET).unwrap();
        assert_eq!(wrapper_calls(), 1);
        assert!(check.is_live_cached());
        let mut next = original_index(&f.vault)
            .capture_metadata_work()
            .expect("original physical slot released before finalization");
        assert_eq!(next.row_count_data().unwrap(), records().len());
        drop(next);
        // UI lock is deliberately narrower than whole mount authentication.
        f.generation.store(8, Ordering::SeqCst);
        f.authorized.store(0, Ordering::SeqCst);
        f.requested.store(true, Ordering::SeqCst);
        assert!(check.is_live_cached());
        drop(f.vault);
        assert!(!check.is_live_cached());
        // This is the actual strict3 storage opener and real vault session.
        // A retained Handler.cold/Physical/Current would return VaultBusy here.
        let mut reopened = mount::NativeIndexStore::open_lifecycle3_for_test(
            dir.path(),
            SECRET,
            &mut NeverRng,
            current_policy(),
        )
        .unwrap();
        assert_eq!(reopened.row_count_data().unwrap(), records().len());
        assert!(
            !check.is_live_cached(),
            "replacement must not retarget the original negative"
        );
        drop(reopened);
        drop(check);
        assert_eq!(f.pool.charged_for_test(), 0);
    }

    #[test]
    fn native_auth_check_validates_original_credit_before_wrapper_and_keeps_refusal_payment() {
        let dir = tempfile::tempdir().unwrap();
        let f = auth_fixture(dir.path(), 0xcd02);
        let foreign_pool =
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity()).unwrap();
        let foreign = NativeUiInvocationBudget::new(foreign_pool.clone()).unwrap();
        wrapper_calls();
        let prepared = f
            .vault
            .prepare_native_authentication(foreign.prepare().unwrap());
        assert!(!prepared.is_capture_busy_cached());
        assert!(
            prepared.work.is_some(),
            "the original prepaid capture remains separate from later fee validation"
        );
        assert!(prepared.verify(SECRET).is_err());
        assert_eq!(
            wrapper_calls(),
            0,
            "foreign credit reached actual wrapper verification"
        );
        assert_eq!(foreign_pool.charged_for_test(), 0);
        let busy = original_index(&f.vault).capture_metadata_work().unwrap();
        let baseline = f.pool.charged_for_test();
        let prepared = f
            .vault
            .prepare_native_authentication(f.budget.prepare().unwrap());
        assert!(prepared.is_capture_busy_cached());
        assert_eq!(
            f.pool.charged_for_test(),
            baseline + super::super::super::native_ui::INVOCATION_BYTES,
            "Busy capture refunded the caller's owned fee inside its guard"
        );
        assert!(prepared.verify(SECRET).is_err());
        assert_eq!(wrapper_calls(), 0);
        assert_eq!(f.pool.charged_for_test(), baseline);
        drop(busy);
        assert!(f
            .vault
            .prepare_native_authentication(f.budget.prepare().unwrap())
            .verify(SECRET)
            .is_ok());
    }

    #[test]
    fn native_auth_check_independently_tracks_original_host_gate_and_mount() {
        for n in 0..3 {
            let dir = tempfile::tempdir().unwrap();
            let f = auth_fixture(dir.path(), 0xcd10 + n);
            let check = f
                .vault
                .prepare_native_authentication(f.budget.prepare().unwrap())
                .verify(SECRET)
                .unwrap();
            assert!(check.is_live_cached());
            match n {
                0 => {
                    f.vault.ui.close_first();
                    assert!(original_index(&f.vault).handler_for_test().is_open_cached());
                    assert!(original_index(&f.vault)
                        .actual_store_for_test()
                        .unwrap()
                        .chat_mount
                        .is_live_cached());
                }
                1 => {
                    original_index(&f.vault).close_admission();
                    assert!(check.host.is_open());
                    assert!(original_index(&f.vault)
                        .actual_store_for_test()
                        .unwrap()
                        .chat_mount
                        .is_live_cached());
                }
                _ => {
                    original_index(&f.vault)
                        .actual_store_for_test()
                        .unwrap()
                        .revoke_chat_mount();
                    assert!(check.host.is_open());
                    assert!(original_index(&f.vault).handler_for_test().is_open_cached());
                }
            }
            assert!(
                !check.is_live_cached(),
                "each independent original negative must fence finalization"
            );
        }
    }

    #[test]
    fn native_auth_check_version2_refuses_outside_capture_without_refunding_owned_credit() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0xcd20);
        let pool =
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity()).unwrap();
        let budget = NativeUiInvocationBudget::new(pool.clone()).unwrap();
        let vault = NativeTextVault::from_trusted_host(
            index2(dir.path(), &mut rng),
            Arc::new(AtomicU64::new(7)),
            Arc::new(AtomicU64::new(7)),
            Arc::new(AtomicBool::new(false)),
            budget.clone(),
        )
        .unwrap();
        let baseline = pool.charged_for_test();
        let prepared = vault.prepare_native_authentication(budget.prepare().unwrap());
        assert_eq!(
            pool.charged_for_test(),
            baseline + super::super::super::native_ui::INVOCATION_BYTES
        );
        wrapper_calls();
        assert!(prepared.verify(SECRET).is_err());
        assert_eq!(wrapper_calls(), 0);
        assert_eq!(pool.charged_for_test(), baseline);
    }

    fn ui_io_budget() -> (crate::store::NativeUiStateBudget, CriticalCatalogReadPool) {
        let pool =
            CriticalCatalogReadPool::new(crate::store::NativeUiStateBudget::required_capacity())
                .unwrap();
        (
            crate::store::NativeUiStateBudget::new(pool.clone()).unwrap(),
            pool,
        )
    }
    #[test]
    fn native_ui_state_io_uses_an_independent_slot_and_keeps_missing_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let f = auth_fixture(dir.path(), 0xce01);
        let (budget, pool) = ui_io_budget();
        let index = original_index(&f.vault);
        let request =
            crate::store::critical_namespaces::native_registry::lifecycle::cell::tests::request(
                index,
            );
        let mut index_work = index.capture_metadata_work().unwrap();
        // Leave an ACTUAL uncertain Rename WAL in the index cell, not merely
        // an unused metadata loan. UI sidecar progress must not need Idle.
        use crate::store::persistence::native_registry::operational as cuts;
        cuts::arm_fault(cuts::Fault::IndexStage);
        assert!(index_work
            .rename_metadata_data(&request, &mut ChaCha20Rng::seed_from_u64(0xce04))
            .is_err());
        assert!(cuts::take_fault_seen());
        assert!(f.vault.row_count_data().is_err());
        let missing = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .read()
            .unwrap();
        assert!(missing.bytes().is_none());
        assert!(
            f.vault
                .prepare_ui_state(budget.prepare().unwrap())
                .read()
                .is_err(),
            "one UI slot remains held by its result"
        );
        drop(missing);
        let json = br#"{"version":1,"drafts":{"room":"private"},"readMarks":{}}"#;
        let saved = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .save(json, &mut ChaCha20Rng::seed_from_u64(0xce02))
            .unwrap();
        assert!(saved.is_live_cached());
        drop(saved);
        let read = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .read()
            .unwrap();
        assert_eq!(read.bytes(), Some(json.as_slice()));
        drop(read);
        let saved = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .save(b"", &mut ChaCha20Rng::seed_from_u64(0xce03))
            .unwrap();
        drop(saved);
        let empty = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .read()
            .unwrap();
        assert_eq!(
            empty.bytes(),
            Some(b"".as_slice()),
            "only Missing may become first-run defaults"
        );
        drop(empty);
        assert!(
            f.vault.row_count_data().is_err(),
            "UI IO must not settle the index WAL"
        );
        let (covered, debt) = index_work
            .rename_metadata_data(&request, &mut NeverRng)
            .unwrap();
        assert_eq!(covered.revision, request.expected_revision + 1);
        drop(debt);
        drop(index_work);
        assert_eq!(f.vault.row_count_data().unwrap(), records().len());
        assert_eq!(pool.charged_for_test(), 0);
    }
    #[test]
    fn native_ui_state_io_keeps_actual_session_and_all_buffer_credits_until_collection() {
        let dir = tempfile::tempdir().unwrap();
        let f = auth_fixture(dir.path(), 0xce10);
        let (budget, pool) = ui_io_budget();
        let read = f
            .vault
            .prepare_ui_state(budget.prepare().unwrap())
            .read()
            .unwrap();
        drop(f.vault);
        assert!(!read.is_live_cached());
        assert!(matches!(
            mount::NativeIndexStore::open_lifecycle3_for_test(
                dir.path(),
                SECRET,
                &mut NeverRng,
                current_policy()
            ),
            Err(AppError::Storage(catcoms_storage::StorageError::VaultBusy))
        ));
        assert!(pool.charged_for_test() > 0);
        drop(read);
        let _reopened = mount::NativeIndexStore::open_lifecycle3_for_test(
            dir.path(),
            SECRET,
            &mut NeverRng,
            current_policy(),
        )
        .unwrap();
        assert_eq!(pool.charged_for_test(), 0);
    }
    #[test]
    fn native_ui_target_rejects_live_foreign_origin_before_sidecar_write() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let original = auth_fixture(a.path(), 0xcf01);
        let foreign = auth_fixture(b.path(), 0xcf02);
        let own = Arc::new(
            original
                .vault
                .prepare_native_authentication(original.budget.prepare().unwrap())
                .verify(SECRET)
                .unwrap(),
        );
        let same = Arc::new(
            original
                .vault
                .prepare_native_authentication(original.budget.prepare().unwrap())
                .verify(SECRET)
                .unwrap(),
        );
        let wrong = Arc::new(
            foreign
                .vault
                .prepare_native_authentication(foreign.budget.prepare().unwrap())
                .verify(SECRET)
                .unwrap(),
        );
        assert!(own.same_original(&same));
        assert!(!own.same_original(&wrong));
        assert!(wrong.is_live_cached());
        assert!(own.is_for_original_vault(&original.vault));
        assert!(!wrong.is_for_original_vault(&original.vault));
        let (budget, pool) = ui_io_budget();
        let saved = original
            .vault
            .prepare_ui_state_for_original(budget.prepare().unwrap(), own.clone())
            .save(b"original", &mut ChaCha20Rng::seed_from_u64(0xcf03))
            .unwrap();
        drop(saved);
        let before = fs::read(a.path().join("ui-state.bin")).unwrap();
        assert!(original
            .vault
            .prepare_ui_state_for_original(budget.prepare().unwrap(), wrong.clone())
            .save(b"foreign replacement", &mut NeverRng)
            .is_err());
        assert_eq!(fs::read(a.path().join("ui-state.bin")).unwrap(), before);
        assert!(original
            .vault
            .prepare_ui_state_for_original(budget.prepare().unwrap(), wrong)
            .read()
            .is_err());
        let read = original
            .vault
            .prepare_ui_state_for_original(budget.prepare().unwrap(), same)
            .read()
            .unwrap();
        assert_eq!(read.bytes(), Some(b"original".as_slice()));
        drop(read);
        assert_eq!(pool.charged_for_test(), 0);
    }

    #[test]
    fn native_ui_state_io_pays_each_position_before_capture_and_refunds_busy_outside() {
        let dir = tempfile::tempdir().unwrap();
        let f = auth_fixture(dir.path(), 0xce20);
        let (budget, pool) = ui_io_budget();
        let mut credits = Vec::new();
        for _ in 0..4 {
            credits.push(budget.prepare().unwrap());
        }
        assert!(budget.prepare().is_err());
        assert_eq!(
            pool.charged_for_test(),
            crate::store::NativeUiStateBudget::required_capacity()
        );
        let held = f
            .vault
            .prepare_ui_state(credits.pop().unwrap())
            .read()
            .unwrap();
        let busy = f.vault.prepare_ui_state(credits.pop().unwrap());
        let before = pool.charged_for_test();
        assert_eq!(
            before,
            crate::store::NativeUiStateBudget::required_capacity(),
            "infallible capture must retain its caller's fee"
        );
        assert!(busy.read().is_err());
        assert!(pool.charged_for_test() < before);
        drop(held);
        drop(credits);
        assert_eq!(pool.charged_for_test(), 0);
    }
}
