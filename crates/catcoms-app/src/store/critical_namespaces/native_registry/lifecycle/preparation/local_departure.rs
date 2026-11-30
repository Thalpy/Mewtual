//! Custody for the real native registry while the independent departure
//! transaction owns the Current, Stage and shared claim names.
use super::super::super::data::FounderBindingData;
use super::*;
use crate::store::critical_namespaces::local_departure_namespace::{Departure, Role};
use crate::store::persistence::native_registry::lifecycle::review_declaration::ReviewDeclarationInventory;
use crate::store::ServerStore;

/// Holds the selected original native row and its immutable marker and
/// index. The caller still needs an admission from that exact live row.
/// Recovery of an already active A2 requires a separate replacement proof.
pub(in crate::store) struct OriginalDepartureRegistry {
    native: ReviewDeclarationInventory,
    departure: Departure,
    founder: Option<FounderBindingData>,
}

impl OriginalDepartureRegistry {
    pub(in crate::store) fn capture(store: &ServerStore) -> Result<Self, AppError> {
        let policy = store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?;
        let native = ReviewDeclarationInventory::capture(
            store,
            policy.native_pool.as_ref().ok_or_else(refused)?,
        )?;
        let value = Self::authenticate(store, native, None)?;
        value.native.require_original(store)?;
        Ok(value)
    }

    /// Open the registry against the original encrypted predecessor. The
    /// owning Leave handler proves this frame and its physical role before
    /// passing it here, including when Current already selects departure.
    pub(in crate::store) fn recover(
        store: &ServerStore,
        predecessor: &[u8],
    ) -> Result<Self, AppError> {
        let policy = store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?;
        let native = ReviewDeclarationInventory::capture_linked_read(
            store,
            policy.native_pool.as_ref().ok_or_else(refused)?,
        )?;
        Self::authenticate(store, native, Some(predecessor))
    }

    fn authenticate(
        store: &ServerStore,
        native: ReviewDeclarationInventory,
        predecessor: Option<&[u8]>,
    ) -> Result<Self, AppError> {
        use super::super::data::{Backend, BirthKind};

        native.require_preserved(store)?;
        let layout = native.linked_layout(store)?;
        let predecessor = predecessor.unwrap_or_else(|| native.catalog().0);
        let key = Zeroizing::new(store.keys.db_key()?);
        let plain = Zeroizing::new(unseal(&key, &unframe(predecessor)?)?);
        let parsed = parse_selected_catalog(store, &plain, &layout.vault)?;
        if parsed.current_layout != Some(layout)
            || parsed.joined_pin_payload.is_none()
            || parsed.rejoin_payload.is_some()
            || parsed.indexed_history_payload.is_some()
        {
            return Err(refused());
        }
        let capability = Capability {
            original: NativeCapabilityData::for_current_data(layout, &layout.encode_data()?)?,
        };
        let (index_frame, marker_frame) = native.index_and_marker();
        let index = authenticate_fixed_index(
            &key,
            capability,
            parsed.native_registry_payload.ok_or_else(refused)?,
            (index_frame, marker_frame),
        )?;
        let [row] = index.rows.as_slice() else {
            return Err(refused());
        };
        let (role, context, founder) = match &row.backend {
            Backend::Founder { birth, binding }
                if birth.kind == BirthKind::NativeFounder
                    && binding.vault == layout.vault
                    && binding.layout == layout.root =>
            {
                let audit = (!row.is_dm && binding.signer == birth.signer).then(|| binding.clone());
                (Role::Founder, birth.invocation, audit)
            }
            Backend::Joined { birth, binding }
                if birth.kind.is_native_joined()
                    && binding.vault == layout.vault
                    && binding.layout == layout.root
                    && binding.join_context == binding.source =>
            {
                (Role::Joined, birth.request, None)
            }
            _ => return Err(refused()),
        };
        let mut registry =
            blake3::Hasher::new_derive_key("catcoms/private-chat-v2-local-leave-registry/v1");
        registry.update(blake3::hash(index_frame).as_bytes());
        registry.update(blake3::hash(marker_frame).as_bytes());
        let departure = Departure {
            role,
            row: row.id,
            identity: row.identity,
            context,
            registry: *registry.finalize().as_bytes(),
            replacement: [0; 32],
            catalog_frame: *blake3::hash(predecessor).as_bytes(),
        };
        native.require_preserved(store)?;
        Ok(Self {
            native,
            departure,
            founder,
        })
    }

    /// Authenticate the original founder bootstrap under the paid archive
    /// root. The caller derives the public scope and drops the opened state.
    pub(in crate::store) fn founder_history_source(
        &self,
        store: &ServerStore,
        archive: &crate::store::critical_namespaces::archive_bootstrap::MountedRoot,
    ) -> Result<crate::store::RetainedBootstrapSourceData, AppError> {
        self.require_preserved(store, self.departure)?;
        let original = self.founder.as_ref().ok_or_else(refused)?;
        let source = store.read_saved_bootstrap_source_under_root(
            archive,
            &original.group,
            original.signer,
        )?;
        let data = source.data();
        let context = data.view_data().context.spec_data();
        if context.vault != original.vault
            || context.group != original.group
            || context.signer != original.signer
            || context.profile.as_bytes() != &original.profile
            || data.source_id_data().as_bytes() != &original.source
        {
            return Err(refused());
        }
        self.require_preserved(store, self.departure)?;
        Ok(source)
    }

    pub(in crate::store) fn departure(&self) -> Departure {
        self.departure
    }

    pub(in crate::store) fn original_catalog(&self) -> (&[u8], catcoms_storage::kept::SessionId) {
        self.native.catalog()
    }

    pub(in crate::store) fn require_preserved(
        &self,
        store: &ServerStore,
        departure: Departure,
    ) -> Result<(), AppError> {
        if departure != self.departure {
            return Err(refused());
        }
        self.native.require_preserved(store)
    }
}
