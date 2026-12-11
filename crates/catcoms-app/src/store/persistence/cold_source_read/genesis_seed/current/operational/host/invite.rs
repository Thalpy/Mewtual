//! Original native invitation preparation, signing and isolated durable coverage.
use super::*;
use crate::store::critical_namespaces::archive_bootstrap::founder::NativeFounderKeys;
use crate::store::critical_namespaces::read_pool::CatalogReadReservation;
use crate::store::native_text_invite::PreparedNativeTextInvitePacket;
use crate::store::persistence::v2_text::PreparedV2TextParentCapture;
use crate::store::{NativeTextInviteRecovery, NativeTextSavedInvite, ServerStore};
use catcoms_mls::persist::text_current_add::TextCurrentAddLimits;
use catcoms_rt::{NativeChatKeyEnds, RequestCancellation};
use catcoms_sync::owner_v2::{
    PreparedV2FounderInviteData, V2FounderInviteRequestData, V2GenesisSeedData,
    FOUNDER_INVITE_DATA_BYTES, MAX_FOUNDER_INVITE_LIFETIME_MS,
};
#[cfg(all(test, any(windows, target_os = "linux")))]
mod governed_add_tests;
mod journal;
mod recovered;
use super::governed_add::PendingGovernedAdd;
use journal::{InviteIntentJournal, InviteRecoveryRead, InviteSigningJournal};
pub(in crate::store) use recovered::RecoveredFounderInvite;

#[cfg(test)]
std::thread_local! {
    static AFTER_INVITE_KEY: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTER_INVITE_READ: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTER_JOIN_INVITE_PREFLIGHT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(feature = "native-chat-test-hooks")]
type JoinPreparationHook = Box<dyn FnOnce(&RequestCancellation)>;

#[cfg(feature = "native-chat-test-hooks")]
std::thread_local! {
    static AFTER_JOIN_PREPARATION: std::cell::RefCell<Option<JoinPreparationHook>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) struct PendingInvite {
    request: V2FounderInviteRequestData,
    // Retain exact public bytes so journal/publication never reconstructs the
    // plan later from a digest and potentially changed transport state.
    routing_plan: Vec<u8>,
    original: Option<PreparedV2FounderInviteData>,
    // Signing file handles drain before the intent journal's physical lease.
    signing: InviteSigningJournal,
    journal: InviteIntentJournal,
    // Last: the retained spec/preimage and all refusal overlap remain paid.
    fee: CatalogReadReservation,
}
const INVITE_BYTES: usize = FOUNDER_INVITE_DATA_BYTES
    + journal::JOURNAL_BYTES
    + journal::SIGNING_JOURNAL_BYTES
    + 4 * std::mem::size_of::<PendingInvite>()
    + 4096;

fn pay_join_package_verification(
    store: &ServerStore,
) -> Result<(TextCurrentAddLimits, CatalogReadReservation), AppError> {
    let limits = TextCurrentAddLimits::governed_text_v2();
    let pool = &store
        .archive_bootstrap_policy
        .as_ref()
        .ok_or_else(refused)?
        .pending
        .pool;
    let bytes = limits.package_typed_bytes
        + 4 * catcoms_sync::owner_v2::MAX_FOUNDER_ADD_KEY_PACKAGE_BYTES
        + 16 * 1024;
    let fee = pool.try_reserve(bytes)?;
    fee.validate(pool, bytes)?;
    Ok((limits, fee))
}

impl<T: catcoms_rt::MeshTransport, R: catcoms_rt::CryptoRngCore> PreparedV2TextHost<T, R> {
    #[cfg(test)]
    pub(in crate::store) fn fail_partial_invite_write_for_test() {
        journal::fail_partial_write_for_test();
    }
    #[cfg(test)]
    pub(in crate::store) fn after_invite_key_for_test(hook: Box<dyn FnOnce()>) {
        AFTER_INVITE_KEY.with(|slot| assert!(slot.replace(Some(hook)).is_none()));
    }
    #[cfg(test)]
    pub(in crate::store) fn after_invite_read_for_test(hook: Box<dyn FnOnce()>) {
        AFTER_INVITE_READ.with(|slot| assert!(slot.replace(Some(hook)).is_none()));
    }

