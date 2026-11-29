//! Retire an Add reservation whose durable SDK Entry was never made.
//! Only authenticated fresh native startup has this role.
use super::{
    repair::{absent, require_consumed_stage_absent},
    *,
};
use crate::store::persistence::v2_member_outbox::fs::{remove_listed, Removal};
use crate::store::persistence::v2_text::control::governed_add::{
    held::{add_stage_path, ADD_STAGES, REMOVE_STAGES, STAGE},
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
        let _fee = reserve_recovery(store)?;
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
        retire_add_names(&scope, None, fence_path, || {
            let files = &mut genesis.files;
            scope.require_current(parent)?;
            files.origin.original.require_same_original(source)?;
            files.origin.require_named_files(source)?;
            files.require_selected_genesis_names(scope.directory_data())
        })?;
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

impl HeldColdFounderAdd {
    /// Later Add reservations bind their exact selected archive predecessor.
    /// Startup can retire them only ahead of SDK Entry; the stored fetch
    /// verifier is authenticated data and supplies no request authority here.
    pub(in crate::store) fn retire_later_add_reservation_startup(
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<bool, AppError> {
        if caller.is_cancelled() {
            return Err(refused());
        }
        let _fee = reserve_recovery(store)?;
        let (target, _, _) = source.original_target_data();
        let observed = read_control(
            &fixed_child(target, "head.bin")?,
            crate::store::persistence::v2_text::head::MAX_TEXT_HEAD_FRAME
                .max(selected_head::FRAME_LEN),
        )?;
        let digest = TextHeadIdData::of_data(&observed.frame);
        let stage = add_stage_path(target, STAGE, Some(digest))?;
        if absent(&stage).is_ok() {
            return Ok(false);
        }
        let mut selected = Self::capture_selected_membership(
            store,
            source,
            pin,
            ColdSuccessorRead::ReservedAdd(digest),
        )?;
        if observed.id != selected.files.head.id {
            return Err(refused());
        }
        drop(observed);
        let parent = (selected.files.selected.transition.context, digest);
        let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
        let scope = ColdGovernedWriteScope {
            store,
            source,
            root: root.as_ref().ok_or_else(refused)?,
            native: caller,
            parent,
        };
        retire_add_names(&scope, Some(digest), stage, || {
            scope.require_current(parent)?;
            selected
                .files
                .origin
                .original
                .require_same_original(source)?;
            selected.files.origin.require_named_files(source)?;
            selected.files.require_named_parent(source)?;
            selected.recovered.require_predecessor_contents(source)?;
            require_consumed_stage_absent(target, selected.files.selected)
        })?;
        require_successor_stages_absent(target, digest)?;
        Ok(true)
    }
}

fn reserve_recovery(store: &ServerStore) -> Result<CatalogReadReservation, AppError> {
    let bytes = 4 * (request::MAX_BYTES + 1)
        + 4 * FRAME_BYTES
        + 8 * MAX_TEXT_PATH
        + crate::store::persistence::v2_text::head::MAX_TEXT_HEAD_FRAME;
    let pool = &store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool;
    let fee = pool.try_reserve(bytes)?;
    fee.validate(pool, bytes)?;
    Ok(fee)
}

pub(super) fn require_only_add_reservation(
    target: &Path,
    head: TextHeadIdData,
    suffix: Option<TextHeadIdData>,
) -> Result<(), AppError> {
    for name in &ADD_STAGES[2..] {
        absent(&add_stage_path(target, name, suffix)?)?;
    }
    if let Some(parent) = suffix {
        if parent != head {
            return Err(refused());
        }
        for name in REMOVE_STAGES {
            let path = crate::store::persistence::v2_text::io::governed_add_successor_child(
                target,
                name,
                parent.as_bytes(),
            )?;
            absent(&path)?;
        }
        Ok(())
    } else {
        require_successor_stages_absent(target, head)
    }
}

fn retire_add_names(
    scope: &ColdGovernedWriteScope<'_>,
    suffix: Option<TextHeadIdData>,
    fence_path: PathBuf,
    mut require_parent: impl FnMut() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let parent = scope.parent;
    let (target, directory, id) = scope.directory_data();
    let mut fence = read_control(&fence_path, FRAME_BYTES)?;
    let key = Zeroizing::new(scope.store.keys.db_key()?);
    GovernedAddFenceData::open_data(&key, &fence.frame)?.require_parent(parent.0, parent.1)?;
    let request_path = add_stage_path(target, request::NAME, suffix)?;
    let request = if absent(&request_path).is_ok() {
        None
    } else {
        let raw = read_control(&request_path, request::MAX_BYTES)?;
        if request::open_record(&key, &fence.frame, &raw.frame)?
            .fetch_verifier
            .is_some()
            != suffix.is_some()
        {
            return Err(refused());
        }
        Some(raw)
    };
    drop(key);
    let require_unentered = || {
        // Any file after Request, including torn Entry, blocks retirement.
        require_only_add_reservation(target, parent.1, suffix)?;
        require_directory_name(target, directory, id)?;
        scope.require_live_cached(parent)
    };
    // Request first leaves the exact Fence-only state for a cold retry.
    require_parent()?;
    require_exact_held(&fence_path, &mut fence)?;
    if let Some(mut request) = request {
        require_exact_held(&request_path, &mut request)?;
        require_unentered()?;
        retire_named_control(target, &request_path, request)?;
    }
    require_parent()?;
    require_exact_held(&fence_path, &mut fence)?;
    require_unentered()?;
    absent(&request_path)?;
    retire_named_control(target, &fence_path, fence)?;
    require_parent()?;
    require_unentered()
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
