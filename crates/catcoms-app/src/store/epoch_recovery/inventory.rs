//! Shared bounded discovery of recovery, owner journals and opt-in intents/registry epochs.
//!
//! A scan borrows the mounted store exclusively across steps. It never repairs, promotes or
//! removes a file. Bodies are authenticated one at a time and discarded; only bounded metadata
//! survives. The completed result is a point-in-time observation, not a continuing write lease.

use std::collections::BTreeMap;

use super::*;
use crate::store::epoch_budget::MAX_ACCOUNTED_RECORDS;
use crate::store::{epoch_draft_archive, epoch_intents, epoch_owner, EpochWrite};
use catcoms_wire::DocType;
pub(in crate::store) mod cache;

/// Local automatic-service rails, not replicated document acceptance rules.
pub(crate) const STUDIO_RECEIVE_COLD_BYTES: u64 = 256 * 1024;
const STUDIO_RECEIVE_READ_BYTES: u64 = 8 * 1024 * 1024;

/// Explicit file-family coverage, carried unchanged through cleanup, scan and completed result.
/// No variant includes blobs or future non-Studio/non-registry epoch snapshot families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpochInventoryCoverage {
    /// Compatibility mode: existing recovery-only APIs never inspect/delete owner journals.
    RecoveryOnly,
    /// Compatibility mode: recovery and owner journals only, under one store borrow.
    RecoveryAndOwnerReceipts,
    /// Explicit opt-in to local intent files as well; older APIs retain their narrower coverage.
    RecoveryOwnerReceiptsAndIntents,
    /// Also covers durable registry epochs; earlier modes keep their exact narrower coverage.
    RecoveryOwnerReceiptsIntentsAndRegistry,
    /// Five-family Studio metadata inventory; blobs remain a separate lifecycle.
    RecoveryOwnerReceiptsIntentsRegistryAndStudio,
}

impl EpochInventoryCoverage {
    pub(in crate::store) fn includes_intents(self) -> bool {
        matches!(
            self,
            Self::RecoveryOwnerReceiptsAndIntents
                | Self::RecoveryOwnerReceiptsIntentsAndRegistry
                | Self::RecoveryOwnerReceiptsIntentsRegistryAndStudio
        )
    }

    /// Whether a scan of this coverage reads `family`'s records. The one rule for it: the
    /// traversal ([`storage_name`]) and the memo's pruning ([`ServerStore::prune_inventory_cache`])
    /// both ask here, so a completed scan can never prune a family it did not read.
    ///
    /// Archives are gated with intents because they share the Intents accounting class. That is
    /// only safe while no coverage narrower than the full five-family scan installs a
    /// deletion-protection set: a narrower scan would omit archived CIDs from the known set and
    /// archived pixels would be reclaimed. Reference scans run at full coverage.
    pub(in crate::store) fn covers(self, family: EpochRecordKind) -> bool {
        match family {
            EpochRecordKind::Recovery => true,
            EpochRecordKind::OwnerReceipts => self != Self::RecoveryOnly,
            EpochRecordKind::Intents | EpochRecordKind::DraftArchive => self.includes_intents(),
            EpochRecordKind::Registry => matches!(
                self,
                Self::RecoveryOwnerReceiptsIntentsAndRegistry
                    | Self::RecoveryOwnerReceiptsIntentsRegistryAndStudio
            ),
            EpochRecordKind::Studio => self == Self::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
        }
    }
}

/// Physical record family; a digest alone must never identify a temporary's destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EpochRecordKind {
    /// Retained/staged recovery snapshots.
    Recovery,
    /// Owner-local pending and published receipt decisions.
    OwnerReceipts,
    /// Device-local replay instructions, never inbound peer submissions.
    Intents,
    /// Device-local preserved draft archives. A distinct physical family that shares the Intents
    /// accounting class; its contents are Agent 2's manual lifecycle and are not decoded here.
    DraftArchive,
    /// Checked registry document/gate/receipt restart units.
    Registry,
    /// Checked Index/art document/gate/receipt restart units.
    Studio,
}

impl EpochRecordKind {
    /// True for the families charged to `EpochIntentBudget` against `MAX_VAULT_INTENT_BYTES`.
    /// Physical identity is per variant; accounting is per class.
    pub(in crate::store) fn intent_class(self) -> bool {
        matches!(self, Self::Intents | Self::DraftArchive)
    }
    fn suffix(self) -> &'static str {
        match self {
            Self::Recovery => ".recovery",
            Self::OwnerReceipts => ".owner-receipts",
            Self::Intents => ".intents",
            Self::DraftArchive => ".draft-archive",
            Self::Registry => ".registry-epoch",
            Self::Studio => ".studio-epoch",
        }
    }
    fn domain(self) -> &'static [u8] {
        match self {
            Self::Recovery => RECORD_DOMAIN,
            Self::OwnerReceipts => epoch_owner::RECORD_DOMAIN,
            Self::Intents => epoch_intents::RECORD_DOMAIN,
            Self::DraftArchive => epoch_draft_archive::RECORD_DOMAIN,
            Self::Registry => super::super::epoch_registry::RECORD_DOMAIN,
            Self::Studio => super::super::epoch_studio::RECORD_DOMAIN,
        }
    }
    fn scope(self, server: u64, document: &LogicalDocument) -> Result<Vec<u8>, AppError> {
        match self {
            Self::Recovery => scope_bytes(server, document),
            Self::OwnerReceipts => epoch_owner::scope_bytes(server, document),
            Self::Intents => epoch_intents::scope_bytes(server, document),
            Self::DraftArchive => epoch_draft_archive::scope_bytes(server, document),
            Self::Registry => super::super::epoch_registry::scope_bytes(server, document),
            Self::Studio => super::super::epoch_studio::scope_bytes(server, document),
        }
    }
    fn sealed_cap(self) -> usize {
        match self {
            Self::Recovery => MAX_SEALED_BYTES,
            Self::OwnerReceipts => epoch_owner::MAX_SEALED_BYTES,
            Self::Intents => epoch_intents::MAX_SEALED_BYTES,
            Self::DraftArchive => epoch_draft_archive::MAX_DRAFT_ARCHIVE_SEALED_BYTES,
            Self::Registry => super::super::epoch_registry::MAX_SEALED_BYTES,
            Self::Studio => super::super::epoch_studio::MAX_SEALED_BYTES,
        }
    }
    /// A cheap precheck bound that no canonical scope of this family can exceed.
    ///
    /// Every family frames the same document fields, so only the length-prefixed domain differs
    /// between them. A single constant sized for Recovery's 31-byte domain therefore refused any
    /// family with a longer one at the maximum document shape; `DraftArchive`'s 36-byte domain is
    /// the first to have one, and a legal 506-byte archive scope was rejected outright (B-001).
    ///
    /// This is an upper bound, not each family's exact maximum: Registry and Studio additionally
    /// pin their logical key to 32 and 16 bytes, so their real maxima are well below it. Being
    /// loose there costs nothing, because `decode_record_scope` re-derives the canonical scope for
    /// the family and compares it byte for byte. Being *tight* is what must never happen, and
    /// `no_family_can_encode_a_scope_its_own_bound_refuses` proves it against real encodings.
    fn scope_cap(self) -> usize {
        MAX_SCOPE_DOCUMENT_BYTES + 4 + self.domain().len()
    }
}

/// The scope fields after the domain, at the largest shape `LogicalDocument::new` admits: the
/// numeric mount, the length-prefixed group id at 256 bytes, the document type tag, and the
/// length-prefixed logical key at 192 bytes.
const MAX_SCOPE_DOCUMENT_BYTES: usize = 8 + 4 + 256 + 2 + 4 + 192;

// Count ignored legacy names too: a flat directory with hostile clutter must not make one step
// scan indefinitely. These are local discovery rails, not replicated admission rules.
pub(super) const MAX_DIRECTORY_ENTRIES: usize = 2 * MAX_ACCOUNTED_RECORDS;
pub(super) const ENTRIES_PER_STEP: usize = 64;
// One authenticated body per step; its byte ceiling is the addressed reader's existing cap.
// This also bounds aggregate authentication work, independently of caller scheduling.
const MAX_AUTHENTICATED_BYTES: u64 = MAX_ACCOUNTED_RECORDS as u64 * MAX_SEALED_BYTES as u64;

/// Counts only. Progress is not evidence that an incomplete inventory is safe to spend against.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EpochStorageScanProgress {
    /// Includes entries outside this scan's coverage skipped during traversal.
    pub visited_entries: usize,
    /// Successfully authenticated canonical recovery final records (never owner journals).
    pub recovery_records: usize,
    /// Successfully authenticated owner journals; always zero in recovery-only mode.
    pub owner_receipt_records: usize,
    /// Authenticated local intent ledgers; zero unless coverage explicitly includes intents.
    pub intent_records: usize,
    /// Authenticated preserved draft archives; gated by the same coverage as intents.
    pub draft_archive_records: usize,
    /// Authenticated checked registry epochs; zero unless coverage explicitly includes them.
    pub registry_records: usize,
    /// Checked Studio epoch files; zero unless explicitly included by coverage.
    pub studio_records: usize,
    /// Canonically named staging siblings, including empty or partial files.
    pub orphan_files: usize,
    /// Physical ciphertext bytes read and authenticated (no orphan bodies are read).
    pub authenticated_bytes: u64,
    /// Successfully authenticated history records whose exact prior validation was reused.
    pub reused_records: usize,
    /// Physical bytes charged to fresh record parsing/validation (including non-history families).
    pub uncached_bytes: u64,
    /// True only after reaching directory EOF without any error or exhausted rail.
    pub complete: bool,
}

/// Authenticated attribution and physical accounting for one final record in this scan's coverage.
pub struct EpochStorageInventoryEntry {
    /// The authenticated physical namespace, not inferred from a matching digest alone.
    pub kind: EpochRecordKind,
    /// Local server mount id inside the authenticated record.
    pub server: u64,
    /// Full group/type/key scope inside that record, independent of the current server registry.
    pub document: LogicalDocument,
    /// Exact observed physical footprint, including vault framing and staged-slot bytes.
    pub record: StorageRecord,
    /// Structural facts that only an authenticated Intents body can supply. Kept together so a
    /// consumer cannot accidentally combine provenance from one record with accounting from
    /// another. These facts describe local persisted bytes; they mint no source, tenure, replay
    /// permit or signing authority.
    intent: Option<EpochIntentInventoryFacts>,
}

/// The bounded facts lifecycle accounting needs from an authenticated Intents record.
///
/// Absence of `provenance` means the intent ledger has no overlay branch. `charged_bytes` is the
/// physical sealed-file length already charged to the inventory, not a payload-size estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpochIntentInventoryFacts {
    provenance: Option<catcoms_replication::studio::StudioOverlayProvenance>,
    charged_bytes: u64,
}

impl EpochIntentInventoryFacts {
    /// The live branch's persisted provenance, or `None` when this ledger has no overlay branch.
    pub fn provenance(self) -> Option<catcoms_replication::studio::StudioOverlayProvenance> {
        self.provenance
    }

    /// Exact physical bytes charged for the authenticated sealed Intents file.
    pub fn charged_bytes(self) -> u64 {
        self.charged_bytes
    }
}

impl EpochStorageInventoryEntry {
    /// Authenticated structural facts for an Intents record, and `None` for every other family.
    /// This is observation for quota/classification only, never authorization to mutate state.
    pub fn intent_facts(&self) -> Option<EpochIntentInventoryFacts> {
        self.intent
    }
}

impl std::fmt::Debug for EpochStorageInventoryEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochStorageInventoryEntry")
            .field("kind", &self.kind)
            .field("footprint", &self.record.footprint)
            .finish_non_exhaustive()
    }
}

/// Observed staging metadata. Neither the filename nor the bytes authorize a promotion/deletion.
pub struct EpochStorageOrphan {
    name: String,
    destination: (EpochRecordKind, [u8; 32]),
    bytes: u64,
}

impl EpochStorageOrphan {
    /// Namespace whose canonical staging name was observed; this does not prove ownership.
    pub fn kind(&self) -> EpochRecordKind {
        self.destination.0
    }
    /// Canonical basename, never an arbitrary path. A future cleanup operation must revalidate
    /// the actual file under exclusive store access, not act on a stale inventory result alone.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Physical length; zero is a real entry, not absence.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl std::fmt::Debug for EpochStorageOrphan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochStorageOrphan")
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

/// Complete discovery of only the families named by `coverage()`. Other P1 files, blobs and
/// legacy server snapshots are NOT inventoried here. Releasing the scan can make this view stale.
/// It deliberately has no public constructor, including `Default`; completion requires scan EOF.
///
/// ```compile_fail
/// use catcoms_app::store::EpochStorageInventory;
/// let unverified_empty = EpochStorageInventory::default();
/// ```
pub struct EpochStorageInventory {
    pub(in crate::store) intent_generation: std::sync::Arc<()>,
    pub(in crate::store) studio_generation: std::sync::Arc<()>,
    /// The `inventory_generation` this inventory was finished under (C-3 runtime design, S-2).
    /// A budget mint compares it with the store's, so an inventory issued before a five-family
    /// write cannot mint after it, even when the finish and the mint fall in different visits.
    pub(in crate::store) inventory_generation: std::sync::Arc<()>,
    coverage: EpochInventoryCoverage,
    records: BTreeMap<(EpochRecordKind, [u8; 32]), EpochStorageInventoryEntry>,
    orphans: BTreeMap<String, EpochStorageOrphan>,
}

impl std::fmt::Debug for EpochStorageInventory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochStorageInventory")
            .field("coverage", &self.coverage)
            .field("records", &self.records.len())
            .field("orphans", &self.orphans.len())
            .field("unresolved_orphans", &self.unresolved_orphans())
            .finish_non_exhaustive()
    }
}

impl EpochStorageInventory {
    fn empty(
        coverage: EpochInventoryCoverage,
        intent_generation: std::sync::Arc<()>,
        inventory_generation: std::sync::Arc<()>,
    ) -> Self {
        Self {
            intent_generation,
            studio_generation: std::sync::Arc::new(()),
            inventory_generation,
            coverage,
            records: BTreeMap::new(),
            orphans: BTreeMap::new(),
        }
    }

    /// Exact families inventoried. This is not a complete-P1-storage attestation.
    pub fn coverage(&self) -> EpochInventoryCoverage {
        self.coverage
    }

    /// Authenticated final entries in namespace/storage-key order. No content or receipt bodies.
    pub fn records(&self) -> impl ExactSizeIterator<Item = &EpochStorageInventoryEntry> {
        self.records.values()
    }

    /// Staging metadata in deterministic basename order, including unresolved ownership.
    pub fn orphans(&self) -> impl ExactSizeIterator<Item = &EpochStorageOrphan> {
        self.orphans.values()
    }

    /// An empty/partial temporary may precede its destination's first successful publication.
    /// Without an authenticated final record we cannot assign that file to any server safely.
    pub fn unresolved_orphans(&self) -> usize {
        self.orphans
            .values()
            .filter(|orphan| !self.records.contains_key(&orphan.destination))
            .count()
    }

    /// Inputs from the reported coverage for a future complete server inventory. Refuses if ANY orphan
    /// is unresolved: an unknown file might belong to this server, even when others do not.
    /// Recovery/owner temporaries charge settlement scratch; intent/registry temporaries charge
    /// content conservatively (the latter might be peer ingress, never inferred from opaque bytes).
    /// This does not construct a budget: callers must still inventory every other managed type
    /// and exclude writes across composition. Multiple documents' orphans can pin conflicting
    /// reserves; cleanup must resolve that, never pretend the temporary bytes are absent.
    pub fn records_for_server(
        &self,
        server: u64,
        group: &[u8],
    ) -> Result<Vec<StorageRecord>, AppError> {
        self.records_for_scopes(server, group, false)
    }

    /// Native Studio records bind visibility to one admission. All prior admissions
    /// of the same MLS group still consume that group's physical storage allowance.
    pub(crate) fn studio_records_for_group(
        &self,
        server: u64,
        group: &[u8],
    ) -> Result<Vec<StorageRecord>, AppError> {
        self.records_for_scopes(server, group, true)
    }

    fn records_for_scopes(
        &self,
        server: u64,
        group: &[u8],
        include_prior: bool,
    ) -> Result<Vec<StorageRecord>, AppError> {
        StorageScope::new(server, group).map_err(invalid)?;
        if self.unresolved_orphans() != 0 {
            return Err(invalid("unresolved epoch staging ownership"));
        }
        let belongs = |entry: &EpochStorageInventoryEntry| {
            (include_prior || entry.server == server) && entry.document.server_id == group
        };
        let mut result: Vec<_> = self
            .records
            .values()
            .filter(|e| belongs(e))
            .map(|e| e.record)
            .collect();
        for orphan in self.orphans.values() {
            let entry = &self.records[&orphan.destination];
            if belongs(entry) {
                let mut e = Encoder::new();
                // Preserve recovery temporary ids. Owner names use a separate domain and the
                // full basename, so identical textual digests cannot alias across namespaces.
                e.put_bytes(match orphan.kind() {
                    EpochRecordKind::Recovery => {
                        b"catcoms/epoch-recovery-temp-inventory/v1".as_slice()
                    }
                    EpochRecordKind::OwnerReceipts => {
                        b"catcoms/epoch-owner-temp-inventory/v1".as_slice()
                    }
                    EpochRecordKind::Intents => {
                        b"catcoms/epoch-intent-temp-inventory/v1".as_slice()
                    }
                    EpochRecordKind::DraftArchive => {
                        b"catcoms/epoch-draft-archive-temp-inventory/v1".as_slice()
                    }
                    EpochRecordKind::Registry => {
                        b"catcoms/epoch-registry-temp-inventory/v1".as_slice()
                    }
                    EpochRecordKind::Studio => b"catcoms/epoch-studio-temp-inventory/v1".as_slice(),
                })
                .expect("constant fits");
                e.put_bytes(orphan.name.as_bytes())
                    .expect("bounded basename fits");
                result.push(StorageRecord {
                    id: *blake3::hash(&e.finish()).as_bytes(),
                    document: entry.record.document,
                    // An opaque registry attempt might be peer ingress, not receipt settlement.
                    // Conservatively charge content until explicit cleanup; never parse or promote
                    // a temporary to guess which allowance it should consume.
                    footprint: if matches!(
                        orphan.kind(),
                        EpochRecordKind::Intents
                            | EpochRecordKind::DraftArchive
                            | EpochRecordKind::Registry
                            | EpochRecordKind::Studio
                    ) {
                        Footprint {
                            content: orphan.bytes,
                            ..Footprint::default()
                        }
                    } else {
                        Footprint {
                            settlement: orphan.bytes,
                            ..Footprint::default()
                        }
                    },
                });
            }
        }
        Ok(result)
    }
}

/// Exclusive, incrementally scheduled inventory job. Dropping it cancels discovery; neither
/// cancellation nor error exposes a partial inventory. Only mount-local validation metadata
/// may be memoized; no durable store mutation is performed.
/// C-3's resumable inventory cursor: everything a scan needs except custody of the store.
///
/// The store is supplied per call rather than borrowed for the cursor's life, which is what
/// lets a scan be parked between visits. Holding `&mut ServerStore` across every step is what
/// made the previous scanner single-visit by construction.
///
/// `generation` is the `inventory_generation` observed when the scan began. Under I-4 that token
/// rotates before any five-family mutation's first possible I/O, so a cursor whose captured
/// value no longer matches the store's has been overtaken by a write it did not see, and must
/// refuse rather than continue or issue an inventory. Over-rotation costs a rescan;
/// under-rotation is the only unsafe direction, which is why the check is equality on the
/// allocation identity rather than a counter comparison.
pub struct EpochStorageCursor {
    directory: fs::ReadDir,
    inventory: EpochStorageInventory,
    progress: EpochStorageScanProgress,
    failed: bool,
    entry_limit: usize,
    record_limit: usize,
    byte_limit: u64,
    cold_byte_limit: Option<u64>,
    references: Option<CreativeReferenceScan>,
    generation: std::sync::Arc<()>,
    /// This cursor's own identity, so a detached validation cannot be installed into a
    /// different cursor that happens to be scanning the same record.
    identity: std::sync::Arc<()>,
    /// The physical mount. A result produced before a reopen must not be installed after one.
    mount: std::sync::Arc<()>,
    /// At most one, which is the existing one-body-per-step rail rather than a new bound.
    parked: Option<ParkedEpochRecord>,
    /// The record whose detached validation is outstanding: parked and not yet installed,
    /// whether or not the caller has taken the body yet.
    ///
    /// Stepping is refused while this is set. Without it, a caller could take a parked body,
    /// drop it, and keep scanning - and the record would be missing from the resulting inventory
    /// with nothing having failed. An inventory that silently omits a record is worse than one
    /// that refuses, because a budget built from it looks usable.
    awaiting: Option<(EpochRecordKind, [u8; 32])>,
    /// Only restartable jobs need to retain progress-credit keys. Bare cursors and synchronous
    /// scans still populate the memo, but do not accumulate a second per-record collection that
    /// no caller can consume (review of MEDIUM-3, LOW-4).
    track_warms: bool,
    /// The records this cursor found cold and memoized itself: a fresh inline validation, an
    /// installed detached one, or a detached result refused because a write overtook it. Not a
    /// hit, which was warm already, and not a writer's warm, which never passes through a cursor.
    /// This is what makes an overtaken attempt progress rather than waste (C-3 runtime 15.8,
    /// MEDIUM-3): the next cursor finds these records warm. Each key at most once, since a
    /// traversal reads a record once.
    warmed: Vec<(EpochRecordKind, [u8; 32])>,
}

/// A record whose authenticated plaintext has been read, but whose typed validation the cursor
/// would not run inside the visit's remaining budget.
///
/// Parking is a scheduling decision, not a weakening of any rail: the body was already read
/// under the byte and cold-byte limits, the family cap was already applied, and a genuine
/// size-limit violation still refuses rather than parks.
///
/// The four bindings are what make installing the result safe. Cursor identity stops a
/// validation being installed into a different scan; the mount stops one surviving a reopen;
/// the record id stops it being installed against a different entry; and the generation stops
/// it being installed after a write it never saw. All four are rechecked at install.
pub struct ParkedEpochRecord {
    identity: std::sync::Arc<()>,
    mount: std::sync::Arc<()>,
    generation: std::sync::Arc<()>,
    key: (EpochRecordKind, [u8; 32]),
    plain: Zeroizing<Vec<u8>>,
    server: u64,
    document: LogicalDocument,
    size: u64,
    digest: blake3::Hash,
    references: bool,
}

/// A detached validation's result, still carrying the bindings of the cursor that parked it.
pub struct ValidatedEpochRecord {
    identity: std::sync::Arc<()>,
    mount: std::sync::Arc<()>,
    generation: std::sync::Arc<()>,
    key: (EpochRecordKind, [u8; 32]),
    server: u64,
    document: LogicalDocument,
    size: u64,
    digest: blake3::Hash,
    body: ValidatedRecordBody,
}

impl ParkedEpochRecord {
    /// The detached stage. Runs the same pure validation the inline path runs, with no store, no
    /// device key and no MLS secret, so it needs no custody and can happen in another visit.
    pub fn validate(self) -> Result<ValidatedEpochRecord, AppError> {
        let body = self.run()?;
        Ok(ValidatedEpochRecord {
            identity: self.identity,
            mount: self.mount,
            generation: self.generation,
            key: self.key,
            server: self.server,
            document: self.document,
            size: self.size,
            digest: self.digest,
            body,
        })
    }

    /// The validation itself, borrowing rather than consuming.
    ///
    /// Split out so [`Self::validate`] and the design 13.7 measurement cannot drift apart. A
    /// measurement that timed its own copy of this would stop measuring the production path the
    /// first time one of them changed, and nothing would say so.
    fn run(&self) -> Result<ValidatedRecordBody, AppError> {
        // The scope is the first field of the authenticated plaintext; re-deriving it is a slice
        // read, not a second validation, and keeps the parked body a single owned buffer.
        let mut decoder = Decoder::new(&self.plain);
        let scope = decoder.get_bytes().map_err(invalid)?;
        validate_record_body(
            self.key.0,
            &self.plain,
            scope,
            self.server,
            &self.document,
            self.size,
            self.references,
        )
    }
}

#[cfg(test)]
impl ParkedEpochRecord {
    /// The three facts `validation_fits` classifies on, for a measurement that has to group its
    /// results by them. The cursor reads its own fields directly and needs no accessor.
    pub(in crate::store) fn classification(&self) -> (EpochRecordKind, u64, bool) {
        (self.key.0, self.size, self.references)
    }

    /// Run the detached validation again, without consuming the record.
    ///
    /// [`Self::validate`] takes `self`, which is right for production: a parked body is validated
    /// once and installed. Design 13.7 needs its *cost*, and the only clock available has
    /// millisecond resolution - `scripts/check-no-ambient.sh` forbids direct OS clock reads everywhere
    /// under `crates/`, test code included. One record's validation can round to zero against
    /// that, so the measurement times a batch of repetitions and divides, which needs an input it
    /// can run more than once.
    pub(in crate::store) fn revalidate(&self) -> Result<(), AppError> {
        self.run().map(|_| ())
    }
}

impl std::fmt::Debug for ParkedEpochRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // No plaintext, no record identifier, no document.
        f.debug_struct("ParkedEpochRecord")
            .field("family", &self.key.0)
            .field("bytes", &self.size)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ValidatedEpochRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedEpochRecord")
            .field("family", &self.key.0)
            .field("bytes", &self.size)
            .finish_non_exhaustive()
    }
}

/// A cursor plus custody of the store, for callers that complete a scan in one visit and so do
/// not need to park it. Every method delegates to the cursor; there is one implementation.
pub struct EpochStorageScan<'a> {
    store: &'a mut ServerStore,
    cursor: EpochStorageCursor,
}

/// At most one requirement or match per already-counted authenticated record. Full scopes
/// retain numeric server, group, type and logical key; targets additionally bind the channel.
/// Bodies are still read only once, and directory order cannot change dependency resolution.
struct CreativeReferenceScan {
    generation: std::sync::Arc<()>,
    refs: super::super::creative_references::CreativeReferences,
    required: BTreeMap<(u64, LogicalDocument), catcoms_replication::studio::StudioTarget>,
    metadata: BTreeMap<(u64, LogicalDocument), catcoms_replication::studio::StudioTarget>,
}

impl CreativeReferenceScan {
    fn check_dependencies(&self) -> Result<(), AppError> {
        for (scope, target) in &self.required {
            if self.metadata.get(scope) != Some(target) {
                return Err(invalid(
                    "reference scan required handoff metadata missing or mismatched",
                ));
            }
        }
        Ok(())
    }
}

impl std::fmt::Debug for EpochStorageScan<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochStorageScan")
            .field("progress", &self.cursor.progress)
            .field("failed", &self.cursor.failed)
            .finish_non_exhaustive()
    }
}

