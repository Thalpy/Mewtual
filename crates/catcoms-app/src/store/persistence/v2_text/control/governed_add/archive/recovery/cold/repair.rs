//! Completion-only recovery for an already stored membership step. A restarted
//! owner never adopts a partial stage, enters a key, or resumes MLS work.
use super::super::super::held::{
    add_stage_path, read_removal_record, retire_named_control, retire_remove_copy,
    select_named_head, ADD_OUTPUT_PAIR, ADD_STAGES, REMOVE_OUTPUT_PAIR, REMOVE_STAGES, STAGE,
};
use super::super::super::removal::{self, RemovalRecord};
use super::*;
use crate::store::persistence::v2_text::io::governed_add_successor_child;
use selected_head::GovernedHeadKind;
use std::fs::OpenOptions;

mod add_journal;
mod first_response;
mod later_response;
mod remove_copy;
pub(super) use first_response::FIRST_OUTPUT_PAIR;
use first_response::{FirstOutputRole, ObservedLaterMembership};

struct CompleteStagedMembership {
    origin: ColdFounderOrigin,
    parent: OpenedTextControl,
    child: (PathBuf, OpenedTextControl),
    archive: (PathBuf, OpenedTextControl),
    stages: Vec<(PathBuf, OpenedTextControl)>,
    scratch: Option<OutputCopy>,
    predecessors: CompleteStagedPredecessors,
    selected: selected_head::GovernedHeadData,
    parent_id: TextHeadIdData,
    _lease: VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

struct OutputCopy {
    path: PathBuf,
    file: OpenedTextControl,
    // The first Add's main reservation already pays for this buffer.
    _additional_fee: Option<CatalogReadReservation>,
}

struct OriginalLaterSelection {
    origin: ColdFounderOrigin,
    parent: OpenedTextControl,
    parent_id: TextHeadIdData,
    initial: ReplayAnchor,
    names: (PathBuf, PathBuf),
    fee: CatalogReadReservation,
    lease: VaultPhysicalWorkLease,
}

#[expect(
    clippy::large_enum_variant,
    reason = "The completion reservation includes the full inline predecessor proof."
)]
enum CompleteStagedPredecessors {
    First(ColdFounderGenesisPages),
    Later(RecoveredArchiveChain),
}

