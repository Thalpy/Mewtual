//! Read-only local preparation. The original admission stays selected.
use super::*;
use crate::store::persistence::v2_shared_history::{
    SharedHistoryMigrationBundle, SharedHistoryMigrationCensus,
};
use catcoms_rt::transport::RequestCancellationObservation;
use catcoms_storage::private_chat_page::PrivateChatPageId;
use std::sync::Weak;

/// One paid census for the original, installed ID8 archive. It retains
/// neither the row nor the vault lease and cannot select a successor.
pub struct NativeTextJoinedArchiveMigrationCensus {
    row: Weak<JoinedRowSelection>,
    channel: u128,
    caller: RequestCancellationObservation,
    archive: SharedHistoryMigrationCensus,
}

/// One original selected ciphertext, paid while the opaque result is held.
/// It carries no file owner or permission to replace the selected archive.
pub struct NativeTextJoinedArchiveMigrationBundle(SharedHistoryMigrationBundle);

catcoms_rt::redacted_debug! {
    NativeTextJoinedArchiveMigrationCensus;
    NativeTextJoinedArchiveMigrationBundle;
}

impl NativeTextJoinedArchiveMigrationBundle {
    /// Exact signed ActionId, encrypted manifest address, and original
    /// ciphertext. This borrow keeps the bundle's existing payment attached.
    pub fn encrypted_original_data(&self) -> (ActionId, PrivateChatPageId, &[u8]) {
        (self.0.action(), self.0.manifest(), self.0.ciphertext())
    }
}

impl NativeTextJoinedArchiveMigrationCensus {
    /// Number of checked originals and total selectors found at capture.
    pub fn progress(&self) -> (usize, usize) {
        self.archive.progress()
    }

    /// A completed inventory's historical digest. Promotion still has
    /// to prove the physical source again under its own selection guard.
    pub fn completed_digest(&self) -> Option<[u8; 32]> {
        let original = self.row.upgrade()?;
        let selection = NativeTextJoinedRowSelection { original };
        if self.caller.is_cancelled() || !selection.is_current_cached() {
            return None;
        }
        let digest = self.archive.completed_digest()?;
        (!self.caller.is_cancelled() && selection.is_current_cached()).then_some(digest)
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// Capture the existing ID8 directory on this held A1 row. No bundle is
    /// opened until the first advance, and no archive file is written.
    pub fn begin_archive_migration_census(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedArchiveMigrationCensus, V2MemberSaveRefusal> {
        self.with_held_registry_receiver(selection, caller, |source| {
            require_pre_rejoin_archive(source.store)?;
            let archive = source
                .store
                .begin_shared_history_migration_census(source.history_scope(channel))
                .map_err(migration_refusal)?;
            require_pre_rejoin_archive(source.store)?;
            Ok(NativeTextJoinedArchiveMigrationCensus {
                row: Arc::downgrade(&selection.original),
                channel,
                caller: caller.observe(),
                archive,
            })
        })
    }

    /// Read at most eight exact selector/bundle pairs. Failure consumes the
    /// census so partial evidence cannot later become a complete result.
    pub fn advance_archive_migration_census(
        &self,
        selection: &NativeTextJoinedRowSelection,
        census: NativeTextJoinedArchiveMigrationCensus,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedArchiveMigrationCensus, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !census.row.ptr_eq(&Arc::downgrade(&selection.original)) {
            return Err(Refusal::Stale);
        }
        let NativeTextJoinedArchiveMigrationCensus {
            row,
            channel,
            caller: original_caller,
            archive,
        } = census;
        // A transient observation may retire the caller's last work owner.
        // Keep those checks outside the held registry and disk guards.
        if original_caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let result = self.with_held_registry_receiver(selection, caller, |source| {
            require_pre_rejoin_archive(source.store)?;
            let result = source.store.advance_shared_history_migration_census(
                source.history_scope(channel),
                archive,
                || {
                    if caller.is_cancelled() || !selection.is_current_cached() {
                        return Err(crate::store::critical_namespaces::refused());
                    }
                    Ok(())
                },
            );
            if caller.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            let archive = result.map_err(migration_refusal)?;
            require_pre_rejoin_archive(source.store)?;
            Ok(archive)
        });
        if original_caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(NativeTextJoinedArchiveMigrationCensus {
            row,
            channel,
            caller: original_caller,
            archive: result?,
        })
    }

    /// Reopen one recorded pair against the original live row, exact disk
    /// revision and physical registry. The ordinal is in the census's local
    /// deterministic order and cannot address an unrelated archive record.
    pub fn reopen_archive_migration_bundle(
        &self,
        selection: &NativeTextJoinedRowSelection,
        census: &NativeTextJoinedArchiveMigrationCensus,
        ordinal: usize,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedArchiveMigrationBundle, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !census.row.ptr_eq(&Arc::downgrade(&selection.original)) {
            return Err(Refusal::Stale);
        }
        if census.caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let result = self.with_held_registry_receiver(selection, caller, |source| {
            require_pre_rejoin_archive(source.store)?;
            let original = source.store.reopen_shared_history_migration_bundle(
                source.history_scope(census.channel),
                &census.archive,
                ordinal,
            );
            require_pre_rejoin_archive(source.store)?;
            original.map_err(migration_refusal)
        });
        if census.caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        result.map(NativeTextJoinedArchiveMigrationBundle)
    }

    /// Make a recoverable staging claim for the exact mounted A1 history.
    /// This covers only the private claim. The old archive remains live.
    pub fn cover_archive_migration_claim(
        &self,
        selection: &NativeTextJoinedRowSelection,
        census: &NativeTextJoinedArchiveMigrationCensus,
        caller: &RequestCancellation,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !census.row.ptr_eq(&Arc::downgrade(&selection.original)) {
            return Err(Refusal::Stale);
        }
        if census.caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let result = self.with_held_registry_receiver(selection, caller, |source| {
            let origin = source.held_a1.ok_or(Refusal::Unavailable)?;
            require_pre_rejoin_archive(source.store)?;
            let covered = source.store.cover_shared_history_migration_claim(
                source.history_scope(census.channel),
                &census.archive,
                origin,
                || {
                    if caller.is_cancelled() || !selection.is_current_cached() {
                        return Err(crate::store::critical_namespaces::refused());
                    }
                    Ok(())
                },
            );
            if caller.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            require_pre_rejoin_archive(source.store)?;
            covered.map_err(migration_refusal)
        });
        if census.caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        result
    }
}

fn require_pre_rejoin_archive(store: &ServerStore) -> Result<(), V2MemberSaveRefusal> {
    if store.has_rejoin_evidence().map_err(migration_refusal)? {
        return Err(V2MemberSaveRefusal::Unavailable);
    }
    Ok(())
}

fn migration_refusal(error: AppError) -> V2MemberSaveRefusal {
    match error {
        AppError::ChatV2ArchiveBusy => V2MemberSaveRefusal::Busy,
        _ => V2MemberSaveRefusal::Failed,
    }
}
