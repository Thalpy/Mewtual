//! Exact covered native Pending and first index insertion. Covering these
//! files grants historical request custody. Welcome has its own entry fence.
use super::*;
use crate::store::NativeTextJoinedRegistrationData;
use catcoms_replication::chat::join_bindings::{GenesisAnchorBindingData, SignedInviteBindingData};
use catcoms_replication::chat::owner_header::OwnerHeaderId;
use catcoms_sync::{
    DirectJoinLimits, NativeV2JoinKeyEntry, PreparedV2JoinRequest,
    MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES,
};
use critical_namespaces::joined_pin::pending::{
    JoinedTransportReservation, PreparedPinnedPending, RecoveredPinnedPending, MAX_FRAME,
};

const PENDING_NAME: &str = "chat-critical-namespaces.joined-pending.bin";
const INDEX_STAGE: &str = "chat-critical-namespaces.joined-pin.stage";
pub(super) const LINKED_A1_ROLES: [(&str, usize); 4] = [
    (INDEX_NAME, MAX_INDEX_FRAME),
    (PENDING_NAME, MAX_FRAME),
    (
        welcome::ENTRY,
        critical_namespaces::joined_pin::welcome::ENTRY_FRAME,
    ),
    (
        welcome::OUTCOME,
        critical_namespaces::joined_pin::welcome::OUTCOME_FRAME,
    ),
];

pub(super) fn require_no_linked_a1_pin_stage(store: &ServerStore) -> Result<(), AppError> {
    absent(&fixed(store, false, INDEX_STAGE)?)
}
const SOURCE_FEE: usize = 12 * MAX_FRAME + 4 * 1024 * 1024;
const SOURCE_ID_DOMAIN: &str = "catcoms/private-chat-v2-native-pending-source-id/v1";
mod registration;
mod review_parent;
pub(super) use review_parent::SettledReviewA1;
pub(super) mod welcome;
pub(in crate::store) use registration::JoinedRegistrationDependency;
pub(in crate::store) use welcome::RecoveredMemberPrefix;
pub(super) use welcome::{reserve_sdk_graph, JoinedCore};

fn joined_welcome_limits() -> Result<DirectJoinLimits, AppError> {
    DirectJoinLimits::new(
        512 * 1024,
        2 * 1024 * 1024,
        MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES,
    )
    .map_err(|_| denied())
}

fn original_pending_id(
    key: &[u8; 32],
    layout: CurrentLayoutData,
    selected_index: &[u8],
    request: &[u8],
    transport: Option<(catcoms_rt::PeerId, u16, [u8; 32])>,
) -> [u8; 32] {
    let key = Zeroizing::new(blake3::derive_key(SOURCE_ID_DOMAIN, key));
    let mut source_id = blake3::Hasher::new_keyed(&key);
    source_id.update(&layout.vault);
    source_id.update(&layout.root);
    source_id.update(blake3::hash(selected_index).as_bytes());
    source_id.update(blake3::hash(request).as_bytes());
    if let Some((_, port, identity)) = transport {
        source_id.update(b"/native-tcp/v2\0");
        source_id.update(&identity);
        source_id.update(&port.to_be_bytes());
    }
    *source_id.finalize().as_bytes()
}

pub(super) struct SelectedPending {
    original: OpenedArchiveObject,
    _pending: RecoveredPinnedPending,
    welcome: Option<welcome::RecoveredWelcome>,
    _fee: CatalogReadReservation,
}

impl SelectedPending {
    pub(super) fn registration_data(
        &self,
    ) -> Result<Option<NativeTextJoinedRegistrationData>, AppError> {
        let selected = self
            .welcome
            .as_ref()
            .and_then(welcome::RecoveredWelcome::selected_data);
        let (Some(transport), Some(selected)) = (self._pending.transport_data()?, selected) else {
            return Ok(None);
        };
        let (request, context) = self._pending.pending_data();
        NativeTextJoinedRegistrationData::from_selection(
            request.request_bytes_data(),
            context,
            transport,
            selected,
        )
        .map(Some)
    }

    pub(super) fn finish_core(&mut self) -> Result<(), AppError> {
        if let Some(welcome) = self.welcome.as_mut() {
            welcome.finish_core()?;
        }
        Ok(())
    }
}

pub(super) struct WarmSelection<'a> {
    original_pending: &'a CreatedStage,
    previous_index: &'a SelectedPinIndex,
    stage: &'a mut Option<CreatedStage>,
}

pub(super) enum Selection<'a> {
    Recover,
    SelectedOnly,
    Warm(WarmSelection<'a>),
}

pub(super) fn require_pending_names(
    store: &ServerStore,
    pending: Option<&SelectedPending>,
) -> Result<(), AppError> {
    absent(&fixed(store, false, INDEX_STAGE)?)?;
    let path = fixed(store, false, PENDING_NAME)?;
    if let Some(pending) = pending {
        let (file, bytes) = &pending.original;
        exact_held(&path, file, session_id(file).map_err(io)?, bytes)?;
        if let Some(welcome) = &pending.welcome {
            welcome.require(store)?;
        }
        Ok(())
    } else {
        absent(&path)?;
        welcome::require_absent(store)
    }
}

