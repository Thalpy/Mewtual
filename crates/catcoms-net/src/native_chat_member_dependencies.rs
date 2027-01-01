//! Bounded connected dependency requests under the original native mesh and lease.
catcoms_rt::redacted_debug! {
    NativeChatDiscovery;
    NativeChatDiscoveryExchange;
    NativeChatGoverningExchange;
    NativeChatMemberDependencies;
    NativeChatMemberDependencyRequests;
    NativeChatMemberDependencyIncoming;
    NativeChatMemberDependencyExchange;
    NativeChatMemberInventoryExchange;
}

use super::native_chat_join::{
    NativeChatIngressAttachRefusal, NativeChatJoinIngress, NativeChatJoinRequests,
};
use super::native_chat_members::NativeChatMemberFrameObservation;
use super::{connection_leases, Command, RR_PROTOCOL};
use bytes::Bytes;
use catcoms_rt::{
    ConnectionLease, PeerConnectionSnapshot, PeerId, ProtocolId, RequestAuthority,
    RequestCancellation, Responder, SharedRequestKeepalive, TransportError, TransportEvent,
    CHAT_V2_CALL_KIND, CHAT_V2_CALL_REQUEST_MAX_BYTES, CHAT_V2_CALL_RESPONSE_MAX_BYTES,
    CHAT_V2_DEPENDENCY_KIND, CHAT_V2_DEPENDENCY_REQUEST_MAX_BYTES,
    CHAT_V2_DEPENDENCY_RESPONSE_MAX_BYTES, CHAT_V2_DISCOVERY_KIND,
    CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES, CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES,
    CHAT_V2_GOVERNING_KIND, CHAT_V2_GOVERNING_REQUEST_MAX_BYTES,
    CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES, WORKSPACE_FILE_PAGE_KIND,
    WORKSPACE_FILE_REQUEST_MAX_BYTES, WORKSPACE_FILE_RESPONSE_MAX_BYTES,
    WORKSPACE_STUDIO_PAGE_KIND, WORKSPACE_STUDIO_REQUEST_MAX_BYTES,
    WORKSPACE_STUDIO_RESPONSE_MAX_BYTES,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::{mpsc, oneshot, watch, OwnedSemaphorePermit, Semaphore};

type Connections = Mutex<HashMap<PeerId, ConnectionLease>>;

/// Weak access to the actual native mesh's dedicated request class.
#[derive(Clone)]
pub struct NativeChatMemberDependencies {
    pub(super) ingress: NativeChatJoinIngress,
    pub(super) file_pages: (NativeChatJoinIngress, Weak<Semaphore>),
    pub(super) studio_pages: (NativeChatJoinIngress, Weak<Semaphore>),
    pub(super) call_signals: (NativeChatJoinIngress, Weak<Semaphore>),
    pub(super) commands: mpsc::WeakSender<Command>,
    pub(super) connections: Weak<Connections>,
    pub(super) outbound: Weak<Semaphore>,
    pub(super) inventory_outbound: Weak<Semaphore>,
    pub(super) governing_outbound: Weak<Semaphore>,
    pub(super) local: PeerId,
}

impl NativeChatMemberDependencies {
    /// FilePage has its own ingress, outbound slot and process budget. Only the
    /// originally connected actor can accept or issue this class of request.
    pub fn attach_file_pages(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatMemberDependencyRequests, NativeChatIngressAttachRefusal> {
        let original = self.file_pages.0.clone();
        let events = original.try_attach_checked(authority)?;
        Ok(NativeChatMemberDependencyRequests {
            original,
            events,
            kind: WORKSPACE_FILE_PAGE_KIND,
            request_bound: WORKSPACE_FILE_REQUEST_MAX_BYTES,
            response_bound: WORKSPACE_FILE_RESPONSE_MAX_BYTES,
        })
    }
    pub fn owns_file_page(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.file_pages.0 .0.ptr_eq(&request.original.0) && request.responder.is_current()
    }
    pub fn capture_file_page(&self, peer: PeerId) -> Option<NativeWorkspaceFileExchange> {
        let mut exchange = self.capture_request(peer)?;
        exchange.outbound = self.file_pages.1.clone();
        Some(NativeWorkspaceFileExchange(exchange))
    }
    /// Only the selected native actor may issue or answer Studio page requests.
    pub fn attach_studio_pages(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatMemberDependencyRequests, NativeChatIngressAttachRefusal> {
        let original = self.studio_pages.0.clone();
        let events = original.try_attach_checked(authority)?;
        Ok(NativeChatMemberDependencyRequests {
            original,
            events,
            kind: WORKSPACE_STUDIO_PAGE_KIND,
            request_bound: WORKSPACE_STUDIO_REQUEST_MAX_BYTES,
            response_bound: WORKSPACE_STUDIO_RESPONSE_MAX_BYTES,
        })
    }
    pub fn owns_studio_page(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.studio_pages.0 .0.ptr_eq(&request.original.0) && request.responder.is_current()
    }
    pub fn capture_studio_page(&self, peer: PeerId) -> Option<NativeWorkspaceStudioExchange> {
        let mut exchange = self.capture_request(peer)?;
        exchange.outbound = self.studio_pages.1.clone();
        Some(NativeWorkspaceStudioExchange(exchange))
    }
    /// Attach a single bounded receiver. Application membership, join and
    /// replay checks are still required for every message.
    pub fn attach_call_signals(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatMemberDependencyRequests, NativeChatIngressAttachRefusal> {
        let original = self.call_signals.0.clone();
        let events = original.try_attach_checked(authority)?;
        Ok(NativeChatMemberDependencyRequests {
            original,
            events,
            kind: CHAT_V2_CALL_KIND,
            request_bound: CHAT_V2_CALL_REQUEST_MAX_BYTES,
            response_bound: CHAT_V2_CALL_RESPONSE_MAX_BYTES,
        })
    }
    /// Whether a request arrived through this mesh's call receiver on a
    /// connection that is still current. It says nothing about membership.
    pub fn owns_call_signal(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.call_signals.0 .0.ptr_eq(&request.original.0) && request.responder.is_current()
    }
    /// Capture the live connection to `peer` for one call request. It never
    /// dials, and returns nothing without a connection. The peer may run a
    /// build that does not know calls, so prove support before sending.
    pub fn capture_call_signal(&self, peer: PeerId) -> Option<NativeCallExchange> {
        let mut exchange = self.capture_request(peer)?;
        exchange.outbound = self.call_signals.1.clone();
        Some(NativeCallExchange(exchange))
    }
    pub fn try_attach(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Option<NativeChatMemberDependencyRequests> {
        self.try_attach_checked(authority).ok()
    }

    pub fn try_attach_checked(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatMemberDependencyRequests, NativeChatIngressAttachRefusal> {
        self.ingress.try_attach_checked(authority).map(|events| {
            NativeChatMemberDependencyRequests {
                original: self.ingress.clone(),
                events,
                kind: CHAT_V2_DEPENDENCY_KIND,
                request_bound: CHAT_V2_DEPENDENCY_REQUEST_MAX_BYTES,
                response_bound: CHAT_V2_DEPENDENCY_RESPONSE_MAX_BYTES,
            }
        })
    }

    #[cfg(feature = "native-chat-test-hooks")]
    #[doc(hidden)]
    pub fn hold_ingress_for_test(&self, hold: impl FnOnce()) -> Option<()> {
        let original = self.ingress.0.upgrade()?;
        let _slot = original.subscription.lock().ok()?;
        hold();
        Some(())
    }

    pub fn owns_request(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.ingress.0.ptr_eq(&request.original.0) && request.responder.is_current()
    }

    /// Capture the exact existing peer connection before preparing the wire.
    pub fn capture_request(&self, peer: PeerId) -> Option<NativeChatMemberDependencyExchange> {
        let connection = connection_leases::current(&self.connections.upgrade()?, peer)?;
        Some(self.exchange(peer, connection, None))
    }

    /// Capture a bounded history inventory request on its own lower slot.
    /// The trusted App selects this lane before sealing the inventory. The
    /// received wire still enters the original dependency protocol.
    pub fn capture_inventory(&self, peer: PeerId) -> Option<NativeChatMemberInventoryExchange> {
        Some(NativeChatMemberInventoryExchange(
            self.capture_archive_recovery(peer)?,
        ))
    }

    /// The optional founder archive worker alternates its inventory and
    /// exact requests on the same slot, leaving live ancestry independent.
    pub fn capture_archive_recovery(
        &self,
        peer: PeerId,
    ) -> Option<NativeChatMemberDependencyExchange> {
        let mut exchange = self.capture_request(peer)?;
        exchange.outbound = self.inventory_outbound.clone();
        Some(exchange)
    }

    /// A nonwaiting connection negative. A contended, poisoned or retired
    /// table cannot establish absence and this method issues no route.
    pub fn knows_peer_disconnected(&self, peer: PeerId) -> bool {
        self.connections.upgrade().is_some_and(|connections| {
            connections
                .try_lock()
                .is_ok_and(|peers| peers.get(&peer).is_none_or(|lease| !lease.is_live()))
        })
    }

    /// A paid governing request can use its original connection even while
    /// an exact history read still owns the dependency sender slot.
    pub fn capture_governing(&self, peer: PeerId) -> Option<NativeChatGoverningExchange> {
        let mut exchange = self.capture_request(peer)?;
        exchange.outbound = self.governing_outbound.clone();
        Some(NativeChatGoverningExchange(exchange))
    }

    /// Use only the original connected carrier of this received frame. An
    /// author ID or a new connection for the same peer cannot supply its route.
    pub fn capture_frame_request(
        &self,
        observation: &NativeChatMemberFrameObservation,
    ) -> Option<NativeChatMemberDependencyExchange> {
        let (peer, original) = observation.carrier_data()?;
        let current = connection_leases::current(&self.connections.upgrade()?, peer)?;
        current
            .is_same(original)
            .then(|| self.exchange(peer, current, Some(observation.clone())))
    }

    /// Continue catch-up on the original frame's live connection. A direct
    /// request that did not originate from a frame has no follow-up route.
    pub fn capture_frame_followup(
        &self,
        original: &NativeChatMemberDependencyObservation,
    ) -> Option<NativeChatMemberDependencyExchange> {
        if !original.is_current_cached() {
            return None;
        }
        let followup = self.capture_frame_request(original.frame.as_ref()?)?;
        followup
            .observation
            .connection
            .is_same(&original.connection)
            .then_some(followup)
    }

    fn exchange(
        &self,
        peer: PeerId,
        connection: ConnectionLease,
        frame: Option<NativeChatMemberFrameObservation>,
    ) -> NativeChatMemberDependencyExchange {
        NativeChatMemberDependencyExchange {
            commands: self.commands.clone(),
            local: self.local,
            peer,
            observation: NativeChatMemberDependencyObservation { connection, frame },
            outbound: self.outbound.clone(),
            slot: None,
        }
    }
}

pub struct NativeChatMemberDependencyRequests {
    original: NativeChatJoinIngress,
    events: NativeChatJoinRequests,
    kind: u8,
    request_bound: usize,
    response_bound: usize,
}

impl NativeChatMemberDependencyRequests {
    pub async fn next(&mut self) -> Option<NativeChatMemberDependencyIncoming> {
        while let Some(TransportEvent::Request {
            from,
            proto,
            data,
            responder,
        }) = self.events.next().await
        {
            if proto == ProtocolId(RR_PROTOCOL)
                && data.first() == Some(&self.kind)
                && data.len() <= self.request_bound
            {
                return Some(NativeChatMemberDependencyIncoming {
                    original: self.original.clone(),
                    from,
                    data,
                    responder,
                    response_bound: self.response_bound,
                });
            }
        }
        None
    }
}

/// One classified request and its original responder. It cannot be adopted
/// by another actor with the same public peer identity.
pub struct NativeChatMemberDependencyIncoming {
    original: NativeChatJoinIngress,
    from: PeerId,
    data: Bytes,
    responder: Responder,
    response_bound: usize,
}

impl NativeChatMemberDependencyIncoming {
    /// Capture the original ingress incarnation for an application
    /// continuation. A different live connection to this peer is ineligible.
    pub fn observe_connection(&self) -> Option<ConnectionLease> {
        self.responder.original_connection()
    }

    pub fn current_data(&self) -> Option<(PeerId, &[u8])> {
        self.responder
            .is_current()
            .then_some((self.from, &self.data[1..]))
    }

    pub fn cancellation_authority(&self) -> Arc<dyn RequestAuthority> {
        self.responder.cancellation_authority()
    }

    pub fn respond(
        self,
        bytes: Bytes,
        authority: Arc<dyn RequestAuthority>,
        fee: SharedRequestKeepalive,
    ) -> Result<(), TransportError> {
        if bytes.is_empty() || bytes.len() > self.response_bound {
            return Err(TransportError::NoResponse);
        }
        self.responder
            .try_respond_with_custody(bytes, authority, fee)
            .map_err(|_| TransportError::Cancelled)
    }
}

/// One independently paid lane of the original native peer actor. Observing
/// a peer on it supplies no group identity or address approval to the host.
#[derive(Clone)]
pub struct NativeChatDiscovery {
    pub(super) ingress: NativeChatJoinIngress,
    pub(super) commands: mpsc::WeakSender<Command>,
    pub(super) connections: Weak<Connections>,
    pub(super) snapshots: watch::Receiver<Vec<PeerConnectionSnapshot>>,
    pub(super) outbound: Weak<Semaphore>,
    pub(super) local: PeerId,
}

impl NativeChatDiscovery {
    pub fn try_attach(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatMemberDependencyRequests, NativeChatIngressAttachRefusal> {
        self.ingress.try_attach_checked(authority).map(|events| {
            NativeChatMemberDependencyRequests {
                original: self.ingress.clone(),
                events,
                kind: CHAT_V2_DISCOVERY_KIND,
                request_bound: CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES,
                response_bound: CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES,
            }
        })
    }

    pub fn owns_request(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.ingress.0.ptr_eq(&request.original.0) && request.responder.is_current()
    }

    /// Read one identity from the actor's sorted bounded snapshot, wrapping
    /// after its end. The caller advances even if this peer is unavailable
    /// or disallowed when the exact lease is captured.
    pub fn next_connected_after(&self, last: Option<PeerId>) -> Option<PeerId> {
        let peers = self.snapshots.borrow();
        let index = last.map_or(0, |last| peers.partition_point(|entry| entry.peer <= last));
        peers
            .get(index)
            .or_else(|| peers.first())
            .map(|entry| entry.peer)
    }

    /// Observe the continuous authenticated peer lifetime. It covers the
    /// peer across sibling sockets. Only a host's peer-level route policy
    /// can use this lane. Losing the last socket irrevocably closes it.
    pub fn capture_request(&self, peer: PeerId) -> Option<NativeChatDiscoveryExchange> {
        let connection = connection_leases::current(&self.connections.upgrade()?, peer)?;
        Some(NativeChatDiscoveryExchange(
            NativeChatMemberDependencyExchange {
                commands: self.commands.clone(),
                local: self.local,
                peer,
                observation: NativeChatMemberDependencyObservation {
                    connection,
                    frame: None,
                },
                outbound: self.outbound.clone(),
                slot: None,
            },
        ))
    }
}

/// Paid fetch of one requested file window on its exact observed connection.
pub struct NativeWorkspaceFileExchange(NativeChatMemberDependencyExchange);
catcoms_rt::redacted_debug! {NativeWorkspaceFileExchange;}
impl NativeWorkspaceFileExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        self.0.route_data()
    }
    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.0.observe_route()
    }
    pub fn observe_connection(&self) -> ConnectionLease {
        self.0.observe_connection()
    }
    pub async fn request(
        self,
        wire: &[u8],
        scope: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0
            .request_bounded(
                wire,
                scope,
                WORKSPACE_FILE_PAGE_KIND,
                WORKSPACE_FILE_REQUEST_MAX_BYTES,
                WORKSPACE_FILE_RESPONSE_MAX_BYTES,
            )
            .await
    }
}

/// Detached Studio pull bound to the same connection and its own queue.
pub struct NativeWorkspaceStudioExchange(NativeChatMemberDependencyExchange);
catcoms_rt::redacted_debug! {NativeWorkspaceStudioExchange;}
impl NativeWorkspaceStudioExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        self.0.route_data()
    }
    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.0.observe_route()
    }
    pub fn observe_connection(&self) -> ConnectionLease {
        self.0.observe_connection()
    }
    pub async fn request(
        self,
        wire: &[u8],
        scope: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0
            .request_bounded(
                wire,
                scope,
                WORKSPACE_STUDIO_PAGE_KIND,
                WORKSPACE_STUDIO_REQUEST_MAX_BYTES,
                WORKSPACE_STUDIO_RESPONSE_MAX_BYTES,
            )
            .await
    }
}

/// A single call control exchange on the existing authenticated connection.
/// This weak handle cannot dial or migrate to a replacement connection.
pub struct NativeCallExchange(NativeChatMemberDependencyExchange);
catcoms_rt::redacted_debug! {NativeCallExchange;}
impl NativeCallExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        self.0.route_data()
    }
    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.0.observe_route()
    }
    pub fn observe_connection(&self) -> ConnectionLease {
        self.0.observe_connection()
    }
    pub async fn request(
        self,
        wire: &[u8],
        scope: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0
            .request_bounded(
                wire,
                scope,
                CHAT_V2_CALL_KIND,
                CHAT_V2_CALL_REQUEST_MAX_BYTES,
                CHAT_V2_CALL_RESPONSE_MAX_BYTES,
            )
            .await
    }
}

