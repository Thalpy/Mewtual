//! Exact physical outputs of the linked A2 receiver declaration.
//! The separately verified parent owns its original fixed files and both
//! governing transcripts. Ordinary catalog repair never calls this writer.
use super::{
    initial::InitialManifest,
    manifest::ManifestKey,
    write::{cover_file, CoveredFile},
    *,
};
use crate::store::critical_namespaces::{
    review_receive_namespace::bootstrap::linked::{
        ChainCut, LinkedReviewClaim, LinkedReviewSeed, ParentFootprint, MAX_LINKED_CATALOG_FRAME,
    },
    Slot,
};
use crate::store::persistence::v2_member_outbox::fs::{
    create_namespace, finish_exact_write, observe, observe_directory, open_exact_write,
    remove_listed, Presence, Removal, WriteMode,
};

pub(super) const SCRATCH_NAME: &str = "chat-critical-namespaces.review-receiver.linked-claim";

#[cfg(feature = "native-chat-test-hooks")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum NativeCut {
    Claim,
    Stage,
    Selected,
}

#[cfg(feature = "native-chat-test-hooks")]
thread_local! {
    static NATIVE_CUT_FOR_TEST: std::cell::Cell<Option<NativeCut>> =
        const { std::cell::Cell::new(None) };
}

/// Interrupt one synchronous native fixture on its own thread, after the
/// real Stage and root barriers and before selecting Current.
#[cfg(feature = "native-chat-test-hooks")]
pub(in crate::store) fn with_linked_review_stage_fault_for_test<T>(
    run: impl FnOnce() -> T,
) -> (T, bool) {
    with_native_cut(NativeCut::Stage, run)
}

/// Stop at the covered older-reader fence, before creating any receiver output.
#[cfg(feature = "native-chat-test-hooks")]
pub(in crate::store) fn with_linked_review_claim_fault_for_test<T>(
    run: impl FnOnce() -> T,
) -> (T, bool) {
    with_native_cut(NativeCut::Claim, run)
}

/// Stop after the selected Current and its directory are durable, while the
/// original claim still fences older readers.
#[cfg(feature = "native-chat-test-hooks")]
pub(in crate::store) fn with_linked_review_selected_fault_for_test<T>(
    run: impl FnOnce() -> T,
) -> (T, bool) {
    with_native_cut(NativeCut::Selected, run)
}

#[cfg(feature = "native-chat-test-hooks")]
fn with_native_cut<T>(cut: NativeCut, run: impl FnOnce() -> T) -> (T, bool) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            NATIVE_CUT_FOR_TEST.set(None);
        }
    }
    assert!(NATIVE_CUT_FOR_TEST.get().is_none());
    NATIVE_CUT_FOR_TEST.set(Some(cut));
    let _reset = Reset;
    let result = run();
    (result, NATIVE_CUT_FOR_TEST.get().is_none())
}

#[cfg(feature = "native-chat-test-hooks")]
fn interrupt_native_fixture(cut: NativeCut) -> Result<(), AppError> {
    if NATIVE_CUT_FOR_TEST.get() == Some(cut) {
        NATIVE_CUT_FOR_TEST.set(None);
        return Err(AppError::Io("injected linked review native cut".into()));
    }
    Ok(())
}

use super::super::pending::welcome::member_add::{HeldLinkedRole, LinkedMembershipInventory};
use crate::store::persistence::native_registry::lifecycle::review_declaration::ReviewDeclarationInventory;

/// The transaction keeps its original Current separately from the file
/// owners that must survive the one permitted name replacement.
struct Parent {
    root: HeldDirectory,
    history: HeldDirectory,
    outbox: HeldDirectory,
    current: OpenedArchiveObject,
    stage: Option<OpenedArchiveObject>,
    native: ReviewDeclarationInventory,
    original: Vec<HeldLinkedRole>,
    membership: [LinkedMembershipInventory; 2],
    footprint: ParentFootprint,
    _fee: CatalogReadReservation,
}

struct SelectedOutputs {
    current: (File, SessionId),
    predecessor: CoveredFile,
    marker: CoveredFile,
    directory: HeldDirectory,
    manifest: InitialManifest,
    bytes: Zeroizing<Vec<u8>>,
    previous: Zeroizing<Vec<u8>>,
    initial: Zeroizing<Vec<u8>>,
    marker_bytes: [u8; 32],
}

