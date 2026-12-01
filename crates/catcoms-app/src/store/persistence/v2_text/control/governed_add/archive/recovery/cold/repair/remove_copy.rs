//! Complete only the original sealed Remove covered before its selector.
use super::first_response::{observe_prefix, require_prefix};
use super::*;
use crate::store::persistence::v2_text::control::governed_add::held::cover_recovery_control;

struct VerifiedRemove {
    selected: selected_head::GovernedHeadData,
    records: Vec<(PathBuf, OpenedTextControl)>,
    chain: RecoveredArchiveChain,
}

impl VerifiedRemove {
    fn into_staged(
        self,
        original: OriginalLaterSelection,
        (child, archive): ((PathBuf, OpenedTextControl), (PathBuf, OpenedTextControl)),
        scratch: Option<OutputCopy>,
    ) -> CompleteStagedMembership {
        CompleteStagedMembership {
            origin: original.origin,
            parent: original.parent,
            child,
            archive,
            stages: self.records,
            scratch,
            predecessors: CompleteStagedPredecessors::Later(self.chain),
            selected: self.selected,
            parent_id: original.parent_id,
            _lease: original.lease,
            _fee: original.fee,
        }
    }
}

pub(super) fn complete(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    key: &[u8; 32],
    trusted: &GenesisPublicData<'_>,
    caller: &catcoms_rt::RequestCancellation,
    mut original: OriginalLaterSelection,
) -> Result<CompleteStagedMembership, AppError> {
    const PAIR_CAP: usize = selected_head::FRAME_LEN + removal::MAX_REMOVE_ARCHIVE;
    const SCRATCH_FEE: usize = 4 * (PAIR_CAP + 1) + 4 * MAX_TEXT_PATH;
    let pool = &store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool;
    let fee = pool.try_reserve(SCRATCH_FEE)?;
    fee.validate(pool, SCRATCH_FEE)?;
    let target = source.original_target_data().0;
    let (stage_path, copy_path) = original.names.clone();
    let parent = (original.initial.0, original.parent_id);
    require_parent_competitors_absent(target, parent.1, GovernedHeadKind::Remove)?;
    let mut stage = observe_prefix(&stage_path, selected_head::FRAME_LEN)?;
    let mut observed_archive = None;
    if let Some(full_stage) = stage
        .as_ref()
        .filter(|held| held.frame.len() == selected_head::FRAME_LEN)
    {
        let selected = require_remove_head(key, &original, &full_stage.frame)?;
        let path = archive_child(target, selected.archive.as_bytes())?;
        let observed = observe_prefix(&path, removal::MAX_REMOVE_ARCHIVE)?;
        if let Some(covered) = observed
            .as_ref()
            .filter(|held| removal::archive_id(&held.frame) == selected.archive)
        {
            // Complete canonical files prove themselves without admitting
            // a damaged private copy or reopening the observed names.
            let verified = verify(
                store,
                source,
                (key, trusted),
                caller,
                &mut original,
                (&full_stage.frame, &covered.frame),
            )?;
            let child = (stage_path, stage.ok_or_else(refused)?);
            return Ok(verified.into_staged(
                original,
                (child, (path, observed.ok_or_else(refused)?)),
                None,
            ));
        }
        observed_archive = Some((path, observed));
    }
    let mut copy = observe_prefix(&copy_path, PAIR_CAP)?;
    let pair = &copy.as_ref().ok_or_else(refused)?.frame;
    let (head_frame, archive_frame) = pair
        .split_at_checked(selected_head::FRAME_LEN)
        .ok_or_else(refused)?;
    let verified = verify(
        store,
        source,
        (key, trusted),
        caller,
        &mut original,
        (head_frame, archive_frame),
    )?;
    let child_id = TextHeadIdData::of_data(head_frame);
    let archive_path = archive_child(target, verified.selected.archive.as_bytes())?;
    let mut archive = match observed_archive {
        Some((path, value)) if path == archive_path => value,
        Some(_) => return Err(refused()),
        None => observe_prefix(&archive_path, removal::MAX_REMOVE_ARCHIVE)?,
    };
    if stage
        .as_ref()
        .is_some_and(|held| !head_frame.starts_with(&held.frame))
        || archive
            .as_ref()
            .is_some_and(|held| !archive_frame.starts_with(&held.frame))
    {
        return Err(refused());
    }
    let head_frame = Zeroizing::new(head_frame.to_vec());
    let archive_frame = Zeroizing::new(archive_frame.to_vec());
    let mut verified = verified;
    let current = fixed_child(target, "head.bin")?;
    let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
    let scope = ColdGovernedWriteScope {
        store,
        source,
        root: root.as_ref().ok_or_else(refused)?,
        native: caller,
        parent,
    };
    // All of these exact observations survive the proof, subsequent flushes,
    // and each idempotent completion write. No missing role is regenerated.
    let mut require = |stage: &mut Option<OpenedTextControl>,
                       archive: &mut Option<OpenedTextControl>,
                       copy: &mut Option<OpenedTextControl>,
                       proof: &mut VerifiedRemove| {
        scope.require_current(parent)?;
        original.origin.require_named_files(source)?;
        proof.chain.require_predecessor_contents(target)?;
        for (path, record) in &mut proof.records {
            require_exact_held(path, record)?;
        }
        require_parent_competitors_absent(target, parent.1, GovernedHeadKind::Remove)?;
        require_successor_stages_absent(target, child_id)?;
        require_prefix(&stage_path, stage)?;
        require_prefix(&archive_path, archive)?;
        require_prefix(&copy_path, copy)?;
        require_exact_held(&current, &mut original.parent)?;
        scope.require_live_cached(parent)
    };
    require(&mut stage, &mut archive, &mut copy, &mut verified)?;
    for (path, record) in &mut verified.records {
        sync_existing(path, record)?;
    }
    sync_existing(&copy_path, copy.as_mut().ok_or_else(refused)?)?;
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require(&mut stage, &mut archive, &mut copy, &mut verified)?;
    stage = Some(cover_recovery_control(&stage_path, head_frame, stage)?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require(&mut stage, &mut archive, &mut copy, &mut verified)?;
    archive = Some(cover_recovery_control(
        &archive_path,
        archive_frame,
        archive,
    )?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require(&mut stage, &mut archive, &mut copy, &mut verified)?;
    let child = (stage_path, stage.ok_or_else(refused)?);
    let scratch = OutputCopy {
        path: copy_path,
        file: copy.ok_or_else(refused)?,
        _additional_fee: Some(fee),
    };
    Ok(verified.into_staged(
        original,
        (child, (archive_path, archive.ok_or_else(refused)?)),
        Some(scratch),
    ))
}

fn require_remove_head(
    key: &[u8; 32],
    original: &OriginalLaterSelection,
    head: &[u8],
) -> Result<selected_head::GovernedHeadData, AppError> {
    let selected = selected_head::GovernedHeadData::open_governed_data(key, head)?;
    if selected.transition.context != original.initial.0
        || selected
            != selected_head::GovernedHeadData::after_successor(
                key,
                &original.parent.frame,
                selected.transition,
                selected.archive,
                GovernedHeadKind::Remove,
            )?
    {
        return Err(refused());
    }
    Ok(selected)
}

fn verify(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    (key, trusted): (&[u8; 32], &GenesisPublicData<'_>),
    caller: &catcoms_rt::RequestCancellation,
    original: &mut OriginalLaterSelection,
    (head, archive): (&[u8], &[u8]),
) -> Result<VerifiedRemove, AppError> {
    let target = source.original_target_data().0;
    let selected = require_remove_head(key, original, head)?;
    let clear = removal::open_data(key, &selected, archive)?;
    let record = RemovalRecord::decode(&clear)?;
    if record.parent_head != original.parent.frame.as_slice() {
        return Err(refused());
    }
    let records = capture_remove_records(target, key, &selected, &record)?;
    drop(clear);
    let current = fixed_child(target, "head.bin")?;
    let chain = verify_later_output_pair(
        store,
        source,
        key,
        trusted,
        ((head, archive), original.initial),
        selected,
        || {
            if caller.is_cancelled() {
                return Err(refused());
            }
            original.origin.require_current(store, source)?;
            require_exact_held(&current, &mut original.parent)
        },
    )?;
    Ok(VerifiedRemove {
        selected,
        records,
        chain,
    })
}
