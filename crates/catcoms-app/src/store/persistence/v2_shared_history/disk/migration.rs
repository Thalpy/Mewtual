//! A private inventory of exact ID8 originals. It retains data and a weak
//! observation of the original disk, never a write or selection capability.
use super::*;
use catcoms_replication::chat::Body;
use catcoms_storage::kept::CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

const RECORDS_PER_TURN: usize = 8;
// Pay for retained selector names, bundle accounting and verified locators.
// The separate disk fee pays for the bounded directory and the read buffers.
pub(in crate::store::persistence) const ARCHIVE_CENSUS_FEE: usize =
    MAX_RECORDS_PER_DIRECTORY * 512 + 4096;

pub(in crate::store) struct SharedHistoryMigrationCensus {
    observation: SharedHistoryObservation,
    scope_id: [u8; 32],
    remaining: Vec<String>,
    unmatched_bundles: BTreeSet<PrivateChatPageId>,
    records: Vec<MigrationOriginal>,
    bytes: usize,
    payment: CatalogReadReservation,
}

#[derive(PartialEq, Eq)]
struct MigrationOriginal {
    selected: SelectedHistoryRecord,
    admission: OwnerFactId,
    original_digest: [u8; 32],
    bundle_digest: [u8; 32],
    bundle_bytes: usize,
    selector_digest: [u8; 32],
    selector_bytes: usize,
    target: ActionId,
    is_create: bool,
}

const _: () = assert!(std::mem::size_of::<MigrationOriginal>() <= 256);

const CLAIM_PAYLOAD_BYTES: usize = 64;
const _: () = assert!(CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES == CLAIM_PAYLOAD_BYTES + 32);

/// Authentication of an earlier complete frame uses the same scope key
/// even after its registry and census commitments have changed.
pub(in crate::store::persistence) struct MigrationClaimFrame {
    bytes: [u8; CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES],
    key: Zeroizing<[u8; 32]>,
}

impl MigrationClaimFrame {
    pub(in crate::store::persistence) fn bytes(&self) -> &[u8; CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES] {
        &self.bytes
    }

    pub(in crate::store::persistence) fn authenticates(
        &self,
        previous: &[u8; CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES],
    ) -> bool {
        // BLAKE3's Hash equality compares a 32-byte tag in constant time.
        claim_tag(&self.key, &previous[..CLAIM_PAYLOAD_BYTES]).eq(&previous[CLAIM_PAYLOAD_BYTES..])
    }
}

fn claim_tag(key: &[u8; 32], payload: &[u8]) -> blake3::Hash {
    blake3::Hasher::new_keyed(key)
        .update(b"complete archive migration claim\0")
        .update(payload)
        .finalize()
}

/// One exact, paid ciphertext for a separate archive writer. The bundle
/// grants neither membership nor authority to select the target archive.
pub(in crate::store) struct SharedHistoryMigrationBundle {
    record: MigrationOriginal,
    ciphertext: Zeroizing<Vec<u8>>,
    _payment: CatalogReadReservation,
}

impl SharedHistoryMigrationBundle {
    pub(in crate::store) fn action(&self) -> ActionId {
        self.record.selected.action
    }

    pub(in crate::store) fn manifest(&self) -> PrivateChatPageId {
        self.record.selected.manifest
    }

    pub(in crate::store) fn ciphertext(&self) -> &[u8] {
        &self.ciphertext
    }
}

impl SharedHistoryMigrationCensus {
    pub(in crate::store) fn progress(&self) -> (usize, usize) {
        (
            self.records.len(),
            self.records.len() + self.remaining.len(),
        )
    }

    /// Historical evidence for a later, independent promotion proof.
    /// The commitment does not prove the current names or select a new index.
    pub(in crate::store) fn completed_digest(&self) -> Option<[u8; 32]> {
        if !self.remaining.is_empty() || !self.unmatched_bundles.is_empty() {
            return None;
        }
        self.observation
            .with_publication(|| {
                let mut hash =
                    blake3::Hasher::new_derive_key("catcoms/chat-v2/id8-migration-census/v2");
                hash.update(&self.scope_id);
                hash.update(&(self.records.len() as u64).to_be_bytes());
                hash.update(&(self.bytes as u64).to_be_bytes());
                for record in &self.records {
                    hash.update(record.selected.action.as_bytes());
                    hash.update(record.selected.manifest.as_bytes());
                    hash.update(record.admission.as_bytes());
                    hash.update(&record.original_digest);
                    hash.update(&record.bundle_digest);
                    hash.update(&(record.bundle_bytes as u64).to_be_bytes());
                    hash.update(&record.selector_digest);
                    hash.update(&(record.selector_bytes as u64).to_be_bytes());
                    hash.update(record.target.as_bytes());
                    hash.update(&[u8::from(record.is_create)]);
                }
                *hash.finalize().as_bytes()
            })
            .ok()
    }
}