/// Hold the files written by cold recovery until the strict linked reader
/// has captured the same physical objects. Equal-byte aliases are refused.
pub(in crate::store::persistence::governance_layout::joined) struct RecoverySelection {
    root: HeldDirectory,
    selected: SelectedOutputs,
    _fee: CatalogReadReservation,
}

impl RecoverySelection {
    pub(in crate::store::persistence::governance_layout::joined) fn require(
        &mut self,
        joined: &ColdJoinedSelection,
    ) -> Result<(), AppError> {
        let Self { root, selected, .. } = self;
        if session_id(&joined.current).map_err(io)? != selected.current.1
            || joined.bytes != selected.bytes
        {
            return Err(denied());
        }
        joined
            .linked_catalog
            .as_ref()
            .ok_or_else(denied)?
            .require_predecessor_identity(selected.predecessor.identity())?;
        let receiver = joined.review_receive.as_ref().ok_or_else(denied)?;
        if session_id(&receiver.marker.0).map_err(io)? != selected.marker.identity()
            || !receiver.directory.same_original(&selected.directory)
        {
            return Err(denied());
        }
        selected
            .predecessor
            .require(root, rejoin::REVIEW_PREDECESSOR, &selected.previous)?;
        selected
            .marker
            .require(root, MARKER_NAME, &selected.marker_bytes)?;
        selected
            .manifest
            .require(&selected.directory, &selected.initial)?;
        exact_held(
            &root.child(Slot::Current.name()),
            &selected.current.0,
            selected.current.1,
            &selected.bytes,
        )?;
        root.require()
    }
}

impl Parent {
    fn capture(store: &ServerStore, cuts: [ChainCut; 2]) -> Result<Self, AppError> {
        use crate::store::critical_namespaces::member_outbox_layout as outbox;
        use crate::store::critical_namespaces::shared_history_namespace::declaration::MARKER_BYTES;

        require_prior_debt_absent(store)?;
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let pool = &policy.current.archive.pending.pool;
        let fee = pool.try_reserve(3 * MAX_LINKED_CATALOG_FRAME + 128 * 1024)?;
        let native = ReviewDeclarationInventory::capture_linked_read(
            store,
            policy.native_pool.as_ref().ok_or_else(denied)?,
        )?;
        let layout = native.linked_layout(store)?;
        let root = HeldDirectory::open(store.dir.clone())?;
        let current = read(&root.child(Slot::Current.name()), MAX_LINKED_CATALOG_FRAME)?
            .ok_or_else(denied)?;
        if native.catalog() != (current.1.as_slice(), session_id(&current.0).map_err(io)?) {
            return Err(denied());
        }
        let stage = read(&root.child(Slot::Stage.name()), MAX_LINKED_CATALOG_FRAME)?;
        let history = HeldDirectory::open(fixed(store, false, shared_history::DIRECTORY_NAME)?)?;
        let outbox_parent = HeldDirectory::open(fixed(store, true, outbox::MEMBER_OUTBOX_PARENT)?)?;
        let fixed_names = [
            (
                true,
                governance::GOVERNANCE_MARKER,
                governance::codec::MAX_MARKER_FRAME,
            ),
            (
                true,
                outbox::MEMBER_OUTBOX_MARKER,
                outbox::codec::MAX_MARKER_FRAME,
            ),
            (false, shared_history::MARKER_NAME, MARKER_BYTES),
        ];
        let names = fixed_names.into_iter().chain(
            pending::LINKED_A1_ROLES
                .into_iter()
                .chain(rejoin::LINKED_A2_ROLES)
                .map(|(name, limit)| (false, name, limit)),
        );
        let maximum = names
            .clone()
            .map(|(_, _, limit)| limit)
            .max()
            .ok_or_else(denied)?;
        let _scratch = pool.try_reserve(4 * maximum + 16 * 1024)?;
        let mut original = Vec::with_capacity(14);
        let mut digest =
            blake3::Hasher::new_derive_key("catcoms/chat-v2/linked-review-fixed-parent/v1");
        let mut add = |length: usize, value: [u8; 32]| {
            digest.update(&(length as u64).to_le_bytes());
            digest.update(&value);
        };
        for leaf in native.linked_root_frames() {
            add(leaf.len(), *blake3::hash(leaf).as_bytes());
        }
        for (under_root, name, maximum) in names {
            let object = HeldLinkedRole::capture(fixed(store, under_root, name)?, maximum)?
                .ok_or_else(denied)?;
            let (length, value) = object.fingerprint();
            add(length, value);
            original.push(object);
        }
        let [a1, a2] = cuts;
        let membership = [
            LinkedMembershipInventory::capture(store, a1)?,
            LinkedMembershipInventory::capture(store, a2)?,
        ];
        let footprint = ParentFootprint {
            layout,
            fixed_roles: *digest.finalize().as_bytes(),
            a1,
            a2,
        };
        let parent = Self {
            root,
            history,
            outbox: outbox_parent,
            current,
            stage,
            native,
            original,
            membership,
            footprint,
            _fee: fee,
        };
        parent.require_preserved(store)?;
        Ok(parent)
    }