/// Same omissions as the scan's: no vault paths, no record identifiers, and not the captured
/// generation, which is an allocation identity and means nothing outside this process.
impl std::fmt::Debug for EpochStorageCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochStorageCursor")
            .field("coverage", &self.inventory.coverage)
            .field("progress", &self.progress)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl ServerStore {
    /// Begin a nonrecursive scan of the reserved recovery filename family. The exclusive borrow
    /// lasts across ALL steps, excluding conforming writers; the mount lock excludes a second app
    /// process. A malicious local process replacing directories concurrently is out of scope.
    pub fn scan_epoch_recovery(&mut self) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files(EpochInventoryCoverage::RecoveryOnly)
    }

    /// Discover recovery files AND owner journals under one uninterrupted exclusive borrow.
    /// Other record families still need integration before this can bootstrap a production budget.
    pub fn scan_epoch_storage(&mut self) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files(EpochInventoryCoverage::RecoveryAndOwnerReceipts)
    }

    /// Explicit three-family inventory; required to bootstrap/reconcile the vault intent cap.
    /// Still excludes epoch snapshots and other unimplemented P1 file families.
    pub fn scan_epoch_storage_with_intents(&mut self) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files(EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents)
    }

    /// Four-family inventory, including checked registry epochs. Still not all P1/app storage.
    pub fn scan_epoch_storage_with_registry(&mut self) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files(EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsAndRegistry)
    }

    /// All currently implemented P1 metadata families, including Studio. Earlier APIs keep
    /// their exact coverage and cannot bootstrap a Studio write budget. Does not include blobs.
    pub fn scan_epoch_storage_with_studio(&mut self) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files(EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio)
    }

    /// Conservative initial background-service rail, not a document acceptance or convergence
    /// rule. Reuse the SAME authenticated inventory, with lower limits checked before record
    /// reads/reconstruction. Previously verified history gets a larger bounded authentication
    /// allowance, not permission to reconstruct a cold large source. Explicit Save is unchanged.
    pub(crate) fn scan_studio_receive_inventory(
        &mut self,
    ) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files_with(EpochInventoryProfile::receive())
    }

    pub(in crate::store) fn scan_epoch_files(
        &mut self,
        coverage: EpochInventoryCoverage,
    ) -> Result<EpochStorageScan<'_>, AppError> {
        self.scan_epoch_files_with(EpochInventoryProfile::full(coverage))
    }

    /// Every scan's one constructor: the profile's coverage and limits are applied here, before
    /// the first entry is read, so no path can start a scan under limits it did not choose.
    pub(in crate::store) fn scan_epoch_files_with(
        &mut self,
        profile: EpochInventoryProfile,
    ) -> Result<EpochStorageScan<'_>, AppError> {
        let coverage = profile.coverage;
        // Every token is captured before the directory is touched. On Windows `read_dir` already
        // reads the first entry (`FindFirstFileExW`), so a capture after it would not cover that
        // read (I-4 audit L-1). Custody excludes writers here today; the order is what keeps the
        // comment below true without that.
        let generation = self.inventory_generation.clone();
        let intent_generation = self.intent_generation.clone();
        let studio_generation = self.studio_generation.clone();
        let path = self.dir.join("servers");
        let metadata = fs::symlink_metadata(&path).map_err(|e| AppError::Io(e.to_string()))?;
        if !metadata.is_dir() || is_link(&metadata) {
            return Err(invalid(
                "epoch storage inventory parent is not a regular directory",
            ));
        }
        let directory = fs::read_dir(path).map_err(|e| AppError::Io(e.to_string()))?;
        // A fresh token that matches nothing: only `finish_with` stamps the real one, so an
        // inventory issued by any other path, present or future, cannot mint a budget.
        let mut inventory =
            EpochStorageInventory::empty(coverage, intent_generation, std::sync::Arc::new(()));
        inventory.studio_generation = studio_generation;
        Ok(EpochStorageScan {
            cursor: EpochStorageCursor {
                directory,
                inventory,
                progress: EpochStorageScanProgress::default(),
                failed: false,
                entry_limit: profile.entry_limit,
                record_limit: profile.record_limit,
                byte_limit: profile.byte_limit,
                cold_byte_limit: profile.cold_byte_limit,
                references: None,
                // Captured before the directory was opened, so any mutation concurrent with even
                // the earliest part of this scan invalidates it.
                generation,
                identity: std::sync::Arc::new(()),
                mount: self.registry_mount(),
                parked: None,
                awaiting: None,
                track_warms: false,
                warmed: Vec::new(),
            },
            store: self,
        })
    }

    /// Begin a scan that can be parked between visits. The cursor owns its progress; custody of
    /// the store is taken again by each `step_epoch_storage_scan` call and released on return.
    pub fn begin_epoch_storage_scan(
        &mut self,
        coverage: EpochInventoryCoverage,
    ) -> Result<EpochStorageCursor, AppError> {
        self.begin_epoch_storage_scan_with(EpochInventoryProfile::full(coverage))
    }

    /// [`Self::begin_epoch_storage_scan`] under an explicit profile.
    pub fn begin_epoch_storage_scan_with(
        &mut self,
        profile: EpochInventoryProfile,
    ) -> Result<EpochStorageCursor, AppError> {
        Ok(self.scan_epoch_files_with(profile)?.cursor)
    }

    /// Resume a parked cursor. Invalidation is checked **before** any traversal or record work,
    /// so an overtaken cursor costs nothing to reject.
    ///
    /// `budget` bounds continuous custody. With `None` the cursor never parks, which is right
    /// for a caller that holds the store for the whole scan anyway and could not use a parked
    /// body if it got one. With `Some`, a record whose validation cannot be conservatively
    /// bounded within what remains is parked instead of run: take it with
    /// [`Self::take_parked_record`], validate it detached, and install it before stepping again.
    ///
    /// The deadline is checked between entry-processing units, with a one-entry minimum for a
    /// nonzero step allowance; individual entry work is not preempted. A visit that begins
    /// already past its deadline therefore still processes one entry, and a visit can overrun
    /// its budget by the cost of whichever entry was in flight when it expired. Callers that
    /// need a hard ceiling must bound `steps` as well.
    pub fn step_epoch_storage_scan(
        &mut self,
        cursor: &mut EpochStorageCursor,
        steps: usize,
        budget: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochStorageScanProgress, AppError> {
        cursor
            .step_with(self, steps, budget)
            .map_err(CursorFailure::into_error)
    }

    /// Begin a commit attempt's inventory work, with its own restart budget.
    ///
    /// Prefer this over driving a bare cursor: it is what keeps an overtaken scan from either
    /// failing the commit outright or restarting forever.
    ///
    /// **Vault-wide limits, not the background rail.** A background owner converting to the job
    /// API must use [`Self::begin_epoch_inventory_job_with`] with `EpochInventoryProfile::receive()`,
    /// or it widens silently from 64 records to the vault-wide 65,536.
    pub fn begin_epoch_inventory_job(
        &mut self,
        coverage: EpochInventoryCoverage,
    ) -> Result<EpochInventoryJob, AppError> {
        self.begin_epoch_inventory_job_with(EpochInventoryProfile::full(coverage))
    }

    /// [`Self::begin_epoch_inventory_job`] under an explicit profile, which every restart of the
    /// job reuses.
    pub fn begin_epoch_inventory_job_with(
        &mut self,
        profile: EpochInventoryProfile,
    ) -> Result<EpochInventoryJob, AppError> {
        Ok(EpochInventoryJob {
            cursor: self.begin_epoch_inventory_job_cursor(profile)?,
            profile,
            restarts: 0,
            credited: std::collections::BTreeSet::new(),
            progress_restarts: 0,
        })
    }

    /// Start the cursor owned by a restartable job. Bare cursors deliberately do not collect
    /// progress-credit keys; only a job has the bounded credit set and restart rule that use them.
    fn begin_epoch_inventory_job_cursor(
        &mut self,
        profile: EpochInventoryProfile,
    ) -> Result<EpochStorageCursor, AppError> {
        let mut cursor = self.begin_epoch_storage_scan_with(profile)?;
        cursor.track_warms = true;
        Ok(cursor)
    }

    /// Step an inventory job, absorbing an invalidation into a restart while the budget allows.
    ///
    /// Keep its outcome mapping in sync with `step_job_until`, the absolute-deadline form. They
    /// are separate on purpose: routing this through that one would add a clock read before the
    /// readiness checks and shift every deadline the `SteppingClock` tests pin.
    pub fn step_epoch_inventory_job(
        &mut self,
        job: &mut EpochInventoryJob,
        steps: usize,
        budget: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochInventoryStep, AppError> {
        match job.cursor.step_with(self, steps, budget) {
            Ok(progress) => Ok(if job.cursor.parked.is_some() {
                EpochInventoryStep::Parked
            } else {
                EpochInventoryStep::Stepped(progress)
            }),
            Err(CursorFailure::Invalidated(_)) => self.restart_job(job),
            Err(other) => Err(other.into_error()),
        }
    }

    /// Take the record this job's cursor parked.
    pub fn take_parked_job_record(&self, job: &mut EpochInventoryJob) -> Option<ParkedEpochRecord> {
        job.cursor.parked.take()
    }

    /// Install a detached validation into this job's cursor. An invalidation here is absorbed
    /// as a restart like any other: a write landing while a validation ran detached is the
    /// expected case, not an error the caller should have to classify.
    pub fn install_validated_job_record(
        &mut self,
        job: &mut EpochInventoryJob,
        validated: ValidatedEpochRecord,
    ) -> Result<EpochInventoryStep, AppError> {
        match job.cursor.install_validated(self, validated) {
            Ok(()) => Ok(EpochInventoryStep::Stepped(job.cursor.progress)),
            Err(CursorFailure::Invalidated(_)) => self.restart_job(job),
            Err(other) => Err(other.into_error()),
        }
    }

    /// Memoize a detached result that its job is about to throw away (C-3 runtime design 14.3).
    ///
    /// **Test-only.** Step 2's runtime memoizes through
    /// [`Self::restart_epoch_inventory_job_uncharged`], which takes the pending result itself so
    /// the discard path cannot skip the memo. This entry point keeps the memo's own rules testable
    /// in isolation: the result is checked against the cursor it came from (its scan identity, its
    /// mount, and the record it is awaiting) and against this store's current mount, and anything
    /// else warms nothing. A result installed through [`Self::install_validated_job_record`] needs
    /// no call; its own refusal warms the cache the same way.
    ///
    /// Every family's result is memoized (C-3 runtime 15.2), with an Intents record's inventory
    /// facts, and never over an entry already present for that record. Returns whether the cache
    /// was warmed.
    #[cfg(test)]
    pub(crate) fn memoize_overtaken_inventory_result(
        &mut self,
        job: &mut EpochInventoryJob,
        validated: &ValidatedEpochRecord,
    ) -> bool {
        job.cursor.memoize_refused(self, validated)
    }

    /// Make every budgeted fresh validation detach, for a test whose subject is the detached
    /// stage. It stays set for the store's life, so every cursor a job restarts into keeps it.
    ///
    /// Such a test should also assert that something parked, because a test that stops
    /// exercising the detached path can keep passing for other reasons.
    #[cfg(test)]
    pub(crate) fn detach_every_validation_for_test(&mut self) {
        self.detach_every_validation = true;
    }

    /// Whether [`Self::detach_every_validation_for_test`] is in force. Always false outside tests.
    fn detaches_every_validation(&self) -> bool {
        #[cfg(test)]
        {
            self.detach_every_validation
        }
        #[cfg(not(test))]
        {
            false
        }
    }

    /// Finish, or restart once more, or report that the vault will not hold still.
    pub fn finish_epoch_inventory_job(
        &mut self,
        job: EpochInventoryJob,
    ) -> Result<EpochInventoryOutcome, AppError> {
        // Destructured rather than moved out of a still-live job, so the success path opens no
        // directory it does not need. Replacing the cursor in place cost a `read_dir` on every
        // finish, and could turn a completed scan into an error if that open happened to fail.
        let EpochInventoryJob {
            mut cursor,
            profile,
            mut restarts,
            mut credited,
            mut progress_restarts,
        } = job;
        // Taken before `finish_with` consumes the cursor, for the restart decision below.
        let warmed = std::mem::take(&mut cursor.warmed);
        match cursor.finish_with(self) {
            Ok(inventory) => {
                self.prune_inventory_cache(&inventory);
                Ok(EpochInventoryOutcome::Complete(Box::new(inventory)))
            }
            Err(CursorFailure::Invalidated(_)) => {
                if !excused_as_progress(&mut credited, &mut progress_restarts, warmed) {
                    if restarts >= MAX_INVENTORY_RESTARTS {
                        return Ok(EpochInventoryOutcome::Unstable);
                    }
                    restarts += 1;
                }
                Ok(EpochInventoryOutcome::Restarted(Box::new(
                    EpochInventoryJob {
                        cursor: self.begin_epoch_inventory_job_cursor(profile)?,
                        profile,
                        restarts,
                        credited,
                        progress_restarts,
                    },
                )))
            }
            Err(other) => Err(other.into_error()),
        }
    }

    /// Replace an overtaken cursor, or report the budget spent. The restart is charged unless the
    /// overtaken attempt warmed a record not yet credited (C-3 runtime 15.8, MEDIUM-3).
    fn restart_job(&mut self, job: &mut EpochInventoryJob) -> Result<EpochInventoryStep, AppError> {
        let warmed = std::mem::take(&mut job.cursor.warmed);
        if !excused_as_progress(&mut job.credited, &mut job.progress_restarts, warmed) {
            if job.restarts >= MAX_INVENTORY_RESTARTS {
                return Ok(EpochInventoryStep::Unstable);
            }
            job.restarts += 1;
        }
        job.cursor = self.begin_epoch_inventory_job_cursor(job.profile)?;
        Ok(EpochInventoryStep::Restarted)
    }

    /// Sync an unchanged Intents record, unless this mount already made it durable and has
    /// written no five-family file since (I-4 audit M-3).
    ///
    /// For a path on a read-only route, such as the publication check every page serve of a
    /// completed handoff makes. The sync itself must stay a mutation for inventory purposes
    /// (it rotates the token, I-4), but once a cursor spans visits every rotation costs it a
    /// restart, so repeating an already-made sync on each serve let a polling peer keep any job
    /// from finishing. A skipped sync does no I/O at all, so there is nothing to rotate for.
    pub(in crate::store) fn sync_intent_unless_durable(
        &mut self,
        path: &Path,
        bytes: u64,
    ) -> Result<(), AppError> {
        if self
            .repeat_syncs
            .is_durable(path, bytes, &self.inventory_generation)
        {
            return Ok(());
        }
        // These two lines must stay adjacent: carrying entries from `before` to the new token is
        // sound only because this flush is the one five-family operation between them.
        let before = self.inventory_generation.clone();
        self.epoch_mutation_guard().sync_intent(path, bytes)?;
        // Noted only after success: a failed sync proves nothing, and since its guard already
        // rotated the token, nothing noted earlier is carried past it either.
        self.repeat_syncs
            .note(path, bytes, &before, &self.inventory_generation);
        Ok(())
    }

    /// What a five-family write does to every live cursor, and nothing else: rotate the token
    /// (the mutation guard alone). For a test outside the store that needs another actor's write
    /// between visits without that write also adding records or network traffic.
    #[cfg(test)]
    pub(crate) fn overtake_inventory_for_test(&mut self) {
        let _guard = self.epoch_mutation_guard();
    }

    /// A mark of the vault's current inventory token, which an actor takes at the end of its
    /// custody visit (C-3 runtime design, N-M1). Opaque on purpose: it can only be compared with
    /// [`Self::epoch_inventory_quiet_since`], never installed into a cursor or an inventory, so
    /// holding one authorizes nothing.
    pub(crate) fn epoch_inventory_quiet_mark(&self) -> EpochInventoryQuiet {
        EpochInventoryQuiet(self.inventory_generation.clone())
    }

    /// Whether no five-family mutation has landed since `mark` was taken. Exact under I-4: every
    /// such mutation rotates the token before its first I/O and never restores an old one.
    pub(crate) fn epoch_inventory_quiet_since(&self, mark: &EpochInventoryQuiet) -> bool {
        std::sync::Arc::ptr_eq(&mark.0, &self.inventory_generation)
    }

    /// If a write has overtaken this job, give it a fresh cursor **without** charging its restart
    /// budget, and say whether it did. A parked or awaited record is discarded with the old cursor.
    ///
    /// `pending` is the detached result the caller was about to install, if any. It is memoized
    /// against the old cursor **before** that cursor is replaced, because a refusal here is the
    /// same overtaken-result case `install_validated` memoizes (C-3 runtime design 14.3). Taking
    /// it as an argument, rather than leaving the caller to call the test-only
    /// `memoize_overtaken_inventory_result` first, means this discard path cannot skip the
    /// memo (implementation review M-1). Under gossip this is the common path: receive's writes
    /// are the actor's own, so the first [`OWN_RESTARTS`](crate::studio) of every job come here.
    ///
    /// Soundness is unaffected: a fresh cursor is always a correct cursor, and its inventory is
    /// still checked against the token at every resume and at finish. What this waives is only the
    /// liveness bound [`MAX_INVENTORY_RESTARTS`] provides, so it is for a caller that has proved
    /// the overtaking writes were its own (N-M1), or that the cursor had done no work to lose, and
    /// that caps how often it does this per job. Crate-private for that reason.
    pub(crate) fn restart_epoch_inventory_job_uncharged(
        &mut self,
        job: &mut EpochInventoryJob,
        pending: Option<&ValidatedEpochRecord>,
    ) -> Result<bool, AppError> {
        if std::sync::Arc::ptr_eq(&job.cursor.generation, &self.inventory_generation) {
            return Ok(false);
        }
        if let Some(validated) = pending {
            job.cursor.memoize_refused(self, validated);
        }
        // Credited even though this restart is not charged anyway: a record's warm excuses at
        // most one restart in the job's life (C-3 runtime 15.8, MEDIUM-3). This does not consume
        // `progress_restarts`: the own-write cap already bounded this refresh. It only prevents
        // the same key from earning a later progress exception (review LOW-3).
        let warmed = std::mem::take(&mut job.cursor.warmed);
        job.credited.extend(warmed);
        job.cursor = self.begin_epoch_inventory_job_cursor(job.profile)?;
        Ok(true)
    }

    /// If a write has overtaken this job, replace its cursor and charge its restart budget, or
    /// excuse the restart as progress, exactly as an overtaken install does; `None` if the job is
    /// current.
    ///
    /// For a detached validation that came back as an error. The error is about the bytes the
    /// worker read, and a later write may have replaced them, so it says nothing about the vault
    /// as it is now. Surfacing it pauses background receive, so the caller surfaces it only for a
    /// current job and otherwise restarts. Before this, such an error was dropped when this
    /// actor's own write had overtaken the job within its uncharged-refresh cap, but paused receive
    /// when another actor's write had, or an own write past that cap (batch review of C-3 step 2,
    /// LOW-1).
    pub(crate) fn restart_epoch_inventory_job_if_overtaken(
        &mut self,
        job: &mut EpochInventoryJob,
    ) -> Result<Option<EpochInventoryStep>, AppError> {
        if std::sync::Arc::ptr_eq(&job.cursor.generation, &self.inventory_generation) {
            return Ok(None);
        }
        self.restart_job(job).map(Some)
    }

    /// Drive a job for one visit against an **absolute** deadline (C-3 runtime design, S-3).
    ///
    /// The caller samples its clock once per visit to fix `deadline_ms`, and every owner that runs
    /// in that visit passes the same value, so per-owner slices cannot add up. This loops the
    /// one-record steps while time remains and returns at the first of: a parked body, a restart,
    /// `Unstable`, traversal end, or no time left.
    ///
    /// It **never begins a step with no time remaining**. A step has a one-entry minimum, so
    /// calling one with zero remaining would overrun by a whole entry on every visit; that is
    /// why the check is here, before the call, rather than left to the step's own deadline test.
    pub fn drive_epoch_inventory_job(
        &mut self,
        job: &mut EpochInventoryJob,
        clock: &dyn catcoms_rt::Clock,
        deadline_ms: u64,
    ) -> Result<EpochInventoryStep, AppError> {
        // A body already parked is the answer whatever the time: the caller must detach it.
        if job.cursor.parked.is_some() {
            return Ok(EpochInventoryStep::Parked);
        }
        let mut last = EpochInventoryStep::Stepped(job.cursor.progress);
        loop {
            if job.cursor.progress.complete {
                return Ok(last);
            }
            if clock.monotonic_ms() >= deadline_ms {
                return Ok(last);
            }
            last = self.step_job_until(job, usize::MAX, Some((clock, deadline_ms)))?;
            if !matches!(last, EpochInventoryStep::Stepped(_)) {
                return Ok(last);
            }
        }
    }

    /// [`Self::step_epoch_inventory_job`] against an absolute deadline; keep the two mappings in
    /// sync. The same mapping of
    /// outcomes: a park, an invalidation absorbed as a restart, any other failure surfaced.
    fn step_job_until(
        &mut self,
        job: &mut EpochInventoryJob,
        steps: usize,
        deadline: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochInventoryStep, AppError> {
        match job.cursor.step_until(self, steps, deadline) {
            Ok(progress) => Ok(if job.cursor.parked.is_some() {
                EpochInventoryStep::Parked
            } else {
                EpochInventoryStep::Stepped(progress)
            }),
            Err(CursorFailure::Invalidated(_)) => self.restart_job(job),
            Err(other) => Err(other.into_error()),
        }
    }

    /// Turn a cursor into a reference scan, before it has visited anything.
    ///
    /// Reference scans are not driven by [`EpochInventoryJob`], which is for budget inventories
    /// and whose outcome type has nothing to say about a CID set. They drive the cursor.
    ///
    /// `#[cfg(test)]` because no production path drives an *owned* cursor yet: `creative_pinned_cids`
    /// reaches the same two cursor methods through [`EpochStorageScan`], which holds the borrow.
    /// So this is a second entry point to production machinery, not production machinery of its
    /// own, and shipping it ungated would ship dead code. It ungates when the runtime adopts the
    /// cursor - the six call sites listed in the status ledger.
    #[cfg(test)]
    pub(in crate::store) fn collect_cursor_creative_references(
        &self,
        cursor: &mut EpochStorageCursor,
    ) -> Result<(), AppError> {
        cursor.collect_creative_references(self)
    }

    /// Finish a reference scan, installing its protection. `#[cfg(test)]` for the reason given on
    /// [`Self::collect_cursor_creative_references`].
    #[cfg(test)]
    pub(in crate::store) fn finish_cursor_creative_references(
        &self,
        cursor: EpochStorageCursor,
    ) -> Result<super::super::creative_references::CreativeReferences, AppError> {
        cursor.finish_creative_references(self)
    }

    /// Take the record this cursor parked, if any. The cursor refuses to step again until the
    /// result is installed, so this is the only way forward rather than an optional check.
    pub fn take_parked_record(&self, cursor: &mut EpochStorageCursor) -> Option<ParkedEpochRecord> {
        cursor.parked.take()
    }

    /// Install a detached validation. Rechecks the cursor identity, the mount, the record id and
    /// the inventory generation; a failure here is ordinary, not exceptional, because a write
    /// may well have landed while the validation ran outside custody.
    pub fn install_validated_record(
        &mut self,
        cursor: &mut EpochStorageCursor,
        validated: ValidatedEpochRecord,
    ) -> Result<(), AppError> {
        cursor
            .install_validated(self, validated)
            .map_err(CursorFailure::into_error)
    }

    /// Consume a cursor and issue its inventory. Rechecks invalidation: a scan that completed
    /// its traversal before a write landed must not hand out a stale inventory.
    pub fn finish_epoch_storage_scan(
        &mut self,
        cursor: EpochStorageCursor,
    ) -> Result<EpochStorageInventory, AppError> {
        let inventory = cursor
            .finish_with(self)
            .map_err(CursorFailure::into_error)?;
        self.prune_inventory_cache(&inventory);
        Ok(inventory)
    }

    /// Drop the memoized validations of records a just-completed scan did not find (C-3 runtime
    /// design 15.3, M2), within that scan's coverage only.
    ///
    /// Called by every finish that issues an inventory (`EpochStorageScan::finish`,
    /// `finish_epoch_inventory_job`, `finish_epoch_storage_scan`), and only once `finish_with` has
    /// issued it: that is what proves the traversal saw every record in its coverage, under a
    /// token confirmed current and a listing confirmed against it. An entry it did not see names a
    /// file that is gone, so the memo tracks the vault rather than everything it ever held.
    ///
    /// The reference-scan finish (`finish_creative_references`) does not prune. It would be sound
    /// to, being a full-coverage finish under the same checks; it is left out only because it
    /// issues no inventory, and memory is all pruning is about.
    fn prune_inventory_cache(&mut self, inventory: &EpochStorageInventory) {
        let coverage = inventory.coverage;
        self.inventory_cache.prune(
            |family| coverage.covers(family),
            |key| inventory.records.contains_key(key),
        );
    }
}

impl EpochStorageCursor {
    /// Refuse if a five-family mutation has landed since this cursor captured its token.
    ///
    /// Called before resuming work and again before issuing an inventory. Both matter: the
    /// first keeps an overtaken cursor from spending custody on results it must discard, and
    /// the second catches a write that lands after the traversal reached EOF but before the
    /// caller consumed the inventory.
    fn check_not_invalidated(&self, store: &ServerStore) -> Result<(), CursorFailure> {
        if !std::sync::Arc::ptr_eq(&self.generation, &store.inventory_generation) {
            return Err(CursorFailure::Invalidated(invalid(
                "epoch storage inventory was invalidated by a concurrent record mutation",
            )));
        }
        Ok(())
    }

    /// Opt-in only: ordinary budget scans must NOT replace a transient pre-publication hold.
    pub(in crate::store) fn collect_creative_references(
        &mut self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        if self.progress.visited_entries != 0
            || self.coverage()
                != EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio
        {
            return Err(invalid("reference scan requires fresh full inventory"));
        }
        let generation = store
            .creative_protection
            .lock()
            .map_err(|_| invalid("reference protection poisoned"))?
            .generation
            .clone();
        self.references = Some(CreativeReferenceScan {
            generation,
            refs: Default::default(),
            required: BTreeMap::new(),
            metadata: BTreeMap::new(),
        });
        Ok(())
    }
    pub(in crate::store) fn finish_creative_references(
        self,
        store: &ServerStore,
    ) -> Result<super::super::creative_references::CreativeReferences, AppError> {
        // A reference scan installs protection, so a stale one is worse than a stale budget.
        // Not job-driven, so its typed failure collapses to the public error here.
        self.check_not_invalidated(store)
            .map_err(CursorFailure::into_error)?;
        if self.failed || !self.progress.complete || !self.inventory.orphans.is_empty() {
            // Partial temporary files may contain a not-yet-published reference. Never guess.
            return Err(invalid(
                "reference scan incomplete or unpublished metadata remains",
            ));
        }
        // A skipped record here would leave its references unprotected, which is worse than an
        // undercounted budget; the same listing check, collapsed to the public error.
        self.confirm_listing(store)
            .map_err(CursorFailure::into_error)?;
        let collected = self
            .references
            .ok_or_else(|| invalid("not a reference scan"))?;
        collected.check_dependencies()?;
        store
            .creative_protection
            .lock()
            .map_err(|_| invalid("reference protection poisoned"))?
            .install(&collected.generation, collected.refs.clone())?;
        Ok(collected.refs)
    }
    /// Fixed coverage for this job, including before it completes.
    pub fn coverage(&self) -> EpochInventoryCoverage {
        self.inventory.coverage
    }
    /// Visit at most 64 directory entries and authenticate at most one bounded record. Schedule
    /// another step when `complete` is false. An error permanently poisons this scan, including
    /// errors caused by local corruption, disappearance, aliases or resource exhaustion.
    /// Merge one validated record into the inventory.
    ///
    /// Shared by the inline path and by the install of a detached validation, so a parked record
    /// cannot accumulate different accounting from an unparked one. That is the whole reason it
    /// is a method rather than two copies.
    ///
    /// `fresh` says the body came from a validation this cursor ran (inline or detached), not a
    /// memo hit. Only then does memoizing it count as this cursor having warmed the record.
    #[allow(clippy::too_many_arguments)]
    fn install_body(
        &mut self,
        store: &mut ServerStore,
        key: (EpochRecordKind, [u8; 32]),
        server: u64,
        document: LogicalDocument,
        size: u64,
        digest: blake3::Hash,
        body: ValidatedRecordBody,
        fresh: bool,
    ) -> Result<(), AppError> {
        let (family, hash) = key;
        if let Some(collected) = self.references.as_mut() {
            collected.refs.add(&document.server_id, body.cids)?;
            if let Some(target) = body.metadata {
                collected
                    .metadata
                    .insert((server, document.clone()), target);
            }
            if let Some(target) = body.required {
                collected
                    .required
                    .insert((server, document.clone()), target);
            }
        }
        // Even an explicit reference scan may warm pure validation metadata, but a later
        // reference scan must still enumerate the actual CIDs.
        let memoized = memoize(
            store,
            key,
            size,
            digest,
            body.record,
            body.intent,
            Memoize::Replace,
        );
        if self.track_warms && fresh && memoized {
            self.warmed.push(key);
        }
        if self
            .inventory
            .records
            .insert(
                (family, hash),
                EpochStorageInventoryEntry {
                    kind: family,
                    server,
                    document,
                    record: body.record,
                    intent: body.intent,
                },
            )
            .is_some()
        {
            return Err(invalid("duplicate epoch storage inventory entry"));
        }
        match family {
            EpochRecordKind::Recovery => self.progress.recovery_records += 1,
            EpochRecordKind::OwnerReceipts => self.progress.owner_receipt_records += 1,
            EpochRecordKind::Intents => self.progress.intent_records += 1,
            EpochRecordKind::DraftArchive => self.progress.draft_archive_records += 1,
            EpochRecordKind::Registry => self.progress.registry_records += 1,
            EpochRecordKind::Studio => self.progress.studio_records += 1,
        }
        Ok(())
    }

    /// Install a detached validation, rechecking every binding it was parked with.
    fn install_validated(
        &mut self,
        store: &mut ServerStore,
        validated: ValidatedEpochRecord,
    ) -> Result<(), CursorFailure> {
        // All four, and the generation last so its message is the one a caller sees when a write
        // landed while the validation was detached - which is the expected outcome, not a bug.
        //
        // Only that last one is an invalidation. A result from another scan, another mount or
        // another record is a caller error, and restarting would hide it.
        let fault = |message: &'static str| CursorFailure::Fault(invalid(message));
        if !std::sync::Arc::ptr_eq(&self.identity, &validated.identity) {
            return Err(fault("validated record belongs to a different scan"));
        }
        if !std::sync::Arc::ptr_eq(&self.mount, &validated.mount) {
            return Err(fault(
                "validated record was produced under a different mount",
            ));
        }
        match self.awaiting {
            Some(key) if key == validated.key => {}
            // Left set, so the caller can still install the right one.
            Some(_) => return Err(fault("validated record is not the one this scan parked")),
            None => return Err(fault("this scan has no parked record to install")),
        }
        // Refused for an invalidation, the result is still the right answer for the bytes it was
        // computed from, so it is memoized before the caller restarts and drops it (C-3 runtime
        // design 14.3). It never reaches an inventory. The fault exits above warm nothing: a
        // result for another scan, mount or record is a caller error, not a lost validation.
        if let Err(failure) = self.check_not_invalidated(store) {
            self.memoize_refused(store, &validated);
            return Err(failure);
        }
        if !std::sync::Arc::ptr_eq(&self.generation, &validated.generation) {
            self.memoize_refused(store, &validated);
            return Err(CursorFailure::Invalidated(invalid(
                "validated record was produced before a concurrent record mutation",
            )));
        }
        self.install_body(
            store,
            validated.key,
            validated.server,
            validated.document,
            validated.size,
            validated.digest,
            validated.body,
            true,
        )
        .map_err(CursorFailure::Fault)?;
        // Only now: a failed merge leaves the record outstanding rather than quietly dropped.
        self.awaiting = None;
        self.parked = None;
        Ok(())
    }

    /// Memoize a detached result this cursor parked but will not install (C-3 runtime 14.3).
    ///
    /// Every binding is checked here, including the ones `install_validated` has already
    /// checked, because a runtime's own discard path reaches this without going through it:
    /// the same scan, the same mount as this cursor **and as the store's current one**, and the
    /// record this cursor is awaiting. Anything else warms nothing. The generation is
    /// deliberately not checked: the result is memoized for the bytes it was computed from,
    /// which a later read must match exactly, and it never reaches an inventory.
    ///
    /// Returns whether the cache was warmed, and if it was, the record counts as one this cursor
    /// warmed (C-3 runtime 15.8, MEDIUM-3): the validation was this cursor's own.
    fn memoize_refused(
        &mut self,
        store: &mut ServerStore,
        validated: &ValidatedEpochRecord,
    ) -> bool {
        let bound = std::sync::Arc::ptr_eq(&self.identity, &validated.identity)
            && std::sync::Arc::ptr_eq(&self.mount, &validated.mount)
            && std::sync::Arc::ptr_eq(&validated.mount, &store.registry_mount())
            && self.awaiting == Some(validated.key);
        let warmed = bound
            && memoize(
                store,
                validated.key,
                validated.size,
                validated.digest,
                validated.body.record,
                validated.body.intent,
                Memoize::IfVacant,
            );
        if self.track_warms && warmed {
            self.warmed.push(validated.key);
        }
        warmed
    }

    fn step_with(
        &mut self,
        store: &mut ServerStore,
        steps: usize,
        budget: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochStorageScanProgress, CursorFailure> {
        self.check_ready(store)?;
        // One clock read per visit, at entry. The deadline is then a fixed target rather than a
        // moving one, and the classifier below compares against what is left of it.
        let deadline = budget.map(|(clock, ms)| (clock, clock.monotonic_ms().saturating_add(ms)));
        // Everything the scan itself can fail at is a fault: a corrupt record, an exhausted rail
        // or a vanished file is not fixed by starting again.
        self.guarded_step(store, steps, deadline, Self::step_inner)
            .map_err(CursorFailure::Fault)
    }

    /// [`Self::step_with`] against an **absolute** deadline, which the caller has already fixed.
    ///
    /// The relative form converts a budget to a deadline once, at entry; this takes the deadline
    /// as given. The two must stay separate: passing an absolute deadline to the relative form
    /// adds it to the current time, which silently disables the step's own expiry check and hands
    /// the classifier an enormous remaining budget. That was the first cut of
    /// `drive_epoch_inventory_job`.
    fn step_until(
        &mut self,
        store: &mut ServerStore,
        steps: usize,
        deadline: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochStorageScanProgress, CursorFailure> {
        self.check_ready(store)?;
        self.guarded_step(store, steps, deadline, Self::step_inner)
            .map_err(CursorFailure::Fault)
    }

    /// Before resuming any expensive work, not after. A cursor that has been overtaken must not
    /// pay for traversal or record authentication it is going to throw away, and one with a
    /// parked record must not move past it.
    fn check_ready(&self, store: &ServerStore) -> Result<(), CursorFailure> {
        self.check_not_invalidated(store)?;
        if self.awaiting.is_some() {
            return Err(CursorFailure::Fault(invalid(
                "this scan has a parked record; validate and install it before stepping",
            )));
        }
        Ok(())
    }

    #[allow(clippy::type_complexity)]
    fn guarded_step(
        &mut self,
        store: &mut ServerStore,
        steps: usize,
        deadline: Option<(&dyn catcoms_rt::Clock, u64)>,
        work: impl FnOnce(
            &mut Self,
            &mut ServerStore,
            usize,
            Option<(&dyn catcoms_rt::Clock, u64)>,
        ) -> Result<EpochStorageScanProgress, AppError>,
    ) -> Result<EpochStorageScanProgress, AppError> {
        if self.failed {
            return Err(invalid(
                "epoch storage inventory scan failed; restart required",
            ));
        }
        // Poison BEFORE traversing/parsing: even a caught parser panic must not let a caller
        // resume beyond the offending entry and declare an incomplete inventory complete.
        self.failed = true;
        let result = work(self, store, steps, deadline);
        if result.is_ok() {
            self.failed = false;
        }
        result
    }

    fn step_inner(
        &mut self,
        store: &mut ServerStore,
        steps: usize,
        deadline: Option<(&dyn catcoms_rt::Clock, u64)>,
    ) -> Result<EpochStorageScanProgress, AppError> {
        if self.progress.complete {
            return Ok(self.progress);
        }
        // The budget bounds the visit, not only the choice to detach a validator.
        //
        // An earlier version sampled the clock once and used it solely for that choice, so a
        // step over ignored filenames, orphans or cache hits ran the whole requested entry count
        // no matter how long it had already taken: with no fresh validation to classify, an
        // expired budget had no effect at all. `steps` bounded it; `budget_ms` did not.
        //
        // A single filesystem operation is not preemptible through this API, so this is not a
        // measured latency ceiling. It is the weaker and honest guarantee the design asks for:
        // once the deadline is known to have passed, no further unit of work begins.
        let expired = |deadline: Option<(&dyn catcoms_rt::Clock, u64)>| {
            deadline.is_some_and(|(clock, at)| clock.monotonic_ms() >= at)
        };
        for processed in 0..steps {
            // Never on the first iteration: a visit that begins already past its deadline must
            // still make one unit of progress, or a cursor could be starved forever by a budget
            // it can never satisfy.
            if processed > 0 && expired(deadline) {
                return Ok(self.progress);
            }
            let Some(entry) = self.directory.next() else {
                self.progress.complete = true;
                break;
            };
            let entry = entry.map_err(|e| AppError::Io(e.to_string()))?;
            self.progress.visited_entries += 1;
            if self.progress.visited_entries > self.entry_limit {
                return Err(invalid("epoch storage inventory directory limit reached"));
            }
            let name = entry.file_name();
            let Some((family, kind)) = storage_name(&name, self.coverage())? else {
                continue;
            };
            if self.inventory.records.len() + self.inventory.orphans.len() >= self.record_limit {
                return Err(invalid("epoch storage inventory record limit reached"));
            }
            let metadata =
                fs::symlink_metadata(entry.path()).map_err(|e| AppError::Io(e.to_string()))?;
            if !regular_file(&metadata) {
                return Err(invalid(
                    "epoch storage inventory entry is not a regular file",
                ));
            }
            match kind {
                RecoveryName::Final(hash) => {
                    // Select the small owner-journal cap BEFORE any body read or decrypt. A
                    // combined scan must not silently grant it recovery's much larger allowance.
                    if metadata.len() > family.sealed_cap() as u64 {
                        return Err(invalid("epoch inventory file exceeds its family bound"));
                    }
                    // The shared reader independently caps the opened file. Include actual bytes
                    // in the aggregate check as well, in case the metadata changed before open.
                    let peak = self
                        .progress
                        .authenticated_bytes
                        .checked_add(metadata.len())
                        .ok_or_else(|| invalid("epoch storage inventory byte limit reached"))?;
                    if peak > self.byte_limit {
                        return Err(invalid("epoch storage inventory byte limit reached"));
                    }
                    // Every family's accounting validation is memoized (C-3 runtime design 15.2,
                    // M1). A reference scan never consults the memo: it must enumerate the actual
                    // CIDs, which an entry does not hold.
                    let cacheable = self.references.is_none();
                    let candidate = cacheable
                        && store
                            .inventory_cache
                            .candidate((family, hash), metadata.len());
                    if !candidate {
                        self.check_cold_bytes(metadata.len())?;
                    }
                    let AuthenticatedEpochFileBytes {
                        plain,
                        physical_bytes: size,
                    } = match family {
                        EpochRecordKind::Recovery => store.read_epoch_recovery_plain(&entry.path()),
                        EpochRecordKind::OwnerReceipts => {
                            store.read_epoch_owner_plain(&entry.path())
                        }
                        EpochRecordKind::Intents => store.read_epoch_intent_plain(&entry.path()),
                        EpochRecordKind::DraftArchive => {
                            store.read_epoch_draft_archive_plain(&entry.path())
                        }
                        EpochRecordKind::Registry => store.read_epoch_registry_plain(&entry.path()),
                        EpochRecordKind::Studio => store.read_epoch_studio_plain(&entry.path()),
                    }?
                    .ok_or_else(|| invalid("epoch record disappeared during inventory"))?;
                    self.progress.authenticated_bytes = self
                        .progress
                        .authenticated_bytes
                        .checked_add(size)
                        .filter(|bytes| *bytes <= self.byte_limit)
                        .ok_or_else(|| invalid("epoch storage inventory byte limit reached"))?;
                    let identity = authenticated_record_identity(family, &plain)?;
                    if identity.key.1 != hash {
                        return Err(invalid(
                            "epoch storage filename does not match its authenticated scope",
                        ));
                    }
                    // The digest includes scope/channel, receipt book, gate, quarantine and ALL
                    // signed history. Stat/filename/snapshot-head equality alone is insufficient.
                    let digest = identity.digest;
                    // A cached version these bytes contradict can never hit again, and left in
                    // place it would block a later refused result from warming the record
                    // (C-3 runtime design 14.3, piece 1). On every read of every family, now that
                    // every family is memoized (15.9, MEDIUM-2), so a reference scan, which never
                    // consults the cache, clears it too.
                    store
                        .inventory_cache
                        .evict_mismatch((family, hash), size, digest);
                    let cached = cacheable
                        .then(|| store.inventory_cache.get((family, hash), size, digest))
                        .flatten();
                    let fresh = cached.is_none();
                    let body = if let Some((record, intent)) = cached {
                        // A cache hit is cheap by construction, so it is never a parking
                        // candidate: the expensive thing is exactly what the cache avoided.
                        self.progress.reused_records += 1;
                        ValidatedRecordBody::accounting_only(record, intent)
                    } else {
                        self.check_cold_bytes(size)?;
                        self.progress.uncached_bytes = self
                            .progress
                            .uncached_bytes
                            .checked_add(size)
                            .ok_or_else(|| {
                                invalid("epoch storage inventory cold byte limit reached")
                            })?;
                        // Classify BEFORE invoking. Measuring after a long synchronous validator
                        // has returned would not have bounded anything, so the decision is made
                        // on facts known now: family, authenticated size, and whether this scan
                        // is collecting references.
                        //
                        // The remaining budget is sampled here rather than at step entry,
                        // because the read and authentication of this record's body have already
                        // consumed some of it. Classifying against a stale figure would admit a
                        // validator on the strength of time that was spent getting to it.
                        let remaining_ms =
                            deadline.map(|(clock, at)| at.saturating_sub(clock.monotonic_ms()));
                        let detach = remaining_ms.is_some_and(|remaining| {
                            must_detach(store, family, size, self.references.is_some(), remaining)
                        });
                        if detach {
                            // `identity` borrows the authenticated plaintext. Preserve the
                            // owned facts needed by the parked record, then end that borrow
                            // before moving `plain` into resumable inventory state.
                            let server = identity.server;
                            let document = identity.document.clone();
                            drop(identity);
                            self.awaiting = Some((family, hash));
                            self.parked = Some(ParkedEpochRecord {
                                identity: self.identity.clone(),
                                mount: self.mount.clone(),
                                generation: self.generation.clone(),
                                key: (family, hash),
                                plain,
                                server,
                                document,
                                size,
                                digest,
                                references: self.references.is_some(),
                            });
                            return Ok(self.progress);
                        }
                        #[cfg(test)]
                        if matches!(family, EpochRecordKind::Studio) {
                            INLINE_STUDIO_VALIDATIONS.with(|seen| seen.borrow_mut().push(hash));
                        }
                        #[cfg(test)]
                        if matches!(family, EpochRecordKind::Registry) {
                            INLINE_REGISTRY_VALIDATIONS.with(|seen| seen.borrow_mut().push(hash));
                        }
                        validate_record_body(
                            family,
                            &plain,
                            identity.scope,
                            identity.server,
                            &identity.document,
                            size,
                            self.references.is_some(),
                        )?
                    };
                    self.install_body(
                        store,
                        (family, hash),
                        identity.server,
                        identity.document,
                        size,
                        digest,
                        body,
                        fresh,
                    )?;
                    break;
                }
                RecoveryName::Temporary(destination) => {
                    // No body is parsed: it may be empty or half-written. Attribution occurs only
                    // through an authenticated destination, after the whole directory was seen.
                    let name = name
                        .into_string()
                        .map_err(|_| invalid("non-UTF-8 epoch filename"))?;
                    if self
                        .inventory
                        .orphans
                        .insert(
                            name.clone(),
                            EpochStorageOrphan {
                                name,
                                destination: (family, destination),
                                bytes: metadata.len(),
                            },
                        )
                        .is_some()
                    {
                        return Err(invalid("duplicate epoch storage staging entry"));
                    }
                    self.progress.orphan_files += 1;
                }
            }
        }
        Ok(self.progress)
    }

    /// Confirm the finished traversal saw exactly the family files one fresh listing of the
    /// directory names, with no body read, finds now (I-4 audit M-2).
    ///
    /// A cursor that spans visits holds its directory stream across them, and between them other
    /// files in the same directory (`{id}.bin`, `.net`, `.cache` and their staging siblings) are
    /// created and renamed without rotating anything, which is correct under I-4 because they are
    /// not inventoried. POSIX and NTFS keep an open stream stable for the entries that did not
    /// change, but not every filesystem a vault can sit on promises that (some FUSE and SMB
    /// backends), and an entry skipped there would make this inventory silently undercount, and
    /// a budget minted from it too generous. The token rules out any inventoried file having
    /// changed since the cursor began, so a mismatch can only be the traversal's own instability;
    /// it is reported as an invalidation, which restarts the scan rather than issuing it.
    ///
    /// Bounded by the profile's entry limit, as the traversal is, and it costs one listing per
    /// finished inventory.
    fn confirm_listing(&self, store: &ServerStore) -> Result<(), CursorFailure> {
        let fault = |e: std::io::Error| CursorFailure::Fault(AppError::Io(e.to_string()));
        let changed = || {
            CursorFailure::Invalidated(invalid(
                "epoch storage directory listing changed during the inventory",
            ))
        };
        let mut family_entries = 0usize;
        for (visited, entry) in fs::read_dir(store.dir.join("servers"))
            .map_err(fault)?
            .enumerate()
        {
            if visited >= self.entry_limit {
                return Err(CursorFailure::Fault(invalid(
                    "epoch storage inventory directory limit reached",
                )));
            }
            let name = entry.map_err(fault)?.file_name();
            let Some((family, kind)) =
                storage_name(&name, self.coverage()).map_err(CursorFailure::Fault)?
            else {
                continue;
            };
            let seen = match kind {
                RecoveryName::Final(hash) => self.inventory.records.contains_key(&(family, hash)),
                RecoveryName::Temporary(_) => name
                    .to_str()
                    .is_some_and(|name| self.inventory.orphans.contains_key(name)),
            };
            if !seen {
                return Err(changed());
            }
            family_entries += 1;
        }
        if family_entries != self.inventory.records.len() + self.inventory.orphans.len() {
            return Err(changed());
        }
        Ok(())
    }

    /// Forget one record the traversal saw, as a directory stream that skipped its entry would
    /// have, so a test outside this module can drive [`Self::confirm_listing`]'s refusal.
    #[cfg(test)]
    pub(in crate::store) fn forget_a_record_for_test(&mut self) {
        self.inventory
            .records
            .pop_first()
            .expect("a traversal with a record to forget");
    }

    fn check_cold_bytes(&self, size: u64) -> Result<(), AppError> {
        if self.cold_byte_limit.is_some_and(|limit| {
            self.progress
                .uncached_bytes
                .checked_add(size)
                .is_none_or(|bytes| bytes > limit)
        }) {
            return Err(invalid("epoch storage inventory cold byte limit reached"));
        }
        Ok(())
    }

    /// Consume only a successful EOF result. A completed result is metadata, not a storage lease;
    /// future callers must keep the coordinator exclusive until the complete budget is installed.
    fn finish_with(mut self, store: &ServerStore) -> Result<EpochStorageInventory, CursorFailure> {
        // Again before issuing, not only before resuming: a write can land after the traversal
        // reaches EOF and before the caller consumes the result.
        self.check_not_invalidated(store)?;
        if self.failed || !self.progress.complete {
            return Err(CursorFailure::Fault(invalid(
                "epoch storage inventory is incomplete",
            )));
        }
        self.confirm_listing(store)?;
        // Stamp the budget-ownership token at issue, not at begin.
        //
        // `studio_generation` rotates on a budget mint and on budget *entry* - bookkeeping that
        // touches no record and therefore, correctly, does not rotate `inventory_generation`. A
        // cursor that spanned one of those would otherwise survive every invalidation check and
        // then hand back an inventory `studio_storage_budget` refuses as stale, which is the
        // negative property inverted: harmless activity would not kill the cursor but would
        // still waste it.
        //
        // This is not a continuing lease. It stamps the moment of issue, under the same custody
        // that just confirmed the disk state is current; an already-issued inventory still ages
        // exactly as before, and the next mint or entry still invalidates it.
        //
        // `intent_generation` is deliberately *not* refreshed. Every site that rotates it takes
        // the mutation guard immediately afterwards, so it cannot move without
        // `inventory_generation` moving too - and if that ever stopped being true, refreshing
        // here would silently mask the staleness instead of refusing.
        self.inventory.studio_generation = store.studio_generation.clone();
        // The token this cursor was just confirmed current under. A mint compares it with the
        // store's again, which is what makes a finish in one visit and a mint in a later one safe.
        self.inventory.inventory_generation = self.generation.clone();
        Ok(self.inventory)
    }
}

/// The single-visit form. Each method holds custody only for the call it delegates, which is
/// the same discipline the parked form uses; the difference is that this one keeps the borrow
/// alive between calls so the caller cannot release custody even if it wanted to.
impl EpochStorageScan<'_> {
    pub(in crate::store) fn collect_creative_references(&mut self) -> Result<(), AppError> {
        self.cursor.collect_creative_references(self.store)
    }
    pub(in crate::store) fn finish_creative_references(
        self,
    ) -> Result<super::super::creative_references::CreativeReferences, AppError> {
        self.cursor.finish_creative_references(self.store)
    }
    /// Fixed coverage for this job, including before it completes.
    pub fn coverage(&self) -> EpochInventoryCoverage {
        self.cursor.coverage()
    }
    /// Visit at most 64 directory entries and authenticate at most one bounded record. Schedule
    /// another step when `complete` is false. An error permanently poisons this scan, including
    /// errors caused by local corruption, disappearance, aliases or resource exhaustion.
    pub fn step(&mut self) -> Result<EpochStorageScanProgress, AppError> {
        // No budget: this form holds the store across every step, so parking a body would
        // strand the scan rather than shorten any custody hold.
        self.cursor
            .step_with(self.store, ENTRIES_PER_STEP, None)
            .map_err(CursorFailure::into_error)
    }
    pub fn finish(self) -> Result<EpochStorageInventory, AppError> {
        let inventory = self
            .cursor
            .finish_with(self.store)
            .map_err(CursorFailure::into_error)?;
        self.store.prune_inventory_cache(&inventory);
        Ok(inventory)
    }
}

/// Only the absence of ALL reserved P1 filenames proves an empty reference cache cheaply.
/// Any final/temporary/alias, traversal error or exhausted rail starts the mount as Unknown.
pub(in crate::store) fn epoch_files_absent(path: &Path) -> Result<bool, AppError> {
    let metadata = fs::symlink_metadata(path).map_err(|e| AppError::Io(e.to_string()))?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(invalid("invalid epoch parent"));
    }
    for (n, entry) in fs::read_dir(path)
        .map_err(|e| AppError::Io(e.to_string()))?
        .enumerate()
    {
        if n >= MAX_DIRECTORY_ENTRIES {
            return Err(invalid("epoch directory limit"));
        }
        let entry = entry.map_err(|e| AppError::Io(e.to_string()))?;
        if storage_name(
            &entry.file_name(),
            EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
        )?
        .is_some()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
fn decode_scope(scope: &[u8]) -> Result<(u64, LogicalDocument), AppError> {
    decode_record_scope(scope, EpochRecordKind::Recovery)
}

fn decode_record_scope(
    scope: &[u8],
    family: EpochRecordKind,
) -> Result<(u64, LogicalDocument), AppError> {
    if scope.len() > family.scope_cap() {
        return Err(invalid("epoch storage inventory scope exceeds its bound"));
    }
    let mut d = Decoder::new(scope);
    if d.get_bytes().map_err(invalid)? != family.domain() {
        return Err(invalid("unknown epoch storage inventory scope domain"));
    }
    let server = d.get_u64().map_err(invalid)?;
    let group = d.get_bytes().map_err(invalid)?;
    let kind = DocType::from_tag(d.get_u16().map_err(invalid)?)
        .ok_or_else(|| invalid("unknown epoch storage inventory document type"))?;
    let key = d.get_bytes().map_err(invalid)?;
    d.finish().map_err(invalid)?;
    let document = LogicalDocument::new(group.to_vec(), kind, key.to_vec()).map_err(invalid)?;
    if family.scope(server, &document)? != scope {
        return Err(invalid("noncanonical epoch storage inventory scope"));
    }
    Ok((server, document))
}

pub(super) enum RecoveryName {
    Final([u8; 32]),
    Temporary([u8; 32]),
}

#[cfg(test)]
fn recovery_name(name: &OsStr) -> Result<Option<RecoveryName>, AppError> {
    record_name(name, EpochRecordKind::Recovery)
}

pub(super) fn storage_name(
    name: &OsStr,
    coverage: EpochInventoryCoverage,
) -> Result<Option<(EpochRecordKind, RecoveryName)>, AppError> {
    for family in [
        EpochRecordKind::Recovery,
        EpochRecordKind::OwnerReceipts,
        EpochRecordKind::Intents,
        EpochRecordKind::DraftArchive,
        EpochRecordKind::Registry,
        EpochRecordKind::Studio,
    ] {
        if !coverage.covers(family) {
            continue;
        }
        if let Some(kind) = record_name(name, family)? {
            return Ok(Some((family, kind)));
        }
    }
    Ok(None)
}

fn record_name(name: &OsStr, family: EpochRecordKind) -> Result<Option<RecoveryName>, AppError> {
    // Windows direct opens can resolve case aliases. Recognize the entire reserved family
    // case-insensitively on every OS, then refuse noncanonical spelling instead of omitting bytes.
    if !name
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains(family.suffix())
    {
        return Ok(None);
    }
    let name = name
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 epoch filename"))?;
    if let Some(hash) = name.strip_suffix(family.suffix()) {
        return Ok(Some(RecoveryName::Final(filename_hash(hash)?)));
    }
    if let Some((hash, tail)) = name
        .strip_prefix('.')
        .and_then(|n| n.split_once(&format!("{}.mewtual-stage-", family.suffix())))
    {
        if let Some((pid, id)) = tail.strip_suffix(".tmp").and_then(|s| s.split_once('-')) {
            let canonical_u64 =
                |text: &str| text.parse::<u64>().is_ok_and(|n| n.to_string() == text);
            if canonical_u64(pid) && pid.parse::<u32>().is_ok() && canonical_u64(id) {
                return Ok(Some(RecoveryName::Temporary(filename_hash(hash)?)));
            }
        }
    }
    Err(invalid("noncanonical epoch storage inventory filename"))
}

fn filename_hash(text: &str) -> Result<[u8; 32], AppError> {
    if text.len() != 64
        || !text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(invalid("noncanonical epoch storage inventory filename"));
    }
    let mut hash = [0; 32];
    hex::decode_to_slice(text, &mut hash).map_err(invalid)?;
    Ok(hash)
}

pub(in crate::store) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points include more than symlinks (for example, junctions).
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

pub(in crate::store) fn regular_file(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && !is_link(metadata)
}

pub(super) fn invalid(error: impl std::fmt::Display) -> AppError {
    AppError::Invalid(format!("epoch storage: {error}"))
}

/// How many times one commit attempt may start an invalidated scan again before giving up.
///
/// An attempt that retained a newly validated cold record may instead consume one bounded,
/// per-key progress credit; an actor may also grant a small, separately bounded set of proven
/// own-write refreshes. This counter bounds every remaining restart. A vault under continuous
/// write pressure would otherwise restart forever, holding the commit open and doing no useful
/// work. Exhausting it is a signal to back off, **not** permission to fall back to a single-visit
/// unbounded scan: that would trade the custody bound for the liveness problem.
pub const MAX_INVENTORY_RESTARTS: usize = 3;

/// The families a scan covers and the limits it scans under (C-3 runtime design, S-1).
///
/// A job keeps its profile for its whole life, including every restart. Before this existed the
/// conservative background rail lived only in the fields `scan_studio_receive_inventory` set on a
/// fresh cursor, and every job path, restarts included, re-began at the vault-wide defaults, so a
/// background owner converted to the job API would have widened silently from 64 records to
/// 65,536 and lost its cold-byte limit. A profile is a value, so it cannot be dropped on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpochInventoryProfile {
    coverage: EpochInventoryCoverage,
    entry_limit: usize,
    record_limit: usize,
    byte_limit: u64,
    cold_byte_limit: Option<u64>,
}

impl EpochInventoryProfile {
    /// The vault-wide limits every scan used before profiles existed, over `coverage`.
    pub fn full(coverage: EpochInventoryCoverage) -> Self {
        Self {
            coverage,
            entry_limit: MAX_DIRECTORY_ENTRIES,
            record_limit: MAX_ACCOUNTED_RECORDS,
            byte_limit: MAX_AUTHENTICATED_BYTES,
            cold_byte_limit: None,
        }
    }

    /// The conservative background-service rail over all five families. Cardinality is a
    /// cumulative vault bound, not a per-visit work budget: one document can have source,
    /// intent, recovery and owner records, including records from other local servers.
    /// Keep it aligned with the directory bound rather than rejecting an ordinary vault at
    /// 64 records. The byte/cold-byte, cursor-step and detached-worker rails remain separate.
    /// Legacy synchronous consumers still drain a complete bounded scan without a deadline.
    pub fn receive() -> Self {
        Self {
            coverage: EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            entry_limit: 1024,
            record_limit: 1024,
            byte_limit: STUDIO_RECEIVE_READ_BYTES,
            cold_byte_limit: Some(STUDIO_RECEIVE_COLD_BYTES),
        }
    }

    pub fn coverage(&self) -> EpochInventoryCoverage {
        self.coverage
    }
}

/// One commit attempt's inventory work: a cursor plus the restart budget that bounds it.
///
/// The restart count belongs here rather than in the cursor because a restart *replaces* the
/// cursor. Keeping it in the thing that outlives the cursor is what makes the budget a property
/// of the attempt, as the design specifies, instead of resetting every time a scan is retried.
/// Budget inventories only, deliberately.
///
/// A reference scan does not return an inventory; it installs deletion protection and yields
/// the reference set. An earlier version of this type accepted a `references` flag and, on
/// finishing one, returned `Complete` carrying an **empty** inventory - which a caller could
/// have built a zero budget from without anything having failed. Reference scans therefore
/// drive the cursor directly until their own runtime adoption gives them an outcome type that
/// says what they actually produce.
pub struct EpochInventoryJob {
    cursor: EpochStorageCursor,
    /// Reused by every restart, so a restarted job scans under exactly the limits it began with.
    profile: EpochInventoryProfile,
    restarts: usize,
    /// Every record one of this job's cursors has warmed and been credited for (C-3 runtime
    /// 15.8, MEDIUM-3, with 15.9's M2). A record's warm excuses at most one restart in the job's
    /// life, so a record evicted and warmed again cannot excuse restarts for ever. Bounded by the
    /// vault's record count.
    credited: std::collections::BTreeSet<(EpochRecordKind, [u8; 32])>,
    /// Restarts excused as progress so far, capped at [`MAX_PROGRESS_RESTARTS`].
    progress_restarts: usize,
}

/// The most restarts one job may have excused as progress (C-3 runtime 15.9, M2's ceiling).
///
/// A restart whose attempt warmed a record it found cold is progress: the next cursor finds that
/// record warm, so the attempt's validation work is kept, not lost (15.8, MEDIUM-3). Each such
/// restart warms at least one record not credited before, so this ceiling is reached only by a
/// vault with more cold records than it, under writes between turns. Past it, restarts are charged
/// against [`MAX_INVENTORY_RESTARTS`] as before, and the job backs off. This remains a 64-progress
/// ceiling even though the cumulative receive inventory now admits 1024 records: sustained
/// overtaking must not enlarge a worker's restart allowance with the vault's cardinality. A
/// larger vault may back off before warming every record. Full-vault owners must review their
/// own ceiling rather than assuming this covers 65,536 records (review LOW-2).
pub(crate) const MAX_PROGRESS_RESTARTS: usize = 64;

impl EpochInventoryJob {
    /// How many charged restarts this job has used, for tests that tell a charged restart from an
    /// uncharged refresh.
    #[cfg(test)]
    pub(crate) fn restarts_for_test(&self) -> usize {
        self.restarts
    }

    /// How many restarts this job has had excused as progress.
    #[cfg(test)]
    pub(crate) fn progress_restarts_for_test(&self) -> usize {
        self.progress_restarts
    }
}

/// Whether an overtaken attempt's restart is excused as progress, crediting what it warmed either
/// way (C-3 runtime 15.8, MEDIUM-3). `warmed` is what the overtaken cursor itself memoized from
/// cold; only a record not yet credited in this job counts, and only while the job is under
/// [`MAX_PROGRESS_RESTARTS`]. The one rule every restart point applies, so they cannot disagree.
fn excused_as_progress(
    credited: &mut std::collections::BTreeSet<(EpochRecordKind, [u8; 32])>,
    progress_restarts: &mut usize,
    warmed: Vec<(EpochRecordKind, [u8; 32])>,
) -> bool {
    let mut progressed = false;
    for key in warmed {
        progressed |= credited.insert(key);
    }
    if progressed && *progress_restarts < MAX_PROGRESS_RESTARTS {
        *progress_restarts += 1;
        true
    } else {
        false
    }
}

/// What one step of an inventory job did.
#[derive(Debug)]
pub enum EpochInventoryStep {
    /// Ordinary progress.
    Stepped(EpochStorageScanProgress),
    /// A record is parked. Take it, validate it detached, install it, then step again.
    Parked,
    /// A write overtook the scan and it has been started again. Nothing is lost except the work
    /// already done; the restart budget is one smaller.
    Restarted,
    /// The restart budget is spent. Back off and try the whole attempt later.
    Unstable,
}

/// What finishing an inventory job produced.
pub enum EpochInventoryOutcome {
    Complete(Box<EpochStorageInventory>),
    /// Overtaken between the last step and the inventory being issued. The job comes back with
    /// a fresh cursor and one less restart.
    Restarted(Box<EpochInventoryJob>),
    /// The restart budget is spent.
    Unstable,
}

/// Sync-repairs this mount has already made durable (I-4 audit M-3), for
/// [`ServerStore::sync_intent_unless_durable`].
///
/// Each entry is a path, the length that was synced, and `inventory_generation` as it stands
/// since that sync. While the token is still that one, I-4 says no five-family file has been
/// created, replaced, renamed, unlinked or synced since, except by flushes this memo itself
/// carried entries across (see `note`), so the same file at the same length is exactly what was
/// made durable and a repeat sync can be skipped. The token is what makes this exact; the length
/// is a cheap second check. Any other five-family write rotates the token and makes every entry
/// stale at once.
#[derive(Default)]
pub(in crate::store) struct RepeatSyncMemo {
    entries: Vec<(std::path::PathBuf, u64, std::sync::Arc<()>)>,
}

/// Enough for every completed-handoff target a peer is likely to poll in turn. A peer cycling
/// through more than this evicts entries before they are reused, and each serve then flushes
/// and rotates again: the pre-memo behaviour, bounded, and recorded as a residual.
const REPEAT_SYNC_ENTRIES: usize = 64;

impl RepeatSyncMemo {
    fn is_durable(&self, path: &Path, bytes: u64, token: &std::sync::Arc<()>) -> bool {
        self.entries
            .iter()
            .any(|(p, b, t)| p == path && *b == bytes && std::sync::Arc::ptr_eq(t, token))
    }

    /// Record a successful flush of `path` that moved the token from `before` to `after`.
    ///
    /// Entries current at `before` are carried forward to `after`, which is sound because the
    /// only five-family operation between the two tokens is this flush, and it changes no file's
    /// contents or names: `sync_intent` opens the existing file without create or truncate and
    /// syncs it and its parent. Without the carry the memo could never hold more than one entry,
    /// because each note follows its own rotation, and two completed targets served in turn
    /// would still rotate on every serve (review of this memo, HIGH). Entries stamped with any
    /// other token are stale for good and dropped, as is this path's previous entry.
    fn note(
        &mut self,
        path: &Path,
        bytes: u64,
        before: &std::sync::Arc<()>,
        after: &std::sync::Arc<()>,
    ) {
        self.entries.retain_mut(|(p, _, t)| {
            if p == path || !std::sync::Arc::ptr_eq(t, before) {
                return false;
            }
            *t = after.clone();
            true
        });
        if self.entries.len() == REPEAT_SYNC_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push((path.to_owned(), bytes, after.clone()));
    }
}

impl EpochInventoryJob {
    /// Whether the current cursor has visited any entry, so a restart of it would lose work.
    pub(crate) fn has_progress(&self) -> bool {
        self.cursor.progress.visited_entries > 0
    }
}

/// See [`ServerStore::epoch_inventory_quiet_mark`]. Holds the token only so it can be compared.
#[derive(Debug)]
pub struct EpochInventoryQuiet(std::sync::Arc<()>);

impl std::fmt::Debug for EpochInventoryJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpochInventoryJob")
            .field("profile", &self.profile)
            .field("restarts", &self.restarts)
            .field("progress_restarts", &self.progress_restarts)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for EpochInventoryOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Complete(_) => f.write_str("Complete(..)"),
            Self::Restarted(_) => f.write_str("Restarted(..)"),
            Self::Unstable => f.write_str("Unstable"),
        }
    }
}

