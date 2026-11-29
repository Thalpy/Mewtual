//! Explicit fresh registered A1 enrollment over the exact empty RangesV2
//! archive. Its distinct claim retains complete lower custody across restart.
use super::{
    initial::InitialManifest,
    manifest::ManifestKey,
    write::{cover_file, cover_observed_file},
    *,
};
use crate::store::{
    critical_namespaces::{
        native_registry::VerifiedRecipientReviewParent,
        review_receive_namespace::bootstrap::ranges::{
            PreparedRangesReceiverDeclaration as PreparedReceiverDeclaration,
            RangeRecipientParent as RecipientParent,
            RangesReceiverDeclarationData as ReceiverDeclarationData,
            RangesReceiverDeclarationSeed as ReceiverDeclarationSeed, MAX_SEED_BYTES,
        },
    },
    persistence::v2_member_outbox::fs::{
        create_namespace, observe, observe_directory, remove_listed, Presence, Removal, WriteMode,
    },
};
use catcoms_rt::CryptoRngCore;

const SCRATCH_NAME: &str = "chat-critical-namespaces.review-receiver.claim";
const _: () = assert!(MAX_SEED_BYTES <= governance::codec::MAX_SEED_FRAME);

struct Completion {
    current: OpenedArchiveObject,
    receiver: SelectedReviewReceiver,
    initial: InitialManifest,
    initial_bytes: Zeroizing<Vec<u8>>,
}

pub(in crate::store::persistence::governance_layout::joined) struct RecoverySelection {
    parent: Parent,
    completion: Completion,
}
impl RecoverySelection {
    pub(in crate::store::persistence::governance_layout::joined) fn require(
        &mut self,
        store: &ServerStore,
        selected: &ColdJoinedSelection,
    ) -> Result<(), AppError> {
        self.parent.require_leaves(store)?;
        let completion = &mut self.completion;
        if session_id(&selected.current).map_err(io)?
            != session_id(&completion.current.0).map_err(io)?
            || selected.bytes != completion.current.1
            || !selected
                .shared_history
                .as_ref()
                .ok_or_else(denied)?
                .matches_original(&self.parent.history)?
        {
            return Err(denied());
        }
        let receiver = selected.review_receive.as_ref().ok_or_else(denied)?;
        if session_id(&receiver.marker.0).map_err(io)?
            != session_id(&completion.receiver.marker.0).map_err(io)?
            || !receiver
                .directory
                .same_original(&completion.receiver.directory)
        {
            return Err(denied());
        }
        completion.receiver.require(store)?;
        completion
            .initial
            .require(&completion.receiver.directory, &completion.initial_bytes)?;
        require_object(
            &self
                .parent
                .root
                .child(critical_namespaces::Slot::Current.name()),
            &completion.current,
        )
    }
}

struct Parent {
    current: OpenedArchiveObject,
    stage: Option<OpenedArchiveObject>,
    pins: OpenedArchiveObject,
    a1: pending::SettledReviewA1,
    range: ([u8; 32], [u8; 32], [u8; 32]),
    governance: OpenedArchiveObject,
    member_marker: OpenedArchiveObject,
    member_directory: HeldDirectory,
    history: shared_history::SelectedSharedHistory,
    native: VerifiedRecipientReviewParent,
    directory: GovernanceDirectoryCapture,
    root: HeldDirectory,
    _fee: CatalogReadReservation,
}

