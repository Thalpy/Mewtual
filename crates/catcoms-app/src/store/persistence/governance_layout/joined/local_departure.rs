//! Select the local departure catalog under the original vault lease.
//! The registry and archive are retained verbatim. A selected departure
//! cannot supply the founder Remove required by rejoin.
use super::*;
use crate::store::critical_namespaces::local_departure_namespace::{
    verify_frames, Claim, Departure, DepartureTarget, Selection,
};
use crate::store::critical_namespaces::native_registry::OriginalDepartureRegistry;
use crate::store::persistence::cold_source_read::BootstrapReadEvidence;
use crate::store::persistence::v2_member_outbox::fs::{
    finish_exact_write, open_exact_write, HeldDirectory, WriteMode,
};
use crate::store::persistence::v2_shared_history::{SharedHistoryActionQuery, SharedHistoryScope};
use crate::store::NativeTextFounderAudit;
use catcoms_replication::chat::ActionId;
use catcoms_rt::RequestCancellation;

const CLAIM_SCRATCH: &str = "chat-critical-namespaces.leave-claim.tmp";
const CATALOG_SCRATCH: &str = "chat-critical-namespaces.leave-catalog.tmp";
const PREVIOUS_SCRATCH: &str = "chat-critical-namespaces.leave-parent.tmp";
const PREVIOUS: &str = "chat-critical-namespaces.leave-parent.v1";

/// An authenticated terminal vault. It cannot install a native row or issue
/// a key, SDK, network or write operation. First joined devices keep their
/// archive on disk without gaining the founder's revision audit.
pub struct NativeTextDepartedArchive {
    terminal: TerminalCatalog,
    founder: Option<FounderArchive>,
    store: Box<ServerStore>,
}

impl std::fmt::Debug for NativeTextDepartedArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextDepartedArchive")
            .finish_non_exhaustive()
    }
}

struct TerminalCatalog {
    root: HeldDirectory,
    current: OpenedArchiveObject,
    predecessor: OpenedArchiveObject,
    authority: OriginalDepartureRegistry,
    _fee: CatalogReadReservation,
}

struct FounderArchive {
    root: critical_namespaces::archive_bootstrap::MountedRoot,
    source: BootstrapReadEvidence,
    history: shared_history::SelectedSharedHistory,
    scope: SharedHistoryScope,
}

#[derive(Debug)]
struct ArchiveViewer(RequestCancellation);

#[async_trait::async_trait]
impl catcoms_rt::RequestAuthority for ArchiveViewer {
    fn authorized(&self) -> bool {
        !self.0.is_cancelled()
    }

    async fn revoked(&self) {
        self.0.clone().cancelled().await;
    }
}

impl TerminalCatalog {
    fn capture(
        store: &ServerStore,
        pool: &critical_namespaces::read_pool::CriticalCatalogReadPool,
    ) -> Result<Self, AppError> {
        let fee = pool.try_reserve(governance::codec::DECLARATION_FEE)?;
        let root = HeldDirectory::open(fixed(store, false, "")?)?;
        let current = read(
            &root.child(critical_namespaces::Slot::Current.name()),
            governance::codec::MAX_CATALOG_FRAME,
        )?
        .ok_or_else(denied)?;
        let predecessor = read(&root.child(PREVIOUS), governance::codec::MAX_CATALOG_FRAME)?
            .ok_or_else(denied)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let departed = verify_frames(
            &key,
            &store.chat_vault_domain()?,
            &predecessor.1,
            &current.1,
        )?;
        let authority = OriginalDepartureRegistry::recover(store, &predecessor.1)?;
        if departed != authority.departure() {
            return Err(denied());
        }
        let terminal = Self {
            root,
            current,
            predecessor,
            authority,
            _fee: fee,
        };
        terminal.require(store)?;
        Ok(terminal)
    }

    fn require(&self, store: &ServerStore) -> Result<(), AppError> {
        store.require_no_local_departure_conflicts(&self.root)?;
        require_terminal_names(&self.root, &self.current, &self.predecessor)?;
        self.authority
            .require_preserved(store, self.authority.departure())?;
        require_terminal_names(&self.root, &self.current, &self.predecessor)
    }
}

impl NativeTextDepartedArchive {
    pub(in crate::store) fn from_authenticated_terminal(
        store: Box<ServerStore>,
    ) -> Result<Self, AppError> {
        use crate::store::critical_namespaces::{
            archive_bootstrap::ROOT_METADATA_FEE, local_departure_namespace::Role,
        };

        let pool = &store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(denied)?
            .current
            .archive
            .pending
            .pool;
        let terminal = TerminalCatalog::capture(&store, pool)?;
        let founder = if terminal.authority.departure().role == Role::Founder {
            let key = Zeroizing::new(store.keys.db_key()?);
            let plain = Zeroizing::new(unseal(&key, &unframe(&terminal.predecessor.1)?)?);
            let parsed = store.parse_joined_catalog_descriptors(&plain)?;
            let root = store.capture_declared_archive_root(
                parsed.archive.as_ref().ok_or_else(denied)?,
                pool.try_reserve(ROOT_METADATA_FEE)?,
            )?;
            let source = terminal.authority.founder_history_source(&store, &root)?;
            let genesis = source.data().genesis_public_data();
            let profile = genesis.profile_data();
            let context = source.data().view_data().context.spec_data();
            let scope = SharedHistoryScope {
                vault: context.vault,
                group: context.group.try_into().map_err(|_| denied())?,
                profile: profile.id(),
                tenure: profile.tenure(),
                creation: profile.spec().creation,
                channel: crate::channel_id("general"),
            };
            let history = shared_history::SelectedSharedHistory::capture(
                &store,
                parsed.shared_history.ok_or_else(denied)?,
                parsed.layout,
                &key,
            )?;
            Some(FounderArchive {
                root,
                source: source.into_read_evidence(),
                history,
                scope,
            })
        } else {
            None
        };
        terminal.require(&store)?;
        Ok(Self {
            terminal,
            founder,
            store,
        })
    }