impl SharedHistoryDisk {
    pub(in crate::store::persistence) fn begin_migration_census(
        &self,
        key: &[u8; 32],
        session: &VaultSessionGuard,
        payment: CatalogReadReservation,
        scratch: &CatalogReadReservation,
    ) -> Result<SharedHistoryMigrationCensus, AppError> {
        payment.validate(&self.pool, ARCHIVE_CENSUS_FEE)?;
        scratch.validate(&self.pool, self.disk_fee())?;
        self.require_key(key)?;
        if self.indexed.is_some() {
            return Err(refused());
        }
        let _lease = session.retain_for_physical_work();
        let revision = self.gate.try_lock().map_err(|_| refused())?;
        self.require_clean_relay()?;
        let maximum = 2 * self.quota.records;
        let names = bounded_entries(&self.directory, maximum)?;
        let mut remaining = Vec::with_capacity(self.quota.records);
        let mut unmatched_bundles = BTreeSet::new();
        for name in names {
            let (leaf, role) = history_leaf(&name)?;
            match role {
                HistoryLeaf::Wal => return Err(refused()),
                HistoryLeaf::Selector => {
                    if remaining.len() == self.quota.records {
                        return Err(refused());
                    }
                    remaining.push(leaf.to_owned());
                }
                HistoryLeaf::Bundle(manifest) => {
                    if unmatched_bundles.len() == self.quota.records
                        || !unmatched_bundles.insert(manifest)
                    {
                        return Err(refused());
                    }
                }
            }
        }
        if remaining.len() != unmatched_bundles.len() {
            return Err(refused());
        }
        self.require_clean_relay()?;
        // The original name order is independent of the filesystem's enumeration.
        remaining.sort_unstable();
        let records = Vec::with_capacity(remaining.len());
        Ok(SharedHistoryMigrationCensus {
            observation: SharedHistoryObservation {
                gate: Arc::downgrade(&self.gate),
                revision: *revision,
            },
            scope_id: self.scope.id(),
            remaining,
            unmatched_bundles,
            records,
            bytes: 0,
            payment,
        })
    }

    pub(in crate::store::persistence) fn advance_migration_census(
        &self,
        key: &[u8; 32],
        session: &VaultSessionGuard,
        mut census: SharedHistoryMigrationCensus,
        scratch: &CatalogReadReservation,
        require_current: impl Fn() -> Result<(), AppError>,
    ) -> Result<SharedHistoryMigrationCensus, AppError> {
        self.require_migration_census(&census)?;
        scratch.validate(&self.pool, self.disk_fee())?;
        self.require_key(key)?;
        let _lease = session.retain_for_physical_work();
        let revision = self.gate.try_lock().map_err(|_| refused())?;
        if *revision != census.observation.revision {
            return Err(refused());
        }
        self.require_clean_relay()?;
        for _ in 0..RECORDS_PER_TURN {
            require_current()?;
            let Some(leaf) = census.remaining.pop() else {
                break;
            };
            let (record, _) = self.read_migration_original(key, &self.directory.child(&leaf))?;
            census.bytes = census
                .bytes
                .checked_add(record.selector_bytes)
                .and_then(|bytes| bytes.checked_add(record.bundle_bytes))
                .ok_or_else(refused)?;
            if census.bytes > self.quota.bytes
                || !census.unmatched_bundles.remove(&record.selected.manifest)
            {
                return Err(refused());
            }
            census.records.push(record);
            self.require_clean_relay()?;
        }
        require_current()?;
        self.require_clean_relay()?;
        Ok(census)
    }