impl Parent {
    fn capture(
        store: &ServerStore,
        inventory: GovernanceInventory,
        key: &[u8; 32],
        fee: CatalogReadReservation,
    ) -> Result<Self, AppError> {
        review_hold::require_no_scratch(store)?;
        review_hold::require_absent(store)?;
        review_decision::require_absent(store)?;
        let current = inventory.current.ok_or_else(denied)?;
        let governance = inventory.marker.ok_or_else(denied)?;
        require_no_other_debt(store)?;
        let plain = Zeroizing::new(unseal(key, &unframe(&current.1)?)?);
        let parsed = store.parse_joined_catalog_descriptors(&plain)?;
        let a1 = pending::SettledReviewA1::capture(store, key, parsed.layout)?;
        let native = VerifiedRecipientReviewParent::capture_ranges(store, a1.data())?;
        if native.current() != (current.1.as_slice(), session_id(&current.0).map_err(io)?) {
            return Err(denied());
        }
        if parsed.layout != native.layout || parsed.rejoin_declared {
            return Err(denied());
        }
        governance::codec::require_marker(key, parsed.governance, &governance.1)?;
        use critical_namespaces::member_outbox_layout as member;
        let member_marker = read(
            &fixed(store, true, member::MEMBER_OUTBOX_MARKER)?,
            member::codec::MAX_MARKER_FRAME,
        )?
        .ok_or_else(denied)?;
        store.require_ranges_review_member_marker(&current.1, &member_marker.1)?;
        let member_directory =
            HeldDirectory::open(fixed(store, true, member::MEMBER_OUTBOX_PARENT)?)?;
        let history = shared_history::SelectedSharedHistory::capture_indexed_format(
            store,
            parsed.shared_history.ok_or_else(denied)?,
            parsed.indexed_history.ok_or_else(denied)?,
            native.layout,
            key,
            critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat::RangesV2,
        )?;
        let range = history.empty_ranges_parent(store)?;
        let pins = read(&fixed(store, false, INDEX_NAME)?, MAX_INDEX_FRAME)?.ok_or_else(denied)?;
        JoinedPinIndex::open(key, native.layout, &pins.1)?
            .require_original_context(&native.group, native.context)?;
        let root = HeldDirectory::open(store.dir.clone())?;
        let parent = Self {
            current,
            stage: inventory.stage,
            pins,
            a1,
            range,
            governance,
            member_marker,
            member_directory,
            history,
            native,
            directory: inventory.directory,
            root,
            _fee: fee,
        };
        parent.require_current(store)?;
        Ok(parent)
    }

    fn data(&self) -> Result<RecipientParent, AppError> {
        Ok(RecipientParent {
            layout: self.native.layout,
            joined: *blake3::hash(&self.pins.1).as_bytes(),
            native: self.native.digest(),
            history: self.history.marker_digest(),
            indexed: self.range.0,
            indexed_marker: self.range.1,
            head: self.range.2,
            registration: self.a1.digest()?,
        })
    }

    fn require_leaves(&self, store: &ServerStore) -> Result<(), AppError> {
        require_no_other_debt(store)?;
        self.a1.require(store)?;
        self.member_directory.require()?;
        require_object(
            &fixed(
                store,
                true,
                critical_namespaces::member_outbox_layout::MEMBER_OUTBOX_MARKER,
            )?,
            &self.member_marker,
        )?;
        if self.history.empty_ranges_parent(store)? != self.range {
            return Err(denied());
        }
        self.root.require()?;
        store.require_governance_directory_matches_root_if_mounted(&self.directory)?;
        self.native.require_preserved(store)?;
        self.history.require(store)?;
        require_object(&fixed(store, false, INDEX_NAME)?, &self.pins)?;
        require_object(
            &fixed(store, true, governance::GOVERNANCE_MARKER)?,
            &self.governance,
        )?;
        self.root.require()
    }

    fn require_stage(&self, candidate: &[u8]) -> Result<(), AppError> {
        let path = self.root.child(critical_namespaces::Slot::Stage.name());
        if let Some(original) = &self.stage {
            if !candidate.starts_with(&original.1) {
                return Err(denied());
            }
            require_object(&path, original)
        } else {
            absent(&path)
        }
    }

    fn require_current(&self, store: &ServerStore) -> Result<(), AppError> {
        self.require_leaves(store)?;
        require_object(
            &self.root.child(critical_namespaces::Slot::Current.name()),
            &self.current,
        )
    }
}

fn require_object(path: &Path, (file, bytes): &OpenedArchiveObject) -> Result<(), AppError> {
    exact_held(path, file, session_id(file).map_err(io)?, bytes)
}

fn prepare_inventory(
    store: &ServerStore,
) -> Result<(CatalogReadReservation, GovernanceInventory), AppError> {
    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
    policy.require_persistent_capacity()?;
    let fee = policy
        .current
        .archive
        .pending
        .pool
        .try_reserve(governance::codec::DECLARATION_FEE + 3 * MAX_INDEX_FRAME + 32 * 1024)?;
    let inventory = store.read_governance_inventory(&fee)?;
    Ok((fee, inventory))
}

