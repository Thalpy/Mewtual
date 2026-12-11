//! Run the first Join on the original reopened genesis owner.
use super::*;

#[cfg(feature = "native-chat-test-hooks")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstJoinCut {
    BeforeFence,
    Reserved,
    LaterReserved,
    Selected,
}

#[cfg(feature = "native-chat-test-hooks")]
thread_local! {
    static REFUSE_FIRST_JOIN: std::cell::Cell<Option<FirstJoinCut>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "native-chat-test-hooks")]
pub(super) fn test_refusal_at(cut: FirstJoinCut) -> bool {
    REFUSE_FIRST_JOIN.with(|slot| {
        if slot.get() == Some(cut) {
            slot.set(None);
            true
        } else {
            false
        }
    })
}

impl NativeTextColdFounderSource {
    /// A synchronous fixture can interrupt the original request before it
    /// writes the Fence or after Head selection but before graph transfer.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_first_join_refusal_for_test<T>(
        before_fence: bool,
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        let cut = if before_fence {
            FirstJoinCut::BeforeFence
        } else {
            FirstJoinCut::Selected
        };
        Self::with_first_join_cut_for_test(cut, run)
    }

    /// Stop an actual first Join after both original reservation files
    /// are covered and before the SDK Entry exists.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_first_join_reservation_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        Self::with_first_join_cut_for_test(FirstJoinCut::Reserved, run)
    }

    /// Stop a later Join after covering its exact suffixed reservation.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_later_join_reservation_refusal_for_test<T>(run: impl FnOnce() -> T) -> (T, bool) {
        Self::with_first_join_cut_for_test(FirstJoinCut::LaterReserved, run)
    }

    /// Stop an actual Add after covering its unselected Head, with or
    /// without the exact signed archive that it names.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_staged_add_refusal_for_test<T>(
        archive_covered: bool,
        run: impl FnOnce() -> T,
    ) -> (T, bool) {
        PreparedColdGovernedAdd::with_staged_refusal_for_test(archive_covered, run)
    }

    #[cfg(feature = "native-chat-test-hooks")]
    fn with_first_join_cut_for_test<T>(cut: FirstJoinCut, run: impl FnOnce() -> T) -> (T, bool) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                REFUSE_FIRST_JOIN.set(None);
            }
        }
        assert!(REFUSE_FIRST_JOIN.replace(Some(cut)).is_none());
        let _reset = Reset;
        let result = run();
        (result, REFUSE_FIRST_JOIN.get().is_none())
    }

    /// A preparation that never attempted its fence owns no durable debt.
    /// Reprove the strict original genesis before retiring just its memory.
    pub(in crate::store::critical_namespaces::native_registry) fn discard_unentered_first_add(
        &mut self,
    ) {
        let Some(parent) = self.genesis.as_deref_mut() else {
            return;
        };
        if self
            .add
            .as_ref()
            .is_none_or(|pending| pending.has_entered_reservation())
        {
            return;
        }
        if self
            .genesis_sdk
            .as_ref()
            .and_then(|sdk| sdk.member_bound())
            .is_some_and(PreparedV2FounderRecoveredGenesis::has_first_add_pending)
        {
            return;
        }
        if self
            .work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                parent.require_current(store, &self.source)
            })
            .is_ok()
        {
            drop(self.add.take());
        }
    }

    pub(super) fn handle_first_join(
        &mut self,
        packet: &V2JoinRequestPacketData<'_>,
        (keys, cuts): (&mut NativeFounderKeys, [NativeChatPreparedKeyCut; 3]),
        (clock, rng, budget): (
            &dyn Clock,
            &mut impl CryptoRngCore,
            crate::store::GenesisSeedBudget,
        ),
        caller: &RequestCancellation,
        roster_dirty: &mut bool,
    ) -> Result<Vec<u8>, AppError> {
        if self.governed.is_some() || self.sdk.is_some() || caller.is_cancelled() {
            return Err(refused());
        }
        let (_, _route_fee) = self.work.recovered_founder_resources(32 * 1024)?;
        if self.add.is_none() {
            self.restore_promoted_genesis_sdk(budget, caller)?;
            let context = self.outbox_context()?;
            let parent = self.genesis.as_deref_mut().ok_or_else(refused)?;
            let sdk = self.genesis_sdk.as_deref_mut().ok_or_else(refused)?;
            let actor = self.actor.as_ref().ok_or_else(refused)?;
            self.add = Some(Box::new(self.work.with_recovered_founder_store(
                &self.selection,
                &self.source,
                |store| {
                    let route = super::super::invite::original_invite_route(
                        store,
                        &self.selection,
                        self.local,
                        actor,
                        caller,
                    )?;
                    RecoveredFounderInvite::require_first_join_packet(
                        (store, &self.source, parent, sdk),
                        (packet, &route),
                        keys,
                        clock,
                        caller,
                    )?;
                    if let Some(lane) = &self.member {
                        lane.require_quiescent_for_add()?;
                    }
                    let key = Zeroizing::new(store.keys.db_key()?);
                    store
                        .member_outbox_mount()?
                        .require_quiescent_for_add(store, context, &key, rng)
                        .map_err(|_| refused())?;
                    if caller.is_cancelled() {
                        return Err(refused());
                    }
                    PreparedColdGovernedAdd::prepare(
                        store,
                        &self.source,
                        &mut ColdAddParent::First(parent),
                        packet,
                        None,
                        rng,
                    )
                },
            )?));
        }
        #[cfg(feature = "native-chat-test-hooks")]
        if test_refusal_at(FirstJoinCut::BeforeFence) {
            return Err(AppError::ChatV2RegistryBusy);
        }

        let (native, cut, _) = keys.member_entry();
        cut.preflight(native, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| refused())?;
        let native = native.clone();
        let current = cut.observe_current();
        let require_native = || {
            if caller.is_cancelled() || !current.is_current() {
                return Err(refused());
            }
            Ok(())
        };
        let pending = self.add.as_deref_mut().ok_or_else(refused)?;
        pending.require_original_packet(&self.source, packet)?;
        // The exact admitted packet now owns the Add attempt. Selection can
        // take effect even if this caller disappears before the Welcome.
        *roster_dirty = true;
        let parent = self.genesis.as_deref_mut().ok_or_else(refused)?;
        let retained = self.genesis_sdk.as_deref_mut().ok_or_else(refused)?;
        if pending.selected_head_data().is_none() {
            let sdk = retained.member_bound_mut().ok_or_else(refused)?;
            let actor = self.actor.as_ref().ok_or_else(refused)?;
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    require_native()?;
                    let route = super::super::invite::original_invite_route(
                        store,
                        &self.selection,
                        self.local,
                        actor,
                        caller,
                    )?;
                    let mut invitation = RecoveredFounderInvite::capture_join_invite(
                        parent.invite_parent_coordinates(store, &self.source)?,
                        &self.source,
                        packet,
                        &route,
                    )?;
                    let mut require_invite = || {
                        require_native()?;
                        invitation.require_current()
                    };
                    if !pending.has_started_selection() {
                        cover_add_controls(
                            (store, &self.source, &mut ColdAddParent::First(parent)),
                            (ColdAddSdk::First(sdk), pending),
                            packet,
                            (native, cuts),
                            (clock, rng),
                            caller,
                            &mut require_invite,
                        )?;
                    }
                    let mut candidate = Some(parent.derive_first_add_selection(sdk, &self.source)?);
                    let install = sdk
                        .prepare_first_add_install(parent.writer_verifier()?, self.source.data())?;
                    pending.select_archive(
                        (store, &self.source, &mut ColdAddParent::First(parent)),
                        (install, &mut candidate),
                        caller,
                        require_invite,
                    )?;
                    Ok(())
                })?;
        }
        let head = pending.selected_head_data().ok_or_else(refused)?;
        let installed = retained
            .member_bound()
            .and_then(|sdk| sdk.first_installed_data())
            .ok_or_else(refused)?;
        let transfer =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    require_native()?;
                    parent.prepare_selected_first_transfer(
                        store,
                        &self.source,
                        self.selection.binding.pin,
                        (head, installed),
                    )
                })?;
        #[cfg(feature = "native-chat-test-hooks")]
        if test_refusal_at(FirstJoinCut::Selected) {
            drop(transfer);
            // The actual alternate restore entry must leave the live
            // owner alone even though it can see the selected child.
            assert!(matches!(
                self.restore_first_add(caller),
                Err(AppError::ChatV2RegistryBusy)
            ));
            assert!(self.sdk.is_none() && self.governed.is_none());
            return Err(AppError::ChatV2RegistryBusy);
        }
        self.work
            .require_recovered_founder_source(&self.selection, &self.source)?;
        require_native()?;
        let (next, (sdk, retired)) = transfer.complete(|| {
            let original = retained.member_bound_mut().ok_or_else(refused)?;
            let retired = original
                .has_first_add_pending()
                .then(|| original.take_retired_first_add())
                .transpose()?;
            let sdk = retained.take_installed_first_add()?;
            Ok((sdk, retired))
        })?;
        self.governed = Some(Box::new(next));
        self.sdk = Some(sdk);
        drop(self.member.take());
        drop(self.received.take());
        drop(retired);
        drop(self.genesis_sdk.take());
        drop(self.genesis.take());
        drop(self.add.take());
        self.invite = Default::default();
        self.classify_recovered_join_delivery(packet, caller)?
            .ok_or_else(refused)
    }
}
