//! A cold founder's existing native runtime owns one exact Add until the
//! signed journal, MLS and Core have selected a durable matching successor.
use super::*;
use crate::store::critical_namespaces::archive_bootstrap::founder::NativeFounderKeys;
use crate::store::persistence::v2_text::{
    prepare_sdk_admission, ColdAddParent, PreparedColdGovernedAdd,
};
use crate::store::{persistence::RecoveredFounderInvite, ServerStore};
use catcoms_rt::{Clock, NativeChatKeyPurpose, NativeChatPreparedKeyCut};
use catcoms_sync::{
    owner_v2::{PreparedV2FounderRecoveredGenesis, V2FounderAddNativeStage},
    V2JoinRequestPacketData,
};
use zeroize::Zeroizing;

mod first;

impl NativeTextColdFounderSource {
    /// Finish a suspended exact request or prove whether a new request belongs
    /// to the original covered invitation. The native caller holds the
    /// row's exclusive runtime and the original UI command through this work.
    pub(in crate::store::critical_namespaces::native_registry) fn handle_recovered_join(
        &mut self,
        packet: &V2JoinRequestPacketData<'_>,
        (keys, cuts): (&mut NativeFounderKeys, [NativeChatPreparedKeyCut; 3]),
        (clock, rng, seed_budget): (
            &dyn Clock,
            &mut impl CryptoRngCore,
            crate::store::GenesisSeedBudget,
        ),
        caller: &RequestCancellation,
        roster_dirty: &mut bool,
    ) -> Result<Vec<u8>, AppError> {
        if caller.is_cancelled() || self.index.is_some() {
            return Err(refused());
        }
        if self.removal.is_some() {
            return Err(AppError::ChatV2RegistryBusy);
        }
        if self.genesis.is_some() {
            self.discard_unentered_first_add();
            let result = self.handle_first_join(
                packet,
                (keys, cuts),
                (clock, rng, seed_budget),
                caller,
                roster_dirty,
            );
            if result.is_err() {
                self.discard_unentered_first_add();
            }
            return result;
        }
        if self.add.is_none() {
            if let Some(delivery) = self.classify_recovered_join_delivery(packet, caller)? {
                *roster_dirty = true;
                return Ok(delivery);
            }
            self.require_recovered_join_packet(packet, keys, clock, caller)?;
            let context = self.outbox_context()?;
            let parent = self.governed.as_deref_mut().ok_or_else(refused)?;
            let sdk = self.sdk.as_ref().ok_or_else(refused)?;
            self.add = Some(Box::new(self.work.with_recovered_founder_store(
                &self.selection,
                &self.source,
                |store| {
                    if let Some(lane) = &self.member {
                        lane.require_quiescent_for_add()?;
                    }
                    let key = Zeroizing::new(store.keys.db_key()?);
                    store
                        .member_outbox_mount()?
                        .require_quiescent_for_add(store, context, &key, rng)
                        .map_err(|_| refused())?;
                    let fetch = sdk.recovered_add_fetch_verifier_data(
                        parent.member_parts()?.0,
                        self.source.data(),
                    )?;
                    PreparedColdGovernedAdd::prepare(
                        store,
                        &self.source,
                        &mut ColdAddParent::Governed(parent),
                        packet,
                        Some(fetch),
                        rng,
                    )
                },
            )?));
        }
        let (native, command, _) = keys.member_entry();
        command
            .preflight(native, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| refused())?;
        let current = command.observe_current();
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
        let parent = self.governed.as_deref_mut().ok_or_else(refused)?;
        let sdk = self.sdk.as_mut().ok_or_else(refused)?;
        if pending.selected_head_data().is_none() {
            let actor = self.actor.as_ref().ok_or_else(refused)?;
            let (_, _route_fee) = self.work.recovered_founder_resources(32 * 1024)?;
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    require_native()?;
                    let route = super::invite::original_invite_route(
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
                            (store, &self.source, &mut ColdAddParent::Governed(parent)),
                            (ColdAddSdk::Governed(sdk), pending),
                            packet,
                            (native.clone(), cuts),
                            (clock, rng),
                            caller,
                            &mut require_invite,
                        )?;
                    }
                    let mut candidate = Some(parent.derive_add_selection(sdk, &self.source)?);
                    let install = sdk.prepare_recovered_add_install(
                        parent.member_parts()?.0,
                        self.source.data(),
                    )?;
                    pending.select_archive(
                        (store, &self.source, &mut ColdAddParent::Governed(parent)),
                        (install, &mut candidate),
                        caller,
                        require_invite,
                    )?;
                    Ok(())
                })?;
        }
        // Rebind only the new physical archive. The identical advanced Core
        // stays paired with this SDK. On a late refusal the retained writer
        // remembers selection, so a retry does not attempt the Add again.
        let head = pending.selected_head_data().ok_or_else(refused)?;
        let installed = sdk.fingerprint_data();
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                require_native()?;
                *parent = parent.refresh_selected_add(
                    store,
                    &self.source,
                    self.selection.binding.pin,
                    head,
                    installed,
                )?;
                Ok(())
            })?;
        // Dispose retired key Ends/SDK state outside the physical writer.
        let retired = sdk.take_retired_recovered_add_install()?;
        drop(self.member.take());
        drop(self.received.take());
        drop(retired);
        drop(self.add.take());
        self.invite = Default::default();
        self.classify_recovered_join_delivery(packet, caller)?
            .ok_or_else(refused)
    }
}

