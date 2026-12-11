//! The connected founder responder keeps the original native negatives
//! through queued reply admission and pays for the lower transport copies.
use super::*;
use crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL;
use catcoms_net::{NativeChatPendingRequest, NATIVE_CHAT_GOVERNING_BATCH};
use catcoms_rt::{
    NativeChatKeyCurrentCheck, NativeChatKeyPurpose, ProtocolId, RequestAuthority, Responder,
    TransportEvent, CHAT_V2_GOVERNING_KIND, CHAT_V2_GOVERNING_REQUEST_MAX_BYTES,
    CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES, CHAT_V2_JOIN_KIND, CHAT_V2_JOIN_REQUEST_MAX_BYTES,
    CHAT_V2_JOIN_RESPONSE_MAX_BYTES,
};
use catcoms_sync::V2MemberAddRequestData;
use tokio::sync::watch;

struct JoinAuthority {
    mount: Arc<Scope>,
    source: Arc<NativeChatKeyCurrentCheck>,
    caller: RequestCancellation,
    waiting: Option<Arc<dyn RequestAuthority>>,
}

#[cfg(feature = "native-chat-test-hooks")]
type JoinDeliveryHook = Box<dyn FnOnce(&[u8], &RequestCancellation)>;

#[cfg(feature = "native-chat-test-hooks")]
thread_local! {
    static JOIN_DELIVERY_HOOK: std::cell::RefCell<Option<JoinDeliveryHook>> = const { std::cell::RefCell::new(None) };
}

struct GoverningReplyWait([Option<Arc<dyn RequestAuthority>>; NATIVE_CHAT_GOVERNING_BATCH]);

impl std::fmt::Debug for GoverningReplyWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GoverningReplyWait")
    }
}

#[async_trait::async_trait]
impl RequestAuthority for GoverningReplyWait {
    fn authorized(&self) -> bool {
        self.0.iter().flatten().any(|waiter| waiter.authorized())
    }

    async fn revoked(&self) {
        // Each lower responder retires permanently. The batch remains
        // live while even one original paid responder can still receive.
        for waiter in self.0.iter().flatten() {
            waiter.revoked().await;
        }
    }
}

pub(super) fn constrain_founder_transport(
    mount: Arc<Scope>,
    source: NativeChatKeyCurrentCheck,
    caller: RequestCancellation,
    invocation: Option<watch::Receiver<bool>>,
) -> RequestCancellation {
    let signal = invocation.map_or_else(
        || caller.clone(),
        |live| RequestCancellation::new(live, caller.keepalive()),
    );
    signal.with_authority(Arc::new(JoinAuthority {
        mount,
        source: Arc::new(source),
        caller,
        waiting: None,
    }))
}

impl std::fmt::Debug for JoinAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJoinAuthority")
            .finish_non_exhaustive()
    }
}

#[async_trait::async_trait]
impl RequestAuthority for JoinAuthority {
    fn authorized(&self) -> bool {
        self.mount.is_open()
            && self.source.is_current()
            && !self.caller.is_cancelled()
            && self
                .waiting
                .as_ref()
                .is_none_or(|waiting| waiting.authorized())
    }

    async fn revoked(&self) {
        if !self.authorized() {
            return;
        }
        let mut caller = self.caller.clone();
        tokio::select! {
            _ = self.source.wait_for_retirement() => {},
            _ = caller.cancelled() => {},
            _ = async {
                if let Some(waiting) = &self.waiting {
                    waiting.revoked().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
        }
    }
}

struct JoinPayment {
    _fee: CatalogReadReservation,
}

impl std::fmt::Debug for JoinPayment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJoinPayment").finish_non_exhaustive()
    }
}

impl<R: CryptoRngCore> NativeTextMemberPreparation<catcoms_net::MeshService, R> {
    /// Attach one paid receiver to the exact retained founder's native mesh.
    /// The receiver grants no member operation. Every request must separately
    /// capture the same installed row and original UI generation before work.
    pub fn open_connected_join_requests(
        self,
        caller: RequestCancellation,
    ) -> Result<catcoms_net::NativeChatJoinRequests, V2MemberSaveRefusal> {
        let ingress = self.row.original.join_ingress.clone();
        self.open_connected_requests(ingress, NativeChatKeyPurpose::JoinWelcome, caller)
    }

