//! The fixed native file roles unchanged across a review catalog declaration.
//! Its owner independently holds the exact claim, Catalog Stage and other
//! fixed evidence. The linked sibling retains native input without excluding
//! the separately proved installed rejoin.
use super::*;

pub(in crate::store) const REVIEW_INVENTORY_FEE: usize = 3 * native::MAX_CATALOG_FRAME
    + 4 * MAX_INDEX_FRAME
    + 4 * native::MAX_MARKER_FRAME
    + 2 * EXPECTED_CURRENT_FEE
    + 128 * 1024;

pub(in crate::store) struct ReviewDeclarationInventory {
    expected: ExpectedCurrentInputs,
    base: operational::IndexSnapshot,
    mount: crate::store::chat_admission::PhysicalMountNegative,
    _physical: catcoms_storage::VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

impl ReviewDeclarationInventory {
    pub(in crate::store) fn capture(
        store: &ServerStore,
        pool: &critical::read_pool::CriticalCatalogReadPool,
    ) -> Result<Self, AppError> {
        let value = Self::capture_base(store, pool)?;
        value.require_original(store)?;
        Ok(value)
    }

    /// Acquire and authenticate the original inventory in the same cut.
    /// The layout read already checks the complete held original.
    pub(in crate::store) fn capture_with_layout(
        store: &ServerStore,
        pool: &critical::read_pool::CriticalCatalogReadPool,
    ) -> Result<
        (
            Self,
            critical::archive_current_namespace_codec::CurrentLayoutData,
        ),
        AppError,
    > {
        let inventory = Self::capture_base(store, pool)?;
        let layout = inventory.layout(store)?;
        Ok((inventory, layout))
    }

    /// The warm ActionV1 recipient authenticates the held layout between its
    /// original inventory check and the caller's complete first-write proof.
    pub(in crate::store) fn capture_warm_recipient(
        store: &ServerStore,
        pool: &critical::read_pool::CriticalCatalogReadPool,
    ) -> Result<
        (
            Self,
            critical::archive_current_namespace_codec::CurrentLayoutData,
        ),
        AppError,
    > {
        let inventory = Self::capture(store, pool)?;
        let layout = inventory.expected.authenticate_held_bytes(store)?;
        Ok((inventory, layout))
    }

    fn capture_base(
        store: &ServerStore,
        pool: &critical::read_pool::CriticalCatalogReadPool,
    ) -> Result<Self, AppError> {
        let fee =
            pool.try_reserve_classified(REVIEW_INVENTORY_FEE, || AppError::ChatV2RegistryBusy)?;
        let value = Self {
            expected: ExpectedCurrentInputs::capture(store, &fee, pool)?,
            base: operational::IndexSnapshot::capture_lifecycle_inventory(store)?,
            mount: store.capture_physical_mount_negative(),
            _physical: store._session.retain_for_physical_work(),
            _fee: fee,
        };
        Ok(value)
    }

    /// DATA-only native file custody while a linked declaration owns
    /// the shared claim or has already selected Current. The caller must
    /// prove the exact installed A2 and the complete lower role footprint.
    pub(in crate::store) fn capture_linked_read(
        store: &ServerStore,
        pool: &critical::read_pool::CriticalCatalogReadPool,
    ) -> Result<Self, AppError> {
        let value = Self::capture_base(store, pool)?;
        value.require_linked_preserved(store)?;
        Ok(value)
    }

    pub(in crate::store) fn linked_layout(
        &self,
        store: &ServerStore,
    ) -> Result<critical::archive_current_namespace_codec::CurrentLayoutData, AppError> {
        self.require_linked_preserved(store)?;
        self.expected.authenticate(store)
    }

    /// Stable fixed role order for the linked declaration's parent digest.
    pub(in crate::store) fn linked_root_frames(&self) -> [&[u8]; 4] {
        [
            self.expected.archive.raw(),
            self.expected.current.raw(),
            self.base.marker(),
            self.base.index(),
        ]
    }

    pub(in crate::store) fn layout(
        &self,
        store: &ServerStore,
    ) -> Result<critical::archive_current_namespace_codec::CurrentLayoutData, AppError> {
        self.require_original(store)?;
        self.expected.authenticate(store)
    }

    pub(in crate::store) fn catalog(&self) -> (&[u8], SessionId) {
        (self.base.catalog(), self.base.catalog.identity())
    }

    pub(in crate::store) fn index_and_marker(&self) -> (&[u8], &[u8]) {
        (self.base.index(), self.base.marker())
    }

    pub(in crate::store) fn require_original(&self, store: &ServerStore) -> Result<(), AppError> {
        self.require_preserved(store)?;
        self.base
            .catalog
            .require(&path(store, false, critical::Slot::Current.name())?)?;
        self.require_preserved(store)
    }

    /// Used after the catalog writer has proved that its actual Stage inode
    /// is Current. The catalog and governance claim have their own roles.
    pub(in crate::store) fn require_preserved(&self, store: &ServerStore) -> Result<(), AppError> {
        if store.has_rejoin_evidence()? {
            return Err(denied());
        }
        self.require_linked_preserved(store)
    }

    pub(in crate::store) fn require_linked_preserved(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        self.expected.require(store)?;
        store.require_original_physical_mount(&self.mount)?;
        self.base.require_directories(store)?;
        operational::refuse_upgrade_debt(store)?;
        refuse_upgrade_debt(store)?;
        if self.base.stage.is_some() {
            return Err(denied());
        }
        for name in [
            critical::ARCHIVE_DECLARATION_SEED,
            critical::current_group::DECLARATION_SEED,
            critical::member_outbox_layout::MEMBER_OUTBOX_SEED,
            native::SEED_NAME,
        ] {
            absent(&path(store, false, name)?)?;
        }
        absent(&path(store, true, native::INDEX_STAGE_NAME)?)?;
        self.base
            .index
            .require(&path(store, true, native::INDEX_NAME)?)?;
        self.base
            .marker
            .require(&path(store, true, native::MARKER_NAME)?)?;
        self.base.require_directories(store)?;
        self.expected.require(store)
    }
}
