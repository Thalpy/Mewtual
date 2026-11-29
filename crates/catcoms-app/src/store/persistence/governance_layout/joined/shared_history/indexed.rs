//! Closed physical handshake for the companion catalog owner. This does
//! not detect mode from file presence and never creates a missing Head.
use super::*;
use crate::store::critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat;
use crate::store::persistence::v2_shared_history::disk::indexed::{
    IndexedHeadOwner, IndexedHistoryLayout, IndexedRangesLayout,
};

pub(in crate::store) const INDEXED_MARKER_NAME: &str =
    "chat-critical-namespaces.indexed-shared-history.marker";

pub(super) struct IndexedArchiveMount {
    layout: IndexedHistoryLayout,
    format: IndexedArchiveFormat,
    marker: OpenedArchiveObject,
    head: IndexedHeadOwner,
}
impl IndexedArchiveMount {
    pub(super) fn matches_original(&self, other: &Self) -> Result<bool, AppError> {
        Ok(self.layout == other.layout
            && self.format == other.format
            && self.head.matches_original(&other.head)?
            && self.marker.1 == other.marker.1
            && session_id(&self.marker.0).map_err(io)?
                == session_id(&other.marker.0).map_err(io)?)
    }

    pub(super) fn require(&self, store: &ServerStore) -> Result<(), AppError> {
        if store
            .current_layout_policy
            .as_ref()
            .and_then(|policy| policy.native_registry.as_ref())
            .and_then(|handler| handler.lifecycle())
            .and_then(|handler| handler.indexed_history_format())
            != Some(self.format)
        {
            return Err(denied());
        }
        self.head.require()?;
        exact_held(
            &fixed(store, false, INDEXED_MARKER_NAME)?,
            &self.marker.0,
            session_id(&self.marker.0).map_err(io)?,
            &self.marker.1,
        )
    }
}

impl SelectedSharedHistory {
    #[cfg(test)]
    pub(in crate::store::persistence::governance_layout::joined) fn require_clean_ranges(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        if self.pending.is_some() {
            return Err(denied());
        }
        self.require(store)?;
        self.indexed.as_ref().ok_or_else(denied)?.head.require_clean_ranges()
    }