    pub fn open_connected_governing_requests(
        self,
        caller: RequestCancellation,
    ) -> Result<catcoms_net::NativeChatJoinRequests, V2MemberSaveRefusal> {
        let ingress = self.row.original.governing_ingress.clone();
        self.open_connected_requests(ingress, NativeChatKeyPurpose::GoverningHeader, caller)
    }

    /// Attach the exact installed founder's ingress. The desktop retries
    /// contention while an existing authorized subscriber keeps its lane.
    pub fn attach_founder_requests_checked(
        self,
        purpose: NativeChatKeyPurpose,
        caller: RequestCancellation,
    ) -> Result<catcoms_net::NativeChatJoinRequests, catcoms_net::NativeChatIngressAttachRefusal>
    where
        R: Send + 'static,
    {
        use catcoms_net::NativeChatIngressAttachRefusal as Attach;
        let ingress = match purpose {
            NativeChatKeyPurpose::JoinWelcome => self.row.original.join_ingress.clone(),
            NativeChatKeyPurpose::GoverningHeader => self.row.original.governing_ingress.clone(),
            _ => return Err(Attach::Closed),
        };
        let (ingress, authority) = self
            .prepare_connected_requests(ingress, purpose, caller)
            .map_err(|error| match error {
                V2MemberSaveRefusal::Busy => Attach::Contended,
                V2MemberSaveRefusal::Cancelled => Attach::Revoked,
                _ => Attach::Closed,
            })?;
        if purpose == NativeChatKeyPurpose::GoverningHeader {
            let original = self.row.clone();
            ingress.try_attach_governing_checked(authority, move |protocol, wire| {
                original.is_at_cached_governing_tip(protocol, wire)
            })
        } else {
            ingress.try_attach_checked(authority)
        }
    }

    fn open_connected_requests(
        self,
        ingress: Option<catcoms_net::NativeChatJoinIngress>,
        purpose: NativeChatKeyPurpose,
        caller: RequestCancellation,
    ) -> Result<catcoms_net::NativeChatJoinRequests, V2MemberSaveRefusal> {
        let (ingress, authority) = self.prepare_connected_requests(ingress, purpose, caller)?;
        ingress
            .try_attach(authority)
            .ok_or(V2MemberSaveRefusal::Busy)
    }

