//! Held inputs for a first or later Add, including an incomplete Response.
use super::first_response::{observe_prefix, require_prefix};
use super::*;
use crate::store::persistence::v2_text::control::governed_add::held::cover_recovery_control;

const JOURNAL_RECORDS: usize = ADD_STAGES.len() - 1;

pub(super) struct AddJournal {
    pub(super) records: Vec<(PathBuf, OpenedTextControl)>,
    completion: Option<ResponseCompletion>,
}

struct ResponseCompletion {
    path: PathBuf,
    original: Option<OpenedTextControl>,
    frame: Zeroizing<Vec<u8>>,
}

/// The original parent determines the exact spelling of both roles.
pub(super) fn has_response_evidence(
    target: &Path,
    parent: Option<TextHeadIdData>,
) -> Result<bool, AppError> {
    let response = add_stage_path(target, response::NAME, parent)?;
    let raw = add_stage_path(target, header_signing::WELCOME_RAW_NAME, parent)?;
    Ok(!is_absent(&response) || !is_absent(&raw))
}

impl AddJournal {
    pub(super) fn capture(
        key: &[u8; 32],
        target: &Path,
        parent: ([&[u8]; 2], Option<TextHeadIdData>),
        stage: Option<&OpenedTextControl>,
        copy: Option<&OpenedTextControl>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        // Once a canonical Stage exists the complete canonical Response
        // must prove itself. Only a pre-Stage cut can finish the Response.
        if stage.is_some() {
            return Ok(Self {
                records: read_records(target, parent.1, JOURNAL_RECORDS)?,
                completion: None,
            });
        }
        let path = add_stage_path(target, response::NAME, parent.1)?;
        let mut original = observe_prefix(&path, response::MAX_BYTES)?;
        let mut records = read_records(target, parent.1, JOURNAL_RECORDS - 1)?;
        let prefix = original_frames(parent.0, &records, &[])?;
        let copied = copy.and_then(|copy| {
            response_from_copy(key, &prefix, &copy.frame, parent.1.is_some()).ok()
        });
        let candidate = match copied {
            Some(sealed) => Some(sealed),
            // A complete named Response can prove itself even when the
            // recovery copy was interrupted.
            None if original.is_some() => None,
            // Only the original retained signature is available here.
            // A torn copy can supply no bytes. The owning selector checks
            // any required retirement before it makes a disk mutation.
            None => Some(reconstruct_response(key, &prefix, rng)?),
        };
        let completion = match (candidate, original.as_ref()) {
            (Some(sealed), Some(existing)) if sealed == existing.frame => None,
            (Some(sealed), Some(existing)) if !sealed.starts_with(&existing.frame) => {
                return Err(refused());
            }
            (Some(frame), _) => Some(ResponseCompletion {
                path: path.clone(),
                original: original.take(),
                frame,
            }),
            (None, _) => None,
        };
        if completion.is_none() {
            records.push((path, original.ok_or_else(refused)?));
        }
        Ok(Self {
            records,
            completion,
        })
    }

    pub(super) fn frames<'a>(
        &'a self,
        parent: [&'a [u8]; 2],
    ) -> Result<GovernedArchiveFrames<'a>, AppError> {
        if let Some(held) = &self.completion {
            original_frames(parent, &self.records, &held.frame)
        } else {
            let (response, records) = self.records.split_last().ok_or_else(refused)?;
            original_frames(parent, records, &response.1.frame)
        }
    }

    pub(super) fn is_finishing_response(&self) -> bool {
        self.completion.is_some()
    }

    pub(super) fn require(&mut self) -> Result<(), AppError> {
        for (path, record) in &mut self.records {
            require_exact_held(path, record)?;
        }
        if let Some(held) = &mut self.completion {
            require_prefix(&held.path, &mut held.original)?;
        }
        Ok(())
    }

    pub(super) fn sync_covered(&mut self, target: &Path) -> Result<(), AppError> {
        for (path, record) in &mut self.records {
            sync_existing(path, record)?;
        }
        crate::store::persistence::sync_directory(target).map_err(io)
    }

    /// The caller holds and has synced the authenticated output pair.
    pub(super) fn finish_response(&mut self, target: &Path) -> Result<(), AppError> {
        if let Some(held) = self.completion.take() {
            let record = cover_recovery_control(&held.path, held.frame, held.original)?;
            crate::store::persistence::sync_directory(target).map_err(io)?;
            self.records.push((held.path, record));
        }
        Ok(())
    }
}

fn reconstruct_response(
    key: &[u8; 32],
    original: &GovernedArchiveFrames<'_>,
    rng: &mut dyn CryptoRngCore,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let outcome = outcome::open_outcome_data(key, original.entry, original.outcome)?;
    let spec = welcome_intent::open_data(key, original.governing, original.welcome_intent)?;
    let preimage = spec.signing_bytes_data().map_err(|_| refused())?;
    let signature = header_signing::AddSigningParent::from_welcome_intent(original.welcome_intent)?
        .open_raw(key, original.welcome_attempt, original.raw_welcome)?;
    let wire = response::OriginalResponse {
        preimage: &preimage,
        signature: &signature,
        payloads: outcome::welcome_bodies(original.entry, &outcome)?,
    }
    .reconstruct_packet()?;
    response::seal_data(key, original.raw_welcome, &wire, rng)
}

fn response_from_copy(
    key: &[u8; 32],
    prefix: &GovernedArchiveFrames<'_>,
    copy: &[u8],
    later: bool,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let (head, archive) = copy
        .split_at_checked(selected_head::FRAME_LEN)
        .ok_or_else(refused)?;
    let clear = if later {
        let head = selected_head::GovernedHeadData::open_governed_data(key, head)?;
        if head.kind != GovernedHeadKind::Add {
            return Err(refused());
        }
        open_later_data(key, &head, archive)?
    } else {
        let head = selected_head::GovernedHeadData::open_data(key, head)?;
        open_data(key, head.archive, archive)?
    };
    let (_, recorded) = if later {
        decode_later_data(&clear)?
    } else {
        decode_data(&clear)?
    };
    let original = prefix.ordered();
    let actual = recorded.ordered();
    if actual[..actual.len() - 1] != original[..original.len() - 1] {
        return Err(refused());
    }
    Ok(Zeroizing::new(recorded.response.to_vec()))
}

fn read_records(
    target: &Path,
    parent: Option<TextHeadIdData>,
    count: usize,
) -> Result<Vec<(PathBuf, OpenedTextControl)>, AppError> {
    use crate::store::persistence::v2_text::io::read_paid_control_prefix;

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

fn original_frames<'a>(
    [parent_head, parent_archive]: [&'a [u8]; 2],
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