    pub(in crate::store::persistence) fn reopen_migration_bundle(
        &self,
        key: &[u8; 32],
        session: &VaultSessionGuard,
        census: &SharedHistoryMigrationCensus,
        ordinal: usize,
        payment: CatalogReadReservation,
    ) -> Result<SharedHistoryMigrationBundle, AppError> {
        self.require_migration_census(census)?;
        payment.validate(&self.pool, self.disk_fee())?;
        self.require_key(key)?;
        if !census.remaining.is_empty() || !census.unmatched_bundles.is_empty() {
            return Err(refused());
        }
        let expected = census.records.get(ordinal).ok_or_else(refused)?;
        let _lease = session.retain_for_physical_work();
        let revision = self.gate.try_lock().map_err(|_| refused())?;
        if *revision != census.observation.revision {
            return Err(refused());
        }
        self.require_clean_relay()?;
        let path = self.selector_path(key, expected.selected.action);
        let (record, ciphertext) = self.read_migration_original(key, &path)?;
        if &record != expected {
            return Err(refused());
        }
        self.require_clean_relay()?;
        Ok(SharedHistoryMigrationBundle {
            record,
            ciphertext,
            _payment: payment,
        })
    }

    /// Bind an inert claim to the original retained ID8 disk, a completed
    /// census and the exact native A1 source frames. Its two fields are keyed
    /// commitments, so the frame contains no unkeyed registry or census digest.
    pub(in crate::store::persistence) fn migration_claim_frame(
        &self,
        key: &[u8; 32],
        census: &SharedHistoryMigrationCensus,
        registry: [u8; 32],
    ) -> Result<MigrationClaimFrame, AppError> {
        self.require_migration_census(census)?;
        self.require_key(key)?;
        self.require_clean_relay()?;
        let digest = census.completed_digest().ok_or_else(refused)?;
        let key = Zeroizing::new(blake3::derive_key(
            "catcoms/chat-v2/archive-migration-claim-key/v2",
            &*self.scope.key(key),
        ));
        let mut bytes = [0; CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES];
        for (field, (label, original)) in bytes[..CLAIM_PAYLOAD_BYTES]
            .chunks_exact_mut(32)
            .zip([(b"registry\0" as &[u8], registry), (b"census\0", digest)])
        {
            let digest = blake3::Hasher::new_keyed(&key)
                .update(label)
                .update(&original)
                .finalize();
            field.copy_from_slice(digest.as_bytes());
        }
        let tag = claim_tag(&key, &bytes[..CLAIM_PAYLOAD_BYTES]);
        bytes[CLAIM_PAYLOAD_BYTES..].copy_from_slice(tag.as_bytes());
        self.require_clean_relay()?;
        Ok(MigrationClaimFrame { bytes, key })
    }

    fn require_migration_census(
        &self,
        census: &SharedHistoryMigrationCensus,
    ) -> Result<(), AppError> {
        census.payment.validate(&self.pool, ARCHIVE_CENSUS_FEE)?;
        let original = census.observation.gate.upgrade().ok_or_else(refused)?;
        if self.indexed.is_some()
            || !Arc::ptr_eq(&original, &self.gate)
            || census.scope_id != self.scope.id()
        {
            return Err(refused());
        }
        Ok(())
    }

    fn read_migration_original(
        &self,
        key: &[u8; 32],
        path: &std::path::Path,
    ) -> Result<(MigrationOriginal, Zeroizing<Vec<u8>>), AppError> {
        let (file, identity, raw) = read_bounded_held(path, SELECTOR_BYTES, false)?;
        let selector = self.open_selector(key, &raw)?;
        if self.selector_path(key, selector.record.action) != path {
            return Err(refused());
        }
        let mut bundle = self.open_selected_bundle_held(key, &selector)?;
        let action = bundle.original.action();
        let record = MigrationOriginal {
            selected: selector.record,
            admission: bundle.admission,
            original_digest: *bundle.original.original_digest().as_bytes(),
            bundle_digest: *blake3::hash(&bundle.bytes).as_bytes(),
            bundle_bytes: bundle.bytes.len(),
            selector_digest: *blake3::hash(&raw).as_bytes(),
            selector_bytes: raw.len(),
            target: projection_target(action, selector.record.action),
            is_create: matches!(&action.spec().body, Body::Create { .. }),
        };
        require_exact_held(path, &mut (file, identity), &raw)?;
        require_exact_held(&bundle.path, &mut bundle.held, &bundle.bytes)?;
        Ok((record, bundle.bytes))
    }
}