pub struct NativeChatDiscoveryExchange(NativeChatMemberDependencyExchange);

impl NativeChatDiscoveryExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        self.0.route_data()
    }

    pub fn observe_connection(&self) -> ConnectionLease {
        self.0.observe_connection()
    }

    pub async fn request(
        self,
        sealed: &[u8],
        caller: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0
            .request_bounded(
                sealed,
                caller,
                CHAT_V2_DISCOVERY_KIND,
                CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES,
                CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES,
            )
            .await
    }
}

pub struct NativeChatMemberDependencyExchange {
    commands: mpsc::WeakSender<Command>,
    local: PeerId,
    peer: PeerId,
    observation: NativeChatMemberDependencyObservation,
    outbound: Weak<Semaphore>,
    /// Filled by `admit`, for a caller that waited for its turn.
    slot: Option<OwnedSemaphorePermit>,
}

/// An outbound inventory can remain in the driver after its upper await
/// ends. Its separately bounded slot cannot occupy the exact-request slot.
pub struct NativeChatMemberInventoryExchange(NativeChatMemberDependencyExchange);

impl NativeChatMemberInventoryExchange {
    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.0.observe_route()
    }

    pub fn observe_connection(&self) -> ConnectionLease {
        self.0.observe_connection()
    }

    /// Wait in line for the inventory slot, as the exact exchange can.
    pub async fn admit(&mut self, caller: &RequestCancellation) -> Result<(), TransportError> {
        self.0.admit(caller).await
    }

    pub async fn request(
        self,
        sealed: &[u8],
        caller: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0.request(sealed, caller).await
    }
}