/// Why a cursor operation failed, as a type rather than as a message.
///
/// Only an invalidation may be absorbed by a restart. Every other failure is the scan's own and
/// must surface: retrying a corrupt record or an exhausted rail would spend the budget hiding a
/// fault that is not going to fix itself, and would report "try again later" for something no
/// amount of waiting repairs.
///
/// This was a substring match on the error text. That recognised English rather than the event
/// "this cursor's generation no longer matches": an unrelated `Invalid` whose message happened
/// to contain the word would have consumed a restart and eventually become `Unstable`, and
/// rewording the genuine message would have silently disabled automatic restart. The public
/// surface is unchanged - `AppError` is not widened - because the distinction only needs to
/// survive as far as the job layer, which is inside this module.
enum CursorFailure {
    Invalidated(AppError),
    Fault(AppError),
}

impl CursorFailure {
    fn into_error(self) -> AppError {
        match self {
            Self::Invalidated(error) | Self::Fault(error) => error,
        }
    }
}

/// Everything one record's typed validation produces.
///
/// Returned rather than applied, so the validation can run somewhere other than where its
/// results are merged. The reference facts are keyed by the caller, which already holds the
/// record's authenticated `(server, document)`.
pub(in crate::store) struct ValidatedRecordBody {
    record: StorageRecord,
    cids: std::collections::BTreeSet<[u8; 32]>,
    /// Present for every authenticated Intents body, including a ledger with no overlay.
    intent: Option<EpochIntentInventoryFacts>,
    /// A Studio handoff metadata target this record *supplies*.
    metadata: Option<catcoms_replication::studio::StudioTarget>,
    /// A Studio handoff metadata target this record *depends on*.
    required: Option<catcoms_replication::studio::StudioTarget>,
}

