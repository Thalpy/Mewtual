//! Finish a first Add whose original signed Welcome is already frozen.
//! The scratch holds both sealed outputs so a retry completes the same
//! bytes even if either canonical output tore. It grants no authority.
use super::*;
use crate::store::persistence::v2_text::{
    control::governed_add::held::cover_recovery_control, io::read_paid_control_prefix,
};

pub(in super::super) const FIRST_OUTPUT_PAIR: &str = "text.add.first-output-pair.v1";
const JOURNAL_RECORDS: usize = ADD_STAGES.len() - 1;
const PAIR_CAP: usize = selected_head::FRAME_LEN + MAX_BYTES;

struct ResponseCompletion {
    original: Option<OpenedTextControl>,
    frame: Zeroizing<Vec<u8>>,
}

pub(super) enum FirstOutputRole {
    Absent,
    First(Box<CompleteStagedMembership>),
    Later(Box<ObservedLaterMembership>),
}

pub(super) struct ObservedLaterMembership {
    pub(super) opened: OpenedColdFounderOrigin,
    pub(super) parent: OpenedTextControl,
    pub(super) _lease: VaultPhysicalWorkLease,
    pub(super) _fee: CatalogReadReservation,
}

pub(super) fn complete_first_response(
    store: &ServerStore,
    source: &RetainedBootstrapSourceData,
    pin: [u8; 32],
    caller: &catcoms_rt::RequestCancellation,
    rng: &mut dyn CryptoRngCore,
) -> Result<FirstOutputRole, AppError> {
    let target = source.original_target_data().0;
    let response = add_stage_path(target, ADD_STAGES[JOURNAL_RECORDS - 1], None)?;
    let raw_welcome = add_stage_path(target, ADD_STAGES[JOURNAL_RECORDS - 2], None)?;
    let stage_path = add_stage_path(target, selected_head::NAME, None)?;
    let scratch_path = fixed_child(target, FIRST_OUTPUT_PAIR)?;
    let has_scratch = !is_absent(&scratch_path);
    if !has_scratch
        && (!is_absent(&stage_path) || (is_absent(&response) && is_absent(&raw_welcome)))
    {
        return Ok(FirstOutputRole::Absent);
    }
    if caller.is_cancelled() {
        return Err(refused());
    }
    const FEE: usize = 7 * (PAIR_CAP + 1)
        + 8 * SEED_FRAME_LIMIT
        + 24 * MAX_TEXT_PATH
        + 2 * (response::MAX_BYTES + 1)
        + 2 * catcoms_sync::MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES
        + REPLAY_MATH_PRIVATE_INVOICE;
    let pool = &store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool;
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
    let mut stage = observe_prefix(&stage_path, selected_head::FRAME_LEN)?;
    let opened = OpenedColdFounderOrigin::capture_with_first_stage(
        store,
        source,
        pin,
        &trusted,
        stage.as_mut(),
    )?;
    let head_path = fixed_child(target, "head.bin")?;
    let mut parent = read_control(
        &head_path,
        crate::store::persistence::v2_text::head::MAX_TEXT_HEAD_FRAME.max(selected_head::FRAME_LEN),
    )?;
    if parent.frame.as_slice() != parse_data(&opened.plain)?.head_frame {
        // An already selected first child or later membership step owns its
        // own archive. Transfer the original held Head and origin into the
        // later-only role. That role cannot adopt a new first Stage.
        if stage.is_some() {
            return Err(refused());
        }
        return Ok(FirstOutputRole::Later(Box::new(ObservedLaterMembership {
            opened,
            parent,
            _lease: lease,
            _fee: fee,
        })));
    }
    let (mut origin, key, plain) = (opened.retained, opened.key, opened.plain);
    let promotion = parse_data(&plain)?;
    let parent_id = TextHeadIdData::of_data(&parent.frame);
    let manifest = source.data().view_data().context.spec_data().manifest;
    let initial = validate_initial_outputs(&key, &promotion, &trusted, manifest)?;
    let original_context = initial.context.id_data()?;
    let initial_labels = (original_context, initial.archive, initial.generation);
    let mut pages = ColdFounderGenesisPages::capture(
        target,
        initial,
        promotion.archive_frame,
        promotion.directory_frame,
    )?;
    let (mut stages, mut scratch, mut completion) = if stage.is_none() {
        // With no canonical Stage, the response may be one write behind
        // the covered signature or the already synced recovery copy.
        let scratch = observe_prefix(&scratch_path, PAIR_CAP)?;
        let mut held_response = observe_prefix(&response, response::MAX_BYTES)?;
        let mut stages = read_add_prefix(target, None, JOURNAL_RECORDS - 1)?;
        let prefix = original_frames_with_response(
            promotion.head_frame,
            promotion.archive_frame,
            &stages,
            &[],
        )?;
        let completion =
            prepare_missing_response(&key, &prefix, &mut held_response, scratch.as_ref(), rng)?;
        if completion.is_none() {
            stages.push((response.clone(), held_response.ok_or_else(refused)?));
        }
        (stages, scratch, completion)
    } else {
        // A canonical Stage must already have its complete named Response.
        (read_add_records(target, None)?, None, None)
    };
    let frames = if let Some(reconstructed) = &completion {
        original_frames_with_response(
            promotion.head_frame,
            promotion.archive_frame,
            &stages,
            &reconstructed.frame,
        )?
    } else {
        original_frames(promotion.head_frame, promotion.archive_frame, &stages)?
    };
    let archive_len = frames.frame_bytes()?;
    let pair_len = selected_head::FRAME_LEN + archive_len;
    let mut canonical_archive = None;
    if let Some(child) = stage
        .as_ref()
        .filter(|child| child.frame.len() == selected_head::FRAME_LEN)
    {
        let selected = selected_head::GovernedHeadData::open_data(&key, &child.frame)?;
        let path = archive_child(target, selected.archive.as_bytes())?;
        let archive = observe_prefix(&path, MAX_BYTES)?;
        if let Some(covered) = archive
            .as_ref()
            .filter(|file| file.frame.len() == archive_len)
        {
            // This original canonical pair proves itself. The scratch
            // need not be readable. A failed proof is terminal here.
            require_recorded_journal(&key, selected, &covered.frame, &frames)?;
            verify_first_output_pair(
                store,
                source,
                &key,
                &trusted,
                (&child.frame, &covered.frame, original_context),
                selected,
            )?;
            return Ok(FirstOutputRole::First(Box::new(CompleteStagedMembership {
                origin,
                parent,
                child: (stage_path, stage.ok_or_else(refused)?),
                archive: (path, archive.ok_or_else(refused)?),
                stages,
                scratch: None,
                predecessors: CompleteStagedPredecessors::First(pages),
                selected,
                parent_id,
                _lease: lease,
                _fee: fee,
            })));
        }
        // Retain even a missing canonical Archive observation. The
        // scratch path must use this exact witness through completion.
        canonical_archive = Some((path, archive));
    }
    if stage.is_some() {
        scratch = observe_prefix(&scratch_path, PAIR_CAP)?;
    }
    let stored_complete = scratch
        .as_ref()
        .is_some_and(|raw| raw.frame.len() == pair_len);
    if !stored_complete && stage.is_some() {
        return Err(refused());
    }
    let (head_frame, archive_frame) =
        if let Some(raw) = scratch.as_ref().filter(|_| stored_complete) {
            let (head, archive) = raw.frame.split_at(selected_head::FRAME_LEN);
            (
                Zeroizing::new(head.to_vec()),
                Zeroizing::new(archive.to_vec()),
            )
        } else {
            if scratch
                .as_ref()
                .is_some_and(|raw| raw.frame.len() >= pair_len)
            {
                return Err(refused());
            }
            seal_first_outputs(&key, &frames, initial_labels, rng)?
        };
    let selected = selected_head::GovernedHeadData::open_data(&key, &head_frame)?;
    let child_id = TextHeadIdData::of_data(&head_frame);
    let archive_path = archive_child(target, selected.archive.as_bytes())?;
    let mut archive = if let Some((path, original)) = canonical_archive {
        if path != archive_path {
            return Err(refused());
        }
        original
    } else if stored_complete {
        observe_prefix(&archive_path, MAX_BYTES)?
    } else {
        absent(&archive_path)?;
        None
    };
    // An authenticated output copy may repair only the exact original
    // journal it contains. The ordinary first-Add verifier checks the pin,
    // complete signed response, MLS snapshot, Core replay and selected pair.
    require_recorded_journal(&key, selected, &archive_frame, &frames)?;
    if stage
        .as_ref()
        .is_some_and(|prefix| !head_frame.starts_with(&prefix.frame))
        || archive
            .as_ref()
            .is_some_and(|prefix| !archive_frame.starts_with(&prefix.frame))
    {
        return Err(refused());
    }
    verify_first_output_pair(
        store,
        source,
        &key,
        &trusted,
        (&head_frame, &archive_frame, original_context),
        selected,
    )?;

    let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
    let parent_scope = (original_context, parent_id);
    let scope = ColdGovernedWriteScope {
        store,
        source,
        root: root.as_ref().ok_or_else(refused)?,
        native: caller,
        parent: parent_scope,
    };
    let mut require_inputs =
        |stage: &mut Option<OpenedTextControl>,
         scratch: &mut Option<OpenedTextControl>,
         archive: &mut Option<OpenedTextControl>,
         stages: &mut [(PathBuf, OpenedTextControl)],
         completion: &mut Option<ResponseCompletion>| {
            scope.require_current(parent_scope)?;
            for (path, record) in stages {
                require_exact_held(path, record)?;
            }
            require_prefix(&scratch_path, scratch)?;
            require_prefix(&archive_path, archive)?;
            if let Some(held) = completion {
                require_prefix(&response, &mut held.original)?;
            }
            pages.require_named()?;
            origin.require_named_files_with_first_stage(source, stage.as_mut())?;
            require_exact_held(&head_path, &mut parent)?;
            require_successor_stages_absent(target, parent_id)?;
            require_successor_stages_absent(target, child_id)?;
            scope.require_live_cached(parent_scope)
        };
    require_inputs(
        &mut stage,
        &mut scratch,
        &mut archive,
        &mut stages,
        &mut completion,
    )?;
    // An authenticated Response may have survived before its final
    // directory flush. Cover the existing journal before writing outputs.
    for (name, opened) in &mut stages {
        sync_existing(name, opened)?;
    }
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(
        &mut stage,
        &mut scratch,
        &mut archive,
        &mut stages,
        &mut completion,
    )?;
    if !stored_complete {
        if let Some(torn) = scratch.as_ref() {
            // With the original Head still selected and Stage absent, no
            // output of this repair could have been published. Stage is
            // always directory-synced before creating the linked Archive.
            let mut old_archive = None;
            if let Some(raw_head) = torn.frame.get(..selected_head::FRAME_LEN) {
                if let Ok(known_head) = selected_head::GovernedHeadData::open_data(&key, raw_head) {
                    // Preserve a different complete pair even when its
                    // journal sizes differ from the files now present.
                    if known_head.transition != selected.transition
                        || id_data(&torn.frame[selected_head::FRAME_LEN..]) == known_head.archive
                    {
                        return Err(refused());
                    }
                    old_archive = Some(archive_child(target, known_head.archive.as_bytes())?);
                }
            }
            require_inputs(
                &mut stage,
                &mut scratch,
                &mut archive,
                &mut stages,
                &mut completion,
            )?;
            if let Some(archive) = old_archive {
                absent(&archive)?;
            }
            scope.require_live_cached(parent_scope)?;
            super::super::reservation::retire_named_control(
                target,
                &scratch_path,
                scratch.take().ok_or_else(refused)?,
            )?;
        }
        require_inputs(
            &mut stage,
            &mut scratch,
            &mut archive,
            &mut stages,
            &mut completion,
        )?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(pair_len));
        bytes.extend_from_slice(&head_frame);
        bytes.extend_from_slice(&archive_frame);
        scratch = Some(cover_recovery_control(&scratch_path, bytes, None)?);
    } else {
        sync_existing(&scratch_path, scratch.as_mut().ok_or_else(refused)?)?;
    }
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(
        &mut stage,
        &mut scratch,
        &mut archive,
        &mut stages,
        &mut completion,
    )?;
    if let Some(held) = completion.take() {
        // The independently verified pair is now durable. A restart can
        // recover the same sealed Response even if this write stops early.
        let covered = cover_recovery_control(&response, held.frame, held.original)?;
        crate::store::persistence::sync_directory(target).map_err(io)?;
        stages.push((response.clone(), covered));
        require_inputs(
            &mut stage,
            &mut scratch,
            &mut archive,
            &mut stages,
            &mut completion,
        )?;
    }
    stage = Some(cover_recovery_control(&stage_path, head_frame, stage)?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(
        &mut stage,
        &mut scratch,
        &mut archive,
        &mut stages,
        &mut completion,
    )?;
    archive = Some(cover_recovery_control(
        &archive_path,
        archive_frame,
        archive,
    )?);
    crate::store::persistence::sync_directory(target).map_err(io)?;
    require_inputs(
        &mut stage,
        &mut scratch,
        &mut archive,
        &mut stages,
        &mut completion,
    )?;
    Ok(FirstOutputRole::First(Box::new(CompleteStagedMembership {
        origin,
        parent,
        child: (stage_path, stage.ok_or_else(refused)?),
        archive: (archive_path, archive.ok_or_else(refused)?),
        stages,
        scratch: Some(OutputCopy {
            path: scratch_path,
            file: scratch.ok_or_else(refused)?,
            _additional_fee: None,
        }),
        predecessors: CompleteStagedPredecessors::First(pages),
        selected,
        parent_id,
        _lease: lease,
        _fee: fee,
    })))
}