/// The typed governing lane allows one outbound request on the captured
/// peer connection generation. The lower driver holds its slot through
/// request retirement, even if the caller stops waiting.
pub struct NativeChatGoverningExchange(NativeChatMemberDependencyExchange);

impl NativeChatGoverningExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        self.0.route_data()
    }

    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.0.observe_route()
    }

    pub async fn request(
        self,
        proof: &[u8],
        caller: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.0
            .request_bounded(
                proof,
                caller,
                CHAT_V2_GOVERNING_KIND,
                CHAT_V2_GOVERNING_REQUEST_MAX_BYTES,
                CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES,
            )
            .await
    }
}

impl NativeChatMemberDependencyExchange {
    pub fn route_data(&self) -> (PeerId, PeerId) {
        (self.local, self.peer)
    }

    pub fn observe_route(&self) -> NativeChatMemberDependencyObservation {
        self.observation.clone()
    }

    pub fn observe_connection(&self) -> ConnectionLease {
        self.observation.connection.clone()
    }

    /// Wait in line for this lane's one outbound slot. Nothing is sent. The
    /// request that follows uses the slot, so it cannot be refused as `Busy`
    /// because of another request.
    ///
    /// Waiters are served in order, and a request that did not wait cannot
    /// overtake them. That matters where two workers share a slot: one that
    /// only tries now and then could miss every short gap of the other. The
    /// slot of an abandoned request stays taken until the driver retires it,
    /// so the caller must limit this wait. Send as soon as it ends, because
    /// the slot is held from then on.
    pub async fn admit(&mut self, caller: &RequestCancellation) -> Result<(), TransportError> {
        if self.slot.is_some() {
            return Ok(());
        }
        let outbound = self.outbound.upgrade().ok_or(TransportError::Closed)?;
        let mut caller = caller.clone();
        let slot = tokio::select! {
            biased;
            _ = caller.cancelled() => return Err(TransportError::Cancelled),
            _ = self.observation.revoked() => return Err(TransportError::Cancelled),
            slot = outbound.acquire_owned() => slot.map_err(|_| TransportError::Closed)?,
        };
        self.slot = Some(slot);
        Ok(())
    }

