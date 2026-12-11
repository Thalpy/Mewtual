//! A covered invitation on the original cold founder's selected parent.
use super::*;
use crate::store::persistence::v2_text::{
    ColdInviteParent, HeldColdFounderAdd, HeldColdFounderGenesis,
};
use crate::store::{
    persistence::RetainedPromotedGenesisSdk, RetainedBootstrapSourceData, ServerStore,
};
use catcoms_replication::chat::V2GeneralPrefixVerifier;
use catcoms_rt::{Clock, CryptoRngCore, NativeChatKeyPurpose};
use catcoms_sync::owner_v2::{PreparedV2FounderRecoveredAdd, PreparedV2FounderRecoveredGenesis};
use catcoms_sync::V2JoinRequestPacketData;

/// One issuing runtime may finish only the files it created. A later opener
/// can reconstruct a complete result or refuse without adopting an attempt.
#[derive(Default)]
pub(in crate::store) struct RecoveredFounderInvite {
    pending: Option<Box<PendingInvite>>,
}

enum RecoveredInviteSdk<'a> {
    First(&'a PreparedV2FounderRecoveredGenesis),
    Governed(&'a mut PreparedV2FounderRecoveredAdd),
}

/// The new command opens the signed invite once and re-proves the same
/// names and contents before each previously unentered key/selector edge.
pub(in crate::store) struct RecoveredJoinInviteCheck<'a> {
    read: InviteRecoveryRead<'a>,
    parent: ColdInviteParent<'a>,
}

impl RecoveredJoinInviteCheck<'_> {
    pub(in crate::store) fn require_current(&mut self) -> Result<(), AppError> {
        self.read.require_current_cold(&self.parent)
    }
}