    fn require_preserved(&self, store: &ServerStore) -> Result<(), AppError> {
        self.root.require()?;
        self.history.require()?;
        self.outbox.require()?;
        require_prior_debt_absent(store)?;
        self.native.require_linked_preserved(store)?;
        for role in &self.original {
            role.require()?;
        }
        for chain in &self.membership {
            chain.require()?;
        }
        self.root.require()
    }

    fn output<'a>(
        &'a self,
        effect: &'a dyn Fn() -> Result<(), AppError>,
    ) -> LinkedOutputParent<'a> {
        LinkedOutputParent {
            root: &self.root,
            current: &self.current,
            stage: self.stage.as_ref(),
            require_preserved: effect,
        }
    }
}

fn require_prior_debt_absent(store: &ServerStore) -> Result<(), AppError> {
    store.require_no_linked_review_declaration_debt()?;
    pending::require_no_linked_a1_pin_stage(store)?;
    review_hold::require_absent(store)?;
    review_decision::require_absent(store)?;
    absent(&fixed(
        store,
        false,
        crate::store::owner_evidence::operations::IntentSlot::Stage.name(),
    )?)
}

/// Only an explicit linked opener calls this, before any generic catalog or
/// native repair. No ordinary graph recovery runs while these names exist.
pub(in crate::store::persistence::governance_layout::joined) fn recover(
    store: &ServerStore,
) -> Result<Option<RecoverySelection>, AppError> {
    let scratch = fixed(store, false, SCRATCH_NAME)?;
    let shared = fixed(store, false, governance::GOVERNANCE_SEED)?;
    let bound = governance::codec::LINKED_REVIEW_CLAIM_FRAME;
    if observe(&scratch)? == Presence::Absent && observe(&shared)? == Presence::Absent {
        return Ok(None);
    }
    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
    let claim_fee = policy
        .current
        .archive
        .pending
        .pool
        .try_reserve(12 * bound + 64 * 1024)?;
    let (claim, location) = match (read(&scratch, bound)?, read(&shared, bound)?) {
        (Some(claim), None) => (claim, ClaimLocation::PrivateScratch),
        (None, Some(claim)) => (claim, ClaimLocation::Shared),
        _ => return Err(denied()),
    };
    let key = Zeroizing::new(store.keys.db_key()?);
    let domain = store.chat_vault_domain()?;
    let opened = LinkedReviewSeed::open(&key, &claim.1)?;
    let data = opened.data(&key, &domain)?;
    let parent = Parent::capture(store, [data.footprint.a1, data.footprint.a2])?;
    let replay = || parent.require_preserved(store);
    let selected = finish_output(
        parent.output(&replay),
        (&key, &domain, &parent.footprint),
        claim,
        location,
    )?;
    Ok(Some(RecoverySelection {
        root: parent.root,
        selected,
        _fee: claim_fee,
    }))
}

/// Called by the same unpublished owner that replayed terminal A1 and the
/// continuing A2. The caller reproves its actual original held Current and
/// membership roles once more before admitting the first scratch write.
pub(in crate::store::persistence::governance_layout::joined) fn select(
    store: &ServerStore,
    original: (&[u8], SessionId),
    cuts: [ChainCut; 2],
    require_original: impl FnOnce() -> Result<(), AppError>,
    rng: &mut impl catcoms_rt::CryptoRngCore,
) -> Result<(), AppError> {
    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
    let _claim_fee = policy
        .current
        .archive
        .pending
        .pool
        .try_reserve(12 * governance::codec::LINKED_REVIEW_CLAIM_FRAME + 64 * 1024)?;
    let parent = Parent::capture(store, cuts)?;
    if (
        parent.current.1.as_slice(),
        session_id(&parent.current.0).map_err(io)?,
    ) != original
    {
        return Err(denied());
    }
    let key = Zeroizing::new(store.keys.db_key()?);
    let domain = store.chat_vault_domain()?;
    let seed = LinkedReviewSeed::prepare(
        &key,
        parent.footprint,
        original.0,
        |marker, rng| ManifestKey::new(&key, marker).seal_initial(rng),
        rng,
    )?;
    let require = || parent.require_preserved(store);
    let output = parent.output(&require);
    let authority = (&*key, &domain, &parent.footprint);
    let claim = prepare_output(&output, authority, &seed, require_original)?;
    finish_output(output, authority, claim, ClaimLocation::PrivateScratch).map(drop)
}