    pub async fn request(
        self,
        sealed: &[u8],
        caller: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        self.request_bounded(
            sealed,
            caller,
            CHAT_V2_DEPENDENCY_KIND,
            CHAT_V2_DEPENDENCY_REQUEST_MAX_BYTES,
            CHAT_V2_DEPENDENCY_RESPONSE_MAX_BYTES,
        )
        .await
    }

    async fn request_bounded(
        self,
        payload: &[u8],
        caller: RequestCancellation,
        kind: u8,
        request_bound: usize,
        response_bound: usize,
    ) -> Result<Bytes, TransportError> {
        if payload.is_empty() || payload.len() >= request_bound {
            return Err(TransportError::NoResponse);
        }
        let authority = Arc::new(OriginalRoute {
            observation: self.observation,
            caller: caller.clone(),
        });
        if !authority.authorized() {
            return Err(TransportError::Cancelled);
        }
        let slot = match self.slot {
            Some(slot) => slot,
            None => self
                .outbound
                .upgrade()
                .ok_or(TransportError::Closed)?
                .try_acquire_owned()
                .map_err(|error| match error {
                    tokio::sync::TryAcquireError::Closed => TransportError::Closed,
                    tokio::sync::TryAcquireError::NoPermits => TransportError::Busy,
                })?,
        };
        let commands = self.commands.upgrade().ok_or(TransportError::Closed)?;
        let mut cancel = caller
            .with_authority(authority)
            .retain_custody(Arc::new(OutboundSlot { _permit: slot }));
        let mut wire = Vec::with_capacity(1 + payload.len());
        wire.push(kind);
        wire.extend_from_slice(payload);
        let (reply, result) = oneshot::channel();
        commands
            .try_send(Command::RequestConnected {
                peer: self.peer,
                data: Bytes::from(wire),
                cancellation: Some(cancel.clone()),
                reply,
                native_join_timing: None,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Closed(_) => TransportError::Closed,
                mpsc::error::TrySendError::Full(_) => TransportError::Busy,
            })?;
        drop(commands);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(TransportError::Cancelled),
            reply = result => {
                let reply = reply.map_err(|_| TransportError::Closed)??;
                if cancel.is_cancelled() {
                    Err(TransportError::Cancelled)
                } else if reply.is_empty() || reply.len() > response_bound {
                    Err(TransportError::NoResponse)
                } else {
                    Ok(reply)
                }
            }
        }
    }
}

#[derive(Debug)]
struct OutboundSlot {
    _permit: OwnedSemaphorePermit,
}

#[derive(Debug)]
struct OriginalRoute {
    observation: NativeChatMemberDependencyObservation,
    caller: RequestCancellation,
}

#[derive(Clone, Debug)]
pub struct NativeChatMemberDependencyObservation {
    connection: ConnectionLease,
    frame: Option<NativeChatMemberFrameObservation>,
}

impl NativeChatMemberDependencyObservation {
    /// Compare original connection owners for scheduling. Liveness and
    /// request authorization still need their ordinary checks.
    pub fn is_same_connection(&self, other: &Self) -> bool {
        self.connection.is_same(&other.connection)
    }