impl RecoveredFounderInvite {
    pub(in crate::store) fn has_unfinished_cut(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| !pending.signing.finished_covering_raw_cached())
    }
    pub(in crate::store) fn capture_join_invite<'a>(
        parent: ColdInviteParent<'a>,
        source: &RetainedBootstrapSourceData,
        packet: &V2JoinRequestPacketData<'_>,
        route: &[u8],
    ) -> Result<RecoveredJoinInviteCheck<'a>, AppError> {
        let mut read = InviteRecoveryRead::prepare(parent.store(), parent.context_data().0)?;
        read.capture_cold(&parent, false)?;
        read.require_cold_join_invite(route, source.data(), packet.founder_add_data().invite)?;
        read.require_current_cold(&parent)?;
        Ok(RecoveredJoinInviteCheck { read, parent })
    }

    /// Verify a fresh request against the selected founder's exact covered
    /// invitation and the genuine live SDK pair. The caller separately
    /// excludes consumed nonces and owns the future durable Add transaction.
    pub(in crate::store) fn require_join_packet(
        (store, source, governed, sdk): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
            &mut PreparedV2FounderRecoveredAdd,
        ),
        (packet, route): (&V2JoinRequestPacketData<'_>, &[u8]),
        keys: &mut NativeFounderKeys,
        clock: &dyn Clock,
        caller: &RequestCancellation,
    ) -> Result<(), AppError> {
        governed.with_checked_invite_parent(store, source, |parent, verifier, require| {
            if caller.is_cancelled() {
                return Err(refused());
            }
            let request = packet.founder_add_data();
            let mut read = InviteRecoveryRead::prepare(store, parent.context_data().0)?;
            read.capture_cold(parent, false)?;
            read.require_cold_join_invite(route, source.data(), request.invite)?;
            let (limits, _package_fee) = pay_join_package_verification(store)?;
            sdk.preflight_recovered_add_package_data(
                verifier,
                source.data(),
                request,
                clock,
                limits,
            )?;
            let (native, cut, _) = keys.member_entry();
            sdk.bind_native_member_source(verifier, native, cut)
                .map_err(|_| refused())?;
            read.require_current_cold(parent)?;
            require()?;
            if caller.is_cancelled() {
                return Err(refused());
            }
            Ok(())
        })
    }

    pub(in crate::store) fn save(
        &mut self,
        (store, source, governed, sdk): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderAdd,
            &mut PreparedV2FounderRecoveredAdd,
        ),
        (request, route): (V2FounderInviteRequestData, &[u8]),
        keys: &mut NativeFounderKeys,
        runtime: (&dyn Clock, &mut impl CryptoRngCore),
        caller: &RequestCancellation,
    ) -> Result<NativeTextSavedInvite, AppError> {
        governed.with_checked_invite_parent(store, source, |parent, verifier, require| {
            self.save_checked(
                (parent, verifier, source, require),
                RecoveredInviteSdk::Governed(sdk),
                (request, route),
                keys,
                runtime,
                caller,
            )
        })
    }

    pub(in crate::store) fn save_first(
        (invite, store, source): (&mut Self, &ServerStore, &RetainedBootstrapSourceData),
        (genesis, sdk): (&mut HeldColdFounderGenesis, &mut RetainedPromotedGenesisSdk),
        request: (V2FounderInviteRequestData, &[u8]),
        keys: &mut NativeFounderKeys,
        runtime: (&dyn Clock, &mut impl CryptoRngCore),
        caller: &RequestCancellation,
    ) -> Result<NativeTextSavedInvite, AppError> {
        genesis.with_checked_invite_parent(store, source, |parent, verifier, require| {
            let (native, cut, _) = keys.member_entry();
            let sdk = sdk.bind_member(verifier, native, cut)?;
            invite.save_checked(
                (parent, verifier, source, require),
                RecoveredInviteSdk::First(sdk),
                request,
                keys,
                runtime,
                caller,
            )
        })
    }

    pub(in crate::store) fn require_first_join_packet(
        (store, source, genesis, sdk): (
            &ServerStore,
            &RetainedBootstrapSourceData,
            &mut HeldColdFounderGenesis,
            &mut RetainedPromotedGenesisSdk,
        ),
        (packet, route): (&V2JoinRequestPacketData<'_>, &[u8]),
        keys: &mut NativeFounderKeys,
        clock: &dyn Clock,
        caller: &RequestCancellation,
    ) -> Result<(), AppError> {
        genesis.with_checked_invite_parent(store, source, |parent, verifier, require| {
            if caller.is_cancelled() {
                return Err(refused());
            }
            let request = packet.founder_add_data();
            let mut read = InviteRecoveryRead::prepare(store, parent.context_data().0)?;
            read.capture_cold(parent, false)?;
            read.require_cold_join_invite(route, source.data(), request.invite)?;
            let (limits, _fee) = pay_join_package_verification(store)?;
            let (native, cut, _) = keys.member_entry();
            let sdk = sdk.bind_member(verifier, native, cut)?;
            sdk.preflight_first_add_package((verifier, source.data()), request, clock, limits)?;
            read.require_current_cold(parent)?;
            require()?;
            if caller.is_cancelled() {
                return Err(refused());
            }
            Ok(())
        })
    }

    fn save_checked(
        &mut self,
        (parent, verifier, source, require): (
            &ColdInviteParent<'_>,
            &V2GeneralPrefixVerifier,
            &RetainedBootstrapSourceData,
            &mut dyn FnMut() -> Result<(), AppError>,
        ),
        mut sdk: RecoveredInviteSdk<'_>,
        (request, route): (V2FounderInviteRequestData, &[u8]),
        keys: &mut NativeFounderKeys,
        (clock, rng): (&dyn Clock, &mut impl CryptoRngCore),
        caller: &RequestCancellation,
    ) -> Result<NativeTextSavedInvite, AppError> {
        use catcoms_replication::chat::join_bindings::JoinPayloadKindData;

        if caller.is_cancelled()
            || route.is_empty()
            || route.len() > 1024
            || request.token == [0; 32]
            || request.lifetime_ms == 0
            || request.lifetime_ms > MAX_FOUNDER_INVITE_LIFETIME_MS
            || JoinPayloadKindData::RoutingPlan
                .commitment_data(route)
                .map_err(|_| refused())?
                != request.public_routing_plan
        {
            return Err(refused());
        }
        let store = parent.store();
        let native = keys.original.clone();
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or_else(refused)?
            .pending
            .pool;
        {
            let (head, _) = parent.context_data();
            let require_live = |keys: &mut NativeFounderKeys| {
                if caller.is_cancelled() {
                    return Err(refused());
                }
                keys.invite_cut()
                    .preflight(&native, NativeChatKeyPurpose::JoinInvite)
                    .map_err(|_| refused())
            };
            require_live(keys)?;
            if self.pending.is_none() {
                let mut read = InviteRecoveryRead::prepare(store, head)?;
                read.capture_cold(parent, true)?;
                let saved = read.recover_cold(request, route, source.data())?;
                require()?;
                read.require_current_cold(parent)?;
                if let Some(signed) = saved {
                    let cut = keys.invite_cut();
                    let policy = match &sdk {
                        RecoveredInviteSdk::First(sdk) => {
                            sdk.read_first_invite_policy(verifier, source.data(), &native, cut)?
                        }
                        RecoveredInviteSdk::Governed(sdk) => {
                            sdk.read_recovered_invite_policy(verifier, source.data(), &native, cut)?
                        }
                    };
                    let packet =
                        PreparedNativeTextInvitePacket::prepare(pool, &signed, &policy, route)?;
                    require_live(keys)?;
                    read.cover_current_cold(parent)?;
                    require_live(keys)?;
                    return Ok(packet.into_saved());
                }
                self.pending = Some(Box::new(PendingInvite {
                    request,
                    routing_plan: route.to_vec(),
                    original: None,
                    signing: InviteSigningJournal::default(),
                    journal: InviteIntentJournal::for_parent(head),
                    fee: pool.try_reserve(INVITE_BYTES)?,
                }));
            }
            let pending = self.pending.as_deref_mut().ok_or_else(refused)?;
            if pending.request != request
                || pending.routing_plan != route
                || pending.journal.parent_data() != head
            {
                return Err(refused());
            }
            pending.fee.validate(pool, INVITE_BYTES)?;
            let intent = &mut pending.journal;
            intent.bind_cold(parent)?;
            if intent.lookup_bound(store, request, route)?.is_some() && pending.original.is_none() {
                return Err(refused());
            }
            let key = (&native, &*keys.invite_cut());
            let runtime = (clock, &mut *rng);
            match &mut sdk {
                RecoveredInviteSdk::First(sdk) => sdk.prepare_first_invite_data(
                    (verifier, source.data()),
                    request,
                    key,
                    runtime,
                    &mut pending.original,
                )?,
                RecoveredInviteSdk::Governed(sdk) => sdk.prepare_recovered_invite_data(
                    verifier,
                    source.data(),
                    request,
                    key,
                    runtime,
                    &mut pending.original,
                )?,
            }
            let prepared = pending.original.as_mut().ok_or_else(refused)?;
            let (_, bytes) = prepared.unsigned_data()?;
            intent.prepare_data(store, request, route, bytes, rng)?;
            require_live(keys)?;
            require()?;
            intent.bind_cold(parent)?;
            intent.cover_bound(request, route, bytes)?;

            if prepared.raw_signature_data().is_err() {
                pending.signing.prepare_attempt(intent, store, rng)?;
                require_live(keys)?;
                require()?;
                pending.signing.cover_bound_attempt(intent)?;
                require()?;
                pending.signing.require_bound_attempt(intent)?;
                require_live(keys)?;
                let key = keys.invite_entry();
                match &sdk {
                    RecoveredInviteSdk::First(sdk) => {
                        sdk.sign_first_invite_native(verifier, source.data(), prepared, key)?;
                    }
                    RecoveredInviteSdk::Governed(sdk) => {
                        sdk.sign_recovered_invite_native(verifier, source.data(), prepared, key)?;
                    }
                }
            }
            prepared.materialize_data()?;
            pending
                .signing
                .prepare_raw(intent, store, prepared.raw_signature_data()?, rng)?;
            let packet = PreparedNativeTextInvitePacket::prepare(
                pool,
                prepared.signed_data()?,
                prepared.policy_bytes_data()?,
                route,
            );
            require_live(keys)?;
            require()?;
            pending.signing.cover_bound_raw(intent)?;
            require_live(keys)?;
            packet.map(PreparedNativeTextInvitePacket::into_saved)
        }
    }
}
