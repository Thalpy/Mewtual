//! Recover a later Add after its original signed Response reached disk.
//! Each recovery copy belongs to the digest of the exact selected parent.
use super::add_journal::AddJournal;
use super::first_response::{observe_prefix, original_archive_labels, require_prefix};
use super::*;
use crate::store::persistence::v2_text::control::governed_add::held::cover_recovery_control;

pub(super) struct Original {
    pub(super) origin: ColdFounderOrigin,
    pub(super) parent: OpenedTextControl,
    pub(super) parent_id: TextHeadIdData,
    pub(super) initial: ReplayAnchor,
    pub(super) names: (PathBuf, PathBuf),
    pub(super) fee: CatalogReadReservation,
    pub(super) lease: VaultPhysicalWorkLease,
}

pub(super) fn complete(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    key: &[u8; 32],
    trusted: &GenesisPublicData<'_>,
    caller: &catcoms_rt::RequestCancellation,
    rng: &mut dyn CryptoRngCore,
    mut original: Original,
) -> Result<CompleteStagedMembership, AppError> {
    const PAIR_CAP: usize = selected_head::FRAME_LEN + MAX_LATER_BYTES;
    const EXTRA: usize = 4 * (PAIR_CAP + 1)
        + 4 * MAX_TEXT_PATH
        + 2 * (response::MAX_BYTES + 1)
        + 2 * catcoms_sync::MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES;
    let pool = &store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool;
    let fee = pool.try_reserve(EXTRA)?;
    fee.validate(pool, EXTRA)?;
    let target = source.original_target_data().0;
    let current = fixed_child(target, "head.bin")?;
    let (stage_path, copy_path) = &original.names;
    let parent_id = original.parent_id;
    let parent = selected_head::GovernedHeadData::open_governed_data(key, &original.parent.frame)?;
    let context = original.initial.0;
    if parent.transition.context != context {
        return Err(refused());
    }
    require_parent_competitors_absent(target, parent_id, GovernedHeadKind::Add)?;
    let mut stage = observe_prefix(stage_path, selected_head::FRAME_LEN)?;
    let mut copy = if stage.is_none() {
        observe_prefix(copy_path, PAIR_CAP)?
    } else {
        None
    };
    let original_parent = [original.parent.frame.as_slice(), &[]];
    let mut journal = AddJournal::capture(
        key,
        target,
        (original_parent, Some(parent_id)),
        stage.as_ref(),
        copy.as_ref(),
        rng,
    )?;
    let frames = journal.frames(original_parent)?;
    let archive_len = later_frame_bytes(&frames)?;
    let pair_len = selected_head::FRAME_LEN + archive_len;
    let labels = original_archive_labels(key, &frames, context, parent.archive)?;
    let known_archive = if let Some(full_stage) = stage
        .as_ref()
        .filter(|held| held.frame.len() == selected_head::FRAME_LEN)
    {
        let selected = selected_head::GovernedHeadData::open_governed_data(key, &full_stage.frame)?;
        let path = archive_child(target, selected.archive.as_bytes())?;
        let archive = observe_prefix(&path, MAX_LATER_BYTES)?;
        if let Some(full_archive) = archive
            .as_ref()
            .filter(|held| held.frame.len() == archive_len)
        {
            // The canonical pair proves itself. A stale or unreadable copy
            // must not prevent completing the two authentic original files.
            require_outputs(key, labels, &frames, &full_stage.frame, &full_archive.frame)?;
            let chain = verify_later_output_pair(
                store,
                source,
                key,
                trusted,
                ((&full_stage.frame, &full_archive.frame), original.initial),
                selected,
                || {
                    require_parent(
                        store,
                        source,
                        caller,
                        &current,
                        &mut original.origin,
                        &mut original.parent,
                    )
                },
            )?;
            return Ok(CompleteStagedMembership {
                origin: original.origin,
                parent: original.parent,
                child: (original.names.0, stage.ok_or_else(refused)?),
                archive: (path, archive.ok_or_else(refused)?),
                stages: journal.records,
                scratch: None,
                predecessors: CompleteStagedPredecessors::Later(chain),
                selected,
                parent_id,
                _lease: original.lease,
                _fee: original.fee,
            });
        }
        Some((path, archive))
    } else {
        None
    };
    if stage.is_some() {
        copy = observe_prefix(copy_path, PAIR_CAP)?;
    }
    let stored_complete = copy
        .as_ref()
        .is_some_and(|held| held.frame.len() == pair_len);
    let LaterArchive {
        head,
        archive: sealed_archive,
    } = if let Some(held) = copy.as_ref().filter(|_| stored_complete) {
        let (head, archive) = held.frame.split_at(selected_head::FRAME_LEN);
        LaterArchive {
            head: Zeroizing::new(head.to_vec()),
            archive: Zeroizing::new(archive.to_vec()),
        }
    } else {
        if stage.is_some()
            || copy
                .as_ref()
                .is_some_and(|held| held.frame.len() >= pair_len)
        {
            return Err(refused());
        }
        seal_later_data(key, labels, &frames, rng)?
    };
    let selected = require_outputs(key, labels, &frames, &head, &sealed_archive)?;
    let child_id = TextHeadIdData::of_data(&head);
    let archive_path = archive_child(target, selected.archive.as_bytes())?;
    let mut archive = if let Some((path, archive)) = known_archive {
        if path != archive_path {
            return Err(refused());
        }
        archive
    } else if stored_complete {
        observe_prefix(&archive_path, MAX_LATER_BYTES)?
    } else {
        absent(&archive_path)?;
        None
    };
    if stage
        .as_ref()
        .is_some_and(|held| !head.starts_with(&held.frame))
        || archive
            .as_ref()
            .is_some_and(|held| !sealed_archive.starts_with(&held.frame))
    {
        return Err(refused());
    }
    // A torn copy can be retired only before Stage exists. If it names an
    // authentic earlier archive, that archive must still be absent too.
    let retired_archive = copy
        .as_ref()
        .filter(|_| !stored_complete)
        .map(|held| torn_copy_archive(target, key, selected, held))
        .transpose()?
        .flatten();
    let chain = verify_later_output_pair(
        store,
        source,
        key,
        trusted,
        ((&head, &sealed_archive), original.initial),
        selected,
        || {
            require_parent(
                store,
                source,
                caller,
                &current,
                &mut original.origin,
                &mut original.parent,
            )
        },
    )?;
    // The resumed Response must fit the same reachable connected delivery
    // as a warm Add, including the full verified predecessor prefix.
    if journal.is_finishing_response() {
        drop(chain.encode_latest_add_delivery(trusted)?);
    }
    let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
    let parent_scope = (context, parent_id);
    let scope = ColdGovernedWriteScope {
        store,
        source,
        root: root.as_ref().ok_or_else(refused)?,
        native: caller,
        parent: parent_scope,
    };
    let mut require_inputs = |stage: &mut Option<OpenedTextControl>,
                              copy: &mut Option<OpenedTextControl>,
                              archive: &mut Option<OpenedTextControl>,
                              journal: &mut AddJournal| {
        scope.require_current(parent_scope)?;
        original.origin.require_named_files(source)?;
        chain.require_predecessor_contents(target)?;
        journal.require()?;
        require_parent_competitors_absent(target, parent_id, GovernedHeadKind::Add)?;
        require_successor_stages_absent(target, child_id)?;
        require_prefix(stage_path, stage)?;
        require_prefix(copy_path, copy)?;
        require_prefix(&archive_path, archive)?;
        // Check the selected parent after reading the potentially long
        // predecessor chain and before any change to the output files.
        require_exact_held(&current, &mut original.parent)?;
        scope.require_live_cached(parent_scope)
    };
    require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    // The Response may have survived before its directory was flushed.
    journal.sync_covered(target)?;
    require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    if stored_complete {
        sync_existing(copy_path, copy.as_mut().ok_or_else(refused)?)?;
    } else {
        if copy.is_some() {
            require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
            if let Some(path) = retired_archive {
                absent(&path)?;
            }
            scope.require_live_cached(parent_scope)?;
            super::super::reservation::retire_named_control(
                target,
                copy_path,
                copy.take().ok_or_else(refused)?,
            )?;
            require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(pair_len));
        bytes.extend_from_slice(&head);
        bytes.extend_from_slice(&sealed_archive);
        copy = Some(cover_recovery_control(copy_path, bytes, None)?);
    }
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    if journal.is_finishing_response() {
        journal.finish_response(target)?;
        require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    }
    stage = Some(cover_recovery_control(stage_path, head, stage)?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    archive = Some(cover_recovery_control(
        &archive_path,
        sealed_archive,
        archive,
    )?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(&mut stage, &mut copy, &mut archive, &mut journal)?;
    Ok(CompleteStagedMembership {
        origin: original.origin,
        parent: original.parent,
        child: (original.names.0, stage.ok_or_else(refused)?),
        archive: (archive_path, archive.ok_or_else(refused)?),
        scratch: Some(OutputCopy {
            path: original.names.1,
            file: copy.ok_or_else(refused)?,
            _additional_fee: Some(fee),
        }),
        stages: journal.records,
        predecessors: CompleteStagedPredecessors::Later(chain),
        selected,
        parent_id,
        _lease: original.lease,
        _fee: original.fee,
    })
}

fn require_parent(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    caller: &catcoms_rt::RequestCancellation,
    current: &Path,
    origin: &mut ColdFounderOrigin,
    parent: &mut OpenedTextControl,
) -> Result<(), AppError> {
    if caller.is_cancelled() {
        return Err(refused());
    }
    origin.require_current(store, source)?;
    require_exact_held(current, parent)
}

fn require_outputs(
    key: &[u8; 32],
    labels: GovernedArchiveLabels,
    frames: &GovernedArchiveFrames<'_>,
    head: &[u8],
    archive: &[u8],
) -> Result<selected_head::GovernedHeadData, AppError> {
    let selected = selected_head::GovernedHeadData::open_governed_data(key, head)?;
    if selected
        != selected_head::GovernedHeadData::after_governed_archive(
            key,
            frames.parent_head,
            labels,
            later_id(archive),
        )?
    {
        return Err(refused());
    }
    let clear = open_later_data(key, &selected, archive)?;
    let (_, recorded) = decode_later_data(&clear)?;
    if recorded.ordered() != frames.ordered() {
        return Err(refused());
    }
    Ok(selected)
}

fn torn_copy_archive(
    target: &Path,
    key: &[u8; 32],
    selected: selected_head::GovernedHeadData,
    copy: &OpenedTextControl,
) -> Result<Option<PathBuf>, AppError> {
    let Some((head, archive)) = copy.frame.split_at_checked(selected_head::FRAME_LEN) else {
        return Ok(None);
    };
    let Ok(known) = selected_head::GovernedHeadData::open_governed_data(key, head) else {
        return Ok(None);
    };
    if known.kind != GovernedHeadKind::Add
        || known.transition != selected.transition
        || later_id(archive) == known.archive
    {
        return Err(refused());
    }
    archive_child(target, known.archive.as_bytes()).map(Some)
}