    pub fn can_audit(&self) -> bool {
        self.founder.is_some()
    }

    /// Open exactly the selected records for this desktop's registered general
    /// channel. Holding this handle never lets a caller resolve archive debt.
    /// The native viewer independently fences the authorization for release.
    pub fn read_founder_history(
        &self,
        target: Option<ActionId>,
        after: Option<ActionId>,
        limit: usize,
        caller: &RequestCancellation,
    ) -> Result<NativeTextFounderAudit, AppError> {
        let original = self.founder.as_ref().ok_or_else(denied)?;
        let signal = self
            .store
            .chat_mount
            .observer()
            .with_authority(Arc::new(ArchiveViewer(caller.clone())));
        let require = || {
            if signal.is_cancelled() {
                return Err(denied());
            }
            self.terminal.require(&self.store)?;
            original
                .source
                .validate_under_archive_root(&self.store, &original.root)?;
            original.history.require(&self.store)
        };
        require()?;
        let page = original.history.read_selected_audit(
            &self.store,
            original.scope,
            SharedHistoryActionQuery {
                target,
                after,
                limit,
            },
            &signal,
        )?;
        require()?;
        Ok(NativeTextFounderAudit::new(Some(page), signal))
    }
}

/// The paid exact plan has performed no write. It can cross a source drain
/// without the metadata slot, but only the retired original may commit it.
pub(in crate::store) struct PreparedLocalDeparture {
    root: HeldDirectory,
    prior: OpenedArchiveObject,
    registry: OriginalDepartureRegistry,
    sealed: Zeroizing<Vec<u8>>,
    _fee: CatalogReadReservation,
}

impl PreparedLocalDeparture {
    pub(in crate::store) fn commit(&self, store: &ServerStore) -> Result<(), AppError> {
        let require_original = || self.require_original(store);
        require_original()?;
        absent(&self.root.child(CLAIM_SCRATCH))?;
        absent(&self.root.child(governance::GOVERNANCE_SEED))?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let domain = store.chat_vault_domain()?;
        let carrier = publish(
            &self.root,
            governance::GOVERNANCE_SEED,
            CLAIM_SCRATCH,
            &self.sealed,
            None,
            require_original,
        )?;
        let held = HeldClaim::authenticate(&key, &domain, carrier)?.ok_or_else(denied)?;
        store.finish_local_departure(
            &self.root,
            (&key, &domain),
            &self.prior,
            held,
            &self.registry,
        )
    }

    fn require_original(&self, store: &ServerStore) -> Result<(), AppError> {
        store.require_no_local_departure_conflicts(&self.root)?;
        self.registry
            .require_preserved(store, self.registry.departure())?;
        require_named(
            &self.root,
            critical_namespaces::Slot::Current.name(),
            &self.prior,
        )?;
        for name in [
            PREVIOUS,
            PREVIOUS_SCRATCH,
            CATALOG_SCRATCH,
            critical_namespaces::Slot::Stage.name(),
        ] {
            absent(&self.root.child(name))?;
        }
        Ok(())
    }
}

