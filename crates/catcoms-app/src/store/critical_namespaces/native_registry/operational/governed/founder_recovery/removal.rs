//! One original native Remove on the reopened founder's selected parent.
use super::*;
use crate::store::critical_namespaces::archive_bootstrap::founder::NativeFounderKeys;
use crate::store::persistence::v2_text::{prepare_sdk_admission, PreparedColdGovernedRemove};
use catcoms_mls::persist::text_current_add::TextCurrentAddAdmission;
use catcoms_replication::chat::{owner_header::OwnerBodyId, V2GeneralCandidate};
use catcoms_rt::{NativeChatKeyEnds, NativeChatKeyPurpose, NativeChatPreparedKeyCut};

pub(super) struct PendingRecoveredRemoval {
    // Drop the retained SDK credit and Core candidate before the writer's
    // own payment. The live restored graph stays on the founder separately.
    sdk: Option<TextCurrentAddAdmission>,
    core: Option<V2GeneralCandidate>,
    pub(super) writer: PreparedColdGovernedRemove,
}

type RemovalCuts<'a> = (
    &'a mut NativeChatPreparedKeyCut,
    &'a mut NativeChatPreparedKeyCut,
    &'a mut NativeChatKeyEnds,
);

impl NativeTextColdFounderSource {
    /// Only the original entered writer may authorize unattended recovery.
    /// A live roster member or an old removal receipt cannot start a removal here.
    pub(in crate::store::critical_namespaces::native_registry) fn require_pending_removal(
        &self,
        target: OwnerBodyId,
    ) -> Result<(), AppError> {
        let pending = self.removal.as_ref().ok_or_else(refused)?;
        if pending.writer.pending_admission(&self.source)? != target {
            return Err(refused());
        }
        Ok(())
    }