enum ColdAddSdk<'a> {
    First(&'a mut PreparedV2FounderRecoveredGenesis),
    Governed(&'a mut PreparedV2FounderRecoveredAdd),
}

fn cover_add_controls(
    (store, source, parent): (
        &ServerStore,
        &RetainedBootstrapSourceData,
        &mut ColdAddParent<'_>,
    ),
    (mut sdk, pending): (ColdAddSdk<'_>, &mut PreparedColdGovernedAdd),
    packet: &V2JoinRequestPacketData<'_>,
    (native, [add, header, welcome]): (
        catcoms_rt::NativeChatSourceObservation,
        [NativeChatPreparedKeyCut; 3],
    ),
    (clock, rng): (&dyn Clock, &mut impl CryptoRngCore),
    caller: &RequestCancellation,
    require_invite: &mut impl FnMut() -> Result<(), AppError>,
) -> Result<(), AppError> {
    // Both closed SDK roles use the same ordered journal and raw-result
    // cuts. Keep the first Add and later Add authority checks in Sync.
    macro_rules! sdk {
        ($borrow:expr, $first:ident, $later:ident $(, $arg:expr)*) => {
            match $borrow {
                ColdAddSdk::First(sdk) => sdk.$first($($arg),*),
                ColdAddSdk::Governed(sdk) => sdk.$later($($arg),*),
            }
        };
    }

    require_invite()?;
    pending.cover_reservation(store, source, parent, caller)?;
    #[cfg(feature = "native-chat-test-hooks")]
    {
        let cut = match &sdk {
            ColdAddSdk::First(_) => first::FirstJoinCut::Reserved,
            ColdAddSdk::Governed(_) => first::FirstJoinCut::LaterReserved,
        };
        if first::test_refusal_at(cut) {
            return Err(AppError::ChatV2RegistryBusy);
        }
    }
    let request = packet.founder_add_data();
    let [retry_sdk, retry_header, retry_welcome] =
        if sdk!(&sdk, has_first_add_pending, has_recovered_add_pending) {
            [Some(add), Some(header), Some(welcome)]
        } else {
            let admission = prepare_sdk_admission(store)?;
            sdk!(
                &mut sdk,
                prepare_first_add_data,
                prepare_recovered_add_data,
                (parent.writer_verifier()?, source.data()),
                request,
                (native, admission, [add, header, welcome])
            )
            .map_err(|_| refused())?;
            [None, None, None]
        };
    if sdk!(&sdk, completed_first_add_data, completed_recovered_add_data).is_err() {
        if let Some(cut) = retry_sdk {
            drop(sdk!(
                &mut sdk,
                prepare_first_add_native_stage,
                prepare_recovered_add_native_stage,
                V2FounderAddNativeStage::Sdk,
                cut
            ));
        }
        pending.prepare_sdk_entry(store, source, rng)?;
        pending.cover_sdk_entry(store, source, parent, caller)?;
        require_invite()?;
        // MLS snapshots, Add and routing serialization run outside Root.
        sdk!(
            &mut sdk,
            execute_first_add_native,
            execute_recovered_add_native,
            (parent.writer_verifier()?, source.data()),
            request,
            (clock, &mut *rng)
        )?;
    }
    sdk!(
        &mut sdk,
        prepare_first_admission_data,
        prepare_recovered_admission_data,
        parent.writer_verifier()?,
        source.data()
    )?;
    pending.prepare_outcome(
        store,
        source,
        &sdk!(&sdk, first_add_outcome_data, recovered_add_outcome_data)?,
        rng,
    )?;
    pending.cover_outcome(store, source, parent, caller)?;
    if sdk!(
        &sdk,
        raw_first_add_header_data,
        raw_recovered_add_header_data
    )
    .is_err()
    {
        if let Some(cut) = retry_header {
            drop(sdk!(
                &mut sdk,
                prepare_first_add_native_stage,
                prepare_recovered_add_native_stage,
                V2FounderAddNativeStage::GoverningHeader,
                cut
            ));
        }
        pending.prepare_header_attempt(store, source, rng)?;
        let mut primitive = sdk!(
            &mut sdk,
            first_add_signing_parts,
            recovered_add_signing_parts,
            parent.writer_verifier()?,
            source.data()
        )?;
        pending.cover_header_attempt(
            store,
            source,
            parent,
            caller,
            (&mut *require_invite, || Ok(primitive.sign_header_native()?)),
        )?;
    }
    pending.prepare_raw_header(
        store,
        source,
        &sdk!(&sdk, first_add_outcome_data, recovered_add_outcome_data)?,
        sdk!(
            &sdk,
            raw_first_add_header_data,
            raw_recovered_add_header_data
        )?,
        rng,
    )?;
    pending.cover_raw_header(store, source, parent, caller)?;
    sdk!(
        &mut sdk,
        prepare_first_welcome_data,
        prepare_recovered_welcome_data
    )?;
    let outcome = sdk!(&sdk, first_add_outcome_data, recovered_add_outcome_data)?;
    let signed = sdk!(&sdk, first_add_header_data, recovered_add_header_data)?;
    pending.prepare_governing_record(store, source, (&outcome, signed), rng)?;
    pending.cover_governing_record(store, source, parent, caller)?;
    let (_, intent) = sdk!(
        &sdk,
        first_welcome_intent_data,
        recovered_welcome_intent_data
    )?;
    pending.prepare_welcome_intent(store, source, &outcome, intent, rng)?;
    pending.cover_welcome_intent(store, source, parent, caller)?;
    if sdk!(&sdk, raw_first_welcome_data, raw_recovered_welcome_data).is_err() {
        if let Some(cut) = retry_welcome {
            drop(sdk!(
                &mut sdk,
                prepare_first_add_native_stage,
                prepare_recovered_add_native_stage,
                V2FounderAddNativeStage::Welcome,
                cut
            ));
        }
        pending.prepare_welcome_attempt(store, source, rng)?;
        let mut primitive = sdk!(
            &mut sdk,
            first_add_signing_parts,
            recovered_add_signing_parts,
            parent.writer_verifier()?,
            source.data()
        )?;
        pending.cover_welcome_attempt(
            store,
            source,
            parent,
            caller,
            (
                &mut *require_invite,
                || Ok(primitive.sign_welcome_native()?),
            ),
        )?;
    }
    let (_, intent) = sdk!(
        &sdk,
        first_welcome_intent_data,
        recovered_welcome_intent_data
    )?;
    pending.prepare_raw_welcome(
        store,
        source,
        intent,
        sdk!(&sdk, raw_first_welcome_data, raw_recovered_welcome_data)?,
        rng,
    )?;
    pending.cover_raw_welcome(store, source, parent, caller)?;
    sdk!(
        &mut sdk,
        materialize_first_welcome_data,
        materialize_recovered_welcome_data
    )?;
    let (_, intent) = sdk!(
        &sdk,
        first_welcome_intent_data,
        recovered_welcome_intent_data
    )?;
    let outcome = sdk!(&sdk, first_add_outcome_data, recovered_add_outcome_data)?;
    let (signed, response) = sdk!(&sdk, first_join_response_data, recovered_join_response_data)?;
    pending.prepare_response(
        (store, source, parent),
        (intent, &outcome, signed, &response),
        rng,
    )?;
    pending.cover_response(store, source, parent, caller)?;
    pending.prepare_archive((store, source, parent), &outcome, rng)
}
