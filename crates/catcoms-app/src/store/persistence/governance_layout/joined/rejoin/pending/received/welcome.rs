//! Admit one MLS Welcome for the exact covered A2 delivery, then keep the
//! closed result in a distinct Outcome. Neither file installs a member row.
use super::*;
use catcoms_replication::chat::owner_header::OwnerHeaderId;
use catcoms_rt::RequestCancellation;
use catcoms_sync::{RecoveredV2JoinedOutcome, SealedV2JoinedOutcome, V2JoinDeliveryData};

mod prefix;
pub(in crate::store::persistence::governance_layout::joined) use prefix::LINKED_A2_ROLES;
pub(in crate::store) use prefix::{
    InstalledRejoin, RejoinIndexInputs, RejoinIndexOwner, RejoinIndexRecovery, RejoinPrefixInputs,
    RejoinPrefixOwner,
};
pub use prefix::{NativeTextRejoinIndexReceipt, NativeTextRejoinPrefixReceipt};

const SDK_ATTEMPT: &str = "chat-critical-namespaces.rejoin-welcome-attempt.bin";
const OUTCOME: &str = "chat-critical-namespaces.rejoin-outcome.bin";
const ATTEMPT_TAG: &str = "catcoms/chat-v2/rejoin-welcome-attempt/v1";
const OUTCOME_TAG: &str = "catcoms/chat-v2/rejoin-outcome/v1";
const ATTEMPT_MAX: usize = 40 + 2 + 5 * 36;
// Include the complete closed provider snapshot, its inner framing, and the
// exact possible-entry hash in the independently covered outer record.
const OUTCOME_MAX: usize = 40 + 2 + 3 * 36 + 8 + 28 + 4 + 512 * 1024 + 64 * 1024;
const OUTCOME_WORK: usize = 6 * OUTCOME_MAX + 4 * MAX_FRAME + 4 * 1024 * 1024;

pub(super) fn require_unstarted(store: &ServerStore) -> Result<(), AppError> {
    absent(&fixed(store, false, SDK_ATTEMPT)?)?;
    absent(&fixed(store, false, OUTCOME)?)?;
    prefix::require_unstarted(store)
}

/// Historical coordinates of the exact covered closed SDK result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NativeTextRejoinOutcomeReceipt {
    pub request_digest: [u8; 32],
    pub header: OwnerHeaderId,
    pub epoch: u64,
}
catcoms_rt::redacted_debug! { NativeTextRejoinOutcomeReceipt; }

/// Status of the original replacement Welcome journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTextRejoinWelcomeStatus {
    WaitingForTransport,
    Held,
    Covered(NativeTextRejoinOutcomeReceipt),
}

pub(in crate::store) struct RejoinWelcomeKeyEntry<'a> {
    pub(in crate::store) source: &'a NativeChatSourceObservation,
    pub(in crate::store) pending: &'a mut NativeChatPreparedKeyCut,
    pub(in crate::store) welcome: &'a mut NativeChatPreparedKeyCut,
    pub(in crate::store) ends: &'a mut NativeChatKeyEnds,
}

pub(in crate::store) type RejoinWelcomeOwners<'a> = (
    &'a RejoinPendingOwner,
    &'a RejoinReceivedOwner,
    &'a mut Option<Box<RejoinWelcomeOwner>>,
);

struct JournalFrame {
    frame: Zeroizing<Vec<u8>>,
    held: Held,
}

impl JournalFrame {
    fn selected((file, frame): OpenedArchiveObject) -> Self {
        Self {
            held: Held::Selected(file),
            frame,
        }
    }

    fn staged(frame: Zeroizing<Vec<u8>>) -> Self {
        Self {
            held: Held::Stage(None),
            frame,
        }
    }

    fn require(&self, path: &Path) -> Result<(), AppError> {
        match &self.held {
            Held::Stage(Some(file)) => exact_retained(path, file, &self.frame),
            Held::Selected(file) => {
                exact_held(path, file, session_id(file).map_err(io)?, &self.frame)
            }
            Held::Stage(None) => Err(denied()),
        }
    }

    fn cover(&mut self, path: &Path) -> Result<(), AppError> {
        match &mut self.held {
            Held::Stage(file) => cover_new(path, &self.frame, file),
            Held::Selected(file) => cover_existing(path, file, &self.frame),
        }
    }

