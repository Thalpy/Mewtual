//! Physical writer for one Remove on the exact selected founder archive.
use super::*;
use crate::store::persistence::v2_text::control::governed_add::archive::removal;
use crate::store::persistence::v2_text::io::{archive_child, read_control_into};
use catcoms_replication::chat::owner_header::{OwnerBodyId, OwnerHeaderId, SignedOwnerHeader};
use catcoms_sync::owner_v2::{V2FounderRemoveOutcomeData, V2InstalledFounderAddData};

mod cold;
pub(in crate::store) use cold::PreparedColdGovernedRemove;

const ROLE: &[u8] = b"catcoms/private-chat-text-governed-remove/v1\0";
const STEPS: [&[u8]; 4] = [b"intent", b"sdk-entry", b"sdk-outcome", b"header-attempt"];
const RECORD_DOMAIN: &str = "catcoms/private-chat-text-governed-remove-record/v1";
const MAX_RECORD: usize = archive::MAX_BYTES;
const SMALL: usize = 1024;

#[cfg(all(test, any(windows, target_os = "linux")))]
type BeforeRemoveSelection = Box<dyn FnOnce(&Path)>;

#[cfg(all(test, any(windows, target_os = "linux")))]
std::thread_local! {
    static BEFORE_REMOVE_SELECTION: std::cell::Cell<Option<BeforeRemoveSelection>> = const { std::cell::Cell::new(None) };
    static EXHAUST_REMOVE_OUTPUT_POOL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(in crate::store::persistence::v2_text::control::governed_add) const REMOVE_INTENT_MAX: usize =
    SMALL;

pub(in crate::store::persistence::v2_text::control::governed_add) fn open_remove_intent(
    frame: &[u8],
    key: &[u8; 32],
    parent: TextHeadIdData,
    context: TextContextIdData,
    archive: ArchiveHeadId,
) -> Result<OwnerBodyId, AppError> {
    if frame.len() > SMALL {
        return Err(refused());
    }
    let key = GovernedAddFenceData::wal_key(key);
    let plain = Zeroizing::new(unseal(&key, &unframe(frame)?)?);
    let mut decoder = catcoms_wire::Decoder::new(&plain);
    if field(&mut decoder, WAL_TAG.len())? != WAL_TAG
        || decoder.get_u16().map_err(|_| refused())? != REMOVE_WAL_VERSION
    {
        return Err(refused());
    }
    for expected in [
        ROLE,
        STEPS[0],
        parent.as_bytes(),
        context.as_bytes(),
        archive.as_bytes(),
    ] {
        if field(&mut decoder, expected.len())? != expected {
            return Err(refused());
        }
    }
    let admission = OwnerBodyId::from_bytes(b32(&mut decoder)?);
    let verifier = b32(&mut decoder)?;
    decoder.finish().map_err(|_| refused())?;
    if verifier == [0; 32] {
        return Err(refused());
    }
    // Recovery only needs the authenticated label of an open Admission.
    // The fetch verifier is neither returned nor used as live authority.
    Ok(admission)
}

/// Authenticate one loose Remove record against the exact selected archive
/// fields and the preceding ciphertext. Recovery never recreates a record.
pub(in crate::store::persistence::v2_text::control::governed_add) fn read_removal_record(
    path: &Path,
    key: &[u8; 32],
    step: usize,
    parent: &[u8; 32],
    fields: &[&[u8]],
) -> Result<OpenedTextControl, AppError> {
    let step_tag = STEPS.get(step).ok_or_else(refused)?;
    let record = if step == 2 {
        read_control_into(
            path,
            MAX_RECORD,
            &mut Some(Zeroizing::new(Vec::with_capacity(MAX_RECORD + 1))),
        )?
    } else {
        read_control(path, SMALL)?
    };
    let (tag, domain, _) = TextControlKindData::Wal.domains();
    let key = Zeroizing::new(blake3::derive_key(domain, key));
    let plain = Zeroizing::new(unseal(&key, &unframe(&record.frame)?)?);
    let mut decoder = catcoms_wire::Decoder::new(&plain);
    if field(&mut decoder, tag.len())? != tag
        || decoder.get_u16().map_err(|_| refused())? != REMOVE_WAL_VERSION
    {
        return Err(refused());
    }
    for expected in [ROLE, *step_tag, parent.as_slice()]
        .into_iter()
        .chain(fields.iter().copied())
    {
        if field(&mut decoder, expected.len())? != expected {
            return Err(refused());
        }
    }
    decoder.finish().map_err(|_| refused())?;
    Ok(record)
}

struct CertifiedOutcome {
    identity: [u8; 32],
    data: PreparedSmallControl,
    outputs: Option<RemoveOutputPayment>,
    _fee: CatalogReadReservation,
}

struct RemoveOutputPayment {
    archive_bytes: usize,
    archive: CatalogReadReservation,
    copy: CatalogReadReservation,
}

struct PendingSelection {
    expected: V2InstalledFounderAddData,
    path: PathBuf,
    archive: PreparedSmallControl,
    head: PreparedSmallControl,
    copy: Option<RemoveRecoveryCopy>,
    entered: bool,
    _fee: CatalogReadReservation,
}

struct RemoveRecoveryCopy {
    path: PathBuf,
    record: PreparedSmallControl,
    _fee: CatalogReadReservation,
}

impl PendingSelection {
    fn cover_staged(
        &mut self,
        stage: &Path,
        mut cover: impl FnMut(&mut PreparedSmallControl, &Path, usize) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        // Both sealed outputs must survive before the canonical Stage
        // can name an Archive that has yet to reach disk.
        const COPY_CAP: usize = selected_head::FRAME_LEN + removal::MAX_REMOVE_ARCHIVE;
        let copy = self.copy.as_mut().ok_or_else(refused)?;
        cover(&mut copy.record, &copy.path, COPY_CAP)?;
        #[cfg(feature = "native-chat-test-hooks")]
        if cold::REFUSE_REMOVE_COPY.replace(false) {
            return Err(refused());
        }
        cover(&mut self.head, stage, selected_head::FRAME_LEN)?;
        #[cfg(feature = "native-chat-test-hooks")]
        if cold::REFUSE_REMOVE_STAGE_ONLY.replace(false) {
            return Err(refused());
        }
        cover(&mut self.archive, &self.path, MAX_RECORD)?;
        #[cfg(feature = "native-chat-test-hooks")]
        if cold::REFUSE_COMPLETE_REMOVE_STAGE.replace(false) {
            return Err(refused());
        }
        // The intervening archive flush may be slow. The final selector
        // rechecks these same files again under its original custody.
        self.require_staged_outputs(stage)
    }

    fn require_staged_outputs(&mut self, stage: &Path) -> Result<(), AppError> {
        let copy = self.copy.as_mut().ok_or_else(refused)?;
        copy.record.require_covered(&copy.path)?;
        self.archive.require_covered(&self.path)?;
        self.head.require_covered(stage)
    }

    fn retire_copy(
        &mut self,
        target: &Path,
        head: &Path,
        require_live: impl FnOnce() -> Result<(), AppError>,
    ) {
        let Some(copy) = self.copy.take() else {
            return;
        };
        // Once both canonical files are durable, a refused cleanup leaves
        // the disk copy inert and still releases the retained buffer.
        if self.archive.require_covered(&self.path).is_ok()
            && self.head.require_covered(head).is_ok()
        {
            if let Some(original) = copy.record.original {
                retire_remove_copy(target, &copy.path, original, require_live);
            }
        }
    }
}

struct RemoveRecords {
    paths: [PathBuf; 5],
    admission: OwnerBodyId,
    verifier: [u8; 32],
    intent: PreparedSmallControl,
    entry: PreparedSmallControl,
    outcome: Option<CertifiedOutcome>,
    attempt: Option<PreparedSmallControl>,
    selection: Option<PendingSelection>,
    _fee: CatalogReadReservation,
}

pub(in crate::store) struct PreparedGovernedRemoveFence {
    prior: HeldColdFounderAdd,
    records: RemoveRecords,
}

impl PreparedGovernedRemoveFence {
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store) fn before_selection_for_test(hook: BeforeRemoveSelection) {
        assert!(BEFORE_REMOVE_SELECTION.replace(Some(hook)).is_none());
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store) fn with_exhausted_output_pool_for_test<T>(
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        assert!(!EXHAUST_REMOVE_OUTPUT_POOL.replace(true));
        let outcome = run();
        (outcome, !EXHAUST_REMOVE_OUTPUT_POOL.replace(false))
    }

    pub(in crate::store) fn require_warm_review_parent_anchor(
        &mut self,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
        anchor: (OwnerHeaderId, u64),
    ) -> Result<(), AppError> {
        self.prior.require_warm_review_parent_anchor(guard, anchor)
    }

    pub(in crate::store) fn prepare(
        store: &ServerStore,
        source: &GenesisSourceDataRef<'_>,
        seed: &SelectedV2TextHead,
        installed: (TextHeadIdData, V2InstalledFounderAddData),
        admission: OwnerBodyId,
        verifier: [u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        selected_head::next_supported_epoch(installed.1.epoch)?;
        source.require_original_negative(store)?;
        let prior = HeldColdFounderAdd::capture(
            store,
            source.source(),
            *seed.head_data().context.spec_data().pin.as_bytes(),
        )?;
        prior.require_installed_parent(source.source(), installed.0, installed.1)?;
        let records = RemoveRecords::prepare(
            store,
            seed.physical_query_data().target,
            &prior,
            admission,
            verifier,
            rng,
        )?;
        source.require_original_negative(store)?;
        Ok(Self { prior, records })
    }

    pub(in crate::store) fn matches_admission(&self, admission: OwnerBodyId) -> bool {
        self.records.admission == admission
    }

    /// The host only enters the native private candidate after these two
    /// original files have both been covered under Current.
    pub(in crate::store) fn cover_sdk_entry(
        &mut self,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
    ) -> Result<(), AppError> {
        self.prior.require_writer_parent_current(guard)?;
        self.records
            .cover_entry(|record, path, max| record.cover(path, max, guard))?;
        self.prior.require_writer_parent_current(guard)
    }

    pub(in crate::store) fn prepare_outcome(
        &mut self,
        store: &ServerStore,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        self.records.prepare_outcome(store, outcome, rng)
    }

    pub(in crate::store) fn cover_signing_attempt(
        &mut self,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
    ) -> Result<(), AppError> {
        self.prior.require_writer_parent_current(guard)?;
        self.records
            .cover_attempt(|record, path, max| record.cover(path, max, guard))?;
        self.prior.require_writer_parent_current(guard)
    }

    pub(in crate::store) fn prepare_archive(
        &mut self,
        store: &ServerStore,
        header: &SignedOwnerHeader,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        self.records.prepare_archive(
            store,
            self.prior.writer_parent_data().4,
            header,
            outcome,
            rng,
        )
    }

    pub(in crate::store) fn selection_entered(&self) -> bool {
        self.records
            .selection
            .as_ref()
            .is_some_and(|selection| selection.entered)
    }
}

impl RemoveRecords {
    fn prepare(
        store: &ServerStore,
        target: &Path,
        prior: &HeldColdFounderAdd,
        admission: OwnerBodyId,
        verifier: [u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Self, AppError> {
        let (context, parent, archive, _, _) = prior.writer_parent_data();
        let fee = reserve(
            store,
            15 * MAX_TEXT_PATH + 10 * SMALL + 4 * std::mem::size_of::<Self>(),
        )?;
        let child = |name| governed_add_successor_child(target, name, parent.as_bytes());
        let [entry, outcome, attempt, head] = REMOVE_STAGES;
        let paths = [
            child(STAGE)?,
            child(entry)?,
            child(outcome)?,
            child(attempt)?,
            child(head)?,
        ];
        let key = Zeroizing::new(store.keys.db_key()?);
        let intent = seal_record(
            &key,
            0,
            parent.as_bytes(),
            &[
                context.as_bytes(),
                archive.as_bytes(),
                admission.as_bytes(),
                &verifier,
            ],
            rng,
        )?;
        let entry = seal_record(&key, 1, blake3::hash(&intent).as_bytes(), &[], rng)?;
        Ok(Self {
            paths,
            admission,
            verifier,
            intent: PreparedSmallControl::new(intent),
            entry: PreparedSmallControl::new(entry),
            outcome: None,
            attempt: None,
            selection: None,
            _fee: fee,
        })
    }

    fn cover_entry(
        &mut self,
        mut cover: impl FnMut(&mut PreparedSmallControl, &Path, usize) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        cover(&mut self.intent, &self.paths[0], SMALL)?;
        #[cfg(feature = "native-chat-test-hooks")]
        if cold::REFUSE_RESERVED_REMOVE.replace(false) {
            return Err(refused());
        }
        cover(&mut self.entry, &self.paths[1], SMALL)
    }

    fn prepare_outcome(
        &mut self,
        store: &ServerStore,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        let parent = self.entry.covered_frame()?;
        let identity = outcome_identity(outcome, self.admission)?;
        if let Some(prepared) = &self.outcome {
            return (prepared.identity == identity)
                .then_some(())
                .ok_or_else(refused);
        }
        let body = outcome.unsigned.body_data().encode();
        let (epoch, auth) = outcome.result.selected_epoch_data();
        let fields = [
            outcome.result.commit_data(),
            outcome.result.secret_snapshot_data(),
            body.as_slice(),
            outcome.unsigned.image_data(),
            outcome.unsigned.signing_bytes_data(),
            &epoch.to_be_bytes(),
            &auth,
        ];
        let size = outcome_size(&fields)?;
        let fee = reserve(store, 5 * (size + 1))?;
        let archive_bytes = removal::archive_size_before_signing(outcome, body.len())?;
        let archive_work = outcome_size(&[
            outcome.result.secret_snapshot_data(),
            outcome.result.commit_data(),
            outcome.unsigned.image_data(),
        ])?;
        #[cfg(all(test, any(windows, target_os = "linux")))]
        let _pressure = if EXHAUST_REMOVE_OUTPUT_POOL.replace(false) {
            let pool = output_pool(store)?;
            Some(pool.try_reserve(pool.capacity() - pool.charged_for_test())?)
        } else {
            None
        };
        // Sign only when the original output work and its recovery copy
        // are already paid. A hot pool can stop this same SDK outcome
        // before the one-time Header Attempt is written.
        let outputs = RemoveOutputPayment {
            archive_bytes,
            archive: reserve(store, 6 * (archive_work + 1))?,
            copy: reserve(
                store,
                copy_payment_size(archive_bytes + selected_head::FRAME_LEN),
            )?,
        };
        let key = Zeroizing::new(store.keys.db_key()?);
        let raw = seal_record(&key, 2, blake3::hash(parent).as_bytes(), &fields, rng)?;
        let attempt = seal_record(
            &key,
            3,
            blake3::hash(&raw).as_bytes(),
            &[outcome.unsigned.signing_bytes_data()],
            rng,
        )?;
        self.outcome = Some(CertifiedOutcome {
            identity,
            data: PreparedSmallControl::new(raw),
            outputs: Some(outputs),
            _fee: fee,
        });
        self.attempt = Some(PreparedSmallControl::new(attempt));
        Ok(())
    }

    fn cover_attempt(
        &mut self,
        mut cover: impl FnMut(&mut PreparedSmallControl, &Path, usize) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.intent.require_covered(&self.paths[0])?;
        self.entry.require_covered(&self.paths[1])?;
        cover(
            &mut self.outcome.as_mut().ok_or_else(refused)?.data,
            &self.paths[2],
            MAX_RECORD,
        )?;
        cover(
            self.attempt.as_mut().ok_or_else(refused)?,
            &self.paths[3],
            SMALL,
        )
    }

    fn prepare_archive(
        &mut self,
        store: &ServerStore,
        original: &[u8],
        header: &SignedOwnerHeader,
        outcome: &V2FounderRemoveOutcomeData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), AppError> {
        self.attempt.as_ref().ok_or_else(refused)?.covered_frame()?;
        let certified = self.outcome.as_mut().ok_or_else(refused)?;
        if certified.identity != outcome_identity(outcome, self.admission)? {
            return Err(refused());
        }
        let (epoch, authenticator) = outcome.result.selected_epoch_data();
        let expected = V2InstalledFounderAddData {
            epoch,
            authenticator,
            header: header.id(),
            state: header.spec().state,
        };
        if let Some(selection) = &self.selection {
            return (expected == selection.expected)
                .then_some(())
                .ok_or_else(refused);
        }
        let outputs = certified.outputs.as_ref().ok_or_else(refused)?;
        let quoted_pair = outputs.archive_bytes + selected_head::FRAME_LEN;
        outputs
            .copy
            .validate(output_pool(store)?, copy_payment_size(quoted_pair))?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let prepared = removal::seal_data(&key, original, self.verifier, header, outcome, rng)?;
        let target = self.paths[4].parent().ok_or_else(refused)?;
        let path = archive_child(target, removal::archive_id(&prepared.archive).as_bytes())?;
        let parent = TextHeadIdData::of_data(original);
        let copy_path =
            governed_add_successor_child(target, REMOVE_OUTPUT_PAIR, parent.as_bytes())?;
        let copy_len = prepared.head.len() + prepared.archive.len();
        if prepared.head.len() != selected_head::FRAME_LEN
            || prepared.archive.len() != outputs.archive_bytes
        {
            return Err(refused());
        }
        let outputs = certified.outputs.take().ok_or_else(refused)?;
        let mut copy = Zeroizing::new(Vec::with_capacity(copy_len));
        copy.extend_from_slice(&prepared.head);
        copy.extend_from_slice(&prepared.archive);
        self.selection = Some(PendingSelection {
            expected,
            path,
            archive: PreparedSmallControl::new(prepared.archive),
            head: PreparedSmallControl::new(prepared.head),
            copy: Some(RemoveRecoveryCopy {
                path: copy_path,
                record: PreparedSmallControl::new(copy),
                _fee: outputs.copy,
            }),
            entered: false,
            _fee: outputs.archive,
        });
        Ok(())
    }

    fn require_entry(&mut self) -> Result<(), AppError> {
        self.intent.require_covered(&self.paths[0])?;
        self.entry.require_covered(&self.paths[1])
    }

    fn require_attempt(&mut self) -> Result<(), AppError> {
        self.require_entry()?;
        self.outcome
            .as_mut()
            .ok_or_else(refused)?
            .data
            .require_covered(&self.paths[2])?;
        self.attempt
            .as_mut()
            .ok_or_else(refused)?
            .require_covered(&self.paths[3])
    }
}

impl PreparedGovernedRemoveFence {
    pub(in crate::store) fn require_selected(
        &mut self,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
        (head, expected): (TextHeadIdData, V2InstalledFounderAddData),
    ) -> Result<(), AppError> {
        guard.require_governed_native_invite_parent()?;
        let selection = self
            .records
            .selection
            .as_mut()
            .filter(|selection| selection.entered && selection.expected == expected)
            .ok_or_else(refused)?;
        let (target, directory, id) = guard.target_directory_data();
        if selection.path.parent() != Some(target)
            || self.records.paths[4].parent() != Some(target)
            || TextHeadIdData::of_data(selection.head.covered_frame()?) != head
        {
            return Err(refused());
        }
        require_absent(&self.records.paths[4])?;
        selection.archive.require_covered(&selection.path)?;
        selection
            .head
            .require_covered(&fixed_child(target, "head.bin")?)?;
        self.prior.require_writer_parent_archive(guard)?;
        crate::store::persistence::v2_genesis_activation::require_directory_name(
            target, directory, id,
        )?;
        guard.validate_source_only()
    }

    pub(in crate::store) fn encode_selected_member_transition(
        &mut self,
        store: &ServerStore,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
        installed: (TextHeadIdData, V2InstalledFounderAddData),
        request: &catcoms_sync::V2MemberAddRequestData,
    ) -> Result<Vec<u8>, AppError> {
        self.require_selected(guard, installed)?;
        let (_, epoch) = request.parent_data();
        let wire = if epoch.checked_add(1) == Some(installed.1.epoch) {
            let selection = self.records.selection.as_ref().ok_or_else(refused)?;
            let key = Zeroizing::new(store.keys.db_key()?);
            let head = selected_head::GovernedHeadData::open_governed_data(
                &key,
                selection.head.covered_frame()?,
            )?;
            removal::encode_selected_member_transition(
                &key,
                &head,
                selection.archive.covered_frame()?,
                request,
            )?
        } else {
            self.prior
                .encode_retained_member_add(store, guard.source().source(), request)?
        };
        self.require_selected(guard, installed)?;
        Ok(wire)
    }

    /// Select the exact covered archive with the already prepared matching
    /// Core and MLS pair. A lost rename reply reopens the same selected file.
    pub(in crate::store) fn select(
        &mut self,
        guard: &V2TextCurrentGroupGuard<'_, '_>,
        expected: V2InstalledFounderAddData,
        authorize: &impl Fn() -> Result<(), AppError>,
    ) -> Result<TextHeadIdData, AppError> {
        guard.require_governed_native_invite_parent()?;
        guard.require_text_control_io_quiescent()?;
        let (target, directory, id) = guard.target_directory_data();
        let head_path = fixed_child(target, "head.bin")?;
        self.records.require_attempt()?;
        let RemoveRecords {
            paths,
            intent,
            entry,
            outcome,
            attempt,
            selection,
            ..
        } = &mut self.records;
        let selection = selection.as_mut().ok_or_else(refused)?;
        let stage = &paths[4];
        if selection.expected != expected
            || selection.path.parent() != Some(target)
            || stage.parent() != Some(target)
        {
            return Err(refused());
        }
        let mut current = read_control(
            &head_path,
            crate::store::persistence::v2_text::head::MAX_TEXT_HEAD_FRAME,
        )?;
        if current.frame.as_slice() == self.prior.writer_parent_data().4 {
            self.prior.require_writer_parent_current(guard)?;
            let parent = self.prior.writer_parent_data().1;
            cold::require_no_add(target, parent)?;
            selection.cover_staged(stage, |record, path, cap| record.cover(path, cap, guard))?;
            #[cfg(all(test, any(windows, target_os = "linux")))]
            if let Some(run) = BEFORE_REMOVE_SELECTION.take() {
                run(stage);
            }
            let mut entered = selection.entered;
            let selected = select_named_head(
                (target, directory, id),
                stage,
                &head_path,
                &mut current,
                &mut entered,
                || {
                    self.prior.require_writer_parent_current(guard)?;
                    cold::require_no_add(target, parent)?;
                    intent.require_covered(&paths[0])?;
                    entry.require_covered(&paths[1])?;
                    outcome
                        .as_mut()
                        .ok_or_else(refused)?
                        .data
                        .require_covered(&paths[2])?;
                    attempt
                        .as_mut()
                        .ok_or_else(refused)?
                        .require_covered(&paths[3])?;
                    // A name that now holds equal bytes cannot stand in for
                    // the Stage or Archive this writer actually covered.
                    selection.require_staged_outputs(stage)?;
                    guard.validate_source_only()?;
                    authorize()
                },
            );
            selection.entered = entered;
            selected?;
        } else if !selection.entered
            || current.frame.as_slice() != selection.head.covered_frame()?
        {
            return Err(refused());
        }
        require_absent(stage)?;
        selection.archive.require_covered(&selection.path)?;
        selection.head.require_covered(&head_path)?;
        self.prior.require_writer_parent_archive(guard)?;
        crate::store::persistence::sync_directory(target).map_err(io)?;
        crate::store::persistence::v2_genesis_activation::require_directory_name(
            target, directory, id,
        )?;
        guard.validate_source_only()?;
        selection.retire_copy(target, &head_path, || {
            crate::store::persistence::v2_genesis_activation::require_directory_name(
                target, directory, id,
            )?;
            guard.validate_source_only()?;
            authorize()
        });
        Ok(TextHeadIdData::of_data(selection.head.covered_frame()?))
    }
}

fn output_pool(
    store: &ServerStore,
) -> Result<&crate::store::critical_namespaces::read_pool::CriticalCatalogReadPool, AppError> {
    Ok(&store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool)
}

fn reserve(store: &ServerStore, bytes: usize) -> Result<CatalogReadReservation, AppError> {
    let pool = output_pool(store)?;
    let fee = pool.try_reserve_classified(bytes, || AppError::ChatV2ArchiveBusy)?;
    fee.validate(pool, bytes)?;
    Ok(fee)
}

fn copy_payment_size(frame_len: usize) -> usize {
    3 * (frame_len + 1) + MAX_TEXT_PATH
}

fn outcome_size(fields: &[&[u8]]) -> Result<usize, AppError> {
    fields.iter().try_fold(2 * SMALL, |total, value| {
        total
            .checked_add(value.len())
            .filter(|size| *size <= MAX_RECORD)
            .ok_or_else(refused)
    })
}

fn outcome_identity(
    outcome: &V2FounderRemoveOutcomeData<'_>,
    admission: OwnerBodyId,
) -> Result<[u8; 32], AppError> {
    let spec = outcome.unsigned.body_data().spec();
    let (epoch, auth) = outcome.result.selected_epoch_data();
    if spec.frozen_tip.context.admission.as_bytes() != admission.as_bytes()
        || spec.after_epoch != epoch
    {
        return Err(refused());
    }
    let mut hash = blake3::Hasher::new_derive_key(RECORD_DOMAIN);
    for bytes in [
        outcome.result.commit_data(),
        outcome.result.secret_snapshot_data(),
        outcome.unsigned.signing_bytes_data(),
        outcome.unsigned.image_data(),
        &auth,
    ] {
        hash.update(&(bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    Ok(*hash.finalize().as_bytes())
}

fn seal_record(
    key: &[u8; 32],
    step: usize,
    parent: &[u8; 32],
    fields: &[&[u8]],
    rng: &mut dyn CryptoRngCore,
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let mut encoded = Encoder::with_capacity(outcome_size(fields)?);
    let (tag, domain, _) = TextControlKindData::Wal.domains();
    put(&mut encoded, tag)?;
    encoded.put_u16(REMOVE_WAL_VERSION);
    for value in [ROLE, STEPS[step], parent] {
        put(&mut encoded, value)?;
    }
    for value in fields {
        put(&mut encoded, value)?;
    }
    let plain = Zeroizing::new(encoded.finish());
    let key = Zeroizing::new(blake3::derive_key(domain, key));
    Ok(Zeroizing::new(frame(&seal(&key, &plain, rng)?)))
}
