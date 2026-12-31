//! Dedicated, bounded admission for Chat V2 requests on the original native mesh.
catcoms_rt::redacted_debug! {
    NativeChatJoinRequests;
    NativeChatPendingCredit;
    NativeChatPendingRequest;
    Epoch;
}

use bytes::Bytes;
use catcoms_rt::{
    ConnectionLease, PeerId, ProtocolId, RequestAuthority, TransportEvent, CHAT_V2_GOVERNING_KIND,
    CHAT_V2_GOVERNING_REQUEST_MAX_BYTES, CHAT_V2_JOIN_KIND, CHAT_V2_JOIN_REQUEST_MAX_BYTES,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, TryLockError, Weak};
use tokio::sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore, TryAcquireError};

/// Maximum matching governing responders served by one archive read.
pub const NATIVE_CHAT_GOVERNING_BATCH: usize = 4;
// The queue absorbs a burst of distinct peers. Each pending request
// still holds its own ordinary transport credit.
const GOVERNING_PENDING: usize = 8;

pub(super) struct Slot {
    pub(super) subscription: Mutex<Option<Subscription>>,
    pending: usize,
    governing: bool,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            subscription: Mutex::new(None),
            pending: 1,
            governing: false,
        }
    }
}

impl Slot {
    pub(super) fn governing() -> Self {
        // Allow several distinct connected peers to wait on the same lane.
        // The delivery budget charges every queued and lower-owned request.
        Self {
            pending: GOVERNING_PENDING,
            governing: true,
            ..Self::default()
        }
    }
}

pub(super) struct Subscription {
    queue: mpsc::Sender<NativeChatPendingRequest>,
    pending: Arc<Semaphore>,
    epoch: Weak<Epoch>,
}

pub(super) struct NativeChatRequestPermit {
    queue: mpsc::OwnedPermit<NativeChatPendingRequest>,
    pending: OwnedSemaphorePermit,
}

impl NativeChatRequestPermit {
    pub(super) fn send(self, event: TransportEvent) {
        drop(self.queue.send(NativeChatPendingRequest {
            event,
            credit: NativeChatPendingCredit {
                _permit: self.pending,
            },
        }));
    }
}

/// One original queue position. Waiting events retain it until service.
/// Extra governing responses carry their position through the batch handoff.
pub struct NativeChatPendingRequest {
    event: TransportEvent,
    credit: NativeChatPendingCredit,
}

/// Holds exactly one original subscription's pending position.
#[must_use]
pub struct NativeChatPendingCredit {
    _permit: OwnedSemaphorePermit,
}

impl NativeChatPendingRequest {
    /// Observe the original lower reply lifetime without taking its event
    /// or changing which request owns the pending queue position.
    pub fn cancellation_authority(&self) -> Option<Arc<dyn RequestAuthority>> {
        match &self.event {
            TransportEvent::Request { responder, .. } => Some(responder.cancellation_authority()),
            _ => None,
        }
    }

    /// Take the original request and its pending position together.
    pub fn into_parts(self) -> (TransportEvent, NativeChatPendingCredit) {
        (self.event, self.credit)
    }

    fn is_current(&self) -> bool {
        matches!(&self.event, TransportEvent::Request { responder, .. } if responder.is_current())
    }

    fn matches_frame(&self, protocol: ProtocolId, wire: &[u8]) -> bool {
        matches!(&self.event, TransportEvent::Request { proto, data, .. }
            if *proto == protocol && data.as_ref() == wire)
    }
}

type GoverningTip = Box<dyn Fn(ProtocolId, &[u8]) -> bool + Send + Sync>;

struct Epoch {
    authority: Arc<dyn RequestAuthority>,
    lifetime: watch::Receiver<()>,
    omit_at_tip: Option<GoverningTip>,
}

#[async_trait::async_trait]
impl RequestAuthority for Epoch {
    fn authorized(&self) -> bool {
        self.lifetime.has_changed().is_ok() && self.authority.authorized()
    }

    async fn revoked(&self) {
        if !self.authorized() {
            return;
        }
        let mut lifetime = self.lifetime.clone();
        tokio::select! {
            _ = lifetime.changed() => {},
            _ = self.authority.revoked() => {},
        }
    }
}