impl ServerStore {
    /// Prepare a single exact claim for a supported original live row.
    /// Unsupported layouts and ambiguous names fail before Source retirement.
    pub(in crate::store) fn prepare_local_departure(
        &self,
        target: DepartureTarget,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedLocalDeparture, AppError> {
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        policy.require_local_departure_persistent_capacity()?;
        let fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let root = HeldDirectory::open(fixed(self, false, "")?)?;
        let registry = OriginalDepartureRegistry::capture(self)?;
        let departure = registry.departure();
        if departure.target() != target {
            return Err(denied());
        }
        let current_name = critical_namespaces::Slot::Current.name();
        let prior = read(
            &root.child(current_name),
            governance::codec::MAX_CATALOG_FRAME,
        )?
        .ok_or_else(denied)?;
        let (catalog, identity) = registry.original_catalog();
        if prior.1.as_slice() != catalog || session_id(&prior.0).map_err(io)? != identity {
            return Err(denied());
        }
        let key = Zeroizing::new(self.keys.db_key()?);
        let domain = self.chat_vault_domain()?;
        let sealed = Claim::prepare(&key, &domain, catalog, departure, rng)?;
        let prepared = PreparedLocalDeparture {
            root,
            prior,
            registry,
            sealed,
            _fee: fee,
        };
        prepared.require_original(self)?;
        absent(&prepared.root.child(CLAIM_SCRATCH))?;
        absent(&prepared.root.child(governance::GOVERNANCE_SEED))?;
        Ok(prepared)
    }

    fn require_no_local_departure_conflicts(&self, root: &HeldDirectory) -> Result<(), AppError> {
        self.require_no_prior_governance_declaration_debts()?;
        review_hold::require_no_scratch(self)?;
        review_receive::require_no_claim_stage(self)?;
        review_receive::require_no_linked_claim_scratch(self)?;
        for name in [
            shared_history::CLAIM_STAGE_NAME,
            indexed_history_declaration::CLAIM_STAGE_NAME,
        ] {
            absent(&root.child(name))?;
        }
        rejoin::require_no_rejoin_catalog_stage(self)
    }

    fn finish_local_departure(
        &self,
        root: &HeldDirectory,
        (key, domain): (&[u8; 32], &[u8; 32]),
        current: &OpenedArchiveObject,
        held: HeldClaim,
        authority: &OriginalDepartureRegistry,
    ) -> Result<(), AppError> {
        let found = held.claim.departure;
        let require_preserved = || {
            self.require_no_local_departure_conflicts(root)?;
            authority.require_preserved(self, found)
        };
        let stage = read(
            &root.child(critical_namespaces::Slot::Stage.name()),
            governance::codec::MAX_CATALOG_FRAME,
        )?;
        let previous = read(&root.child(PREVIOUS), governance::codec::MAX_CATALOG_FRAME)?;
        let selected = select(root, current, held, stage, previous, require_preserved)?;
        verify_terminal(root, key, domain, &selected, |departure, _| {
            self.require_no_local_departure_conflicts(root)?;
            authority.require_preserved(self, departure)
        })
        .map(|_| ())
    }

    /// Recognize only this closed native transaction before the ordinary
    /// catalog cleaners. A verified result retires local startup and gives
    /// no membership-removal or rejoin authority.
    pub(in crate::store) fn select_local_departure_on_open(&self) -> Result<bool, AppError> {
        let present = |name: &str| -> Result<bool, AppError> {
            match fs::symlink_metadata(fixed(self, false, name)?) {
                Ok(_) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(io(error)),
            }
        };
        let private = present(PREVIOUS)?
            || present(CLAIM_SCRATCH)?
            || present(PREVIOUS_SCRATCH)?
            || present(CATALOG_SCRATCH)?;
        let shared = governance::GOVERNANCE_SEED;
        if !private && !present(shared)? {
            return Ok(false);
        }
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        policy.require_local_departure_persistent_capacity()?;
        let _fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let root = HeldDirectory::open(fixed(self, false, "")?)?;
        let key = Zeroizing::new(self.keys.db_key()?);
        let domain = self.chat_vault_domain()?;
        let held = match read(&root.child(shared), governance::codec::MAX_SEED_FRAME)? {
            Some(carrier) => {
                let plain = match governance::codec::open_native_seed(&key, &carrier.1) {
                    Ok(plain) => plain,
                    Err(_) if !private => return Ok(false),
                    Err(error) => return Err(error.into_error()),
                };
                match Claim::decode(&key, &domain, &plain)? {
                    Some(claim) => Some(HeldClaim { carrier, claim }),
                    None if !private => return Ok(false),
                    None => return Err(denied()),
                }
            }
            None => None,
        };
        let require_no_conflicts = || self.require_no_local_departure_conflicts(&root);
        require_no_conflicts()?;
        let current_name = critical_namespaces::Slot::Current.name();
        let current = read(
            &root.child(current_name),
            governance::codec::MAX_CATALOG_FRAME,
        )?
        .ok_or_else(denied)?;
        let recovery = match (held, present(PREVIOUS)?) {
            (Some(held), _) => {
                let authority = OriginalDepartureRegistry::recover(self, &held.claim.previous)?;
                Some((held, authority))
            }
            (None, true) => None,
            (None, false) => Some(self.publish_private_departure_claim(
                &root,
                (&key, &domain),
                &current,
                &require_no_conflicts,
            )?),
        };
        if let Some((held, authority)) = recovery {
            self.finish_local_departure(&root, (&key, &domain), &current, held, &authority)?;
        } else {
            verify_terminal(&root, &key, &domain, &current, |departure, predecessor| {
                require_no_conflicts()?;
                OriginalDepartureRegistry::recover(self, predecessor)?
                    .require_preserved(self, departure)
            })?;
        }
        Ok(true)
    }

    /// Recovery can find a complete seed on a covered private name before
    /// the predecessor-visible hard link. Admit that literal file only
    /// under its unchanged original catalog and registry. Preserve torn
    /// or competing files for inspection.
    fn publish_private_departure_claim(
        &self,
        root: &HeldDirectory,
        (key, domain): (&[u8; 32], &[u8; 32]),
        current: &OpenedArchiveObject,
        require_no_conflicts: impl Fn() -> Result<(), AppError>,
    ) -> Result<(HeldClaim, OriginalDepartureRegistry), AppError> {
        let shared = governance::GOVERNANCE_SEED;
        let current_name = critical_namespaces::Slot::Current.name();
        let observed = read(
            &root.child(CLAIM_SCRATCH),
            governance::codec::MAX_SEED_FRAME,
        )?
        .ok_or_else(denied)?;
        let HeldClaim { carrier, claim } =
            HeldClaim::authenticate(key, domain, observed)?.ok_or_else(denied)?;
        if claim.position(&current.1, None, None)? != Selection::Original {
            return Err(denied());
        }
        let authority = OriginalDepartureRegistry::recover(self, &claim.previous)?;
        let require_original = || {
            require_no_conflicts()?;
            authority.require_preserved(self, claim.departure)?;
            require_named(root, current_name, current)?;
            for name in [
                PREVIOUS,
                PREVIOUS_SCRATCH,
                CATALOG_SCRATCH,
                critical_namespaces::Slot::Stage.name(),
            ] {
                absent(&root.child(name))?;
            }
            Ok(())
        };
        let bytes = carrier.1.clone();
        let carrier = publish(
            root,
            shared,
            CLAIM_SCRATCH,
            &bytes,
            Some(carrier),
            require_original,
        )?;
        Ok((HeldClaim { carrier, claim }, authority))
    }

    /// Publish the actual claim, then interrupt before Current can move.
    /// The real native opener must finish it after this original Store drops.
    #[cfg(test)]
    pub(in crate::store) fn claim_retired_local_departure_for_test(
        &self,
        authority: &OriginalDepartureRegistry,
        expected: Departure,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let _fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let root = HeldDirectory::open(fixed(self, false, "")?)?;
        let current_name = critical_namespaces::Slot::Current.name();
        let prior = read(
            &root.child(current_name),
            governance::codec::MAX_CATALOG_FRAME,
        )?
        .ok_or_else(denied)?;
        let (catalog, identity) = authority.original_catalog();
        if prior.1.as_slice() != catalog || session_id(&prior.0).map_err(io)? != identity {
            return Err(denied());
        }
        let require_preserved = || authority.require_preserved(self, expected);
        let require_original = || {
            require_preserved()?;
            require_named(&root, current_name, &prior)?;
            for name in [
                PREVIOUS,
                PREVIOUS_SCRATCH,
                CATALOG_SCRATCH,
                critical_namespaces::Slot::Stage.name(),
            ] {
                absent(&root.child(name))?;
            }
            Ok(())
        };
        require_original()?;
        let key = Zeroizing::new(self.keys.db_key()?);
        let domain = self.chat_vault_domain()?;
        let bytes = Claim::prepare(&key, &domain, catalog, expected, rng)?;
        publish(
            &root,
            governance::GOVERNANCE_SEED,
            CLAIM_SCRATCH,
            &bytes,
            None,
            require_original,
        )?;
        Ok(())
    }
}

/// The parsed claim and the physical carrier authenticated to obtain it.
/// Selection always consumes the pair from the same original file.
struct HeldClaim {
    carrier: OpenedArchiveObject,
    claim: Claim,
}

impl HeldClaim {
    fn authenticate(
        key: &[u8; 32],
        domain: &[u8; 32],
        carrier: OpenedArchiveObject,
    ) -> Result<Option<Self>, AppError> {
        let plain = governance::codec::open_native_seed(key, &carrier.1)
            .map_err(governance::codec::NativeSeedReadError::into_error)?;
        let Some(claim) = Claim::decode(key, domain, &plain)? else {
            return Ok(None);
        };
        Ok(Some(Self { carrier, claim }))
    }
}

fn require_named(
    root: &HeldDirectory,
    name: &str,
    object: &OpenedArchiveObject,
) -> Result<(), AppError> {
    root.require()?;
    exact_held(
        &root.child(name),
        &object.0,
        session_id(&object.0).map_err(io)?,
        &object.1,
    )
}

fn require_slot(
    root: &HeldDirectory,
    name: &str,
    held: Option<&OpenedArchiveObject>,
) -> Result<(), AppError> {
    match held {
        Some(held) => require_named(root, name, held),
        None => absent(&root.child(name)),
    }
}

/// Read and retain the original private prefix before any recovery write.
/// A staging name that appears after an observed absence cannot be adopted.
fn capture_scratch(
    root: &HeldDirectory,
    name: &str,
    expected: &[u8],
) -> Result<Option<OpenedArchiveObject>, AppError> {
    let scratch = read(&root.child(name), expected.len())?;
    if scratch
        .as_ref()
        .is_some_and(|observed| !expected.starts_with(&observed.1))
    {
        return Err(denied());
    }
    require_slot(root, name, scratch.as_ref())?;
    Ok(scratch)
}

/// Cold terminal state may outlive its shared claim. Keep both authenticated
/// files through the role proof so opening cannot silently revive the row.
fn verify_terminal(
    root: &HeldDirectory,
    key: &[u8; 32],
    domain: &[u8; 32],
    current: &OpenedArchiveObject,
    require_preserved: impl Fn(Departure, &[u8]) -> Result<(), AppError>,
) -> Result<Departure, AppError> {
    let parent =
        read(&root.child(PREVIOUS), governance::codec::MAX_CATALOG_FRAME)?.ok_or_else(denied)?;
    let departed = verify_frames(key, domain, &parent.1, &current.1)?;
    require_terminal_names(root, current, &parent)?;
    require_preserved(departed, &parent.1)?;
    require_terminal_names(root, current, &parent)?;
    Ok(departed)
}

fn require_terminal_names(
    root: &HeldDirectory,
    current: &OpenedArchiveObject,
    predecessor: &OpenedArchiveObject,
) -> Result<(), AppError> {
    for name in [
        critical_namespaces::Slot::Stage.name(),
        governance::GOVERNANCE_SEED,
        CLAIM_SCRATCH,
        PREVIOUS_SCRATCH,
        CATALOG_SCRATCH,
    ] {
        absent(&root.child(name))?;
    }
    require_named(root, PREVIOUS, predecessor)?;
    require_named(root, critical_namespaces::Slot::Current.name(), current)
}

fn require_duplicate_or_absent(
    root: &HeldDirectory,
    scratch: &str,
    published: &OpenedArchiveObject,
) -> Result<bool, AppError> {
    match fs::symlink_metadata(root.child(scratch)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Ok(_) => {
            require_named(root, scratch, published)?;
            Ok(true)
        }
        Err(error) => Err(io(error)),
    }
}

/// A crash after the no-replace link can leave two names for the same file.
/// Retire an alias only after both names still select that original object.
fn retire_published_scratch(
    root: &HeldDirectory,
    name: &str,
    scratch: &str,
    published: &OpenedArchiveObject,
) -> Result<(), AppError> {
    if require_duplicate_or_absent(root, scratch, published)? {
        require_named(root, name, published)?;
        sync_selected_catalog(&published.0).map_err(io)?;
        root.sync()?;
        require_named(root, name, published)?;
        require_named(root, scratch, published)?;
        retire_declaration_claim(&root.child(scratch)).map_err(io)?;
        root.sync()?;
        absent(&root.child(scratch))?;
    }
    require_named(root, name, published)
}

/// Publish a complete owned file from a private scratch. Once a shared
/// name exists, an equal-byte replacement still has a different owner.
fn publish(
    root: &HeldDirectory,
    name: &str,
    scratch: &str,
    expected: &[u8],
    observed: Option<OpenedArchiveObject>,
    require_original: impl Fn() -> Result<(), AppError>,
) -> Result<OpenedArchiveObject, AppError> {
    let final_path = root.child(name);
    let scratch_path = root.child(scratch);
    root.require()?;
    require_original()?;
    absent(&final_path)?;
    // Only resume the exact prefix seen at classification. A copied or
    // newly pre-created name between capture and open gets no write.
    let mut file = if let Some(observed) = &observed {
        let native = session_id(&observed.0).map_err(io)?;
        if !expected.starts_with(&observed.1) {
            return Err(denied());
        }
        require_named(root, scratch, observed)?;
        let file = open_exact_write(&scratch_path, WriteMode::Existing)?;
        if file.1 != native {
            return Err(denied());
        }
        file
    } else {
        open_exact_write(&scratch_path, WriteMode::Create)?
    };
    finish_exact_write(&scratch_path, &mut file, expected)?;
    root.sync()?;
    require_original()?;
    exact_held(&scratch_path, &file.0, file.1, expected)?;
    absent(&final_path)?;
    catcoms_storage::kept::publish_unjournaled(&file.0, &scratch_path, &final_path).map_err(io)?;
    root.sync()?;
    let published = read(&final_path, expected.len())?.ok_or_else(denied)?;
    if session_id(&published.0).map_err(io)? != file.1 || published.1.as_slice() != expected {
        return Err(denied());
    }
    drop(file);
    drop(observed);
    require_original()?;
    retire_published_scratch(root, name, scratch, &published)?;
    Ok(published)
}

/// The caller first holds and checks the exact native registry and archive
/// selection. That proof is rechecked alongside every file edge and must
/// exclude Current and Stage, which are intentionally changed here.
fn select(
    root: &HeldDirectory,
    prior: &OpenedArchiveObject,
    held: HeldClaim,
    mut stage: Option<OpenedArchiveObject>,
    mut predecessor: Option<OpenedArchiveObject>,
    require_preserved: impl Fn() -> Result<(), AppError>,
) -> Result<OpenedArchiveObject, AppError> {
    let HeldClaim { carrier, claim } = held;
    let current_name = critical_namespaces::Slot::Current.name();
    let stage_name = critical_namespaces::Slot::Stage.name();
    let shared = governance::GOVERNANCE_SEED;
    let position = claim.position(
        &prior.1,
        stage.as_ref().map(|file| file.1.as_slice()),
        predecessor.as_ref().map(|file| file.1.as_slice()),
    )?;
    let hold_claim = || {
        require_preserved()?;
        absent(&root.child(CLAIM_SCRATCH))?;
        require_named(root, shared, &carrier)
    };
    // Classify the full input before any duplicate scratch retirement.
    require_preserved()?;
    require_named(root, current_name, prior)?;
    require_named(root, shared, &carrier)?;
    require_slot(root, stage_name, stage.as_ref())?;
    require_slot(root, PREVIOUS, predecessor.as_ref())?;
    require_duplicate_or_absent(root, CLAIM_SCRATCH, &carrier)?;
    let catalog_prefix = match (position, stage.as_ref()) {
        (Selection::Original, None) => capture_scratch(root, CATALOG_SCRATCH, &claim.selected)?,
        (_, Some(stage)) => {
            require_duplicate_or_absent(root, CATALOG_SCRATCH, stage)?;
            None
        }
        (_, None) => {
            absent(&root.child(CATALOG_SCRATCH))?;
            None
        }
    };
    let previous_prefix = if let Some(predecessor) = &predecessor {
        require_duplicate_or_absent(root, PREVIOUS_SCRATCH, predecessor)?;
        None
    } else {
        capture_scratch(root, PREVIOUS_SCRATCH, &claim.previous)?
    };
    retire_published_scratch(root, shared, CLAIM_SCRATCH, &carrier)?;
    if let Some(stage) = &stage {
        retire_published_scratch(root, stage_name, CATALOG_SCRATCH, stage)?;
    }
    if let Some(predecessor) = &predecessor {
        retire_published_scratch(root, PREVIOUS, PREVIOUS_SCRATCH, predecessor)?;
    }
    // Cold recovery may be the first writer to cover the shared publication.
    hold_claim()?;
    sync_selected_catalog(&carrier.0).map_err(io)?;
    root.sync()?;
    let hold_original = || {
        hold_claim()?;
        require_named(root, current_name, prior)
    };
    hold_original()?;
    require_slot(root, stage_name, stage.as_ref())?;
    require_slot(root, PREVIOUS, predecessor.as_ref())?;
    if position != Selection::Original {
        absent(&root.child(CATALOG_SCRATCH))?;
    }
    if predecessor.is_none() {
        predecessor = Some(publish(
            root,
            PREVIOUS,
            PREVIOUS_SCRATCH,
            &claim.previous,
            previous_prefix,
            || {
                hold_original()?;
                require_slot(root, stage_name, stage.as_ref())?;
                require_slot(root, CATALOG_SCRATCH, catalog_prefix.as_ref())
            },
        )?);
    }
    let predecessor = predecessor.ok_or_else(denied)?;
    let hold_predecessor = || {
        hold_claim()?;
        absent(&root.child(PREVIOUS_SCRATCH))?;
        require_named(root, PREVIOUS, &predecessor)
    };
    hold_predecessor()?;
    let selected = if position == Selection::Departed {
        (prior.0.try_clone().map_err(io)?, prior.1.clone())
    } else {
        if stage.is_none() {
            stage = Some(publish(
                root,
                stage_name,
                CATALOG_SCRATCH,
                &claim.selected,
                catalog_prefix,
                || {
                    hold_original()?;
                    hold_predecessor()
                },
            )?);
        }
        let stage = stage.ok_or_else(denied)?;
        let hold_stage = || {
            hold_predecessor()?;
            hold_original()?;
            absent(&root.child(CATALOG_SCRATCH))?;
            require_named(root, stage_name, &stage)
        };
        // Recovery may observe a complete Stage whose creation did not yet
        // reach its sync edges. Cover it before overwriting Current.
        hold_stage()?;
        sync_selected_catalog(&stage.0).map_err(io)?;
        root.sync()?;
        hold_stage()?;
        install_catalog_stage(&root.child(stage_name), &root.child(current_name)).map_err(io)?;
        stage
    };
    let hold_selected = || {
        absent(&root.child(CATALOG_SCRATCH))?;
        absent(&root.child(stage_name))?;
        require_named(root, PREVIOUS, &predecessor)?;
        require_named(root, current_name, &selected)?;
        require_preserved()
    };
    hold_selected()?;
    sync_selected_catalog(&selected.0).map_err(io)?;
    root.sync()?;
    hold_selected()?;
    hold_claim()?;
    hold_selected()?;
    require_named(root, shared, &carrier)?;
    retire_declaration_claim(&root.child(shared)).map_err(io)?;
    // Windows can keep an unlinked name pending while the original open
    // handle remains. Prove absence only after dropping our own hold.
    drop(carrier);
    root.sync()?;
    absent(&root.child(shared))?;
    hold_selected()?;
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::critical_namespaces::local_departure_namespace::Role;
    use catcoms_crypto::keystore::seal;
    use catcoms_wire::Encoder;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    const KEY: [u8; 32] = [50; 32];
    const DOMAIN: [u8; 32] = [51; 32];

    struct Fixture {
        root: HeldDirectory,
        current: OpenedArchiveObject,
        held: HeldClaim,
        _directory: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let directory = tempfile::tempdir().unwrap();
        let root = HeldDirectory::open(directory.path().to_path_buf()).unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(50);
        let mut data = Encoder::new();
        data.put_str("catcoms/critical-vault-namespaces/v2")
            .unwrap();
        data.put_bytes(&DOMAIN).unwrap();
        data.put_u64(12);
        data.put_bytes(&[53; 32]).unwrap();
        data.put_u32(1);
        data.put_u32(7).put_u32(1);
        data.put_bytes(&[54; 32]).unwrap();
        let old = Zeroizing::new(frame(&seal(&KEY, &data.finish(), &mut rng).unwrap()));
        let name = critical_namespaces::Slot::Current.name();
        let current = publish(&root, name, CATALOG_SCRATCH, &old, None, || Ok(())).unwrap();
        let binding = Departure {
            role: Role::Replacement,
            row: 2,
            identity: [1; 32],
            context: [2; 32],
            registry: [3; 32],
            replacement: [4; 32],
            catalog_frame: *blake3::hash(&old).as_bytes(),
        };
        let sealed = Claim::prepare(&KEY, &DOMAIN, &old, binding, &mut rng).unwrap();
        let carrier = publish(
            &root,
            governance::GOVERNANCE_SEED,
            CLAIM_SCRATCH,
            &sealed,
            None,
            || require_named(&root, name, &current),
        )
        .unwrap();
        let held = HeldClaim::authenticate(&KEY, &DOMAIN, carrier)
            .unwrap()
            .unwrap();
        Fixture {
            root,
            current,
            held,
            _directory: directory,
        }
    }

    #[test]
    fn select_preserves_predecessor_through_shared_claim_and_stage() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let expected = held.claim.selected.clone();
        let selected = select(&root, &current, held, None, None, || Ok(())).unwrap();
        assert_eq!(selected.1.as_slice(), expected.as_slice());
        let preserved = read(&root.child(PREVIOUS), governance::codec::MAX_CATALOG_FRAME)
            .unwrap()
            .unwrap();
        assert_eq!(preserved.1.as_slice(), current.1.as_slice());
        require_named(&root, critical_namespaces::Slot::Current.name(), &selected).unwrap();
        absent(&root.child(governance::GOVERNANCE_SEED)).unwrap();
        absent(&root.child(critical_namespaces::Slot::Stage.name())).unwrap();
    }