pub(super) fn select(
    store: &ServerStore,
    key: &[u8; 32],
    layout: CurrentLayoutData,
    directory: &GovernanceDirectoryCapture,
    catalog: (&File, &[u8]),
    index_fee: CatalogReadReservation,
    mode: Selection<'_>,
) -> Result<SelectedPinIndex, AppError> {
    let selected_only = matches!(&mode, Selection::SelectedOnly);
    let mut warm = match mode {
        Selection::Warm(selection) => Some(selection),
        _ => None,
    };
    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
    let fee = policy
        .current
        .archive
        .pending
        .pool
        .try_reserve(SOURCE_FEE)?;
    let index_path = fixed(store, false, INDEX_NAME)?;
    let stage_path = fixed(store, false, INDEX_STAGE)?;
    let pending_path = fixed(store, false, PENDING_NAME)?;
    let current_path = fixed(store, false, critical_namespaces::Slot::Current.name())?;
    let current_id = session_id(catalog.0).map_err(io)?;
    let mut index = SelectedPinIndex::open(store, key, layout, None, index_fee)?;
    let Some(original) = read(&pending_path, MAX_FRAME)? else {
        // This profile inserts its first pin only through the exact covered
        // Pending. A selected pin already names its original acceptance.
        if selected_only || warm.is_some() || !index.index.is_empty() {
            return Err(denied());
        }
        require_pending_names(store, None)?;
        return Ok(index);
    };
    let pending_id = session_id(&original.0).map_err(io)?;
    if warm
        .as_ref()
        .is_some_and(|owned| owned.original_pending.identity != Some(pending_id))
    {
        return Err(denied());
    }
    let pending = RecoveredPinnedPending::open(key, layout, &original.1, joined_welcome_limits()?)?;
    let (before, after) = pending.index_frames();
    let (request, context) = pending.pending_data();
    if context.original_pending
        != original_pending_id(
            key,
            layout,
            before,
            request.request_bytes_data(),
            pending.transport_data()?,
        )
    {
        return Err(denied());
    }
    let selected = index.selected.1.as_slice();
    if selected_only && selected != after {
        return Err(denied());
    }
    let welcome = if selected == after && warm.is_none() {
        absent(&stage_path)?;
        store.require_governance_directory_matches_root_if_mounted(directory)?;
        exact_held(&pending_path, &original.0, pending_id, &original.1)?;
        exact_held(&current_path, catalog.0, current_id, catalog.1)?;
        index.require_file(store)?;
        welcome::recover(store, key, &original.1, &pending)?
    } else {
        welcome::require_absent(store)?;
        None
    };
    if selected_only
        && !welcome
            .as_ref()
            .is_some_and(welcome::RecoveredWelcome::has_selected_outcome)
    {
        return Err(denied());
    }
    if selected == before {
        let mut cold_stage;
        let stage = if let Some(owned) = warm.as_mut() {
            owned.previous_index.require_file(store)?;
            &mut *owned.stage
        } else {
            cold_stage = match read(&stage_path, after.len())? {
                Some((file, bytes)) if after.starts_with(&bytes) => Some(CreatedStage {
                    identity: Some(session_id(&file).map_err(io)?),
                    file,
                }),
                Some(_) => return Err(denied()),
                None => None,
            };
            &mut cold_stage
        };
        let before_selection = || {
            store.require_governance_directory_matches_root_if_mounted(directory)?;
            exact_held(&pending_path, &original.0, pending_id, &original.1)?;
            exact_held(&current_path, catalog.0, current_id, catalog.1)?;
            index.require_file(store)
        };
        before_selection()?;
        if stage.is_none() {
            ensure_native_claim(&stage_path, stage)?;
        }
        ensure(
            &stage_path,
            after,
            stage,
            ArchiveOutputMode::SeedRepair,
            #[cfg(test)]
            0,
            #[cfg(test)]
            0,
        )?;
        sync_directory(&store.dir).map_err(io)?;
        before_selection()?;
        let stage = stage.as_ref().ok_or_else(denied)?;
        exact_retained(&stage_path, stage, after)?;
        held(&current_path, catalog.0, current_id)?;
        held(
            &index_path,
            &index.selected.0,
            session_id(&index.selected.0).map_err(io)?,
        )?;
        fs::rename(&stage_path, &index_path).map_err(io)?;
        index = SelectedPinIndex::open(store, key, layout, Some(stage), index._fee)?;
    } else if selected != after {
        return Err(denied());
    } else if let Some(owned) = warm {
        exact_retained(&index_path, owned.stage.as_ref().ok_or_else(denied)?, after)?;
    }
    absent(&stage_path)?;
    if index.selected.1.as_slice() != after {
        return Err(denied());
    }
    let durable = |error: std::io::Error| AppError::CommittedButNotDurable(error.to_string());
    index.selected.0.sync_all().map_err(durable)?;
    sync_directory(&store.dir).map_err(durable)?;
    index.pending = Some(SelectedPending {
        original,
        _pending: pending,
        welcome,
        _fee: fee,
    });
    index.require(store)?;
    Ok(index)
}

/// The indexed Stage loan cannot finance a second, nested repair. Load only
/// an independently settled original pin and fully covered Welcome. The
/// ordinary common JOIN operation below may change scheduling rows, never
/// these private A1 originals or the immutable archive descriptors.
pub(super) fn select_settled_indexed_stage(
    store: &ServerStore,
    key: &[u8; 32],
    layout: CurrentLayoutData,
    directory: &GovernanceDirectoryCapture,
    pair: &indexed_join::IndexedJoinStage,
    index_fee: CatalogReadReservation,
) -> Result<SelectedPinIndex, AppError> {
    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
    let fee = policy
        .current
        .archive
        .pending
        .pool
        .try_reserve(SOURCE_FEE)?;
    pair.require_unselected(store)?;
    absent(&fixed(store, false, INDEX_STAGE)?)?;
    let mut index = SelectedPinIndex::open(store, key, layout, None, index_fee)?;
    let Some(original) = read(&fixed(store, false, PENDING_NAME)?, MAX_FRAME)? else {
        if !index.index.is_empty() {
            return Err(denied());
        }
        require_pending_names(store, None)?;
        pair.require_unselected(store)?;
        return Ok(index);
    };
    let pending = RecoveredPinnedPending::open(key, layout, &original.1, joined_welcome_limits()?)?;
    let (before, after) = pending.index_frames();
    let (request, context) = pending.pending_data();
    if index.selected.1.as_slice() != after
        || context.original_pending
            != original_pending_id(
                key,
                layout,
                before,
                request.request_bytes_data(),
                pending.transport_data()?,
            )
    {
        return Err(denied());
    }
    store.require_governance_directory_matches_root_if_mounted(directory)?;
    pair.require_unselected(store)?;
    let welcome = welcome::recover(store, key, &original.1, &pending)?.ok_or_else(denied)?;
    // Entry-only/ambiguous SDK work is retained by its own cold owner. It is
    // not made settled by an unrelated, otherwise valid catalog successor.
    welcome.registration_files()?;
    index.pending = Some(SelectedPending {
        original,
        _pending: pending,
        welcome: Some(welcome),
        _fee: fee,
    });
    index.require(store)?;
    pair.require_unselected(store)?;
    Ok(index)
}

pub(in crate::store) struct JoinedPendingIo {
    prepared: PreparedPinnedPending,
    exact: Zeroizing<Vec<u8>>,
    pending: Option<CreatedStage>,
    staged: bool,
    stage: Option<CreatedStage>,
    directory: GovernanceDirectoryCapture,
    catalog: OpenedArchiveObject,
    welcome: Option<welcome::WarmWelcome>,
    review_reopen_required: bool,
    _fee: CatalogReadReservation,
    _catalog_fee: CatalogReadReservation,
}