/// The caller captures the entire settled parent before opening these output
/// roles. This callback reproves those SAME held leaves, excluding Current
/// and Catalog Stage, which this transaction proves using the observed files.
pub(super) struct LinkedOutputParent<'a> {
    pub(super) root: &'a HeldDirectory,
    pub(super) current: &'a OpenedArchiveObject,
    pub(super) stage: Option<&'a OpenedArchiveObject>,
    pub(super) require_preserved: &'a dyn Fn() -> Result<(), AppError>,
}

pub(super) enum ClaimLocation {
    PrivateScratch,
    Shared,
}

/// Create exactly one unselected scratch. Older readers can still use the
/// original catalog at this point. No dependent namespace output exists yet.
pub(super) fn prepare_output(
    parent: &LinkedOutputParent<'_>,
    (key, domain, expected): (&[u8; 32], &[u8; 32], &ParentFootprint),
    exact: &[u8],
    admit: impl FnOnce() -> Result<(), AppError>,
) -> Result<OpenedArchiveObject, AppError> {
    let root = parent.root;
    let opened = LinkedReviewSeed::open(key, exact)?;
    let data = opened.data(key, domain)?;
    InitialManifest::validate(&ManifestKey::new(key, &data.marker), data.initial)?;
    if parent.stage.is_some()
        || &data.footprint != expected
        || data.original != parent.current.1.as_slice()
    {
        return Err(denied());
    }
    let current_id = session_id(&parent.current.0).map_err(io)?;
    require_original(parent, current_id)?;
    require_before_claim(root)?;
    admit()?;
    let path = root.child(SCRATCH_NAME);
    let mut scratch = open_exact_write(&path, WriteMode::Create)?;
    finish_exact_write(&path, &mut scratch, exact)?;
    root.sync()?;
    exact_held(&path, &scratch.0, scratch.1, exact)?;
    require_original(parent, current_id)?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::LinkedScratch)?;
    Ok((scratch.0, Zeroizing::new(exact.to_vec())))
}