    fn prepare_connected_requests(
        &self,
        ingress: Option<catcoms_net::NativeChatJoinIngress>,
        purpose: NativeChatKeyPurpose,
        caller: RequestCancellation,
    ) -> Result<(catcoms_net::NativeChatJoinIngress, Arc<JoinAuthority>), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Error;
        let fee = self
            .budget
            .metadata
            .pool
            .try_reserve(4096)
            .map_err(|_| Error::Busy)?;
        let (_, source) = self.prepare_using_issuer(|owner, command| {
            owner
                .prepare_cut(command, purpose)
                .map(|cut| cut.observe_current())
                .map_err(|_| refused())
        })?;
        let ingress = ingress.ok_or(Error::Unavailable)?;
        let authority = Arc::new(JoinAuthority {
            mount: self.scope.clone(),
            source: Arc::new(source),
            caller: caller.retain_custody(Arc::new(JoinPayment { _fee: fee })),
            waiting: None,
        });
        if !authority.authorized() {
            return Err(Error::Cancelled);
        }
        Ok((ingress, authority))
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextMemberPreparation<T, R> {
    /// Pause the real warm response after retaining its exact bytes but
    /// before checking whether the original lower responder is still live.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn with_join_delivery_hook_for_test<U>(
        hook: impl FnOnce(&[u8], &RequestCancellation) + 'static,
        run: impl FnOnce() -> U,
    ) -> U {
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                JOIN_DELIVERY_HOOK.with(|slot| drop(slot.borrow_mut().take()));
            }
        }
        assert!(JOIN_DELIVERY_HOOK.with(|slot| slot.replace(Some(Box::new(hook))).is_none()));
        let _clear = Clear;
        run()
    }

    /// True when the current warm founder cannot answer a governing poll
    /// because its runtime has no installed Head. Call under the admitted
    /// row turn. This can only omit a reply. An unavailable observation
    /// leaves the normal checked response path in charge.
    pub fn can_omit_governing_reply(&self) -> bool {
        self.require_current().is_ok() && self.row.lacks_installed_governing_head()
    }

    /// Serve an immediate Add from the mounted founder's warm or recovered
    /// archive on the same native request and with the same row lifetime.
    pub fn serve_connected_governing_request(
        self,
        proto: ProtocolId,
        wire: &[u8],
        responder: Responder,
        caller: RequestCancellation,
    ) -> Result<(), V2MemberSaveRefusal> {
        self.serve_connected_governing_requests(
            proto,
            wire,
            responder,
            [const { None }; NATIVE_CHAT_GOVERNING_BATCH - 1],
            caller,
        )
        .map(|_| ())
    }

    /// Share one freshly checked archive read for a bounded batch of
    /// original responders that submitted the identical governing request.
    /// Each extra request keeps its pending position through admission
    /// and independently pays for its own lower handoff.
    pub fn serve_connected_governing_requests(
        self,
        proto: ProtocolId,
        wire: &[u8],
        responder: Responder,
        extra: [Option<NativeChatPendingRequest>; NATIVE_CHAT_GOVERNING_BATCH - 1],
        caller: RequestCancellation,
    ) -> Result<usize, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Error;
        if proto != JOIN_PROTOCOL || wire.len() > CHAT_V2_GOVERNING_REQUEST_MAX_BYTES {
            return Err(Error::Failed);
        }
        let body = wire
            .strip_prefix(&[CHAT_V2_GOVERNING_KIND])
            .ok_or(Error::Failed)?;
        let mut positions = [const { None }; NATIVE_CHAT_GOVERNING_BATCH - 1];
        let mut responders = [const { None }; NATIVE_CHAT_GOVERNING_BATCH];
        responders[0] = Some(responder);
        for ((slot, position), pending) in responders[1..].iter_mut().zip(&mut positions).zip(extra)
        {
            let Some(pending) = pending else { continue };
            let (event, credit) = pending.into_parts();
            *position = Some(credit);
            match event {
                TransportEvent::Request {
                    proto: other,
                    data,
                    responder,
                    ..
                } if proto == other && wire == data.as_ref() => *slot = Some(responder),
                _ => {}
            }
        }
        if caller.is_cancelled() || !responders.iter().flatten().any(Responder::is_current) {
            return Err(Error::Cancelled);
        }
        let request = V2MemberAddRequestData::decode(body).map_err(|_| Error::Failed)?;
        self.require_current()?;
        if self.row.lacks_installed_governing_head() {
            // The admitted warm producer cannot answer until its original
            // Join installs. Return the existing silent failure before IO.
            #[cfg(feature = "native-chat-test-hooks")]
            eprintln!("native warm governing reply skipped before proof: no installed Head");
            return Err(Error::Failed);
        }
        let paid = responders.map(|responder| {
            let responder = responder.filter(Responder::is_current)?;
            let fee = self
                .budget
                .metadata
                .pool
                .try_reserve(4 * CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES + 4096)
                .ok()?;
            Some((responder, Arc::new(JoinPayment { _fee: fee })))
        });
        let Some((_, backing_fee)) = paid.iter().flatten().next() else {
            return Err(Error::Busy);
        };
        let backing_fee = backing_fee.clone();
        let waiting = GoverningReplyWait(paid.each_ref().map(|reply| {
            reply
                .as_ref()
                .map(|(responder, _)| responder.cancellation_authority())
        }));
        let (cell, (keys, source)) = self.prepare_using_issuer(|owner, command| {
            let cut = owner
                .prepare_cut(command, NativeChatKeyPurpose::GoverningHeader)
                .map_err(|_| refused())?;
            Ok((
                NativeFounderKeys::prepare(owner, command)?,
                cut.observe_current(),
            ))
        })?;
        let source = Arc::new(source);
        let mount = self.scope.clone();
        let work = caller.clone().with_authority(Arc::new(JoinAuthority {
            mount: mount.clone(),
            source: source.clone(),
            caller: caller.clone(),
            waiting: Some(Arc::new(waiting)),
        }));
        let mut job = self.finish_prepared((cell, keys))?;
        let frame = job.run_governing_response(&request, &work)?;
        if work.is_cancelled() || frame.len() > CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES {
            return Err(Error::Cancelled);
        }
        let frame = bytes::Bytes::from(frame);
        let authority = Arc::new(JoinAuthority {
            mount,
            source,
            caller,
            waiting: None,
        });
        let mut submitted = 0;
        for (responder, fee) in paid.into_iter().flatten() {
            if responder
                .try_respond_with_custody(frame.clone(), authority.clone(), fee)
                .is_ok()
            {
                submitted += 1;
            }
        }
        // Release the proof's bytes and the runtime loan after all
        // synchronous admissions. The driver owns each accepted copy.
        drop(frame);
        drop(backing_fee);
        drop(job);
        if submitted == 0 {
            return Err(Error::Cancelled);
        }
        Ok(submitted)
    }

    /// Respond to a classified connection event through the original native
    /// founder. Success reports local queue acceptance.
    pub fn serve_connected_join_request(
        self,
        proto: ProtocolId,
        wire: &[u8],
        responder: Responder,
        caller: RequestCancellation,
    ) -> Result<(), V2MemberSaveRefusal> {
        self.serve_connected_join_request_retaining(proto, wire, &mut Some(responder), caller)
            .0
    }

    /// Preserve the original responder only when local preparation is Busy
    /// and the Join job has not started. The caller may resume once with the
    /// same wire bytes and original scope. The first admitted job takes the
    /// responder before any mutation, including its failure paths. The
    /// second result reports that the original warm host holds the exact
    /// authenticated and paid request. This can precede its first write.
    /// It is a scheduling hint only. A new lower responder must authorize
    /// its own effects and bind to the original request independently.
    pub fn serve_connected_join_request_retaining(
        self,
        proto: ProtocolId,
        wire: &[u8],
        pending_reply: &mut Option<Responder>,
        caller: RequestCancellation,
    ) -> (Result<(), V2MemberSaveRefusal>, bool) {
        self.serve_connected_join_observing_membership(
            proto,
            wire,
            pending_reply,
            caller,
            &mut false,
        )
    }

    /// Invalidate the caller's roster if this authenticated operation could have
    /// selected an Add. A lost Welcome has no power to undo that local selection.
    /// The flag conveys no admission or delivery authority.
    pub fn serve_connected_join_observing_membership(
        self,
        proto: ProtocolId,
        wire: &[u8],
        pending_reply: &mut Option<Responder>,
        caller: RequestCancellation,
        roster_dirty: &mut bool,
    ) -> (Result<(), V2MemberSaveRefusal>, bool) {
        let mut retained_request = false;
        let result = self.run_connected_join_request(
            proto,
            wire,
            pending_reply,
            caller,
            &mut retained_request,
            roster_dirty,
        );
        *roster_dirty |= retained_request || result.is_ok();
        if !matches!(result, Err(V2MemberSaveRefusal::Busy)) {
            drop(pending_reply.take());
        }
        (result, retained_request)
    }

    fn run_connected_join_request(
        self,
        proto: ProtocolId,
        wire: &[u8],
        pending_reply: &mut Option<Responder>,
        caller: RequestCancellation,
        retained_request: &mut bool,
        roster_dirty: &mut bool,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Error;
        if proto != JOIN_PROTOCOL || wire.len() > CHAT_V2_JOIN_REQUEST_MAX_BYTES {
            return Err(Error::Failed);
        }
        let body = wire
            .strip_prefix(&[CHAT_V2_JOIN_KIND])
            .ok_or(Error::Failed)?;
        let waiting = pending_reply
            .as_ref()
            .ok_or(Error::Cancelled)?
            .cancellation_authority();
        if caller.is_cancelled() || !waiting.authorized() {
            return Err(Error::Cancelled);
        }
        let fee = self
            .budget
            .metadata
            .pool
            .try_reserve(4 * CHAT_V2_JOIN_RESPONSE_MAX_BYTES + 4096)
            .map_err(|_| Error::Busy)?;
        let packet = (!self.row.original.recovered_founder)
            .then(|| catcoms_sync::V2JoinRequestPacketData::decode(body))
            .transpose()
            .map_err(|_| Error::Failed)?;
        let (keys, [add, header, welcome]) =
            observe_join_stage("prepare keys", || self.prepare_join_keys())?;
        let source = Arc::new(welcome.observe_current());
        let mount = self.scope.clone();
        let work = caller.clone().with_authority(Arc::new(JoinAuthority {
            mount: mount.clone(),
            source: source.clone(),
            caller: caller.clone(),
            waiting: Some(waiting),
        }));
        let job = observe_join_stage("borrow runtime", || self.finish_prepared(keys))?;
        let responder = pending_reply.take().ok_or(Error::Cancelled)?;
        let delivery = observe_join_stage("prepare Welcome", || {
            if let Some(packet) = packet {
                let response =
                    job.run_join_request(&packet, [add, header, welcome], &work, retained_request)?;
                response.encode_delivery_data().map_err(|_| Error::Failed)
            } else {
                job.run_recovered_join_response(body, [add, header, welcome], &work, roster_dirty)
            }
        })?;
        #[cfg(feature = "native-chat-test-hooks")]
        if *retained_request {
            if let Some(hook) = JOIN_DELIVERY_HOOK.with(|slot| slot.borrow_mut().take()) {
                hook(&delivery, &work);
            }
        }
        if work.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if delivery.len() > CHAT_V2_JOIN_RESPONSE_MAX_BYTES {
            return Err(Error::Failed);
        }
        let authority = Arc::new(JoinAuthority {
            mount,
            source,
            caller,
            waiting: None,
        });
        responder
            .try_respond_with_custody(
                bytes::Bytes::from(delivery),
                authority,
                Arc::new(JoinPayment { _fee: fee }),
            )
            .map_err(|_| Error::Cancelled)
    }
}