    fn cover_bound(
        &mut self,
        path: &Path,
        catalog: RejoinReadCatalog<'_>,
        name: &'static str,
    ) -> Result<(), AppError> {
        if let Some(file) = self.held.replay_file(catalog, name, &self.frame)? {
            return cover_existing(path, file, &self.frame);
        }
        self.cover(path)
    }
}

struct WarmGraph {
    request: Box<PreparedV2JoinRequest>,
    entered: bool,
    receipt: Option<NativeTextRejoinOutcomeReceipt>,
}

/// Warm partial work retains the original private graph. A cold Attempt
/// never creates a warm graph or re-enters the Welcome SDK.
pub(in crate::store) struct RejoinWelcomeOwner {
    warm: Option<WarmGraph>,
    recovered: Option<Box<RecoveredV2JoinedOutcome>>,
    entry: JournalFrame,
    outcome: Option<JournalFrame>,
    receipt: Option<NativeTextRejoinOutcomeReceipt>,
    covered: bool,
    retirement: UnenteredAttempt,
    pending_cookie: std::sync::Arc<()>,
    _lease: catcoms_storage::VaultPhysicalWorkLease,
    fee: CatalogReadReservation,
}

impl RejoinWelcomeOwner {
    fn can_retire_unentered(&self) -> bool {
        self.outcome.is_none()
            && self.receipt.is_none()
            && self.recovered.is_none()
            && !self.covered
            && self.warm.as_ref().is_some_and(|warm| {
                !warm.entered && warm.receipt.is_none() && !warm.request.welcome_entered_data()
            })
    }

    fn retire_unentered(
        &mut self,
        store: &ServerStore,
        inventory: &UpgradeInventory,
        (entry, outcome): (&Path, &Path),
    ) -> Result<(), AppError> {
        if !self.can_retire_unentered() {
            return Err(denied());
        }
        absent(outcome)?;
        prefix::require_unstarted(store)?;
        let Held::Stage(file) = &mut self.entry.held else {
            return Err(denied());
        };
        self.retirement
            .retire((entry, &self.entry.frame, file), store, inventory)
    }
}

fn entry_plain(
    binding: &Binding,
    (request, delivery): ([u8; 32], [u8; 32]),
    (pending, received): (&[u8], &[u8]),
) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let mut out = Encoder::with_capacity(ATTEMPT_MAX - 40);
    out.put_u16(VERSION);
    for hash in [
        binding.context.original_pending,
        request,
        delivery,
        *blake3::hash(pending).as_bytes(),
        *blake3::hash(received).as_bytes(),
    ] {
        out.put_bytes(&hash).map_err(|_| denied())?;
    }
    Ok(Zeroizing::new(out.finish()))
}

fn seal_outcome(
    key: &[u8; 32],
    attempt: &[u8],
    receipt: NativeTextRejoinOutcomeReceipt,
    snapshot: &SealedV2JoinedOutcome,
    rng: &mut impl CryptoRngCore,
) -> Result<JournalFrame, AppError> {
    let (nonce, bytes) = snapshot.encrypted_parts();
    let mut out = Encoder::with_capacity(OUTCOME_MAX - 40);
    out.put_u16(VERSION);
    for hash in [
        *blake3::hash(attempt).as_bytes(),
        receipt.request_digest,
        *receipt.header.as_bytes(),
    ] {
        out.put_bytes(&hash).map_err(|_| denied())?;
    }
    out.put_u64(receipt.epoch);
    out.put_bytes(nonce).map_err(|_| denied())?;
    out.put_bytes(bytes).map_err(|_| denied())?;
    let plain = Zeroizing::new(out.finish());
    if plain.len() > OUTCOME_MAX - 40 {
        return Err(denied());
    }
    Ok(JournalFrame::staged(seal_frame(
        key,
        OUTCOME_TAG,
        &plain,
        rng,
    )?))
}