pub(in crate::store) struct AcceptedFirstJoin<'a> {
    pub(in crate::store) invite: &'a crate::store::NativeTextInvitePacketData<'a>,
    pub(in crate::store) anchor: &'a GenesisAnchorBindingData,
    pub(in crate::store) token: [u8; 32],
    pub(in crate::store) now_ms: u64,
    pub(in crate::store) transport: AcceptedJoinTransport<'a>,
}

pub(in crate::store) enum AcceptedJoinTransport<'a> {
    External,
    Native(NativeV2JoinKeyEntry<'a>),
}

#[cfg(test)]
std::thread_local! {
    pub(in crate::store) static AFTER_PIN_INDEX_SELECT: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

impl ServerStore {
    pub(super) fn linked_a1_cut(
        &self,
        registration: NativeTextJoinedRegistrationData,
        removed: catcoms_sync::SelectedRejoinRemoval,
    ) -> Result<
        crate::store::critical_namespaces::review_receive_namespace::bootstrap::linked::ChainCut,
        AppError,
    > {
        let slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        let original = selected.pending.as_ref().ok_or_else(denied)?;
        if original.registration_data()? != Some(registration) {
            return Err(denied());
        }
        let cut = original
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .linked_terminal_cut(
                self,
                registration.context,
                registration.selected_data().2,
                removed,
            )?;
        selected.require(self)?;
        Ok(cut)
    }

    pub(in crate::store) fn encode_recovered_member_successor(
        &self,
        expected: NativeTextJoinedRegistrationData,
        request: &catcoms_sync::V2MemberAddRequestData,
    ) -> Result<Vec<u8>, AppError> {
        if let Some(frame) =
            self.with_installed_rejoin(|owner| owner.encode_successor(self, expected, request))?
        {
            return Ok(frame);
        }
        if self.recovered_join_registration_data()? != Some(expected) {
            return Err(denied());
        }
        let slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let original = slot.as_ref().ok_or_else(denied)?;
        original.require(self)?;
        let welcome = original
            .pending
            .as_ref()
            .and_then(|pending| pending.welcome.as_ref())
            .ok_or_else(denied)?;
        let frame = welcome.encode_member_successor(self, expected.context, request)?;
        original.require(self)?;
        Ok(frame)
    }

    pub(in crate::store) fn cover_recovered_member_add<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &self,
        node: &mut catcoms_sync::ClosedV2JoinedNode<T, R>,
        delivery: &[u8],
        caller: &catcoms_rt::RequestCancellation,
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<critical_namespaces::joined_pin::welcome::RetiredJoinedMembership, AppError> {
        let (retired, verified) = self.observe_recovered_member_add(node, delivery, caller, rng)?;
        verified?;
        Ok(retired)
    }

    /// Return the actual retired graph even if the final physical reproof
    /// refuses. Native must still revoke the terminal source and drop that
    /// graph outside its guards. Only successful reproof may report success.
    pub(in crate::store) fn observe_recovered_member_add<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &self,
        node: &mut catcoms_sync::ClosedV2JoinedNode<T, R>,
        delivery: &[u8],
        caller: &catcoms_rt::RequestCancellation,
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<
        (
            critical_namespaces::joined_pin::welcome::RetiredJoinedMembership,
            Result<(), AppError>,
        ),
        AppError,
    > {
        if let Some(retired) = self.with_installed_rejoin_mut(|owner| {
            owner.cover_successor(self, node, delivery, caller, rng)
        })? {
            return Ok(retired);
        }
        let (_, context) = self.selected_pending_join_data()?.ok_or_else(denied)?;
        let (retired, verified) = {
            let mut slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
            let selected = slot.as_mut().ok_or_else(denied)?;
            selected.require(self)?;
            let welcome = selected
                .pending
                .as_mut()
                .and_then(|pending| pending.welcome.as_mut())
                .ok_or_else(denied)?;
            let retired = welcome.cover_member_add(self, context, node, delivery, caller, rng)?;
            (retired, selected.require(self))
        };
        Ok((retired, verified))
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store) fn check_recovered_member_add_frame_for_test<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &self,
        node: &catcoms_sync::ClosedV2JoinedNode<T, R>,
        wire: &[u8],
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        let original = self.recovered_join_outcome_data()?.ok_or_else(denied)?;
        let (_, context) = self.selected_pending_join_data()?.ok_or_else(denied)?;
        let frame = catcoms_sync::V2MemberAddFrameData::decode(wire)?;
        let key = Zeroizing::new(self.keys.db_key()?);
        let allowance = super::super::v2_text::prepare_sdk_admission(self)?;
        let pending = {
            let mut slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
            let welcome = slot
                .as_mut()
                .and_then(|index| index.pending.as_mut())
                .and_then(|pending| pending.welcome.as_mut())
                .ok_or_else(denied)?;
            let prefix = welcome.member_prefix_mut_for_test()?;
            let pending = node.prepare_member_add_frame(prefix, &frame, allowance)?;
            let epoch = pending.selected_epoch_data();
            let (_, (_, predecessor)) = welcome.registration_files()?;
            use critical_namespaces::joined_pin::welcome as record;
            let pending = record::JoinedMembershipCandidate::Continuing(Some(pending));
            let raw = record::seal_member_add(&key, context, predecessor, wire, &pending, rng)?;
            let opened = record::open_member_add(&key, context, predecessor, &raw)?;
            if opened.delivery != wire
                || opened.require_original_candidate(&context.vault, &pending)? != epoch
            {
                return Err(denied());
            }
            assert!(record::open_member_add(&key, context, &predecessor[1..], &raw).is_err());
            let relabelled =
                opened.relabel_as_eviction_for_test(&key, context, predecessor, rng)?;
            assert!(record::open_member_add(&key, context, predecessor, &relabelled).is_err());
            let mut foreign = context;
            foreign.pin[0] ^= 1;
            assert!(record::open_member_add(&key, foreign, predecessor, &raw).is_err());
            assert!(
                record::open_member_add(&key, context, predecessor, &raw[..raw.len() - 1]).is_err()
            );
            (pending.header_data().id(), epoch.0)
        };
        let (head, _, epoch) = node.selected_join_data()?;
        if (head, epoch) != original || self.recovered_join_outcome_data()? != Some(original) {
            return Err(denied());
        }
        Ok(pending)
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store) fn recovered_member_add_request_for_test<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &self,
        node: &catcoms_sync::ClosedV2JoinedNode<T, R>,
    ) -> Result<catcoms_sync::V2MemberAddRequestData, AppError> {
        let original = self.recovered_join_outcome_data()?.ok_or_else(denied)?;
        let prefix = {
            let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
            slot.as_ref()
                .and_then(|index| index.pending.as_ref())
                .and_then(|pending| pending.welcome.as_ref())
                .ok_or_else(denied)?
                .capture_member_prefix()?
        };
        let request = node.member_add_request_data(prefix.member_parts().0)?;
        if request.parent_data() != original
            || self.recovered_join_outcome_data()? != Some(original)
        {
            return Err(denied());
        }
        Ok(request)
    }

    pub(in crate::store) fn capture_recovered_member_prefix(
        &self,
        expected: NativeTextJoinedRegistrationData,
    ) -> Result<RecoveredMemberPrefix, AppError> {
        if let Some(prefix) =
            self.with_installed_rejoin(|owner| owner.capture_prefix(self, expected))?
        {
            return Ok(prefix);
        }
        if self.recovered_join_registration_data()? != Some(expected) {
            return Err(denied());
        }
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        let welcome = selected
            .pending
            .as_ref()
            .and_then(|pending| pending.welcome.as_ref())
            .ok_or_else(denied)?;
        welcome.require_member_adds()?;
        let data = welcome.capture_member_prefix()?;
        selected.require(self)?;
        Ok(data)
    }
    pub(in crate::store) fn cover_accepted_first_join(
        &self,
        pending: &mut Option<JoinedPendingIo>,
        accepted: AcceptedFirstJoin<'_>,
        require_caller: impl Fn() -> Result<(), AppError>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<([u8; 32], catcoms_sync::V2PendingJoinContextData), AppError> {
        let binding = accepted.invite.binding();
        let native = matches!(&accepted.transport, AcceptedJoinTransport::Native(_));
        if accepted.token == [0; 32] || accepted.anchor != &binding.spec_data().anchor {
            return Err(denied());
        }
        let mount = self.chat_mount.observer();
        let require_live = || {
            if mount.is_cancelled() {
                return Err(denied());
            }
            require_caller()
        };
        require_live()?;
        if let Some(original) = pending.as_ref() {
            original.require_original_join_intent(binding, accepted.token)?;
            if original.transport_data()?.is_some() != native {
                return Err(denied());
            }
        } else if self.selected_pending_join_data()?.is_some() {
            let AcceptedJoinTransport::Native(key) = accepted.transport else {
                return Err(denied());
            };
            *pending =
                Some(self.restore_native_pending_before_welcome(binding, accepted.token, key)?);
            require_live()?;
        } else {
            if binding.expired_at_data(accepted.now_ms)
                || self
                    .selected_joined_pin_context_data(accepted.anchor)?
                    .is_some()
            {
                return Err(denied());
            }
            // Temporary device, KeyPackage and provider snapshot overlap. A
            // sealed Pending retains its separate persistent payment.
            const PREPARATION_BYTES: usize = 16 * 1024 * 1024;
            let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
            let pool = &policy.current.archive.pending.pool;
            let _fee = pool.try_reserve(PREPARATION_BYTES)?;
            require_live()?;
            let limits = joined_welcome_limits()?;
            let source = match accepted.transport {
                AcceptedJoinTransport::External => PreparedV2JoinRequest::prepare(
                    catcoms_mls::MlsDevice::generate()?,
                    accepted.anchor,
                    binding,
                    accepted.token,
                    accepted.now_ms,
                    limits,
                )?,
                AcceptedJoinTransport::Native(key) => PreparedV2JoinRequest::prepare_native(
                    accepted.anchor,
                    binding,
                    accepted.token,
                    accepted.now_ms,
                    limits,
                    key,
                )?,
            };
            require_live()?;
            let transport = native
                .then(|| JoinedTransportReservation::generate(rng))
                .transpose()?;
            require_live()?;
            *pending = Some(self.prepare_joined_pending(source, binding, transport, rng)?);
        }
        let original = pending.as_mut().ok_or_else(denied)?;
        if original.request_data(self).is_err() {
            require_live()?;
            original.stage(self)?;
            require_live()?;
            original.install(self)?;
        }
        let selected = self.selected_pending_join_data()?.ok_or_else(denied)?;
        if blake3::hash(original.request_data(self)?).as_bytes() != &selected.0 {
            return Err(denied());
        }
        require_live()?;
        Ok(selected)
    }

    fn restore_native_pending_before_welcome(
        &self,
        invite: &SignedInviteBindingData,
        token: [u8; 32],
        native: NativeV2JoinKeyEntry<'_>,
    ) -> Result<JoinedPendingIo, AppError> {
        self.validate_mounted_governance_layout()?;
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let pool = &policy.current.archive.pending.pool;
        let fee = pool.try_reserve(SOURCE_FEE)?;
        let catalog_fee = pool.try_reserve(governance::codec::DECLARATION_FEE)?;
        let key = Zeroizing::new(self.keys.db_key()?);
        let guard = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = guard.as_ref().ok_or_else(denied)?;
        let exact_request = self
            .require_recovered_request(selected)?
            .request_bytes_data();
        let original_catalog = selected.cold_catalog.as_ref().ok_or_else(denied)?;
        let packet =
            catcoms_sync::V2JoinRequestPacketData::decode(exact_request).map_err(|_| denied())?;
        let original = packet.founder_add_data();
        if original.invite.encode() != invite.encode()
            || original.request.spec_data().request_token != token
        {
            return Err(denied());
        }
        let pending = selected.pending.as_ref().ok_or_else(denied)?;
        if pending._pending.transport_data()?.is_none() {
            return Err(denied());
        }
        let (file, raw) = &pending.original;
        let prepared = RecoveredPinnedPending::restore_native_pre_welcome(
            &key,
            selected.index.layout_data(),
            raw,
            joined_welcome_limits()?,
            native,
        )?;
        let output = JoinedPendingIo {
            prepared,
            exact: Zeroizing::new(raw.to_vec()),
            pending: Some(CreatedStage {
                file: file.try_clone().map_err(io)?,
                identity: Some(session_id(file).map_err(io)?),
            }),
            staged: true,
            stage: None,
            directory: GovernanceDirectoryCapture {
                file: original_catalog.directory.file.try_clone().map_err(io)?,
                identity: original_catalog.directory.identity,
            },
            catalog: (
                original_catalog.current.0.try_clone().map_err(io)?,
                Zeroizing::new(original_catalog.current.1.to_vec()),
            ),
            welcome: None,
            review_reopen_required: false,
            _fee: fee,
            _catalog_fee: catalog_fee,
        };
        output.require_catalog(self)?;
        self.require_recovered_request(selected)?;
        drop(guard);
        output.request_data(self)?;
        Ok(output)
    }

    pub(in crate::store) fn prepare_joined_pending(
        &self,
        source: PreparedV2JoinRequest,
        invite: &SignedInviteBindingData,
        transport: Option<JoinedTransportReservation>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<JoinedPendingIo, AppError> {
        require_pending_names(self, None)?;
        self.validate_mounted_governance_layout()?;
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(SOURCE_FEE)?;
        let catalog_fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(governance::codec::DECLARATION_FEE)?;
        let inventory = self.read_governance_inventory(&catalog_fee)?;
        if inventory.stage.is_some() || inventory.seed.is_some() {
            return Err(denied());
        }
        let catalog = inventory.current.ok_or_else(denied)?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require_file(self)?;
        let layout = selected.index.layout_data();
        let key = Zeroizing::new(self.keys.db_key()?);
        let catalog_plain = Zeroizing::new(unseal(&key, &unframe(&catalog.1)?)?);
        if self.parse_joined_pin_catalog(&catalog_plain)? != layout {
            return Err(denied());
        }
        drop(catalog_plain);
        let source_id = original_pending_id(
            &key,
            layout,
            &selected.selected.1,
            source.request_bytes_data(),
            transport
                .as_ref()
                .map(JoinedTransportReservation::identity_data)
                .transpose()?,
        );
        let mut prepared = PreparedPinnedPending::prepare(
            source,
            &selected.selected.1,
            invite,
            &key,
            layout,
            (source_id, transport),
            rng,
        )?;
        let exact = Zeroizing::new(prepared.seal(&key, rng)?.to_vec());
        let recovered =
            RecoveredPinnedPending::open(&key, layout, &exact, joined_welcome_limits()?)?;
        if recovered.index_frames().0 != selected.selected.1.as_slice() {
            return Err(denied());
        }
        selected.require_file(self)?;
        require_pending_names(self, None)?;
        let output = JoinedPendingIo {
            prepared,
            exact,
            pending: None,
            staged: false,
            stage: None,
            directory: inventory.directory,
            catalog,
            welcome: None,
            review_reopen_required: false,
            _fee: fee,
            _catalog_fee: catalog_fee,
        };
        output.require_catalog(self)?;
        Ok(output)
    }

    pub(in crate::store) fn recovered_join_transport_data(
        &self,
    ) -> Result<Option<(catcoms_rt::PeerId, u16)>, AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        let transport = selected
            .pending
            .as_ref()
            .map(|pending| pending._pending.transport_data())
            .transpose()?
            .flatten();
        selected.require(self)?;
        Ok(transport.map(|(peer, port, _)| (peer, port)))
    }

    /// Authenticate the registration facts beside this original recovered
    /// Pending and Welcome. External v1 requests carry no native receipt.
    pub(in crate::store) fn recovered_join_registration_data(
        &self,
    ) -> Result<Option<NativeTextJoinedRegistrationData>, AppError> {
        self.validate_mounted_governance_layout()?;
        let guard = self.joined_pin_index.lock().map_err(|_| denied())?;
        let original = guard.as_ref().ok_or_else(denied)?;
        original.require(self)?;
        let Some(pending) = original.pending.as_ref() else {
            return Ok(None);
        };
        let receipt = pending.registration_data()?;
        original.require(self)?;
        Ok(receipt)
    }

    /// Borrow the request of this exact recovered registration after
    /// Welcome. The pre-Welcome retry API intentionally refuses this state.
    pub(in crate::store) fn with_recovered_registration_request<T>(
        &self,
        receipt: NativeTextJoinedRegistrationData,
        inspect: impl FnOnce(&[u8]) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.validate_mounted_governance_layout()?;
        let guard = self.joined_pin_index.lock().map_err(|_| denied())?;
        let original = guard.as_ref().ok_or_else(denied)?;
        original.require(self)?;
        let pending = original.pending.as_ref().ok_or_else(denied)?;
        if pending.registration_data()? != Some(receipt) {
            return Err(denied());
        }
        let (request, _) = pending._pending.pending_data();
        let result = inspect(request.request_bytes_data())?;
        original.require(self)?;
        Ok(result)
    }

    pub(in crate::store) fn recovered_join_transport_seed(
        &self,
        data: &NativeTextJoinedRegistrationData,
    ) -> Result<Zeroizing<[u8; 32]>, AppError> {
        if self.recovered_join_registration_data()?.as_ref() != Some(data) {
            return Err(denied());
        }
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let original = slot.as_ref().ok_or_else(denied)?;
        original.require(self)?;
        let seed = original
            .pending
            .as_ref()
            .ok_or_else(denied)?
            ._pending
            .native_transport_seed()?;
        original.require(self)?;
        Ok(seed)
    }

    pub(in crate::store) fn selected_pending_join_data(
        &self,
    ) -> Result<Option<([u8; 32], catcoms_sync::V2PendingJoinContextData)>, AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let index = slot.as_ref().ok_or_else(denied)?;
        let data = index.pending.as_ref().map(|pending| {
            let (source, context) = pending._pending.pending_data();
            (
                *blake3::hash(source.request_bytes_data()).as_bytes(),
                context,
            )
        });
        index.require(self)?;
        Ok(data)
    }

    pub(in crate::store) fn recovered_join_outcome_data(
        &self,
    ) -> Result<Option<(catcoms_replication::chat::owner_header::OwnerHeaderId, u64)>, AppError>
    {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let index = slot.as_ref().ok_or_else(denied)?;
        let result = index
            .pending
            .as_ref()
            .and_then(|pending| pending.welcome.as_ref())
            .and_then(welcome::RecoveredWelcome::outcome_data);
        index.require(self)?;
        Ok(result)
    }

    pub(in crate::store) fn copy_recovered_governing_proof(
        &self,
        headers: (OwnerHeaderId, OwnerHeaderId),
        output: &mut Vec<u8>,
    ) -> Result<(), AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        selected
            .pending
            .as_ref()
            .and_then(|pending| pending.welcome.as_ref())
            .ok_or_else(denied)?
            .copy_selected_governing_proof(headers, output)?;
        selected.require(self)
    }

    fn require_recovered_request<'a>(
        &self,
        selected: &'a SelectedPinIndex,
    ) -> Result<&'a catcoms_sync::RecoveredV2PendingJoinSource, AppError> {
        selected.require(self)?;
        welcome::require_absent(self)?;
        let pending = selected
            .pending
            .as_ref()
            .filter(|pending| pending.welcome.is_none())
            .ok_or_else(denied)?;
        Ok(pending._pending.pending_data().0)
    }

    pub(super) fn require_native_pre_welcome(
        &self,
        selected: &SelectedPinIndex,
    ) -> Result<(), AppError> {
        self.require_recovered_request(selected)?;
        let pending = selected.pending.as_ref().ok_or_else(denied)?;
        if pending._pending.transport_data()?.is_none() {
            return Err(denied());
        }
        Ok(())
    }

    pub(in crate::store) fn copy_recovered_join_request(
        &self,
        output: &mut Vec<u8>,
    ) -> Result<(), AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        let bytes = self
            .require_recovered_request(selected)?
            .request_bytes_data();
        if !output.is_empty() || bytes.len() > output.capacity() {
            return Err(denied());
        }
        output.extend_from_slice(bytes);
        self.require_recovered_request(selected).map(|_| ())
    }

    pub(in crate::store) fn require_recovered_join_intent(
        &self,
        invite: &SignedInviteBindingData,
        token: [u8; 32],
    ) -> Result<(), AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        self.require_native_pre_welcome(selected)?;
        let source = self.require_recovered_request(selected)?;
        require_join_intent(source.request_bytes_data(), invite, token)?;
        self.require_recovered_request(selected).map(|_| ())
    }

    pub(in crate::store) fn validate_recovered_join_delivery(
        &self,
        exact_request: &[u8],
        delivery: &[u8],
    ) -> Result<(), AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        let source = self.require_recovered_request(selected)?;
        if source.request_bytes_data() != exact_request {
            return Err(denied());
        }
        source
            .validate_pinned_join_delivery_data(delivery)
            .map_err(|_| denied())?;
        self.require_recovered_request(selected).map(|_| ())
    }

    /// Lend only the old sealed donor inside the authenticated retired
    /// owner. It cannot restore a live A1 graph.
    pub(super) fn with_rejoin_donor<T>(
        &self,
        registration: NativeTextJoinedRegistrationData,
        perform: impl FnOnce(CurrentLayoutData, &[u8]) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        let original = selected.pending.as_ref().ok_or_else(denied)?;
        let (_, context) = original._pending.pending_data();
        if context != registration.context {
            return Err(denied());
        }
        let layout = CurrentLayoutData {
            vault: context.vault,
            root: context.root,
        };
        perform(layout, &original.original.1)
    }

    /// Check a fresh candidate without creating a catalog stage, entering
    /// a device key, taking signer custody or using entropy. After Pending
    /// exists the exact saved-request recovery path handles invite expiry.
    pub(in crate::store) fn require_fresh_rejoin_invite(
        &self,
        registration: NativeTextJoinedRegistrationData,
        removal: catcoms_sync::SelectedRejoinRemoval,
        invite: &SignedInviteBindingData,
        now_ms: u64,
    ) -> Result<(), AppError> {
        super::rejoin::require_no_rejoin_journals(self)?;
        self.require_recovered_joined_removal(registration, removal)?;
        let policy = self.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let _fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(SOURCE_FEE)?;
        let key = Zeroizing::new(self.keys.db_key()?);
        self.with_rejoin_donor(registration, |layout, raw| {
            RecoveredPinnedPending::require_rejoin_invite(
                &key,
                layout,
                raw,
                registration.context,
                invite,
            )
        })?;
        self.require_recovered_joined_removal(registration, removal)?;
        if invite.expired_at_data(now_ms) {
            return Err(AppError::ChatV2RejoinNeedsFreshInvite);
        }
        Ok(())
    }

    pub(in crate::store) fn require_recovered_joined_removal(
        &self,
        registration: NativeTextJoinedRegistrationData,
        removal: catcoms_sync::SelectedRejoinRemoval,
    ) -> Result<(), AppError> {
        self.require_removal_with_rejoin_catalog(registration, removal, None)
    }

    pub(super) fn require_recovered_removal_after_rejoin(
        &self,
        registration: NativeTextJoinedRegistrationData,
        removal: catcoms_sync::SelectedRejoinRemoval,
        selected: &super::rejoin::SelectedRejoinCatalog<'_>,
    ) -> Result<(), AppError> {
        self.require_removal_with_rejoin_catalog(registration, removal, Some(selected))
    }

    fn require_removal_with_rejoin_catalog(
        &self,
        registration: NativeTextJoinedRegistrationData,
        removal: catcoms_sync::SelectedRejoinRemoval,
        rejoin_catalog: Option<&super::rejoin::SelectedRejoinCatalog<'_>>,
    ) -> Result<(), AppError> {
        self.validate_mounted_governance_layout()?;
        let slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require_with_rejoin_catalog(self, rejoin_catalog)?;
        let original = selected.pending.as_ref().ok_or_else(denied)?;
        if original._pending.pending_data().1 != registration.context
            || registration.selected.own_admission != removal.1
        {
            return Err(denied());
        }
        original
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .require_recovered_removal(self, registration.context, removal)?;
        selected.require_with_rejoin_catalog(self, rejoin_catalog)
    }

    /// Read a routing hint from this mounted original. It cannot select a
    /// retired membership or take the affine Welcome graph.
    pub(in crate::store) fn has_recovered_terminal_candidate(
        &self,
        registration: NativeTextJoinedRegistrationData,
    ) -> Result<bool, AppError> {
        let (_, own, epoch) = registration.selected_data();
        let slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        selected.require(self)?;
        let pending = selected.pending.as_ref().ok_or_else(denied)?;
        if pending._pending.pending_data().1 != registration.context {
            return Err(denied());
        }
        pending
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .has_terminal_candidate(self, registration.context, (own, epoch))
    }

    /// Exclusive access keeps the original held index and Welcome outside
    /// mutex guards during runtime assembly.
    pub(in crate::store) fn attach_recovered_joined_node<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &mut self,
        inputs: &mut Option<JoinedRuntimeInputs<T, R>>,
        output: &mut Option<catcoms_sync::ClosedV2JoinedNode<T, R>>,
    ) -> Result<Option<catcoms_sync::SelectedRejoinRemoval>, AppError> {
        let original = self.recovered_join_outcome_data()?.ok_or_else(denied)?;
        if output.is_none() {
            let welcome = self
                .joined_pin_index
                .get_mut()
                .map_err(|_| denied())?
                .as_mut()
                .and_then(|index| index.pending.as_mut())
                .and_then(|pending| pending.welcome.as_mut())
                .ok_or_else(denied)?;
            *output = Some(welcome.attach_node(inputs)?);
        }
        if self.recovered_join_outcome_data()? != Some(original) {
            return Err(denied());
        }
        let (_, context) = self.selected_pending_join_data()?.ok_or_else(denied)?;
        let node = output.as_mut().ok_or_else(denied)?;
        let mut slot = self.joined_pin_index.try_lock().map_err(|_| denied())?;
        let selected = slot.as_mut().ok_or_else(denied)?;
        selected.require(self)?;
        let removed = selected
            .pending
            .as_mut()
            .and_then(|pending| pending.welcome.as_mut())
            .ok_or_else(denied)?
            .recover_member_adds(self, context, node)?;
        selected.require(self)?;
        Ok(removed)
    }
}