/// Complete or recover the one authenticated declaration. Neither a matched
/// prefix nor a parseable header can act as its shared claim.
fn finish_output(
    parent: LinkedOutputParent<'_>,
    (key, domain, expected): (&[u8; 32], &[u8; 32], &ParentFootprint),
    claim: OpenedArchiveObject,
    where_held: ClaimLocation,
) -> Result<SelectedOutputs, AppError> {
    let root = parent.root;
    let opened = LinkedReviewSeed::open(key, &claim.1)?;
    let data = opened.data(key, domain)?;
    if &data.footprint != expected {
        return Err(denied());
    }
    let initial_key = ManifestKey::new(key, &data.marker);
    InitialManifest::validate(&initial_key, data.initial)?;
    let selected = parent.current.1.as_slice() == data.candidate;
    let private = matches!(where_held, ClaimLocation::PrivateScratch);
    if (selected && (private || parent.stage.is_some()))
        || (!selected && parent.current.1.as_slice() != data.original)
    {
        return Err(denied());
    }
    let current_id = session_id(&parent.current.0).map_err(io)?;
    let claim_id = session_id(&claim.0).map_err(io)?;
    let shared = root.child(governance::GOVERNANCE_SEED);
    let scratch = root.child(SCRATCH_NAME);
    let keep_claim = || {
        root.require()?;
        absent(&scratch)?;
        exact_held(&shared, &claim.0, claim_id, &claim.1)
    };
    require_original(&parent, current_id)?;
    if private {
        if parent.stage.is_some() {
            return Err(denied());
        }
        require_before_claim(root)?;
        exact_held(&scratch, &claim.0, claim_id, &claim.1)?;
        absent(&shared)?;
        install_catalog_stage(&scratch, &shared).map_err(io)?;
        #[cfg(test)]
        super::fault::cut(ReceiverFault::LinkedClaimRenamed)?;
    }
    // A warm result can be lost, or crash recovery can observe the shared
    // name before its rename was covered. Cover the required fence before
    // creating or finishing any other file for either entry path.
    keep_claim()?;
    sync_selected_catalog(&claim.0).map_err(io)?;
    root.sync()?;
    keep_claim()?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::LinkedClaim)?;
    #[cfg(feature = "native-chat-test-hooks")]
    interrupt_native_fixture(NativeCut::Claim)?;
    let require_output_cut = || {
        require_original(&parent, current_id)?;
        keep_claim()?;
        let path = root.child(Slot::Stage.name());
        match parent.stage {
            Some((file, raw)) => exact_held(&path, file, session_id(file).map_err(io)?, raw),
            None => absent(&path),
        }
    };
    require_output_cut()?;
    let can_write_outputs = !selected && parent.stage.is_none();
    let mut predecessor = cover_file(
        root,
        rejoin::REVIEW_PREDECESSOR,
        data.original,
        can_write_outputs,
    )?;
    root.sync()?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::LinkedPredecessor)?;
    require_output_cut()?;
    let mut marker = cover_file(root, MARKER_NAME, &data.marker, can_write_outputs)?;
    let directory = root.child(DIRECTORY_NAME);
    if observe_directory(&directory)? == Presence::Absent {
        if !can_write_outputs {
            return Err(denied());
        }
        require_output_cut()?;
        create_namespace(&directory)?;
        root.sync()?;
    }
    let directory = HeldDirectory::open(directory)?;
    require_output_cut()?;
    let mode = if can_write_outputs && observe(&directory.child(MANIFEST_NAME))? == Presence::Absent
    {
        WriteMode::Create
    } else {
        WriteMode::Existing
    };
    let mut initial = InitialManifest::open(&directory, &initial_key, data.initial, mode)?;
    if can_write_outputs {
        initial.cover(&directory, data.initial)?;
    } else {
        initial.require(&directory, data.initial)?;
    }
    root.sync()?;

    let mut required_outputs = || {
        predecessor.require(root, rejoin::REVIEW_PREDECESSOR, data.original)?;
        marker.require(root, MARKER_NAME, &data.marker)?;
        initial.require(&directory, data.initial)
    };
    let stage_path = root.child(Slot::Stage.name());
    let current_path = root.child(Slot::Current.name());
    let selected_file = if selected {
        absent(&stage_path)?;
        let opened = open_exact_write(&current_path, WriteMode::Existing)?;
        if opened.1 != current_id {
            return Err(denied());
        }
        opened
    } else {
        required_outputs()?;
        require_output_cut()?;
        let stage = cover_original_stage(&parent, &data)?;
        root.sync()?;
        #[cfg(test)]
        super::fault::cut(ReceiverFault::LinkedStage)?;
        #[cfg(feature = "native-chat-test-hooks")]
        interrupt_native_fixture(NativeCut::Stage)?;
        require_original(&parent, current_id)?;
        required_outputs()?;
        keep_claim()?;
        require_observed_current(&parent, current_id)?;
        exact_held(&stage_path, &stage.0, stage.1, data.candidate)?;
        install_catalog_stage(&stage_path, &current_path).map_err(io)?;
        stage
    };
    sync_selected_catalog(&selected_file.0).map_err(io)?;
    root.sync()?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::LinkedSelected)?;
    #[cfg(feature = "native-chat-test-hooks")]
    interrupt_native_fixture(NativeCut::Selected)?;
    (parent.require_preserved)()?;
    required_outputs()?;
    exact_held(
        &current_path,
        &selected_file.0,
        selected_file.1,
        data.candidate,
    )?;
    absent(&stage_path)?;
    keep_claim()?;
    if !matches!(remove_listed(&shared)?, Removal::Removed) {
        return Err(denied());
    }
    // Windows can retain the directory entry until the last file closes.
    drop(claim);
    absent(&shared)?;
    #[cfg(test)]
    super::fault::cut(ReceiverFault::LinkedClaimRemoved)?;
    root.sync()?;
    absent(&shared)?;
    absent(&scratch)?;
    absent(&stage_path)?;
    (parent.require_preserved)()?;
    required_outputs()?;
    exact_held(
        &current_path,
        &selected_file.0,
        selected_file.1,
        data.candidate,
    )?;
    Ok(SelectedOutputs {
        current: selected_file,
        predecessor,
        marker,
        directory,
        manifest: initial,
        bytes: Zeroizing::new(data.candidate.to_vec()),
        previous: Zeroizing::new(data.original.to_vec()),
        initial: Zeroizing::new(data.initial.to_vec()),
        marker_bytes: data.marker,
    })
}

