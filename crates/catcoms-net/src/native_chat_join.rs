//! Dedicated, bounded admission for Chat V2 requests on the original native mesh.
catcoms_rt::redacted_debug! {
    NativeChatJoinRequests;
}

use catcoms_rt::{RequestAuthority, TransportEvent};
use std::sync::{Arc, Mutex, TryLockError, Weak};
use tokio::sync::{mpsc, watch};

pub(super) struct Slot {
    pub(super) subscription: Mutex<Option<Subscription>>,
    pending: usize,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            subscription: Mutex::new(None),
            pending: 1,
        }
    }
}

impl Slot {
    pub(super) fn governing() -> Self {
        // Keep a second authenticated peer waiting on this one lane. The
        // delivery budget still charges every queued and lower-owned request.
        Self {
            pending: 2,
            ..Self::default()
        }
    }
}

pub(super) struct Subscription {
    queue: mpsc::Sender<TransportEvent>,
    epoch: Weak<Epoch>,
}

#[derive(Debug)]
struct Epoch {
    authority: Arc<dyn RequestAuthority>,
    lifetime: watch::Receiver<()>,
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
        use NativeChatIngressAttachRefusal as Refusal;
        if !authority.authorized() {
            return Err(Refusal::Revoked);
        }
        let slot = self.0.upgrade().ok_or(Refusal::Closed)?;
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
        });
        let previous = held.replace(Subscription {
            queue,
            epoch: Arc::downgrade(&epoch),
        });
        drop(held);
        drop(previous);
        Ok(NativeChatJoinRequests {
            _owner: owner,
            events,
            epoch,
        })
    }
}

/// One original registration. Dropping it revokes the exact ingress for
/// requests that are queued, being handled, or awaiting the lower send.
pub struct NativeChatJoinRequests {
    // Close the original epoch before discarding any queued request bytes.
    _owner: watch::Sender<()>,
    events: mpsc::Receiver<TransportEvent>,
    epoch: Arc<Epoch>,
}

impl NativeChatJoinRequests {
    pub async fn next(&mut self) -> Option<TransportEvent> {
        loop {
            let event = tokio::select! {
                biased;
                _ = self.epoch.revoked() => None,
                event = self.events.recv() => event,
            };
            let event = event?;
            if matches!(&event, TransportEvent::Request { responder, .. } if responder.is_current())
            {
                return Some(event);
            }
        }
    }
}

#[derive(Debug)]
pub(super) enum ReserveRefusal {
    Contended,
    Unattached,
    Retired,
    Revoked,
    Full,
    Closed,
}

pub(super) fn try_reserve(
    slot: &Slot,
) -> Result<(mpsc::OwnedPermit<TransportEvent>, Arc<dyn RequestAuthority>), ReserveRefusal> {
    use ReserveRefusal as Refusal;
    let (queue, epoch) = {
        let slot = slot.subscription.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Refusal::Contended,
            TryLockError::Poisoned(_) => Refusal::Closed,
        })?;
        let current = slot.as_ref().ok_or(Refusal::Unattached)?;
        (
            current.queue.clone(),
            current.epoch.upgrade().ok_or(Refusal::Retired)?,
        )
    };
    if !epoch.authorized() {
        return Err(Refusal::Revoked);
    }
    let permit = queue.try_reserve_owned().map_err(|error| match error {
        mpsc::error::TrySendError::Full(_) => Refusal::Full,
        mpsc::error::TrySendError::Closed(_) => Refusal::Closed,
    })?;
    Ok((permit, epoch))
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
    fn governing_ingress_distinguishes_queue_pressure_from_retirement() {
        let slot = Arc::new(Slot::governing());
        assert!(matches!(
            try_reserve(&slot),
            Err(ReserveRefusal::Unattached)
        ));
        let held = slot.subscription.lock().unwrap();
        assert!(matches!(try_reserve(&slot), Err(ReserveRefusal::Contended)));
        drop(held);

        let (cancel, signal) = watch::channel(false);
        let receiver = NativeChatJoinIngress(Arc::downgrade(&slot))
            .try_attach(Arc::new(Current(Some(RequestCancellation::new(
                signal, None,
            )))))
            .unwrap();
        let first = try_reserve(&slot).unwrap();
        let second = try_reserve(&slot).unwrap();
        assert!(matches!(try_reserve(&slot), Err(ReserveRefusal::Full)));
        drop(first);
        let replacement = try_reserve(&slot).unwrap();
        cancel.send(true).unwrap();
        assert!(matches!(try_reserve(&slot), Err(ReserveRefusal::Revoked)));
        drop((replacement, second, receiver));
        assert!(matches!(try_reserve(&slot), Err(ReserveRefusal::Retired)));
    }

    #[tokio::test]
    async fn native_governing_queues_distinct_tcp_peers_and_holds_the_original_credit() {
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
        let mut governing = server
            .native_chat_governing_ingress()
            .unwrap()
            .try_attach(Arc::new(Current(None)))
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
        let reply_c = request(&c, CHAT_V2_GOVERNING_KIND, 3);
        bounded(async {
            while governing.events.len() != 2 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let second = take(&mut governing, b.local_peer(), CHAT_V2_GOVERNING_KIND, 2).await;
        first.try_respond(Bytes::from_static(b"A")).unwrap();
        assert_eq!(bounded(reply_a).await.unwrap().unwrap().as_ref(), b"A");
        bounded(async {
            while retain_lower(true).await != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert_eq!(governing.events.len(), 1);
        assert_eq!(
            server.test_delivery_budget.peer_counts(a.local_peer()),
            [1, 0]
        );
        assert!(matches!(
            bounded(request(&a, CHAT_V2_GOVERNING_KIND, 9))
                .await
                .unwrap(),
            Err(TransportError::NoResponse)
        ));
        // B can use its other ordinary request credit on a different lane.
        let welcome = request(&b, CHAT_V2_JOIN_KIND, 4);
        take(&mut join, b.local_peer(), CHAT_V2_JOIN_KIND, 4)
            .await
            .try_respond(Bytes::from_static(b"Welcome"))
            .unwrap();
        assert_eq!(
            bounded(welcome).await.unwrap().unwrap().as_ref(),
            b"Welcome"
        );
        second.try_respond(Bytes::from_static(b"B")).unwrap();
        take(&mut governing, c.local_peer(), CHAT_V2_GOVERNING_KIND, 3)
            .await
            .try_respond(Bytes::from_static(b"C"))
            .unwrap();
        assert_eq!(bounded(reply_b).await.unwrap().unwrap().as_ref(), b"B");
        assert_eq!(bounded(reply_c).await.unwrap().unwrap().as_ref(), b"C");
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

        let serve_ordinary = async {
            while let Some(event) = server.next_event().await {
                if let TransportEvent::Request {
                    data, responder, ..
                } = event
                {
                    assert_eq!(data.as_ref(), &[45]);
                    responder
                        .try_respond(Bytes::from_static(b"ordinary"))
                        .unwrap();
                    return;
                }
            }
            panic!("ordinary ingress request");
        };
        let ordinary =
            client.request_connected(peer, ProtocolId(RR_PROTOCOL), Bytes::from_static(&[45]));
        let (response, ()) = bounded(async { tokio::join!(ordinary, serve_ordinary) }).await;
        assert_eq!(response.unwrap().as_ref(), b"ordinary");
        let mut final_receiver = ingress.try_attach(Arc::new(Current(None))).unwrap();
        drop(server);
        assert!(bounded(governance.next()).await.is_none());
        assert!(bounded(final_receiver.next()).await.is_none());
        assert!(ingress.try_attach(Arc::new(Current(None))).is_none());
    }
}