impl JoinedPendingIo {
    pub(in crate::store) fn cover_member_add<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &mut self,
        store: &ServerStore,
        node: &mut catcoms_sync::ClosedV2JoinedNode<T, R>,
        delivery: &[u8],
        caller: &catcoms_rt::RequestCancellation,
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<critical_namespaces::joined_pin::welcome::RetiredJoinedMembership, AppError> {
        self.request_data(store)?;
        self.welcome.as_mut().ok_or_else(denied)?.cover_member_add(
            store,
            self.prepared.context_data(),
            node,
            delivery,
            caller,
            rng,
        )
    }

    pub(in crate::store) fn native_transport_seed(&self) -> Result<Zeroizing<[u8; 32]>, AppError> {
        self.prepared.native_transport_seed()
    }

    pub(in crate::store) fn native_transport_data(
        &self,
    ) -> Result<(catcoms_rt::PeerId, u16), AppError> {
        self.transport_data()?
            .map(|(peer, port, _)| (peer, port))
            .ok_or_else(denied)
    }

    fn transport_data(&self) -> Result<Option<(catcoms_rt::PeerId, u16, [u8; 32])>, AppError> {
        self.prepared.transport_data()
    }

    pub(in crate::store) fn require_original_join_intent(
        &self,
        invite: &SignedInviteBindingData,
        request_token: [u8; 32],
    ) -> Result<(), AppError> {
        require_join_intent(self.prepared.request_bytes_data(), invite, request_token)
    }

