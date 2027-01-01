//! Fetch and apply the exact next governing change on an existing joined row.
catcoms_rt::redacted_debug! {
    NativeTextJoinedGoverningExchange;
    NativeTextJoinedGoverningResponse;
    NativeTextJoinedGoverningProvider;
    NativeTextJoinedGoverningIncoming;
}

use super::dependencies::{ReplyPayment, ScopeAuthority};
use super::history_discovery::HistoryContactScope;
use super::*;
use crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL;
use catcoms_net::{NativeChatGoverningExchange, NativeChatMemberDependencyObservation};
use catcoms_rt::{
    RequestAuthority, Responder, TransportError, TransportEvent, CHAT_V2_GOVERNING_KIND,
    CHAT_V2_GOVERNING_REQUEST_MAX_BYTES, CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES,
};
use catcoms_sync::V2MemberAddRequestData;

const FRAME_FEE: usize =
    4 * (CHAT_V2_GOVERNING_REQUEST_MAX_BYTES + CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES) + 4096;

pub struct NativeTextJoinedGoverningExchange {
    only_founder_route: bool,
    exchange: NativeChatGoverningExchange,
    proof: catcoms_sync::V2MemberAddRequestData,
    selection: NativeTextJoinedRowSelection,
    signal: RequestCancellation,
    invocation: watch::Sender<bool>,
    end: retirement::PreparationEnd,
}

/// Nonwaiting route observation for one original joined row. It cannot keep
/// a row, node or mesh alive and never establishes authority to send.
pub struct NativeTextJoinedGoverningPollObservation<R: CryptoRngCore> {
    row: Weak<JoinedRowSelection>,
    mounted: Weak<MountedJoin<R>>,
    tcp: Weak<join_tcp::Transport>,
}

impl<R: CryptoRngCore> std::fmt::Debug for NativeTextJoinedGoverningPollObservation<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextJoinedGoverningPollObservation")
            .finish_non_exhaustive()
    }
}

impl<R: CryptoRngCore> NativeTextJoinedGoverningPollObservation<R> {
    /// Defer one autonomous poll when there is no approved helper and the
    /// original founder route is absent. Supply the original installed
    /// worker's cancellation. A busy or replaced owner is unknown.
    pub fn can_defer(&self, caller: &RequestCancellation) -> bool {
        let Some(original) = self.row.upgrade() else {
            return false;
        };
        let row = NativeTextJoinedRowSelection { original };
        let current = || !caller.is_cancelled() && row.is_current_cached();
        if !current() {
            return false;
        }
        let absent = match cached_founder_contact(&self.mounted, &row) {
            Some(None) => true,
            Some(Some(peer)) => self
                .tcp
                .upgrade()
                .and_then(|tcp| tcp.capture_member_dependencies().ok())
                .is_some_and(|lane| lane.knows_peer_disconnected(peer)),
            None => false,
        };
        absent
            && row
                .original
                .governing_peers
                .try_lock()
                .is_ok_and(|peers| peers.iter().all(Option::is_none))
            && current()
    }
}

fn cached_founder_contact<R: CryptoRngCore>(
    mounted: &Weak<MountedJoin<R>>,
    selection: &NativeTextJoinedRowSelection,
) -> Option<Option<PeerId>> {
    let mounted = mounted.upgrade()?;
    let slot = mounted.try_lock().ok()?;
    let runtime = slot
        .as_ref()
        .filter(|runtime| runtime.matches_selection(selection))?;
    Some(runtime.founder_contact.get().copied())
}

pub struct NativeTextJoinedGoverningResponse {
    frame: bytes::Bytes,
    parent: (OwnerHeaderId, u64),
    selection: NativeTextJoinedRowSelection,
    original: NativeChatMemberDependencyObservation,
    signal: RequestCancellation,
    _invocation: watch::Sender<bool>,
    _end: retirement::PreparationEnd,
}

pub struct NativeTextJoinedGoverningProvider {
    requests: catcoms_net::NativeChatJoinRequests,
    row: NativeTextJoinedRowSelection,
    actor: Weak<join_tcp::Transport>,
    _invocation: watch::Sender<bool>,
}

pub struct NativeTextJoinedGoverningIncoming {
    body: bytes::Bytes,
    responder: Responder,
    row: NativeTextJoinedRowSelection,
    actor: Weak<join_tcp::Transport>,
}

impl NativeTextJoinedGoverningIncoming {
    /// Wait for local admission only while the original responder can
    /// still reply. The returned observer grants no reply authority.
    pub fn cancellation_authority(&self) -> Arc<dyn RequestAuthority> {
        self.responder.cancellation_authority()
    }
}

