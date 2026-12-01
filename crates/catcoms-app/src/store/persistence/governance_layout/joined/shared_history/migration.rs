//! A private claim beside an established vault. Ordinary archive selection
//! does not consult this role. No target can be selected from a claim alone.
use super::*;
use crate::store::persistence::native_registry::lifecycle::upgrade::UpgradeInventory;
use catcoms_storage::kept::cover_chat_archive_migration_claim;

impl ServerStore {
    /// Cover a deterministic claim for this exact supported source. Another
    /// pending archive save or a mismatched existing claim is preserved.
    pub(in crate::store) fn cover_shared_history_migration_claim(
        &self,
        scope: SharedHistoryScope,
        census: &SharedHistoryMigrationCensus,
        origin: &UpgradeInventory,
        require_current: impl Fn() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.with_selected_shared_history_disk(scope, None, true, |disk, _, key, _| {
            let mut hash =
                blake3::Hasher::new_derive_key("catcoms/chat-v2/held-a1-migration-source/v1");
            for frame in [origin.catalog(), origin.index(), origin.marker()] {
                hash.update(blake3::hash(frame).as_bytes());
            }
            let claim = disk.migration_claim_frame(key, census, *hash.finalize().as_bytes())?;
            let _lease = self._session.retain_for_physical_work();
            let vault = origin.held_migration_vault(self)?;
            require_current()?;
            cover_chat_archive_migration_claim(vault, claim.bytes(), |previous| {
                claim.authenticates(previous)
            })
            .map_err(io)?;
            require_current()
        })
    }
}