    fn require_catalog(&self, store: &ServerStore) -> Result<(), AppError> {
        store.require_governance_directory_matches_root(&self.directory)?;
        absent(&fixed(store, false, governance::GOVERNANCE_SEED)?)?;
        absent(&fixed(
            store,
            false,
            critical_namespaces::Slot::Stage.name(),
        )?)?;
        exact_held(
            &fixed(store, false, critical_namespaces::Slot::Current.name())?,
            &self.catalog.0,
            session_id(&self.catalog.0).map_err(io)?,
            &self.catalog.1,
        )
    }

    pub(in crate::store) fn stage(&mut self, store: &ServerStore) -> Result<(), AppError> {
        store.validate_mounted_governance_layout()?;
        self.require_catalog(store)?;
        let path = fixed(store, false, PENDING_NAME)?;
        if self.staged {
            return exact_retained(
                &path,
                self.pending.as_ref().ok_or_else(denied)?,
                &self.exact,
            );
        }
        let slot = store.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let expected = RecoveredPinnedPending::open(
            &key,
            selected.index.layout_data(),
            &self.exact,
            joined_welcome_limits()?,
        )?;
        if expected.index_frames().0 != selected.selected.1.as_slice() {
            return Err(denied());
        }
        selected.require_file(store)?;
        absent(&fixed(store, false, INDEX_STAGE)?)?;
        ensure_native_claim(&path, &mut self.pending)?;
        sync_directory(&store.dir).map_err(io)?;
        ensure(
            &path,
            &self.exact,
            &mut self.pending,
            ArchiveOutputMode::Original,
            #[cfg(test)]
            0,
            #[cfg(test)]
            0,
        )?;
        sync_directory(&store.dir).map_err(io)?;
        self.require_catalog(store)?;
        selected.require_file(store)?;
        exact_retained(
            &path,
            self.pending.as_ref().ok_or_else(denied)?,
            &self.exact,
        )?;
        self.staged = true;
        Ok(())
    }