impl ServerStore {
    /// Called only by the unpublished recovered joined native owner. An
    /// existing ID9/A2 catalog is immutable under this initial declaration.
    pub(in crate::store) fn select_ranges_review_receiver_before_native_startup(
        &self,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<bool, AppError> {
        Ok(self
            .cover_initial_ranges_review_receiver(None, |_| Ok(()), rng)?
            .is_some())
    }

    pub(in crate::store::persistence::governance_layout::joined) fn cover_warm_ranges_review_receiver(
        &self,
        original: &OpenedArchiveObject,
        before_write: impl FnOnce(usize) -> Result<(), AppError>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<(OpenedArchiveObject, SelectedReviewReceiver)>, AppError> {
        Ok(self
            .cover_initial_ranges_review_receiver(Some(original), before_write, rng)?
            .map(|completed| (completed.current, completed.receiver)))
    }

    fn cover_initial_ranges_review_receiver(
        &self,
        warm: Option<&OpenedArchiveObject>,
        before_write: impl FnOnce(usize) -> Result<(), AppError>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<Completion>, AppError> {
        require_no_other_debt(self)?;
        let (fee, inventory) = prepare_inventory(self)?;
        if inventory.seed.is_some() || inventory.stage.is_some() {
            return Err(denied());
        }
        let (file, current) = inventory.current.as_ref().ok_or_else(denied)?;
        if let Some((original_file, original)) = warm {
            if original != current
                || session_id(original_file).map_err(io)? != session_id(file).map_err(io)?
            {
                return Err(denied());
            }
        }
        let key = Zeroizing::new(self.keys.db_key()?);
        let plain = Zeroizing::new(unseal(&key, &unframe(current)?)?);
        let parsed = self.parse_joined_catalog_descriptors(&plain)?;
        if parsed.review_receive.is_some() {
            // A damaged private journal must never make ordinary chat
            // unavailable. The review operation will retry the same owner
            // and return the original storage refusal.
            if warm.is_none() {
                if let Ok(mount) = self.review_receive_mount.try_lock() {
                    if let Some(selected) = mount.as_ref() {
                        let _ = selected.recover_admitted(self);
                    }
                }
            }
            return Ok(None);
        }
        // An unpublished ID9 Stage still binds this exact Current. Leave
        // the optional receiver absent so native startup can return the
        // retired owner that can resume the original rejoin.
        if parsed.rejoin_declared
            || parsed.shared_history.is_none()
            || self.has_rejoin_evidence()?
        {
            return Ok(None);
        }
        require_absent(self)?;
        let parent = Parent::capture(self, inventory, &key, fee)?;
        let prepared = PreparedReceiverDeclaration::prepare(
            &key,
            &parent.data()?,
            &parent.current.1,
            |marker, rng| ManifestKey::new(&key, marker).seal_initial(rng),
            rng,
        )?;
        let seed = ReceiverDeclarationSeed::open(&key, &prepared.seed)?;
        let data = seed.validate(&key, &parent.data()?)?;
        InitialManifest::validate(&ManifestKey::new(&key, &data.marker), data.initial)?;
        let mount_fee = SelectedReviewReceiver::reserve_mount(self)?;
        parent.require_current(self)?;
        before_write(data.candidate.len())?;
        #[cfg(test)]
        super::fault::cut(ReceiverFault::CatalogPreflight)?;
        parent.require_current(self)?;
        require_unstarted(&parent.root)?;
        // A late, unowned scratch must remain untouched even if empty.
        let mut scratch = cover_observed_file(&parent.root, SCRATCH_NAME, &prepared.seed, None)?;
        parent.root.sync()?;
        scratch.require(&parent.root, SCRATCH_NAME, &prepared.seed)?;
        let original =
            read(&parent.root.child(SCRATCH_NAME), MAX_SEED_BYTES)?.ok_or_else(denied)?;
        if original.1 != prepared.seed || session_id(&original.0).map_err(io)? != scratch.identity()
        {
            return Err(denied());
        }
        drop(scratch);
        finish(self, &parent, (&key, data), original, true, mount_fee).map(Some)
    }
}

pub(in crate::store::persistence::governance_layout::joined) fn recover(
    store: &ServerStore,
) -> Result<Option<RecoverySelection>, AppError> {
    require_no_other_debt(store)?;
    let scratch_path = fixed(store, false, SCRATCH_NAME)?;
    let claim_path = fixed(store, false, governance::GOVERNANCE_SEED)?;
    let scratch_exists = observe(&scratch_path)? == Presence::Present;
    if !scratch_exists && observe(&claim_path)? == Presence::Absent {
        return Ok(None);
    }
    let (fee, mut inventory) = prepare_inventory(store)?;
    let (original, scratch) = match (inventory.seed.take(), scratch_exists) {
        (Some(claim), false) if ReceiverDeclarationSeed::recognizes(&claim.1) => (claim, false),
        (None, true) => (
            read(&scratch_path, MAX_SEED_BYTES)?.ok_or_else(denied)?,
            true,
        ),
        (_, true) => return Err(denied()),
        (_, false) => return Err(denied()),
    };
    let key = Zeroizing::new(store.keys.db_key()?);
    // An incomplete shared-name scratch cannot be attributed to this mode.
    // Keep even a recognized prefix; no older/torn claim grants repair authority.
    if scratch && ReceiverDeclarationSeed::incomplete_scratch(&original.1) {
        return Err(denied());
    }
    let seed = ReceiverDeclarationSeed::open(&key, &original.1)?;
    let parent = Parent::capture(store, inventory, &key, fee)?;
    let data = seed.validate(&key, &parent.data()?)?;
    InitialManifest::validate(&ManifestKey::new(&key, &data.marker), data.initial)?;
    let fee = SelectedReviewReceiver::reserve_mount(store)?;
    let completion = finish(store, &parent, (&key, data), original, scratch, fee)?;
    Ok(Some(RecoverySelection { parent, completion }))
}

fn require_unstarted(root: &HeldDirectory) -> Result<(), AppError> {
    for name in [
        governance::GOVERNANCE_SEED,
        critical_namespaces::Slot::Stage.name(),
        MARKER_NAME,
        DIRECTORY_NAME,
    ] {
        absent(&root.child(name))?;
    }
    root.require()
}

fn finish(
    store: &ServerStore,
    parent: &Parent,
    (key, data): (&[u8; 32], ReceiverDeclarationData<'_>),
    claim: OpenedArchiveObject,
    scratch: bool,
    mount_fee: CatalogReadReservation,
) -> Result<Completion, AppError> {
    let root = &parent.root;
    let claim_path = root.child(governance::GOVERNANCE_SEED);
    let scratch_path = root.child(SCRATCH_NAME);
    let current_name = critical_namespaces::Slot::Current.name();
    let stage_name = critical_namespaces::Slot::Stage.name();
    let stage_path = root.child(stage_name);
    let selected = parent.current.1.as_slice() == data.candidate;
    if !selected && parent.current.1.as_slice() != data.original {
        return Err(denied());
    }
    let has_stage = parent.stage.is_some();
    parent.require_stage(data.candidate)?;
    if selected && (has_stage || scratch) {
        return Err(denied());
    }
    InitialManifest::validate(&ManifestKey::new(key, &data.marker), data.initial)?;
    if scratch {
        require_unstarted(root)?;
        parent.require_current(store)?;
        require_object(&scratch_path, &claim)?;
        install_catalog_stage(&scratch_path, &claim_path).map_err(io)?;
    }
    // A visible rename may precede the old process's barrier. Re-cover the
    // actual exact canonical claim before any output, also on cold restart.
    let keep_claim = || {
        require_object(&claim_path, &claim)?;
        absent(&scratch_path)
    };
    let require_output_cut = || {
        parent.require_current(store)?;
        parent.require_stage(data.candidate)?;
        keep_claim()
    };
    require_output_cut()?;
    sync_selected_catalog(&claim.0).map_err(io)?;
    root.sync()?;
    keep_claim()?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::CatalogClaim)?;

    require_output_cut()?;
    let can_create_outputs = !selected && !has_stage;
    let mut marker = cover_file(root, MARKER_NAME, &data.marker, can_create_outputs)?;
    let path = root.child(DIRECTORY_NAME);
    if observe_directory(&path)? == Presence::Absent {
        if !can_create_outputs {
            return Err(denied());
        }
        require_output_cut()?;
        create_namespace(&path)?;
        root.sync()?;
    }
    let directory = HeldDirectory::open(path)?;
    require_output_cut()?;
    let mode =
        if can_create_outputs && observe(&directory.child(MANIFEST_NAME))? == Presence::Absent {
            WriteMode::Create
        } else {
            WriteMode::Existing
        };
    let mut initial = InitialManifest::open(
        &directory,
        &ManifestKey::new(key, &data.marker),
        data.initial,
        mode,
    )?;
    if can_create_outputs {
        initial.cover(&directory, data.initial)?;
    } else {
        initial.require(&directory, data.initial)?;
    }
    root.sync()?;

    require_output_cut()?;
    let mut installed = if selected {
        let current = cover_file(root, current_name, data.candidate, false)?;
        if current.identity() != session_id(&parent.current.0).map_err(io)? {
            return Err(denied());
        }
        current
    } else {
        let mut stage =
            cover_observed_file(root, stage_name, data.candidate, parent.stage.as_ref())?;
        root.sync()?;
        #[cfg(test)]
        super::fault::cut(ReceiverFault::CatalogStage)?;
        // Slow original/debt proof FIRST. All exact output bytes and the
        // original Current/claim/Stage are last at the permitted rename edge.
        parent.require_current(store)?;
        marker.require(root, MARKER_NAME, &data.marker)?;
        initial.require(&directory, data.initial)?;
        require_object(&root.child(current_name), &parent.current)?;
        keep_claim()?;
        stage.require(root, stage_name, data.candidate)?;
        install_catalog_stage(&stage_path, &root.child(current_name)).map_err(io)?;
        stage
    };
    root.sync()?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::CatalogSelected)?;
    parent.require_leaves(store)?;
    marker.require(root, MARKER_NAME, &data.marker)?;
    initial.require(&directory, data.initial)?;
    installed.require(root, current_name, data.candidate)?;
    absent(&stage_path)?;
    keep_claim()?;
    if !matches!(remove_listed(&claim_path)?, Removal::Removed) {
        return Err(denied());
    }
    drop(claim);
    root.sync()?;
    absent(&claim_path)?;
    absent(&scratch_path)?;
    let current = read(&root.child(current_name), data.candidate.len())?.ok_or_else(denied)?;
    if current.1.as_slice() != data.candidate
        || session_id(&current.0).map_err(io)? != installed.identity()
    {
        return Err(denied());
    }
    let plaintext = Zeroizing::new(unseal(key, &unframe(&current.1)?)?);
    let parsed = store.parse_joined_catalog_descriptors(&plaintext)?;
    let receiver = SelectedReviewReceiver::capture_prepaid(
        store,
        parsed.review_receive.ok_or_else(denied)?,
        key,
        mount_fee,
    )?;
    if session_id(&receiver.marker.0).map_err(io)? != marker.identity()
        || !receiver.directory.same_original(&directory)
    {
        return Err(denied());
    }
    parent.require_leaves(store)?;
    marker.require(root, MARKER_NAME, &data.marker)?;
    initial.require(&receiver.directory, data.initial)?;
    installed.require(root, current_name, data.candidate)?;
    Ok(Completion {
        current,
        receiver,
        initial,
        initial_bytes: Zeroizing::new(data.initial.to_vec()),
    })
}

pub(in crate::store::persistence::governance_layout::joined) fn require_no_other_debt(
    store: &ServerStore,
) -> Result<(), AppError> {
    require_no_competing_declarations(store)?;
    if store.has_rejoin_evidence()? {
        return Err(denied());
    }
    Ok(())
}

pub(in crate::store::persistence::governance_layout::joined) fn require_no_competing_declarations(
    store: &ServerStore,
) -> Result<(), AppError> {
    review_hold::require_absent(store)?;
    review_hold::require_no_scratch(store)?;
    review_decision::require_absent(store)?;
    super::require_no_linked_claim_scratch(store)?;
    for name in [
        shared_history::CLAIM_STAGE_NAME,
        indexed_history_declaration::CLAIM_STAGE_NAME,
    ] {
        absent(&fixed(store, false, name)?)?;
    }
    Ok(())
}