fn open_outcome(
    key: &[u8; 32],
    attempt: &[u8],
    frame: &[u8],
    original: &OpenedPending,
) -> Result<(SealedV2JoinedOutcome, NativeTextRejoinOutcomeReceipt), AppError> {
    let plain = open_frame(key, OUTCOME_TAG, frame)?;
    let mut decoder = Decoder::new(&plain);
    let malformed = |_| denied();
    if decoder.get_u16().map_err(malformed)? != VERSION
        || decoder.get_bytes().map_err(malformed)? != blake3::hash(attempt).as_bytes()
        || decoder.get_bytes().map_err(malformed)? != original.receipt.request_digest
    {
        return Err(denied());
    }
    let header = OwnerHeaderId::from_bytes(
        decoder
            .get_bytes()
            .map_err(malformed)?
            .try_into()
            .map_err(|_| denied())?,
    );
    let epoch = decoder.get_u64().map_err(malformed)?;
    let nonce = decoder
        .get_bytes()
        .map_err(malformed)?
        .try_into()
        .map_err(|_| denied())?;
    let ciphertext = decoder.get_bytes().map_err(malformed)?;
    decoder.finish().map_err(malformed)?;
    let snapshot =
        SealedV2JoinedOutcome::from_encrypted_parts(nonce, ciphertext).map_err(|_| denied())?;
    Ok((
        snapshot,
        NativeTextRejoinOutcomeReceipt {
            request_digest: original.receipt.request_digest,
            header,
            epoch,
        },
    ))
}