impl ValidatedRecordBody {
    /// A cache hit: the record's typed validation already happened, and its reference facts were
    /// deliberately not cached, which is why a reference scan never consults the cache. An
    /// Intents hit restores the inventory facts the validation produced (C-3 runtime design 15.2),
    /// which `EpochIntentBudget::from_inventory` reads; every other family has none.
    fn accounting_only(record: StorageRecord, intent: Option<EpochIntentInventoryFacts>) -> Self {
        Self {
            record,
            cids: std::collections::BTreeSet::new(),
            intent,
            metadata: None,
            required: None,
        }
    }
}

/// Whether one record's typed validation can be **conservatively** bounded within `remaining_ms`.
///
/// Design 9.2 is explicit that `budget_ms` is not a preemption mechanism: checking elapsed time
/// after a long synchronous validator has returned does not enforce a boundary. So the decision
/// is made from what is known before the call - family, authenticated physical size, and whether
/// references are being collected - and **where cost cannot be conservatively classified, the
/// default is to detach**.
///
/// The rule is C-3 runtime design 14.2, calibrated from measurement 13.7 ("The uncached families
/// at their ceilings" in the status ledger): a measured worst rate per KiB, times the size, plus
/// a fixed part, times [`INLINE_SAFETY`], must fit in what remains of the slice, and never more
/// than [`INLINE_CAP_MS`]. A record is admitted only inside its family's envelope, which is the
/// largest size measured unless the family does no size-dependent work at all.
///
/// The asymmetry it relies on: detaching a cheap record costs an extra visit, while inlining an
/// expensive one is an unbounded custody hold. So it admits only what was measured.
/// - **Reference mode never inlines.** Intents' reference collection rebuilds a retained
///   branch's seed graph, so it is driven by structure like Studio, and no production reference
///   scan has a deadline to classify against (`creative_pinned_cids` steps unbudgeted).
/// - **Registry and Studio never inline.** Their cost is driven by structure: a 130 KB Studio
///   record of 128 frames costs about 240 ms.
///
/// The figures are from one host, in a release build. A debug build validates roughly ten times
/// slower, so its inline holds are not covered by this bound; nothing in production depends on
/// them. The decision itself is deterministic under a deterministic clock, but a test driven by
/// a real clock may see either outcome.
fn validation_fits(
    family: EpochRecordKind,
    size: u64,
    references: bool,
    remaining_ms: u64,
) -> bool {
    if references {
        return false;
    }
    let Some((rate_us_per_kib, envelope)) = inline_calibration(family) else {
        return false;
    };
    if size > envelope {
        return false;
    }
    let predicted_us =
        INLINE_FIXED_US.saturating_add(rate_us_per_kib.saturating_mul(size.div_ceil(1024)));
    // `remaining_ms` is a floored sample, so up to a millisecond of it may already be spent.
    let budget_ms = remaining_ms.saturating_sub(1).min(INLINE_CAP_MS);
    predicted_us.saturating_mul(INLINE_SAFETY) <= budget_ms.saturating_mul(1_000)
}

/// Whether a budgeted fresh validation must detach: the classifier says it does not fit, or the
/// store is a test store switched to detach everything. Kept as its own function so the switch is
/// an explicit alternative rather than a value smuggled through `remaining_ms`, which would stop
/// working for any family the rule ever admitted at a zero budget.
fn must_detach(
    store: &ServerStore,
    family: EpochRecordKind,
    size: u64,
    references: bool,
    remaining_ms: u64,
) -> bool {
    store.detaches_every_validation() || !validation_fits(family, size, references, remaining_ms)
}

/// Margin between a measured worst case and what is admitted: a slower machine, run-to-run
/// variance (quiet runs agreed within 10%; contended ones moved by up to 86%) and shape
/// uncertainty all come out of this one factor, so it should be re-derived per component once
/// the follow-up measurements in design 14.7 exist.
const INLINE_SAFETY: u64 = 4;
/// No inline validation is admitted against more than this, however much of the slice remains.
/// With [`INLINE_SAFETY`], an admitted record is predicted to take at most a quarter of it.
const INLINE_CAP_MS: u64 = 25;
/// The per-record constant. Every small record measured validated in under 16 us.
const INLINE_FIXED_US: u64 = 100;

/// `(rate in us per KiB, envelope in physical bytes)` for a family that may validate inline in
/// accounting mode, or `None` if it never does.
fn inline_calibration(family: EpochRecordKind) -> Option<(u64, u64)> {
    match family {
        // Measured to 4 MiB at 2.3 us per KiB, but only on opaque projections. The accounting
        // decode does work per item (each snapshot is re-encoded and hashed), so a structured
        // record may be several times denser. The envelope is held where the fixed part
        // dominates until structured shapes are measured: at 64 KiB even ten times the opaque
        // rate is under 2 ms.
        EpochRecordKind::Recovery => Some((3, 64 * 1024)),
        // Worst single sample 14.7 us per KiB (a Closing branch of 64 operations). The densest
        // shapes are entries, so a larger record, or a larger opaque seed, is cheaper per byte.
        EpochRecordKind::Intents => Some((16, 4_197_020)),
        // Not a byte rate: version-2 journals verify an Ed25519 signature per receipt during
        // decode, and only version-1 journals were measured. At most one signature fits in the
        // largest journal measured, and one verification fits inside the fixed part, so the
        // small envelope carries this bound, not the rate.
        EpochRecordKind::OwnerReceipts => Some((16, 747)),
        // The one envelope beyond what was measured (6 334 584 bytes), because accounting never
        // decodes the payload: `validate_record_body` only names and charges the record.
        EpochRecordKind::DraftArchive => Some((0, family.sealed_cap() as u64)),
        EpochRecordKind::Registry | EpochRecordKind::Studio => None,
    }
}

/// How [`memoize`] treats an entry already cached for the record.
#[derive(Clone, Copy)]
enum Memoize {
    /// An installed result for bytes this scan read and installed in one custody: replace.
    Replace,
    /// A result whose job was overtaken: never displace an entry put since the read.
    IfVacant,
}

/// The one place a validation result enters `inventory_cache` (C-3 runtime design 14.3).
///
/// Every family is memoized (15.2, M1), with what a hit returns through
/// [`ValidatedRecordBody::accounting_only`]: the accounting record and, for an Intents record,
/// its `EpochIntentInventoryFacts`. Without the facts, `EpochIntentBudget::from_inventory`, which
/// builds its Unconfirmed tally from them, would undercount live branches and mint too generous a
/// budget; the cache refuses an Intents entry without them. Sound for every family because
/// validation is a pure function of the bytes the entry's digest names (15.7).
///
/// Returns whether the cache was written.
fn memoize(
    store: &mut ServerStore,
    key: (EpochRecordKind, [u8; 32]),
    size: u64,
    digest: blake3::Hash,
    record: StorageRecord,
    intent: Option<EpochIntentInventoryFacts>,
    mode: Memoize,
) -> bool {
    match mode {
        Memoize::Replace => store
            .inventory_cache
            .put_validated(key, size, digest, record, intent),
        Memoize::IfVacant => store
            .inventory_cache
            .put_if_vacant(key, size, digest, record, intent),
    }
}

/// The authenticated identity shared by inventory traversal and writer-side warming.
///
/// Writers do not get to choose the cache key, server or document independently of the bytes
/// they persisted. Deriving all four here preserves the scan's exact binding and prevents a
/// caller-argument mix-up from creating a reusable validation entry for another record.
struct AuthenticatedRecordIdentity<'a> {
    scope: &'a [u8],
    server: u64,
    document: LogicalDocument,
    key: (EpochRecordKind, [u8; 32]),
    digest: blake3::Hash,
}

fn authenticated_record_identity<'a>(
    family: EpochRecordKind,
    plain: &'a [u8],
) -> Result<AuthenticatedRecordIdentity<'a>, AppError> {
    let mut decoder = Decoder::new(plain);
    let scope = decoder.get_bytes().map_err(invalid)?;
    let (server, document) = decode_record_scope(scope, family)?;
    Ok(AuthenticatedRecordIdentity {
        scope,
        server,
        document,
        key: (family, *blake3::hash(scope).as_bytes()),
        digest: blake3::hash(plain),
    })
}

impl ServerStore {
    /// Finish a byte-replacing write whose memo entry must come from the canonical validator.
    ///
    /// A failed validation after visible bytes is a writer bug, not a reason to turn a completed
    /// disk mutation into a new application failure. Debug/test builds fail loudly; production
    /// skips the optimization and returns the write's original result. `plain = None` is the
    /// deliberate test-hook substitution path: the original plaintext does not describe the
    /// bytes the hook persisted and therefore must not be cached.
    pub(in crate::store) fn finish_validated_inventory_write(
        &mut self,
        write: EpochWrite,
        family: EpochRecordKind,
        plain: Option<&[u8]>,
        size: u64,
    ) -> Result<(), AppError> {
        if write.visible() {
            if let Some(plain) = plain {
                let validated = (|| {
                    let identity = authenticated_record_identity(family, plain)?;
                    let body = validate_record_body(
                        family,
                        plain,
                        identity.scope,
                        identity.server,
                        &identity.document,
                        size,
                        false,
                    )?;
                    Ok::<_, AppError>((identity.key, identity.digest, body))
                })();
                match validated {
                    Ok((key, digest, body)) => {
                        let installed = memoize(
                            self,
                            key,
                            size,
                            digest,
                            body.record,
                            body.intent,
                            Memoize::Replace,
                        );
                        debug_assert!(installed, "a canonical writer warm was refused");
                    }
                    Err(error) => {
                        debug_assert!(
                            false,
                            "persisted {family:?} bytes failed their inventory validator: {error}"
                        );
                    }
                }
            }
        }
        write.finish()
    }

    /// Finish a Registry/Studio write using the live unit's already-computed accounting record.
    ///
    /// Restoring either family merely to warm it would put the expensive validation back under
    /// custody. Debug and test builds nevertheless compare the whole `StorageRecord` with the
    /// canonical validator on every warm; a divergence is a bug. Identity and digest always come
    /// from the plaintext, never from writer arguments.
    pub(in crate::store) fn finish_inventory_write_from_record(
        &mut self,
        write: EpochWrite,
        family: EpochRecordKind,
        plain: Option<&[u8]>,
        size: u64,
        record: StorageRecord,
    ) -> Result<(), AppError> {
        if write.visible() {
            if let Some(plain) = plain {
                match authenticated_record_identity(family, plain) {
                    Ok(identity) => {
                        #[cfg(any(test, debug_assertions))]
                        match validate_record_body(
                            family,
                            plain,
                            identity.scope,
                            identity.server,
                            &identity.document,
                            size,
                            false,
                        ) {
                            Ok(body) => debug_assert_eq!(
                                body.record, record,
                                "writer accounting diverged from inventory validation"
                            ),
                            Err(error) => debug_assert!(
                                false,
                                "persisted {family:?} bytes failed their inventory validator: {error}"
                            ),
                        }
                        let installed = memoize(
                            self,
                            identity.key,
                            size,
                            identity.digest,
                            record,
                            None,
                            Memoize::Replace,
                        );
                        debug_assert!(installed, "a writer-facts warm was refused");
                    }
                    Err(error) => {
                        debug_assert!(
                            false,
                            "persisted {family:?} bytes have an invalid inventory identity: {error}"
                        );
                    }
                }
            }
        }
        write.finish()
    }
}

/// One Studio record's inventory validation, computed off custody over plaintext the caller holds
/// and keyed exactly as the scan keys it (Flow R, design 6.4.2, R2 and R3).
///
/// A detached stage that already has a record's authenticated plaintext runs this alongside its
/// own work, and the next custody visit memoizes the result before it builds a budget. Without
/// that, the synchronous scan behind every handoff budget would validate the cold record inline,
/// and a Studio validation is a full `restore_scoped`: the very restore the stage was detached to
/// keep off custody (design 6.4.3, HIGH-2).
pub(crate) struct StudioInventoryWarmth {
    key: (EpochRecordKind, [u8; 32]),
    size: u64,
    digest: blake3::Hash,
    record: StorageRecord,
}

impl std::fmt::Debug for StudioInventoryWarmth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StudioInventoryWarmth { .. }")
    }
}

/// The scan's own steps for one Studio record, without the store: the scope from the plaintext's
/// first field, the server and document derived from it, the record key `blake3(scope)`, the
/// digest `blake3(plaintext)`, and [`validate_record_body`] in accounting mode. `size` is the
/// record's physical size, as the scan reads it from the file. Pure, so it can run on a worker.
///
/// **What makes memoizing it sound:** the cache answers only an exact (key, physical size,
/// plaintext digest) match, so this entry can only ever serve the bytes it was computed from, and
/// for those bytes it is exactly what the scan would compute.
pub(in crate::store) fn studio_inventory_warmth(
    plain: &[u8],
    size: u64,
) -> Result<StudioInventoryWarmth, AppError> {
    let mut d = Decoder::new(plain);
    let scope = d.get_bytes().map_err(invalid)?;
    let (server, document) = decode_record_scope(scope, EpochRecordKind::Studio)?;
    let body = validate_record_body(
        EpochRecordKind::Studio,
        plain,
        scope,
        server,
        &document,
        size,
        false,
    )?;
    Ok(StudioInventoryWarmth {
        key: (EpochRecordKind::Studio, *blake3::hash(scope).as_bytes()),
        size,
        digest: blake3::hash(plain),
        record: body.record,
    })
}

impl ServerStore {
    /// Memoize a [`StudioInventoryWarmth`], never displacing an entry already cached for that
    /// record (C-3 runtime 14.3's `IfVacant`). Returns whether the cache was written.
    ///
    /// `IfVacant` assumes the read that produced the result has already evicted any cached
    /// version those bytes contradict, as the scan does on every read. A caller that read the
    /// record outside a scan must do that itself, with [`Self::evict_stale_studio_inventory`],
    /// or a stale entry silently refuses the install.
    pub(in crate::store) fn warm_studio_inventory(
        &mut self,
        warmth: StudioInventoryWarmth,
    ) -> bool {
        memoize(
            self,
            warmth.key,
            warmth.size,
            warmth.digest,
            warmth.record,
            None,
            Memoize::IfVacant,
        )
    }

    /// Forget what a restart forgets of Studio work reuse, without reopening the vault (which
    /// would also cost a receiver its watches and its mount): every memoized validation, and the
    /// retained source graph. Both are needed: retaining a source also caches its inventory
    /// footprint (`cache_studio_source_footprint`), so a retained graph alone re-warms the cache.
    /// Forget every memoized validation and nothing else, for a test outside the store whose
    /// subject needs records cold after a synchronous scan has read them. Since C-3 runtime 15.2
    /// (M1) such a scan, an explicit access's included, memoizes every family's records, so a
    /// job started after it finds nothing to park.
    #[cfg(test)]
    pub(crate) fn forget_inventory_memo_for_test(&mut self) {
        self.inventory_cache.clear_for_test();
    }

    /// Install and inspect one real Studio validation in tests that need a deliberately stale
    /// memo. The input still passes the production accounting validator; this is not a way to
    /// invent cache contents that no scan could have produced.
    #[cfg(test)]
    pub(crate) fn install_studio_inventory_memo_for_test(
        &mut self,
        plain: &[u8],
        size: u64,
    ) -> bool {
        let warmth = studio_inventory_warmth(plain, size)
            .expect("the test Studio record must be valid inventory input");
        self.warm_studio_inventory(warmth)
    }

    #[cfg(test)]
    pub(crate) fn holds_studio_inventory_memo_for_test(&mut self, plain: &[u8], size: u64) -> bool {
        let warmth = studio_inventory_warmth(plain, size)
            .expect("the test Studio record must be valid inventory input");
        self.inventory_cache
            .get(warmth.key, warmth.size, warmth.digest)
            .is_some()
    }

    #[cfg(test)]
    pub(crate) fn forget_warm_studio_state_for_test(&mut self) {
        self.inventory_cache.clear_for_test();
        self.studio_source = None;
    }

    /// The scan's read discipline for a Studio record read outside a scan: evict a cached
    /// validation that these bytes (by physical size and plaintext digest) contradict, which can
    /// never hit again (design 6.4.2's re-review, M-1). Flow R's capture runs this, so the warm
    /// install R3 makes later is not refused by a version H1's or H5's scan cached before H5
    /// rewrote the source.
    pub(in crate::store) fn evict_stale_studio_inventory(
        &mut self,
        scope: &[u8],
        size: u64,
        digest: blake3::Hash,
    ) {
        self.inventory_cache.evict_mismatch(
            (EpochRecordKind::Studio, *blake3::hash(scope).as_bytes()),
            size,
            digest,
        );
    }
}