    #[test]
    fn selected_retry_reuses_the_same_catalog_and_retained_predecessor() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let path = root.child(critical_namespaces::Slot::Current.name());
        let stage_path = root.child(critical_namespaces::Slot::Stage.name());
        let previous = publish(
            &root,
            PREVIOUS,
            PREVIOUS_SCRATCH,
            &held.claim.previous,
            None,
            || Ok(()),
        )
        .unwrap();
        let stage = publish(
            &root,
            critical_namespaces::Slot::Stage.name(),
            CATALOG_SCRATCH,
            &held.claim.selected,
            None,
            || Ok(()),
        )
        .unwrap();
        install_catalog_stage(&stage_path, &path).unwrap();
        drop(current);
        let expected = held.claim.selected.clone();
        let selected = select(&root, &stage, held, None, Some(previous), || Ok(())).unwrap();
        assert_eq!(
            session_id(&stage.0).unwrap(),
            session_id(&selected.0).unwrap()
        );
        assert_eq!(selected.1.as_slice(), expected.as_slice());
        absent(&root.child(governance::GOVERNANCE_SEED)).unwrap();
    }

    #[test]
    fn equal_bytes_on_another_current_file_cannot_select_departure() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let path = root.child(critical_namespaces::Slot::Current.name());
        let parked = root.child("test-original-catalog");
        fs::rename(&path, parked).unwrap();
        fs::write(&path, &current.1).unwrap();
        assert!(select(&root, &current, held, None, None, || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap().as_slice(), current.1.as_slice());
        absent(&root.child(critical_namespaces::Slot::Stage.name())).unwrap();
        absent(&root.child(PREVIOUS)).unwrap();
        assert!(root.child(governance::GOVERNANCE_SEED).is_file());
    }

    #[test]
    fn unobserved_stage_does_not_publish_a_predecessor() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let staged = root.child(critical_namespaces::Slot::Stage.name());
        let unexpected = held.claim.selected.clone();
        fs::write(&staged, &unexpected).unwrap();
        assert!(select(&root, &current, held, None, None, || Ok(())).is_err());
        require_named(&root, critical_namespaces::Slot::Current.name(), &current).unwrap();
        assert_eq!(fs::read(staged).unwrap().as_slice(), unexpected.as_slice());
        absent(&root.child(PREVIOUS)).unwrap();
        absent(&root.child(PREVIOUS_SCRATCH)).unwrap();
        absent(&root.child(CATALOG_SCRATCH)).unwrap();
    }

    #[test]
    fn foreign_scratch_cannot_select_an_existing_exact_stage() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let previous = publish(
            &root,
            PREVIOUS,
            PREVIOUS_SCRATCH,
            &held.claim.previous,
            None,
            || Ok(()),
        )
        .unwrap();
        let stage_name = critical_namespaces::Slot::Stage.name();
        let stage = publish(
            &root,
            stage_name,
            CATALOG_SCRATCH,
            &held.claim.selected,
            None,
            || Ok(()),
        )
        .unwrap();
        let scratch = root.child(CATALOG_SCRATCH);
        fs::write(&scratch, [0xff]).unwrap();
        assert!(select(
            &root,
            &current,
            held,
            Some(stage),
            Some(previous),
            || Ok(())
        )
        .is_err());
        require_named(&root, critical_namespaces::Slot::Current.name(), &current).unwrap();
        assert_eq!(fs::read(scratch).unwrap(), [0xff]);
        assert!(root.child(stage_name).is_file());
        assert!(root.child(governance::GOVERNANCE_SEED).is_file());
    }

    #[test]
    fn private_exact_prefix_is_covered_and_a_foreign_destination_is_never_replaced() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let scratch = root.child(PREVIOUS_SCRATCH);
        let previous = root.child(PREVIOUS);
        let expected = held.claim.previous.clone();
        fs::write(&scratch, &expected[..expected.len() / 2]).unwrap();
        let original_scratch = read(&scratch, expected.len()).unwrap().unwrap();
        fs::write(&previous, [0xff]).unwrap();
        assert_eq!(
            catcoms_storage::kept::publish_unjournaled(&original_scratch.0, &scratch, &previous)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&previous).unwrap(), [0xff]);
        require_named(&root, PREVIOUS_SCRATCH, &original_scratch).unwrap();
        let scratch_id = session_id(&original_scratch.0).unwrap();
        drop(original_scratch);
        fs::remove_file(&previous).unwrap();
        select(&root, &current, held, None, None, || Ok(())).unwrap();
        let selected = read(&previous, expected.len()).unwrap().unwrap();
        assert_eq!(scratch_id, session_id(&selected.0).unwrap());
        assert_eq!(selected.1, expected);
        absent(&scratch).unwrap();
    }

    #[test]
    fn recovery_retires_only_the_same_published_scratch_alias() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let previous = root.child(PREVIOUS);
        let scratch = root.child(PREVIOUS_SCRATCH);
        fs::write(&scratch, &held.claim.previous).unwrap();
        let source = read(&scratch, held.claim.previous.len()).unwrap().unwrap();
        catcoms_storage::kept::publish_unjournaled(&source.0, &scratch, &previous).unwrap();
        let original_id = session_id(&source.0).unwrap();
        drop(source);
        let predecessor = read(&previous, held.claim.previous.len()).unwrap().unwrap();
        select(&root, &current, held, None, Some(predecessor), || Ok(())).unwrap();
        absent(&scratch).unwrap();
        let saved = read(&previous, current.1.len()).unwrap().unwrap();
        assert_eq!(session_id(&saved.0).unwrap(), original_id);
        assert_eq!(saved.1, current.1);
    }

    #[test]
    fn cold_terminal_needs_exact_parent_even_after_retirement_of_the_claim() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let expected = held.claim.departure;
        let selected = select(&root, &current, held, None, None, || Ok(())).unwrap();
        let terminal = verify_terminal(&root, &KEY, &DOMAIN, &selected, |proof, _| {
            assert_eq!(proof, expected);
            Ok(())
        })
        .unwrap();
        assert_eq!(terminal, expected);

        // Reopening cannot adopt an equal-byte predecessor that was
        // substituted while the registry witness was being rechecked.
        let predecessor = root.child(PREVIOUS);
        assert!(verify_terminal(&root, &KEY, &DOMAIN, &selected, |_, _| {
            fs::rename(&predecessor, root.child("test-parked-predecessor")).unwrap();
            fs::write(&predecessor, &current.1).unwrap();
            Ok(())
        })
        .is_err());
        let unsealed = unseal(&KEY, &unframe(&current.1).unwrap()).unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(75);
        let resealed = frame(&seal(&KEY, &unsealed, &mut rng).unwrap());
        fs::write(&predecessor, resealed).unwrap();
        assert!(verify_terminal(&root, &KEY, &DOMAIN, &selected, |_, _| Ok(())).is_err());
        require_named(&root, critical_namespaces::Slot::Current.name(), &selected).unwrap();
    }

    #[test]
    fn foreign_private_prefix_refuses_before_retiring_the_original_claim_alias() {
        let Fixture {
            root,
            current,
            held,
            _directory,
        } = fixture();
        let carrier = root.child(governance::GOVERNANCE_SEED);
        let alias = root.child(CLAIM_SCRATCH);
        let previous = root.child(PREVIOUS_SCRATCH);
        fs::hard_link(&carrier, &alias).unwrap();
        fs::write(&previous, [0xff, 0x43]).unwrap();
        let original_claim = held.carrier.1.clone();

        assert!(select(&root, &current, held, None, None, || Ok(())).is_err());
        assert_eq!(
            fs::read(carrier).unwrap().as_slice(),
            original_claim.as_slice()
        );
        assert_eq!(
            fs::read(alias).unwrap().as_slice(),
            original_claim.as_slice()
        );
        assert_eq!(fs::read(previous).unwrap(), [0xff, 0x43]);
        require_named(&root, critical_namespaces::Slot::Current.name(), &current).unwrap();
        absent(&root.child(PREVIOUS)).unwrap();
        absent(&root.child(critical_namespaces::Slot::Stage.name())).unwrap();
    }
}
