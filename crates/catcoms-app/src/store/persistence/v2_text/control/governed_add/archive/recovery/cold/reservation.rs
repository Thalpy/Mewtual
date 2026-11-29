//! Retire a first Add reservation whose durable SDK Entry was never made.
//! Only authenticated fresh native startup has this role.
use super::{repair::absent, *};
use crate::store::persistence::v2_member_outbox::fs::{remove_listed, Removal};
use crate::store::persistence::v2_text::control::governed_add::{
    held::{add_stage_path, ADD_STAGES, STAGE},
    request, GovernedAddFenceData, FRAME_BYTES,
};

impl HeldColdFounderGenesis {
    /// A complete private reservation has no governing effect while the
    /// separate SDK Entry is absent. The joiner owns its original request.
    /// Retire only the exact covered local names. No attempt, signature or
    /// MLS work starts during recovery.
    pub(in crate::store) fn retire_first_add_reservation_startup(
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<bool, AppError> {
        if caller.is_cancelled() {
            return Err(refused());
        }
        let (target, _, _) = source.original_target_data();
        let fence_path = add_stage_path(target, STAGE, None)?;
        if absent(&fence_path).is_ok() {
            return Ok(false);
        }
        let fee_bytes = 4 * (request::MAX_BYTES + 1) + 4 * FRAME_BYTES + 6 * MAX_TEXT_PATH;
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or_else(refused)?
            .pending
            .pool;
        let fee = pool.try_reserve(fee_bytes)?;
        fee.validate(pool, fee_bytes)?;
        let mut genesis = Self::capture_selected_genesis(store, source, pin)?;
        let parent = (
            genesis.files.context,
            TextHeadIdData::of_data(&genesis.files.head.frame),
        );
        let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
        let scope = ColdGovernedWriteScope {
            store,
            source,
            root: root.as_ref().ok_or_else(refused)?,
            native: caller,
            parent,
        };
        let mut fence = read_control(&fence_path, FRAME_BYTES)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        GovernedAddFenceData::open_data(&key, &fence.frame)?.require_parent(parent.0, parent.1)?;
        let request_path = add_stage_path(target, request::NAME, None)?;
        let mut request = if absent(&request_path).is_ok() {
            None
        } else {
            let raw = read_control(&request_path, request::MAX_BYTES)?;
            if request::open_record(&key, &fence.frame, &raw.frame)?
                .fetch_verifier
                .is_some()
            {
                return Err(refused());
            }
            Some(raw)
        };
        drop(key);

        let require_unentered = || {
            // Every stage after Request implies possible SDK entry, even
            // if its bytes are torn. Preserve it with every predecessor.
            for name in &ADD_STAGES[2..] {
                absent(&add_stage_path(target, name, None)?)?;
            }
            require_successor_stages_absent(target, parent.1)?;
            let (name, directory, id) = scope.directory_data();
            require_directory_name(name, directory, id)?;
            scope.require_live_cached(parent)
        };
        let require_reservation_parent = |files: &mut ColdFounderGenesisFiles| {
            scope.require_current(parent)?;
            files.origin.original.require_same_original(source)?;
            files.origin.require_named_files(source)?;
            files.require_selected_genesis_names(scope.directory_data())?;
            require_unentered()
        };
        // Always retire Request first. Each covered unlink leaves either a
        // complete Fence-only reservation or the verified clean genesis.
        require_reservation_parent(&mut genesis.files)?;
        require_exact_held(&fence_path, &mut fence)?;
        if let Some(mut request) = request.take() {
            require_exact_held(&request_path, &mut request)?;
            require_unentered()?;
            retire_named_control(target, &request_path, request)?;
        }
        require_reservation_parent(&mut genesis.files)?;
        absent(&request_path)?;
        require_exact_held(&fence_path, &mut fence)?;
        require_unentered()?;
        retire_named_control(target, &fence_path, fence)?;
        require_reservation_parent(&mut genesis.files)?;
        require_add_not_entered(target)?;
        Ok(true)
    }

    /// Cover the selected directory even if a previous startup died after
    /// unlinking the last reservation name and before syncing its parent.
    pub(in crate::store) fn cover_promoted_genesis_startup(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<(), AppError> {
        let parent = (
            self.files.context,
            TextHeadIdData::of_data(&self.files.head.frame),
        );
        let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
        let scope = ColdGovernedWriteScope {
            store,
            source,
            root: root.as_ref().ok_or_else(refused)?,
            native: caller,
            parent,
        };
        let require = |files: &mut ColdFounderGenesisFiles| {
            scope.require_current(parent)?;
            files.origin.original.require_same_original(source)?;
            files.origin.require_named_files(source)?;
            files.require_named_genesis(source)?;
            scope.require_live_cached(parent)
        };
        require(&mut self.files)?;
        crate::store::persistence::sync_directory(scope.directory_data().0).map_err(io)?;
        require(&mut self.files)
    }
}

fn retire_named_control(
    directory: &Path,
    path: &Path,
    held: OpenedTextControl,
) -> Result<(), AppError> {
    if remove_listed(path)? != Removal::Removed {
        return Err(refused());
    }
    // Windows can keep an unlinked name pending until our handle drops.
    drop(held);
    crate::store::persistence::sync_directory(directory).map_err(io)?;
    absent(path)
}

fn io(error: std::io::Error) -> AppError {
    AppError::Io(error.to_string())
}