fn prepare_missing_response(
    key: &[u8; 32],
    prefix: &GovernedArchiveFrames<'_>,
    response: &mut Option<OpenedTextControl>,
    copy: Option<&OpenedTextControl>,
    rng: &mut dyn CryptoRngCore,
) -> Result<Option<ResponseCompletion>, AppError> {
    let stored = copy.and_then(|copy| response_from_copy(key, prefix, &copy.frame).ok());
    let frame = match stored {
        Some(frame) => frame,
        // A canonical Response can independently prove the ordinary
        // recovery path even when an older scratch was interrupted.
        None if response.is_some() => return Ok(None),
        None => {
            // An unauthenticated copy cannot supply any original bytes.
            // The normal pair checks will preserve it unless its length
            // and original canonical absence prove a torn prewrite.
            let outcome = outcome::open_outcome_data(key, prefix.entry, prefix.outcome)?;
            let spec = welcome_intent::open_data(key, prefix.governing, prefix.welcome_intent)?;
            let preimage = spec.signing_bytes_data().map_err(|_| refused())?;
            let signature =
                header_signing::AddSigningParent::from_welcome_intent(prefix.welcome_intent)?
                    .open_raw(key, prefix.welcome_attempt, prefix.raw_welcome)?;
            let wire = response::OriginalResponse {
                preimage: &preimage,
                signature: &signature,
                payloads: outcome::welcome_bodies(prefix.entry, &outcome)?,
            }
            .reconstruct_packet()?;
            response::seal_data(key, prefix.raw_welcome, &wire, rng)?
        }
    };
    if let Some(original) = response.as_ref() {
        if original.frame == frame {
            return Ok(None);
        }
        if !frame.starts_with(&original.frame) {
            return Err(refused());
        }
    }
    Ok(Some(ResponseCompletion {
        original: response.take(),
        frame,
    }))
}

