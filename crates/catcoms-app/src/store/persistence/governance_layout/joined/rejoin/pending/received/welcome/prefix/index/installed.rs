//! The selected replacement's private files and Core graph. The registry
//! receipt has no constructor into this owner.
use super::*;
use crate::store::persistence::governance_layout::joined::pending::welcome::{
    member_add::MemberAdds, RecoveredMemberPrefix,
};
use crate::store::persistence::governance_layout::joined::JoinedRuntimeInputs;
use catcoms_rt::MeshTransport;
use catcoms_sync::ClosedV2JoinedNode;
use std::sync::Arc;

pub(in crate::store) struct InstalledRejoin {
    original: (NativeTextJoinedRegistrationData, SelectedRejoinRemoval),
    replacement: NativeTextJoinedRegistrationData,
    row: NativeTextJoinedRegistryRowData,
    pending: RejoinPendingOwner,
    received: RejoinReceivedOwner,
    welcome: Box<RejoinWelcomeOwner>,
    prefix: Box<RejoinPrefixOwner>,
    index: RejoinIndexOwner,
    additions: MemberAdds,
    catalog: InstalledCatalogWitness,
    // Retain the original authenticated Index3 and its physical mount while
    // using the successor. Commands can never infer authority from a new
    // file captured at an old pathname.
    inventory: RetainedNativeRejoinInventory,
}

impl InstalledRejoin {
    pub(in crate::store) fn cover_linked_review_storage(
        &self,
        store: &ServerStore,
        selected_epoch: u64,
        caller: &catcoms_rt::RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        use crate::store::persistence::governance_layout::joined::review_receive::linked_declaration;

        if caller.is_cancelled() {
            return Err(denied());
        }
        let cuts = self.linked_review_membership_cuts(store, selected_epoch)?;
        let original = self.inventory.inventory.catalog();
        let id = self.inventory.inventory.catalog_identity();
        linked_declaration::select(
            store,
            (original, id),
            cuts,
            || {
                if self.linked_review_membership_cuts(store, selected_epoch)? != cuts
                    || caller.is_cancelled()
                {
                    return Err(denied());
                }
                Ok(())
            },
            rng,
        )
    }

    pub(in crate::store::persistence::governance_layout::joined) fn linked_review_membership_cuts(
        &self,
        store: &ServerStore,
        selected_epoch: u64,
    ) -> Result<
        [critical_namespaces::review_receive_namespace::bootstrap::linked::ChainCut; 2],
        AppError,
    > {
        use crate::store::persistence::governance_layout::joined::pending::welcome::member_add::LinkedMemberCut;

        self.require_files(store)?;
        let first = store.linked_a1_cut(self.original.0, self.original.1)?;
        let continuing = self.additions.linked_review_cut(
            store,
            self.replacement.context,
            self.replacement.selected_data().2,
            LinkedMemberCut::Continuing(selected_epoch),
        )?;
        self.require_files(store)?;
        Ok([first, continuing])
    }