fn require_before_claim(root: &HeldDirectory) -> Result<(), AppError> {
    for name in [
        governance::GOVERNANCE_SEED,
        rejoin::REVIEW_PREDECESSOR,
        MARKER_NAME,
        DIRECTORY_NAME,
        Slot::Stage.name(),
    ] {
        absent(&root.child(name))?;
    }
    root.require()
}

fn require_original(parent: &LinkedOutputParent<'_>, id: SessionId) -> Result<(), AppError> {
    (parent.require_preserved)()?;
    require_observed_current(parent, id)
}

fn require_observed_current(
    parent: &LinkedOutputParent<'_>,
    id: SessionId,
) -> Result<(), AppError> {
    parent.root.require()?;
    exact_held(
        &parent.root.child(Slot::Current.name()),
        &parent.current.0,
        id,
        &parent.current.1,
    )
}

fn cover_original_stage(
    parent: &LinkedOutputParent<'_>,
    data: &LinkedReviewClaim<'_>,
) -> Result<(File, SessionId), AppError> {
    let path = parent.root.child(Slot::Stage.name());
    let mut output = if let Some((file, prefix)) = parent.stage {
        let id = session_id(file).map_err(io)?;
        if !data.candidate.starts_with(prefix) {
            return Err(denied());
        }
        exact_held(&path, file, id, prefix)?;
        let reopened = open_exact_write(&path, WriteMode::Existing)?;
        if reopened.1 != id {
            return Err(denied());
        }
        reopened
    } else {
        open_exact_write(&path, WriteMode::Create)?
    };
    finish_exact_write(&path, &mut output, data.candidate)?;
    Ok(output)
}