fn response_from_copy(
    key: &[u8; 32],
    prefix: &GovernedArchiveFrames<'_>,
    copy: &[u8],
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let (head, archive) = copy
        .split_at_checked(selected_head::FRAME_LEN)
        .ok_or_else(refused)?;
    let head = selected_head::GovernedHeadData::open_data(key, head)?;
    let clear = open_data(key, head.archive, archive)?;
    let (_, recorded) = decode_data(&clear)?;
    let original = prefix.ordered();
    let actual = recorded.ordered();
    if actual[..actual.len() - 1] != original[..original.len() - 1] {
        return Err(refused());
    }
    Ok(Zeroizing::new(recorded.response.to_vec()))
}

fn require_recorded_journal(
    key: &[u8; 32],
    selected: selected_head::GovernedHeadData,
    archive: &[u8],
    current: &GovernedArchiveFrames<'_>,
) -> Result<(), AppError> {
    let clear = open_data(key, selected.archive, archive)?;
    let (_, recorded) = decode_data(&clear)?;
    if recorded.ordered() != current.ordered() {
        return Err(refused());
    }
    Ok(())
}

pub(super) fn require_prefix(
    path: &Path,
    original: &mut Option<OpenedTextControl>,
) -> Result<(), AppError> {
    match original {
        Some(prefix) => require_exact_held(path, prefix),
        None => absent(path),
    }
}