    /// Export encrypted fixture files only after the original A2 graph was
    /// attached and all pre-migration leaves still match.
    #[cfg(any(test, feature = "native-chat-test-hooks"))]
    pub(in crate::store) fn linked_review_fixture_files(
        &self,
        store: &ServerStore,
        rng: &mut impl CryptoRngCore,
    ) -> Result<[(&'static str, Vec<u8>); 4], AppError> {
        use crate::store::persistence::governance_layout::joined::rejoin::pending::replay_catalog::REVIEW_PREDECESSOR;
        use crate::store::persistence::governance_layout::joined::review_receive;

        self.require_files(store)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let domain = store.chat_vault_domain()?;
        let original = self.inventory.inventory.catalog();
        let (current, marker) =
            rejoin_namespace::seal_test_linked_review_catalog(&key, original, &domain, rng)?;
        let manifest = review_receive::seal_initial_linked_fixture_manifest(&key, &marker, rng)?;
        self.require_files(store)?;
        Ok([
            (REVIEW_PREDECESSOR, original.to_vec()),
            (review_receive::MARKER_NAME, marker.to_vec()),
            (
                "chat-v2-review-received/manifest.current",
                manifest.to_vec(),
            ),
            (critical_namespaces::Slot::Current.name(), current.to_vec()),
        ])
    }

    fn require_files(&self, store: &ServerStore) -> Result<(), AppError> {
        self.inventory.inventory.require(store)?;
        store.require_recovered_joined_removal(self.original.0, self.original.1)?;
        absent(&fixed(store, false, REJOIN_STAGE)?)?;
        let binding = match &self.pending {
            RejoinPendingOwner::Warm(warm) => &warm.binding,
            RejoinPendingOwner::Cold(cold) => &cold.binding,
        };
        if binding.context != self.replacement.context
            || !self.pending.matches_cookie(&self.index.pending_cookie)
            || !self.pending.matches_cookie(&self.prefix.pending_cookie)
        {
            return Err(denied());
        }
        let attempt = fixed(store, false, ATTEMPT)?;
        let pending = fixed(store, false, PENDING)?;
        require_held_rejoin_files(
            [attempt.as_path(), pending.as_path()],
            self.pending.files(binding)?,
        )?;
        self.received.require(&fixed(store, false, RECEIVED)?)?;
        self.welcome
            .entry
            .require(&fixed(store, false, SDK_ATTEMPT)?)?;
        self.welcome
            .outcome
            .as_ref()
            .ok_or_else(denied)?
            .require(&fixed(store, false, OUTCOME)?)?;
        self.prefix
            .frame
            .as_ref()
            .ok_or_else(denied)?
            .require(&fixed(store, false, PREFIX)?)?;
        self.index.record.require(&fixed(store, false, INDEX)?)?;
        self.catalog.require(store, &self.inventory.inventory)?;
        self.inventory.inventory.require(store)
    }

    pub(in crate::store) fn row(
        &self,
        store: &ServerStore,
        original: NativeTextJoinedRegistrationData,
    ) -> Result<NativeTextJoinedRegistryRowData, AppError> {
        if self.replacement != original {
            return Err(denied());
        }
        // Row identity is immutable even during an exact governing retry
        // or after a selected self-Remove. Projection checks availability
        // separately so neither can strand a covered transition.
        self.require_files(store)?;
        Ok(self.row)
    }

    pub(in crate::store) fn prior_registration(&self) -> NativeTextJoinedRegistrationData {
        self.original.0
    }

    pub(in crate::store) fn capture_prefix(
        &self,
        store: &ServerStore,
        original: NativeTextJoinedRegistrationData,
    ) -> Result<RecoveredMemberPrefix, AppError> {
        self.row(store, original)?;
        self.additions.require_current()?;
        let prior = self.original.0;
        let removal = self.original.1;
        if prior.selected_data().1 != removal.1
            || prior.signer != original.signer
            || prior.member_outbox_context_data()?.id()
                != original.member_outbox_context_data()?.id()
        {
            return Err(denied());
        }
        Ok(RecoveredMemberPrefix::capture(&self.prefix.core).with_rejoin_predecessor(removal))
    }

    pub(in crate::store) fn encode_successor(
        &self,
        store: &ServerStore,
        original: NativeTextJoinedRegistrationData,
        request: &catcoms_sync::V2MemberAddRequestData,
    ) -> Result<Vec<u8>, AppError> {
        self.row(store, original)?;
        let outcome = self.welcome.outcome.as_ref().ok_or_else(denied)?;
        let encoded = self.additions.encode_selected_successor(
            store,
            self.replacement.context,
            &outcome.frame,
            request,
        )?;
        self.row(store, original)?;
        Ok(encoded)
    }

    pub(in crate::store) fn cover_successor<T: MeshTransport, R: CryptoRngCore>(
        &mut self,
        store: &ServerStore,
        node: &mut ClosedV2JoinedNode<T, R>,
        delivery: &[u8],
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<
        (
            crate::store::critical_namespaces::joined_pin::welcome::RetiredJoinedMembership,
            Result<(), AppError>,
        ),
        AppError,
    > {
        self.require_files(store)?;
        self.require_node(node)?;
        let core = Arc::get_mut(&mut self.prefix.core).ok_or_else(denied)?;
        let outcome = self.welcome.outcome.as_ref().ok_or_else(denied)?;
        let catalog = &self.catalog;
        let inventory = &self.inventory.inventory;
        let retired = self.additions.cover(
            (store, self.replacement.context),
            &outcome.frame,
            (&mut core.core, node),
            delivery,
            (caller, || catalog.require_linked(store, inventory)),
            rng,
        )?;
        Ok((retired, self.require_files(store)))
    }

    pub(in crate::store) fn prepare_tcp(
        &self,
        store: &ServerStore,
    ) -> Result<Zeroizing<[u8; 32]>, AppError> {
        self.row(store, self.replacement)?;
        let RejoinPendingOwner::Cold(pending) = &self.pending else {
            return Err(denied());
        };
        let k = Zeroizing::new(store.keys.db_key()?);
        let attempt = open_frame(&k, ATTEMPT_PURPOSE, &pending.attempt.1)?;
        let (_, invite) = decode_saved_attempt(&attempt)?;
        let original = open_pending(
            &pending.binding,
            &invite,
            &k,
            pending_limits()?,
            &pending.pending.1,
        )?;
        if original.transport.identity_data()? != self.replacement.transport {
            return Err(denied());
        }
        let (seed, _) = original.transport.sealed_record_data();
        self.require_files(store)?;
        Ok(Zeroizing::new(*seed))
    }

    pub(in crate::store) fn attach<T: MeshTransport, R: CryptoRngCore>(
        &mut self,
        store: &ServerStore,
        inputs: &mut Option<JoinedRuntimeInputs<T, R>>,
        slot: &mut Option<ClosedV2JoinedNode<T, R>>,
    ) -> Result<(), AppError> {
        self.require_files(store)?;
        if slot.is_none() {
            let graph = self.welcome.recovered.as_deref_mut().ok_or_else(denied)?;
            *slot = Some(
                graph
                    .take_closed_recovered_node(&self.prefix.core.core, inputs)
                    .map_err(|_| denied())?,
            );
        }
        let node = slot.as_mut().ok_or_else(denied)?;
        self.require_node(node)?;
        // A2 has its own continuation namespace. Never replay the journal
        // sealed against the first admission's Outcome onto this graph.
        let core = Arc::get_mut(&mut self.prefix.core).ok_or_else(denied)?;
        let outcome = self.welcome.outcome.as_ref().ok_or_else(denied)?;
        if self
            .additions
            .recover(
                store,
                self.replacement.context,
                &outcome.frame,
                &mut core.core,
                node,
            )?
            .is_some()
        {
            return Err(crate::AppError::ChatV2MembershipRemoved);
        }
        self.row(store, self.replacement).map(drop)
    }

    fn require_node<T: MeshTransport, R: CryptoRngCore>(
        &self,
        node: &ClosedV2JoinedNode<T, R>,
    ) -> Result<(), AppError> {
        if !node.was_recovered_data()
            || node.original_join_data() != self.replacement.selected_data()
            || node.local_peer_data() != self.replacement.transport_data().0
        {
            return Err(denied());
        }
        Ok(())
    }
}

impl ServerStore {
    pub(in crate::store) fn with_installed_rejoin<T>(
        &self,
        lookup: impl FnOnce(&InstalledRejoin) -> Result<T, AppError>,
    ) -> Result<Option<T>, AppError> {
        self.installed_rejoin
            .try_lock()
            .map_err(|_| denied())?
            .as_deref()
            .map(lookup)
            .transpose()
    }

    pub(in crate::store) fn with_installed_rejoin_mut<T>(
        &self,
        lookup: impl FnOnce(&mut InstalledRejoin) -> Result<T, AppError>,
    ) -> Result<Option<T>, AppError> {
        self.installed_rejoin
            .try_lock()
            .map_err(|_| denied())?
            .as_deref_mut()
            .map(lookup)
            .transpose()
    }

    pub(in crate::store) fn recover_installed_rejoin(
        &self,
        inventory: UpgradeInventory,
        original: (NativeTextJoinedRegistrationData, SelectedRejoinRemoval),
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedRegistrationData, AppError> {
        let require_current = || {
            if caller.is_cancelled() {
                return Err(denied());
            }
            Ok(())
        };
        require_current()?;
        let pool = &self
            .governance_layout_policy
            .as_ref()
            .ok_or_else(denied)?
            .current
            .archive
            .pending
            .pool;
        let inventory = RetainedNativeRejoinInventory::retain(inventory, pool)?;
        let mut pending = None;
        let mut received = None;
        let mut welcome = None;
        let mut prefix = None;
        let mut index = None;
        let (selected, catalog) = self.recover_rejoin_index_with_catalog(
            &inventory.inventory,
            original,
            (
                &mut pending,
                &mut received,
                &mut welcome,
                &mut prefix,
                &mut index,
            ),
            caller,
            rng,
            require_current,
        )?;
        let prefix = prefix.ok_or_else(denied)?;
        let replacement = prefix.receipt.ok_or_else(denied)?.registration;
        let owner = InstalledRejoin {
            original,
            replacement,
            row: selected.row,
            pending: pending.ok_or_else(denied)?,
            received: received.ok_or_else(denied)?,
            welcome: welcome.ok_or_else(denied)?,
            prefix,
            index: index.ok_or_else(denied)?,
            additions: MemberAdds::default(),
            catalog,
            inventory,
        };
        owner.row(self, replacement)?;
        require_current()?;
        let mut slot = self.installed_rejoin.try_lock().map_err(|_| denied())?;
        if slot.is_some() {
            return Err(denied());
        }
        *slot = Some(Box::new(owner));
        Ok(replacement)
    }

    /// Distinguish absence from corruption. Presence is only an instruction
    /// to try exact cold recovery, so refuse broken links as ambiguity.
    pub(in crate::store) fn has_rejoin_index(&self) -> Result<bool, AppError> {
        self.has_rejoin_role(INDEX)
    }

    pub(in crate::store) fn has_rejoin_evidence(&self) -> Result<bool, AppError> {
        for role in [
            REJOIN_STAGE,
            ATTEMPT,
            PENDING,
            RECEIVED,
            SDK_ATTEMPT,
            OUTCOME,
            PREFIX,
            INDEX,
        ] {
            if self.has_rejoin_role(role)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn has_rejoin_role(&self, role: &str) -> Result<bool, AppError> {
        match fs::symlink_metadata(fixed(self, false, role)?) {
            Ok(metadata) if real_file(&metadata) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            _ => Err(denied()),
        }
    }
}