/// Observation of one native mesh's JoinRequest lane. A clone cannot keep the
/// mesh or a subscriber alive. The caller must supply its actual original
/// session/Source negative and fund the local subscriber before attaching.
#[derive(Clone, Debug)]
pub struct NativeChatJoinIngress(pub(super) Weak<Slot>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeChatIngressAttachRefusal {
    Contended,
    Occupied,
    Revoked,
    Closed,
}

impl<T> From<TryLockError<T>> for NativeChatIngressAttachRefusal {
    fn from(error: TryLockError<T>) -> Self {
        match error {
            TryLockError::WouldBlock => Self::Contended,
            TryLockError::Poisoned(_) => Self::Closed,
        }
    }
}

impl NativeChatJoinIngress {
    /// Claim the sole queue without waiting. A receiver never inherits events
    /// from an earlier registration, even on the same original mesh.
    pub fn try_attach(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Option<NativeChatJoinRequests> {
        self.try_attach_checked(authority).ok()
    }

    /// Distinguish an ingress lock conflict from a live subscriber or a
    /// retired source so an installed owner can retry only contention.
    pub fn try_attach_checked(
        &self,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<NativeChatJoinRequests, NativeChatIngressAttachRefusal> {
        self.attach(authority, None)
    }

    /// Attach the original founder's governing listener with a nonblocking
    /// check that may only omit a poll at its exact current tip. A false
    /// result uses the ordinary bounded request path. The check must not do
    /// IO, wait for a resource, or retain a runtime or transport handle.
    pub fn try_attach_governing_checked(
        &self,
        authority: Arc<dyn RequestAuthority>,
        omit_at_tip: impl Fn(ProtocolId, &[u8]) -> bool + Send + Sync + 'static,
    ) -> Result<NativeChatJoinRequests, NativeChatIngressAttachRefusal> {
        self.attach(authority, Some(Box::new(omit_at_tip)))
    }

    fn attach(
        &self,
        authority: Arc<dyn RequestAuthority>,
        omit_at_tip: Option<GoverningTip>,
    ) -> Result<NativeChatJoinRequests, NativeChatIngressAttachRefusal> {
        use NativeChatIngressAttachRefusal as Refusal;
        if !authority.authorized() {
            return Err(Refusal::Revoked);
        }
        let slot = self.0.upgrade().ok_or(Refusal::Closed)?;
        if omit_at_tip.is_some() && !slot.governing {
            return Err(Refusal::Closed);
        }
        let mut held = slot.subscription.try_lock()?;
        let original = held.as_ref().and_then(|old| old.epoch.upgrade());
        if let Some(original) = &original {
            // A newer authenticated generation may attach while an older
            // handler is still draining. Call its authority outside the slot
            // guard and then reprove that no racing attachment replaced it.
            drop(held);
            if original.authorized() {
                return Err(Refusal::Occupied);
            }
            held = slot.subscription.try_lock()?;
            if held
                .as_ref()
                .is_some_and(|old| !std::ptr::eq(old.epoch.as_ptr(), Arc::as_ptr(original)))
            {
                return Err(Refusal::Contended);
            }
        }
        let (queue, events) = mpsc::channel(slot.pending);
        let (owner, lifetime) = watch::channel(());
        let epoch = Arc::new(Epoch {
            authority,
            lifetime,
            omit_at_tip,
        });
        let previous = held.replace(Subscription {
            queue,
            pending: Arc::new(Semaphore::new(slot.pending)),
            epoch: Arc::downgrade(&epoch),
        });
        drop(held);
        drop(previous);
        Ok(NativeChatJoinRequests {
            _owner: owner,
            events,
            parked: VecDeque::new(),
            epoch,
        })
    }
}

/// One original registration. Dropping it revokes the exact ingress for
/// requests that are queued, being handled, or awaiting the lower send.
pub struct NativeChatJoinRequests {
    // Close the original epoch before discarding any queued request bytes.
    _owner: watch::Sender<()>,
    events: mpsc::Receiver<NativeChatPendingRequest>,
    // Each parked frame retains its original pending semaphore permit. Parked
    // plus queued frames therefore share the same fixed admission bound.
    parked: VecDeque<NativeChatPendingRequest>,
    epoch: Arc<Epoch>,
}

impl NativeChatJoinRequests {
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn pending_count_for_test(&self) -> usize {
        self.parked.len() + self.events.len()
    }

    pub async fn next(&mut self) -> Option<TransportEvent> {
        loop {
            let pending = tokio::select! {
                biased;
                _ = self.epoch.revoked() => None,
                pending = async {
                    match self.parked.pop_front() {
                        Some(original) => Some(original),
                        None => self.events.recv().await,
                    }
                } => pending,
            }?;
            if pending.is_current() {
                return Some(pending.event);
            }
        }
    }

    /// Poll once for an already paid retry on the same authenticated
    /// connection. The old frame is consumed. The matched retry enters
    /// service and frees its waiting position, as on ordinary dequeue.
    /// A different request keeps its queue position. This supplies no
    /// Join authority and preserves the retry's lower responder credit.
    pub fn try_take_same_join(
        &mut self,
        requester: PeerId,
        connection: &ConnectionLease,
        wire: Bytes,
    ) -> Option<TransportEvent> {
        if !self.parked.is_empty()
            || wire.first() != Some(&CHAT_V2_JOIN_KIND)
            || wire.len() > CHAT_V2_JOIN_REQUEST_MAX_BYTES
            || !connection.is_live()
            || !self.epoch.authorized()
        {
            return None;
        }
        let pending = self.events.try_recv().ok()?;
        if !pending.is_current() {
            drop(wire);
            return None;
        }
        let exact = matches!(&pending.event, TransportEvent::Request { from, proto, data, responder }
            if *from == requester
                && *proto == ProtocolId(crate::RR_PROTOCOL)
                && data.as_ref() == wire.as_ref()
                && responder.original_connection().is_some_and(|lease| lease.is_same(connection)));
        // The actor takes the waiting position before charging delivery.
        // Release the old delivery credit before another request can enter.
        drop(wire);
        if exact {
            return Some(pending.event);
        }
        self.parked.push_back(pending);
        None
    }

    /// Continue the pending FIFO row wait with the first live queued
    /// request if its exact governing frame matches. A different live
    /// request at the front keeps its place. Skip at most one queue of retired
    /// positions even if more arrive during the check.
    pub fn try_take_same_governing(
        &mut self,
        protocol: ProtocolId,
        wire: &[u8],
    ) -> Option<NativeChatPendingRequest> {
        if wire.first() != Some(&CHAT_V2_GOVERNING_KIND)
            || wire.len() > CHAT_V2_GOVERNING_REQUEST_MAX_BYTES
            || !self.epoch.authorized()
        {
            return None;
        }
        for _ in 0..GOVERNING_PENDING {
            let pending = self
                .parked
                .pop_front()
                .or_else(|| self.events.try_recv().ok())?;
            if !pending.is_current() {
                continue;
            }
            if pending.matches_frame(protocol, wire) {
                return Some(pending);
            }
            self.parked.push_front(pending);
            break;
        }
        None
    }

    /// Under the admitted governing row turn, add exact frames from the
    /// original paid queue snapshot to the current proof. The lower actor
    /// holds one live governing credit per authenticated peer, so matching
    /// responders can share this proof without reordering a peer's requests.
    /// Other live requests retain their credits and relative FIFO order ahead
    /// of any later arrival. The scan is bounded by the pending queue, and
    /// the match limit remains smaller than the queue.
    pub fn collect_same_governing(
        &mut self,
        protocol: ProtocolId,
        wire: &[u8],
        extra: &mut [Option<NativeChatPendingRequest>; NATIVE_CHAT_GOVERNING_BATCH - 1],
    ) {
        if wire.first() != Some(&CHAT_V2_GOVERNING_KIND)
            || wire.len() > CHAT_V2_GOVERNING_REQUEST_MAX_BYTES
            || !self.epoch.authorized()
            || extra.iter().all(Option::is_some)
        {
            return;
        }
        let mut free = extra.iter_mut().filter(|slot| slot.is_none());
        let parked = self.parked.len();
        let queued = self.events.len().min(GOVERNING_PENDING - parked);
        for index in 0..(parked + queued) {
            let pending = if index < parked {
                self.parked.pop_front()
            } else {
                self.events.try_recv().ok()
            };
            let Some(pending) = pending else { break };
            if !pending.is_current() {
                continue;
            }
            if pending.matches_frame(protocol, wire) {
                if let Some(slot) = free.next() {
                    *slot = Some(pending);
                    continue;
                }
            }
            // Rotate the whole old parked prefix even if every extra is
            // filled. Early return could leave a newer nonmatch ahead of it.
            self.parked.push_back(pending);
        }
    }
}

#[derive(Debug)]
pub(super) enum ReserveRefusal {
    Contended,
    Unattached,
    Retired,
    Revoked,
    AtTip,
    Full,
    Closed,
}

pub(super) fn try_reserve(
    slot: &Slot,
    protocol: ProtocolId,
    wire: &[u8],
) -> Result<(NativeChatRequestPermit, Arc<dyn RequestAuthority>), ReserveRefusal> {
    use ReserveRefusal as Refusal;
    let (queue, pending, epoch) = {
        let slot = slot.subscription.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Refusal::Contended,
            TryLockError::Poisoned(_) => Refusal::Closed,
        })?;
        let current = slot.as_ref().ok_or(Refusal::Unattached)?;
        (
            current.queue.clone(),
            current.pending.clone(),
            current.epoch.upgrade().ok_or(Refusal::Retired)?,
        )
    };
    if !epoch.authorized() {
        return Err(Refusal::Revoked);
    }
    // The original attached epoch owns the check. Do it with no slot
    // guard and before using a pending request position.
    // A false or unavailable observation grants no new admission path.
    if slot.governing
        && protocol == ProtocolId(crate::RR_PROTOCOL)
        && wire.first() == Some(&CHAT_V2_GOVERNING_KIND)
        && wire.len() <= CHAT_V2_GOVERNING_REQUEST_MAX_BYTES
        && epoch
            .omit_at_tip
            .as_ref()
            .is_some_and(|omit| omit(protocol, wire))
    {
        return Err(if epoch.authorized() {
            Refusal::AtTip
        } else {
            Refusal::Revoked
        });
    }
    let pending = pending.try_acquire_owned().map_err(|error| match error {
        TryAcquireError::NoPermits => Refusal::Full,
        TryAcquireError::Closed => Refusal::Closed,
    })?;
    let queue = queue.try_reserve_owned().map_err(|error| match error {
        mpsc::error::TrySendError::Full(_) => Refusal::Full,
        mpsc::error::TrySendError::Closed(_) => Refusal::Closed,
    })?;
    Ok((NativeChatRequestPermit { queue, pending }, epoch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keypair_from_seed, Command, MeshService, NativeTcpPreparation, RR_PROTOCOL};
    use bytes::Bytes;
    use catcoms_rt::{
        MeshTransport, ProtocolId, RequestCancellation, TransportError, CHAT_V2_GOVERNING_KIND,
        CHAT_V2_JOIN_KIND,
    };
    use std::future::Future;
    use std::time::Duration;

    #[derive(Debug)]
    struct Current(Option<RequestCancellation>);

    #[async_trait::async_trait]
    impl RequestAuthority for Current {
        fn authorized(&self) -> bool {
            self.0.as_ref().is_none_or(|scope| !scope.is_cancelled())
        }

        async fn revoked(&self) {
            if let Some(mut scope) = self.0.clone() {
                scope.cancelled().await;
            } else {
                std::future::pending::<()>().await;
            }
        }
    }

    async fn bounded<F: Future>(future: F) -> F::Output {
        tokio::time::timeout(Duration::from_secs(8), future)
            .await
            .unwrap()
    }

    #[test]
    fn native_join_no_response_age_starts_at_actor_admission() {
        use catcoms_rt::{Clock, ManualClock, REQUEST_TIMEOUT};

        let clock = ManualClock::new(1);
        let (terminal, mut observed) = tokio::sync::oneshot::channel();
        // The original command can already be waiting when the actor is
        // busy. That delay alone must not turn a prompt omission into a retry.
        clock.advance_ms(REQUEST_TIMEOUT.as_millis() as u64);
        let admitted = crate::PendingNativeJoinTiming::admitted(terminal, &clock);
        clock.advance_ms(1);
        admitted.complete_no_response(clock.monotonic_ms());
        assert_eq!(observed.try_recv().unwrap(), Duration::from_millis(1));
    }

    #[test]
    fn governing_ingress_distinguishes_queue_pressure_from_retirement() {
        let slot = Arc::new(Slot::governing());
        let reserve = || try_reserve(&slot, ProtocolId(RR_PROTOCOL), &[]);
        assert!(matches!(reserve(), Err(ReserveRefusal::Unattached)));
        let held = slot.subscription.lock().unwrap();
        assert!(matches!(reserve(), Err(ReserveRefusal::Contended)));
        drop(held);

        let (cancel, signal) = watch::channel(false);
        let receiver = NativeChatJoinIngress(Arc::downgrade(&slot))
            .try_attach(Arc::new(Current(Some(RequestCancellation::new(
                signal, None,
            )))))
            .unwrap();
        let mut admitted: Vec<_> = (0..GOVERNING_PENDING).map(|_| reserve().unwrap()).collect();
        assert!(matches!(reserve(), Err(ReserveRefusal::Full)));
        drop(admitted.pop().unwrap());
        let replacement = reserve().unwrap();
        cancel.send(true).unwrap();
        assert!(matches!(reserve(), Err(ReserveRefusal::Revoked)));
        drop((replacement, admitted, receiver));
        assert!(matches!(reserve(), Err(ReserveRefusal::Retired)));
    }

    #[test]
    fn governing_batch_skips_retired_positions_without_passing_a_live_request() {
        let slot = Arc::new(Slot::governing());
        let mut requests = NativeChatJoinIngress(Arc::downgrade(&slot))
            .try_attach(Arc::new(Current(None)))
            .unwrap();
        let proto = ProtocolId(RR_PROTOCOL);
        let wire = [CHAT_V2_GOVERNING_KIND, 1];
        let enqueue = |peer, marker| {
            let data = Bytes::copy_from_slice(&[CHAT_V2_GOVERNING_KIND, marker]);
            let (permit, _) = try_reserve(&slot, proto, &data).unwrap();
            let (responder, reply) = catcoms_rt::Responder::channel();
            permit.send(TransportEvent::Request {
                from: PeerId::from_u64(peer),
                proto,
                data,
                responder,
            });
            reply
        };
        let expired = enqueue(1, 1);
        let _second = enqueue(2, 1);
        let different = enqueue(3, 2);
        let _fourth = enqueue(4, 1);
        let held_positions: Vec<_> = (4..GOVERNING_PENDING)
            .map(|_| try_reserve(&slot, proto, &wire).unwrap())
            .collect();
        assert!(matches!(
            try_reserve(&slot, proto, &wire),
            Err(ReserveRefusal::Full)
        ));
        drop(expired);

        let second = requests.try_take_same_governing(proto, &wire).unwrap();
        assert!(
            matches!(second.event, TransportEvent::Request { from, .. } if from == PeerId::from_u64(2))
        );
        let (released_position, _) = try_reserve(&slot, proto, &wire).unwrap();
        assert!(requests.try_take_same_governing(proto, &wire).is_none());
        assert!(requests.try_take_same_governing(proto, &wire).is_none());
        assert!(matches!(
            try_reserve(&slot, proto, &wire),
            Err(ReserveRefusal::Full)
        ));

        drop(different);
        let fourth = requests.try_take_same_governing(proto, &wire).unwrap();
        assert!(
            matches!(fourth.event, TransportEvent::Request { from, .. } if from == PeerId::from_u64(4))
        );
        let (released_parked, _) = try_reserve(&slot, proto, &wire).unwrap();
        assert!(matches!(
            try_reserve(&slot, proto, &wire),
            Err(ReserveRefusal::Full)
        ));
        drop((
            second,
            fourth,
            released_position,
            released_parked,
            held_positions,
        ));

        let last_peer = u64::try_from(GOVERNING_PENDING).unwrap();
        let retired: Vec<_> = (1..last_peer).map(|peer| enqueue(peer, 1)).collect();
        let _last = enqueue(last_peer, 1);
        drop(retired);
        let last = requests.try_take_same_governing(proto, &wire).unwrap();
        assert!(
            matches!(last.event, TransportEvent::Request { from, .. } if from == PeerId::from_u64(last_peer))
        );
    }

    #[test]
    fn governing_tip_omission_uses_no_slot_and_dies_with_its_listener() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let slot = Arc::new(Slot::governing());
        let ingress = NativeChatJoinIngress(Arc::downgrade(&slot));
        let weak_slot = Arc::downgrade(&slot);
        let (retire, signal) = watch::channel(false);
        let checked = Arc::new(AtomicUsize::new(0));
        let count = checked.clone();
        let tip = [CHAT_V2_GOVERNING_KIND, 73];
        let behind = [CHAT_V2_GOVERNING_KIND, 72];
        let protocol = ProtocolId(RR_PROTOCOL);
        let original = ingress
            .try_attach_governing_checked(
                Arc::new(Current(Some(RequestCancellation::new(signal, None)))),
                move |_, wire| {
                    let slot = weak_slot.upgrade().unwrap();
                    assert!(slot.subscription.try_lock().is_ok());
                    count.fetch_add(1, Ordering::SeqCst);
                    wire == tip
                },
            )
            .unwrap();

        for _ in 0..2 {
            assert!(matches!(
                try_reserve(&slot, protocol, &tip),
                Err(ReserveRefusal::AtTip)
            ));
        }
        let paid: Vec<_> = (0..GOVERNING_PENDING)
            .map(|_| try_reserve(&slot, protocol, &behind).unwrap())
            .collect();
        assert!(matches!(
            try_reserve(&slot, protocol, &behind),
            Err(ReserveRefusal::Full)
        ));
        let before = checked.load(Ordering::SeqCst);
        let mut oversized = [0; CHAT_V2_GOVERNING_REQUEST_MAX_BYTES + 1];
        oversized[0] = CHAT_V2_GOVERNING_KIND;
        assert!(matches!(
            try_reserve(&slot, protocol, &oversized),
            Err(ReserveRefusal::Full)
        ));
        assert!(matches!(
            try_reserve(&slot, protocol, &[CHAT_V2_JOIN_KIND, 73]),
            Err(ReserveRefusal::Full)
        ));
        assert!(matches!(
            try_reserve(&slot, ProtocolId("/different-protocol"), &tip),
            Err(ReserveRefusal::Full)
        ));
        assert_eq!(checked.load(Ordering::SeqCst), before);

        retire.send_replace(true);
        assert!(matches!(
            try_reserve(&slot, protocol, &tip),
            Err(ReserveRefusal::Revoked)
        ));
        let replacement = ingress.try_attach(Arc::new(Current(None))).unwrap();
        let admitted = try_reserve(&slot, protocol, &tip).unwrap();
        assert_eq!(checked.load(Ordering::SeqCst), before);
        drop((admitted, replacement, original, paid));
    }

    #[tokio::test]
    async fn native_governing_queues_distinct_tcp_peers_and_holds_the_original_credit() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut prep = NativeTcpPreparation::new((), Arc::new(()));
        let (server, id, _) = prep
            .build(
                keypair_from_seed([118; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let peer = server.local_peer();
        let address = bounded(server.next_listen_addr()).await.unwrap();
        let connect = async |seed| {
            let (client, _, _) =
                MeshService::new_tcp_with_key(keypair_from_seed([seed; 32]).unwrap(), &[], &[])
                    .unwrap();
            bounded(client.dial(format!("{address}/p2p/{id}").parse().unwrap()))
                .await
                .unwrap();
            bounded(client.wait_for_peer_connected(peer)).await.unwrap();
            Arc::new(client)
        };
        let a = connect(119).await;
        let b = connect(120).await;
        let c = connect(121).await;
        let d = connect(122).await;
        let e = connect(123).await;
        let f = connect(124).await;
        let mut additional_peers = Vec::new();
        for index in 0..(GOVERNING_PENDING - NATIVE_CHAT_GOVERNING_BATCH) {
            additional_peers.push(connect(125 + u8::try_from(index).unwrap()).await);
        }
        let omitted = Arc::new(AtomicUsize::new(0));
        let observed_tip = omitted.clone();
        let mut governing = server
            .native_chat_governing_ingress()
            .unwrap()
            .try_attach_governing_checked(Arc::new(Current(None)), move |_, wire| {
                let omit = wire == [CHAT_V2_GOVERNING_KIND, 250];
                if omit {
                    observed_tip.fetch_add(1, Ordering::SeqCst);
                }
                omit
            })
            .unwrap();
        let mut join = server
            .native_chat_join_ingress()
            .unwrap()
            .try_attach(Arc::new(Current(None)))
            .unwrap();
        let request = |client: &Arc<MeshService>, kind, marker| {
            let client = client.clone();
            tokio::spawn(async move {
                client
                    .request_connected(
                        peer,
                        ProtocolId(RR_PROTOCOL),
                        Bytes::from(vec![kind, marker]),
                    )
                    .await
            })
        };
        let retain_lower = async |hold| {
            let (observed, result) = tokio::sync::oneshot::channel();
            server
                .cmd_tx
                .send(Command::HoldInboundRetirement { hold, observed })
                .await
                .unwrap();
            result.await.unwrap()
        };
        let take = async |receiver: &mut NativeChatJoinRequests, source, kind, marker| {
            let Some(TransportEvent::Request {
                from,
                data,
                responder,
                ..
            }) = bounded(receiver.next()).await
            else {
                panic!("expected an original native TCP request");
            };
            assert_eq!(from, source);
            assert_eq!(data.as_ref(), &[kind, marker]);
            responder
        };
        let (_live, scope) = watch::channel(false);
        for _ in 0..2 {
            let omitted = bounded(request(&a, CHAT_V2_GOVERNING_KIND, 250))
                .await
                .unwrap();
            assert!(matches!(omitted, Err(TransportError::NoResponse)));
        }
        assert_eq!(omitted.load(Ordering::SeqCst), 2);
        let (failure, ()) = bounded(async {
            tokio::join!(
                a.request_native_chat_join_connected(
                    peer,
                    Bytes::from_static(&[CHAT_V2_JOIN_KIND, 8]),
                    RequestCancellation::new(scope, None),
                ),
                async { drop(take(&mut join, a.local_peer(), CHAT_V2_JOIN_KIND, 8).await) }
            )
        })
        .await;
        assert!(matches!(failure.0, Err(TransportError::NoResponse)));
        assert!(failure
            .1
            .is_some_and(|elapsed| elapsed < catcoms_rt::REQUEST_TIMEOUT));

        bounded(async {
            while server.test_delivery_budget.peer_counts(a.local_peer()) != [0, 0] {
                tokio::task::yield_now().await;
            }
        })
        .await;
        bounded(retain_lower(true)).await;
        let reply_a = request(&a, CHAT_V2_GOVERNING_KIND, 1);
        let first = take(&mut governing, a.local_peer(), CHAT_V2_GOVERNING_KIND, 1).await;
        assert_eq!(governing.events.len(), 0);
        // The queue is empty. Only A's original paid request can cause this
        // refusal, even if a peer sends via the generic request entry point.
        assert!(matches!(
            bounded(request(&a, CHAT_V2_GOVERNING_KIND, 9))
                .await
                .unwrap(),
            Err(TransportError::NoResponse)
        ));
        let reply_b = request(&b, CHAT_V2_GOVERNING_KIND, 2);
        bounded(async {
            while governing.events.len() != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let reply_c = request(&c, CHAT_V2_GOVERNING_KIND, 1);
        bounded(async {
            while governing.events.len() != 2 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let reply_d = request(&d, CHAT_V2_GOVERNING_KIND, 3);
        bounded(async {
            while governing.events.len() != 3 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let reply_e = request(&e, CHAT_V2_GOVERNING_KIND, 1);
        bounded(async {
            while governing.events.len() != NATIVE_CHAT_GOVERNING_BATCH {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let mut additional_requests = VecDeque::new();
        for (index, client) in additional_peers.into_iter().enumerate() {
            let marker = if index < 2 {
                1
            } else {
                6 + u8::try_from(index).unwrap()
            };
            let reply = request(&client, CHAT_V2_GOVERNING_KIND, marker);
            additional_requests.push_back((client, marker, reply));
            let queued = NATIVE_CHAT_GOVERNING_BATCH + additional_requests.len();
            bounded(async {
                while governing.events.len() != queued {
                    tokio::task::yield_now().await;
                }
            })
            .await;
        }
        let proto = ProtocolId(RR_PROTOCOL);
        let wire = [CHAT_V2_GOVERNING_KIND, 1];
        // While the lead waits on the row, B keeps the front even though
        // later peers have the same proof request as the lead.
        assert!(governing.try_take_same_governing(proto, &wire).is_none());
        assert!(governing.try_take_same_governing(proto, &wire).is_none());
        assert_eq!(governing.parked.len(), 1);
        let mut extra = [const { None }; NATIVE_CHAT_GOVERNING_BATCH - 1];
        governing.collect_same_governing(proto, &wire, &mut extra);
        let [Some(c_match), Some(e_match), Some(g_match)] = extra else {
            panic!("only three additional requests share the admitted proof");
        };
        let (third, third_credit) = c_match.into_parts();
        let TransportEvent::Request {
            from,
            responder: third,
            ..
        } = third
        else {
            panic!("expected C's original TCP request");
        };
        assert_eq!(from, c.local_peer());
        let (fifth, fifth_credit) = e_match.into_parts();
        let TransportEvent::Request {
            from,
            responder: fifth,
            ..
        } = fifth
        else {
            panic!("expected E's original TCP request");
        };
        assert_eq!(from, e.local_peer());
        let (g, _, reply_g) = additional_requests.pop_front().unwrap();
        let (seventh, seventh_credit) = g_match.into_parts();
        let TransportEvent::Request {
            from,
            responder: seventh,
            ..
        } = seventh
        else {
            panic!("expected G's original TCP request");
        };
        assert_eq!(from, g.local_peer());
        // Nonmatching and over-batch peers keep their places. Their credits
        // and the three shared responders still fill the pending queue.
        assert_eq!(governing.events.len(), 0);
        assert_eq!(governing.parked.len(), 2 + additional_requests.len());
        assert!(matches!(
            bounded(request(&f, CHAT_V2_GOVERNING_KIND, 9))
                .await
                .unwrap(),
            Err(TransportError::NoResponse)
        ));
        assert!(governing.events.is_empty());
        assert_eq!(
            server.test_delivery_budget.peer_counts(f.local_peer()),
            [0, 0]
        );
        assert!(matches!(
            bounded(request(&f, CHAT_V2_GOVERNING_KIND, 250))
                .await
                .unwrap(),
            Err(TransportError::NoResponse)
        ));
        assert_eq!(omitted.load(Ordering::SeqCst), 3);
        first.try_respond(Bytes::from_static(b"A")).unwrap();
        assert_eq!(bounded(reply_a).await.unwrap().unwrap().as_ref(), b"A");
        bounded(async {
            while retain_lower(true).await != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert_eq!(
            server.test_delivery_budget.peer_counts(a.local_peer()),
            [1, 0]
        );
        // B can use its other ordinary request credit for Join even
        // while all eight pending governing positions are held.
        let welcome = request(&b, CHAT_V2_JOIN_KIND, 4);
        take(&mut join, b.local_peer(), CHAT_V2_JOIN_KIND, 4)
            .await
            .try_respond(Bytes::from_static(b"Welcome"))
            .unwrap();
        assert_eq!(
            bounded(welcome).await.unwrap().unwrap().as_ref(),
            b"Welcome"
        );
        take(&mut governing, b.local_peer(), CHAT_V2_GOVERNING_KIND, 2)
            .await
            .try_respond(Bytes::from_static(b"B"))
            .unwrap();
        // Capacity is now available, but the actual lower writer still
        // owns A's original charge through transport retirement.
        assert!(matches!(
            bounded(request(&a, CHAT_V2_GOVERNING_KIND, 9))
                .await
                .unwrap(),
            Err(TransportError::NoResponse)
        ));
        let reply_f = request(&f, CHAT_V2_GOVERNING_KIND, 9);
        third.try_respond(Bytes::from_static(b"C")).unwrap();
        fifth.try_respond(Bytes::from_static(b"E")).unwrap();
        seventh.try_respond(Bytes::from_static(b"G")).unwrap();
        drop(third_credit);
        drop(fifth_credit);
        drop(seventh_credit);
        assert_eq!(bounded(reply_b).await.unwrap().unwrap().as_ref(), b"B");
        assert_eq!(bounded(reply_c).await.unwrap().unwrap().as_ref(), b"C");
        take(&mut governing, d.local_peer(), CHAT_V2_GOVERNING_KIND, 3)
            .await
            .try_respond(Bytes::from_static(b"D"))
            .unwrap();
        assert_eq!(bounded(reply_g).await.unwrap().unwrap().as_ref(), b"G");
        for (client, marker, reply) in additional_requests {
            take(
                &mut governing,
                client.local_peer(),
                CHAT_V2_GOVERNING_KIND,
                marker,
            )
            .await
            .try_respond(Bytes::from_static(b"Queued"))
            .unwrap();
            assert_eq!(bounded(reply).await.unwrap().unwrap().as_ref(), b"Queued");
        }
        take(&mut governing, f.local_peer(), CHAT_V2_GOVERNING_KIND, 9)
            .await
            .try_respond(Bytes::from_static(b"F"))
            .unwrap();
        assert_eq!(bounded(reply_d).await.unwrap().unwrap().as_ref(), b"D");
        assert_eq!(bounded(reply_e).await.unwrap().unwrap().as_ref(), b"E");
        assert_eq!(bounded(reply_f).await.unwrap().unwrap().as_ref(), b"F");
        bounded(retain_lower(false)).await;
        assert_eq!(
            server.test_delivery_budget.peer_counts(a.local_peer()),
            [0, 0]
        );
        let retry = request(&a, CHAT_V2_GOVERNING_KIND, 5);
        take(&mut governing, a.local_peer(), CHAT_V2_GOVERNING_KIND, 5)
            .await
            .try_respond(Bytes::from_static(b"A again"))
            .unwrap();
        assert_eq!(bounded(retry).await.unwrap().unwrap().as_ref(), b"A again");
    }

    #[tokio::test]
    async fn native_join_continuation_keeps_the_original_tcp_credit_and_fifo() {
        let mut prep = NativeTcpPreparation::new((), Arc::new(()));
        let (server, id, _) = prep
            .build(
                keypair_from_seed([119; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let ingress = server.native_chat_join_ingress().unwrap();
        let slot = ingress.0.upgrade().unwrap();
        let mut requests = ingress.try_attach(Arc::new(Current(None))).unwrap();
        let (client, _) = MeshService::new_tcp(None, &[]).unwrap();
        let client = Arc::new(client);
        let address = bounded(server.next_listen_addr()).await.unwrap();
        bounded(client.dial(format!("{address}/p2p/{id}").parse().unwrap()))
            .await
            .unwrap();
        let peer = server.local_peer();
        let requester = client.local_peer();
        bounded(client.wait_for_peer_connected(peer)).await.unwrap();
        let proto = ProtocolId(RR_PROTOCOL);
        let wire = Bytes::from_static(&[CHAT_V2_JOIN_KIND, 16]);
        let request = || {
            let client = client.clone();
            let wire = wire.clone();
            tokio::spawn(async move { client.request_connected(peer, proto, wire).await })
        };
        let first = request();
        let Some(TransportEvent::Request {
            data: first_frame,
            responder,
            ..
        }) = bounded(requests.next()).await
        else {
            panic!("original TCP Join did not arrive");
        };
        let lease = responder
            .original_connection()
            .expect("original Join lease");
        let reply = Bytes::from_static(b"original");
        responder.try_respond(reply.clone()).unwrap();
        assert_eq!(bounded(first).await.unwrap().unwrap(), reply);
        assert!(requests
            .try_take_same_join(requester, &lease, wire.clone())
            .is_none());

        let different_lease = ConnectionLease::default();
        for (expected_peer, expected_lease, expected_wire) in [
            (peer, &lease, wire.clone()),
            (requester, &different_lease, wire.clone()),
            (
                requester,
                &lease,
                Bytes::from_static(&[CHAT_V2_JOIN_KIND, 17]),
            ),
        ] {
            let retry = request();
            bounded(async {
                while requests.events.is_empty() {
                    tokio::task::yield_now().await;
                }
            })
            .await;
            assert!(requests
                .try_take_same_join(expected_peer, expected_lease, expected_wire)
                .is_none());
            assert!(matches!(
                try_reserve(&slot, proto, &wire),
                Err(ReserveRefusal::Full)
            ));
            // A nonmatch keeps its waiting credit and original FIFO position.
            let Some(TransportEvent::Request {
                from,
                data,
                responder,
                ..
            }) = bounded(requests.next()).await
            else {
                panic!("wrong original event");
            };
            assert_eq!(from, requester);
            assert_eq!(data, wire);
            responder.try_respond(reply.clone()).unwrap();
            assert_eq!(bounded(retry).await.unwrap().unwrap(), reply);
            drop(data);
            bounded(async {
                while server.test_delivery_budget.peer_counts(requester) != [1, 0] {
                    tokio::task::yield_now().await;
                }
            })
            .await;
        }

        let (other, _) = MeshService::new_tcp(None, &[]).unwrap();
        bounded(other.dial(format!("{address}/p2p/{id}").parse().unwrap()))
            .await
            .unwrap();
        bounded(other.wait_for_peer_connected(peer)).await.unwrap();
        let second = request();
        bounded(async {
            while requests.events.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert_eq!(server.test_delivery_budget.peer_counts(requester), [2, 0]);
        let Some(TransportEvent::Request {
            from,
            data: active_frame,
            responder: active_reply,
            ..
        }) = requests.try_take_same_join(requester, &lease, first_frame)
        else {
            panic!("exact retry did not enter service");
        };
        assert_eq!(from, requester);
        assert_eq!(active_frame, wire);
        assert_eq!(server.test_delivery_budget.peer_counts(requester), [1, 0]);

        // The second handler still owns its responder and frame. One later
        // request can wait now that both of the retired owners are gone.
        let third = request();
        bounded(async {
            while requests.events.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert_eq!(server.test_delivery_budget.peer_counts(requester), [2, 0]);
        assert!(matches!(
            try_reserve(&slot, proto, &wire),
            Err(ReserveRefusal::Full)
        ));
        assert!(matches!(
            bounded(other.request_connected(peer, proto, wire.clone())).await,
            Err(TransportError::NoResponse)
        ));
        assert_eq!(requests.events.len(), 1);
        active_reply.try_respond(reply.clone()).unwrap();
        drop(active_frame);
        assert_eq!(bounded(second).await.unwrap().unwrap(), reply);
        let Some(TransportEvent::Request {
            from,
            data,
            responder,
            ..
        }) = bounded(requests.next()).await
        else {
            panic!("queued third request did not receive its ordinary turn");
        };
        assert_eq!(from, requester);
        assert_eq!(data, wire);
        responder.try_respond(reply.clone()).unwrap();
        drop(data);
        assert_eq!(bounded(third).await.unwrap().unwrap(), reply);
        bounded(async {
            while server.test_delivery_budget.peer_counts(requester) != [0, 0] {
                tokio::task::yield_now().await;
            }
        })
        .await;
    }

    #[tokio::test]
    async fn native_join_transport_dispatch_preserves_original_epoch_and_ordinary_stream() {
        let mut prep = NativeTcpPreparation::new((), Arc::new(()));
        let (server, id, _) = prep
            .build(
                keypair_from_seed([117; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let (client, _) = MeshService::new_tcp(None, &[]).unwrap();
        assert!(client.native_chat_join_ingress().is_none());
        assert!(client.native_chat_governing_ingress().is_none());
        let address = bounded(server.next_listen_addr()).await.unwrap();
        bounded(client.dial(format!("{address}/p2p/{id}").parse().unwrap()))
            .await
            .unwrap();
        let from = client.local_peer();
        let peer = server.local_peer();
        bounded(client.wait_for_peer_connected(peer)).await.unwrap();
        let join = || {
            client.request_connected(
                peer,
                ProtocolId(RR_PROTOCOL),
                Bytes::from_static(&[CHAT_V2_JOIN_KIND, 7]),
            )
        };
        assert!(matches!(
            bounded(join()).await,
            Err(TransportError::NoResponse)
        ));

        let ingress = server.native_chat_join_ingress().unwrap();
        let (retire, active) = watch::channel(false);
        let mut original = ingress
            .try_attach(Arc::new(Current(Some(RequestCancellation::new(
                active, None,
            )))))
            .unwrap();
        assert!(ingress.try_attach(Arc::new(Current(None))).is_none());
        let wait = async {
            let Some(TransportEvent::Request {
                from: source,
                data,
                responder,
                ..
            }) = original.next().await
            else {
                panic!("original native ingress request");
            };
            assert_eq!(source, from);
            assert_eq!(data.as_ref(), &[CHAT_V2_JOIN_KIND, 7]);
            retire.send_replace(true);
            let current = ingress.try_attach(Arc::new(Current(None))).unwrap();
            assert!(!responder.is_current());
            assert!(responder
                .try_respond(Bytes::from_static(b"old Welcome"))
                .is_err());
            assert!(original.next().await.is_none());
            current
        };
        let (retired, mut current) = bounded(async { tokio::join!(join(), wait) }).await;
        assert!(matches!(retired, Err(TransportError::NoResponse)));
        drop(original);

        let serve = async {
            let Some(TransportEvent::Request { responder, .. }) = current.next().await else {
                panic!("replacement native ingress request");
            };
            responder
                .try_respond(Bytes::from_static(b"Welcome"))
                .unwrap();
        };
        // Keep this exact receiver live until after the actual lower reply.
        let (response, ()) = bounded(async { tokio::join!(join(), serve) }).await;
        assert_eq!(response.unwrap().as_ref(), b"Welcome");
        let governing = server.native_chat_governing_ingress().unwrap();
        let mut governance = governing.try_attach(Arc::new(Current(None))).unwrap();
        let handle_governance = async {
            let Some(TransportEvent::Request {
                from: source,
                data,
                responder,
                ..
            }) = governance.next().await
            else {
                panic!("native governing request");
            };
            assert_eq!(source, from);
            assert_eq!(data.as_ref(), &[CHAT_V2_GOVERNING_KIND, 3]);
            responder
                .try_respond(Bytes::from_static(b"governing successor"))
                .unwrap();
        };
        let request = client.request_connected(
            peer,
            ProtocolId(RR_PROTOCOL),
            Bytes::from_static(&[CHAT_V2_GOVERNING_KIND, 3]),
        );
        let (response, ()) = bounded(async { tokio::join!(request, handle_governance) }).await;
        assert_eq!(response.unwrap().as_ref(), b"governing successor");
        drop(current);

        bounded(async {
            while server.test_delivery_budget.peer_counts(from) != [0, 0] {
                tokio::task::yield_now().await;
            }
        })
        .await;
        // No production owner reads this mesh's ordinary stream. A kind without
        // its own lane is refused instead of holding a credit there.
        let ordinary =
            client.request_connected(peer, ProtocolId(RR_PROTOCOL), Bytes::from_static(&[45]));
        assert!(matches!(
            bounded(ordinary).await,
            Err(TransportError::NoResponse)
        ));
        assert_eq!(server.test_delivery_budget.peer_counts(from), [0, 0]);
        // Connection state still uses that stream in its original order.
        assert!(matches!(
            bounded(server.next_event()).await,
            Some(TransportEvent::PeerConnected(source)) if source == from
        ));
        let mut final_receiver = ingress.try_attach(Arc::new(Current(None))).unwrap();
        drop(server);
        assert!(bounded(governance.next()).await.is_none());
        assert!(bounded(final_receiver.next()).await.is_none());
        assert!(ingress.try_attach(Arc::new(Current(None))).is_none());
    }

    /// Nothing reads a native mesh's ordinary events, so an unlaned request
    /// must hold no credit there. A legacy mesh still delivers the same kind.
    #[tokio::test]
    async fn native_mesh_refuses_a_request_kind_without_its_own_lane_before_charging() {
        let listen: [libp2p::Multiaddr; 1] = ["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut prep = NativeTcpPreparation::new((), Arc::new(()));
        let (native, native_id, _) = prep
            .build(keypair_from_seed([126; 32]).unwrap(), &listen, &[])
            .unwrap();
        let (legacy, legacy_id, _) =
            MeshService::new_tcp_with_key(keypair_from_seed([127; 32]).unwrap(), &listen, &[])
                .unwrap();
        let (client, _) = MeshService::new_tcp(None, &[]).unwrap();
        for (server, id) in [(&native, native_id), (&legacy, legacy_id)] {
            let address = bounded(server.next_listen_addr()).await.unwrap();
            bounded(client.dial(format!("{address}/p2p/{id}").parse().unwrap()))
                .await
                .unwrap();
            bounded(client.wait_for_peer_connected(server.local_peer()))
                .await
                .unwrap();
        }
        let from = client.local_peer();
        let send = |peer: PeerId, wire: &'static [u8]| {
            client.request_connected(peer, ProtocolId(RR_PROTOCOL), Bytes::from_static(wire))
        };
        // Empty, ordinary, reserved maintenance and unknown kinds. More than one
        // peer's three credits, so a leak would also stop the request below.
        let unlaned: [&'static [u8]; 6] = [&[], &[0, 1], &[2, 1], &[8, 1], &[45, 1], &[255, 1]];
        for wire in unlaned {
            assert!(
                matches!(
                    bounded(send(native.local_peer(), wire)).await,
                    Err(TransportError::NoResponse)
                ),
                "{wire:?} was not refused"
            );
            assert_eq!(
                native.test_delivery_budget.peer_counts(from),
                [0, 0],
                "{wire:?} kept a credit"
            );
        }
        assert_eq!(native.test_delivery_budget.held_records(), 0);

        // The same peer can still use a real lane.
        let mut governing = native
            .native_chat_governing_ingress()
            .unwrap()
            .try_attach(Arc::new(Current(None)))
            .unwrap();
        let serve = async {
            let Some(TransportEvent::Request { responder, .. }) = governing.next().await else {
                panic!("native governing request");
            };
            responder
                .try_respond(Bytes::from_static(b"governing"))
                .unwrap();
        };
        let (reply, ()) = bounded(async {
            tokio::join!(
                send(native.local_peer(), &[CHAT_V2_GOVERNING_KIND, 1]),
                serve
            )
        })
        .await;
        assert_eq!(reply.unwrap().as_ref(), b"governing");

        // A legacy mesh still charges and delivers an ordinary kind.
        let serve = async {
            while let Some(event) = legacy.next_event().await {
                if let TransportEvent::Request {
                    data, responder, ..
                } = event
                {
                    assert_eq!(data.as_ref(), &[45, 1]);
                    assert_eq!(legacy.test_delivery_budget.peer_counts(from), [1, 0]);
                    responder
                        .try_respond(Bytes::from_static(b"ordinary"))
                        .unwrap();
                    return;
                }
            }
            panic!("legacy ordinary request");
        };
        let (reply, ()) =
            bounded(async { tokio::join!(send(legacy.local_peer(), &[45, 1]), serve) }).await;
        assert_eq!(reply.unwrap().as_ref(), b"ordinary");
    }
}