    /// Interrupt the original operation after durable Head selection and
    /// before the in-memory SDK and Core move.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_selected_removal_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        PreparedColdGovernedRemove::with_selected_refusal_for_test(run)
    }

    /// Stop with the exact Remove intent covered and no SDK Entry written.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_reserved_removal_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        PreparedColdGovernedRemove::with_reserved_refusal_for_test(run)
    }

    /// Stop after covering the original output pair, before either
    /// canonical output has been written.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_removal_copy_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        PreparedColdGovernedRemove::with_copy_refusal_for_test(run)
    }

    /// Stop after covering the Remove Head Stage, with or without its
    /// exact signed archive, before the first final Head rename attempt.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_staged_removal_refusal_for_test<T>(
        archive_covered: bool,
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        PreparedColdGovernedRemove::with_staged_refusal_for_test(archive_covered, run)
    }

    pub(super) fn retain_selected_removal_for_close(&mut self) -> Result<(), AppError> {
        if self
            .removal
            .as_ref()
            .is_none_or(|pending| pending.writer.selected_head().is_none())
        {
            return Ok(());
        }
        let parent = self.governed.as_deref_mut().ok_or_else(refused)?;
        let sdk = self.sdk.as_mut().ok_or_else(refused)?;
        let mut retired = sdk.take_retired_recovered_removal()?;
        parent.retain_live_removal(&mut retired);
        drop((retired, self.removal.take()));
        Ok(())
    }

    pub(in crate::store::critical_namespaces::native_registry) fn remove_recovered_member(
        &mut self,
        target: OwnerBodyId,
        keys: &mut NativeFounderKeys,
        cuts: RemovalCuts<'_>,
        rng: &mut impl CryptoRngCore,
        caller: &RequestCancellation,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        let result = self.run_recovered_removal(target, keys, cuts, rng, caller);
        if result.is_err()
            && self
                .removal
                .as_ref()
                .is_some_and(|pending| !pending.writer.has_entered_intent())
            && self
                .sdk
                .as_mut()
                .is_some_and(PreparedV2FounderRecoveredAdd::discard_unentered_recovered_removal)
        {
            // No original owned name was created and neither key entered.
            // Don't strand the runtime after cancellation of a pure plan.
            drop(self.removal.take());
        }
        result
    }

    fn run_recovered_removal(
        &mut self,
        target: OwnerBodyId,
        keys: &mut NativeFounderKeys,
        (sdk_cut, header_cut, ends): RemovalCuts<'_>,
        rng: &mut impl CryptoRngCore,
        caller: &RequestCancellation,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        if self.index.is_some() || self.genesis.is_some() || caller.is_cancelled() {
            return Err(refused());
        }
        if self.add.is_some() || self.invite.has_unfinished_cut() {
            return Err(AppError::ChatV2RegistryBusy);
        }
        keys.require_device()?;
        let (original, command, _) = keys.member_entry();
        command
            .preflight(original, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| refused())?;
        let current = command.observe_current();
        let require_native = || {
            if caller.is_cancelled() || !current.is_current() {
                return Err(refused());
            }
            Ok(())
        };
        if self.removal.is_none() {
            self.restore_first_add(caller)?;
            let context = self.outbox_context()?;
            let parent = self.governed.as_deref_mut().ok_or_else(refused)?;
            let sdk = self.sdk.as_mut().ok_or_else(refused)?;
            let (receipt, pending) =
                self.work
                    .with_recovered_founder_store(&self.selection, &self.source, |store| {
                        require_native()?;
                        if let Some(receipt) =
                            parent.selected_removal_receipt(store, &self.source, target)?
                        {
                            require_native()?;
                            return Ok((Some(receipt), None));
                        }
                        let replay = parent.member_parts()?.0.replay_data();
                        let slot = replay.slot(target).ok_or_else(refused)?;
                        if slot.image.subject == replay.profile().spec().founder {
                            return Err(refused());
                        }
                        if let Some(lane) = &self.member {
                            lane.require_quiescent_for_add()?;
                        }
                        let key = zeroize::Zeroizing::new(store.keys.db_key()?);
                        store
                            .member_outbox_mount()?
                            .require_quiescent_for_add(store, context, &key, rng)
                            .map_err(|_| refused())?;
                        parent.prepare_removal_capacity(store)?;
                        let verifier = sdk.recovered_add_fetch_verifier_data(
                            parent.member_parts()?.0,
                            self.source.data(),
                        )?;
                        let writer = PreparedColdGovernedRemove::prepare(
                            (store, &self.source, parent),
                            target,
                            verifier,
                            rng,
                        )?;
                        let payment = prepare_sdk_admission(store)?;
                        require_native()?;
                        Ok((
                            None,
                            Some(Box::new(PendingRecoveredRemoval {
                                sdk: Some(payment),
                                core: None,
                                writer,
                            })),
                        ))
                    })?;
            if let Some(receipt) = receipt {
                require_native()?;
                return Ok(receipt);
            }
            self.removal = pending;
        }

        let pending = self.removal.as_deref_mut().ok_or_else(refused)?;
        pending
            .writer
            .require_original(&self.source, target)
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        let parent = self.governed.as_deref_mut().ok_or_else(refused)?;
        let sdk = self.sdk.as_mut().ok_or_else(refused)?;
        if pending.writer.selected_head().is_none() {
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    require_native()?;
                    sdk.prepare_recovered_removal(
                        (parent.member_parts()?.0, self.source.data()),
                        target,
                        original,
                        command,
                    )?;
                    if !pending.writer.selection_entered() {
                        pending.writer.cover_sdk_entry(
                            (store, &self.source, parent),
                            caller,
                            require_native,
                        )?;
                        // Expensive private SDK preparation stays outside Root.
                        require_native()?;
                        sdk.execute_recovered_removal_native(
                            (parent.member_parts()?.0, self.source.data()),
                            target,
                            &mut pending.sdk,
                            (original, sdk_cut, ends),
                        )?;
                        pending.writer.prepare_outcome(
                            store,
                            &sdk.recovered_removal_outcome()?,
                            rng,
                        )?;
                        let mut signing = sdk.recovered_removal_signing(
                            (parent.member_parts()?.0, self.source.data()),
                            original,
                        )?;
                        pending.writer.cover_signing_attempt(
                            (store, &self.source, parent),
                            caller,
                            require_native,
                            || {
                                signing
                                    .sign_header_native(original, header_cut, ends)
                                    .map_err(AppError::from)
                            },
                        )?;
                        sdk.materialize_recovered_removal()?;
                        pending.writer.prepare_archive(
                            (store, parent),
                            sdk.recovered_removal_header()?,
                            &sdk.recovered_removal_outcome()?,
                            rng,
                        )?;
                    }
                    if pending.core.is_none() {
                        pending.core =
                            Some(parent.derive_removal_selection(sdk, &self.source, original)?);
                    }
                    let install = sdk.prepare_recovered_removal_install(
                        (parent.member_parts()?.0, self.source.data()),
                        original,
                    )?;
                    pending.writer.select_archive(
                        (store, &self.source, parent),
                        (install, &mut pending.core),
                        caller,
                        require_native,
                    )?;
                    Ok(())
                })?;
        }

        let head = pending.writer.selected_head().ok_or_else(refused)?;
        let installed = sdk.fingerprint_data();
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                require_native()?;
                // Keep the original advanced graph on the row even if the
                // outer mount check subsequently refuses this response. The
                // next exact retry resumes from the writer's selected marker.
                *parent = parent.refresh_selected_add(
                    store,
                    &self.source,
                    self.selection.binding.pin,
                    head,
                    installed,
                )?;
                require_native()
            })?;
        let mut retired = sdk.take_retired_recovered_removal()?;
        parent.retain_live_removal(&mut retired);
        // File, SDK, candidate and native key Ends retire outside Root.
        drop(self.member.take());
        drop(self.received.take());
        drop(retired);
        drop(self.removal.take());
        self.invite = Default::default();
        require_native()?;
        Ok((installed.header, installed.epoch))
    }
}
