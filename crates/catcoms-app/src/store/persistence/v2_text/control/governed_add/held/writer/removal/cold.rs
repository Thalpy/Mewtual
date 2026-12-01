//! Live Remove with the same covered records, on the recovered physical root.
use super::*;
use crate::store::persistence::OriginalBootstrapReadObservation;
use crate::store::RetainedBootstrapSourceData;
use catcoms_replication::chat::V2GeneralCandidate;
use catcoms_rt::RequestCancellation;
use catcoms_sync::owner_v2::{PreparedV2FounderRecoveredAdd, PreparedV2FounderRemoveInstall};

pub(in crate::store) struct PreparedColdGovernedRemove {
    records: RemoveRecords,
    original: OriginalBootstrapReadObservation,
    parent: (TextContextIdData, TextHeadIdData),
    selected: Option<TextHeadIdData>,
    _lease: VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

#[derive(Clone, Copy)]
enum Cut {
    SdkEntry,
    HeaderAttempt,
}

#[cfg(feature = "native-chat-test-hooks")]
thread_local! {
    static REFUSE_SELECTED_REMOVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static REFUSE_RESERVED_REMOVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static REFUSE_REMOVE_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static REFUSE_REMOVE_STAGE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static REFUSE_COMPLETE_REMOVE_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl PreparedColdGovernedRemove {
    #[cfg(feature = "native-chat-test-hooks")]
    pub(in crate::store) fn with_copy_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        Self::with_removal_refusal_for_test(&REFUSE_REMOVE_COPY, run)
    }

    #[cfg(feature = "native-chat-test-hooks")]
    pub(in crate::store) fn with_selected_refusal_for_test<T>(
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        Self::with_removal_refusal_for_test(&REFUSE_SELECTED_REMOVE, run)
    }

    #[cfg(feature = "native-chat-test-hooks")]
    pub(in crate::store) fn with_reserved_refusal_for_test<T>(
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        Self::with_removal_refusal_for_test(&REFUSE_RESERVED_REMOVE, run)
    }

    #[cfg(feature = "native-chat-test-hooks")]
    pub(in crate::store) fn with_staged_refusal_for_test<T>(
        archive_covered: bool,
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        let cut = if archive_covered {
            &REFUSE_COMPLETE_REMOVE_STAGE
        } else {
            &REFUSE_REMOVE_STAGE_ONLY
        };
        Self::with_removal_refusal_for_test(cut, run)
    }

    #[cfg(feature = "native-chat-test-hooks")]
    fn with_removal_refusal_for_test<T>(
        cut: &'static std::thread::LocalKey<std::cell::Cell<bool>>,
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        struct Reset(&'static std::thread::LocalKey<std::cell::Cell<bool>>);
        impl Drop for Reset {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        assert!(!cut.replace(true));
        let _reset = Reset(cut);
        (run(), !cut.get())
    }

    pub(in crate::store) fn prepare(
        (store, source, parent): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
        ),
        admission: OwnerBodyId,
        verifier: [u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        let (_, epoch) = parent.require_current(store, source)?;
        selected_head::next_supported_epoch(epoch)?;
        let (context, head, ..) = parent.writer_parent_data();
        let fee = reserve(
            store,
            PreparedV2FounderRecoveredAdd::recovered_removal_metadata_bytes()
                + 4 * std::mem::size_of::<Self>(),
        )?;
        let lease = store._session.retain_for_physical_work();
        let records = RemoveRecords::prepare(
            store,
            source.original_target_data().0,
            parent,
            admission,
            verifier,
            rng,
        )?;
        parent.require_current(store, source)?;
        Ok(Self {
            records,
            original: source.observe_original(),
            parent: (context, head),
            selected: None,
            _lease: lease,
            _fee: fee,
        })
    }

    pub(in crate::store) fn require_original(
        &self,
        source: &RetainedBootstrapSourceData,
        admission: OwnerBodyId,
    ) -> Result<(), AppError> {
        self.original.require_same_original(source)?;
        if self.records.admission != admission {
            return Err(refused());
        }
        Ok(())
    }

    pub(in crate::store) fn pending_admission(
        &self,
        source: &RetainedBootstrapSourceData,
    ) -> Result<OwnerBodyId, AppError> {
        self.original.require_same_original(source)?;
        if !self.has_entered_intent() {
            return Err(refused());
        }
        Ok(self.records.admission)
    }

    pub(in crate::store) fn has_entered_intent(&self) -> bool {
        self.records.intent.entered_create
    }

    pub(in crate::store) fn selection_entered(&self) -> bool {
        self.records
            .selection
            .as_ref()
            .is_some_and(|selection| selection.entered)
    }

    pub(in crate::store) fn selected_head(&self) -> Option<TextHeadIdData> {
        self.selected
    }

    pub(in crate::store) fn cover_sdk_entry(
        &mut self,
        parent: (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
        ),
        caller: &RequestCancellation,
        authorize: impl FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.cover(parent, caller, Cut::SdkEntry, authorize, || Ok(()))
    }

    pub(in crate::store) fn prepare_outcome(
        &mut self,
        store: &ServerStore,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        self.records.prepare_outcome(store, outcome, rng)
    }

    pub(in crate::store) fn cover_signing_attempt(
        &mut self,
        parent: (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
        ),
        caller: &RequestCancellation,
        authorize: impl FnMut() -> Result<(), AppError>,
        sign: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.cover(parent, caller, Cut::HeaderAttempt, authorize, sign)
    }

    pub(in crate::store) fn prepare_archive(
        &mut self,
        (store, parent): (&ServerStore, &HeldColdFounderAdd),
        header: &SignedOwnerHeader,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        self.records
            .prepare_archive(store, parent.writer_parent_data().4, header, outcome, rng)
    }

    fn cover(
        &mut self,
        (store, source, parent): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
        ),
        caller: &RequestCancellation,
        cut: Cut,
        mut authorize: impl FnMut() -> Result<(), AppError>,
        after: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.original.require_same_original(source)?;
        parent.with_cold_governed_writer(store, source, caller, |scope, require_parent| {
            let directory = scope.directory_data();
            require_inventory(directory.0, self.parent.1, &mut self.records, false)?;
            authorize()?;
            let cover = |record: &mut PreparedSmallControl, path: &Path, max| {
                scope.require_live_cached(self.parent)?;
                record.cover_named(path, max, directory)
            };
            match cut {
                Cut::SdkEntry => self.records.cover_entry(cover)?,
                Cut::HeaderAttempt => self.records.cover_attempt(cover)?,
            }
            let mut prove = || {
                require_parent()?;
                authorize()?;
                require_inventory(directory.0, self.parent.1, &mut self.records, false)?;
                match cut {
                    Cut::SdkEntry => self.records.require_entry()?,
                    Cut::HeaderAttempt => self.records.require_attempt()?,
                }
                scope.require_live_cached(self.parent)
            };
            prove()?;
            let result = after();
            prove()?;
            result
        })
    }

    /// Select and install the very same closed SDK and verified successor.
    /// If the rename happened before cancellation, exact retry reopens the
    /// same held child rather than writing the original decision again.
    pub(in crate::store) fn select_archive(
        &mut self,
        (store, source, parent): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
        ),
        (install, candidate): (
            PreparedV2FounderRemoveInstall<'_>,
            &mut Option<V2GeneralCandidate>,
        ),
        caller: &RequestCancellation,
        mut authorize: impl FnMut() -> Result<(), AppError>,
    ) -> Result<TextHeadIdData, AppError> {
        self.original.require_same_original(source)?;
        parent.with_cold_governed_selection(
            store,
            source,
            caller,
            |scope, original, verifier, require_archive| {
                authorize()?;
                install
                    .check_host_selection_data(verifier, candidate.as_ref().ok_or_else(refused)?)?;
                let directory = scope.directory_data();
                let target = directory.0;
                let head_path = fixed_child(target, "head.bin")?;
                let parent_is_named = require_exact_held(&head_path, original).is_ok();
                require_inventory(target, self.parent.1, &mut self.records, !parent_is_named)?;
                self.records.require_attempt()?;
                let stage = &self.records.paths[4];
                let selected = self.records.selection.as_mut().ok_or_else(refused)?;
                if selected.expected != install.expected_data()
                    || (!parent_is_named && !selected.entered)
                {
                    return Err(refused());
                }
                if parent_is_named {
                    selected.cover_staged(stage, |record, path, cap| {
                        record.cover_named(path, cap, directory)
                    })?;
                    let mut entered = selected.entered;
                    let result = select_named_head(
                        directory,
                        stage,
                        &head_path,
                        original,
                        &mut entered,
                        || {
                            require_archive()?;
                            authorize()?;
                            require_no_add(target, self.parent.1)?;
                            self.records
                                .intent
                                .require_covered(&self.records.paths[0])?;
                            self.records.entry.require_covered(&self.records.paths[1])?;
                            self.records
                                .outcome
                                .as_mut()
                                .ok_or_else(refused)?
                                .data
                                .require_covered(&self.records.paths[2])?;
                            self.records
                                .attempt
                                .as_mut()
                                .ok_or_else(refused)?
                                .require_covered(&self.records.paths[3])?;
                            selected.require_staged_outputs(stage)?;
                            authorize()?;
                            scope.require_live_cached(self.parent)
                        },
                    );
                    selected.entered = entered;
                    result?;
                }
                let head = TextHeadIdData::of_data(selected.head.covered_frame()?);
                crate::store::persistence::sync_directory(target).map_err(io)?;
                require_archive()?;
                authorize()?;
                require_absent(stage)?;
                require_no_add(target, self.parent.1)?;
                require_successor_stages_absent(target, head)?;
                selected.archive.require_covered(&selected.path)?;
                selected.head.require_covered(&head_path)?;
                self.records.require_attempt()?;
                authorize()?;
                scope.require_live_cached(self.parent)?;
                #[cfg(feature = "native-chat-test-hooks")]
                if REFUSE_SELECTED_REMOVE.replace(false) {
                    return Err(refused());
                }
                install.finish_host_selected(verifier, candidate)?;
                self.selected = Some(head);
                if let Some(selected) = self.records.selection.as_mut() {
                    selected.retire_copy(target, &head_path, || {
                        require_archive()?;
                        authorize()?;
                        scope.require_live_cached(self.parent)
                    });
                }
                Ok(head)
            },
        )
    }
}

pub(super) fn require_no_add(target: &Path, parent: TextHeadIdData) -> Result<(), AppError> {
    // Index zero is shared with the exact owned Remove intent.
    for name in &ADD_STAGES[1..] {
        require_absent(&governed_add_successor_child(
            target,
            name,
            parent.as_bytes(),
        )?)?;
    }
    require_absent(&governed_add_successor_child(
        target,
        ADD_OUTPUT_PAIR,
        parent.as_bytes(),
    )?)
}

fn require_inventory(
    target: &Path,
    parent: TextHeadIdData,
    records: &mut RemoveRecords,
    selected: bool,
) -> Result<(), AppError> {
    require_no_add(target, parent)?;
    let known = [
        Some(&mut records.intent),
        Some(&mut records.entry),
        records.outcome.as_mut().map(|outcome| &mut outcome.data),
        records.attempt.as_mut(),
        records
            .selection
            .as_mut()
            .map(|selection| &mut selection.head),
    ];
    for (index, (path, record)) in records.paths.iter().zip(known).enumerate() {
        match record {
            Some(record) if record.covered && !(selected && index == 4) => {
                record.require_covered(path)?
            }
            Some(record) if record.entered_create && !(selected && index == 4) => {}
            _ => require_absent(path)?,
        }
    }
    if !selected {
        let path = governed_add_successor_child(target, REMOVE_OUTPUT_PAIR, parent.as_bytes())?;
        match records
            .selection
            .as_mut()
            .and_then(|selection| selection.copy.as_mut())
        {
            Some(copy) if copy.record.covered => copy.record.require_covered(&path)?,
            Some(copy) if copy.record.entered_create && copy.record.original.is_some() => {
                require_named(&path, copy.record.original.as_ref().ok_or_else(refused)?)?;
            }
            _ => require_absent(&path)?,
        }
    }
    Ok(())
}