pub(super) fn observe_prefix(
    path: &Path,
    maximum: usize,
) -> Result<Option<OpenedTextControl>, AppError> {
    if is_absent(path) {
        return Ok(None);
    }
    read_paid_control_prefix(path, maximum).map(Some)
}

pub(super) fn read_add_records(
    target: &Path,
    parent: Option<TextHeadIdData>,
) -> Result<Vec<(PathBuf, OpenedTextControl)>, AppError> {
    read_add_prefix(target, parent, JOURNAL_RECORDS)
}

fn read_add_prefix(
    target: &Path,
    parent: Option<TextHeadIdData>,
    count: usize,
) -> Result<Vec<(PathBuf, OpenedTextControl)>, AppError> {
    ADD_STAGES[..count]
        .iter()
        .zip(&BODY_CAPS[2..])
        .map(|(name, &(minimum, maximum))| {
            let path = add_stage_path(target, name, parent)?;
            let opened = read_paid_control_prefix(&path, maximum)?;
            if opened.frame.len() < minimum {
                return Err(refused());
            }
            Ok((path, opened))
        })
        .collect()
}

pub(super) fn original_frames<'a>(
    parent_head: &'a [u8],
    parent_archive: &'a [u8],
    records: &'a [(PathBuf, OpenedTextControl)],
) -> Result<GovernedArchiveFrames<'a>, AppError> {
    let (response, records) = records.split_last().ok_or_else(refused)?;
    original_frames_with_response(parent_head, parent_archive, records, &response.1.frame)
}