#[cfg(test)]
thread_local! {
    static INLINE_STUDIO_VALIDATIONS: std::cell::RefCell<Vec<[u8; 32]>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// How many times a scan on this thread validated the Studio record whose scope hashes to
/// `scope_hash` inline, under custody. Each one is a full source restore that
/// `studio_full_restores_for_test` does not count (design 6.4.3, HIGH-2), so a test that claims
/// "no restore of this source under custody" must read both. Per record, because a cold vault's
/// other records are validated inline by any synchronous scan, which is not what such a test is
/// about (the re-review's L-3).
#[cfg(test)]
pub(crate) fn inline_studio_validations_for_test(scope_hash: [u8; 32]) -> usize {
    INLINE_STUDIO_VALIDATIONS
        .with(|seen| seen.borrow().iter().filter(|h| **h == scope_hash).count())
}

#[cfg(test)]
thread_local! {
    static INLINE_REGISTRY_VALIDATIONS: std::cell::RefCell<Vec<[u8; 32]>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The Registry counterpart of [`inline_studio_validations_for_test`]: how many times a scan on
/// this thread validated the bucket whose scope hashes to `scope_hash` inline, under custody. A
/// repair job's S3 memoizes its rebuilt bucket first, so its budget's scan must not count one
/// (PR #37 review LOW-1).
#[cfg(test)]
pub(crate) fn inline_registry_validations_for_test(scope_hash: [u8; 32]) -> usize {
    INLINE_REGISTRY_VALIDATIONS
        .with(|seen| seen.borrow().iter().filter(|h| **h == scope_hash).count())
}

/// The typed validation of one authenticated record body, for every family.
///
/// **Pure by construction**: authenticated plaintext and its already-checked identity in,
/// accounting and reference facts out. No `ServerStore`, no device key, no MLS secret, no I/O.
/// That is not an incidental property - it is what lets C-3 run this stage detached, in a visit
/// other than the one that read the bytes, which is the whole basis for bounding custody when a
/// single cold Registry or Studio record's validation would otherwise dominate a step.
///
/// Extracting it also makes the claim checkable rather than asserted: if this signature ever
/// needs the store back, detachment has stopped being sound and the compiler says so.
#[allow(clippy::too_many_arguments)]
pub(in crate::store) fn validate_record_body(
    family: EpochRecordKind,
    plain: &[u8],
    scope: &[u8],
    server: u64,
    document: &LogicalDocument,
    size: u64,
    references: bool,
) -> Result<ValidatedRecordBody, AppError> {
    let mut cids = std::collections::BTreeSet::new();
    let mut intent = None;
    let mut metadata = None;
    let mut required = None;
    let record = match family {
        EpochRecordKind::Recovery => {
            let state = EpochRecoveryState::decode(plain, scope, document)?;
            if references {
                cids.extend(super::super::creative_references::recovery_cids(
                    document, &state,
                )?);
            }
            recovery_record(scope, state.footprint(size)?)
        }
        EpochRecordKind::OwnerReceipts => {
            epoch_owner::EpochOwnerReceiptState::decode(plain, scope, document)?;
            epoch_owner::storage_record(server, document, scope, size)?
        }
        EpochRecordKind::Intents => {
            // Accounting and reference collection need the ledger, the handoff metadata target
            // and the overlay's seed-derived base CIDs, never its replayed projection. A
            // retained branch would otherwise be fully reconstructed on every five-family scan
            // in the vault, including scans for unrelated documents.
            let state = epoch_intents::EpochIntentState::decode_structural(plain, scope, document)?;
            intent = Some(EpochIntentInventoryFacts {
                provenance: state.live_overlay_provenance(),
                charged_bytes: size,
            });
            if references {
                if let Some(held) = state.handoff_metadata() {
                    metadata = Some(held.target());
                }
                if let Some(overlay) = state.overlay() {
                    cids.extend(overlay.base_blob_cids().map_err(invalid)?);
                }
                if matches!(
                    document.doc_type,
                    DocType::StudioIndex | DocType::StudioObject
                ) {
                    for (_, intent) in state.pending() {
                        cids.extend(
                            catcoms_replication::studio::operation_blob_cid(&intent.operation)
                                .map_err(invalid)?,
                        );
                    }
                } else if document.doc_type != DocType::DocRegistry {
                    return Err(invalid("unsupported creative reference family"));
                }
            }
            epoch_intents::storage_record(server, document, scope, size)?
        }
        EpochRecordKind::DraftArchive => {
            // The seam authenticates, names and accounts an archive without knowing what is
            // inside it. A reference scan is the one case that cannot proceed on that basis: its
            // deletion-protection set would omit the archive's CIDs and archived pixels would be
            // reclaimed, destroying the preservation guarantee. The seam therefore failed closed
            // for EVERY archive until the collector existed.
            //
            // That refusal is NARROWED here, not removed. `inventory_references` still refuses an
            // archive whose bounded canonical payload will not decode, which is the rule every
            // other family applies to a corrupt record; what it no longer refuses is an archive
            // it can read.
            //
            // An accounting-only scan still reads and authenticates the file, as it does for
            // every family; what it does not do is decode or interpret the archive payload. That
            // distinction matters at an I/O boundary and is not the same as touching nothing.
            if references {
                let inspected = epoch_draft_archive::inventory_references(
                    plain, server, document, scope, size,
                )?;
                cids.extend(inspected.cids);
                inspected.record
            } else {
                epoch_draft_archive::storage_record(server, document, scope, size)?
            }
        }
        EpochRecordKind::Registry => {
            super::super::epoch_registry::inventory_record(plain, server, document, scope, size)?
        }
        EpochRecordKind::Studio => {
            if references {
                let inspected = super::super::epoch_studio::inventory_references(
                    plain, server, document, scope, size,
                )?;
                cids.extend(inspected.cids);
                required = inspected.required_metadata;
                inspected.record
            } else {
                super::super::epoch_studio::inventory_record(plain, server, document, scope, size)?
            }
        }
    };
    Ok(ValidatedRecordBody {
        record,
        cids,
        intent,
        metadata,
        required,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_replication::RecoveryReason;
    use catcoms_rt::ManualClock;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    mod performance;

    fn open(path: &Path) -> ServerStore {
        ServerStore::open(path, b"inventory-test", &mut ChaCha20Rng::seed_from_u64(1)).unwrap()
    }

    fn document(group: &[u8], key: &[u8]) -> LogicalDocument {
        LogicalDocument::new(group.to_vec(), DocType::StudioObject, key.to_vec()).unwrap()
    }

    /// I-4's two directions, which are not symmetric.
    ///
    /// Rotation must happen before the first possible I/O of any operation that can touch an
    /// inventoried record, and must **not** happen for anything else. Over-rotation costs a
    /// rescan; under-rotation silently keeps a captured inventory valid across a mutation it
    /// never saw, which is the only unsafe direction and the reason the guard is a type-level
    /// prerequisite rather than a convention.
    ///
    /// The negative half is as load-bearing as the positive one: a token that rotated on reads
    /// would make a cross-visit cursor die on ordinary activity, which is precisely why
    /// `studio_generation` could not be reused for this.
    #[test]
    fn taking_the_mutation_guard_rotates_the_inventory_generation_and_reading_does_not() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());

        let before = store.inventory_generation();
        // A read of the same token is not an operation.
        let again = store.inventory_generation();
        assert!(
            std::sync::Arc::ptr_eq(&before, &again),
            "reading the token rotated it"
        );

        // The guard is the only way to reach an inventoried-family primitive, and taking it
        // rotates before the caller can perform any I/O at all.
        store.epoch_mutation_guard();
        let after = store.inventory_generation();
        assert!(
            !std::sync::Arc::ptr_eq(&before, &after),
            "taking the mutation guard did not rotate the inventory generation, so a captured \
             inventory would survive a write it never saw"
        );

        // Rotation is monotonic: dropping the guard does not restore the previous token, and a
        // second guard moves it again rather than returning to any earlier value.
        store.epoch_mutation_guard();
        let third = store.inventory_generation();
        assert!(!std::sync::Arc::ptr_eq(&after, &third));
        assert!(!std::sync::Arc::ptr_eq(&before, &third));
    }

    /// A parked cursor refuses on **any** guard rotation, whatever family caused it.
    ///
    /// This is what makes N17's per-family matrix a matrix of *writer* obligations rather than of
    /// cursor ones. `check_not_invalidated` compares one thing - `Arc::ptr_eq` between the
    /// cursor's captured generation and the store's current one - and that comparison carries no
    /// family information at all. So a cursor cannot refuse for Recovery and fail to refuse for
    /// DraftArchive: either the writer rotated the token or it did not.
    ///
    /// Driven by the guard alone, with **no family writer involved**, because that is the whole
    /// point. The other cursor tests each drive a real writer and therefore prove two things at
    /// once - that the writer rotates, and that the cursor refuses. Separating them says which
    /// half a new family actually needs: only the first.
    ///
    /// Concretely, this retires a gap this ledger recorded wrongly. "DraftArchive is not covered
    /// by N17" was read as needing a sixth parked-cursor test. It does not. What DraftArchive
    /// needs is a rotation assertion on its *writer* - its release path already has one - and the
    /// cursor side follows from here for that family and every future one.
    #[test]
    fn a_parked_cursor_refuses_after_a_bare_guard_rotation_with_no_family_writer() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"agnostic");
        stage(&mut store, 7, &doc, 1);

        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        store
            .step_epoch_storage_scan(&mut cursor, 1, None)
            .expect("control: a fresh cursor steps");

        // The rotation, with nothing written. No record changes on disk; only the token moves.
        store.epoch_mutation_guard();

        let refused = store
            .step_epoch_storage_scan(&mut cursor, 1, None)
            .expect_err("a cursor whose token was rotated must refuse to resume");
        // The invalidation refusal, which is a *different* message from the rail-violation one.
        // A cursor that hit an accounting rail is poisoned and says "restart required"; a cursor
        // overtaken by a mutation says this. Asserting the wrong one would let a rail bug
        // masquerade as an invalidation, and this test would still pass.
        assert!(
            refused
                .to_string()
                .contains("invalidated by a concurrent record mutation"),
            "unexpected refusal: {refused}"
        );
        // Discriminated, not merely `is_err()`. `finish_with` refuses an incomplete scan whether
        // or not it was invalidated, and this cursor stepped once over a multi-entry directory -
        // so a bare `is_err()` here holds with the invalidation check deleted. That is precisely
        // the "a different refusal masquerading" failure the message assertion above exists to
        // avoid, and the first version of this test committed it two lines later.
        let at_finish = store
            .finish_epoch_storage_scan(cursor)
            .expect_err("a cursor refused at step must also refuse to issue an inventory");
        assert!(
            at_finish.to_string().contains("invalidated"),
            "finish refused for the wrong reason, so this would pass with the invalidation check \
             removed: {at_finish}"
        );

        // And the positive control: without a rotation the same sequence completes, so the
        // refusal above is attributable to the guard and not to the fixture or the step count.
        let mut quiet = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        while !store
            .step_epoch_storage_scan(&mut quiet, 1, None)
            .expect("no rotation, so no refusal")
            .complete
        {}
        store
            .finish_epoch_storage_scan(quiet)
            .expect("an uninterrupted cursor issues its inventory");
    }

    /// N17's per-family obligation, for the families converted so far.
    ///
    /// The guard test above proves the mechanism; this proves the mechanism is actually *on* the
    /// path a real writer takes. Those are different claims, and only the second one is what a
    /// cross-visit cursor depends on. A writer that reaches disk some other way is exactly the
    /// case a correct central guard does not cover, which is why the design pairs the choke point
    /// with an audited list rather than treating either as sufficient alone.
    ///
    /// Reads are asserted not to rotate in the same test, because a token that moved on reads
    /// would make a parked cursor die on ordinary activity rather than on a mutation.
    #[test]
    fn a_real_recovery_write_rotates_the_inventory_generation_and_a_scan_does_not() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let document = document(b"group", b"doc");

        let before = store.inventory_generation();
        stage(&mut store, 7, &document, 1);
        let after = store.inventory_generation();
        assert!(
            !std::sync::Arc::ptr_eq(&before, &after),
            "a recovery write did not rotate the inventory generation, so an inventory captured \
             before it would still be treated as current. This exercises `update_epoch_recovery`; \
             the accounted writer is a separate path, covered by its own test"
        );

        // A full scan is a read. It must leave the token alone, or nothing could ever be
        // scanned across visits.
        let quiet = store.inventory_generation();
        let _ = collect_with(&mut store, EpochInventoryCoverage::RecoveryOnly);
        assert!(
            std::sync::Arc::ptr_eq(&quiet, &store.inventory_generation()),
            "scanning rotated the token, which would make every cross-visit scan self-invalidating"
        );

        // A second write moves it again, so the token tracks writes rather than latching once.
        stage(&mut store, 7, &document, 2);
        assert!(!std::sync::Arc::ptr_eq(
            &after,
            &store.inventory_generation()
        ));
    }

    fn stage(store: &mut ServerStore, server: u64, document: &LogicalDocument, epoch: u64) {
        let snapshot = RecoverySnapshot {
            doc_type: document.doc_type,
            logical_key: document.logical_key.clone(),
            epoch,
            base_close_record_hash: None,
            reason: RecoveryReason::Excluded,
            projection: b"private recovery picture".to_vec(),
            tombstones: vec![],
            elements: vec![],
            conflicts: vec![],
            applied_ops: vec![],
        };
        store
            .update_epoch_recovery(
                server,
                document,
                EpochRecoveryAction::Stage(snapshot),
                &ManualClock::new(epoch),
                &mut ChaCha20Rng::seed_from_u64(epoch),
            )
            .unwrap();
    }

    /// Drive one scan to EOF at an explicit coverage.
    fn collect_with(
        store: &mut ServerStore,
        coverage: EpochInventoryCoverage,
    ) -> EpochStorageInventory {
        let mut scan = store.scan_epoch_files(coverage).unwrap();
        while !scan.step().unwrap().complete {}
        scan.finish().unwrap()
    }

    fn collect(store: &mut ServerStore) -> Result<EpochStorageInventory, AppError> {
        let mut scan = store.scan_epoch_recovery()?;
        loop {
            let before = scan.cursor.progress;
            let after = scan.step()?;
            assert!(after.visited_entries - before.visited_entries <= ENTRIES_PER_STEP);
            assert!(after.recovery_records - before.recovery_records <= 1);
            assert!(
                after.authenticated_bytes - before.authenticated_bytes <= MAX_SEALED_BYTES as u64
            );
            if after.complete {
                break;
            }
        }
        scan.finish()
    }

    #[test]
    fn an_empty_vault_becomes_a_completed_empty_inventory_only_at_eof() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        assert!(store.scan_epoch_recovery().unwrap().finish().is_err());
        let mut scan = store.scan_epoch_recovery().unwrap();
        let first = scan.step().unwrap();
        assert!(first.complete);
        assert_eq!(first.visited_entries, 0);
        assert_eq!(scan.step().unwrap(), first);
        let inventory = scan.finish().unwrap();
        assert_eq!(inventory.records().len(), 0);
        assert_eq!(inventory.orphans().len(), 0);
        assert!(inventory
            .records_for_server(7, b"group")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn discovery_recovers_full_scope_and_physical_pools_without_a_registry_after_restart() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"first-group", b"private-key");
        let reused = document(b"different-group", b"private-key");
        for epoch in 1..=3 {
            stage(&mut store, 7, &doc, epoch);
        }
        stage(&mut store, 7, &reused, 1);
        stage(&mut store, 8, &doc, 1);
        // Legacy files need not be valid recovery ciphertext and are never read as such.
        fs::write(root.path().join("servers/7.bin"), b"legacy opaque bytes").unwrap();
        let expected = store
            .epoch_recovery_inventory_record(7, &doc)
            .unwrap()
            .unwrap();
        drop(store);
        let mut store = open(root.path());
        let inventory = collect(&mut store).unwrap();
        assert_eq!(inventory.records().len(), 3);
        assert_eq!(
            inventory.records_for_server(7, b"first-group").unwrap(),
            vec![expected]
        );
        assert_eq!(
            inventory
                .records_for_server(7, b"different-group")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            inventory
                .records_for_server(8, b"first-group")
                .unwrap()
                .len(),
            1
        );
        assert!(expected.footprint.settlement > 0);
        assert!(inventory
            .records_for_server(9, b"first-group")
            .unwrap()
            .is_empty());
        assert!(inventory.records_for_server(7, b"").is_err());
        let debug = format!(
            "{inventory:?} {:?}",
            inventory.records().collect::<Vec<_>>()
        );
        for private in ["private-key", "first-group", "private recovery picture"] {
            assert!(!debug.contains(private));
        }
    }

    #[test]
    fn orphan_attribution_is_order_independent_and_counts_empty_and_partial_copies() {
        for temp_first in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let mut store = open(root.path());
            let doc = document(b"group", b"cat");
            let final_path = store.epoch_recovery_path(&scope_bytes(7, &doc).unwrap());
            let empty = staging_candidate_for_test(&final_path, 900);
            let partial = staging_candidate_for_test(&final_path, 901);
            if !temp_first {
                stage(&mut store, 7, &doc, 1);
            }
            fs::write(&empty, []).unwrap();
            fs::write(&partial, b"not a complete sealed record").unwrap();
            if temp_first {
                stage(&mut store, 7, &doc, 1);
            }
            let inventory = collect(&mut store).unwrap();
            assert_eq!(inventory.unresolved_orphans(), 0);
            assert_eq!(inventory.orphans().len(), 2);
            let records = inventory.records_for_server(7, b"group").unwrap();
            assert_eq!(records.len(), 3);
            let final_record = store
                .epoch_recovery_inventory_record(7, &doc)
                .unwrap()
                .unwrap();
            let budget = EpochStorageBudget::from_inventory(
                StorageScope::new(7, b"group").unwrap(),
                records,
            )
            .unwrap();
            assert_eq!(budget.usage().content, final_record.footprint.content);
            assert_eq!(
                budget.usage().settlement,
                b"not a complete sealed record".len() as u64
            );
            assert!(empty.exists());
            assert_eq!(fs::read(&partial).unwrap(), b"not a complete sealed record");
            assert!(
                !format!("{:?}", inventory.orphans().collect::<Vec<_>>()).contains("mewtual-stage")
            );
        }
    }

    #[test]
    fn orphan_without_verified_destination_blocks_all_server_composition_and_is_not_promoted() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"cat");
        stage(&mut store, 7, &doc, 1);
        let source = store.epoch_recovery_path(&scope_bytes(7, &doc).unwrap());
        let orphan = staging_candidate_for_test(&source, 999);
        fs::rename(&source, &orphan).unwrap();
        let inventory = collect(&mut store).unwrap();
        assert_eq!(inventory.records().len(), 0);
        assert_eq!(inventory.unresolved_orphans(), 1);
        for server in [7, 8] {
            assert!(inventory.records_for_server(server, b"group").is_err());
        }
        assert!(!source.exists());
        assert!(orphan.exists());
        assert_eq!(
            inventory.orphans().next().unwrap().name(),
            orphan.file_name().unwrap().to_str().unwrap()
        );
    }

    #[test]
    fn incomplete_cancelled_or_failed_scans_never_return_a_completed_inventory() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"cat");
        stage(&mut store, 7, &doc, 1);
        assert!(store.scan_epoch_recovery().unwrap().finish().is_err());
        let mut scan = store.scan_epoch_recovery().unwrap();
        assert!(!scan.step().unwrap().complete); // One body is the entire step's parse budget.
        drop(scan);
        assert_eq!(collect(&mut store).unwrap().records().len(), 1);
        let mut scan = store.scan_epoch_recovery().unwrap();
        scan.cursor.record_limit = 0;
        assert!(scan.step().is_err());
        scan.cursor.record_limit = MAX_ACCOUNTED_RECORDS;
        assert!(scan.step().is_err()); // Increasing a test rail cannot unpoison the job.
        assert!(scan.finish().is_err());
    }

    #[test]
    fn traversal_and_bytes_have_independent_fail_closed_limits() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for id in 0..(ENTRIES_PER_STEP + 1) {
            fs::write(root.path().join("servers").join(format!("{id}.bin")), []).unwrap();
        }
        let mut scan = store.scan_epoch_recovery().unwrap();
        scan.cursor.entry_limit = ENTRIES_PER_STEP;
        let step = scan.step().unwrap();
        assert_eq!(step.visited_entries, ENTRIES_PER_STEP);
        assert!(!step.complete);
        assert!(scan.step().is_err());
        assert!(scan.finish().is_err());
        let doc = document(b"group", b"cat");
        stage(&mut store, 7, &doc, 1);
        let bytes = store
            .epoch_recovery_inventory_record(7, &doc)
            .unwrap()
            .unwrap()
            .footprint
            .total()
            .unwrap();
        let mut scan = store.scan_epoch_recovery().unwrap();
        scan.cursor.byte_limit = bytes - 1;
        while scan.step().is_ok() {}
        assert_eq!(scan.cursor.progress.authenticated_bytes, 0);
        assert!(scan.finish().is_err());
    }

    #[test]
    fn studio_automatic_inventory_caps_before_unrelated_source_authentication() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        // An unrelated large registry record must refuse on metadata size, even if its body
        // is corrupt. No decrypt, Automerge reconstruction or partial inventory is allowed.
        let name = format!("{}.registry-epoch", "00".repeat(32));
        fs::write(
            root.path().join("servers").join(name),
            vec![0; 256 * 1024 + 1],
        )
        .unwrap();
        let mut scan = store.scan_studio_receive_inventory().unwrap();
        assert_eq!(scan.cursor.entry_limit, 1024);
        assert_eq!(scan.cursor.record_limit, 1024);
        assert_eq!(scan.cursor.byte_limit, STUDIO_RECEIVE_READ_BYTES);
        assert_eq!(scan.cursor.cold_byte_limit, Some(STUDIO_RECEIVE_COLD_BYTES));
        let error = loop {
            match scan.step() {
                Err(error) => break error.to_string(),
                Ok(p) => assert!(!p.complete, "oversized registry record was skipped"),
            }
        };
        assert!(error.contains("byte limit"), "{error}");
        assert_eq!(scan.cursor.progress.authenticated_bytes, 0);
        assert!(scan.finish().is_err());
    }

    #[test]
    fn studio_receive_inventory_supports_more_than_64_authenticated_vault_records() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        // All local servers contribute to this inventory; 64 is not a document-count limit.
        for id in 0u64..70 {
            let doc = document(b"group", &id.to_be_bytes());
            stage(&mut store, 7 + id % 2, &doc, 1);
        }
        let mut scan = store.scan_studio_receive_inventory().unwrap();
        let mut visits = 0;
        while !scan.step().unwrap().complete {
            visits += 1;
        }
        assert!(
            visits >= 70,
            "each cursor step remains limited to one record"
        );
        let inventory = scan.finish().unwrap();
        assert_eq!(inventory.records().len(), 70);
        assert_eq!(inventory.records_for_server(7, b"group").unwrap().len(), 35);
        assert_eq!(inventory.records_for_server(8, b"group").unwrap().len(), 35);
    }

    #[test]
    fn a_caught_parser_panic_cannot_skip_an_entry_and_finish_the_scan() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let mut scan = store.scan_epoch_recovery().unwrap();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan.cursor
                .guarded_step(scan.store, ENTRIES_PER_STEP, None, |_, _, _, _| {
                    panic!("injected parser panic")
                })
        }))
        .is_err());
        assert!(scan.step().is_err());
        assert!(scan.finish().is_err());
    }

    #[test]
    fn zero_byte_orphans_still_exhaust_the_metadata_rail() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let destination =
            store.epoch_recovery_path(&scope_bytes(7, &document(b"g", b"k")).unwrap());
        for id in 0..3 {
            fs::write(staging_candidate_for_test(&destination, id), []).unwrap();
        }
        let mut scan = store.scan_epoch_recovery().unwrap();
        scan.cursor.record_limit = 2;
        assert!(scan.step().is_err());
        assert_eq!(scan.cursor.progress.orphan_files, 2);
        assert!(scan.finish().is_err());
    }

    #[test]
    fn malformed_oversized_aliased_and_misattributed_records_are_not_silently_omitted() {
        for mode in ["corrupt", "oversized", "wrong-hash", "alias", "directory"] {
            let root = tempfile::tempdir().unwrap();
            let mut store = open(root.path());
            let doc = document(b"group", b"cat");
            stage(&mut store, 7, &doc, 1);
            let path = store.epoch_recovery_path(&scope_bytes(7, &doc).unwrap());
            match mode {
                "corrupt" => fs::write(&path, [0; 40]).unwrap(),
                "oversized" => OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_len(MAX_SEALED_BYTES as u64 + 1)
                    .unwrap(),
                "wrong-hash" => fs::rename(
                    &path,
                    path.with_file_name(format!("{}.recovery", "01".repeat(32))),
                )
                .unwrap(),
                "alias" => {
                    // Two renames also exercise Windows' case-preserving filesystem reliably.
                    let temporary = path.with_file_name("rename-intermediate");
                    fs::rename(&path, &temporary).unwrap();
                    fs::rename(
                        temporary,
                        path.with_file_name(
                            path.file_name()
                                .unwrap()
                                .to_str()
                                .unwrap()
                                .to_ascii_uppercase(),
                        ),
                    )
                    .unwrap();
                }
                "directory" => {
                    fs::remove_file(&path).unwrap();
                    fs::create_dir(path).unwrap();
                }
                _ => unreachable!(),
            }
            assert!(collect(&mut store).is_err(), "{mode}");
        }
    }

    #[test]
    fn combined_zero_byte_metadata_rail_and_parser_poison_cover_both_namespaces() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for (id, suffix) in [
            (0, "recovery"),
            (1, "owner-receipts"),
            (2, "owner-receipts"),
        ] {
            let path = root
                .path()
                .join("servers")
                .join(format!("{}.{suffix}", "ab".repeat(32)));
            fs::write(staging_candidate_for_test(&path, id), []).unwrap();
        }
        let mut scan = store.scan_epoch_storage().unwrap();
        scan.cursor.record_limit = 2;
        assert!(scan.step().is_err());
        assert_eq!(scan.cursor.progress.orphan_files, 2);
        scan.cursor.record_limit = 3;
        assert!(scan.step().is_err());
        assert!(scan.finish().is_err());
        let mut scan = store.scan_epoch_storage().unwrap();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan.cursor
                .guarded_step(scan.store, ENTRIES_PER_STEP, None, |_, _, _, _| {
                    panic!("combined parser panic")
                })
        }))
        .is_err());
        assert!(scan.finish().is_err());
        // Compatibility mode includes just one of the exact same directory's three orphans.
        let legacy = collect(&mut store).unwrap();
        assert_eq!(legacy.coverage(), EpochInventoryCoverage::RecoveryOnly);
        assert_eq!(legacy.orphans().len(), 1);
    }

    #[test]
    fn filename_and_scope_grammars_are_exact_and_bounded() {
        let hash = "ab".repeat(32);
        assert!(matches!(
            recovery_name(OsStr::new(&format!("{hash}.recovery"))).unwrap(),
            Some(RecoveryName::Final(_))
        ));
        assert!(matches!(
            recovery_name(OsStr::new(&format!(
                ".{hash}.recovery.mewtual-stage-4294967295-18446744073709551615.tmp"
            )))
            .unwrap(),
            Some(RecoveryName::Temporary(_))
        ));
        for name in [
            format!("{hash}.RECOVERY"),
            format!("{}.recovery", hash.to_uppercase()),
            format!(".{hash}.recovery.mewtual-stage-01-1.tmp"),
            format!(".{hash}.recovery.mewtual-stage-1-+1.tmp"),
            format!(".{hash}.recovery.mewtual-stage-1-18446744073709551616.tmp"),
            format!(".{hash}.recovery.mewtual-stage-4294967296-1.tmp"),
            format!(".{hash}.recovery.mewtual-stage-1-1.TMP"),
            "unexpected.recovery.backup".into(),
        ] {
            assert!(recovery_name(OsStr::new(&name)).is_err(), "{name}");
        }
        assert!(recovery_name(OsStr::new("7.cache")).unwrap().is_none());
        for bad in [
            format!("{hash}.OWNER-RECEIPTS"),
            format!(".{hash}.owner-receipts.mewtual-stage-01-1.tmp"),
            format!(".{hash}.owner-receipts.mewtual-stage-1-+1.tmp"),
            format!(".{hash}.owner-receipts.mewtual-stage-4294967296-1.tmp"),
            format!(".{hash}.owner-receipts.mewtual-stage-1-18446744073709551616.tmp"),
        ] {
            assert!(storage_name(
                OsStr::new(&bad),
                EpochInventoryCoverage::RecoveryAndOwnerReceipts
            )
            .is_err());
            assert!(
                storage_name(OsStr::new(&bad), EpochInventoryCoverage::RecoveryOnly)
                    .unwrap()
                    .is_none()
            );
        }
        let doc = document(&[1; 256], &[2; 192]);
        let scope = scope_bytes(u64::MAX, &doc).unwrap();
        let owner_scope = epoch_owner::scope_bytes(u64::MAX, &doc).unwrap();
        assert_eq!(
            decode_record_scope(&owner_scope, EpochRecordKind::OwnerReceipts).unwrap(),
            (u64::MAX, doc.clone())
        );
        assert!(decode_record_scope(&scope, EpochRecordKind::OwnerReceipts).is_err());
        assert!(decode_record_scope(&owner_scope, EpochRecordKind::Recovery).is_err());
        assert_eq!(decode_scope(&scope).unwrap(), (u64::MAX, doc));
        let mut trailing = scope.clone();
        trailing.push(0);
        assert!(decode_scope(&trailing).is_err());
        assert!(decode_scope(b"wrong scope domain").is_err());
        let mut wrong = scope;
        wrong[4] ^= 1;
        assert!(decode_scope(&wrong).is_err());
    }

    /// The `DraftArchive` seam: physical identity of its own, accounting shared with Intents,
    /// and no knowledge of what an archive contains. Agent 2 builds the payload, the writer, the
    /// release path and the reference collector on top of this.
    ///
    /// The first half is the one that matters most: a vault with no archive file must behave
    /// exactly as it did before the variant existed.
    #[test]
    fn draft_archive_is_its_own_physical_family_sharing_the_intent_accounting_class() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"archive-group", b"private-key");
        stage(&mut store, 7, &doc, 1);

        // No archive file: every existing observation is unchanged, and the new counter is zero.
        let before = collect_with(
            &mut store,
            EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents,
        );
        let baseline: Vec<_> = before.records().map(|e| (e.kind, e.record)).collect();
        assert_eq!(baseline.len(), 1);
        assert_eq!(before.orphans().len(), 0);
        let baseline_budget = EpochIntentBudget::from_inventory(&before).unwrap();
        assert_eq!(baseline_budget.bytes(), 0);
        assert!(!epoch_files_absent(&root.path().join("servers")).unwrap());
        // Positive control for the fail-closed claim below: without an archive present, this
        // exact vault completes a full reference scan and installs a known set.

        // A directory holding ONLY an archive is not empty, which is what protects the cheap
        // empty-vault shortcut from starting a mount with an unprotected reference cache. The
        // same isolated vault is where the fail-closed reference claim is tested, because there
        // the only thing that can refuse a reference scan is the archive.
        let bare = tempfile::tempdir().unwrap();
        let mut spare = open(bare.path());
        assert!(epoch_files_absent(&bare.path().join("servers")).unwrap());
        spare
            .creative_pinned_cids()
            .expect("an empty vault must complete a reference scan");
        assert!(spare.creative_references_known());
        epoch_draft_archive::write_draft_archive_for_test(
            &spare,
            7,
            &doc,
            b"opaque archive body",
            &mut ChaCha20Rng::seed_from_u64(3),
        )
        .unwrap();
        assert!(!epoch_files_absent(&bare.path().join("servers")).unwrap());
        // A reference scan must not silently collect nothing from an archive it cannot read: an
        // installed protection set missing the archive's CIDs would make archived pixels
        // reclaimable, which is the preservation guarantee the archive exists to provide. The
        // control above proves this exact vault completed a reference scan before the archive
        // existed.
        //
        // The seam refused EVERY archive, because it had no collector. Agent 2's collector
        // narrowed that to refusing an archive whose bounded canonical payload will not decode,
        // which is what `b"opaque archive body"` is. The property this test guards is unchanged
        // and still holds; only the reason, and so the message, moved. Asserting the refusal
        // rather than its wording keeps this test honest across that narrowing, and
        // `an_undecodable_draft_archive_still_fails_a_reference_scan_closed` covers the same
        // property from the collector's side against a real branch.
        let refused = spare.creative_pinned_cids();
        assert!(
            refused.is_err(),
            "a reference scan installed a protection set for a vault holding an archive it \
             cannot read, so the archive's pixels are reclaimable: {refused:?}"
        );
        assert!(
            !spare.creative_references_known(),
            "a refused reference scan left protection claiming to be known"
        );
        drop(spare);

        // Now the same vault with an archive beside its recovery record.
        let path = epoch_draft_archive::write_draft_archive_for_test(
            &store,
            7,
            &doc,
            b"opaque archive body",
            &mut ChaCha20Rng::seed_from_u64(4),
        )
        .unwrap();
        let physical = fs::metadata(&path).unwrap().len();
        let after = collect_with(
            &mut store,
            EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents,
        );
        let archive = after
            .records()
            .find(|e| e.kind == EpochRecordKind::DraftArchive)
            .expect("the archive was not inventoried");
        assert_eq!(archive.server, 7);
        assert_eq!(archive.document, doc);
        assert_eq!(archive.record.footprint.content, physical);
        assert_eq!(archive.record.footprint.settlement, 0);
        assert_eq!(after.records().count(), baseline.len() + 1);
        // Everything that was there before is byte-identical, so the new family added a record
        // rather than disturbing one.
        for (kind, record) in &baseline {
            assert!(after
                .records()
                .any(|e| e.kind == *kind && e.record == *record));
        }

        // It charges a record slot and its bytes into the Intents class, under the vault cap.
        let budget = EpochIntentBudget::from_inventory(&after).unwrap();
        assert_eq!(
            budget.bytes(),
            baseline_budget.bytes() + physical,
            "an archive's bytes were not charged to the intent accounting class"
        );
        assert!(budget.bytes() < MAX_VAULT_INTENT_BYTES);
        assert_eq!(
            budget.record_slots_for_test(),
            baseline_budget.record_slots_for_test() + 1,
            "an archive did not claim a record slot in the intent accounting class"
        );
        assert!(EpochRecordKind::DraftArchive.intent_class());
        assert!(EpochRecordKind::Intents.intent_class());
        assert!(!EpochRecordKind::Studio.intent_class());

        // A coverage that excludes intents excludes archives, by the same gate.
        let narrow = collect_with(&mut store, EpochInventoryCoverage::RecoveryAndOwnerReceipts);
        assert!(
            narrow
                .records()
                .all(|e| e.kind != EpochRecordKind::DraftArchive),
            "a coverage that excludes intents inventoried an archive"
        );
        assert_eq!(
            narrow.records().count(),
            baseline.len(),
            "a coverage that excludes intents inventoried an archive"
        );
        assert!(EpochIntentBudget::from_inventory(&narrow).is_err());

        // A temporary archive sibling is recognised as temporary, and an archive scope is not an
        // intent scope in either direction even though the two share an accounting class.
        let hash = "ab".repeat(32);
        assert!(matches!(
            storage_name(
                OsStr::new(&format!("{hash}.draft-archive")),
                EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents
            )
            .unwrap(),
            Some((EpochRecordKind::DraftArchive, RecoveryName::Final(_)))
        ));
        assert!(matches!(
            storage_name(
                OsStr::new(&format!(
                    ".{hash}.draft-archive.mewtual-stage-4294967295-18446744073709551615.tmp"
                )),
                EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents
            )
            .unwrap(),
            Some((EpochRecordKind::DraftArchive, RecoveryName::Temporary(_)))
        ));
        for bad in [
            format!("{hash}.DRAFT-ARCHIVE"),
            format!(".{hash}.draft-archive.mewtual-stage-01-1.tmp"),
            format!(".{hash}.draft-archive.mewtual-stage-1-+1.tmp"),
        ] {
            assert!(storage_name(
                OsStr::new(&bad),
                EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents
            )
            .is_err());
            assert!(storage_name(
                OsStr::new(&bad),
                EpochInventoryCoverage::RecoveryAndOwnerReceipts
            )
            .unwrap()
            .is_none());
        }
        let archive_scope = epoch_draft_archive::scope_bytes(7, &doc).unwrap();
        let intent_scope = epoch_intents::scope_bytes(7, &doc).unwrap();
        assert_ne!(archive_scope, intent_scope);
        assert_eq!(
            decode_record_scope(&archive_scope, EpochRecordKind::DraftArchive).unwrap(),
            (7, doc.clone())
        );
        assert!(decode_record_scope(&archive_scope, EpochRecordKind::Intents).is_err());
        assert!(decode_record_scope(&intent_scope, EpochRecordKind::DraftArchive).is_err());

        // The addressed reader reaches the same file the scanner inventoried, under this family's
        // own cap, and an intent scope addresses nothing in it.
        let read = store
            .read_scoped_draft_archive_plain(&archive_scope)
            .unwrap()
            .expect("the archive is not readable at its canonical path");
        assert_eq!(read.physical_bytes, physical);
        assert!(store
            .read_scoped_draft_archive_plain(&intent_scope)
            .unwrap()
            .is_none());
    }

    /// B-001. No family may be able to encode a canonical scope that its own precheck bound then
    /// refuses. `scope_cap()` is arithmetic over `domain().len()`, so this runs it against real
    /// maximal encodings for all six families, and would fail loudly if `LogicalDocument`'s limits
    /// or any family's key rule changed underneath it.
    #[test]
    fn no_family_can_encode_a_scope_its_own_bound_refuses() {
        // Each family's own largest legal document: Registry and Studio pin their logical key to
        // 32 and 16 bytes, the rest take the full 192.
        let widest = |family: EpochRecordKind| match family {
            EpochRecordKind::Registry => {
                LogicalDocument::new(vec![1; 256], DocType::DocRegistry, vec![2; 32]).unwrap()
            }
            EpochRecordKind::Studio => {
                LogicalDocument::new(vec![1; 256], DocType::StudioObject, vec![2; 16]).unwrap()
            }
            _ => LogicalDocument::new(vec![1; 256], DocType::StudioObject, vec![2; 192]).unwrap(),
        };
        for family in [
            EpochRecordKind::Recovery,
            EpochRecordKind::OwnerReceipts,
            EpochRecordKind::Intents,
            EpochRecordKind::DraftArchive,
            EpochRecordKind::Registry,
            EpochRecordKind::Studio,
        ] {
            let doc = widest(family);
            let scope = family.scope(u64::MAX, &doc).unwrap();
            assert!(
                scope.len() <= family.scope_cap(),
                "{family:?} encodes a {}-byte scope its own {}-byte bound refuses",
                scope.len(),
                family.scope_cap()
            );
            let decoded = decode_record_scope(&scope, family).unwrap_or_else(|error| {
                panic!("{family:?} refused its own maximal canonical scope: {error}")
            });
            assert_eq!(decoded, (u64::MAX, doc.clone()));
            // The four families whose logical key is unconstrained reach the bound exactly, so the
            // arithmetic is tight where tightness is observable at all.
            if !matches!(family, EpochRecordKind::Registry | EpochRecordKind::Studio) {
                assert_eq!(
                    scope.len(),
                    family.scope_cap(),
                    "{family:?} no longer reaches its stated bound"
                );
            }
            // One byte past the bound is refused for every family, so the precheck still bounds
            // the work `decode_record_scope` does before it re-derives anything.
            let mut over = scope.clone();
            over.resize(family.scope_cap() + 1, 0);
            assert!(decode_record_scope(&over, family).is_err());
        }
    }

    /// B-001 in the scanner. A maximum-shape archive is 506 bytes because its domain is five bytes
    /// longer than Recovery's, so the old Recovery-sized constant refused a completely legal record
    /// that was canonically scoped, correctly sealed, correctly named and under its family's byte
    /// cap. Once Agent 2's writer exists such an archive would be unreconcilable into the intent
    /// budget and would block any operation needing a complete scan.
    #[test]
    fn a_maximum_shape_draft_archive_is_inventoried_rather_than_refused_by_a_scope_bound() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = LogicalDocument::new(vec![7; 256], DocType::StudioObject, vec![8; 192]).unwrap();

        let archive_scope = epoch_draft_archive::scope_bytes(7, &doc).unwrap();
        let intent_scope = epoch_intents::scope_bytes(7, &doc).unwrap();
        assert_eq!(
            archive_scope.len(),
            506,
            "the maximal archive scope is no longer the shape this regression exists for"
        );
        assert_eq!(intent_scope.len(), 499);
        assert!(
            archive_scope.len() > EpochRecordKind::Recovery.scope_cap(),
            "the archive scope no longer exceeds Recovery's bound, so this proves nothing"
        );

        let decoded = decode_record_scope(&archive_scope, EpochRecordKind::DraftArchive)
            .unwrap_or_else(|error| {
                panic!("a maximum-shape archive scope was refused by a scope bound: {error}")
            });
        assert_eq!(decoded, (7, doc.clone()));
        // Neither family accepts the other's scope even at the maximum shape.
        assert!(decode_record_scope(&archive_scope, EpochRecordKind::Intents).is_err());
        assert!(decode_record_scope(&intent_scope, EpochRecordKind::DraftArchive).is_err());

        let path = epoch_draft_archive::write_draft_archive_for_test(
            &store,
            7,
            &doc,
            b"opaque archive body",
            &mut ChaCha20Rng::seed_from_u64(5),
        )
        .unwrap();
        let physical = fs::metadata(&path).unwrap().len();
        let view = collect_with(
            &mut store,
            EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents,
        );
        let archive = view
            .records()
            .find(|e| e.kind == EpochRecordKind::DraftArchive)
            .expect("a maximum-shape archive was refused by a scope bound");
        assert_eq!(archive.document, doc);
        assert_eq!(archive.record.footprint.content, physical);
        assert_eq!(
            EpochIntentBudget::from_inventory(&view).unwrap().bytes(),
            physical,
            "a maximum-shape archive could not be reconciled into the intent budget"
        );
    }

    #[cfg(unix)]
    #[test]
    fn recovery_symlinks_and_redirected_inventory_parents_are_refused() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"cat");
        let final_path = store.epoch_recovery_path(&scope_bytes(7, &doc).unwrap());
        let target = root.path().join("outside");
        fs::write(&target, b"do not follow").unwrap();
        symlink(&target, &final_path).unwrap();
        assert!(collect(&mut store).is_err());
        assert_eq!(fs::read(target).unwrap(), b"do not follow");
        let parent = root.path().join("servers");
        let moved = root.path().join("redirect-target");
        fs::rename(&parent, &moved).unwrap();
        symlink(&moved, &parent).unwrap();
        assert!(store.scan_epoch_recovery().is_err());
    }

    /// C-3's central property: a cursor that released custody, was overtaken by an inventoried
    /// mutation, and then resumed must refuse.
    ///
    /// This is the claim the whole of I-4 exists to support, and it is only expressible now that
    /// the scan is an owned cursor: the previous scanner held `&mut ServerStore` for its whole
    /// life, so no write could land between its steps and the question could not be asked.
    ///
    /// Both refusal points are exercised separately, because they fail differently. A cursor
    /// overtaken mid-traversal must refuse at its next step, before paying for work it would
    /// discard. A cursor overtaken after reaching EOF has no step left to refuse at, and must
    /// refuse when it issues the inventory instead - otherwise a scan that finished traversing
    /// a moment before a write would hand out a budget that is already wrong.
    #[test]
    fn a_cursor_overtaken_by_a_write_refuses_at_its_next_step_and_at_finish() {
        let doc = document(b"group", b"cursor");

        // Overtaken mid-traversal.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        // One step, then custody is released: the cursor outlives the borrow, which is the
        // whole point of the change.
        let progress = store.step_epoch_storage_scan(&mut cursor, 1, None).unwrap();
        assert!(
            !progress.complete,
            "the fixture must need more than one step"
        );
        stage(&mut store, 7, &doc, 2);
        let refused = store
            .step_epoch_storage_scan(&mut cursor, 1, None)
            .unwrap_err();
        assert!(
            refused.to_string().contains("invalidated"),
            "a cursor resumed across a record mutation continued instead of refusing: {refused}"
        );
        assert!(
            store.finish_epoch_storage_scan(cursor).is_err(),
            "an invalidated cursor still issued an inventory"
        );

        // Overtaken after EOF, with nothing left to refuse at except the inventory itself.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        while !store
            .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, None)
            .unwrap()
            .complete
        {}
        stage(&mut store, 7, &doc, 2);
        let refused = store.finish_epoch_storage_scan(cursor).unwrap_err();
        assert!(
            refused.to_string().contains("invalidated"),
            "a completed-but-stale cursor issued its inventory: {refused}"
        );
    }

    /// The negative half, which is as load-bearing as the positive one.
    ///
    /// If reads or budget-only activity rotated the token, a parked cursor would die on ordinary
    /// traffic and the runtime would never finish a scan on a busy vault. That failure mode is
    /// exactly why `studio_generation` could not be reused here, and a cursor that survives a
    /// quiescent vault is the design's stated completion condition.
    #[test]
    fn reads_and_budget_only_activity_do_not_invalidate_a_parked_cursor() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"quiet");
        stage(&mut store, 7, &doc, 1);

        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        store.step_epoch_storage_scan(&mut cursor, 1, None).unwrap();

        // Ordinary non-mutating traffic between visits.
        store.load_epoch_recovery(7, &doc).unwrap();
        store.epoch_recovery_inventory_record(7, &doc).unwrap();
        let _ = store.inventory_generation();

        while !store
            .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, None)
            .unwrap()
            .complete
        {}
        let inventory = store
            .finish_epoch_storage_scan(cursor)
            .expect("a quiescent vault must let a parked cursor complete");
        assert_eq!(inventory.coverage(), EpochInventoryCoverage::RecoveryOnly);
    }

    /// C-3's custody bound: with a time budget, a record the classifier detaches is parked rather
    /// than run, and the scan still completes through the detached stage.
    ///
    /// The record is a small Recovery one, which the calibrated classifier would validate
    /// inline, so the store is switched to detach every validation: this test's subject is the
    /// detached stage, and the classifier's own tests say what it detaches (C-3 runtime 14.6).
    #[test]
    fn a_budgeted_cursor_parks_each_record_and_completes_through_the_detached_stage() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.detach_every_validation_for_test();
        let doc = document(b"group", b"parked");
        stage(&mut store, 7, &doc, 1);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);

        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let mut parked_bodies = 0;
        loop {
            let progress = store
                .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap();
            let Some(parked) = store.take_parked_record(&mut cursor) else {
                if progress.complete {
                    break;
                }
                continue;
            };
            parked_bodies += 1;
            // A cursor holding a parked body refuses to advance: the caller cannot skip the
            // detached stage and silently drop the record from its inventory.
            assert!(
                store
                    .step_epoch_storage_scan(&mut cursor, 1, Some((&clock, 250)))
                    .is_err(),
                "a cursor stepped past its own parked record"
            );
            // The detached stage: no store, no key, no custody.
            let validated = parked.validate().unwrap();
            store
                .install_validated_record(&mut cursor, validated)
                .unwrap();
        }
        assert_eq!(
            parked_bodies, 1,
            "the fixture's one record must have been parked exactly once"
        );

        let inventory = store.finish_epoch_storage_scan(cursor).unwrap();
        assert_eq!(
            inventory.records().count(),
            1,
            "the parked record never reached the inventory, so detaching lost it"
        );

        // An unbudgeted scan of the same vault must agree, or parking changed the answer.
        let direct = collect(&mut store).unwrap();
        assert_eq!(canonical(&direct), canonical(&inventory));
    }

    /// One record, with every field kept separate.
    ///
    /// The first version packed two footprint components arithmetically as
    /// `protocol + settlement * 1_000_000`, which collides: `protocol = 1_000_000, settlement = 0`
    /// and `protocol = 0, settlement = 1` encode identically. Those are different accounting
    /// pools for the same bytes, and telling them apart is most of the point of comparing
    /// footprints at all. Ordinary tuple fields have no such failure mode.
    ///
    /// Splitting the old format string into fields also dropped `doc_type` on the first attempt,
    /// which a string of nine `|`-separated values hid because the field count still looked
    /// right. It is field three.
    type CanonicalRecord = (
        EpochRecordKind,
        u64,
        catcoms_wire::DocType,
        Vec<u8>,
        Vec<u8>,
        [u8; 32],
        [u8; 32],
        u64,
        u64,
        u64,
        // The Intents facts lifecycle accounting reads, as (provenance, charged bytes). Small
        // Intents records now validate inline under a deadline, so the inline and detached paths
        // must agree on these too. Provenance is compared through `Debug`, since the type is
        // not `Ord` and the tuple must sort.
        Option<(String, u64)>,
    );

    /// Every field a budgeted scan could have got wrong, canonicalised for comparison.
    ///
    /// Counting records was not equivalence. A detached install that preserved an entry but
    /// zeroed its footprint, or attributed it to the wrong document, would have satisfied a
    /// count comparison exactly - and this cursor's output authorises storage accounting, so
    /// those are the fields that matter most.
    fn canonical(
        inventory: &EpochStorageInventory,
    ) -> (Vec<CanonicalRecord>, Vec<(EpochRecordKind, String, u64)>) {
        let mut records: Vec<CanonicalRecord> = inventory
            .records()
            .map(|entry| {
                (
                    entry.kind,
                    entry.server,
                    entry.document.doc_type,
                    entry.document.server_id.clone(),
                    entry.document.logical_key.clone(),
                    entry.record.id,
                    entry.record.document,
                    entry.record.footprint.content,
                    entry.record.footprint.protocol,
                    entry.record.footprint.settlement,
                    entry
                        .intent
                        .map(|facts| (format!("{:?}", facts.provenance), facts.charged_bytes)),
                )
            })
            .collect();
        let mut orphans: Vec<(EpochRecordKind, String, u64)> = inventory
            .orphans()
            .map(|orphan| (orphan.kind(), orphan.name().to_owned(), orphan.bytes()))
            .collect();
        records.sort();
        orphans.sort();
        (records, orphans)
    }

    /// The scan's own counters, which the output records do not carry.
    ///
    /// `authenticated_bytes` and `uncached_bytes` are what the aggregate rails are enforced
    /// against, and nothing in the finished inventory reflects them: an install that reset,
    /// double-counted or forgot them would leave every record, footprint, orphan and per-server
    /// composition identical while the cursor's remaining allowance was wrong.
    fn counters(progress: &EpochStorageScanProgress) -> (u64, u64, usize, usize, usize) {
        (
            progress.authenticated_bytes,
            progress.uncached_bytes,
            progress.recovery_records,
            progress.orphan_files,
            progress.reused_records,
        )
    }

    /// The equivalence the previous version only claimed: a budgeted scan that parks and
    /// detaches every record produces the *same inventory*, not merely the same number of them.
    ///
    /// Multi-record and multi-family, with orphans, so that attribution, per-pool footprints and
    /// staging accounting are all in the comparison. The rails are exercised across a park too:
    /// a record is parked, validated and installed before the limit is reached, so the refusal
    /// happens on a cursor that has already been through the detached path once.
    ///
    /// Switched to detach every validation: these small Recovery records would otherwise validate
    /// inline, and the comparison would still pass while no longer exercising the detached path.
    /// The count of parked bodies below is what pins that it does (C-3 runtime 14.6).
    #[test]
    fn a_budgeted_scan_produces_the_same_inventory_as_an_unbudgeted_one() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.detach_every_validation_for_test();
        for (group, key) in [
            (&b"group-a"[..], &b"one"[..]),
            (&b"group-a"[..], &b"two"[..]),
            (&b"group-b"[..], &b"three"[..]),
        ] {
            let doc = document(group, key);
            stage(&mut store, 7, &doc, 1);
            stage(&mut store, 8, &doc, 2);
        }
        // Staging siblings of a real destination, so attribution resolves.
        let attributed = document(b"group-a", b"one");
        let final_path = store.epoch_recovery_path(&scope_bytes(7, &attributed).unwrap());
        for n in 0..3u64 {
            fs::write(
                staging_candidate_for_test(&final_path, 700 + n),
                vec![7; 16],
            )
            .unwrap();
        }
        // The writer-populated memo is intentionally process-local. This comparison exercises
        // cold detached validation, as it would after a remount.
        store.inventory_cache.clear_for_test();

        let clock = ManualClock::new(0);
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let mut parked_bodies = 0;
        loop {
            let progress = store
                .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap();
            if let Some(parked) = store.take_parked_record(&mut cursor) {
                parked_bodies += 1;
                let validated = parked.validate().unwrap();
                store
                    .install_validated_record(&mut cursor, validated)
                    .unwrap();
                continue;
            }
            if progress.complete {
                break;
            }
        }
        assert_eq!(
            parked_bodies, 6,
            "every record should have been parked, so this exercises the detached path for all \
             of them rather than one"
        );
        // Read the cursor's own counters once, here, because `finish` consumes it and the
        // finished inventory carries none of them.
        //
        // An earlier version tracked this in a variable reassigned at three points in the loop.
        // Clippy reported the post-install assignment as never read, which was true: the next
        // iteration's `= progress` always overwrote it first. The comparison below happened to
        // be reading the right value, but by accident of control flow rather than by
        // construction. One read of the cursor cannot be wrong in that way.
        let budgeted_progress = cursor_progress(&cursor);
        let budgeted = store.finish_epoch_storage_scan(cursor).unwrap();
        // The direct scan must be cold too, as the budgeted one was. Every family is memoized
        // since C-3 runtime 15.2 (M1), so the budgeted scan's installs would otherwise make it
        // all hits, and its reuse counters would differ for that reason alone.
        store.inventory_cache.clear_for_test();
        let (direct, direct_progress) = collect_with_progress(&mut store);

        let (budgeted_records, budgeted_orphans) = canonical(&budgeted);
        let (direct_records, direct_orphans) = canonical(&direct);
        assert_eq!(
            budgeted_records, direct_records,
            "parking changed a record's attribution or accounting"
        );
        assert_eq!(
            budgeted_orphans, direct_orphans,
            "parking changed staging attribution"
        );
        assert_eq!(budgeted_records.len(), 6);
        assert_eq!(budgeted_orphans.len(), 3);

        // Per-server composition, which is what a budget is actually built from. Every
        // combination the fixture creates, not a sample of them: the two that exist for each
        // group and the two that must come back empty.
        for server in [7, 8] {
            for group in [&b"group-a"[..], &b"group-b"[..]] {
                assert_eq!(
                    budgeted.records_for_server(server, group).unwrap(),
                    direct.records_for_server(server, group).unwrap(),
                    "per-server composition differs for {server}/{}",
                    String::from_utf8_lossy(group),
                );
            }
        }

        // The scan's own counters, which nothing in the finished inventory reflects. An install
        // that reset, double-counted or forgot `authenticated_bytes` would leave every
        // comparison above identical while the cursor's remaining aggregate allowance was
        // wrong - and that allowance is what the byte rail is enforced against.
        assert_eq!(
            counters(&budgeted_progress),
            counters(&direct_progress),
            "parking changed the scan's own accounting counters"
        );
        // The comparison above only says the two scans agree; it cannot say they are right.
        // This anchors the figure against a *different* code path - the per-record footprints
        // that validation produced, rather than the counters the scan accumulated - so a
        // mutation that skews both scans identically still fails here. Every record in this
        // fixture is cold, so authenticated and uncached bytes are both that sum. It is not an
        // external constant: it is still derived from this run, just not from its counters.
        let expected: u64 = budgeted
            .records()
            .map(|entry| entry.record.footprint.total().unwrap())
            .sum();
        assert_eq!(
            budgeted_progress.authenticated_bytes, expected,
            "authenticated bytes do not match the records actually authenticated"
        );
        assert_eq!(
            budgeted_progress.uncached_bytes, expected,
            "an all-cold scan reported cached work"
        );
        assert_eq!(budgeted_progress.reused_records, 0);
    }

    fn cursor_progress(cursor: &EpochStorageCursor) -> EpochStorageScanProgress {
        cursor.progress
    }

    /// `collect`, but keeping the final progress so the counters can be compared.
    fn collect_with_progress(
        store: &mut ServerStore,
    ) -> (EpochStorageInventory, EpochStorageScanProgress) {
        let mut scan = store.scan_epoch_recovery().unwrap();
        let mut progress = EpochStorageScanProgress::default();
        while !progress.complete {
            progress = scan.step().unwrap();
        }
        (scan.finish().unwrap(), progress)
    }

    /// A rail violation still refuses on a cursor that has already parked and installed once.
    ///
    /// The existing cardinality and byte-rail tests run through the unbudgeted wrapper, so none
    /// of them reaches a limit on a cursor that has been through the detached path. Parking
    /// bypasses no bound is a claim about exactly that case. Switched to detach every validation,
    /// since these small records would otherwise validate inline (C-3 runtime 14.6).
    #[test]
    fn a_rail_violation_still_refuses_after_a_record_has_been_parked_and_installed() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.detach_every_validation_for_test();
        for key in [&b"one"[..], &b"two"[..], &b"three"[..]] {
            stage(&mut store, 7, &document(b"group", key), 1);
        }
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        // Room for one record only; the cursor must still refuse the second, after having gone
        // through park, detached validation and install for the first.
        cursor_record_limit(&mut cursor, 1);

        let mut installed = 0;
        let refused = loop {
            match store.step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
            {
                Ok(progress) => {
                    if let Some(parked) = store.take_parked_record(&mut cursor) {
                        let validated = parked.validate().unwrap();
                        match store.install_validated_record(&mut cursor, validated) {
                            Ok(()) => installed += 1,
                            Err(error) => break error,
                        }
                        continue;
                    }
                    assert!(!progress.complete, "the rail was never reached");
                }
                Err(error) => break error,
            }
        };
        assert!(
            installed >= 1,
            "the cursor refused before installing anything, so the refusal did not happen after \
             a detached round trip"
        );
        assert!(
            refused.to_string().contains("record limit"),
            "a parked-and-installed cursor bypassed its record rail: {refused}"
        );
        // Poisoning persists. Lifting the limit that caused the refusal proves this rather than
        // the traversal merely being unfinished: with room to continue, a healthy cursor would
        // step, and a poisoned one must still refuse.
        cursor_record_limit(&mut cursor, MAX_ACCOUNTED_RECORDS);
        let still_refused = store
            .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
            .unwrap_err();
        assert!(
            still_refused.to_string().contains("restart required"),
            "a cursor poisoned after a detached round trip resumed once its limit was lifted: \
             {still_refused}"
        );
        assert!(
            store.finish_epoch_storage_scan(cursor).is_err(),
            "a cursor that hit its rail still issued an inventory"
        );
    }

    /// The aggregate byte rail, reached after a detached round trip.
    ///
    /// The record-count case above bounds cardinality; this bounds bytes, which is the counter a
    /// parked record's read has already spent by the time its validation is installed. The two
    /// are separate rails and a cursor could honour one while losing the other. Switched to
    /// detach every validation, like the record-count case.
    #[test]
    fn the_aggregate_byte_rail_still_refuses_after_a_record_has_been_parked_and_installed() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.detach_every_validation_for_test();
        for key in [&b"one"[..], &b"two"[..], &b"three"[..]] {
            stage(&mut store, 7, &document(b"group", key), 1);
        }
        // What one record actually costs, measured rather than assumed.
        let sized = collect(&mut store).unwrap();
        let one = sized
            .records()
            .next()
            .unwrap()
            .record
            .footprint
            .total()
            .unwrap();
        // That scan memoized every record (C-3 runtime 15.2, M1), so a hit would install it with
        // no detached round trip. Cold again, so each record parks as this test needs.
        store.inventory_cache.clear_for_test();

        let clock = ManualClock::new(0);
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        // Room for one record's bytes and not the second's.
        cursor_byte_limit(&mut cursor, one + one / 2);

        let mut installed = 0;
        let refused = loop {
            match store.step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
            {
                Ok(progress) => {
                    if let Some(parked) = store.take_parked_record(&mut cursor) {
                        let validated = parked.validate().unwrap();
                        match store.install_validated_record(&mut cursor, validated) {
                            Ok(()) => installed += 1,
                            Err(error) => break error,
                        }
                        continue;
                    }
                    assert!(!progress.complete, "the byte rail was never reached");
                }
                Err(error) => break error,
            }
        };
        assert!(
            installed >= 1,
            "the cursor refused before installing anything, so the refusal did not happen after \
             a detached round trip"
        );
        assert!(
            refused.to_string().contains("byte limit"),
            "a parked-and-installed cursor bypassed its aggregate byte rail: {refused}"
        );
    }

    fn cursor_record_limit(cursor: &mut EpochStorageCursor, limit: usize) {
        cursor.record_limit = limit;
    }

    fn cursor_byte_limit(cursor: &mut EpochStorageCursor, limit: u64) {
        cursor.byte_limit = limit;
    }

    /// A clock that advances a fixed amount on every read, so a deadline is crossed by
    /// construction rather than by hoping the work takes long enough.
    #[derive(Debug)]
    struct SteppingClock {
        ms: std::sync::atomic::AtomicU64,
        step: u64,
    }

    impl catcoms_rt::Clock for SteppingClock {
        fn now_ms(&self) -> u64 {
            self.monotonic_ms()
        }
        fn monotonic_ms(&self) -> u64 {
            self.ms
                .fetch_add(self.step, std::sync::atomic::Ordering::SeqCst)
                + self.step
        }
        fn sleep(
            &self,
            _: std::time::Duration,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
            Box::pin(std::future::ready(()))
        }
    }

    /// The supplied budget must bound the *visit*, not only the choice to detach a validator.
    ///
    /// The fixture deliberately contains nothing that needs fresh typed validation: only
    /// filenames outside the coverage and canonical staging siblings, which are counted without
    /// being read. An earlier implementation sampled the clock once and consulted it solely when
    /// classifying a validator, so with nothing to classify an expired budget had no effect and
    /// the step ran the full requested entry count. `steps` bounded it; `budget_ms` did not.
    #[test]
    fn a_supplied_deadline_stops_traversal_even_with_no_validation_to_classify() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        // Deliberately nothing that can be parked. Parking also ends a step, so a fixture
        // containing one cold record would satisfy a "stopped early" assertion whether or not
        // the deadline did anything - which is exactly how the first version of this test
        // passed against the unfixed code. These names are outside the coverage: they are
        // traversed and classified, and nothing else.
        let parent = root.path().join("servers");
        for n in 0..48 {
            fs::write(parent.join(format!("unrelated-{n}.bin")), []).unwrap();
        }

        // 200 ms per clock read against a 250 ms budget. The clock post-increments, so the entry
        // sample reads 200 and fixes the deadline at 450. The check before the second entry reads
        // 400, which is not yet past it; the check before the third reads 600, which is. Two
        // entries are processed - the one the minimum guarantees, plus one the budget still
        // allowed. That is the arithmetic, not a round number: assert it exactly.
        let clock = SteppingClock {
            ms: std::sync::atomic::AtomicU64::new(0),
            step: 200,
        };
        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let bounded = store
            .step_epoch_storage_scan(&mut cursor, MAX_DIRECTORY_ENTRIES, Some((&clock, 250)))
            .unwrap();
        assert!(!bounded.complete, "an expired budget ran the scan to EOF");
        assert_eq!(
            bounded.visited_entries, 2,
            "the deadline did not stop traversal where the clock arithmetic says it must, with \
             no validation to classify"
        );

        // Still resumable, and an unbudgeted continuation reaches the same place an unbudgeted
        // scan would: the bound yielded, it did not damage or skip anything.
        while !store
            .step_epoch_storage_scan(&mut cursor, MAX_DIRECTORY_ENTRIES, None)
            .unwrap()
            .complete
        {}
        let resumed = store.finish_epoch_storage_scan(cursor).unwrap();
        let direct = collect(&mut store).unwrap();
        assert_eq!(resumed.records().count(), direct.records().count());
        assert_eq!(resumed.orphans().count(), direct.orphans().count());
    }

    /// The four bindings a detached validation is rechecked against.
    ///
    /// Each is a different way for a result to arrive at the wrong place: another scan, another
    /// mount, another record, or after a write the validation never saw. The last is the
    /// expected one - a validation runs outside custody precisely so that writes can happen
    /// while it does - which is why it refuses rather than poisons.
    ///
    /// Every store is switched to detach every validation inside `park`, which each one passes
    /// through, because these small Recovery records would otherwise validate inline.
    #[test]
    fn a_detached_validation_is_refused_by_the_wrong_scan_record_or_generation() {
        let doc = document(b"group", b"binding");
        let clock = ManualClock::new(0);
        let park = |store: &mut ServerStore| {
            store.detach_every_validation_for_test();
            store.inventory_cache.clear_for_test();
            let mut cursor = store
                .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
                .unwrap();
            store
                .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap();
            let parked = store
                .take_parked_record(&mut cursor)
                .expect("the classifier must park this record");
            (cursor, parked)
        };

        // Wrong scan: a second cursor over the same vault and the same record.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        let (_first, parked) = park(&mut store);
        let (mut second, _also) = park(&mut store);
        let error = store
            .install_validated_record(&mut second, parked.validate().unwrap())
            .unwrap_err();
        assert!(
            error.to_string().contains("different scan"),
            "a validation was installed into a scan that did not park it: {error}"
        );

        // Wrong record: park one, then offer it to a cursor waiting for another.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        stage(&mut store, 7, &document(b"group", b"other"), 1);
        let (mut cursor, parked) = park(&mut store);
        let mut forged = parked.validate().unwrap();
        forged.identity = cursor_identity(&cursor);
        forged.key.1 = [0xAB; 32];
        let error = store
            .install_validated_record(&mut cursor, forged)
            .unwrap_err();
        assert!(
            error.to_string().contains("not the one this scan parked"),
            "a validation was installed against the wrong record: {error}"
        );
        assert!(
            store
                .step_epoch_storage_scan(&mut cursor, 1, Some((&clock, 250)))
                .is_err(),
            "a refused install let the scan continue with its record still outstanding"
        );

        // Wrong mount: a result produced before a reopen, installed after one. The earlier
        // version of this test discussed four bindings and exercised three; this is the fourth.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        let (_stale_cursor, parked) = park(&mut store);
        let validated = parked.validate().unwrap();
        drop(store);
        let mut store = open(root.path());
        let (mut reopened, _) = park(&mut store);
        let error = store
            .install_validated_record(&mut reopened, validated)
            .unwrap_err();
        // The identity check fires first for a cursor from another mount, which is correct: it
        // is also a different scan. Vary only the mount by keeping the identity.
        assert!(
            error.to_string().contains("different scan"),
            "a validation from a previous mount was installed: {error}"
        );
        let (mut same_mount, parked) = park(&mut store);
        let mut forged = parked.validate().unwrap();
        forged.identity = cursor_identity(&same_mount);
        forged.mount = std::sync::Arc::new(());
        let error = store
            .install_validated_record(&mut same_mount, forged)
            .unwrap_err();
        assert!(
            error.to_string().contains("different mount"),
            "a validation carrying another mount's identity was installed: {error}"
        );

        // Overtaken while detached: the case the design expects to happen in normal running.
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &doc, 1);
        let (mut cursor, parked) = park(&mut store);
        let validated = parked.validate().unwrap();
        stage(&mut store, 7, &doc, 2);
        let error = store
            .install_validated_record(&mut cursor, validated)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalidated"),
            "a validation produced before a write was installed after it: {error}"
        );
    }

    /// Reaches into the cursor so the wrong-record case can vary exactly one binding. Varying
    /// the record id alone is the point: if the test also changed the identity, the identity
    /// check would fire first and the record check would never be exercised.
    fn cursor_identity(cursor: &EpochStorageCursor) -> std::sync::Arc<()> {
        cursor.identity.clone()
    }

    /// The restart budget, and the thing it must not become.
    ///
    /// A vault under continuous write pressure restarts forever without a bound, holding the
    /// commit open and doing no useful work. With one, the attempt gives up and backs off. The
    /// part worth testing is the *shape* of giving up: `Unstable` is a signal to retry the whole
    /// attempt later, never a licence to fall back to a single-visit unbounded scan, because
    /// that would trade the custody bound away for the liveness problem.
    #[test]
    fn an_inventory_job_restarts_a_bounded_number_of_times_then_reports_the_vault_unstable() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"restart");
        stage(&mut store, 7, &doc, 1);

        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let mut restarts = 0;
        let unstable = loop {
            // Rotate before every step, so the scan is overtaken every single time. The guard
            // is the right unit here: this test is about the restart budget's arithmetic, and
            // N17 separately proves each real writer takes the guard. Driving it with real
            // writes would also exhaust their own slots before the budget ran out.
            store.epoch_mutation_guard();
            match store
                .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None)
                .unwrap()
            {
                EpochInventoryStep::Restarted => restarts += 1,
                EpochInventoryStep::Unstable => break true,
                EpochInventoryStep::Stepped(_) | EpochInventoryStep::Parked => {}
            }
            assert!(
                restarts <= MAX_INVENTORY_RESTARTS,
                "the job restarted more times than its budget allows"
            );
        };
        assert!(unstable);
        assert_eq!(
            restarts, MAX_INVENTORY_RESTARTS,
            "the job gave up before spending its budget"
        );

        // Spent, and it stays spent: a further step reports the same thing rather than quietly
        // resuming, so a caller cannot loop its way back to an unbounded scan.
        assert!(matches!(
            store
                .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None)
                .unwrap(),
            EpochInventoryStep::Unstable
        ));
        assert!(matches!(
            store.finish_epoch_inventory_job(job).unwrap(),
            EpochInventoryOutcome::Unstable
        ));

        // And the vault is fine: once writes stop, a fresh attempt completes. `Unstable`
        // described the vault's behaviour, not damage to it.
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        loop {
            match store
                .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None)
                .unwrap()
            {
                EpochInventoryStep::Stepped(progress) if progress.complete => break,
                EpochInventoryStep::Unstable => panic!("a quiescent vault reported unstable"),
                _ => {}
            }
        }
        let EpochInventoryOutcome::Complete(inventory) =
            store.finish_epoch_inventory_job(job).unwrap()
        else {
            panic!("a quiescent vault did not complete");
        };
        assert_eq!(inventory.records().count(), 1);
    }

    /// C-3 runtime design S-1. A job scans under the profile it began with, restarts included.
    ///
    /// A test-only profile allows 64 records. Before profiles, every job path and every restart
    /// re-began at the vault-wide defaults, so a background owner converted to the job API would
    /// silently have widened to 65,536 records. Here the vault holds 65, and the job is overtaken
    /// once before it reaches them: the restarted cursor must still refuse at the 65th. The
    /// full-profile job over the same vault is the control that the 65 records are otherwise fine.
    /// Keep this boundary small and independent of production's cumulative 1024-record ceiling;
    /// the receive-vault regression separately checks ordinary vaults with more than 64 records.
    #[test]
    fn an_inventory_job_keeps_its_profile_across_a_restart() {
        let profile = EpochInventoryProfile {
            record_limit: 64,
            ..EpochInventoryProfile::receive()
        };
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for n in 0..65u8 {
            stage(&mut store, 7, &document(b"group", &[b'p', n]), 1);
        }

        let mut job = store.begin_epoch_inventory_job_with(profile).unwrap();
        store.step_epoch_inventory_job(&mut job, 1, None).unwrap();
        store.epoch_mutation_guard();
        assert!(
            matches!(
                store.step_epoch_inventory_job(&mut job, 1, None).unwrap(),
                EpochInventoryStep::Restarted
            ),
            "precondition: the job was overtaken and restarted"
        );
        let refused = loop {
            match store.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None) {
                Ok(EpochInventoryStep::Stepped(progress)) if progress.complete => {
                    panic!("the restarted job completed past the receive profile's record limit")
                }
                Ok(_) => {}
                Err(error) => break error,
            }
        };
        assert!(
            refused.to_string().contains("record limit reached"),
            "the restarted job refused for another reason: {refused}"
        );

        // The finish path restarts too, and must also keep the profile. 64 records fit; the job
        // completes its traversal; a 65th lands before the inventory is issued; the restarted job
        // must still refuse it rather than scan on under the vault-wide limits.
        let root64 = tempfile::tempdir().unwrap();
        let mut store64 = open(root64.path());
        for n in 0..64u8 {
            stage(&mut store64, 7, &document(b"group", &[b'q', n]), 1);
        }
        let mut job = store64.begin_epoch_inventory_job_with(profile).unwrap();
        while !matches!(
            store64.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None).unwrap(),
            EpochInventoryStep::Stepped(progress) if progress.complete
        ) {}
        stage(&mut store64, 7, &document(b"group", b"q-late"), 1);
        let EpochInventoryOutcome::Restarted(mut job) =
            store64.finish_epoch_inventory_job(job).unwrap()
        else {
            panic!("precondition: the write before issue restarted the job");
        };
        let refused = loop {
            match store64.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None) {
                Ok(EpochInventoryStep::Stepped(progress)) if progress.complete => {
                    panic!("the job restarted at finish completed past the receive record limit")
                }
                Ok(_) => {}
                Err(error) => break error,
            }
        };
        assert!(refused.to_string().contains("record limit reached"));

        let mut full = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        while !matches!(
            store.step_epoch_inventory_job(&mut full, ENTRIES_PER_STEP, None).unwrap(),
            EpochInventoryStep::Stepped(progress) if progress.complete
        ) {}
        let EpochInventoryOutcome::Complete(inventory) =
            store.finish_epoch_inventory_job(full).unwrap()
        else {
            panic!("the full-profile control did not complete");
        };
        assert_eq!(inventory.records().count(), 65);
    }

    /// C-3 runtime design S-3. One visit's drive never begins a step with no time left.
    ///
    /// A step has a one-entry minimum, so without the helper's own check a visit that arrives
    /// already past its deadline would still process an entry, every visit. With time left it
    /// loops one-record steps to traversal end; with a body to park it stops there.
    #[test]
    fn driving_a_job_respects_the_visit_deadline_and_stops_at_a_park() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let parent = root.path().join("servers");
        for n in 0..8 {
            fs::write(parent.join(format!("unrelated-{n}.bin")), []).unwrap();
        }
        let clock = SteppingClock {
            ms: std::sync::atomic::AtomicU64::new(1_000),
            step: 1,
        };

        // Past the deadline on arrival: nothing at all is visited.
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let EpochInventoryStep::Stepped(progress) = store
            .drive_epoch_inventory_job(&mut job, &clock, 500)
            .unwrap()
        else {
            panic!("an expired visit did something other than return");
        };
        assert_eq!(
            progress.visited_entries, 0,
            "an expired visit still began a step"
        );

        // Time left: the loop runs one-record steps until the traversal ends.
        let EpochInventoryStep::Stepped(progress) = store
            .drive_epoch_inventory_job(&mut job, &clock, u64::MAX)
            .unwrap()
        else {
            panic!("a quiet traversal did not simply step");
        };
        assert!(progress.complete, "the drive stopped before traversal end");
        assert_eq!(progress.visited_entries, 8);

        // A record the classifier detaches parks, and the drive stops. This one is small enough
        // to validate inline, so the store is switched to detach every validation; the switch
        // lives on the store, so it holds for the job's cursor too.
        store.detach_every_validation_for_test();
        let doc = document(b"group", b"park");
        stage(&mut store, 7, &doc, 1);
        store.inventory_cache.clear_for_test();
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        assert!(matches!(
            store
                .drive_epoch_inventory_job(&mut job, &clock, u64::MAX)
                .unwrap(),
            EpochInventoryStep::Parked
        ));
        // Still parked and out of time: the answer is the park, not a stale "stepped".
        assert!(matches!(
            store
                .drive_epoch_inventory_job(&mut job, &clock, 0)
                .unwrap(),
            EpochInventoryStep::Parked
        ));
        assert!(store.take_parked_job_record(&mut job).is_some());
    }

    /// The deadline `drive` is given is **absolute**, and each step must honour it as such.
    ///
    /// The first cut passed it to the step's relative form, which adds it to the current time, so
    /// a step's own expiry was effectively disabled: with an unbounded step allowance one step
    /// ran every non-family name to the next record or EOF. The two legs above cannot see that,
    /// because a deadline already past never starts a step, and `u64::MAX` saturates either way.
    ///
    /// The arithmetic, with a clock that advances 100 ms per read from 1000: the drive's own
    /// check reads 1100, which is before 1250, so a step begins; the step processes its first
    /// entry without a check (the one-entry minimum), reads 1200 and processes a second, then
    /// reads 1300 and stops. The drive's next check reads 1400 and returns. Two entries, not
    /// eight, and the traversal is not complete.
    #[test]
    fn driving_a_job_treats_its_deadline_as_absolute() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let parent = root.path().join("servers");
        for n in 0..8 {
            fs::write(parent.join(format!("unrelated-{n}.bin")), []).unwrap();
        }
        let clock = SteppingClock {
            ms: std::sync::atomic::AtomicU64::new(1_000),
            step: 100,
        };
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let EpochInventoryStep::Stepped(progress) = store
            .drive_epoch_inventory_job(&mut job, &clock, 1_250)
            .unwrap()
        else {
            panic!("a quiet traversal did not simply step");
        };
        assert!(
            !progress.complete,
            "the absolute deadline was read as a relative allowance"
        );
        assert_eq!(progress.visited_entries, 2);
    }

    /// `drive` really loops: one visit runs several one-record steps.
    ///
    /// A cache hit ends a step without parking, so two Studio sources whose validation is already
    /// cached take at least two steps, and one drive with time to spare must complete both. A
    /// drive that stepped only once would return after the first record.
    #[test]
    fn driving_a_job_loops_several_one_record_steps_in_one_visit() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let group = catcoms_mls::ServerGroup::create(&device).unwrap();
        for object in [[1u8; 16], [2u8; 16]] {
            crate::store::save_studio_source_fixture(
                &mut store,
                7,
                &group,
                &device,
                catcoms_replication::studio::StudioTarget::Flipnote {
                    channel: [9; 16],
                    object,
                },
            );
        }
        // Warm the validation cache: an unbudgeted scan validates inline and caches Studio
        // records.
        let mut scan = store.scan_epoch_storage_with_studio().unwrap();
        while !scan.step().unwrap().complete {}
        scan.finish().unwrap();

        let clock = ManualClock::new(0);
        let mut job = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        let step = store
            .drive_epoch_inventory_job(&mut job, &clock, u64::MAX)
            .unwrap();
        let EpochInventoryStep::Stepped(progress) = step else {
            panic!("a warm traversal parked or restarted: {step:?}");
        };
        assert!(progress.complete, "the drive stopped after one step");
        assert_eq!(
            progress.reused_records, 2,
            "precondition: both records were cache hits"
        );
    }

    /// C-3 runtime design S-4. A cursor held open across visits tolerates the non-family files
    /// that are written beside it in the same directory.
    ///
    /// `servers/` also holds each server's `.bin`, `.net` and `.cache` files, written without
    /// the mutation guard because they are not inventoried. Whether the platform's directory
    /// iterator returns an entry created after it was opened is unspecified, so this pins only
    /// what must hold either way: no fault, and the records and authenticated bytes are exactly
    /// those of an undisturbed scan. A non-family entry may count toward the entry limit, as
    /// every visited entry does, but never toward records or bytes.
    #[test]
    fn a_held_cursor_tolerates_non_family_files_changing_beside_it() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let parent = root.path().join("servers");
        for n in 0..4u8 {
            stage(&mut store, 7, &document(b"group", &[b's', n]), 1);
        }
        for name in ["7.bin", "7.net", "7.cache", "8.bin"] {
            fs::write(parent.join(name), b"not inventoried").unwrap();
        }
        let direct = {
            let mut cursor = store
                .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
                .unwrap();
            let mut progress = store.step_epoch_storage_scan(&mut cursor, 1, None).unwrap();
            while !progress.complete {
                progress = store
                    .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, None)
                    .unwrap();
            }
            (
                progress.authenticated_bytes,
                store
                    .finish_epoch_storage_scan(cursor)
                    .unwrap()
                    .records()
                    .count(),
            )
        };

        let mut cursor = store
            .begin_epoch_storage_scan(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        store.step_epoch_storage_scan(&mut cursor, 1, None).unwrap();
        // Between visits: create, replace and remove non-family siblings, and one real server
        // snapshot write, which stages a `.mewtual-stage-*.tmp` sibling and renames it into place.
        fs::write(parent.join("9.bin"), b"created mid-scan").unwrap();
        fs::write(
            parent.join("7.net"),
            b"replaced mid-scan, longer than before",
        )
        .unwrap();
        fs::remove_file(parent.join("8.bin")).unwrap();
        store
            .save_server(
                11,
                b"a server snapshot written mid-scan",
                &mut ChaCha20Rng::seed_from_u64(5),
            )
            .unwrap();
        let mut progress = store.step_epoch_storage_scan(&mut cursor, 1, None).unwrap();
        while !progress.complete {
            progress = store
                .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, None)
                .unwrap();
        }
        assert_eq!(
            progress.authenticated_bytes, direct.0,
            "a non-family file was charged as authenticated bytes"
        );
        assert_eq!(
            store
                .finish_epoch_storage_scan(cursor)
                .unwrap()
                .records()
                .count(),
            direct.1,
            "a non-family file changed the record set"
        );
    }

    /// Drive a cursor over the whole directory with no time budget.
    fn traverse(store: &mut ServerStore, cursor: &mut EpochStorageCursor) {
        while !store
            .step_epoch_storage_scan(cursor, ENTRIES_PER_STEP, None)
            .unwrap()
            .complete
        {}
    }

    /// I-4 audit M-2. A traversal that never saw a record on disk, which is what a directory
    /// stream unstable under unrelated churn would produce, must not be issued as an inventory:
    /// it would undercount, and a budget minted from it would be too generous. The job path turns
    /// the refusal into a restart, because nothing inventoried changed and a fresh scan is the cure.
    #[test]
    fn a_traversal_that_missed_a_record_is_refused_at_finish() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for n in 0..3u8 {
            stage(&mut store, 7, &document(b"group", &[b'm', n]), 1);
        }
        let coverage = EpochInventoryCoverage::RecoveryOnly;

        // The precondition: the same traversal, untouched, issues.
        let mut cursor = store.begin_epoch_storage_scan(coverage).unwrap();
        traverse(&mut store, &mut cursor);
        assert_eq!(
            store
                .finish_epoch_storage_scan(cursor)
                .unwrap()
                .records()
                .count(),
            3
        );

        // A stream that skipped one entry: the record is on disk, the inventory lacks it.
        let mut cursor = store.begin_epoch_storage_scan(coverage).unwrap();
        traverse(&mut store, &mut cursor);
        cursor.inventory.records.pop_first().unwrap();
        let error = store.finish_epoch_storage_scan(cursor).unwrap_err();
        assert!(
            error.to_string().contains("listing changed"),
            "an undercounting inventory was issued or refused for the wrong reason: {error}"
        );

        // A stream that returned an entry the directory no longer has, here because a record was
        // unlinked behind the guard's back: the inventory holds more than the disk.
        let mut cursor = store.begin_epoch_storage_scan(coverage).unwrap();
        traverse(&mut store, &mut cursor);
        let parent = root.path().join("servers");
        let record = fs::read_dir(&parent)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                matches!(
                    storage_name(path.file_name().unwrap(), coverage).unwrap(),
                    Some((_, RecoveryName::Final(_)))
                )
            })
            .unwrap();
        fs::remove_file(record).unwrap();
        assert!(store
            .finish_epoch_storage_scan(cursor)
            .unwrap_err()
            .to_string()
            .contains("listing changed"));

        // The job path restarts rather than failing: the cure is a fresh traversal.
        let mut job = store.begin_epoch_inventory_job(coverage).unwrap();
        while !matches!(
            store.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None).unwrap(),
            EpochInventoryStep::Stepped(progress) if progress.complete
        ) {}
        job.cursor.inventory.records.pop_first().unwrap();
        assert!(matches!(
            store.finish_epoch_inventory_job(job).unwrap(),
            EpochInventoryOutcome::Restarted(_)
        ));
    }

    /// Two files to flush, as two completed-handoff records would be. `sync_intent` checks only
    /// that each is a regular file of the stated length, so their contents do not matter here.
    fn two_synced_files(root: &Path) -> [(std::path::PathBuf, u64); 2] {
        ["a", "b"].map(|name| {
            let path = root.join(format!("{name}.flush"));
            fs::write(&path, name.repeat(40)).unwrap();
            (path, 40)
        })
    }

    /// I-4 audit M-3, and its review's HIGH. A repeat flush of an unchanged file is skipped, for
    /// every file the memo holds, not only the last: each flush rotates the token, so without the
    /// carry-forward the memo could never hold two entries, and two completed targets served in
    /// turn rotated on every serve. Any other five-family write still makes every entry stale.
    #[test]
    fn repeat_syncs_are_remembered_across_the_memos_own_flushes() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let [(a, a_len), (b, b_len)] = two_synced_files(root.path());
        let rotated = |store: &mut ServerStore, path: &Path, len: u64| {
            let before = store.inventory_generation();
            store.sync_intent_unless_durable(path, len).unwrap();
            !std::sync::Arc::ptr_eq(&before, &store.inventory_generation())
        };
        assert!(
            rotated(&mut store, &a, a_len),
            "the first flush of a was skipped"
        );
        assert!(
            rotated(&mut store, &b, b_len),
            "the first flush of b was skipped"
        );
        for _ in 0..3 {
            assert!(!rotated(&mut store, &a, a_len), "a was flushed again");
            assert!(!rotated(&mut store, &b, b_len), "b was flushed again");
        }
        // Another five-family write: both must be flushed once more.
        let _ = store.epoch_mutation_guard();
        assert!(
            rotated(&mut store, &a, a_len),
            "a stale entry for a was trusted"
        );
        assert!(
            rotated(&mut store, &b, b_len),
            "a stale entry for b was trusted"
        );
        assert!(!rotated(&mut store, &a, a_len));
        // A different length is a different file: never skipped on an entry for another one.
        fs::write(&a, "a".repeat(41)).unwrap();
        assert!(rotated(&mut store, &a, 41), "a changed length was skipped");
    }

    /// The memo's one unsafe direction is remembering a flush that failed. The failed attempt's
    /// guard has already rotated, so an entry noted anyway would carry the current token and the
    /// next check would skip a flush that never happened. The failure is a read-only file, which
    /// assumes the tests do not run as root on Unix; there the precondition fails loudly.
    #[test]
    fn a_failed_sync_is_not_remembered() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let [(a, len), _] = two_synced_files(root.path());
        let mut permissions = fs::metadata(&a).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&a, permissions.clone()).unwrap();
        assert!(
            store.sync_intent_unless_durable(&a, len).is_err(),
            "precondition: a read-only file cannot be opened to flush"
        );
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&a, permissions).unwrap();
        let before = store.inventory_generation();
        store.sync_intent_unless_durable(&a, len).unwrap();
        assert!(
            !std::sync::Arc::ptr_eq(&before, &store.inventory_generation()),
            "a flush that failed was remembered as made"
        );
    }

    /// The bound evicts the oldest entry; an evicted file is flushed again, never wrongly
    /// trusted, and the newest entries survive.
    #[test]
    fn the_repeat_sync_memo_is_bounded_and_evicts_the_oldest() {
        let mut memo = RepeatSyncMemo::default();
        let mut token = std::sync::Arc::new(());
        let path = |n: usize| std::path::PathBuf::from(format!("{n}.flush"));
        for n in 0..=REPEAT_SYNC_ENTRIES {
            let next = std::sync::Arc::new(());
            memo.note(&path(n), 1, &token, &next);
            token = next;
        }
        assert_eq!(memo.entries.len(), REPEAT_SYNC_ENTRIES);
        assert!(
            !memo.is_durable(&path(0), 1, &token),
            "the oldest entry was not evicted"
        );
        assert!(
            memo.is_durable(&path(1), 1, &token),
            "a carried entry was lost"
        );
        assert!(memo.is_durable(&path(REPEAT_SYNC_ENTRIES), 1, &token));
        // A token that moved without a flush of ours makes the whole memo stale.
        let moved = std::sync::Arc::new(());
        assert!(!memo.is_durable(&path(1), 1, &moved));
        memo.note(&path(0), 1, &moved, &std::sync::Arc::new(()));
        assert_eq!(
            memo.entries.len(),
            1,
            "stale entries were carried across a foreign write"
        );
    }

    /// A restart absorbs an invalidation and nothing else.
    ///
    /// Spending the budget on a corrupt record or an exhausted rail would hide a fault that is
    /// not going to fix itself, and would report `Unstable` - "try again later" - for something
    /// no amount of waiting repairs.
    #[test]
    fn an_inventory_job_does_not_spend_restarts_on_faults_that_are_not_invalidation() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"corrupt");
        stage(&mut store, 7, &doc, 1);
        // Corrupt the record in place: authentication fails, which is not an invalidation.
        let path = store.epoch_recovery_path(&scope_bytes(7, &doc).unwrap());
        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        fs::write(&path, bytes).unwrap();

        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let error = loop {
            match store.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None) {
                Ok(EpochInventoryStep::Unstable) => {
                    panic!("a corrupt record was reported as an unstable vault")
                }
                Ok(EpochInventoryStep::Restarted) => {
                    panic!("a corrupt record spent a restart from the budget")
                }
                Ok(_) => {}
                Err(error) => break error,
            }
        };
        assert!(
            !error.to_string().contains("invalidated"),
            "a corruption fault was misclassified as an invalidation: {error}"
        );
    }

    /// Restart eligibility is decided by `CursorFailure`, not by the error's text.
    ///
    /// It was once a substring match on the message, so a fault whose text happened to contain
    /// "invalidated" would have consumed a restart and eventually reported `Unstable` - "try
    /// again later" for something no waiting repairs - and rewording the genuine message would
    /// have silently disabled restart.
    ///
    /// There is deliberately no "fault whose message contains the word" case here, because with
    /// the typed distinction that bug is **not expressible**: no code path reads the text. What
    /// is testable is that the two classes are still told apart at all - a second, structurally
    /// different fault surfaces rather than restarting, and a real invalidation still restarts -
    /// so the fix did not simply stop absorbing everything.
    #[test]
    fn restart_eligibility_follows_the_failure_kind_and_not_the_error_text() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        // A name in the covered family whose body is a directory: the traversal refuses it, by
        // a different mechanism from the corruption test above.
        let parent = root.path().join("servers");
        fs::create_dir(parent.join(format!("{}.recovery", hex::encode([9u8; 32])))).unwrap();

        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let outcome = loop {
            match store.step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None) {
                Ok(EpochInventoryStep::Restarted) => {
                    panic!("a traversal fault consumed a restart from the budget")
                }
                Ok(EpochInventoryStep::Unstable) => {
                    panic!("a traversal fault was reported as an unstable vault")
                }
                Ok(EpochInventoryStep::Stepped(progress)) if progress.complete => {
                    panic!("the fixture did not produce a fault, so this proves nothing")
                }
                Ok(_) => {}
                Err(error) => break error,
            }
        };
        // The point is the classification, not the wording: this is a fault regardless of what
        // its message happens to say.
        assert!(
            outcome.to_string().contains("not a regular file"),
            "unexpected fault, so the classifier was not exercised: {outcome}"
        );

        // And the typed distinction is what decides: an actual invalidation on a fresh job still
        // restarts, proving the classifier did not simply stop absorbing everything.
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        store.epoch_mutation_guard();
        assert!(matches!(
            store
                .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, None)
                .unwrap(),
            EpochInventoryStep::Restarted
        ));
    }

    /// C-3 runtime design 14.2, as a table. The constants are `INLINE_FIXED_US = 100`,
    /// `INLINE_SAFETY = 4` and `INLINE_CAP_MS = 25`, and each row's arithmetic is in its comment,
    /// so a changed constant fails here with the reason visible rather than somewhere downstream.
    #[test]
    fn the_inline_classifier_admits_only_measured_families_inside_their_envelopes() {
        use EpochRecordKind::*;
        let fits = |family, size, remaining| validation_fits(family, size, false, remaining);

        // Reference mode never inlines, for any family, however small or however much time.
        for family in [
            Recovery,
            OwnerReceipts,
            Intents,
            DraftArchive,
            Registry,
            Studio,
        ] {
            assert!(
                !validation_fits(family, 0, true, 1_000),
                "{family:?} inlined with references"
            );
        }
        // Registry and Studio never inline: their cost is driven by structure.
        assert!(!fits(Registry, 0, 1_000));
        assert!(!fits(Studio, 0, 1_000));

        // The floor: a sample of 1 ms may already be spent, so it budgets nothing.
        assert!(!fits(Recovery, 0, 0));
        assert!(!fits(Recovery, 0, 1));
        // 2 ms leaves a 1 ms budget, and an empty record predicts 100 us x 4 = 400 us.
        assert!(fits(Recovery, 0, 2));
        // Exactly at the threshold: 50 KiB predicts 100 + 3 x 50 = 250 us, x 4 = 1 000 us.
        assert!(fits(Recovery, 50 * 1024, 2));
        // One byte over rounds up a KiB: 253 us x 4 = 1 012 us, over the 1 ms budget.
        assert!(!fits(Recovery, 50 * 1024 + 1, 2));

        // The envelopes. Recovery is held at 64 KiB until structured shapes are measured.
        assert!(fits(Recovery, 64 * 1024, 1_000));
        assert!(!fits(Recovery, 64 * 1024 + 1, 1_000));
        assert!(fits(OwnerReceipts, 747, 1_000));
        assert!(!fits(OwnerReceipts, 748, 1_000));
        // DraftArchive accounting does no size-dependent work, so its envelope is its cap.
        let archive_cap = DraftArchive.sealed_cap() as u64;
        assert!(fits(DraftArchive, archive_cap, 2));
        assert!(!fits(DraftArchive, archive_cap + 1, 1_000));

        // The cap binds however much time remains. 384 KiB of Intents predicts
        // 100 + 16 x 384 = 6 244 us, x 4 = 24 976 us, inside 25 ms; one more KiB is 25 040 us.
        assert!(fits(Intents, 384 * 1024, 1_000));
        assert!(fits(Intents, 384 * 1024, 26));
        assert!(
            !fits(Intents, 384 * 1024, 25),
            "25 ms remaining budgets only 24"
        );
        assert!(!fits(Intents, 384 * 1024 + 1, 1_000));
        assert!(!fits(Intents, 384 * 1024 + 1, u64::MAX));

        // No overflow anywhere: the largest inputs are refused, never wrapped into a yes.
        for family in [
            Recovery,
            OwnerReceipts,
            Intents,
            DraftArchive,
            Registry,
            Studio,
        ] {
            assert!(
                !fits(family, u64::MAX, u64::MAX),
                "{family:?} admitted u64::MAX bytes"
            );
        }
        assert!(fits(Recovery, 0, u64::MAX));
    }

    /// A small Studio source with a cold validation, in the vault's own group.
    fn cold_studio_source(store: &mut ServerStore, object: u8) {
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let group = catcoms_mls::ServerGroup::create(&device).unwrap();
        crate::store::epoch_studio::tests::performance::save_studio_source_fixture_ops(
            store,
            7,
            &group,
            &device,
            catcoms_replication::studio::StudioTarget::Flipnote {
                channel: [9; 16],
                object: [object; 16],
            },
            3,
            16,
        );
        store.inventory_cache.clear_for_test();
    }

    /// Step a job under a frozen 250 ms deadline until it parks a Studio record, installing any
    /// other park on the way. Returns the parked Studio body.
    fn park_studio(
        store: &mut ServerStore,
        job: &mut EpochInventoryJob,
        clock: &ManualClock,
    ) -> ParkedEpochRecord {
        loop {
            match store
                .step_epoch_inventory_job(job, ENTRIES_PER_STEP, Some((clock, 250)))
                .unwrap()
            {
                EpochInventoryStep::Parked => {
                    let parked = store.take_parked_job_record(job).unwrap();
                    if parked.classification().0 == EpochRecordKind::Studio {
                        return parked;
                    }
                    let validated = parked.validate().unwrap();
                    store.install_validated_job_record(job, validated).unwrap();
                }
                EpochInventoryStep::Stepped(progress) if progress.complete => {
                    panic!("the traversal ended without parking a Studio record")
                }
                EpochInventoryStep::Unstable => panic!("a quiet vault reported unstable"),
                _ => {}
            }
        }
    }

    /// Drive a job to its end under a frozen 250 ms deadline, installing every park, and report
    /// how many Studio records parked and how many records were reused from the cache.
    fn drive_to_end(
        store: &mut ServerStore,
        job: &mut EpochInventoryJob,
        clock: &ManualClock,
    ) -> (usize, usize) {
        let mut studio_parks = 0;
        loop {
            match store
                .step_epoch_inventory_job(job, ENTRIES_PER_STEP, Some((clock, 250)))
                .unwrap()
            {
                EpochInventoryStep::Parked => {
                    let parked = store.take_parked_job_record(job).unwrap();
                    if parked.classification().0 == EpochRecordKind::Studio {
                        studio_parks += 1;
                    }
                    let validated = parked.validate().unwrap();
                    store.install_validated_job_record(job, validated).unwrap();
                }
                EpochInventoryStep::Stepped(progress) if progress.complete => {
                    return (studio_parks, progress.reused_records);
                }
                EpochInventoryStep::Unstable => panic!("a quiet vault reported unstable"),
                _ => {}
            }
        }
    }

    /// Part A through a real cursor at a frozen clock: under the same 250 ms deadline a small
    /// Recovery record validates inline while a cold Studio record parks, and the budgeted
    /// inventory is the unbudgeted one. This is the test that pins inlining.
    #[test]
    fn a_small_recovery_record_validates_inline_while_a_cold_studio_record_parks() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &document(b"group", b"inline"), 1);
        cold_studio_source(&mut store, 1);

        let clock = ManualClock::new(0);
        let mut cursor = store
            .begin_epoch_storage_scan(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        let mut parked_families = Vec::new();
        loop {
            let progress = store
                .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap();
            if let Some(parked) = store.take_parked_record(&mut cursor) {
                parked_families.push(parked.classification().0);
                let validated = parked.validate().unwrap();
                store
                    .install_validated_record(&mut cursor, validated)
                    .unwrap();
                continue;
            }
            if progress.complete {
                assert_eq!(
                    progress.recovery_records, 1,
                    "the Recovery record was not counted"
                );
                break;
            }
        }
        assert!(
            !parked_families.contains(&EpochRecordKind::Recovery),
            "a small Recovery record parked under a 250 ms budget: {parked_families:?}"
        );
        assert!(
            parked_families.contains(&EpochRecordKind::Studio),
            "the cold Studio record did not park: {parked_families:?}"
        );

        let budgeted = store.finish_epoch_storage_scan(cursor).unwrap();
        let direct = collect_with(
            &mut store,
            EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
        );
        assert_eq!(canonical(&budgeted), canonical(&direct));
    }

    /// The remaining time is sampled at each record, against the visit's one absolute deadline,
    /// because reaching a record spends some of it (design 9.2 consequence 1). A step handles at
    /// most one record, so the slice runs down across the steps of one drive.
    ///
    /// The arithmetic, with a clock that advances 20 ms per read and a deadline at 70: the
    /// drive's check reads 20, so a step begins. The first record's sample reads 40, leaving
    /// 30 ms, a 25 ms budget, so it inlines and the step ends. The drive's next check reads 60,
    /// still inside, so a second step begins. The second record's sample reads 80, leaving
    /// nothing, so it parks. A classifier given the time remaining when the visit began would
    /// inline both.
    ///
    /// What it does **not** catch: a sample taken when each step begins rather than at the record.
    /// Each record here is the first entry of its step, and the clock moves only when read, so the
    /// two give the same figures. Telling them apart needs non-family entries ahead of a record
    /// within one step, and directory order cannot be controlled.
    #[test]
    fn the_slice_running_down_turns_an_inline_validation_into_a_park() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        stage(&mut store, 7, &document(b"group", b"early"), 1);
        stage(&mut store, 7, &document(b"group", b"late"), 1);
        // Model a remount/cold process. Production writers now warm their own records, but this
        // test is specifically about how two fresh validations consume one visit's time slice.
        store.inventory_cache.clear_for_test();
        let listed = fs::read_dir(root.path().join("servers")).unwrap().count();
        assert_eq!(
            listed, 2,
            "the arithmetic below assumes the two records are the only entries"
        );

        let clock = SteppingClock {
            ms: std::sync::atomic::AtomicU64::new(0),
            step: 20,
        };
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        let step = store
            .drive_epoch_inventory_job(&mut job, &clock, 70)
            .unwrap();
        assert_eq!(
            job.cursor.progress.recovery_records, 1,
            "the first record was not validated inline while time remained"
        );
        assert!(
            matches!(step, EpochInventoryStep::Parked),
            "the second record did not park once the slice had run down: {step:?}"
        );
        assert!(store.take_parked_job_record(&mut job).is_some());
    }

    /// The test switch is on the store, so a job's restarted cursor keeps it (re-review
    /// MEDIUM-1). A switch held by the cursor would be lost here and the record would inline.
    #[test]
    fn the_detach_switch_survives_a_job_restart() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.detach_every_validation_for_test();
        stage(&mut store, 7, &document(b"group", b"switched"), 1);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let mut job = store
            .begin_epoch_inventory_job(EpochInventoryCoverage::RecoveryOnly)
            .unwrap();
        store.epoch_mutation_guard();
        assert!(
            matches!(
                store
                    .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, Some((&clock, 250)))
                    .unwrap(),
                EpochInventoryStep::Restarted
            ),
            "precondition: the job was overtaken and restarted"
        );
        assert!(
            matches!(
                store
                    .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, Some((&clock, 250)))
                    .unwrap(),
                EpochInventoryStep::Parked
            ),
            "the restarted job inlined a record the switch should have detached"
        );
    }

    /// A full accounting scan with the memo emptied first, so every record is validated fresh.
    ///
    /// The oracle for a memoized result. `collect_with` alone consults the memo, so it would agree
    /// with any wrong entry the scan under test had just used (design 18.3 review, F5).
    fn fresh_inventory(store: &mut ServerStore) -> EpochStorageInventory {
        store.inventory_cache.clear_for_test();
        collect_with(
            store,
            EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
        )
    }

    /// The restarted job's inventory, which must equal a fresh scan's. Counting parks and reuses
    /// shows the memo was used; only this shows that what it returned was right.
    fn assert_matches_fresh(store: &mut ServerStore, job: EpochInventoryJob) {
        let EpochInventoryOutcome::Complete(budgeted) =
            store.finish_epoch_inventory_job(job).unwrap()
        else {
            panic!("the restarted job did not complete on a quiet vault");
        };
        assert_eq!(
            canonical(&budgeted),
            canonical(&fresh_inventory(store)),
            "the memoized result changed the inventory"
        );
    }

    /// Part B (design 14.3): a detached Studio result refused because a write overtook it is
    /// memoized, so the restarted job reuses it instead of parking the record again, and the
    /// inventory it completes is the one a fresh scan produces.
    #[test]
    fn a_refused_studio_result_warms_the_cache_for_the_restarted_job() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        cold_studio_source(&mut store, 1);
        let clock = ManualClock::new(0);
        let mut job = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        store.epoch_mutation_guard();
        assert!(
            matches!(
                store
                    .install_validated_job_record(&mut job, validated)
                    .unwrap(),
                EpochInventoryStep::Restarted
            ),
            "precondition: the overtaken result was refused and the job restarted"
        );
        let (studio_parks, reused) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            studio_parks, 0,
            "the restarted job parked the Studio record again: its refused result was lost"
        );
        assert!(
            reused >= 1,
            "the restarted job reused nothing from the cache"
        );
        assert_matches_fresh(&mut store, job);
    }

    /// Piece 1: a stale cached version of the record, here planted the way a writer that does not
    /// warm would leave one, is evicted when the scan reads the current bytes. Without that, the
    /// vacancy rule would refuse the refused result's warm, and the restarted job would park the
    /// record again.
    #[test]
    fn a_stale_entry_is_evicted_so_a_refused_result_still_warms() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        cold_studio_source(&mut store, 1);
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;

        // Learn the record's key and accounting from one park, then abandon that job.
        let mut probe = store.begin_epoch_inventory_job(full).unwrap();
        let probed = park_studio(&mut store, &mut probe, &clock)
            .validate()
            .unwrap();
        drop(probe);
        store.inventory_cache.put(
            probed.key,
            probed.size,
            blake3::hash(b"an older version of this record"),
            probed.body.record,
        );

        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        store.epoch_mutation_guard();
        assert!(matches!(
            store
                .install_validated_job_record(&mut job, validated)
                .unwrap(),
            EpochInventoryStep::Restarted
        ));
        let (studio_parks, _) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            studio_parks, 0,
            "the stale entry survived the read and blocked the refused result's warm"
        );
        assert_matches_fresh(&mut store, job);
    }

    /// Piece 1 for a family other than Registry and Studio, now that eviction on read covers every
    /// family (C-3 runtime 15.9, MEDIUM-2). A stale Recovery entry, as a writer that does not warm
    /// would leave one, is evicted when the scan reads the current bytes, so the refused result
    /// still warms and the restarted job reuses it. With eviction still gated to Registry and
    /// Studio, the stale entry would refuse that vacant-only warm and the record would park again.
    #[test]
    fn a_stale_recovery_entry_is_evicted_so_a_refused_result_still_warms() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        // A small Recovery record would otherwise validate inline and never park.
        store.detach_every_validation_for_test();
        stage(&mut store, 7, &document(b"group", b"stale"), 1);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let coverage = EpochInventoryCoverage::RecoveryOnly;
        let park = |store: &mut ServerStore, job: &mut EpochInventoryJob| loop {
            match store
                .step_epoch_inventory_job(job, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap()
            {
                EpochInventoryStep::Parked => break store.take_parked_job_record(job).unwrap(),
                EpochInventoryStep::Stepped(progress) if progress.complete => {
                    panic!("the traversal ended without parking the Recovery record")
                }
                EpochInventoryStep::Unstable => panic!("a quiet vault reported unstable"),
                _ => {}
            }
        };

        // Learn the record's key and accounting from one park, then abandon that job.
        let mut probe = store.begin_epoch_inventory_job(coverage).unwrap();
        let probed = park(&mut store, &mut probe).validate().unwrap();
        drop(probe);
        store.inventory_cache.put(
            probed.key,
            probed.size,
            blake3::hash(b"an older version of this record"),
            probed.body.record,
        );

        let mut job = store.begin_epoch_inventory_job(coverage).unwrap();
        let validated = park(&mut store, &mut job).validate().unwrap();
        store.epoch_mutation_guard();
        assert!(matches!(
            store
                .install_validated_job_record(&mut job, validated)
                .unwrap(),
            EpochInventoryStep::Restarted
        ));
        let (_, reused) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            reused, 1,
            "the stale entry survived the read and blocked the refused result's warm"
        );
        assert!(matches!(
            store.finish_epoch_inventory_job(job).unwrap(),
            EpochInventoryOutcome::Complete(_)
        ));
    }

    /// A refused Intents result is memoized with its inventory facts (review of M1, MEDIUM-1). The
    /// overtaken path memoizes through `memoize_refused`, a different route from an install, and
    /// nothing exercised it for Intents: had it dropped the facts, the restarted job's hit would
    /// have returned the record without them. Checked straight after the refusal, before any later
    /// scan re-memoizes the record, on a Closing branch whose facts carry provenance.
    #[test]
    fn a_refused_intents_result_is_memoized_with_its_facts() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let group = catcoms_mls::ServerGroup::create(&device).unwrap();
        crate::store::epoch_studio::tests::performance::studio_handoff_ready_fixture(
            &mut store,
            7,
            &group,
            &device,
            catcoms_replication::studio::StudioTarget::Flipnote {
                channel: [9; 16],
                object: [3; 16],
            },
            1,
        );
        store.detach_every_validation_for_test();
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let validated = loop {
            match store
                .step_epoch_inventory_job(&mut job, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap()
            {
                EpochInventoryStep::Parked => {
                    let parked = store.take_parked_job_record(&mut job).unwrap();
                    let is_intents = parked.classification().0 == EpochRecordKind::Intents;
                    let validated = parked.validate().unwrap();
                    if is_intents {
                        break validated;
                    }
                    store
                        .install_validated_job_record(&mut job, validated)
                        .unwrap();
                }
                EpochInventoryStep::Stepped(progress) if progress.complete => {
                    panic!("the traversal ended without parking the Intents record")
                }
                EpochInventoryStep::Unstable => panic!("a quiet vault reported unstable"),
                _ => {}
            }
        };
        let facts = validated
            .body
            .intent
            .expect("an Intents result carries its facts");
        assert!(
            facts.provenance().is_some(),
            "precondition: a branch's facts with provenance"
        );
        let (key, size, digest) = (validated.key, validated.size, validated.digest);

        store.epoch_mutation_guard();
        assert!(matches!(
            store
                .install_validated_job_record(&mut job, validated)
                .unwrap(),
            EpochInventoryStep::Restarted
        ));
        assert_eq!(
            store
                .inventory_cache
                .get(key, size, digest)
                .and_then(|(_, intent)| intent),
            Some(facts),
            "the refused result was memoized without its facts"
        );
        drive_to_end(&mut store, &mut job, &clock);
        assert_matches_fresh(&mut store, job);
    }

    /// Piece 3: an entry put after the scan read the record, as a write path warming a newer
    /// version would, is never displaced by the older refused result.
    #[test]
    fn a_refused_result_never_displaces_an_entry_put_since_the_read() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        cold_studio_source(&mut store, 1);
        let clock = ManualClock::new(0);
        let mut job = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        let (key, size, digest, record) = (
            validated.key,
            validated.size,
            validated.digest,
            validated.body.record,
        );
        let newer = blake3::hash(b"a newer version a write path warmed");
        store.inventory_cache.put(key, size + 1, newer, record);
        store.epoch_mutation_guard();
        store
            .install_validated_job_record(&mut job, validated)
            .unwrap();
        assert!(
            store.inventory_cache.get(key, size + 1, newer).is_some(),
            "the refused result displaced the newer entry"
        );
        assert!(
            store.inventory_cache.get(key, size, digest).is_none(),
            "the refused result was memoized over an entry put since the read"
        );
    }

    /// Piece 2's bindings: only a result for this job's own cursor, its own mount, this store's
    /// current mount and the record it awaits warms anything. A result refused as a fault, not
    /// an invalidation, warms nothing either.
    #[test]
    fn an_overtaken_result_from_another_scan_mount_store_or_record_warms_nothing() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        cold_studio_source(&mut store, 1);
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        let cold = |store: &mut ServerStore| {
            store
                .inventory_cache
                .get(validated.key, validated.size, validated.digest)
                .is_none()
        };

        // Another scan: a second job's cursor, parked on the same record.
        let mut other_job = store.begin_epoch_inventory_job(full).unwrap();
        let _ = park_studio(&mut store, &mut other_job, &clock);
        assert!(!store.memoize_overtaken_inventory_result(&mut other_job, &validated));
        // Another record: this job's own result, renamed to a record the cursor is not awaiting.
        let mut forged = validated_clone(&validated);
        forged.key.1 = [0xAB; 32];
        assert!(!store.memoize_overtaken_inventory_result(&mut job, &forged));
        // Another mount, carried by the result.
        let mut forged = validated_clone(&validated);
        forged.mount = std::sync::Arc::new(());
        assert!(!store.memoize_overtaken_inventory_result(&mut job, &forged));
        // Another store: the cursor and result agree with each other, but not with this store.
        let other_root = tempfile::tempdir().unwrap();
        let mut other_store = open(other_root.path());
        assert!(!other_store.memoize_overtaken_inventory_result(&mut job, &validated));
        assert!(cold(&mut store), "a mismatched result warmed the cache");

        // A fault exit: installing into a job that did not park it.
        assert!(store
            .install_validated_job_record(&mut other_job, validated_clone(&validated))
            .is_err());
        assert!(
            cold(&mut store),
            "a result refused as a fault warmed the cache"
        );

        // The control: the job's own result warms once, and the vacancy rule refuses a second.
        assert!(store.memoize_overtaken_inventory_result(&mut job, &validated));
        assert!(!store.memoize_overtaken_inventory_result(&mut job, &validated));
        assert!(!cold(&mut store));
    }

    /// A record rewritten after its result was memoized misses: the warm entry describes the old
    /// bytes, so the read evicts it and the record parks again.
    ///
    /// This pins "a rewrite evicts and misses", not `get`'s digest check on its own. The rewrite
    /// here also changes the size, and eviction runs before the lookup, so either guard alone
    /// would make it pass. `inventory_cache_is_bounded_lru_and_requires_family_size_and_full_digest`
    /// in the cache's own tests is what pins the digest check.
    #[test]
    fn a_record_rewritten_after_its_validation_misses_the_warmed_entry() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let group = catcoms_mls::ServerGroup::create(&device).unwrap();
        let target = catcoms_replication::studio::StudioTarget::Flipnote {
            channel: [9; 16],
            object: [1; 16],
        };
        let save = |store: &mut ServerStore, message: usize| {
            crate::store::epoch_studio::tests::performance::save_studio_source_fixture_ops(
                store, 7, &group, &device, target, 3, message,
            );
            store.inventory_cache.clear_for_test();
        };
        save(&mut store, 16);
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        assert!(store.memoize_overtaken_inventory_result(&mut job, &validated));
        drop(job);

        // Rewrite the record without warming the cache, keeping the warmed entry for the old
        // bytes in place.
        let (key, size, digest, record) = (
            validated.key,
            validated.size,
            validated.digest,
            validated.body.record,
        );
        save(&mut store, 32);
        store.inventory_cache.put(key, size, digest, record);

        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let (studio_parks, _) = drive_to_end(&mut store, &mut job, &clock);
        assert!(
            studio_parks >= 1,
            "a rewritten record hit an entry memoized for its old bytes"
        );
    }

    /// `memoize` admits every family (C-3 runtime 15.2, M1). A budgeted full scan inlines a small
    /// Recovery record and a small DraftArchive and parks a cold Studio record, and all three are
    /// memoized; a second scan then reuses every one.
    ///
    /// **Contract change, recorded.** Until M1 this test was
    /// `a_budgeted_scan_memoizes_only_registry_and_studio_records` and asserted the opposite for
    /// Recovery and DraftArchive, because a hit then returned no Intents facts (implementation
    /// review L-5). A hit now restores them, and the cache refuses an Intents entry without them.
    /// That a hit equals a fresh validation for every family, and that a reference scan never
    /// consults the memo, is `c3_every_family_is_memoized_and_a_hit_restores_a_fresh_validation`.
    #[test]
    fn a_budgeted_scan_memoizes_every_family() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let doc = document(b"group", b"memo");
        stage(&mut store, 7, &doc, 1);
        crate::store::epoch_draft_archive::write_draft_archive_for_test(
            &store,
            7,
            &doc,
            &[9; 64],
            &mut ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
        cold_studio_source(&mut store, 1);

        let clock = ManualClock::new(0);
        let mut job = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        drive_to_end(&mut store, &mut job, &clock);
        let EpochInventoryOutcome::Complete(inventory) =
            store.finish_epoch_inventory_job(job).unwrap()
        else {
            panic!("a quiet vault did not complete");
        };
        let families = [
            EpochRecordKind::Recovery,
            EpochRecordKind::DraftArchive,
            EpochRecordKind::Studio,
        ];
        for family in families {
            assert!(
                inventory.records().any(|entry| entry.kind == family),
                "precondition: the scan installed no {family:?} record"
            );
            assert_eq!(
                store.inventory_cache.entries_for_test(family),
                1,
                "the {family:?} record was not memoized"
            );
        }

        let mut job = store
            .begin_epoch_inventory_job(
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio,
            )
            .unwrap();
        let (studio_parks, reused) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            (studio_parks, reused),
            (0, families.len()),
            "a memoized record was validated again"
        );
        assert_matches_fresh(&mut store, job);
    }

    /// A real Studio source record, like [`cold_studio_source`] but leaving the memo as the
    /// fixture's own scan left it, so building many records costs one validation each.
    fn kept_studio_source(store: &mut ServerStore, object: u8) {
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let group = catcoms_mls::ServerGroup::create(&device).unwrap();
        crate::store::epoch_studio::tests::performance::save_studio_source_fixture_ops(
            store,
            7,
            &group,
            &device,
            catcoms_replication::studio::StudioTarget::Flipnote {
                channel: [9; 16],
                object: [object; 16],
            },
            3,
            16,
        );
    }

    /// The memo keys of the Studio records on disk, from their filenames.
    fn studio_keys_on_disk(store: &ServerStore) -> Vec<(EpochRecordKind, [u8; 32])> {
        fs::read_dir(store.dir.join("servers"))
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                let hash = name.strip_suffix(EpochRecordKind::Studio.suffix())?;
                Some((EpochRecordKind::Studio, filename_hash(hash).unwrap()))
            })
            .collect()
    }

    /// M2 (C-3 runtime design 15.3): a scan of more memoizable records than the old 64-entry LRU
    /// held reuses every one of them once they are warm. Under that LRU each scan of such a vault
    /// evicted entries the same scan needed later, so every scan parked every record again.
    #[test]
    fn a_scan_of_more_records_than_the_old_lru_held_reuses_every_warm_entry() {
        const RECORDS: u8 = 72;
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for object in 0..RECORDS {
            kept_studio_source(&mut store, object);
        }
        store.inventory_cache.clear_for_test();
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let clock = ManualClock::new(0);

        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let (cold, _) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            cold,
            usize::from(RECORDS),
            "precondition: every record was validated fresh"
        );
        assert!(matches!(
            store.finish_epoch_inventory_job(job).unwrap(),
            EpochInventoryOutcome::Complete(_)
        ));

        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let (parks, reused) = drive_to_end(&mut store, &mut job, &clock);
        assert_eq!(
            (parks, reused),
            (0, usize::from(RECORDS)),
            "a warm record was validated again: the memo thrashed"
        );
        assert_matches_fresh(&mut store, job);
    }

    /// Step `job` to its end, installing every parked body. When `overtake` holds, a write lands
    /// while each body is out, so its install is refused and the job restarts. Panics if the job
    /// goes `Unstable`. Returns how many restarts the installs reported.
    fn drive_with_writes(
        store: &mut ServerStore,
        job: &mut EpochInventoryJob,
        overtake: bool,
    ) -> usize {
        let clock = ManualClock::new(0);
        let mut restarts = 0;
        loop {
            match store
                .step_epoch_inventory_job(job, ENTRIES_PER_STEP, Some((&clock, 250)))
                .unwrap()
            {
                EpochInventoryStep::Parked => {
                    let validated = store
                        .take_parked_job_record(job)
                        .unwrap()
                        .validate()
                        .unwrap();
                    if overtake {
                        store.epoch_mutation_guard();
                    }
                    match store.install_validated_job_record(job, validated).unwrap() {
                        EpochInventoryStep::Restarted => restarts += 1,
                        EpochInventoryStep::Unstable => {
                            panic!("the job went unstable after {restarts} restarts")
                        }
                        _ => {}
                    }
                }
                EpochInventoryStep::Stepped(progress) if progress.complete => return restarts,
                EpochInventoryStep::Unstable => panic!("the job went unstable"),
                _ => {}
            }
        }
    }

    /// C-3 runtime 15.8, MEDIUM-3: a restart whose attempt warmed a record it found cold is
    /// progress, and is not charged. Five cold Studio records, and a write overtakes every
    /// detached validation. Each refused result is memoized, so each restarted cursor finds one
    /// more record warm, and the job completes having been charged nothing. Without the rule its
    /// fourth restart would have spent `MAX_INVENTORY_RESTARTS` and gone `Unstable`.
    #[test]
    fn a_job_warmed_record_by_record_across_restarts_is_never_charged() {
        const RECORDS: u8 = 5;
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        for object in 0..RECORDS {
            kept_studio_source(&mut store, object);
        }
        store.inventory_cache.clear_for_test();
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let restarts = drive_with_writes(&mut store, &mut job, true);
        assert!(
            restarts > MAX_INVENTORY_RESTARTS,
            "precondition: more restarts than the budget allows"
        );
        assert_eq!(
            job.restarts_for_test(),
            0,
            "a restart that warmed a record was charged"
        );
        assert_eq!(job.progress_restarts_for_test(), restarts);
        assert_matches_fresh(&mut store, job);
    }

    /// The other direction: an attempt that warmed nothing is charged as before, so a vault that
    /// will not hold still still reaches `Unstable`. Every record is warm, so each attempt reads
    /// its records as memo hits, which are not warming, and a write lands before each finish.
    /// A hit counted as warming would excuse every one of these restarts.
    #[test]
    fn an_attempt_that_warmed_nothing_is_charged() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        collect_with(&mut store, full);
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        for round in 0..=MAX_INVENTORY_RESTARTS {
            drive_with_writes(&mut store, &mut job, false);
            assert_eq!(
                job.progress_restarts_for_test(),
                0,
                "a restart whose attempt only hit the memo was excused"
            );
            assert_eq!(job.restarts_for_test(), round);
            store.epoch_mutation_guard();
            match store.finish_epoch_inventory_job(job).unwrap() {
                EpochInventoryOutcome::Restarted(next) => job = *next,
                EpochInventoryOutcome::Unstable => {
                    assert_eq!(
                        round, MAX_INVENTORY_RESTARTS,
                        "the job went unstable before its budget was spent"
                    );
                    return;
                }
                EpochInventoryOutcome::Complete(_) => panic!("an overtaken finish completed"),
            }
        }
        panic!("restarts that warmed nothing never spent the budget");
    }

    /// A record's warm excuses at most one restart in a job's life (15.9, M2): one evicted from
    /// the memo and warmed again by a later cursor is not new progress, so that restart is charged.
    #[test]
    fn a_record_warmed_again_after_eviction_excuses_no_second_restart() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        let overtaken_park = |store: &mut ServerStore, job: &mut EpochInventoryJob| {
            let validated = park_studio(store, job, &clock).validate().unwrap();
            store.epoch_mutation_guard();
            assert!(matches!(
                store.install_validated_job_record(job, validated).unwrap(),
                EpochInventoryStep::Restarted
            ));
        };
        overtaken_park(&mut store, &mut job);
        assert_eq!(
            (job.progress_restarts_for_test(), job.restarts_for_test()),
            (1, 0),
            "precondition: the first warm was excused"
        );
        // As if the entry had been evicted, so the next cursor finds the record cold again.
        store.inventory_cache.clear_for_test();
        overtaken_park(&mut store, &mut job);
        assert_eq!(
            (job.progress_restarts_for_test(), job.restarts_for_test()),
            (1, 1),
            "the same record's second warm excused a second restart"
        );
    }

    /// Review MEDIUM-2 and LOW-3: the runtime's uncharged own-write refresh must memoize and
    /// credit the detached result before discarding its cursor. The refused result is useful to
    /// the next attempt but was never installed into the old attempt's inventory; warming the
    /// same key again is therefore charged, not granted a second progress excuse.
    #[test]
    fn an_uncharged_refresh_credits_a_refused_but_uninstalled_result() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();

        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        let key = validated.key;
        store.overtake_inventory_for_test();
        assert!(store
            .restart_epoch_inventory_job_uncharged(&mut job, Some(&validated))
            .unwrap());
        assert!(
            job.credited.contains(&key),
            "the uncharged refresh did not consume the result's one progress credit"
        );
        assert!(
            job.cursor.inventory.records.is_empty(),
            "a refused detached result was installed into the abandoned inventory"
        );
        assert!(
            store.inventory_cache.holds_for_test(key),
            "the refused-but-valid result was not retained in the memo"
        );

        // Model eviction, then validate the same physical record again. Its key was credited by
        // the uncharged refresh, so this overtaking consumes the charged restart budget.
        store.inventory_cache.clear_for_test();
        let validated = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        store.overtake_inventory_for_test();
        assert!(matches!(
            store
                .install_validated_job_record(&mut job, validated)
                .unwrap(),
            EpochInventoryStep::Restarted
        ));
        assert_eq!(
            (job.progress_restarts_for_test(), job.restarts_for_test()),
            (0, 1),
            "a result already credited by the own-write refresh was excused again"
        );
    }

    /// Review MEDIUM-2: the validation-error restart path applies the same progress rule. This
    /// attempt installs one cold record, then parks a second whose worker reports an error after
    /// a write overtook it. The error describes stale bytes, and the first warm excuses exactly
    /// this restart.
    #[test]
    fn an_overtaken_error_path_uses_the_attempts_prior_warm_as_progress() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        kept_studio_source(&mut store, 2);
        store.inventory_cache.clear_for_test();
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();

        let first = park_studio(&mut store, &mut job, &clock)
            .validate()
            .unwrap();
        assert!(matches!(
            store.install_validated_job_record(&mut job, first).unwrap(),
            EpochInventoryStep::Stepped(_)
        ));
        let _second = park_studio(&mut store, &mut job, &clock);
        store.overtake_inventory_for_test();
        assert!(matches!(
            store
                .restart_epoch_inventory_job_if_overtaken(&mut job)
                .unwrap(),
            Some(EpochInventoryStep::Restarted)
        ));
        assert_eq!(
            (job.progress_restarts_for_test(), job.restarts_for_test()),
            (1, 0),
            "the validation-error path charged an attempt that had retained cold work"
        );
    }

    /// Review LOW-4: a bare cursor memoizes validation results but retains no progress-credit
    /// keys, because only an `EpochInventoryJob` has a restart rule that can consume them.
    #[test]
    fn a_bare_cursor_does_not_retain_job_progress_credit() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        store.inventory_cache.clear_for_test();
        store.detach_every_validation_for_test();
        let clock = ManualClock::new(0);
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut cursor = store.begin_epoch_storage_scan(full).unwrap();
        store
            .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, Some((&clock, 250)))
            .unwrap();
        let validated = store
            .take_parked_record(&mut cursor)
            .expect("the forced-detach cursor did not park")
            .validate()
            .unwrap();
        store
            .install_validated_record(&mut cursor, validated)
            .unwrap();
        assert!(
            cursor.warmed.is_empty(),
            "a bare cursor accumulated job-only restart credit"
        );
    }

    /// The finish path applies the same rule. A write that lands after the traversal reached its
    /// end, but before the inventory is issued, is excused if the attempt warmed a record, here
    /// the one cold Studio record it validated and installed.
    #[test]
    fn an_overtaken_finish_whose_attempt_warmed_a_record_is_excused() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        kept_studio_source(&mut store, 1);
        store.inventory_cache.clear_for_test();
        let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
        let mut job = store.begin_epoch_inventory_job(full).unwrap();
        drive_with_writes(&mut store, &mut job, false);
        store.epoch_mutation_guard();
        let EpochInventoryOutcome::Restarted(job) = store.finish_epoch_inventory_job(job).unwrap()
        else {
            panic!("an overtaken finish did not restart");
        };
        assert_eq!(
            (job.progress_restarts_for_test(), job.restarts_for_test()),
            (1, 0),
            "an overtaken finish whose attempt warmed a record was charged"
        );
    }

    /// The ceiling (15.9, M2), on the rule itself: once a job has had `MAX_PROGRESS_RESTARTS`
    /// restarts excused, a restart is charged even if its attempt warmed a new record. Reaching
    /// the ceiling through a real vault would take that many cold records.
    #[test]
    fn progress_excuses_stop_at_the_ceiling() {
        let mut credited = std::collections::BTreeSet::new();
        let mut progress = MAX_PROGRESS_RESTARTS - 1;
        let key = |n: u8| (EpochRecordKind::Studio, [n; 32]);
        assert!(excused_as_progress(
            &mut credited,
            &mut progress,
            vec![key(1)]
        ));
        assert_eq!(progress, MAX_PROGRESS_RESTARTS);
        assert!(
            !excused_as_progress(&mut credited, &mut progress, vec![key(2)]),
            "a restart past the ceiling was excused"
        );
        assert!(
            credited.contains(&key(2)),
            "a warm past the ceiling was not credited"
        );
        assert!(!excused_as_progress(
            &mut std::collections::BTreeSet::new(),
            &mut 0,
            Vec::new()
        ));
    }

    /// The three ways a scan issues its inventory, each of which must prune.
    #[derive(Clone, Copy, Debug)]
    enum Finish {
        /// `EpochStorageScan::finish`, the synchronous scans.
        Scan,
        /// `finish_epoch_inventory_job`, the converted background owners.
        Job,
        /// `finish_epoch_storage_scan`, a bare cursor.
        Cursor,
    }

    /// A complete scan of `coverage`, issued through `how`.
    fn finish_by(store: &mut ServerStore, coverage: EpochInventoryCoverage, how: Finish) {
        match how {
            Finish::Scan => {
                collect_with(store, coverage);
            }
            Finish::Job => {
                let clock = ManualClock::new(0);
                let mut job = store.begin_epoch_inventory_job(coverage).unwrap();
                drive_to_end(store, &mut job, &clock);
                assert!(
                    matches!(
                        store.finish_epoch_inventory_job(job).unwrap(),
                        EpochInventoryOutcome::Complete(_)
                    ),
                    "a quiet vault's job did not complete"
                );
            }
            Finish::Cursor => {
                let mut cursor = store.begin_epoch_storage_scan(coverage).unwrap();
                while !store
                    .step_epoch_storage_scan(&mut cursor, ENTRIES_PER_STEP, None)
                    .unwrap()
                    .complete
                {}
                store.finish_epoch_storage_scan(cursor).unwrap();
            }
        }
    }

    /// M2: a completed scan drops the memo entry of a record that is gone and keeps the others,
    /// and a scan that does not read a family leaves that family's entries alone. Through each
    /// of the three finish paths, since each prunes separately (review of M2, MEDIUM-1).
    #[test]
    fn a_completed_scan_prunes_a_removed_records_entry_within_its_coverage() {
        for how in [Finish::Scan, Finish::Job, Finish::Cursor] {
            let root = tempfile::tempdir().unwrap();
            let mut store = open(root.path());
            kept_studio_source(&mut store, 1);
            kept_studio_source(&mut store, 2);
            let full = EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsRegistryAndStudio;
            collect_with(&mut store, full);
            let keys = studio_keys_on_disk(&store);
            assert_eq!(keys.len(), 2, "precondition: two Studio records");
            for key in &keys {
                assert!(
                    store.inventory_cache.holds_for_test(*key),
                    "precondition: both records are memoized"
                );
            }

            // Removed the way any production removal is: under the mutation guard.
            let (gone, kept) = (keys[0], keys[1]);
            store.epoch_mutation_guard();
            fs::remove_file(store.dir.join("servers").join(format!(
                "{}{}",
                hex::encode(gone.1),
                EpochRecordKind::Studio.suffix()
            )))
            .unwrap();
            finish_by(&mut store, full, how);
            assert!(
                !store.inventory_cache.holds_for_test(gone),
                "a removed record's entry survived a completed scan, finished by {how:?}"
            );
            assert!(
                store.inventory_cache.holds_for_test(kept),
                "a record still on disk was pruned, finished by {how:?}"
            );

            // A Registry entry naming no file: kept by a scan that does not read Registry
            // records, pruned by one that does. And a Recovery-only scan keeps every Studio entry.
            let registry = (EpochRecordKind::Registry, [0xAB; 32]);
            store.inventory_cache.put(
                registry,
                10,
                blake3::hash(b"absent"),
                StorageRecord {
                    id: [0; 32],
                    document: [1; 32],
                    footprint: Default::default(),
                },
            );
            stage(&mut store, 7, &document(b"group", b"prune"), 1);
            finish_by(&mut store, EpochInventoryCoverage::RecoveryOnly, how);
            finish_by(
                &mut store,
                EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents,
                how,
            );
            assert!(
                store.inventory_cache.holds_for_test(kept)
                    && store.inventory_cache.holds_for_test(registry),
                "a scan pruned a family outside its coverage, finished by {how:?}"
            );
            finish_by(
                &mut store,
                EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsAndRegistry,
                how,
            );
            assert!(
                !store.inventory_cache.holds_for_test(registry),
                "a Registry scan kept an entry for a record it did not find, finished by {how:?}"
            );
            assert!(store.inventory_cache.holds_for_test(kept));
        }
    }

    /// A copy of a validated result, for tests that offer the same one more than once.
    fn validated_clone(validated: &ValidatedEpochRecord) -> ValidatedEpochRecord {
        ValidatedEpochRecord {
            identity: validated.identity.clone(),
            mount: validated.mount.clone(),
            generation: validated.generation.clone(),
            key: validated.key,
            server: validated.server,
            document: validated.document.clone(),
            size: validated.size,
            digest: validated.digest,
            body: ValidatedRecordBody {
                record: validated.body.record,
                cids: validated.body.cids.clone(),
                // Copied, not dropped: an Intents result without its facts is refused by the
                // memo, and would plant a fact-less entry if it were not (15.9, L5).
                intent: validated.body.intent,
                metadata: validated.body.metadata,
                required: validated.body.required,
            },
        }
    }
}
