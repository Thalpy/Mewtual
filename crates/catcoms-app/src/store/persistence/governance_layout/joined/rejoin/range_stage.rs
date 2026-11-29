//! Held physical inputs to a range rejoin. This reader must never promote
//! a catalog or issue an A2 key. The retired native A1 owner still has to
//! prove registered removal before exercising either authority.
use super::*;
use crate::store::critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat;

pub(in crate::store) struct RangeRejoinStageProof {
    original: OpenedArchiveObject,
    stage: OpenedArchiveObject,
    archive: shared_history::SelectedSharedHistory,
    directory: GovernanceDirectoryCapture,
    mount: std::sync::Arc<()>,
    _physical: catcoms_storage::VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

impl RangeRejoinStageProof {
    pub(in crate::store) fn require(&self, store: &ServerStore) -> Result<(), AppError> {
        store.require_governance_directory_matches_root(&self.directory)?;
        self.require_retained_objects(store)
    }

    fn require_retained_objects(&self, store: &ServerStore) -> Result<(), AppError> {
        if !std::sync::Arc::ptr_eq(&self.mount, &store.registry_mount()) {
            return Err(denied());
        }
        require_clear(store)?;
        self.archive.require_clean_ranges(store)?;
        {
            let mounted = store
                .shared_history_mount
                .try_lock()
                .map_err(|_| denied())?;
            if let Some(mounted) = mounted.as_ref() {
                mounted.require_clean_ranges(store)?;
                if !self.archive.matches_original(mounted)? {
                    return Err(denied());
                }
            }
        }
        for (name, (file, bytes)) in [
            (critical_namespaces::Slot::Current.name(), &self.original),
            (REJOIN_STAGE, &self.stage),
        ] {
            exact_held(
                &fixed(store, false, name)?,
                file,
                session_id(file).map_err(io)?,
                bytes,
            )?;
        }
        self.archive.require_clean_ranges(store)?;
        require_clear(store)
    }
}

fn require_clear(store: &ServerStore) -> Result<(), AppError> {
    store.require_no_prior_governance_declaration_debts()?;
    review_receive::ranges_declaration::require_no_competing_declarations(store)?;
    review_receive::require_no_claim_stage(store)?;
    absent(&fixed(store, false, governance::GOVERNANCE_SEED)?)?;
    absent(&fixed(
        store,
        false,
        critical_namespaces::Slot::Stage.name(),
    )?)?;
    absent(&fixed(store, false, REVIEW_PREDECESSOR)?)?;
    require_no_rejoin_journals(store)
}

impl ServerStore {
    /// Observe a complete Stage for the exact encrypted RangeV2 A1 Current.
    /// A malformed stage grants no reason to clean up either catalog.
    pub(in crate::store) fn capture_range_rejoin_stage(
        &self,
    ) -> Result<Option<RangeRejoinStageProof>, AppError> {
        if !self.uses_ranges_review() {
            return Err(denied());
        }
        require_clear(self)?;
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let Some(stage) = read(
            &fixed(self, false, REJOIN_STAGE)?,
            critical_namespaces::pending_join_codec::MAX_CATALOG_FRAMED,
        )?
        else {
            return Ok(None);
        };
        let mut inventory = self.read_governance_inventory(&fee)?;
        if inventory.seed.is_some() || inventory.stage.is_some() || inventory.marker.is_none() {
            return Err(denied());
        }
        let original = inventory.current.take().ok_or_else(denied)?;
        drop(inventory.marker.take());
        let key = Zeroizing::new(self.keys.db_key()?);
        let domain = self.chat_vault_domain()?;
        rejoin_namespace::verify_framed_ranges_declaration(&key, &original.1, &stage.1, &domain)?;
        let plain = Zeroizing::new(unseal(&key, &unframe(&original.1)?)?);
        let descriptors = self.parse_joined_catalog_descriptors(&plain)?;
        let archive = shared_history::SelectedSharedHistory::capture_indexed_format(
            self,
            descriptors.shared_history.ok_or_else(denied)?,
            descriptors.indexed_history.ok_or_else(denied)?,
            descriptors.layout,
            &key,
            IndexedArchiveFormat::RangesV2,
        )?;
        let observation = RangeRejoinStageProof {
            original,
            stage,
            archive,
            directory: inventory.directory,
            mount: self.registry_mount(),
            _physical: self._session.retain_for_physical_work(),
            _fee: fee,
        };
        self.require_governance_directory_matches_root_if_mounted(&observation.directory)?;
        observation.require_retained_objects(self)?;
        Ok(Some(observation))
    }
}