    /// Fresh combined declaration input, never a general archive snapshot.
    /// Its caller retains this owner and rechecks the same proof at every cut.
    pub(in crate::store::persistence::governance_layout::joined) fn empty_ranges_parent(
        &self,
        store: &ServerStore,
    ) -> Result<([u8; 32], [u8; 32], [u8; 32]), AppError> {
        let indexed = self.indexed.as_ref().ok_or_else(denied)?;
        self.require(store)?;
        let names = bounded_entries(&self.directory, 1)?;
        if names.as_slice() != [crate::store::persistence::v2_shared_history::INDEXED_HEAD_NAME] {
            return Err(denied());
        }
        let key = member_outbox_key(store)?;
        let head = indexed.head.empty_ranges_digest(&key)?;
        self.require(store)?;
        Ok((
            indexed.layout.0,
            *blake3::hash(&indexed.marker.1).as_bytes(),
            head,
        ))
    }
    /// Negative overlap check for the declaration/recovery's actual files.
    /// This neither reopens names nor adopts a caller's decoded binding;
    /// the physical caller still brackets it with its original proof.
    pub(in crate::store::persistence::governance_layout::joined) fn require_original_indexed_outputs(
        &self,
        marker: &File,
        head: &File,
        head_frame: &[u8],
    ) -> Result<(), AppError> {
        let indexed = self.indexed.as_ref().ok_or_else(denied)?;
        if session_id(marker).map_err(io)? != session_id(&indexed.marker.0).map_err(io)?
            || marker.metadata().map_err(io)?.len() != indexed.marker.1.len() as u64
        {
            return Err(denied());
        }
        let mut file = marker.try_clone().map_err(io)?;
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(0)).map_err(io)?;
        let mut bytes = [0u8; 32];
        std::io::Read::read_exact(&mut file, &mut bytes).map_err(io)?;
        if indexed.marker.1.as_slice() != bytes {
            return Err(denied());
        }
        self.directory.require()?;
        indexed.head.require_original_file(head, head_frame)
    }

    /// The caller is the authenticated ID13 catalog/declaration owner,
    /// before exposing a native row. `descriptor` remains the exact ID8
    /// entry; `companion` is the separately parsed exact ID13 entry. A
    /// caller DTO or the mere presence of new files cannot select this.
    /// Old capture() intentionally remains v1 and refuses indexed names.
    pub(in crate::store::persistence::governance_layout::joined) fn capture_indexed(
        store: &ServerStore,
        descriptor: &[u8],
        companion: &[u8],
        layout: CurrentLayoutData,
        vault_key: &[u8; 32],
    ) -> Result<Self, AppError> {
        Self::capture_indexed_format(
            store,
            descriptor,
            companion,
            layout,
            vault_key,
            IndexedArchiveFormat::ActionV1,
        )
    }
    pub(in crate::store::persistence::governance_layout::joined) fn capture_indexed_format(
        store: &ServerStore,
        descriptor: &[u8],
        companion: &[u8],
        layout: CurrentLayoutData,
        vault_key: &[u8; 32],
        format: IndexedArchiveFormat,
    ) -> Result<Self, AppError> {
        let mut mounted = Self::capture(store, descriptor, layout, vault_key)?;
        let binding: [u8; 32] = companion.try_into().map_err(|_| denied())?;
        let marker = read(&fixed(store, false, INDEXED_MARKER_NAME)?, 32)?.ok_or_else(denied)?;
        let expected =
            crate::store::critical_namespaces::indexed_shared_history_namespace::marker_data_for(
                format, vault_key, companion,
            )?;
        if marker.1.as_slice() != expected {
            return Err(denied());
        }
        let key = member_outbox_key(store)?;
        let head = match format {
            IndexedArchiveFormat::ActionV1 => {
                IndexedHeadOwner::capture(&mounted.directory, &key, IndexedHistoryLayout(binding))?
            }
            IndexedArchiveFormat::RangesV2 => IndexedHeadOwner::capture_ranges(
                &mounted.directory,
                &key,
                IndexedRangesLayout(binding),
            )?,
        };
        mounted.indexed = Some(IndexedArchiveMount {
            layout: IndexedHistoryLayout(binding),
            format,
            marker,
            head,
        });
        mounted.require(store)?;
        Ok(mounted)
    }

    pub(super) fn open_disk(
        &self,
        scope: SharedHistoryScope,
        pool: CriticalCatalogReadPool,
        key: &[u8; 32],
    ) -> Result<SharedHistoryDisk, AppError> {
        let directory = self.directory.try_clone()?;
        if let Some(indexed) = &self.indexed {
            SharedHistoryDisk::from_indexed_held(
                directory,
                scope,
                SharedHistoryDiskQuota::native(),
                pool,
                key,
                indexed.head.clone(),
            )
        } else {
            SharedHistoryDisk::from_held(
                directory,
                scope,
                SharedHistoryDiskQuota::native(),
                pool,
                key,
            )
        }
    }
}

impl ServerStore {
    /// Constructor-selected mode from the actual held mount. A read error is
    /// never a reason to guess the older mode or rebuild a compatibility list.
    /// This observation grants neither serving nor archive-repair authority.
    pub(in crate::store) fn selected_shared_history_is_ranges(&self) -> Result<bool, AppError> {
        let slot = self.shared_history_mount.try_lock().map_err(|_| denied())?;
        let mounted = slot.as_ref().ok_or_else(denied)?;
        mounted.require(self)?;
        Ok(mounted
            .indexed
            .as_ref()
            .is_some_and(|index| index.format == IndexedArchiveFormat::RangesV2))
    }

    /// Inspect the actual retained cold selection BEFORE its final proof
    /// moves that same owner into the installed mount. No later file read
    /// is inserted after the native cold-tail fence.
    pub(in crate::store) fn require_cold_indexed_history_format(
        &self,
        expected: IndexedArchiveFormat,
    ) -> Result<(), AppError> {
        let selected = self.joined_pin_selection.try_lock().map_err(|_| denied())?;
        let archive = selected
            .as_ref()
            .and_then(|selected| selected.shared_history.as_ref())
            .ok_or_else(denied)?;
        if archive.indexed.as_ref().map(|index| index.format) != Some(expected) {
            return Err(denied());
        }
        Ok(())
    }
    /// Final negative on the actual constructor-selected archive, not a
    /// decoded mode/status label. Used before exposing the explicit opener.
    pub(in crate::store) fn require_mounted_indexed_history_format(
        &self,
        expected: IndexedArchiveFormat,
    ) -> Result<(), AppError> {
        let slot = self.shared_history_mount.try_lock().map_err(|_| denied())?;
        let mounted = slot.as_ref().ok_or_else(denied)?;
        mounted.require(self)?;
        if mounted.indexed.as_ref().map(|index| index.format) != Some(expected) {
            return Err(denied());
        }
        Ok(())
    }
}