/// Use the scale fixture's monotonic clock to distinguish work admitted at
/// the founder from time spent on the native row or transport queue.
#[inline]
fn observe_join_stage<T>(
    _stage: &str,
    work: impl FnOnce() -> Result<T, V2MemberSaveRefusal>,
) -> Result<T, V2MemberSaveRefusal> {
    #[cfg(feature = "native-chat-test-hooks")]
    let start = catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock);
    let result = work();
    #[cfg(feature = "native-chat-test-hooks")]
    {
        let end = catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock);
        eprintln!(
            "Chat V2 founder Join {_stage} at {start} ms, took {} ms, {:?}",
            end.saturating_sub(start),
            result.as_ref().map(|_| ())
        );
    }
    result
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextMemberJob<T, R> {
    fn run_governing_response(
        &mut self,
        request: &V2MemberAddRequestData,
        caller: &RequestCancellation,
    ) -> Result<Vec<u8>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Error;
        self.inner.require_current().map_err(|_| Error::Cancelled)?;
        let inner = &mut self.inner;
        let runtime = inner.loan.body.as_mut().ok_or(Error::Unavailable)?;
        let frame = if let Some(founder) = runtime.recovered_founder.as_mut() {
            founder.encode_recovered_member_add(request, caller)
        } else {
            runtime.work.encode_selected_member_add(
                runtime.driver.as_mut().ok_or(Error::Unavailable)?,
                request,
                &inner.keys,
                caller,
            )
        };
        inner.loan.recorded = true;
        inner.require_current().map_err(|_| Error::Cancelled)?;
        frame.map_err(|_| Error::Failed)
    }

    fn run_recovered_join_response(
        mut self,
        request: &[u8],
        cuts: [catcoms_rt::NativeChatPreparedKeyCut; 3],
        caller: &RequestCancellation,
        roster_dirty: &mut bool,
    ) -> Result<Vec<u8>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Error;
        self.inner.require_current().map_err(|_| Error::Cancelled)?;
        let packet =
            catcoms_sync::V2JoinRequestPacketData::decode(request).map_err(|_| Error::Failed)?;
        let inner = &mut self.inner;
        let body = inner.loan.body.as_mut().ok_or(Error::Unavailable)?;
        let founder = body.recovered_founder.as_mut().ok_or(Error::Unavailable)?;
        let response = founder
            .handle_recovered_join(
                &packet,
                (&mut inner.keys, cuts),
                (
                    body.clock.as_deref().ok_or(Error::Unavailable)?,
                    body.rng.as_mut().ok_or(Error::Unavailable)?,
                    body.founder_policy.genesis_seed_budget(),
                ),
                caller,
                roster_dirty,
            )
            .map_err(|_| Error::Failed);
        inner.loan.recorded = true;
        inner.require_current().map_err(|_| Error::Cancelled)?;
        response
    }
}