impl HeldColdFounderAdd {
    /// An authenticated membership step already named by Head can be the result
    /// of an interrupted rename. Cover those same named objects before
    /// startup exposes the recovered row. No stage is recreated.
    pub(in crate::store) fn cover_selected_membership_startup(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<(), AppError> {
        // The warm first Add uses the base journal names. Later Adds share
        // the exact encrypted predecessor digest as their name suffix.
        self.files.origin.original.require_same_original(source)?;
        self.core.as_ref().ok_or_else(refused)?;
        let parent = (
            self.files.selected.transition.context,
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
        let target = scope.directory_data().0;
        let require = |files: &mut ColdFounderFiles| {
            scope.require_current(parent)?;
            self.recovered.require_predecessor_contents(source)?;
            files.origin.require_named_files(source)?;
            files.require_named_parent(source)?;
            require_successor_stages_absent(target, parent.1)?;
            require_consumed_stage_absent(target, files.selected)?;
            scope.require_live_cached(parent)
        };
        require(&mut self.files)?;
        sync_existing(&self.files.archive_path, &mut self.files.archive)?;
        sync_existing(&fixed_child(target, "head.bin")?, &mut self.files.head)?;
        crate::store::persistence::sync_directory(target).map_err(io)?;
        require(&mut self.files)
    }

    /// Try to cover one complete original successor before normal cold
    /// attachment. The physical vault and original founder remain held.
    /// No receipt or join response is released by the repair.
    pub(in crate::store) fn complete_staged_membership(
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        caller: &catcoms_rt::RequestCancellation,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<bool, AppError> {
        // Choose the first-output recovery role before taking any competing
        // held observations. A refused proof cannot adopt fresh file names
        // by falling through to another reader in this same startup.
        let observed = first_response::complete_first_response(store, source, pin, caller, rng)?;
        let repair = match observed {
            FirstOutputRole::First(original) => Some(*original),
            FirstOutputRole::Later(original) => {
                CompleteStagedMembership::capture(store, source, pin, caller, Some(original), rng)?
            }
            FirstOutputRole::Absent => {
                CompleteStagedMembership::capture(store, source, pin, caller, None, rng)?
            }
        };
        let Some(mut repair) = repair else {
            return Ok(false);
        };
        repair.cover_selection(store, source, caller)?;
        Ok(true)
    }
}

pub(super) fn require_consumed_stage_absent(
    target: &Path,
    selected: selected_head::GovernedHeadData,
) -> Result<(), AppError> {
    let before = selected.transition.before_head;
    let stage = match selected.kind {
        GovernedHeadKind::FirstAdd => add_stage_path(target, selected_head::NAME, None)?,
        GovernedHeadKind::Add => add_stage_path(target, selected_head::NAME, Some(before))?,
        GovernedHeadKind::Remove => removal_stage(target, before)?,
    };
    absent(&stage)
}

impl CompleteStagedMembership {
    fn capture(
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        caller: &catcoms_rt::RequestCancellation,
        observed_later: Option<Box<ObservedLaterMembership>>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<Self>, AppError> {
        if caller.is_cancelled() {
            return Err(refused());
        }
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or_else(refused)?
            .pending
            .pool;
        // Charge the archive, its plaintext and the exact original journals
        // alongside replay. First Add also holds the initial selected pages.
        const FEE: usize = RecoveredArchiveChain::invoice_bytes()
            + 5 * (MAX_BYTES + 1)
            + 22 * MAX_TEXT_PATH
            + 8 * SEED_FRAME_LIMIT
            + 4 * std::mem::size_of::<CompleteStagedMembership>();
        let fee = pool.try_reserve(FEE)?;
        fee.validate(pool, FEE)?;
        let lease = store._session.retain_for_physical_work();
        let genesis = source.data().genesis_public_data();
        let trusted = GenesisPublicData {
            profile: genesis.profile_data(),
            admission: genesis.admission_data(),
            header: genesis.header_data(),
            image: genesis.image_data(),
        };
        let target = source.original_target_data().0;
        let first_stage = add_stage_path(target, selected_head::NAME, None)?;
        // A present base journal must pass the first-Add proof. It cannot
        // fall through to a different successor if it is partial or invalid.
        if !is_absent(&first_stage) {
            if observed_later.is_some() {
                return Err(refused());
            }
            let child = read_control(&first_stage, selected_head::FRAME_LEN)?;
            return Self::capture_first(
                store,
                source,
                pin,
                &trusted,
                (first_stage, child),
                (fee, lease),
            )
            .map(Some);
        }
        let head_path = fixed_child(target, "head.bin")?;
        let (opened, mut parent) = if let Some(original) = observed_later {
            // The new reservation now pays for the inherited physical
            // observation. Keep its exact open original and reprove it.
            let ObservedLaterMembership {
                mut opened,
                mut parent,
                _lease,
                _fee,
            } = *original;
            opened.retained.require_named_files(source)?;
            require_exact_held(&head_path, &mut parent)?;
            (opened, parent)
        } else {
            let opened = OpenedColdFounderOrigin::capture(store, source, pin, &trusted)?;
            let parent = read_control(
                &head_path,
                crate::store::persistence::v2_text::head::MAX_TEXT_HEAD_FRAME
                    .max(selected_head::FRAME_LEN),
            )?;
            (opened, parent)
        };
        let (mut origin, key, plain) = (opened.retained, opened.key, opened.plain);
        let promotion = parse_data(&plain)?;
        let parent_id = TextHeadIdData::of_data(&parent.frame);
        let add = add_stage_path(target, selected_head::NAME, Some(parent_id))?;
        let remove = removal_stage(target, parent_id)?;
        let copy = later_output_path(target, parent_id)?;
        let remove_copy =
            governed_add_successor_child(target, REMOVE_OUTPUT_PAIR, parent_id.as_bytes())?;
        let initial_head = TextHeadIdData::of_data(promotion.head_frame);
        let initial_archive = ArchiveHeadId::from_bytes(
            *TextControlKindData::Archive
                .id_data(promotion.archive_frame)
                .as_bytes(),
        );
        let context = promotion.context.id_data()?;
        let (has_add, has_remove, has_copy) =
            (!is_absent(&add), !is_absent(&remove), !is_absent(&copy));
        let has_remove_copy = !is_absent(&remove_copy);
        if (has_remove || has_remove_copy) && (has_add || has_copy) {
            return Err(refused());
        }
        if has_remove_copy {
            return remove_copy::complete(
                store,
                source,
                &key,
                &trusted,
                caller,
                OriginalLaterSelection {
                    origin,
                    parent,
                    parent_id,
                    initial: (context, initial_head, initial_archive),
                    names: (remove, remove_copy),
                    fee,
                    lease,
                },
            )
            .map(Some);
        }
        if !has_remove
            && (has_copy
                || (!has_add && add_journal::has_response_evidence(target, Some(parent_id))?))
        {
            return later_response::complete(
                store,
                source,
                &key,
                &trusted,
                caller,
                rng,
                OriginalLaterSelection {
                    origin,
                    parent,
                    parent_id,
                    initial: (context, initial_head, initial_archive),
                    names: (add, copy),
                    fee,
                    lease,
                },
            )
            .map(Some);
        }
        // Absence only means that this recovery role has nothing to finish.
        // The separate ordinary cold reader still authenticates the Head.
        let (stage_path, kind) = match (has_add, has_remove) {
            (true, false) => (add, GovernedHeadKind::Add),
            (false, true) => (remove, GovernedHeadKind::Remove),
            (false, false) => return Ok(None),
            (true, true) => return Err(refused()),
        };
        let child = read_control(&stage_path, selected_head::FRAME_LEN)?;
        let selected = selected_head::GovernedHeadData::open_governed_data(&key, &child.frame)?;
        if selected
            != selected_head::GovernedHeadData::after_successor(
                &key,
                &parent.frame,
                selected.transition,
                selected.archive,
                kind,
            )?
            || selected.transition.context != context
        {
            return Err(refused());
        }
        let archive_path = archive_child(target, selected.archive.as_bytes())?;
        let archive = read_control_into(
            &archive_path,
            MAX_BYTES,
            &mut Some(Zeroizing::new(Vec::with_capacity(MAX_BYTES + 1))),
        )?;
        let stages = match kind {
            GovernedHeadKind::Add => {
                let clear = open_later_data(&key, &selected, &archive.frame)?;
                let (_, frames) = decode_later_data(&clear)?;
                if frames.parent_head != parent.frame.as_slice() {
                    return Err(refused());
                }
                capture_add_records(target, Some(parent_id), &frames)?
            }
            GovernedHeadKind::Remove => {
                let clear = removal::open_data(&key, &selected, &archive.frame)?;
                let record = RemovalRecord::decode(&clear)?;
                if record.parent_head != parent.frame.as_slice() {
                    return Err(refused());
                }
                capture_remove_records(target, &key, &selected, &record)?
            }
            GovernedHeadKind::FirstAdd => return Err(refused()),
        };
        let chain = verify_later_output_pair(
            store,
            source,
            &key,
            &trusted,
            (
                (&child.frame, &archive.frame),
                (context, initial_head, initial_archive),
            ),
            selected,
            || {
                if caller.is_cancelled() {
                    return Err(refused());
                }
                origin.require_current(store, source)?;
                require_exact_held(&head_path, &mut parent)
            },
        )?;
        Ok(Some(Self {
            origin,
            parent,
            child: (stage_path, child),
            archive: (archive_path, archive),
            stages,
            scratch: None,
            predecessors: CompleteStagedPredecessors::Later(chain),
            selected,
            parent_id,
            _lease: lease,
            _fee: fee,
        }))
    }

    fn capture_first(
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        trusted: &GenesisPublicData<'_>,
        mut child: (PathBuf, OpenedTextControl),
        (fee, lease): (CatalogReadReservation, VaultPhysicalWorkLease),
    ) -> Result<Self, AppError> {
        let opened = OpenedColdFounderOrigin::capture_with_first_stage(
            store,
            source,
            pin,
            trusted,
            Some(&mut child.1),
        )?;
        let (origin, key, plain) = (opened.retained, opened.key, opened.plain);
        let promotion = parse_data(&plain)?;
        let target = source.original_target_data().0;
        let head_path = fixed_child(target, "head.bin")?;
        let parent = read_control(&head_path, promotion.head_frame.len())?;
        if parent.frame.as_slice() != promotion.head_frame {
            return Err(refused());
        }
        let parent_id = TextHeadIdData::of_data(&parent.frame);
        let manifest = source.data().view_data().context.spec_data().manifest;
        let initial = validate_initial_outputs(&key, &promotion, trusted, manifest)?;
        let pages = ColdFounderGenesisPages::capture(
            target,
            initial,
            promotion.archive_frame,
            promotion.directory_frame,
        )?;
        let selected = selected_head::GovernedHeadData::open_data(&key, &child.1.frame)?;
        let archive_path = archive_child(target, selected.archive.as_bytes())?;
        let archive = read_control_into(
            &archive_path,
            MAX_BYTES,
            &mut Some(Zeroizing::new(Vec::with_capacity(MAX_BYTES + 1))),
        )?;
        verify_first_output_pair(
            store,
            source,
            &key,
            trusted,
            (&child.1.frame, &archive.frame, promotion.context.id_data()?),
            selected,
        )?;
        let clear = open_data(&key, selected.archive, &archive.frame)?;
        let (_, frames) = decode_data(&clear)?;
        if frames.parent_head != promotion.head_frame
            || frames.parent_archive != promotion.archive_frame
        {
            return Err(refused());
        }
        let stages = capture_add_records(target, None, &frames)?;
        drop(clear);
        Ok(Self {
            origin,
            parent,
            child,
            archive: (archive_path, archive),
            stages,
            scratch: None,
            predecessors: CompleteStagedPredecessors::First(pages),
            selected,
            parent_id,
            _lease: lease,
            _fee: fee,
        })
    }

    fn cover_selection(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<(), AppError> {
        self.origin.original.require_same_original(source)?;
        let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
        let parent = (self.selected.transition.context, self.parent_id);
        let scope = ColdGovernedWriteScope {
            store,
            source,
            root: root.as_ref().ok_or_else(refused)?,
            native: caller,
            parent,
        };
        let target = scope.directory_data().0;
        let head = fixed_child(target, "head.bin")?;
        self.require_original(source, &scope, &head, false)?;
        for (path, record) in self
            .stages
            .iter_mut()
            .chain(std::iter::once(&mut self.archive))
        {
            sync_existing(path, record)?;
        }
        sync_existing(&self.child.0, &mut self.child.1)?;
        crate::store::persistence::sync_directory(target).map_err(io)?;
        self.require_original(source, &scope, &head, false)?;

        let (stage, child) = &mut self.child;
        let mut entered = false;
        select_named_head(
            scope.directory_data(),
            stage,
            &head,
            &mut self.parent,
            &mut entered,
            || {
                if let CompleteStagedPredecessors::First(pages) = &mut self.predecessors {
                    // The last checked edge still owns the same original
                    // Stage, parent pages, archive and every journal file.
                    scope.require_current(parent)?;
                    self.origin
                        .require_named_files_with_first_stage(source, Some(child))?;
                    pages.require_named()?;
                    require_successor_stages_absent(target, self.parent_id)?;
                    require_successor_stages_absent(target, TextHeadIdData::of_data(&child.frame))?;
                    require_recovery_copy(&mut self.scratch)?;
                    require_staged_records(&mut self.stages, &mut self.archive)?;
                }
                if let CompleteStagedPredecessors::Later(chain) = &mut self.predecessors {
                    scope.require_current(parent)?;
                    self.origin.require_named_files(source)?;
                    chain.require_predecessor_contents(target)?;
                    require_parent_competitors_absent(target, self.parent_id, self.selected.kind)?;
                    require_successor_stages_absent(target, TextHeadIdData::of_data(&child.frame))?;
                    require_recovery_copy(&mut self.scratch)?;
                    require_staged_records(&mut self.stages, &mut self.archive)?;
                }
                require_exact_held(stage, child)?;
                scope.require_live_cached(parent)
            },
        )?;
        crate::store::persistence::sync_directory(target).map_err(io)?;
        self.require_original(source, &scope, &head, true)?;
        if self.selected.kind == GovernedHeadKind::Remove {
            if let Some(copy) = self.scratch.take() {
                retire_remove_copy(target, &copy.path, copy.file, || {
                    let (_, directory, id) = scope.directory_data();
                    crate::store::persistence::v2_genesis_activation::require_directory_name(
                        target, directory, id,
                    )?;
                    scope.require_live_cached(parent)
                });
            }
        }
        Ok(())
    }

    fn require_original(
        &mut self,
        source: &RetainedBootstrapSourceData,
        scope: &ColdGovernedWriteScope<'_>,
        head: &Path,
        selected: bool,
    ) -> Result<(), AppError> {
        let parent = (self.selected.transition.context, self.parent_id);
        scope.require_current(parent)?;
        let first_stage = match self.predecessors {
            CompleteStagedPredecessors::First(_) if !selected => Some(&mut self.child.1),
            _ => None,
        };
        self.origin
            .require_named_files_with_first_stage(source, first_stage)?;
        let target = scope.directory_data().0;
        match &mut self.predecessors {
            CompleteStagedPredecessors::First(pages) => {
                pages.require_named()?;
                require_successor_stages_absent(target, self.parent_id)?;
            }
            CompleteStagedPredecessors::Later(chain) => {
                chain.require_predecessor_contents(target)?;
                require_parent_competitors_absent(target, self.parent_id, self.selected.kind)?;
            }
        }
        let next = TextHeadIdData::of_data(&self.child.1.frame);
        require_successor_stages_absent(target, next)?;
        if !selected || self.selected.kind != GovernedHeadKind::Remove {
            require_recovery_copy(&mut self.scratch)?;
        }
        require_staged_records(&mut self.stages, &mut self.archive)?;
        if selected {
            absent(&self.child.0)?;
            require_exact_held(head, &mut self.child.1)?;
        } else {
            require_exact_held(head, &mut self.parent)?;
            require_exact_held(&self.child.0, &mut self.child.1)?;
        }
        scope.require_live_cached(parent)
    }
}

fn require_recovery_copy(scratch: &mut Option<OutputCopy>) -> Result<(), AppError> {
    if let Some(copy) = scratch.as_mut() {
        require_exact_held(&copy.path, &mut copy.file)?;
    }
    Ok(())
}

type ReplayAnchor = (TextContextIdData, TextHeadIdData, ArchiveHeadId);

fn verify_later_output_pair(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    key: &[u8; 32],
    trusted: &GenesisPublicData<'_>,
    ((head, archive), initial): ((&[u8], &[u8]), ReplayAnchor),
    selected: selected_head::GovernedHeadData,
    require_parent: impl FnMut() -> Result<(), AppError>,
) -> Result<RecoveredArchiveChain, AppError> {
    let chain = RecoveredArchiveChain::capture(
        key,
        source.original_target_data().0,
        head,
        archive,
        initial,
        trusted,
        require_parent,
    )?;
    // Restore a closed SDK from the retained snapshot and compare its
    // governing position with Core's independently verified signed chain.
    let sdk = PreparedV2FounderRecoveredAdd::restore_from_governing_steps(
        source.data(),
        V2InstalledFounderAddData {
            epoch: selected.transition.epoch,
            authenticator: selected.transition.authenticator,
            header: selected.transition.header,
            state: selected.transition.state,
        },
        chain.journal.selected_admission(),
        chain.public_steps().map(|step| step.proof_data()),
        chain.journal.snapshot_data()?,
        restore_admission(store)?,
    )?;
    drop(sdk);
    Ok(chain)
}

fn verify_first_output_pair(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    key: &[u8; 32],
    trusted: &GenesisPublicData<'_>,
    (head, archive, context): (&[u8], &[u8], TextContextIdData),
    selected: selected_head::GovernedHeadData,
) -> Result<(), AppError> {
    let recovered = authenticate_selected(key, head, archive, context, trusted)?;
    // A recovered original must fit the existing connected delivery.
    // Reject before writing its Response, Stage or canonical Archive.
    drop(encode_first_join_delivery(&recovered, trusted)?);
    let transition = selected.transition;
    let sdk = PreparedV2FounderRecoveredAdd::restore_from_bootstrap(
        source.data(),
        V2InstalledFounderAddData {
            epoch: transition.epoch,
            authenticator: transition.authenticator,
            header: transition.header,
            state: transition.state,
        },
        &recovered.header,
        recovered.image_data()?,
        recovered.snapshot_data()?,
        restore_admission(store)?,
    )?;
    drop(sdk);
    Ok(())
}

fn removal_stage(target: &Path, parent: TextHeadIdData) -> Result<PathBuf, AppError> {
    governed_add_successor_child(target, REMOVE_STAGES[3], parent.as_bytes())
}

fn later_output_path(target: &Path, parent: TextHeadIdData) -> Result<PathBuf, AppError> {
    governed_add_successor_child(target, ADD_OUTPUT_PAIR, parent.as_bytes())
}

fn require_parent_competitors_absent(
    target: &Path,
    parent: TextHeadIdData,
    kind: GovernedHeadKind,
) -> Result<(), AppError> {
    let other = match kind {
        GovernedHeadKind::Add => REMOVE_STAGES.as_slice(),
        // The reservation name is shared. The Remove proof already owns
        // the original encrypted file held under that one name.
        GovernedHeadKind::Remove => &ADD_STAGES[1..],
        GovernedHeadKind::FirstAdd => return Err(refused()),
    };
    for name in other {
        absent(&governed_add_successor_child(
            target,
            name,
            parent.as_bytes(),
        )?)?;
    }
    let other_copy = match kind {
        GovernedHeadKind::Add => REMOVE_OUTPUT_PAIR,
        GovernedHeadKind::Remove => ADD_OUTPUT_PAIR,
        GovernedHeadKind::FirstAdd => return Err(refused()),
    };
    absent(&governed_add_successor_child(
        target,
        other_copy,
        parent.as_bytes(),
    )?)?;
    Ok(())
}

fn capture_remove_records(
    target: &Path,
    key: &[u8; 32],
    selected: &selected_head::GovernedHeadData,
    record: &RemovalRecord<'_>,
) -> Result<Vec<(PathBuf, OpenedTextControl)>, AppError> {
    let parent = selected.transition.before_head;
    let removal = record.removal.encode();
    let spec = record.removal.spec();
    let intent: [&[u8]; 4] = [
        selected.transition.context.as_bytes(),
        selected.transition.before_archive.as_bytes(),
        spec.frozen_tip.context.admission.as_bytes(),
        &record.fetch_verifier,
    ];
    let preimage = record.row.header().semantic_bytes();
    let epoch = selected.transition.epoch.to_be_bytes();
    let outcome: [&[u8]; 7] = [
        record.commit,
        record.snapshot,
        &removal,
        record.row.image(),
        &preimage,
        &epoch,
        &selected.transition.authenticator,
    ];
    let attempt = [preimage.as_slice()];
    let expected: [&[&[u8]]; 4] = [&intent, &[], &outcome, &attempt];
    let names = [STAGE, REMOVE_STAGES[0], REMOVE_STAGES[1], REMOVE_STAGES[2]];
    let mut previous = *parent.as_bytes();
    let mut records = Vec::with_capacity(names.len());
    for (step, (name, fields)) in names.into_iter().zip(expected).enumerate() {
        let path = governed_add_successor_child(target, name, parent.as_bytes())?;
        let frame = read_removal_record(&path, key, step, &previous, fields)?;
        previous = *blake3::hash(&frame.frame).as_bytes();
        records.push((path, frame));
    }
    Ok(records)
}

fn require_staged_records(
    stages: &mut [(PathBuf, OpenedTextControl)],
    archive: &mut (PathBuf, OpenedTextControl),
) -> Result<(), AppError> {
    for (path, record) in stages.iter_mut().chain(std::iter::once(archive)) {
        require_exact_held(path, record)?;
    }
    Ok(())
}

fn capture_add_records(
    target: &Path,
    parent: Option<TextHeadIdData>,
    frames: &GovernedArchiveFrames<'_>,
) -> Result<Vec<(PathBuf, OpenedTextControl)>, AppError> {
    let raw = [
        frames.fence,
        frames.request,
        frames.entry,
        frames.outcome,
        frames.header_attempt,
        frames.raw_header,
        frames.governing,
        frames.welcome_intent,
        frames.welcome_attempt,
        frames.raw_welcome,
        frames.response,
    ];
    let mut stages = Vec::with_capacity(raw.len());
    for (name, bytes) in ADD_STAGES[..raw.len()].iter().zip(raw) {
        let path = add_stage_path(target, name, parent)?;
        let record = read_control_into(
            &path,
            bytes.len(),
            &mut Some(Zeroizing::new(Vec::with_capacity(bytes.len() + 1))),
        )?;
        if record.frame.as_slice() != bytes {
            return Err(refused());
        }
        stages.push((path, record));
    }
    Ok(stages)
}

pub(super) fn absent(path: &Path) -> Result<(), AppError> {
    if is_absent(path) {
        Ok(())
    } else {
        Err(refused())
    }
}

fn is_absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

fn io(error: std::io::Error) -> AppError {
    AppError::Io(error.to_string())
}

// Windows file flush requires a writable handle. Reopen only an existing
// object, verify that handle and name, and never write, create or truncate.
fn sync_existing(path: &Path, original: &mut OpenedTextControl) -> Result<(), AppError> {
    require_exact_held(path, original)?;
    let file = OpenOptions::new().write(true).open(path).map_err(io)?;
    if session_id(&file).map_err(io)? != original.id {
        return Err(refused());
    }
    require_exact_held(path, original)?;
    file.sync_all().map_err(io)?;
    require_exact_held(path, original)
}