impl NativeTextJoinedGoverningProvider {
    pub async fn next(&mut self) -> Option<NativeTextJoinedGoverningIncoming> {
        while let Some(TransportEvent::Request {
            proto,
            data,
            responder,
            ..
        }) = self.requests.next().await
        {
            if proto == JOIN_PROTOCOL
                && data.first() == Some(&CHAT_V2_GOVERNING_KIND)
                && data.len() <= CHAT_V2_GOVERNING_REQUEST_MAX_BYTES
            {
                return Some(NativeTextJoinedGoverningIncoming {
                    body: data.slice(1..),
                    responder,
                    row: self.row.clone(),
                    actor: self.actor.clone(),
                });
            }
        }
        None
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
impl NativeTextJoinedGoverningResponse {
    pub(in crate::store::critical_namespaces::native_registry) fn with_truncated_body_for_test<
        T,
    >(
        &mut self,
        check: impl FnOnce(&Self) -> T,
    ) -> T {
        let original = self.frame.clone();
        self.frame = self.frame.slice(..self.frame.len() - 1);
        let result = check(self);
        self.frame = original;
        result
    }
}

impl NativeTextJoinedGoverningExchange {
    /// The pinned founder was the only configured route when checked.
    /// This snapshot is for scheduling. Each poll still checks authority
    /// and keeps ordinary rotation when a helper is available.
    pub fn only_founder_route(&self) -> bool {
        self.only_founder_route
    }

    /// Observe the original connected route to pace later autonomous polls.
    /// The observation owns no request bytes or outbound slot.
    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.exchange.observe_route()
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn connected_peer_for_test(
        &self,
    ) -> PeerId {
        self.exchange.route_data().1
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) async fn send_wrong_proof_for_test(
        self,
    ) -> Result<bytes::Bytes, TransportError> {
        let mut proof = self
            .proof
            .encode()
            .map_err(|_| TransportError::NoResponse)?;
        *proof.last_mut().ok_or(TransportError::NoResponse)? ^= 1;
        self.exchange.request(&proof, self.signal.clone()).await
    }

    pub async fn receive(self) -> Result<NativeTextJoinedGoverningResponse, TransportError> {
        let original = self.exchange.observe_route();
        let bytes = self
            .proof
            .encode()
            .map_err(|_| TransportError::NoResponse)?;
        let frame = self.exchange.request(&bytes, self.signal.clone()).await?;
        if self.signal.is_cancelled() || !original.is_current_cached() {
            return Err(TransportError::Cancelled);
        }
        Ok(NativeTextJoinedGoverningResponse {
            frame,
            parent: self.proof.parent_data(),
            selection: self.selection,
            original,
            signal: self.signal,
            _invocation: self.invocation,
            _end: self.end,
        })
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    pub fn attach_governing_provider(
        self,
        selection: &NativeTextJoinedRowSelection,
        caller: RequestCancellation,
    ) -> Result<NativeTextJoinedGoverningProvider, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let actor = self.original.tcp.clone();
        let ingress = actor
            .upgrade()
            .ok_or(Refusal::Unavailable)?
            .capture_attached_governing()
            .map_err(|_| Refusal::Unavailable)?;
        let (observed, auth, fee) = self.with_member_receiver(selection, &caller, |source| {
            let fee = source
                .metadata
                .reserve_join_node(INGRESS_FEE)
                .map_err(|_| Refusal::Busy)?;
            let (observed, auth) = source.effect_data()?;
            Ok((observed, auth, fee))
        })?;
        let (signal, invocation) = self.dependency_signal(selection, caller, auth, observed);
        let signal = signal.retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        let requests = ingress
            .try_attach(Arc::new(ScopeAuthority(signal)))
            .ok_or(Refusal::Busy)?;
        Ok(NativeTextJoinedGoverningProvider {
            requests,
            row: selection.clone(),
            actor,
            _invocation: invocation,
        })
    }

    pub fn serve_member_governing_request(
        self,
        selection: &NativeTextJoinedRowSelection,
        incoming: NativeTextJoinedGoverningIncoming,
        caller: RequestCancellation,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !selection.same_original(&incoming.row) || !self.original.tcp.ptr_eq(&incoming.actor) {
            return Err(Refusal::Stale);
        }
        let waiting = incoming.responder.cancellation_authority();
        let request =
            V2MemberAddRequestData::decode(&incoming.body).map_err(|_| Refusal::Failed)?;
        let (reply, observed, auth, fee) =
            self.with_member_receiver(selection, &caller, |source| {
                if !waiting.authorized() {
                    return Err(Refusal::Cancelled);
                }
                let fee = source
                    .metadata
                    .reserve_join_node(FRAME_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let reply = match source.warm {
                    Some(original) => original.encode_warm_member_successor(
                        source.store,
                        source.registration,
                        &request,
                    ),
                    None => source
                        .store
                        .encode_recovered_member_successor(source.registration, &request),
                }
                .map_err(|_| Refusal::Failed)?;
                if reply.is_empty() || reply.len() > CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES {
                    return Err(Refusal::Failed);
                }
                let (observed, auth) = source.effect_data()?;
                Ok((reply, observed, auth, fee))
            })?;
        if !waiting.authorized() {
            return Err(Refusal::Cancelled);
        }
        let (signal, invocation) = self.dependency_signal(selection, caller, auth, observed);
        incoming
            .responder
            .try_respond_with_custody(
                bytes::Bytes::from(reply),
                Arc::new(ScopeAuthority(signal)),
                Arc::new(ReplyPayment {
                    _invocation: invocation,
                    _fee: fee,
                }),
            )
            .map_err(|_| Refusal::Cancelled)
    }

    /// Skip one autonomous poll when the exact mounted row has no approved
    /// governing helper and no original founder connection. Passive history
    /// grants are independent. Unknown state takes the usual checked path.
    pub fn observe_governing_poll(
        &self,
        selection: &NativeTextJoinedRowSelection,
    ) -> NativeTextJoinedGoverningPollObservation<R> {
        NativeTextJoinedGoverningPollObservation {
            row: Arc::downgrade(&selection.original),
            mounted: self.mounted.clone(),
            tcp: self.original.tcp.clone(),
        }
    }

    /// Negative-only observation for work that can only use the original
    /// founder's connection. The caller still prepares all positive work
    /// through the fully checked receiver. An unknown connection proceeds.
    pub(super) fn knows_founder_route_is_absent(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        lane: Option<&catcoms_net::NativeChatMemberDependencies>,
    ) -> bool {
        let live =
            || self.original.require_current(caller).is_ok() && selection.is_current_cached();
        if !live() {
            return false;
        }
        let Some(founder) = cached_founder_contact(&self.mounted, selection) else {
            return false;
        };
        founder.is_none_or(|peer| lane.is_some_and(|lane| lane.knows_peer_disconnected(peer)))
            && live()
    }

    pub fn prepare_governing_exchange(
        self,
        selection: &NativeTextJoinedRowSelection,
        caller: RequestCancellation,
    ) -> Result<NativeTextJoinedGoverningExchange, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let lane = self.dependency_lane()?;
        let (exchange, approval, only_founder_route, proof, observed, authentication, fee) =
            self.with_held_registry_receiver(selection, &caller, |source| {
                let replay = source
                    .prefix
                    .selected_member_verifier()
                    .map_err(|_| Refusal::Unavailable)?
                    .replay_data();
                let (exchange, approval, only_founder_route) = selection
                    .governing_connection(&lane, source.founder, replay)
                    .ok_or(Refusal::Unavailable)?;
                let fee = source
                    .metadata
                    .reserve_join_node(FRAME_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let proof = source
                    .node
                    .member_add_request_data(source.prefix)
                    .map_err(|_| Refusal::Unavailable)?;
                let observed = source
                    .node
                    .observe_member_publication(source.prefix)
                    .map_err(|_| Refusal::Unavailable)?;
                let authentication = source
                    .metadata
                    .authentication_negative()
                    .map_err(|_| Refusal::Unavailable)?;
                Ok((
                    exchange,
                    approval,
                    only_founder_route,
                    proof,
                    observed,
                    authentication,
                    fee,
                ))
            })?;
        let caller = match approval {
            Some(approval) => HistoryContactScope::constrain(approval, caller),
            None => caller,
        };
        let (invocation, live) = watch::channel(false);
        let authority = Arc::new(JoinEffect {
            scope: self.original.scope,
            ui: self.original.command.ui.into_effect_negative(),
            authentication,
            invocation: live,
            caller: caller.clone(),
            row: Some(selection.clone()),
        });
        let signal = observed
            .constrain(caller.with_authority(authority))
            .retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        if signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(NativeTextJoinedGoverningExchange {
            only_founder_route,
            exchange,
            proof,
            selection: selection.clone(),
            signal,
            invocation,
            end: self.original.end.ok_or(Refusal::Unavailable)?,
        })
    }

    pub fn apply_governing_response(
        &self,
        selection: &NativeTextJoinedRowSelection,
        response: &NativeTextJoinedGoverningResponse,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(OwnerHeaderId, u64), V2MemberSaveRefusal> {
        self.apply_governing_response_with_removal(selection, response, caller, rng)
            .map(|(selected, _)| selected)
    }

    /// Also report whether this exact applied transition retired the local admission.
    pub fn apply_governing_response_with_removal(
        &self,
        selection: &NativeTextJoinedRowSelection,
        response: &NativeTextJoinedGoverningResponse,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<((OwnerHeaderId, u64), bool), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let require_live = || {
            self.original
                .require_current(caller)
                .map_err(|_| Refusal::Cancelled)?;
            if !selection.same_original(&response.selection) || !selection.is_current_cached() {
                return Err(Refusal::Stale);
            }
            if response.signal.is_cancelled() || !response.original.is_current_cached() {
                return Err(Refusal::Cancelled);
            }
            Ok(())
        };
        require_live()?;
        let mut retired = None;
        let mut retired_row = None;
        let selected = {
            let pending = self
                .original
                .pending
                .upgrade()
                .ok_or(Refusal::Unavailable)?;
            let mut pending = pending.state.try_lock().map_err(|_| Refusal::Busy)?;
            let mounted = self.mounted.upgrade().ok_or(Refusal::Unavailable)?;
            let mut slot = mounted.try_lock().map_err(|_| Refusal::Busy)?;
            let runtime = slot
                .as_mut()
                .filter(|runtime| runtime.matches_selection(selection))
                .ok_or(Refusal::Stale)?;
            let data = runtime.registration_data().ok_or(Refusal::Unavailable)?;
            let node = runtime.node.as_mut().ok_or(Refusal::Unavailable)?;
            let (head, _, epoch) = node
                .selected_join_data()
                .map_err(|_| Refusal::Unavailable)?;
            if node.original_join_data() != data.selected_data() || response.parent != (head, epoch)
            {
                return Err(Refusal::Stale);
            }
            let metadata = self.original.work.as_ref().ok_or(Refusal::Unavailable)?;
            let result = metadata.with_registered_joined_member(
                data,
                runtime.registration.as_deref(),
                selection.original.row,
                |_, store| {
                    let mount = store
                        .member_outbox_mount()
                        .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?;
                    let _fee = mount
                        .pay(crate::store::persistence::v2_member_outbox::MEMBER_OUTBOX_LOOKUP_FEE)
                        .map_err(|_| Refusal::Busy)?;
                    mount
                        .require_context_quiescent(
                            data.member_outbox_context_data()
                                .map_err(|_| Refusal::Unavailable)?
                                .id(),
                        )
                        .map_err(|_| Refusal::Busy)?;
                    if let Some(member) = &runtime.member {
                        member
                            .require_quiescent_for_add()
                            .map_err(|_| Refusal::Busy)?;
                    }
                    require_live()?;
                    let signal = caller.clone().with_authority(Arc::new(ApplyScope {
                        response: response.signal.clone(),
                        original: response.original.clone(),
                    }));
                    let result = if runtime.recovered.is_some() {
                        store.observe_recovered_member_add(node, &response.frame, &signal, rng)
                    } else {
                        pending
                            .io
                            .as_mut()
                            .ok_or(Refusal::Unavailable)?
                            .cover_member_add(store, node, &response.frame, &signal, rng)
                            .map(|transition| (transition, Ok(())))
                    };
                    let classify = |error| match error {
                        AppError::Io(_) => Refusal::Busy,
                        _ => Refusal::Failed,
                    };
                    let (transition, verified) = result.map_err(classify)?;
                    let terminal = transition.terminal_data();
                    retired = Some(transition);
                    verified.map_err(classify)?;
                    mount.require_live(store).map_err(|_| Refusal::Cancelled)?;
                    if let Some(terminal) = terminal {
                        return Ok(terminal);
                    }
                    let (head, _, epoch) = node
                        .selected_join_data()
                        .map_err(|_| Refusal::Unavailable)?;
                    Ok((head, epoch))
                },
            );
            if retired
                .as_ref()
                .is_some_and(|receipt| receipt.terminal_data().is_some())
            {
                selection.close_original_cached();
                retired_row = Some((runtime.member.take(), runtime.node.take()));
            }
            result
        };
        let evicted = retired_row.is_some();
        drop(retired_row);
        drop(retired);
        if evicted {
            return selected.map(|head| (head, true));
        }
        self.original
            .require_current(caller)
            .map_err(|_| Refusal::Cancelled)?;
        selected.map(|head| (head, false))
    }
}

struct ApplyScope {
    response: RequestCancellation,
    original: NativeChatMemberDependencyObservation,
}

impl std::fmt::Debug for ApplyScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeTextJoinedGoverningApplyScope")
    }
}

#[async_trait::async_trait]
impl RequestAuthority for ApplyScope {
    fn authorized(&self) -> bool {
        !self.response.is_cancelled() && self.original.is_current_cached()
    }

    async fn revoked(&self) {
        let mut response = self.response.clone();
        tokio::select! {
            _ = response.cancelled() => {},
            _ = self.original.revoked() => {},
        }
    }
}