    pub(in crate::store) fn install(&mut self, store: &ServerStore) -> Result<(), AppError> {
        if !self.staged {
            return Err(denied());
        }
        store.validate_mounted_governance_layout()?;
        self.require_catalog(store)?;
        let claim = self.pending.as_ref().ok_or_else(denied)?;
        exact_retained(&fixed(store, false, PENDING_NAME)?, claim, &self.exact)?;
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let index_fee = policy.current.archive.pending.pool.try_reserve(INDEX_FEE)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        let mut slot = store.joined_pin_index.lock().map_err(|_| denied())?;
        let previous_index = slot.as_ref().ok_or_else(denied)?;
        let selected = select(
            store,
            &key,
            previous_index.index.layout_data(),
            &self.directory,
            (&self.catalog.0, &self.catalog.1),
            index_fee,
            Selection::Warm(WarmSelection {
                original_pending: claim,
                previous_index,
                stage: &mut self.stage,
            }),
        )?;
        #[cfg(test)]
        AFTER_PIN_INDEX_SELECT.with(|slot| {
            if let Some(hook) = slot.take() {
                hook();
            }
        });
        self.require_catalog(store)?;
        *slot = Some(selected);
        Ok(())
    }

    pub(in crate::store) fn request_data<'a>(
        &'a self,
        store: &ServerStore,
    ) -> Result<&'a [u8], AppError> {
        store.validate_mounted_governance_layout()?;
        self.require_catalog(store)?;
        let slot = store.joined_pin_index.lock().map_err(|_| denied())?;
        let selected = slot.as_ref().ok_or_else(denied)?;
        let chosen = selected.pending.as_ref().ok_or_else(denied)?;
        let claim = self.pending.as_ref().ok_or_else(denied)?;
        if claim.identity != Some(session_id(&chosen.original.0).map_err(io)?) {
            return Err(denied());
        }
        let (recovered, _) = chosen._pending.pending_data();
        let request = self.prepared.request_bytes_data();
        if request != recovered.request_bytes_data() {
            return Err(denied());
        }
        selected.require(store)?;
        Ok(request)
    }

    pub(in crate::store) fn finish_welcome(
        &mut self,
        store: &ServerStore,
        delivery: &[u8],
        rng: &mut impl CryptoRngCore,
        negative: Option<&catcoms_rt::RequestCancellation>,
        key_entry: Option<NativeV2JoinKeyEntry<'_>>,
    ) -> Result<(), AppError> {
        let require_current = || {
            if negative.is_some_and(catcoms_rt::RequestCancellation::is_cancelled) {
                Err(denied())
            } else {
                Ok(())
            }
        };
        require_current()?;
        self.request_data(store)?;
        let key = Zeroizing::new(store.keys.db_key()?);
        if self.welcome.is_none() {
            self.welcome = Some(welcome::WarmWelcome::prepare(
                store,
                &self.prepared,
                &key,
                &self.exact,
                delivery,
                rng,
            )?);
        }
        let welcome = self.welcome.as_mut().ok_or_else(denied)?;
        if welcome.delivery.as_slice() != delivery {
            return Err(denied());
        }
        require_current()?;
        welcome.cover_entry(store)?;
        self.request_data(store)?;
        #[cfg(test)]
        BEFORE_WELCOME_SDK.with(|slot| {
            if let Some(run) = slot.take() {
                run();
            }
        });
        require_current()?;
        self.welcome.as_mut().ok_or_else(denied)?.prepare_outcome(
            store,
            &mut self.prepared,
            &key,
            rng,
            negative,
            key_entry,
        )?;
        self.request_data(store)?;
        require_current()?;
        self.welcome
            .as_mut()
            .ok_or_else(denied)?
            .cover_outcome(store)?;
        self.request_data(store)?;
        let welcome = self.welcome.as_mut().ok_or_else(denied)?;
        welcome.require_outcome(store)?;
        require_current()?;
        welcome.finish_core()?;
        self.request_data(store)?;
        self.welcome
            .as_ref()
            .ok_or_else(denied)?
            .require_outcome(store)?;
        require_current()
    }

    pub(in crate::store) fn warm_outcome_data(
        &self,
        store: &ServerStore,
    ) -> Result<Option<(catcoms_replication::chat::owner_header::OwnerHeaderId, u64)>, AppError>
    {
        self.request_data(store)?;
        let Some(welcome) = &self.welcome else {
            return Ok(None);
        };
        let data = welcome.outcome_data();
        if data.is_some() {
            welcome.require_outcome(store)?;
        }
        Ok(data)
    }

    pub(in crate::store) fn warm_registration_data(
        &self,
        store: &ServerStore,
    ) -> Result<NativeTextJoinedRegistrationData, AppError> {
        let transport = self.transport_data()?.ok_or_else(denied)?;
        let welcome = self.welcome.as_ref().ok_or_else(denied)?;
        let selected = welcome.selected_data().ok_or_else(denied)?;
        // Assemble from the retained immutable bytes. The exact Pending
        // and Welcome are still checked before the receipt can escape.
        let receipt = NativeTextJoinedRegistrationData::from_selection(
            self.prepared.request_bytes_data(),
            self.prepared.context_data(),
            transport,
            selected,
        )?;
        #[cfg(test)]
        BEFORE_WARM_REGISTRATION_PROOF.with(|slot| {
            if let Some(run) = slot.take() {
                run();
            }
        });
        self.request_data(store)?;
        welcome.require_outcome(store)?;
        Ok(receipt)
    }

    pub(in crate::store) fn copy_selected_governing_proof(
        &self,
        store: &ServerStore,
        headers: (OwnerHeaderId, OwnerHeaderId),
        output: &mut Vec<u8>,
    ) -> Result<(), AppError> {
        self.request_data(store)?;
        let welcome = self.welcome.as_ref().ok_or_else(denied)?;
        welcome.require_outcome(store)?;
        welcome.copy_selected_governing_proof(headers, output)?;
        self.request_data(store)?;
        welcome.require_outcome(store)
    }

    pub(in crate::store) fn attach_warm_node<
        T: catcoms_rt::MeshTransport,
        R: catcoms_rt::CryptoRngCore,
    >(
        &mut self,
        store: &ServerStore,
        inputs: &mut Option<JoinedRuntimeInputs<T, R>>,
        output: &mut Option<catcoms_sync::ClosedV2JoinedNode<T, R>>,
    ) -> Result<(), AppError> {
        self.request_data(store)?;
        let welcome = self.welcome.as_ref().ok_or_else(denied)?;
        welcome.require_outcome(store)?;
        if output.is_none() {
            *output = Some(welcome.attach_node(&mut self.prepared, inputs)?);
        }
        self.request_data(store)?;
        welcome.require_outcome(store)
    }

    pub(in crate::store) fn borrow_warm_member_prefix(
        &self,
        store: &ServerStore,
    ) -> Result<
        (
            &catcoms_sync::PreparedV2JoinedPrefix,
            &catcoms_replication::chat::ProjectionGroupView,
        ),
        AppError,
    > {
        self.request_data(store)?;
        let welcome = self.welcome.as_ref().ok_or_else(denied)?;
        welcome.require_outcome(store)?;
        welcome.member_prefix()
    }

    pub(in crate::store) fn encode_warm_member_successor(
        &self,
        store: &ServerStore,
        expected: NativeTextJoinedRegistrationData,
        request: &catcoms_sync::V2MemberAddRequestData,
    ) -> Result<Vec<u8>, AppError> {
        self.request_data(store)?;
        let frame = self
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .encode_member_successor(store, expected.context, request)?;
        self.request_data(store)?;
        Ok(frame)
    }
}

fn require_join_intent(
    request: &[u8],
    invite: &SignedInviteBindingData,
    token: [u8; 32],
) -> Result<(), AppError> {
    let packet = catcoms_sync::V2JoinRequestPacketData::decode(request).map_err(|_| denied())?;
    let original = packet.founder_add_data();
    if original.invite.encode() != invite.encode()
        || original.request.spec_data().request_token != token
    {
        return Err(denied());
    }
    Ok(())
}

#[cfg(test)]
std::thread_local! {
    pub(in crate::store) static BEFORE_WELCOME_SDK: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    pub(in crate::store) static BEFORE_WARM_REGISTRATION_PROOF: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}