impl ServerStore {
    pub(in crate::store) fn cover_rejoin_welcome(
        &self,
        (inventory, original): (
            &UpgradeInventory,
            (NativeTextJoinedRegistrationData, SelectedRejoinRemoval),
        ),
        (pending, received, slot): RejoinWelcomeOwners<'_>,
        (invite, token): (&NativeTextInvitePacketData<'_>, [u8; 32]),
        entry: (Option<RejoinWelcomeKeyEntry<'_>>, &RequestCancellation),
        rng: &mut impl CryptoRngCore,
        require_current: impl Fn() -> Result<(), AppError>,
    ) -> Result<NativeTextRejoinWelcomeStatus, AppError> {
        self.select_rejoin_welcome(
            RejoinReadCatalog::Current {
                inventory,
                original: &original,
            },
            (pending, received, slot),
            (invite, token),
            entry,
            rng,
            require_current,
        )
    }

    fn select_rejoin_welcome(
        &self,
        catalog: RejoinReadCatalog<'_>,
        (pending, received, slot): RejoinWelcomeOwners<'_>,
        (invite, token): (&NativeTextInvitePacketData<'_>, [u8; 32]),
        (mut native, caller): (Option<RejoinWelcomeKeyEntry<'_>>, &RequestCancellation),
        rng: &mut impl CryptoRngCore,
        require_current: impl Fn() -> Result<(), AppError>,
    ) -> Result<NativeTextRejoinWelcomeStatus, AppError> {
        require_current()?;
        let (inventory, (registration, removal)) = catalog.parts();
        if catalog.existing_only() && native.is_some() {
            return Err(denied());
        }
        let digest = catalog.digest(self)?;
        let pool = &self
            .governance_layout_policy
            .as_ref()
            .ok_or_else(denied)?
            .current
            .archive
            .pending
            .pool;
        pending.invoice().validate(pool, WORK_BYTES)?;
        received._fee.validate(pool, WORK)?;
        if !received.covered || !pending.matches_cookie(&received.pending_cookie) {
            return Err(denied());
        }
        let binding = Binding::new(digest, registration, removal, invite, token)?;
        let key = Zeroizing::new(self.keys.db_key()?);
        let attempt_path = fixed(self, false, ATTEMPT)?;
        let pending_path = fixed(self, false, PENDING)?;
        let received_path = fixed(self, false, RECEIVED)?;
        let paths = [attempt_path.as_path(), pending_path.as_path()];
        let files = pending.files(&binding)?;
        catalog.require_leaf(ATTEMPT, files[0])?;
        catalog.require_leaf(PENDING, files[1])?;
        let limits = pending_limits()?;
        let original = self.open_covered_rejoin_files(
            inventory,
            &binding,
            (&key, invite, limits),
            paths,
            files,
        )?;
        received.require(&received_path)?;
        let _ = received
            .held
            .replay_file(catalog, RECEIVED, &received.frame)?;
        let plaintext = open_frame(&key, PURPOSE, &received.frame)?;
        let delivery = delivery_bytes(&binding, &original, &plaintext)?;
        original
            .recovered
            .validate_pinned_join_delivery_data(delivery)
            .map_err(|_| denied())?;
        let expected = entry_plain(
            &binding,
            (
                original.receipt.request_digest,
                *blake3::hash(delivery).as_bytes(),
            ),
            (files[1].1, &received.frame),
        )?;
        let require_files = || {
            require_held_rejoin_files(paths, files)?;
            self.require_recovered_joined_removal(registration, removal)?;
            absent(&fixed(self, false, REJOIN_STAGE)?)?;
            inventory.require(self)?;
            received.require(&received_path)
        };
        let require = || {
            require_current()?;
            require_files()?;
            require_current()
        };
        let entry_path = fixed(self, false, SDK_ATTEMPT)?;
        let outcome_path = fixed(self, false, OUTCOME)?;
        let names = (entry_path.as_path(), outcome_path.as_path());
        if let Some(original) = slot.as_mut() {
            if original.retirement != UnenteredAttempt::Writing {
                if catalog.existing_only() {
                    return Err(denied());
                }
                require_files()?;
                original.retire_unentered(self, inventory, names)?;
                *slot = None;
                require_current()?;
            }
        }
        if slot.is_none() {
            let fee = pool.try_reserve(OUTCOME_WORK)?;
            let (entry, outcome, warm) = if let Some(entry) = read(&entry_path, ATTEMPT_MAX)? {
                catalog.require_leaf(SDK_ATTEMPT, (&entry.0, &entry.1))?;
                if open_frame(&key, ATTEMPT_TAG, &entry.1)? != expected {
                    return Err(denied());
                }
                let outcome = read(&outcome_path, OUTCOME_MAX)?.map(JournalFrame::selected);
                (JournalFrame::selected(entry), outcome, None)
            } else {
                if catalog.existing_only() {
                    return Err(denied());
                }
                absent(&outcome_path)?;
                prefix::require_unstarted(self)?;
                let native = native.as_mut().ok_or_else(denied)?;
                require()?;
                let graph_fee = super::super::super::super::pending::reserve_sdk_graph(self)?;
                let mut request = original
                    .sealed
                    .restore_native_pre_welcome(
                        &key,
                        binding.context,
                        invite.binding(),
                        limits,
                        NativeV2JoinKeyEntry::new(native.source, native.pending, native.ends),
                    )
                    .map_err(|_| denied())?;
                request
                    .fund_warm_sdk_graph(graph_fee)
                    .map_err(|_| denied())?;
                let entry = JournalFrame::staged(seal_frame(&key, ATTEMPT_TAG, &expected, rng)?);
                (
                    entry,
                    None,
                    Some(WarmGraph {
                        request: Box::new(request),
                        entered: false,
                        receipt: None,
                    }),
                )
            };
            require()?;
            *slot = Some(Box::new(RejoinWelcomeOwner {
                warm,
                recovered: None,
                entry,
                outcome,
                receipt: None,
                covered: false,
                retirement: UnenteredAttempt::Writing,
                pending_cookie: pending.cookie().clone(),
                _lease: self._session.retain_for_physical_work(),
                fee,
            }));
        }
        let original_welcome = slot.as_mut().ok_or_else(denied)?;
        if catalog.existing_only() && original_welcome.outcome.is_none() {
            return Err(denied());
        }
        if let Some(outcome) = &original_welcome.outcome {
            let _ = outcome.held.replay_file(catalog, OUTCOME, &outcome.frame)?;
        }
        original_welcome.fee.validate(pool, OUTCOME_WORK)?;
        if !pending.matches_cookie(&original_welcome.pending_cookie)
            || open_frame(&key, ATTEMPT_TAG, &original_welcome.entry.frame)? != expected
        {
            return Err(denied());
        }
        require()?;
        original_welcome
            .entry
            .cover_bound(&entry_path, catalog, SDK_ATTEMPT)?;
        inventory.sync_rejoin_catalog_parent(self)?;
        original_welcome.entry.require(&entry_path)?;
        require_files()?;
        if let Err(error) = require_current() {
            if !catalog.existing_only() && original_welcome.can_retire_unentered() {
                original_welcome.retire_unentered(self, inventory, names)?;
                *slot = None;
            }
            return Err(error);
        }
        let mut welcome_entered = false;
        if original_welcome.outcome.is_none() {
            absent(&outcome_path)?;
            prefix::require_unstarted(self)?;
            let Some(warm) = original_welcome.warm.as_mut() else {
                original_welcome.entry.require(&entry_path)?;
                require_current()?;
                return Ok(NativeTextRejoinWelcomeStatus::Held);
            };
            let Some(native) = native.as_mut() else {
                original_welcome.entry.require(&entry_path)?;
                require_current()?;
                return Ok(NativeTextRejoinWelcomeStatus::Held);
            };
            if warm.receipt.is_none() {
                if warm.entered {
                    original_welcome.entry.require(&entry_path)?;
                    require_current()?;
                    return Ok(NativeTextRejoinWelcomeStatus::Held);
                }
                let delivery_data = V2JoinDeliveryData::decode(delivery).map_err(|_| denied())?;
                let ((_, header), _) = delivery_data.proof_data().map_err(|_| denied())?;
                require_files()?;
                original_welcome.entry.require(&entry_path)?;
                if let Err(error) = require_current() {
                    original_welcome.retire_unentered(self, inventory, names)?;
                    *slot = None;
                    return Err(error);
                }
                warm.entered = true;
                let completion = warm
                    .request
                    .finish_pinned_join_delivery(
                        delivery,
                        Some(caller),
                        Some(NativeV2JoinKeyEntry::new(
                            native.source,
                            native.welcome,
                            native.ends,
                        )),
                    )
                    .map(|candidate| candidate.facts_data().join_epoch_data());
                match completion {
                    Ok(epoch) => {
                        welcome_entered = native.ends.holds_admitted_purpose_data(
                            native.source,
                            NativeChatKeyPurpose::JoinerWelcomeSdk,
                        );
                        warm.receipt = Some(NativeTextRejoinOutcomeReceipt {
                            request_digest: original.receipt.request_digest,
                            header,
                            epoch,
                        })
                    }
                    Err(_) => {
                        // Only normal return can prove a pre-entry refusal.
                        // After an unwind the sticky original remains held.
                        warm.entered = warm.request.welcome_entered_data();
                        if !warm.entered && require_current().is_err() {
                            require_files()?;
                            original_welcome.retire_unentered(self, inventory, names)?;
                            *slot = None;
                        }
                        return Err(denied());
                    }
                }
            }
            let receipt = warm.receipt.ok_or_else(denied)?;
            if welcome_entered {
                require_files()?;
            } else {
                require()?;
            }
            original_welcome.entry.require(&entry_path)?;
            absent(&outcome_path)?;
            let snapshot = warm
                .request
                .seal_joined_outcome(&key, binding.context, rng)
                .map_err(|_| denied())?;
            original_welcome.outcome = Some(seal_outcome(
                &key,
                &original_welcome.entry.frame,
                receipt,
                snapshot,
                rng,
            )?);
            original_welcome.receipt = Some(receipt);
        }
        let outcome = original_welcome.outcome.as_mut().ok_or_else(denied)?;
        let (snapshot, receipt) = open_outcome(
            &key,
            &original_welcome.entry.frame,
            &outcome.frame,
            &original,
        )?;
        if let Some(expected) = original_welcome.receipt {
            if expected != receipt {
                return Err(denied());
            }
        } else {
            let graph_fee = super::super::super::super::pending::reserve_sdk_graph(self)?;
            let graph = RecoveredV2JoinedOutcome::open(
                &snapshot,
                &key,
                &original.recovered,
                delivery,
                graph_fee,
            )
            .map_err(|_| denied())?;
            if (graph.governing_head_data(), graph.epoch_data()) != (receipt.header, receipt.epoch)
            {
                return Err(denied());
            }
            original_welcome.receipt = Some(receipt);
            original_welcome.recovered = Some(Box::new(graph));
        }
        let require_cover = if welcome_entered {
            &require_files as &dyn Fn() -> Result<(), AppError>
        } else {
            &require
        };
        // Only an actual SDK entry can finish this exact bounded outcome
        // after revocation. A stale caller cannot start prefix or publication.
        require_cover()?;
        original_welcome.entry.require(&entry_path)?;
        outcome.cover_bound(&outcome_path, catalog, OUTCOME)?;
        inventory.sync_rejoin_catalog_parent(self)?;
        require_cover()?;
        original_welcome.entry.require(&entry_path)?;
        outcome.require(&outcome_path)?;
        original_welcome.covered = true;
        require_current()?;
        Ok(NativeTextRejoinWelcomeStatus::Covered(receipt))
    }
}