fn original_frames_with_response<'a>(
    parent_head: &'a [u8],
    parent_archive: &'a [u8],
    records: &'a [(PathBuf, OpenedTextControl)],
    response: &'a [u8],
) -> Result<GovernedArchiveFrames<'a>, AppError> {
    let [fence, request, entry, outcome, header_attempt, raw_header, governing, welcome_intent, welcome_attempt, raw_welcome] =
        records
    else {
        return Err(refused());
    };
    Ok(GovernedArchiveFrames {
        parent_head,
        parent_archive,
        fence: &fence.1.frame,
        request: &request.1.frame,
        entry: &entry.1.frame,
        outcome: &outcome.1.frame,
        header_attempt: &header_attempt.1.frame,
        raw_header: &raw_header.1.frame,
        governing: &governing.1.frame,
        welcome_intent: &welcome_intent.1.frame,
        welcome_attempt: &welcome_attempt.1.frame,
        raw_welcome: &raw_welcome.1.frame,
        response,
    })
}

fn seal_first_outputs(
    key: &[u8; 32],
    frames: &GovernedArchiveFrames<'_>,
    (context, before_archive, generation): (TextContextIdData, ArchiveHeadId, u64),
    rng: &mut dyn CryptoRngCore,
) -> Result<(Zeroizing<Vec<u8>>, Zeroizing<Vec<u8>>), AppError> {
    let labels = original_archive_labels(key, frames, context, before_archive)?;
    let archive = seal_data(key, labels, frames, rng)?;
    let head = selected_head::GovernedHeadData::after_first_archive(
        labels,
        id_data(&archive),
        generation,
    )?
    .seal_data(key, rng)?;
    Ok((head, archive))
}

pub(super) fn original_archive_labels(
    key: &[u8; 32],
    frames: &GovernedArchiveFrames<'_>,
    context: TextContextIdData,
    before_archive: ArchiveHeadId,
) -> Result<GovernedArchiveLabels, AppError> {
    let outcome = outcome::open_outcome_data(key, frames.entry, frames.outcome)?;
    let (epoch, authenticator) = outcome::archive_transition_data(frames.entry, &outcome)?;
    let signature = header_signing::AddSigningParent::from_outcome(frames.outcome)?.open_raw(
        key,
        frames.header_attempt,
        frames.raw_header,
    )?;
    let header = governing_record::open_data(
        key,
        frames.raw_header,
        frames.governing,
        &signature,
        outcome::governing_bodies(frames.entry, &outcome)?,
    )?;
    Ok(GovernedArchiveLabels {
        context,
        before_head: TextHeadIdData::of_data(frames.parent_head),
        before_archive,
        header: header.id(),
        state: header.spec().state,
        epoch,
        authenticator,
    })
}
