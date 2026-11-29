//! Retire an Add or Remove reservation whose durable SDK Entry was never made.
//! Only authenticated fresh native startup has this role.
use super::{
    repair::{absent, require_consumed_stage_absent, FIRST_OUTPUT_PAIR},
    *,
};
use crate::store::persistence::v2_member_outbox::fs::{remove_listed, Removal};
use crate::store::persistence::v2_text::control::governed_add::{
    held::{
        add_stage_path, open_remove_intent, ADD_OUTPUT_PAIR, ADD_STAGES, REMOVE_INTENT_MAX,
        REMOVE_STAGES, STAGE,
    },
    request, GovernedAddFenceData, FENCE_VERSION, FRAME_BYTES, REMOVE_WAL_VERSION, WAL_TAG,
};
use crate::store::persistence::v2_text::io::governed_add_successor_child;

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
        let output_pair = fixed_child(target, FIRST_OUTPUT_PAIR)?;
        absent(&output_pair)?;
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
        let fence = read_control(&fence_path, FRAME_BYTES)?;
        retire_add_names(&scope, None, fence_path, fence, || {
            let files = &mut genesis.files;
            scope.require_current(parent)?;
            absent(&output_pair)?;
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
    /// Later reservations bind their exact selected archive predecessor.
    /// Startup can retire either role only ahead of SDK Entry.
    pub(in crate::store) fn retire_later_membership_reservation_startup(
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
            ColdSuccessorRead::ReservedMembership(digest),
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
        let mut reservation = read_control(&stage, FRAME_BYTES.max(REMOVE_INTENT_MAX))?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let version = reservation_version(&key, &reservation.frame)?;
        if version == REMOVE_WAL_VERSION {
            let target_admission = open_remove_intent(
                &reservation.frame,
                &key,
                digest,
                parent.0,
                selected.files.selected.archive,
            )?;
            selected.require_removable_admission(source, target_admission)?;
        } else if version != FENCE_VERSION {
            return Err(refused());
        }
        drop(key);

        let mut require_parent = || {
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
        };
        if version == FENCE_VERSION {
            retire_add_names(&scope, Some(digest), stage, reservation, require_parent)?;
        } else {
            let (_, directory, id) = scope.directory_data();
            require_parent()?;
            require_exact_held(&stage, &mut reservation)?;
            require_no_sdk_entry(target, digest, Some(digest))?;
            absent(&add_stage_path(target, request::NAME, Some(digest))?)?;
            require_directory_name(target, directory, id)?;
            scope.require_live_cached(parent)?;
            retire_named_control(target, &stage, reservation)?;
            require_parent()?;
        }
        require_successor_stages_absent(target, digest)?;
        Ok(true)
    }

    fn require_removable_admission(
        &self,
        source: &RetainedBootstrapSourceData,
        admission: OwnerBodyId,
    ) -> Result<(), AppError> {
        let founder = source
            .data()
            .genesis_public_data()
            .admission_data()
            .admission_id();
        if admission.as_bytes() == founder.as_bytes() {
            return Err(refused());
        }
        let image = match &self.recovered {
            ColdRecoveredArchive::First(first) => first.image_data()?,
            ColdRecoveredArchive::Later(chain) => {
                &chain.public_steps().last().ok_or_else(refused)?.image
            }
        };
        if !StateFrame::decode(image)
            .map_err(|_| refused())?
            .slots()
            .any(|slot| slot.admission == admission)
        {
            return Err(refused());
        }
        Ok(())
    }
}

fn reservation_version(key: &[u8; 32], frame: &[u8]) -> Result<u16, AppError> {
    // Both roles occupy the same name and use the same authenticated WAL
    // envelope. Select one decoder once, before checking its complete role.
    let key = GovernedAddFenceData::wal_key(key);
    let plain = Zeroizing::new(unseal(&key, &unframe(frame)?)?);
    let mut decoder = catcoms_wire::Decoder::new(&plain);
    if field(&mut decoder, WAL_TAG.len())? != WAL_TAG {
        return Err(refused());
    }
    decoder.get_u16().map_err(|_| refused())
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

pub(super) fn require_no_sdk_entry(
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
            let path = governed_add_successor_child(target, name, parent.as_bytes())?;
            absent(&path)?;
        }
        absent(&governed_add_successor_child(
            target,
            ADD_OUTPUT_PAIR,
            parent.as_bytes(),
        )?)?;
        Ok(())
    } else {
        require_successor_stages_absent(target, head)
    }
}

fn retire_add_names(
    scope: &ColdGovernedWriteScope<'_>,
    suffix: Option<TextHeadIdData>,
    fence_path: PathBuf,
    mut fence: OpenedTextControl,
    mut require_parent: impl FnMut() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let parent = scope.parent;
    let (target, directory, id) = scope.directory_data();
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
        require_no_sdk_entry(target, parent.1, suffix)?;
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

pub(super) fn retire_named_control(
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