    pub fn is_current_cached(&self) -> bool {
        self.connection.is_live()
            && self
                .frame
                .as_ref()
                .is_none_or(NativeChatMemberFrameObservation::is_current_cached)
    }

    pub async fn revoked(&self) {
        if let Some(frame) = &self.frame {
            frame.retired().await;
        } else {
            self.connection.revoked().await;
        }
    }
}

#[async_trait::async_trait]
impl RequestAuthority for OriginalRoute {
    fn authorized(&self) -> bool {
        self.observation.is_current_cached() && !self.caller.is_cancelled()
    }

    async fn revoked(&self) {
        let mut caller = self.caller.clone();
        tokio::select! {
            _ = self.observation.revoked() => {}
            _ = caller.cancelled() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keypair_from_seed, NativeTcpPreparation};
    use catcoms_rt::{
        Clock, MeshTransport, PublishOnceError, PublishSubmission, SystemClock, Topic,
    };
    use std::time::Duration;

    #[tokio::test]
    async fn native_discovery_retains_its_lower_slot_and_leaves_exact_delivery_available() {
        let mut requester = NativeTcpPreparation::new((), Arc::new(()));
        let mut provider = NativeTcpPreparation::new((), Arc::new(()));
        let (requester, _, _) = requester
            .build(keypair_from_seed([110; 32]).unwrap(), &[], &[])
            .unwrap();
        let (provider, address_peer, _) = provider
            .build(
                keypair_from_seed([111; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let discovery = requester.native_chat_discovery().unwrap();
        let provider_discovery = provider.native_chat_discovery().unwrap();
        let exact = requester.native_chat_member_dependencies().unwrap();
        let provider_exact = provider.native_chat_member_dependencies().unwrap();
        let target = provider.local_peer();
        assert!(discovery.next_connected_after(None).is_none());
        assert!(discovery.capture_request(target).is_none());
        assert!(exact.capture_call_signal(target).is_none());
        let (_ready, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        tokio::time::timeout(Duration::from_secs(16), async {
            let address = provider.next_listen_addr().await.unwrap();
            let route: crate::Multiaddr = format!("{address}/p2p/{address_peer}").parse().unwrap();
            requester.dial_outcome(route.clone()).await.unwrap();
            requester.wait_for_peer_connected(target).await.unwrap();
            provider
                .wait_for_peer_connected(requester.local_peer())
                .await
                .unwrap();
            assert_eq!(discovery.next_connected_after(None), Some(target));
            assert_eq!(discovery.next_connected_after(Some(target)), Some(target));

            let source = provider_exact
                .capture_request(requester.local_peer())
                .unwrap();
            let authority = Arc::new(OriginalRoute {
                observation: source.observe_route(),
                caller: scope.clone(),
            });
            let mut incoming_discovery = provider_discovery.try_attach(authority.clone()).unwrap();
            let mut incoming_exact = provider_exact.try_attach(authority.clone()).unwrap();
            let probe = discovery.capture_request(target).unwrap();
            let scope = scope.clone();
            let cancellation = scope.clone();
            let awaiting = tokio::spawn(async move { probe.request(b"proof", cancellation).await });
            let held = incoming_discovery.next().await.unwrap();
            assert!(provider_discovery.owns_request(&held));
            assert!(!provider_exact.owns_request(&held));
            assert!(held
                .observe_connection()
                .unwrap()
                .is_same(&source.observe_connection()));
            assert_eq!(held.current_data().unwrap().1, b"proof");
            awaiting.abort();
            assert!(awaiting.await.unwrap_err().is_cancelled());
            assert!(matches!(
                discovery
                    .capture_request(target)
                    .unwrap()
                    .request(b"next", scope.clone())
                    .await,
                Err(TransportError::Busy)
            ));

            // A held discovery response cannot occupy the call lane.
            // Demultiplex on the exact native mesh and continuous connection.
            let mut calls = provider_exact
                .attach_call_signals(authority.clone())
                .unwrap();
            let call = exact.capture_call_signal(target).unwrap();
            let call_scope = scope.clone();
            let client =
                tokio::spawn(async move { call.request(b"call control", call_scope).await });
            let signal = calls.next().await.unwrap();
            assert!(provider_exact.owns_call_signal(&signal));
            assert!(!provider_exact.owns_request(&signal));
            assert!(!provider_exact.owns_studio_page(&signal));
            assert_eq!(signal.current_data().unwrap().1, b"call control");
            assert!(signal
                .observe_connection()
                .unwrap()
                .is_same(&source.observe_connection()));
            client.abort();
            assert!(client.await.unwrap_err().is_cancelled());
            // Dropping the observer cannot free the underlying exchange.
            assert!(matches!(
                exact
                    .capture_call_signal(target)
                    .unwrap()
                    .request(b"busy", scope.clone())
                    .await,
                Err(TransportError::Busy)
            ));

            // One peer may hold only two ordinary requests. Fill both while the
            // call is still held: a call charged to that shared budget would
            // leave no credit for the governing request.
            let mut incoming_governing = provider
                .native_chat_governing_ingress()
                .unwrap()
                .try_attach(authority.clone())
                .unwrap();
            let serve_exact = async {
                let request = incoming_exact.next().await.unwrap();
                assert_eq!(request.current_data().unwrap().1, b"original request");
                let governing = exact.capture_governing(target).unwrap();
                let serve_governing = async {
                    let Some(TransportEvent::Request {
                        data, responder, ..
                    }) = incoming_governing.next().await
                    else {
                        panic!("a held call kept governing delivery out");
                    };
                    assert_eq!(data.first(), Some(&CHAT_V2_GOVERNING_KIND));
                    responder
                        .try_respond(Bytes::from_static(b"governing reply"))
                        .unwrap();
                };
                let (reply, ()) = tokio::join!(
                    governing.request(b"next epoch", scope.clone()),
                    serve_governing
                );
                assert_eq!(reply.unwrap(), Bytes::from_static(b"governing reply"));
                assert_eq!(signal.current_data().unwrap().1, b"call control");
                request
                    .respond(
                        Bytes::from_static(b"original reply"),
                        authority.clone(),
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (reply, ()) = tokio::join!(
                exact
                    .capture_request(target)
                    .unwrap()
                    .request(b"original request", scope.clone()),
                serve_exact
            );
            assert_eq!(reply.unwrap(), Bytes::from_static(b"original reply"));
            signal
                .respond(
                    Bytes::from_static(b"late reply"),
                    authority.clone(),
                    Arc::new(()),
                )
                .unwrap();
            // The driver returns the original permit after the physical reply.
            let retry = async {
                loop {
                    let reply = exact
                        .capture_call_signal(target)
                        .unwrap()
                        .request(b"fresh call", scope.clone())
                        .await;
                    if !matches!(reply, Err(TransportError::Busy)) {
                        break reply;
                    }
                    SystemClock.sleep(Duration::from_millis(10)).await;
                }
            };
            let serve = async {
                let fresh = calls.next().await.unwrap();
                assert_eq!(fresh.current_data().unwrap().1, b"fresh call");
                fresh
                    .respond(
                        Bytes::from_static(b"call reply"),
                        authority.clone(),
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (reply, ()) = tokio::join!(retry, serve);
            assert_eq!(reply.unwrap(), Bytes::from_static(b"call reply"));
            held.respond(
                Bytes::from_static(b"proof reply"),
                authority.clone(),
                Arc::new(()),
            )
            .unwrap();

            // The transport final result, not the earlier caller abort, lets
            // another probe enter the original physical slot.
            let next_probe = async {
                loop {
                    let reply = discovery
                        .capture_request(target)
                        .unwrap()
                        .request(b"fresh proof", scope.clone())
                        .await;
                    if !matches!(&reply, Err(TransportError::Busy)) {
                        break reply;
                    }
                    SystemClock.sleep(Duration::from_millis(10)).await;
                }
            };
            let serve_probe = async {
                let request = incoming_discovery.next().await.unwrap();
                assert_eq!(request.current_data().unwrap().1, b"fresh proof");
                request
                    .respond(
                        Bytes::from_static(b"fresh response"),
                        authority,
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (reply, ()) = tokio::join!(next_probe, serve_probe);
            assert_eq!(reply.unwrap(), Bytes::from_static(b"fresh response"));

            let old_call = exact.capture_call_signal(target).unwrap();
            let old = discovery.capture_request(target).unwrap();
            let generation = old.observe_connection();
            provider.evict_peer(requester.local_peer()).await.unwrap();
            generation.revoked().await;
            let mut snapshots = requester.connection_snapshot_rx.clone();
            while snapshots
                .borrow_and_update()
                .iter()
                .any(|entry| entry.peer == target)
            {
                snapshots.changed().await.unwrap();
            }
            provider.unevict_peer(requester.local_peer()).await.unwrap();
            requester.dial_outcome(route).await.unwrap();
            requester.wait_for_peer_connected(target).await.unwrap();
            let fresh = discovery
                .capture_request(target)
                .unwrap()
                .observe_connection();
            assert!(fresh.is_live() && !fresh.is_same(&generation));
            assert!(matches!(
                old_call.request(b"stale", scope.clone()).await,
                Err(TransportError::Cancelled)
            ));
            assert!(matches!(
                old.request(b"old proof", scope).await,
                Err(TransportError::Cancelled)
            ));
        })
        .await
        .expect("bounded authenticated TCP discovery, exact delivery, and reconnect");
    }

    #[tokio::test]
    async fn native_governing_connection_negative_distinguishes_contention_and_reconnect() {
        let (mesh, _, _) = NativeTcpPreparation::new((), Arc::new(()))
            .build(keypair_from_seed([118; 32]).unwrap(), &[], &[])
            .unwrap();
        let lane = mesh.native_chat_member_dependencies().unwrap();
        let table = lane.connections.upgrade().unwrap();
        let peer = PeerId::from_u64(17);
        assert!(lane.knows_peer_disconnected(peer));
        {
            let mut entries = table.lock().unwrap();
            assert!(!lane.knows_peer_disconnected(peer));
            entries.insert(peer, ConnectionLease::default());
        }
        assert!(!lane.knows_peer_disconnected(peer));
        table.lock().unwrap().remove(&peer).unwrap().revoke();
        assert!(lane.knows_peer_disconnected(peer));
        table
            .lock()
            .unwrap()
            .insert(peer, ConnectionLease::default());
        assert!(!lane.knows_peer_disconnected(peer));
    }

    #[test]
    fn native_discovery_rotation_reaches_fifty_candidates_across_earlier_refusals() {
        let mut peers = (1..=50)
            .map(|id| PeerConnectionSnapshot {
                peer: PeerId::from_u64(id),
                active: Vec::new(),
            })
            .collect::<Vec<_>>();
        let (writer, snapshots) = watch::channel(peers.clone());
        let (commands, _events) = mpsc::channel(1);
        let lane = NativeChatDiscovery {
            ingress: NativeChatJoinIngress(Weak::new()),
            commands: commands.downgrade(),
            connections: Weak::new(),
            snapshots,
            outbound: Weak::new(),
            local: PeerId::from_u64(100),
        };
        let mut cursor = None;
        for id in 1..=50 {
            cursor = lane.next_connected_after(cursor);
            assert_eq!(cursor, Some(PeerId::from_u64(id)));
            // Rejected eligibility does not restart the next raw turn.
            assert!(lane.capture_request(cursor.unwrap()).is_none());
        }
        peers.remove(11);
        writer.send_replace(peers);
        assert_eq!(lane.next_connected_after(cursor), Some(PeerId::from_u64(1)));
        assert_eq!(
            lane.next_connected_after(Some(PeerId::from_u64(12))),
            Some(PeerId::from_u64(13))
        );
    }

    #[tokio::test]
    async fn native_inventory_keeps_its_own_physical_slot_while_another_peer_answers_exact() {
        let native = |seed, listen: bool| {
            let mut preparation = NativeTcpPreparation::new((), Arc::new(()));
            let addresses = listen.then(|| "/ip4/127.0.0.1/tcp/0".parse().unwrap());
            preparation
                .build(
                    keypair_from_seed([seed; 32]).unwrap(),
                    addresses.as_slice(),
                    &[],
                )
                .unwrap()
        };
        let (source, _, _) = native(122, false);
        let (holder_a, a_address_peer, _) = native(123, true);
        let (holder_b, b_address_peer, _) = native(124, true);
        let lane = source.native_chat_member_dependencies().unwrap();
        let (_owner, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        tokio::time::timeout(Duration::from_secs(15), async {
            for (holder, address_peer) in [(&holder_a, a_address_peer), (&holder_b, b_address_peer)]
            {
                let address = holder.next_listen_addr().await.unwrap();
                assert_eq!(
                    source
                        .dial_outcome(format!("{address}/p2p/{address_peer}").parse().unwrap())
                        .await
                        .unwrap(),
                    catcoms_rt::DialSubmission::Submitted
                );
                source
                    .wait_for_peer_connected(holder.local_peer())
                    .await
                    .unwrap();
            }
            let a = holder_a.local_peer();
            let b = holder_b.local_peer();
            let stalled = lane.capture_inventory(a).unwrap();
            let authority_a = Arc::new(OriginalRoute {
                observation: stalled.observe_route(),
                caller: scope.clone(),
            });
            let exact = lane.capture_request(b).unwrap();
            let authority_b = Arc::new(OriginalRoute {
                observation: exact.observe_route(),
                caller: scope.clone(),
            });
            let mut requests_a = holder_a
                .native_chat_member_dependencies()
                .unwrap()
                .try_attach(authority_a.clone())
                .unwrap();
            let mut requests_b = holder_b
                .native_chat_member_dependencies()
                .unwrap()
                .try_attach(authority_b.clone())
                .unwrap();
            let mut governing_a = holder_a
                .native_chat_governing_ingress()
                .unwrap()
                .try_attach(authority_a.clone())
                .unwrap();
            let signal = scope.clone();
            let inventory =
                tokio::spawn(async move { stalled.request(b"inventory", signal).await });
            let held = requests_a.next().await.unwrap();
            assert_eq!(held.current_data().unwrap().1, b"inventory");
            inventory.abort();
            assert!(inventory.await.unwrap_err().is_cancelled());
            assert!(matches!(
                lane.capture_inventory(b)
                    .unwrap()
                    .request(b"second inventory", scope.clone())
                    .await,
                Err(TransportError::Busy)
            ));

            let serve_exact = async {
                let request = requests_b.next().await.unwrap();
                assert_eq!(request.current_data().unwrap().1, b"exact original");
                // Both inventory and exact delivery still own their driver
                // slots. Governing must reach the original TCP ingress.
                let governing = lane.capture_governing(a).unwrap();
                let signal = scope.clone();
                let first =
                    tokio::spawn(async move { governing.request(b"next epoch", signal).await });
                let Some(TransportEvent::Request {
                    data, responder, ..
                }) = governing_a.next().await
                else {
                    panic!("governing proof did not reach its native ingress");
                };
                assert_eq!(data.first(), Some(&CHAT_V2_GOVERNING_KIND));
                assert_eq!(&data[1..], b"next epoch");
                assert!(matches!(
                    lane.capture_governing(b)
                        .unwrap()
                        .request(b"second governing", scope.clone())
                        .await,
                    Err(TransportError::Busy)
                ));
                responder
                    .try_respond(Bytes::from_static(b"governing reply"))
                    .unwrap();
                assert_eq!(
                    first.await.unwrap().unwrap(),
                    Bytes::from_static(b"governing reply")
                );
                request
                    .respond(
                        Bytes::from_static(b"exact reply"),
                        authority_b.clone(),
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (reply, ()) =
                tokio::join!(exact.request(b"exact original", scope.clone()), serve_exact);
            assert_eq!(reply.unwrap(), Bytes::from_static(b"exact reply"));
            assert!(
                held.current_data().is_some(),
                "the stalled request still holds its original responder"
            );
            // A request can wait in line instead. It gets the slot as soon as
            // the abandoned one retires, before anyone who only tries.
            let mut ended = lane.capture_inventory(b).unwrap();
            let (stop, signal) = watch::channel(false);
            stop.send(true).unwrap();
            assert!(matches!(
                ended.admit(&RequestCancellation::new(signal, None)).await,
                Err(TransportError::Cancelled)
            ));
            let mut waiting = lane.capture_inventory(b).unwrap();
            {
                let admission = waiting.admit(&scope);
                tokio::pin!(admission);
                assert!(
                    tokio::time::timeout(Duration::from_millis(20), &mut admission)
                        .await
                        .is_err(),
                    "the abandoned request still owns the slot"
                );
                held.respond(
                    Bytes::from_static(b"discarded inventory reply"),
                    authority_a,
                    Arc::new(()),
                )
                .unwrap();
                admission.await.unwrap();
            }
            assert!(matches!(
                lane.capture_inventory(b)
                    .unwrap()
                    .request(b"impatient inventory", scope.clone())
                    .await,
                Err(TransportError::Busy)
            ));
            let serve_waiting = async {
                let incoming = requests_b.next().await.unwrap();
                assert_eq!(incoming.current_data().unwrap().1, b"patient inventory");
                incoming
                    .respond(
                        Bytes::from_static(b"patient page"),
                        authority_b.clone(),
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (page, ()) = tokio::join!(
                waiting.request(b"patient inventory", scope.clone()),
                serve_waiting
            );
            assert_eq!(page.unwrap(), Bytes::from_static(b"patient page"));
            let next_inventory = async {
                loop {
                    let result = lane
                        .capture_inventory(b)
                        .unwrap()
                        .request(b"fresh inventory", scope.clone())
                        .await;
                    if !matches!(&result, Err(TransportError::Busy)) {
                        break result;
                    }
                    SystemClock.sleep(Duration::from_millis(10)).await;
                }
            };
            let serve_inventory = async {
                let incoming = requests_b.next().await.unwrap();
                assert_eq!(incoming.current_data().unwrap().1, b"fresh inventory");
                incoming
                    .respond(Bytes::from_static(b"fresh page"), authority_b, Arc::new(()))
                    .unwrap();
            };
            let (page, ()) = tokio::join!(next_inventory, serve_inventory);
            assert_eq!(page.unwrap(), Bytes::from_static(b"fresh page"));
        })
        .await
        .expect("bounded authenticated TCP inventory and exact requests");
    }

    #[tokio::test]
    async fn native_member_dependency_exchange_keeps_the_original_connected_lane() {
        let mut left = NativeTcpPreparation::new((), Arc::new(()));
        let mut right = NativeTcpPreparation::new((), Arc::new(()));
        let (provider, peer, _) = right
            .build(
                keypair_from_seed([120; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let (requester, _, _) = left
            .build(keypair_from_seed([121; 32]).unwrap(), &[], &[])
            .unwrap();
        let target = provider.local_peer();
        let provider_lane = provider.native_chat_member_dependencies().unwrap();
        let source = requester.native_chat_member_dependencies().unwrap();
        assert!(source.capture_request(target).is_none());
        let (_ready, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        tokio::time::timeout(Duration::from_secs(16), async {
            let topic = Topic::new(vec![109; 32]);
            let (retire_frame, frame_signal) = watch::channel(false);
            let mut received = requester
                .native_chat_member_ingress()
                .unwrap()
                .open(
                    topic.clone(),
                    64,
                    RequestCancellation::new(frame_signal, None),
                )
                .await
                .unwrap();
            let address = provider.next_listen_addr().await.unwrap();
            assert_eq!(
                requester
                    .dial_outcome(format!("{address}/p2p/{peer}").parse().unwrap())
                    .await
                    .unwrap(),
                catcoms_rt::DialSubmission::Submitted
            );
            requester.wait_for_peer_connected(target).await.unwrap();
            assert!(matches!(
                source
                    .capture_request(target)
                    .unwrap()
                    .request(b"first", scope.clone())
                    .await,
                Err(TransportError::NoResponse)
            ));
            let observation = source.capture_request(target).unwrap().observe_route();
            assert!(source.capture_frame_followup(&observation).is_none());
            loop {
                match provider
                    .publish_once(topic.clone(), Bytes::from_static(b"original frame"))
                    .await
                {
                    Ok(PublishSubmission::Submitted) => break,
                    Err(PublishOnceError::NoPeers) => {
                        SystemClock.sleep(Duration::from_millis(20)).await
                    }
                    result => panic!("unexpected gossip submission {result:?}"),
                }
            }
            let Some(crate::NativeChatMemberGossipEvent::Frame(frame)) = received.next().await
            else {
                panic!("expected the frame from the original provider");
            };
            let original_route = source
                .capture_frame_request(&frame.observe())
                .unwrap()
                .observe_route();
            assert!(provider_lane
                .capture_frame_followup(&original_route)
                .is_none());
            let (retire, signal) = watch::channel(false);
            let candidate = RequestCancellation::new(signal, None);
            let authority = Arc::new(OriginalRoute {
                observation: observation.clone(),
                caller: candidate.clone(),
            });
            let mut requests = provider_lane.try_attach(authority.clone()).unwrap();
            let held_route = source.capture_request(target).unwrap();
            let held_scope = scope.clone();
            let held_waiter =
                tokio::spawn(async move { held_route.request(b"held original", held_scope).await });
            let held = requests.next().await.unwrap();
            assert_eq!(held.current_data().unwrap().1, b"held original");
            held_waiter.abort();
            assert!(held_waiter.await.unwrap_err().is_cancelled());
            // Losing the observer doesn't refund a lower request. A
            // locally busy retry is distinguishable from remote refusal.
            assert!(matches!(
                source
                    .capture_request(target)
                    .unwrap()
                    .request(b"held original", scope.clone())
                    .await,
                Err(TransportError::Busy)
            ));
            held.respond(
                Bytes::from_static(b"old reply"),
                authority.clone(),
                Arc::new(()),
            )
            .unwrap();
            let repeat = async {
                loop {
                    match source
                        .capture_request(target)
                        .unwrap()
                        .request(b"held original", scope.clone())
                        .await
                    {
                        Err(TransportError::Busy) => {
                            SystemClock.sleep(Duration::from_millis(10)).await
                        }
                        result => break result,
                    }
                }
            };
            let serve_repeat = async {
                let retry = requests.next().await.unwrap();
                assert_eq!(retry.current_data().unwrap().1, b"held original");
                retry
                    .respond(
                        Bytes::from_static(b"retry reply"),
                        authority.clone(),
                        Arc::new(()),
                    )
                    .unwrap();
            };
            let (retry, ()) = tokio::join!(repeat, serve_repeat);
            assert_eq!(retry.unwrap().as_ref(), b"retry reply");
            for marker in [[7], [8]] {
                let route = if marker == [7] {
                    source.capture_frame_request(&frame.observe())
                } else {
                    source.capture_frame_followup(&original_route)
                }
                .unwrap();
                assert_eq!(route.route_data(), (requester.local_peer(), target));
                assert!(route.observe_connection().is_same(&observation.connection));
                let serve = async {
                    let request = requests
                        .next()
                        .await
                        .expect("exact native member dependency request");
                    assert!(provider_lane.owns_request(&request));
                    assert!(!source.owns_request(&request));
                    assert_eq!(
                        request.current_data(),
                        Some((requester.local_peer(), marker.as_slice()))
                    );
                    request
                        .respond(
                            Bytes::from_static(b"bounded reply"),
                            authority.clone(),
                            Arc::new(()),
                        )
                        .unwrap();
                };
                let (reply, ()) = tokio::join!(route.request(&marker, scope.clone()), serve);
                assert_eq!(reply.unwrap().as_ref(), b"bounded reply");
            }
            retire_frame.send_replace(true);
            assert!(source.capture_frame_followup(&original_route).is_none());
            assert!(source.capture_request(target).is_some());
            retire.send_replace(true);
            assert!(!authority.authorized());
            assert!(requests.next().await.is_none());
            assert!(matches!(
                source
                    .capture_request(target)
                    .unwrap()
                    .request(b"retired", candidate)
                    .await,
                Err(TransportError::Cancelled)
            ));
            drop(provider);
            observation.revoked().await;
            assert!(!observation.is_current_cached());
            assert!(source.capture_request(target).is_none());
        })
        .await
        .unwrap();
    }
}