    /// Pause the authenticated warm request before covering any reservation.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_join_preparation_hook_for_test<U>(
        hook: impl FnOnce(&RequestCancellation) + 'static,
        run: impl FnOnce() -> U,
    ) -> U {
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                AFTER_JOIN_PREPARATION.with(|slot| drop(slot.borrow_mut().take()));
            }
        }
        assert!(AFTER_JOIN_PREPARATION.with(|slot| slot.replace(Some(Box::new(hook))).is_none()));
        let _clear = Clear;
        run()
    }

    /// Private owning native call-through. The route commitment is produced by
    /// the actual Runtime's transport reservation, never supplied by the UI.
    /// Returned hash/expiry are unsigned historical DATA, not a Saved invite.
    pub(in crate::store) fn prepare_native_invite_intent_data(
        &mut self,
        layout: &V2CurrentLayoutStore,
        request: V2FounderInviteRequestData,
        routing_plan: &[u8],
        keys: &mut NativeFounderKeys,
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<([u8; 32], u64), AppError> {
        keys.preflight(&self.origin)?;
        if routing_plan.is_empty() || routing_plan.len() > 1024 {
            return Err(refused()); // before hash/copy/draw
        }
        let route = catcoms_replication::chat::join_bindings::JoinPayloadKindData::RoutingPlan
            .commitment_data(routing_plan)
            .map_err(|_| refused())?;
        if route != request.public_routing_plan
            || request.token == [0; 32]
            || request.public_routing_plan == [0; 32]
            || request.lifetime_ms == 0
            || request.lifetime_ms > MAX_FOUNDER_INVITE_LIFETIME_MS
        {
            return Err(refused());
        }
        let store = layout.checked_store()?;
        // Reject an unsupported family before minting a member verifier or
        // excluding founder Create. This cached filter grants no permission;
        // the actual held4 proof still runs below on every preparation/retry.
        if !store
            .current_layout_policy
            .as_ref()
            .and_then(|p| p.native_registry.as_ref())
            .is_some_and(|handler| handler.is_governed())
        {
            return Err(refused());
        }
        self.ensure_member_lane(layout)?;
        let parent = self
            .governed_add
            .as_ref()
            .and_then(|add| add.installed)
            .map(|(head, _)| head);
        if self.invite.as_ref().is_some_and(|p| {
            p.journal.parent_data() == parent
                && (p.request != request || p.routing_plan != routing_plan)
        }) {
            return Err(refused());
        }
        let mut governed = self
            .governed_add
            .as_deref_mut()
            .filter(|add| add.installed.is_some());
        let member = self.member.as_mut().ok_or_else(refused)?;
        {
            let owner = self.owner.borrow_current()?;
            member.require_invite_parent(store, &owner, governed.as_deref_mut())?;
        }
        if self
            .invite
            .as_ref()
            .is_none_or(|p| p.journal.parent_data() != parent)
        {
            let pool = &store
                .archive_bootstrap_policy
                .as_ref()
                .ok_or_else(refused)?
                .pending
                .pool;
            let fee = pool.try_reserve(INVITE_BYTES)?;
            fee.validate(pool, INVITE_BYTES)?;
            self.invite = Some(Box::new(PendingInvite {
                request,
                routing_plan: routing_plan.to_vec(),
                original: None,
                signing: InviteSigningJournal::default(),
                journal: InviteIntentJournal::for_parent(parent),
                fee,
            }));
        }
        let p = self.invite.as_mut().ok_or_else(refused)?;
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or_else(refused)?
            .pending
            .pool;
        p.fee.validate(pool, INVITE_BYTES)?;
        // Mandatory exact durable lookup precedes ANY new Clock/RNG draw.
        // A saved unsigned intent is DATA only: it never adopts a cold signer.
        let hit = {
            let owner = self.owner.borrow_current()?;
            member.with_invite_parent(store, &owner, governed.as_deref_mut(), |guard, _| {
                keys.preflight(&self.origin)?;
                p.journal.lookup(guard, request, routing_plan)
            })?
        };
        if let Some(result) = hit {
            keys.preflight(&self.origin)?;
            return Ok(result);
        }
        // This is outside every Current/Core writer. A late refusal leaves the
        // SAME original in this host before the RuntimeLoan is restored.
        let selected = parent
            .map(|_| member.selected_invite_verifier())
            .transpose()?;
        self.owner.prepare_invite_data(
            store,
            request,
            &keys.original,
            &mut p.original,
            selected,
        )?;
        let PendingInvite {
            original, journal, ..
        } = p.as_mut();
        let (_, bytes) = original
            .as_ref()
            .ok_or_else(refused)?
            .unsigned_data()
            .map_err(AppError::from)?;
        journal.prepare_data(store, request, routing_plan, bytes, rng)?;
        let owner = self.owner.borrow_current()?;
        let result = member.with_invite_parent(store, &owner, governed, |guard, _| {
            keys.preflight(&self.origin)?;
            journal.cover(guard, request, routing_plan, bytes)
        })?;
        keys.preflight(&self.origin)?;
        Ok(result)
    }

    /// The exact-request lookup and signature coverage share one RuntimeLoan.
    pub(in crate::store) fn save_native_invite_data(
        &mut self,
        layout: &V2CurrentLayoutStore,
        request: V2FounderInviteRequestData,
        routing_plan: &[u8],
        keys: &mut NativeFounderKeys,
        rng: &mut impl catcoms_rt::CryptoRngCore,
        negative: &RequestCancellation,
    ) -> Result<NativeTextSavedInvite, AppError> {
        self.prepare_native_invite_intent_data(layout, request, routing_plan, keys, rng)?;
        self.cover_native_invite_signature(layout, keys, rng, negative)
    }

    /// Independently inspect the files using the real current owner. This
    /// does not initialize the Host's member lane, intent or signing state.
    pub(in crate::store) fn inspect_native_invite_data(
        &mut self,
        layout: &V2CurrentLayoutStore,
        request: V2FounderInviteRequestData,
        routing_plan: &[u8],
        keys: &NativeFounderKeys,
        negative: &RequestCancellation,
    ) -> Result<NativeTextInviteRecovery, AppError> {
        self.read_native_invite(layout, keys, negative, |read, genesis| {
            read.authenticate(request, routing_plan, genesis)
        })
        .map(|(_, status)| status)
    }

    /// Match the exact received invitation to the actual persisted signed
    /// original. This is a negative gate before a separate Add transaction.
    pub(in crate::store) fn require_received_join_request(
        &mut self,
        layout: &V2CurrentLayoutStore,
        packet: &catcoms_sync::V2JoinRequestPacketData<'_>,
        routing_plan: &[u8],
        keys: &NativeFounderKeys,
        negative: &RequestCancellation,
    ) -> Result<(), AppError> {
        // The standalone negative gate retires its read before package
        // verification. Reservation below instead keeps that exact read.
        drop(self.read_received_join_invite(layout, packet, routing_plan, keys, negative)?);
        self.require_join_package(layout, packet, keys, negative)
    }

    fn read_received_join_invite<'a>(
        &mut self,
        layout: &'a V2CurrentLayoutStore,
        packet: &catcoms_sync::V2JoinRequestPacketData<'_>,
        routing_plan: &[u8],
        keys: &NativeFounderKeys,
        negative: &RequestCancellation,
    ) -> Result<InviteRecoveryRead<'a>, AppError> {
        self.read_native_invite(layout, keys, negative, |read, genesis| {
            read.require_received_invite(packet.founder_add_data().invite, routing_plan, genesis)
        })
        .map(|(read, ())| read)
    }

    fn require_join_package(
        &mut self,
        layout: &V2CurrentLayoutStore,
        packet: &catcoms_sync::V2JoinRequestPacketData<'_>,
        keys: &NativeFounderKeys,
        negative: &RequestCancellation,
    ) -> Result<(), AppError> {
        self.require_member_quiescent_for_add(layout)?;
        let store = layout.checked_store()?;
        let (limits, _package_fee) = pay_join_package_verification(store)?;
        if negative.is_cancelled() {
            return Err(refused());
        }
        keys.preflight(&self.origin)?;
        let selected = self
            .governed_add
            .as_ref()
            .filter(|add| add.installed.is_some())
            .map(|_| {
                self.member
                    .as_ref()
                    .ok_or_else(refused)?
                    .governed_add_replay()
            })
            .transpose()?;
        self.owner.preflight_add_package_data(
            store,
            packet.founder_add_data(),
            limits,
            selected,
        )?;
        if negative.is_cancelled() {
            return Err(refused());
        }
        keys.preflight(&self.origin)
    }

    /// Retain one exact warm request before any file creation. A late refusal
    /// leaves the same paid writer on this original runtime for exact retry.
    /// This covers the reservation only. It does not enter the SDK.
    pub(super) fn reserve_governed_add(
        &mut self,
        layout: &V2CurrentLayoutStore,
        packet: &catcoms_sync::V2JoinRequestPacketData<'_>,
        routing_plan: &[u8],
        keys: &NativeFounderKeys,
        rng: &mut impl catcoms_rt::CryptoRngCore,
        negative: &RequestCancellation,
    ) -> Result<(), AppError> {
        let store = layout.checked_store()?;
        let starts = self
            .governed_add
            .as_ref()
            .is_none_or(|pending| pending.installed.is_some() && !pending.matches_request(packet));
        let original_invite = if starts {
            let read =
                self.read_received_join_invite(layout, packet, routing_plan, keys, negative)?;
            self.require_join_package(layout, packet, keys, negative)?;
            #[cfg(test)]
            if let Some(hook) = AFTER_JOIN_INVITE_PREFLIGHT.with(|slot| slot.borrow_mut().take()) {
                hook();
            }
            Some(read)
        } else {
            None
        };
        let require_live = || {
            if negative.is_cancelled() {
                return Err(refused());
            }
            keys.preflight(&self.origin)
        };
        require_live()?;
        self.require_member_quiescent_for_add(layout)?;
        self.member
            .as_ref()
            .ok_or_else(refused)?
            .require_quiescent_for_add()?;
        let owner = self.owner.borrow_current()?;
        if starts {
            let (parent, installed) = if let Some(previous) = &self.governed_add {
                let verifier = self
                    .member
                    .as_ref()
                    .ok_or_else(refused)?
                    .selected_invite_verifier()?;
                let fetch_verifier = self.owner.governed_fetch_verifier(store, verifier)?;
                (
                    previous.parent.clone(),
                    Some((previous.installed.ok_or_else(refused)?, fetch_verifier)),
                )
            } else {
                let mut parent = PreparedV2TextParentCapture::prepare(store, owner.source())?;
                let resources = parent.resources().clone();
                store.with_v2_text_current(&owner, |admission| {
                    let guard = store.lock_v2_text_governed_invite_group(admission, &resources)?;
                    parent.capture(&guard)?.genesis_member_anchor_data(&guard)?;
                    require_live()
                })?;
                (std::sync::Arc::new(parent), None)
            };
            let original =
                PendingGovernedAdd::prepare(store, &owner, parent, packet, rng, installed)?;
            self.governed_add = Some(Box::new(original));
            #[cfg(feature = "native-chat-test-hooks")]
            if let Some(hook) = AFTER_JOIN_PREPARATION.with(|slot| slot.borrow_mut().take()) {
                hook(negative);
            }
        }
        self.governed_add
            .as_ref()
            .ok_or_else(refused)?
            .require_request(store, packet)?;
        let p = self.governed_add.as_mut().ok_or_else(refused)?;
        let parent = p.fence.later_parent_data();
        let resources = p.parent.resources().clone();
        let mut read = if let Some(read) = original_invite {
            // Reuse the exact paid signed invite. Cover checks the held
            // parent and the two surrounding checks still prove these
            // original files under that same Current guard.
            if read.parent_data() != parent {
                return Err(refused());
            }
            read
        } else {
            // A retry of an already prepared reservation still reads
            // the invite from that transaction's original parent.
            let mut read = InviteRecoveryRead::prepare(store, parent)?;
            let selected = p.parent.selected_data().ok_or_else(refused)?;
            store.with_v2_text_current(&owner, |admission| {
                let guard = store.lock_v2_text_governed_invite_group(admission, &resources)?;
                p.fence.require_parent_current(&guard, selected)?;
                require_live()?;
                read.capture(&guard)
            })?;
            read.require_received_invite(
                packet.founder_add_data().invite,
                routing_plan,
                owner.source().data(),
            )?;
            read
        };
        self.require_member_quiescent_for_add(layout)?;
        let p = self.governed_add.as_mut().ok_or_else(refused)?;
        let selected = p.parent.selected_data().ok_or_else(refused)?;
        store.with_v2_text_current(&owner, |admission| {
            let guard = store.lock_v2_text_governed_invite_group(admission, &resources)?;
            read.require_current(&guard)?;
            require_live()?;
            p.fence.cover(&guard, selected)?;
            read.require_current(&guard)?;
            require_live()
        })?;
        require_live()
    }

    fn read_native_invite<'a, U>(
        &mut self,
        layout: &'a V2CurrentLayoutStore,
        keys: &NativeFounderKeys,
        negative: &RequestCancellation,
        inspect: impl FnOnce(&InviteRecoveryRead<'_>, V2GenesisSeedData<'_>) -> Result<U, AppError>,
    ) -> Result<(InviteRecoveryRead<'a>, U), AppError> {
        let require_live = || {
            if negative.is_cancelled() {
                return Err(refused());
            }
            keys.preflight(&self.origin)
        };
        require_live()?;
        let store = layout.checked_store()?;
        let owner = self.owner.borrow_current()?;
        if let Some(governed) = self
            .governed_add
            .as_deref_mut()
            .filter(|add| add.installed.is_some())
        {
            let parent = governed.installed.ok_or_else(refused)?.0;
            let mut read = InviteRecoveryRead::prepare(store, Some(parent))?;
            let member = self.member.as_mut().ok_or_else(refused)?;
            // Inspect only the paid bytes captured under this exact selected
            // parent. One Current guard covers both reads of the original
            // files, and the wrapper rechecks the selected Head at return.
            let status = member.with_invite_parent(store, &owner, Some(governed), |guard, _| {
                require_live()?;
                read.capture(guard)?;
                let status = inspect(&read, owner.source().data())?;
                #[cfg(test)]
                if let Some(hook) = AFTER_INVITE_READ.with(|slot| slot.borrow_mut().take()) {
                    hook();
                }
                read.require_current(guard)?;
                require_live()?;
                Ok(status)
            })?;
            require_live()?;
            return Ok((read, status));
        }
        let mut read = InviteRecoveryRead::prepare(store, None)?;
        let mut capture = PreparedV2TextParentCapture::prepare(store, owner.source())?;
        let resources = capture.resources().clone();
        store.with_v2_text_current(&owner, |admission| {
            let guard = store.lock_v2_text_current_group(admission, &resources)?;
            guard.require_governed_native_invite_parent()?;
            capture.capture(&guard)?;
            let selected = capture.selected_data().ok_or_else(refused)?;
            selected.genesis_member_anchor_data(&guard)?;
            require_live()?;
            read.capture(&guard)
        })?;
        let status = inspect(&read, owner.source().data())?;
        #[cfg(test)]
        if let Some(hook) = AFTER_INVITE_READ.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
        store.with_v2_text_current(&owner, |admission| {
            let guard = store.lock_v2_text_current_group(admission, &resources)?;
            guard.require_governed_native_invite_parent()?;
            let selected = capture.selected_data().ok_or_else(refused)?;
            selected.genesis_member_anchor_data(&guard)?;
            guard.require_governed_native_invite_parent()?;
            read.require_current(&guard)?;
            require_live()
        })?;
        require_live()?;
        Ok((read, status))
    }

    fn cover_native_invite_signature(
        &mut self,
        layout: &V2CurrentLayoutStore,
        keys: &mut NativeFounderKeys,
        rng: &mut impl catcoms_rt::CryptoRngCore,
        negative: &RequestCancellation,
    ) -> Result<NativeTextSavedInvite, AppError> {
        let origin = &self.origin;
        let owned = &self.owner;
        let require_live = |keys: &NativeFounderKeys| {
            if negative.is_cancelled() {
                return Err(refused());
            }
            keys.preflight(origin)
        };
        require_live(keys)?;
        let store = layout.checked_store()?;
        let p = self.invite.as_mut().ok_or_else(refused)?;
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or_else(refused)?
            .pending
            .pool;
        p.fee.validate(pool, INVITE_BYTES)?;
        let original = p.original.as_mut().ok_or_else(refused)?;
        let owner = owned.borrow_current()?;
        let member = self.member.as_mut().ok_or_else(refused)?;
        let mut governed = self
            .governed_add
            .as_deref_mut()
            .filter(|add| add.installed.is_some());
        let parent = governed
            .as_ref()
            .and_then(|add| add.installed)
            .map(|(head, _)| head);
        if p.journal.parent_data() != parent {
            return Err(refused());
        }
        if original.raw_signature_data().is_err() {
            let selected = parent
                .map(|_| member.selected_invite_verifier())
                .transpose()?;
            owned.preflight_invite_signing(store, original, selected)?;
            p.signing.prepare_attempt(&p.journal, store, rng)?;
            member.with_invite_parent(store, &owner, governed.as_deref_mut(), |guard, _| {
                require_live(keys)?;
                p.signing.cover_attempt(&mut p.journal, guard)
            })?;
            // The marker's covering IO and its late Current checks must
            // complete before the key cut. Drain a partial End outside the
            // writers and before another RuntimeLoan can retry this original.
            let mut ends = NativeChatKeyEnds::new();
            member.with_invite_parent(
                store,
                &owner,
                governed.as_deref_mut(),
                |guard, selected| {
                    p.signing.require_attempt(&mut p.journal, guard)?;
                    require_live(keys)?;
                    owned.sign_invite(store, original, keys.invite_cut(), &mut ends, selected)
                },
            )?;
            drop(ends);
            #[cfg(test)]
            if let Some(hook) = AFTER_INVITE_KEY.with(|slot| slot.borrow_mut().take()) {
                hook();
            }
        }
        original.materialize_data().map_err(AppError::from)?;
        let signed = original.signed_data().map_err(AppError::from)?;
        p.signing.prepare_raw(
            &p.journal,
            store,
            original.raw_signature_data().map_err(AppError::from)?,
            rng,
        )?;
        // Pay and assemble outside writers. A packet assembly refusal must
        // still let this pass cover the exact raw already returned by Sync.
        let result = original
            .policy_bytes_data()
            .map_err(AppError::from)
            .and_then(|policy| {
                PreparedNativeTextInvitePacket::prepare(pool, signed, policy, &p.routing_plan)
            });
        member.with_invite_parent(store, &owner, governed, |guard, _| {
            require_live(keys)?;
            p.signing.cover_raw(&mut p.journal, guard)
        })?;
        require_live(keys)?;
        result.map(PreparedNativeTextInvitePacket::into_saved)
    }
}