/// Run the actual file transaction at every boundary on an authenticated
/// old/new catalog pair. The later Native fixture supplies real MLS roles.
#[cfg(test)]
pub(in crate::store) fn check_linked_outputs_at_each_cut_for_test(
    key: &[u8; 32],
    footprint: ParentFootprint,
    original: &[u8],
    rng: &mut impl catcoms_rt::CryptoRngCore,
) {
    use super::fault::{with_receiver_fault, with_receiver_hook};
    use crate::store::critical_namespaces::review_receive_namespace::bootstrap::linked::MAX_LINKED_CATALOG_FRAME;

    let domain = footprint.layout.vault;
    let authority = (key, &domain, &footprint);
    let seed = LinkedReviewSeed::prepare(
        key,
        footprint,
        original,
        |marker, rng| ManifestKey::new(key, marker).seal_initial(rng),
        rng,
    )
    .unwrap();
    let opened = LinkedReviewSeed::open(key, &seed).unwrap();
    let data = opened.data(key, &domain).unwrap();
    for point in [
        ReceiverFault::LinkedScratch,
        ReceiverFault::LinkedClaimRenamed,
        ReceiverFault::LinkedClaim,
        ReceiverFault::LinkedPredecessor,
        ReceiverFault::LinkedStage,
        ReceiverFault::LinkedSelected,
        ReceiverFault::LinkedClaimRemoved,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = HeldDirectory::open(dir.path().to_path_buf()).unwrap();
        let path = root.child(Slot::Current.name());
        let stage_path = root.child(Slot::Stage.name());
        let predecessor = root.child(rejoin::REVIEW_PREDECESSOR);
        let claim_path = root.child(governance::GOVERNANCE_SEED);
        let probe = root.child("original-fixed-role-for-test");
        std::fs::write(&path, data.original).unwrap();
        std::fs::write(&probe, b"immutable").unwrap();
        let known = read(&probe, 32).unwrap().unwrap();
        let known_id = session_id(&known.0).unwrap();
        let require_preserved = || exact_held(&probe, &known.0, known_id, &known.1);
        let current = read(&path, MAX_LINKED_CATALOG_FRAME).unwrap().unwrap();
        let parent = LinkedOutputParent {
            root: &root,
            current: &current,
            stage: None,
            require_preserved: &require_preserved,
        };
        let (result, cut) = with_receiver_fault(point, || {
            let held = prepare_output(&parent, authority, &seed, || Ok(()))?;
            finish_output(parent, authority, held, ClaimLocation::PrivateScratch)
        });
        assert!(cut && result.is_err());
        if point == ReceiverFault::LinkedScratch {
            assert!(claim_path.symlink_metadata().is_err());
            assert!(predecessor.symlink_metadata().is_err());
            assert!(stage_path.symlink_metadata().is_err());
        }
        if matches!(
            point,
            ReceiverFault::LinkedClaimRenamed | ReceiverFault::LinkedClaim
        ) {
            assert_eq!(std::fs::read(&claim_path).unwrap(), seed.as_slice());
            assert!(predecessor.symlink_metadata().is_err());
            assert!(root.child(MARKER_NAME).symlink_metadata().is_err());
            assert!(stage_path.symlink_metadata().is_err());
        }
        if point == ReceiverFault::LinkedPredecessor {
            assert_eq!(std::fs::read(&predecessor).unwrap(), data.original);
            assert!(root.child(MARKER_NAME).symlink_metadata().is_err());
            assert!(stage_path.symlink_metadata().is_err());
        }
        let complete = || -> Result<(), AppError> {
            let current = read(&path, MAX_LINKED_CATALOG_FRAME)?.unwrap();
            let stage = read(&stage_path, MAX_LINKED_CATALOG_FRAME)?;
            let claim_limit = governance::codec::LINKED_REVIEW_CLAIM_FRAME;
            let (claim, location) = match read(&claim_path, claim_limit)? {
                Some(file) => (file, ClaimLocation::Shared),
                None => (
                    read(&root.child(SCRATCH_NAME), claim_limit)?.unwrap(),
                    ClaimLocation::PrivateScratch,
                ),
            };
            finish_output(
                LinkedOutputParent {
                    root: &root,
                    current: &current,
                    stage: stage.as_ref(),
                    require_preserved: &require_preserved,
                },
                authority,
                claim,
                location,
            )
            .map(drop)
        };
        if point == ReceiverFault::LinkedStage {
            assert_eq!(std::fs::read(&stage_path).unwrap(), data.candidate);
            let parked = root.child("tested-predecessor-retained");
            std::fs::rename(&predecessor, &parked).unwrap();
            assert!(complete().is_err());
            assert!(predecessor.symlink_metadata().is_err());
            assert_eq!(std::fs::read(&path).unwrap(), data.original);
            assert_eq!(std::fs::read(&claim_path).unwrap(), seed.as_slice());
            std::fs::rename(parked, &predecessor).unwrap();
        }
        if point == ReceiverFault::LinkedClaimRenamed {
            let (second, reached) = with_receiver_fault(ReceiverFault::LinkedClaim, complete);
            assert!(reached && second.is_err());
            assert_eq!(std::fs::read(&claim_path).unwrap(), seed.as_slice());
            assert!(predecessor.symlink_metadata().is_err());
        }
        if point != ReceiverFault::LinkedClaimRemoved {
            complete().unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), data.candidate);
        assert_eq!(std::fs::read(&predecessor).unwrap(), data.original);
        assert_eq!(std::fs::read(root.child(MARKER_NAME)).unwrap(), data.marker);
        assert_eq!(
            std::fs::read(root.child(DIRECTORY_NAME).join(MANIFEST_NAME)).unwrap(),
            data.initial,
        );
        absent(&claim_path).unwrap();
        absent(&stage_path).unwrap();
        absent(&root.child(SCRATCH_NAME)).unwrap();
        require_preserved().unwrap();
    }

    // A substitute with identical bytes cannot be renamed as this original
    // writer's Stage while the same process still holds its exact file.
    let dir = tempfile::tempdir().unwrap();
    let root = HeldDirectory::open(dir.path().to_path_buf()).unwrap();
    let path = root.child(Slot::Current.name());
    std::fs::write(&path, data.original).unwrap();
    let current = read(&path, MAX_LINKED_CATALOG_FRAME).unwrap().unwrap();
    let bad_manifest = LinkedReviewSeed::prepare(
        key,
        footprint,
        original,
        |_, _| Ok(Zeroizing::new(vec![0xa1; 64])),
        rng,
    )
    .unwrap();
    let require_held = || Ok(());
    let check_parent = || LinkedOutputParent {
        root: &root,
        current: &current,
        stage: None,
        require_preserved: &require_held,
    };
    assert!(prepare_output(&check_parent(), authority, &bad_manifest, || Ok(())).is_err());
    assert!(root.child(SCRATCH_NAME).symlink_metadata().is_err());
    let scratch = root.child(SCRATCH_NAME);
    std::fs::write(&scratch, &bad_manifest).unwrap();
    let held = read(&scratch, bad_manifest.len()).unwrap().unwrap();
    assert!(finish_output(
        check_parent(),
        authority,
        held,
        ClaimLocation::PrivateScratch
    )
    .is_err());
    assert_eq!(std::fs::read(&scratch).unwrap(), bad_manifest.as_slice());
    assert!(root
        .child(governance::GOVERNANCE_SEED)
        .symlink_metadata()
        .is_err());
    assert!(root
        .child(rejoin::REVIEW_PREDECESSOR)
        .symlink_metadata()
        .is_err());
    std::fs::remove_file(scratch).unwrap();
    let parent = LinkedOutputParent {
        root: &root,
        current: &current,
        stage: None,
        require_preserved: &require_held,
    };
    let stage = root.child(Slot::Stage.name());
    let parked = root.child("tested-stage-retained");
    let (result, cut) = with_receiver_hook(
        ReceiverFault::LinkedStage,
        move || {
            std::fs::rename(&stage, &parked).unwrap();
            std::fs::copy(&parked, &stage).unwrap();
        },
        || {
            let claim = prepare_output(&parent, authority, &seed, || Ok(()))?;
            finish_output(parent, authority, claim, ClaimLocation::PrivateScratch)
        },
    );
    assert!(cut && result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), data.original);
    assert_eq!(
        std::fs::read(root.child(governance::GOVERNANCE_SEED)).unwrap(),
        seed.as_slice()
    );

    let dir = tempfile::tempdir().unwrap();
    let root = HeldDirectory::open(dir.path().to_path_buf()).unwrap();
    let path = root.child(Slot::Current.name());
    let stage = root.child(Slot::Stage.name());
    std::fs::write(&path, data.original).unwrap();
    let current = read(&path, MAX_LINKED_CATALOG_FRAME).unwrap().unwrap();
    let parent = LinkedOutputParent {
        root: &root,
        current: &current,
        stage: None,
        require_preserved: &require_held,
    };
    let hook_stage = stage.clone();
    let separate = data.original.to_vec();
    let (result, reached) = with_receiver_hook(
        ReceiverFault::LinkedClaim,
        move || std::fs::write(hook_stage, separate).unwrap(),
        || {
            let claim = prepare_output(&parent, authority, &seed, || Ok(()))?;
            finish_output(parent, authority, claim, ClaimLocation::PrivateScratch)
        },
    );
    assert!(reached && result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), data.original);
    assert_eq!(std::fs::read(stage).unwrap(), data.original);
    absent(&root.child(rejoin::REVIEW_PREDECESSOR)).unwrap();

    for (point, output, expected_current) in [
        (
            ReceiverFault::LinkedStage,
            rejoin::REVIEW_PREDECESSOR,
            data.original,
        ),
        (
            ReceiverFault::LinkedSelected,
            "chat-v2-review-received/manifest.current",
            data.candidate,
        ),
    ] {
        // Mutate an exact output *inside* the last parent reproof. A check
        // made only before that potentially long walk cannot spend the claim.
        let dir = tempfile::tempdir().unwrap();
        let root = HeldDirectory::open(dir.path().to_path_buf()).unwrap();
        let path = root.child(Slot::Current.name());
        let output = dir.path().join(output);
        let parked = dir.path().join("held-output-for-test");
        std::fs::write(&path, data.original).unwrap();
        let current = read(&path, MAX_LINKED_CATALOG_FRAME).unwrap().unwrap();
        let cut = std::rc::Rc::new(std::cell::Cell::new(false));
        let trigger = cut.clone();
        let reproof = || {
            if cut.replace(false) {
                std::fs::rename(&output, &parked).unwrap();
                std::fs::copy(&parked, &output).unwrap();
            }
            Ok(())
        };
        let parent = LinkedOutputParent {
            root: &root,
            current: &current,
            stage: None,
            require_preserved: &reproof,
        };
        let (result, reached) = with_receiver_hook(
            point,
            move || trigger.set(true),
            || {
                let claim = prepare_output(&parent, authority, &seed, || Ok(()))?;
                finish_output(parent, authority, claim, ClaimLocation::PrivateScratch)
            },
        );
        assert!(reached && result.is_err());
        assert!(parked.is_file());
        assert_eq!(std::fs::read(&path).unwrap(), expected_current);
        assert_eq!(
            std::fs::read(root.child(governance::GOVERNANCE_SEED)).unwrap(),
            seed.as_slice(),
        );
    }
}
