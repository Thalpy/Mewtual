//! A cold, explicitly indexed opener's continuously held ordinary JOIN pair.
//!
//! This is not another JOIN repairer. The common authenticated settler alone
//! moves/removes Stage. This loan keeps its exact physical inputs and the
//! archive selection alive across native inspection and that common operation.
use super::*;
use critical_namespaces::pending_join::{Opened, Settle};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const PAIR_FEE: usize = 4 * governance::codec::MAX_CATALOG_FRAME
    + 2 * governance::codec::MAX_MARKER_FRAME
    + 2 * critical_namespaces::member_outbox_layout::codec::MAX_MARKER_FRAME
    + 64 * 1024;
const _: () = assert!(
    8 * (std::mem::size_of::<IndexedJoinStage>()
        + std::mem::size_of::<std::sync::Arc<IndexedJoinStage>>()
        + std::mem::size_of::<ColdJoinedSelection>())
        + 4096
        <= 64 * 1024
);

#[cfg(test)]
type BeforeChange = Option<Box<dyn FnOnce()>>;
#[cfg(test)]
thread_local! { static BEFORE_CHANGE: std::cell::RefCell<BeforeChange> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
pub(in crate::store) fn set_indexed_join_before_change_for_test(hook: Box<dyn FnOnce()>) {
    BEFORE_CHANGE.with(|slot| assert!(slot.borrow_mut().replace(hook).is_none()));
}

pub(in crate::store) struct IndexedJoinStage {
    original: OpenedArchiveObject,
    stage: OpenedArchiveObject,
    directory: GovernanceDirectoryCapture,
    governance: OpenedArchiveObject,
    member_marker: OpenedArchiveObject,
    member_parent: crate::store::persistence::v2_member_outbox::fs::HeldDirectory,
    decision: Settle,
    selected: AtomicBool,
    _lease: catcoms_storage::VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

impl IndexedJoinStage {
    pub(super) fn capture_if_staged(store: &ServerStore) -> Result<Option<Arc<Self>>, AppError> {
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let inventory = store.read_governance_inventory(&fee)?;
        let Some(stage) = inventory.stage else {
            return Ok(None);
        };
        if inventory.seed.is_some() {
            return Err(denied());
        }
        require_no_other_debt(store)?;
        Self::capture(
            store,
            inventory.current.ok_or_else(denied)?,
            stage,
            inventory.directory,
            inventory.marker.ok_or_else(denied)?,
        )
        .map(Some)
    }

    pub(super) fn require_captured_pair(
        &self,
        current: (&File, &[u8]),
        stage: Option<(&File, &[u8])>,
        directory: &GovernanceDirectoryCapture,
    ) -> Result<(), AppError> {
        if directory.identity != self.directory.identity {
            return Err(denied());
        }
        let stage = stage.ok_or_else(denied)?;
        for (actual, expected) in [(current, &self.original), (stage, &self.stage)] {
            if session_id(actual.0).map_err(io)? != session_id(&expected.0).map_err(io)?
                || actual.1 != expected.1.as_slice()
            {
                return Err(denied());
            }
        }
        Ok(())
    }

    pub(super) fn capture(
        store: &ServerStore,
        original: OpenedArchiveObject,
        stage: OpenedArchiveObject,
        directory: GovernanceDirectoryCapture,
        governance: OpenedArchiveObject,
    ) -> Result<Arc<Self>, AppError> {
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let fee = policy.current.archive.pending.pool.try_reserve(PAIR_FEE)?;
        let format = store
            .current_layout_policy
            .as_ref()
            .and_then(|p| p.native_registry.as_ref())
            .and_then(|h| h.lifecycle())
            .and_then(|h| h.indexed_history_format())
            .ok_or_else(denied)?;
        // Both frames must be complete in the SAME configured grammar. The
        // established inspector supplies duplicate/successor semantics; no
        // plaintext status or caller hash can authorize a different relation.
        store.require_indexed_catalog_format(format, &original.1)?;
        store.require_indexed_catalog_format(format, &stage.1)?;
        let opened = store.inspect_pending_join_catalog()?;
        if matches!(opened.settle, Settle::None) {
            return Err(denied());
        }
        let member_marker = read(
            &fixed(
                store,
                true,
                critical_namespaces::member_outbox_layout::MEMBER_OUTBOX_MARKER,
            )?,
            critical_namespaces::member_outbox_layout::codec::MAX_MARKER_FRAME,
        )?
        .ok_or_else(denied)?;
        let member_parent =
            crate::store::persistence::v2_member_outbox::fs::HeldDirectory::open(fixed(
                store,
                true,
                critical_namespaces::member_outbox_layout::MEMBER_OUTBOX_PARENT,
            )?)?;
        let value = Arc::new(Self {
            original,
            stage,
            directory,
            governance,
            member_marker,
            member_parent,
            decision: opened.settle,
            selected: AtomicBool::new(false),
            _lease: store._session.retain_for_physical_work(),
            _fee: fee,
        });
        value.require_opened(store, &opened)?;
        Ok(value)
    }

    pub(super) fn original(&self) -> (&File, &[u8]) {
        (&self.original.0, &self.original.1)
    }

    fn chosen(&self) -> &OpenedArchiveObject {
        match self.decision {
            Settle::PromoteStage => &self.stage,
            Settle::DuplicateStage => &self.original,
            Settle::None => unreachable!("a staged loan always owns a Stage decision"),
        }
    }

    pub(super) fn clone_chosen(&self) -> Result<OpenedArchiveObject, AppError> {
        let chosen = self.chosen();
        Ok((
            chosen.0.try_clone().map_err(io)?,
            Zeroizing::new(chosen.1.to_vec()),
        ))
    }

    pub(super) fn require(&self, store: &ServerStore) -> Result<(), AppError> {
        require_no_other_debt(store)?;
        store.require_governance_directory_matches_root_if_mounted(&self.directory)?;
        self.member_parent.require()?;
        for (name, (file, bytes)) in [
            (governance::GOVERNANCE_MARKER, &self.governance),
            (
                critical_namespaces::member_outbox_layout::MEMBER_OUTBOX_MARKER,
                &self.member_marker,
            ),
        ] {
            exact_held(
                &fixed(store, true, name)?,
                file,
                session_id(file).map_err(io)?,
                bytes,
            )?;
        }
        self.require_pair_bytes(store)
    }

    fn require_pair_bytes(&self, store: &ServerStore) -> Result<(), AppError> {
        let current = fixed(store, false, critical_namespaces::Slot::Current.name())?;
        let stage = fixed(store, false, critical_namespaces::Slot::Stage.name())?;
        if self.selected.load(Ordering::Acquire) {
            let chosen = self.chosen();
            absent(&stage)?;
            exact_held(
                &current,
                &chosen.0,
                session_id(&chosen.0).map_err(io)?,
                &chosen.1,
            )?;
        } else {
            exact_held(
                &current,
                &self.original.0,
                session_id(&self.original.0).map_err(io)?,
                &self.original.1,
            )?;
            exact_held(
                &stage,
                &self.stage.0,
                session_id(&self.stage.0).map_err(io)?,
                &self.stage.1,
            )?;
        }
        // No further parent walk after the exact pair bytes. The common
        // mutator invokes this at its final pre-change edge after all fsyncs.
        Ok(())
    }

    pub(super) fn require_selected(&self, store: &ServerStore) -> Result<(), AppError> {
        if !self.selected.load(Ordering::Acquire) {
            return Err(denied());
        }
        self.require(store)
    }

    pub(super) fn require_unselected(&self, store: &ServerStore) -> Result<(), AppError> {
        if self.selected.load(Ordering::Acquire) {
            return Err(denied());
        }
        self.require(store)
    }

    fn require_opened(&self, store: &ServerStore, opened: &Opened) -> Result<(), AppError> {
        let same_decision = matches!(
            (self.decision, opened.settle),
            (Settle::DuplicateStage, Settle::DuplicateStage)
                | (Settle::PromoteStage, Settle::PromoteStage)
        );
        if !same_decision
            || session_id(opened.current.as_ref().ok_or_else(denied)?).map_err(io)?
                != session_id(&self.original.0).map_err(io)?
            || session_id(opened.stage.as_ref().ok_or_else(denied)?).map_err(io)?
                != session_id(&self.stage.0).map_err(io)?
            || opened.selected.framed != *blake3::hash(&self.chosen().1).as_bytes()
        {
            return Err(denied());
        }
        opened.validate_original(store)?;
        self.require_unselected(store)
    }

    /// Called immediately after the actual common rename/unlink, before its
    /// fallible parent barrier. Never infer selection from a missing Stage.
    pub(in crate::store) fn record_selected(&self) {
        self.selected.store(true, Ordering::Release);
    }
}

fn require_no_other_debt(store: &ServerStore) -> Result<(), AppError> {
    use crate::store::persistence::native_registry::{lifecycle, operational};
    use critical_namespaces::native_registry::preparation as native;
    store.require_no_prior_governance_declaration_debts()?;
    if store.uses_ranges_review() {
        review_receive::ranges_declaration::require_no_other_debt(store)?;
        review_receive::require_no_claim_stage(store)?;
    } else {
        indexed_history_declaration::require_no_successor_evidence(store)?;
    }
    for (root, name) in [
        (false, governance::GOVERNANCE_SEED),
        (false, indexed_history_declaration::CLAIM_STAGE_NAME),
        (false, shared_history::CLAIM_STAGE_NAME),
        (false, native::SEED_NAME),
        (false, operational::UPGRADE_SEED_NAME),
        (false, lifecycle::UPGRADE_SEED_NAME),
        (true, operational::UPGRADE_INDEX_NAME),
        (true, operational::UPGRADE_MARKER_NAME),
        (true, lifecycle::UPGRADE_INDEX_NAME),
        (true, lifecycle::UPGRADE_MARKER_NAME),
        (true, native::INDEX_STAGE_NAME),
    ] {
        absent(&fixed(store, root, name)?)?;
    }
    Ok(())
}

impl ServerStore {
    #[cfg(test)]
    pub(in crate::store) fn indexed_join_before_change_for_test(&self) {
        BEFORE_CHANGE.with(|slot| {
            if let Some(hook) = slot.borrow_mut().take() {
                hook();
            }
        });
    }
    /// Borrow only the already retained cold selection. Runtime JOIN and all
    /// nonindexed constructors keep their established path and cannot mint it.
    pub(in crate::store) fn indexed_join_stage_for_settlement(
        &self,
        opened: &Opened,
    ) -> Result<Option<Arc<IndexedJoinStage>>, AppError> {
        let slot = self.joined_pin_selection.lock().map_err(|_| denied())?;
        let Some(selected) = slot.as_ref() else {
            return Ok(None);
        };
        let Some(pair) = &selected.indexed_join else {
            return Ok(None);
        };
        selected.require(self)?;
        pair.require_opened(self, opened)?;
        Ok(Some(pair.clone()))
    }

    pub(in crate::store) fn require_indexed_join_before_change(
        &self,
        pair: &Arc<IndexedJoinStage>,
        opened: &Opened,
    ) -> Result<(), AppError> {
        let slot = self.joined_pin_selection.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        if !Arc::ptr_eq(selected.indexed_join.as_ref().ok_or_else(denied)?, pair) {
            return Err(denied());
        }
        // Reprove lower originals and exact retained archive Head/markers
        // after the common fsyncs, then exact pair bytes LAST before rename.
        selected.require(self)?;
        pair.require_opened(self, opened)?;
        // Output custody follows the slow lower-file/debt walk. No second
        // parent reproof may move the final exact Stage-byte comparison away
        // from the common rename edge.
        selected
            .shared_history
            .as_ref()
            .ok_or_else(denied)?
            .require(self)?;
        pair.require_pair_bytes(self)
    }

    pub(in crate::store) fn require_indexed_join_after_change(
        &self,
        pair: &Arc<IndexedJoinStage>,
    ) -> Result<(), AppError> {
        let slot = self.joined_pin_selection.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        if !Arc::ptr_eq(selected.indexed_join.as_ref().ok_or_else(denied)?, pair) {
            return Err(denied());
        }
        selected.require(self)?;
        pair.require_selected(self)
    }
}
