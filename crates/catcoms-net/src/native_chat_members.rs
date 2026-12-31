//! One bounded ordinary-member gossip receiver on the original native mesh.
catcoms_rt::redacted_debug! {
    NativeChatMemberIngress;
    NativeChatMemberGossip;
    NativeChatMemberGossipEvent;
    NativeChatMemberFrame;
}

use std::sync::{Arc, Weak};

use bytes::Bytes;
use catcoms_rt::{
    Clock, ConnectionLease, PeerId, RequestAuthority, RequestCancellation, SystemClock, Topic,
    MAX_PUBLISH_ONCE_BYTES,
};
use tokio::sync::{mpsc, oneshot, watch, OwnedSemaphorePermit, Semaphore};

use crate::{event_dispatch, Command};
mod workspace_fragments;

// Let a small burst queue behind a receiver verifying and saving a frame.
// Every queued frame still pays for its bytes and record in the shared budget.
const INBOX_SLOTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NativeChatMemberGossipError {
    #[error("the original gossip receiver is busy")]
    Busy,
    #[error("invalid member gossip topic or frame bound")]
    Bounds,
    #[error("the original member gossip receiver retired")]
    Revoked,
    #[error("the original native mesh closed")]
    Closed,
    #[error("the native mesh refused to subscribe")]
    Subscribe,
}

/// Each lane occupies one fixed subscription on the original physical mesh.
/// Sharing the transport keeps paths alive without letting workspace traffic
/// evict chat or lend its carrier as a chat dependency-request credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GossipLane {
    Chat,
    Workspace,
}
impl GossipLane {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Chat => 0,
            Self::Workspace => 1,
        }
    }
}
/// Check an existing signed Discovery grant before paying for a publisher's
/// inbox record. The mesh actor may only use a nonblocking, in-memory lookup.
pub type WorkspaceContactLookup =
    Arc<dyn Fn(PeerId, &ConnectionLease) -> Option<Arc<dyn RequestAuthority>> + Send + Sync>;
#[derive(Clone)]
struct WorkspacePublishers {
    scheduler: Option<Arc<std::sync::OnceLock<super::MemberDiscovery>>>,
    founder: Option<PeerId>,
    contacts: Option<WorkspaceContactLookup>,
}
impl WorkspacePublishers {
    fn grant(
        &self,
        publisher: PeerId,
        carrier: PeerId,
        connection: &ConnectionLease,
    ) -> Option<Option<Arc<dyn RequestAuthority>>> {
        if Some(publisher) == self.founder {
            return Some(None);
        }
        if publisher != carrier {
            return None;
        }
        (self.contacts.as_ref()?)(publisher, connection)
            .filter(|grant| grant.authorized())
            .map(Some)
    }
}
/// Weak capture of one native actor. It holds no event inbox or actor owner.
#[derive(Clone)]
pub struct NativeChatMemberIngress {
    pub(super) lane: GossipLane,
    pub(super) commands: mpsc::WeakSender<Command>,
    pub(super) slot: Weak<Semaphore>,
}

impl NativeChatMemberIngress {
    /// Subscribe to the host's exact blinded topic. The host supplies and funds
    /// the original selected lifetime and frame bound before capturing this.
    pub async fn open(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
    ) -> Result<NativeChatMemberGossip, NativeChatMemberGossipError> {
        self.open_for(topic, maximum, scope, true, None).await
    }
    async fn open_for(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
        receive: bool,
        publisher: Option<WorkspacePublishers>,
    ) -> Result<NativeChatMemberGossip, NativeChatMemberGossipError> {
        use NativeChatMemberGossipError as Error;
        if topic.as_bytes().len() != 32 || maximum == 0 || maximum > MAX_PUBLISH_ONCE_BYTES {
            return Err(Error::Bounds);
        }
        if scope.is_cancelled() {
            return Err(Error::Revoked);
        }
        let permit = self
            .slot
            .upgrade()
            .ok_or(Error::Closed)?
            .try_acquire_owned()
            .map_err(|_| Error::Busy)?;
        let commands = self.commands.upgrade().ok_or(Error::Closed)?;
        let (owner, negative) = watch::channel(());
        let original = Arc::new(Original {
            lane: self.lane,
            negative,
            scope,
            slot: self.slot,
        });
        // A signed workspace revision can occupy sixteen physical mesh frames.
        // Reserve room for one complete legal burst behind ordinary delayed traffic.
        // Every fragment still charges the existing actor byte and record budget.
        let slots = match (self.lane, &publisher) {
            (GossipLane::Workspace, Some(policy)) => {
                let burst = maximum.div_ceil(workspace_fragments::PAYLOAD);
                INBOX_SLOTS
                    + burst
                        * if policy.contacts.is_some() {
                            2 + usize::from(policy.founder.is_some())
                        } else {
                            1
                        }
            }
            _ => INBOX_SLOTS,
        };
        let (sender, receiver) = mpsc::channel(slots);
        let (loss, loss_receiver) = watch::channel(());
        let losses = Arc::new(PendingLosses::default());
        let (reply, opened) = oneshot::channel();
        let (interested, subscribers) = watch::channel(false);
        let registration = Registration {
            interested,
            subscribers: Default::default(),
            ordinary_slots: Default::default(),
            receive,
            publisher,
            topic: Topic::new(Bytes::copy_from_slice(topic.as_bytes())),
            maximum,
            original: original.clone(),
            sender,
            loss,
            losses: losses.clone(),
            _permit: permit,
        };
        commands
            .try_send(Command::OpenNativeChatMemberGossip {
                registration,
                reply,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => Error::Busy,
                mpsc::error::TrySendError::Closed(_) => Error::Closed,
            })?;
        drop(commands);
        opened.await.map_err(|_| Error::Closed)??;
        if !original.is_current_cached() {
            return Err(Error::Revoked);
        }
        Ok(NativeChatMemberGossip {
            _owner: owner,
            receiver,
            loss: loss_receiver,
            losses,
            subscribers,
            original,
        })
    }

    pub fn owns_frame(&self, frame: &NativeChatMemberFrame) -> bool {
        self.slot.ptr_eq(&frame.observation.original.slot) && frame.observation.is_current_cached()
    }
}

pub(super) struct Original {
    pub(super) lane: GossipLane,
    negative: watch::Receiver<()>,
    scope: RequestCancellation,
    slot: Weak<Semaphore>,
}

impl Original {
    pub(super) fn is_current_cached(&self) -> bool {
        self.negative.has_changed().is_ok()
            && self.slot.strong_count() != 0
            && !self.scope.is_cancelled()
    }

    pub(super) async fn retired(&self) {
        let mut negative = self.negative.clone();
        let mut scope = self.scope.clone();
        tokio::select! {
            _ = negative.changed() => {},
            _ = scope.cancelled() => {},
        }
    }
}

/// Publishers whose dropped frames the receiver has not been told about yet.
///
/// A receiver saving one frame can miss losses from several publishers. Each
/// one needs its own recovery turn, so a later loss must not overwrite an
/// earlier one. Every entry is a scheduling hint that grants nothing.
#[derive(Default)]
struct PendingLosses(std::sync::Mutex<PendingLossSet>);

#[derive(Default)]
struct PendingLossSet {
    // Oldest first, without repeats, so a noisy publisher holds one place.
    publishers: std::collections::VecDeque<PeerId>,
    // A loss with no usable publisher, or one that arrived at capacity. The
    // receiver answers it with an ordinary sweep.
    unattributed: bool,
}

impl PendingLosses {
    // Enough for every member of a large group to lose a frame during one
    // slow save. Publishers are remote input, so the queue needs a limit.
    const MAX_PUBLISHERS: usize = 64;

    // No critical section can panic part way through an update, so a poisoned
    // lock still holds usable hints.
    fn lock(&self) -> std::sync::MutexGuard<'_, PendingLossSet> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn note(&self, publisher: Option<PeerId>) {
        let mut pending = self.lock();
        match publisher {
            Some(peer) if pending.publishers.contains(&peer) => {}
            Some(peer) if pending.publishers.len() < Self::MAX_PUBLISHERS => {
                pending.publishers.push_back(peer);
            }
            _ => pending.unattributed = true,
        }
    }

    /// The outer option says whether a hint was waiting. The inner one is its
    /// publisher, when that is known.
    fn take(&self) -> Option<Option<PeerId>> {
        let mut pending = self.lock();
        if let Some(peer) = pending.publishers.pop_front() {
            return Some(Some(peer));
        }
        std::mem::take(&mut pending.unattributed).then_some(None)
    }
}

/// Original subscribed inbox. Dropping it revokes already handed-off packets
/// before dropping queued data. The actor removes this subscription on wake.
pub struct NativeChatMemberGossip {
    _owner: watch::Sender<()>,
    subscribers: watch::Receiver<bool>,
    receiver: mpsc::Receiver<NativeChatMemberFrame>,
    // Wakes `next`. The hints themselves are in `losses`, which is always
    // updated before this signal.
    loss: watch::Receiver<()>,
    losses: Arc<PendingLosses>,
    original: Arc<Original>,
}

pub enum NativeChatMemberGossipEvent {
    Frame(NativeChatMemberFrame),
    /// A dropped frame can supply the original gossip publisher as a
    /// scheduling hint. This carries no author, membership or route proof.
    RecoveryNeeded(Option<PeerId>),
}

impl NativeChatMemberGossip {
    /// Waits for the next frame or recovery hint. Hints come first, one per
    /// call. Dropping the future loses neither, because a hint is only taken
    /// when it is returned.
    pub async fn next(&mut self) -> Option<NativeChatMemberGossipEvent> {
        loop {
            // Retirement outranks hints that were already waiting.
            if !self.original.is_current_cached() {
                return None;
            }
            // Several losses can share one wake, so drain them before waiting.
            if let Some(publisher) = self.losses.take() {
                return Some(NativeChatMemberGossipEvent::RecoveryNeeded(publisher));
            }
            tokio::select! {
                biased;
                _ = self.original.retired() => return None,
                // This wake can belong to a hint taken above, so check again.
                result = self.loss.changed() => result.ok()?,
                frame = self.receiver.recv() => return frame.map(|mut frame| {
                    frame._publisher_slot.take();
                    NativeChatMemberGossipEvent::Frame(frame)
                }),
            }
        }
    }
}

/// Bounded ciphertext on the original authenticated carrier and registration.
/// The mesh origin is routing data. Core still verifies the signed author.
pub struct NativeChatMemberFrame {
    // Only queued physical fragments occupy an individual publisher's turn.
    _publisher_slot: Option<OwnedSemaphorePermit>,
    topic: Topic,
    from: PeerId,
    data: Bytes,
    observation: NativeChatMemberFrameObservation,
    budget: Weak<event_dispatch::Budget>,
}

impl NativeChatMemberFrame {
    pub fn observe(&self) -> NativeChatMemberFrameObservation {
        self.observation.clone()
    }

    pub fn current_data(&self) -> Option<(&Topic, PeerId, &[u8])> {
        self.observation
            .is_current_cached()
            .then_some((&self.topic, self.from, self.data.as_ref()))
    }
}

/// The exact receive epoch and carrier negative, with no ciphertext lease.
#[derive(Clone)]
pub struct NativeChatMemberFrameObservation {
    peer: PeerId,
    workspace_grant: Option<Arc<dyn RequestAuthority>>,
    carrier: ConnectionLease,
    original: Arc<Original>,
}

impl std::fmt::Debug for NativeChatMemberFrameObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeChatMemberFrameObservation")
            .finish_non_exhaustive()
    }
}

impl NativeChatMemberFrameObservation {
    pub fn is_current_cached(&self) -> bool {
        self.original.is_current_cached()
            && self.carrier.is_live()
            && self
                .workspace_grant
                .as_ref()
                .is_none_or(|grant| grant.authorized())
    }

    pub(super) fn carrier_data(&self) -> Option<(PeerId, &ConnectionLease)> {
        (self.original.lane == GossipLane::Chat && self.is_current_cached())
            .then_some((self.peer, &self.carrier))
    }

    pub(super) async fn retired(&self) {
        tokio::select! {
            _ = self.original.retired() => {}
            _ = self.carrier.revoked() => {}
            _ = async{if let Some(grant)=&self.workspace_grant{grant.revoked().await}else{std::future::pending().await}}=>{}
        }
    }
}

/// An independently retired and paid inbox for encrypted workspace documents.
/// Its frames have no conversion into an ordinary chat carrier observation.
#[derive(Clone, Debug)]
pub struct NativeWorkspaceIngress {
    pub(super) lane: NativeChatMemberIngress,
    pub(super) publish_slots: Weak<Semaphore>,
}
pub struct NativeWorkspaceGossip {
    receiver: NativeChatMemberGossip,
    topic: Topic,
    outbound: super::publication::Outbound,
    publisher: Option<WorkspacePublishers>,
    peer_parts: Vec<(PeerId, Option<workspace_fragments::Partial>)>,
    partial: Option<workspace_fragments::Partial>,
    maximum: usize,
}
#[derive(Clone)]
struct WorkspaceRegistration(Arc<Original>);
catcoms_rt::redacted_debug! { WorkspaceRegistration; }
#[async_trait::async_trait]
impl catcoms_rt::RequestAuthority for WorkspaceRegistration {
    fn authorized(&self) -> bool {
        self.0.is_current_cached()
    }
    async fn revoked(&self) {
        self.0.retired().await
    }
}
/// Independent submission handle on the same live registration. A slow journal
/// sender can coexist with the inbox task draining updates from other members.
#[derive(Clone)]
pub struct NativeWorkspaceEmitter {
    original: Arc<Original>,
    subscribers: watch::Receiver<bool>,
    topic: Topic,
    maximum: usize,
    outbound: super::publication::Outbound,
}
catcoms_rt::redacted_debug! {NativeWorkspaceEmitter;}
pub struct NativeWorkspaceFrame(NativeChatMemberFrame);
pub enum NativeWorkspaceEvent {
    Frame(NativeWorkspaceFrame),
    RecoveryNeeded(Option<PeerId>),
}
catcoms_rt::redacted_debug! { NativeWorkspaceGossip; NativeWorkspaceFrame; NativeWorkspaceEvent; }
impl NativeWorkspaceIngress {
    pub async fn open(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        self.open_for(topic, maximum, scope, true, None).await
    }
    /// A founder advertises the topic without retaining unsolicited inbound frames.
    pub async fn open_publisher(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        self.open_for(topic, maximum, scope, false, None).await
    }
    async fn open_for(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
        receive: bool,
        publisher: Option<WorkspacePublishers>,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        let outbound = super::publication::Outbound {
            commands: self.lane.commands.clone(),
            slots: self
                .publish_slots
                .upgrade()
                .ok_or(NativeChatMemberGossipError::Closed)?,
        };
        let receiver = self
            .lane
            .open_for(topic.clone(), maximum, scope, receive, publisher.clone())
            .await?;
        Ok(NativeWorkspaceGossip {
            receiver,
            topic,
            outbound,
            publisher,
            partial: None,
            peer_parts: Vec::new(),
            maximum,
        })
    }
    /// Only the signed mesh publisher elected by the original invite can fund
    /// multipart reassembly. Membership is still verified inside the sealed op.
    pub async fn open_from(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
        publisher: PeerId,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        self.open_for(
            topic,
            maximum,
            scope,
            true,
            Some(WorkspacePublishers {
                scheduler: None,
                founder: Some(publisher),
                contacts: None,
            }),
        )
        .await
    }
    pub async fn open_peers(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
        founder: Option<PeerId>,
        contacts: WorkspaceContactLookup,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        self.open_member_mesh(topic, maximum, scope, founder, contacts, None)
            .await
    }
    /// The selected native row supplies the application-wide endpoint budget.
    /// Other workspace consumers do not opt in merely by subscribing.
    pub async fn open_member_mesh(
        self,
        topic: Topic,
        maximum: usize,
        scope: RequestCancellation,
        founder: Option<PeerId>,
        contacts: WorkspaceContactLookup,
        scheduler: Option<Arc<std::sync::OnceLock<super::MemberDiscovery>>>,
    ) -> Result<NativeWorkspaceGossip, NativeChatMemberGossipError> {
        self.open_for(
            topic,
            maximum,
            scope,
            true,
            Some(WorkspacePublishers {
                scheduler,
                founder,
                contacts: Some(contacts),
            }),
        )
        .await
    }
    pub fn owns_frame(&self, frame: &NativeWorkspaceFrame) -> bool {
        self.lane.owns_frame(&frame.0)
    }
}
impl NativeWorkspaceGossip {
    pub fn emitter(&self) -> NativeWorkspaceEmitter {
        NativeWorkspaceEmitter {
            original: self.receiver.original.clone(),
            subscribers: self.receiver.subscribers.clone(),
            topic: self.topic.clone(),
            maximum: self.maximum,
            outbound: self.outbound.clone(),
        }
    }
    pub fn has_subscriber(&self) -> bool {
        self.emitter().has_subscriber()
    }
    pub async fn submit(
        &self,
        ciphertext: Bytes,
    ) -> Result<catcoms_rt::PublishSubmission, catcoms_rt::PublishOnceError> {
        self.emitter().submit(ciphertext).await
    }
    pub async fn next(&mut self) -> Option<NativeWorkspaceEvent> {
        loop {
            let now = SystemClock.monotonic_ms();
            self.peer_parts
                .retain(|(_, p)| p.as_ref().is_some_and(|p| p.live(now)));
            if self.partial.as_ref().is_some_and(|p| !p.live(now)) {
                self.partial = None;
            }
            let partial = self.partial.is_some() || !self.peer_parts.is_empty();
            let event = tokio::select! {biased;
                _=SystemClock.sleep(std::time::Duration::from_millis(500)),if partial=>continue,
                event=self.receiver.next()=>event?
            };
            match event {
                NativeChatMemberGossipEvent::RecoveryNeeded(hint) => {
                    return Some(NativeWorkspaceEvent::RecoveryNeeded(hint))
                }
                NativeChatMemberGossipEvent::Frame(frame) => {
                    if !frame.observation.is_current_cached() {
                        continue;
                    }
                    if frame.data.starts_with(workspace_fragments::MAGIC) {
                        let Some(publishers) = &self.publisher else {
                            continue;
                        };
                        let partial = if publishers.founder == Some(frame.from) {
                            &mut self.partial
                        } else {
                            // A separate slot for the founder and up to four connected
                            // members. Each buffer pays its entire physical allocation.
                            if frame.observation.workspace_grant.is_none() {
                                continue;
                            }
                            let position =
                                match self.peer_parts.iter().position(|(p, _)| *p == frame.from) {
                                    Some(i) => i,
                                    None if self.peer_parts.len() < 4 => {
                                        self.peer_parts.push((frame.from, None));
                                        self.peer_parts.len() - 1
                                    }
                                    None => continue,
                                };
                            &mut self.peer_parts[position].1
                        };
                        if let Some(frame) =
                            workspace_fragments::accept(partial, frame, self.maximum)
                        {
                            return Some(NativeWorkspaceEvent::Frame(NativeWorkspaceFrame(frame)));
                        }
                    } else {
                        return Some(NativeWorkspaceEvent::Frame(NativeWorkspaceFrame(frame)));
                    }
                }
            }
        }
    }
}
impl NativeWorkspaceEmitter {
    /// Resolve the current topic membership inside the original swarm. An
    /// offline group does no journal IO, signature verification, or key work.
    pub fn has_subscriber(&self) -> bool {
        self.original.is_current_cached() && *self.subscribers.borrow()
    }

    /// Each physical submission rechecks the registration. A partial attempt
    /// never counts as submitted; the worker rewraps on the next live attempt.
    pub async fn submit(
        &self,
        ciphertext: Bytes,
    ) -> Result<catcoms_rt::PublishSubmission, catcoms_rt::PublishOnceError> {
        use catcoms_rt::{AuthorizedMeshPublication, PublishOnceError, PublishSubmission};
        if ciphertext.is_empty() || ciphertext.len() > self.maximum {
            return Err(PublishOnceError::TooLarge);
        }
        let original = self.original.clone();
        let scope = original
            .scope
            .clone()
            .with_authority(Arc::new(WorkspaceRegistration(original)));
        if ciphertext.len() <= workspace_fragments::PAYLOAD {
            return self
                .outbound
                .submit(self.topic.clone(), ciphertext, scope)
                .await;
        }
        let hash = blake3::hash(&ciphertext);
        for (i, part) in ciphertext.chunks(workspace_fragments::PAYLOAD).enumerate() {
            let frame = workspace_fragments::encode(hash.as_bytes(), ciphertext.len(), i, part);
            let submitted = self
                .outbound
                .submit(self.topic.clone(), frame.into(), scope.clone())
                .await?;
            if submitted != PublishSubmission::Submitted {
                return Ok(submitted);
            }
        }
        Ok(PublishSubmission::Submitted)
    }
}
#[derive(Debug)]
struct WorkspaceCarrier(NativeChatMemberFrameObservation);
#[async_trait::async_trait]
impl catcoms_rt::RequestAuthority for WorkspaceCarrier {
    fn authorized(&self) -> bool {
        self.0.is_current_cached()
    }
    async fn revoked(&self) {
        self.0.retired().await
    }
}
impl NativeWorkspaceFrame {
    /// Keep disconnect or subscription retirement effective during verification
    /// and the final atomic replacement of the member's local replica.
    pub fn constrain(&self, caller: RequestCancellation) -> RequestCancellation {
        caller.require_also(Arc::new(WorkspaceCarrier(self.0.observe())))
    }
    /// Check both the subscribed workspace and its physical connection prior
    /// to handing the encrypted payload to the original membership verifier.
    pub fn current_data(&self) -> Option<(&Topic, PeerId, &[u8])> {
        self.0.current_data()
    }
}

/// Quotas live only as long as queued frames. Remove stale entries before
/// admitting another publisher, bounding this map by the capacity of the inbox.
#[derive(Default)]
struct WorkspaceInboxTurns(std::sync::Mutex<std::collections::HashMap<PeerId, Weak<Semaphore>>>);
impl WorkspaceInboxTurns {
    fn reserve(&self, peer: PeerId, maximum: usize) -> Option<OwnedSemaphorePermit> {
        let mut peers = self.0.try_lock().ok()?;
        peers.retain(|_, slot| slot.strong_count() != 0);
        let slot = peers.get(&peer).and_then(Weak::upgrade).unwrap_or_else(|| {
            let slot = Arc::new(Semaphore::new(maximum));
            peers.insert(peer, Arc::downgrade(&slot));
            slot
        });
        slot.try_acquire_owned().ok()
    }
}
pub(super) struct Registration {
    ordinary_slots: WorkspaceInboxTurns,
    interested: watch::Sender<bool>,
    subscribers: std::collections::HashSet<libp2p::PeerId>,
    publisher: Option<WorkspacePublishers>,
    receive: bool,
    pub(super) topic: Topic,
    maximum: usize,
    pub(super) original: Arc<Original>,
    sender: mpsc::Sender<NativeChatMemberFrame>,
    loss: watch::Sender<()>,
    losses: Arc<PendingLosses>,
    _permit: OwnedSemaphorePermit,
}

impl Registration {
    pub(super) fn introduction_scheduler(
        &self,
    ) -> Option<&catcoms_discovery::EndpointDialScheduler> {
        self.original.is_current_cached().then_some(())?;
        Some(&self.discovery()?.scheduler)
    }

    pub(super) fn discovery_requested(&self) -> bool {
        self.publisher
            .as_ref()
            .is_some_and(|p| p.scheduler.is_some())
    }
    pub(super) fn discovery(&self) -> Option<&super::MemberDiscovery> {
        self.original.is_current_cached().then_some(())?;
        self.publisher.as_ref()?.scheduler.as_ref()?.get()
    }

    /// Unlike forwarded founder document gossip, a referral must arrive on
    /// the direct, currently authorized connection to its immediate issuer.
    pub(super) fn introduction_grant(
        &self,
        peer: PeerId,
        lease: &ConnectionLease,
    ) -> Option<Option<Arc<dyn RequestAuthority>>> {
        self.discovery()?;
        lease.is_live().then_some(())?;
        self.publisher.as_ref()?.grant(peer, peer, lease)
    }
    pub(super) fn introduction_contact(&self, peer: PeerId, lease: &ConnectionLease) -> bool {
        self.introduction_grant(peer, lease).is_some()
    }

    pub(super) fn tracks_subscribers(&self) -> bool {
        self.original.lane == GossipLane::Workspace
            && (!self.receive
                || self
                    .publisher
                    .as_ref()
                    .is_some_and(|p| p.contacts.is_some()))
    }
    pub(super) fn set_subscriber(&mut self, peer: libp2p::PeerId, joined: bool) {
        if !self.tracks_subscribers() {
            return;
        }
        if joined {
            self.subscribers.insert(peer);
        } else {
            self.subscribers.remove(&peer);
        }
        self.interested.send_if_modified(|current| {
            let ready = !self.subscribers.is_empty();
            let changed = *current != ready;
            *current = ready;
            changed
        });
    }
    pub(super) fn deliver(
        &self,
        publisher: Option<PeerId>,
        data: Vec<u8>,
        carrier: Option<(PeerId, ConnectionLease)>,
        budget: &Arc<event_dispatch::Budget>,
    ) {
        if (self.original.lane == GossipLane::Workspace && publisher.is_none())
            || !self.receive
            || !self.original.is_current_cached()
            || data.len() > self.maximum
        {
            return;
        }
        let carrier = carrier.filter(|(_, connection)| connection.is_live());
        let workspace_grant = if let Some(policy) = &self.publisher {
            let Some((peer, lease)) = &carrier else {
                return;
            };
            let Some(grant) = publisher.and_then(|p| policy.grant(p, *peer, lease)) else {
                tracing::debug!(
                    direct = publisher == Some(*peer),
                    "workspace frame is waiting for membership verification"
                );
                #[cfg(feature = "native-chat-test-hooks")]
                if std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some() {
                    eprintln!(
                        "workspace frame waiting for Discovery, direct={}",
                        publisher == Some(*peer)
                    );
                }
                return;
            };
            grant
        } else {
            None
        };
        let publisher_slot = if workspace_grant.is_some() {
            let Some(slot) = publisher.and_then(|p| {
                self.ordinary_slots
                    .reserve(p, self.maximum.div_ceil(workspace_fragments::PAYLOAD))
            }) else {
                // The next bounded journal pass retries dropped fragments. A noisy
                // author must not continually generate loss wakes ahead of other data.
                return;
            };
            Some(slot)
        } else {
            None
        };
        let delivered = (|| {
            let (peer, carrier) = carrier.as_ref()?;
            let queued = self.sender.try_reserve().ok()?;
            let credit = budget.charge(data.len(), None)?;
            queued.send(NativeChatMemberFrame {
                _publisher_slot: publisher_slot,
                topic: self.topic.clone(),
                from: publisher.unwrap_or(*peer),
                budget: Arc::downgrade(budget),
                data: event_dispatch::charged_bytes(Bytes::from(data), credit),
                observation: NativeChatMemberFrameObservation {
                    peer: *peer,
                    workspace_grant,
                    carrier: carrier.clone(),
                    original: self.original.clone(),
                },
            });
            Some(())
        })();
        if delivered.is_none() {
            // Record before waking, so the receiver always finds the hint.
            self.losses.note(carrier.and(publisher));
            self.loss.send_replace(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keypair_from_seed, MeshService, NativeTcpPreparation};
    use catcoms_rt::{Clock, MeshTransport, PublishOnceError, PublishSubmission, SystemClock};
    use std::time::Duration;

    #[test]
    fn one_workspace_publisher_cannot_occupy_a_second_members_burst() {
        let quotas = WorkspaceInboxTurns::default();
        let first = PeerId::from_u64(11);
        let second = PeerId::from_u64(12);
        let permits: Vec<_> = (0..16)
            .map(|_| quotas.reserve(first, 16).unwrap())
            .collect();
        assert!(quotas.reserve(first, 16).is_none());
        let other = quotas.reserve(second, 16).unwrap();
        drop(permits);
        assert!(quotas.reserve(first, 16).is_some());
        drop(other);
    }

    #[tokio::test]
    async fn elected_workspace_receiver_can_queue_a_whole_paid_revision_behind_another_document() {
        let (commands, mut driver) = mpsc::channel(1);
        let slot = Arc::new(Semaphore::new(1));
        let publications = Arc::new(Semaphore::new(1));
        let ingress = NativeWorkspaceIngress {
            lane: NativeChatMemberIngress {
                lane: GossipLane::Workspace,
                commands: commands.downgrade(),
                slot: Arc::downgrade(&slot),
            },
            publish_slots: Arc::downgrade(&publications),
        };
        let elected = PeerId::from_u64(42);
        let topic = Topic::new(vec![81; 32]);
        let (_owner, life) = watch::channel(false);
        let opening = ingress.open_from(
            topic.clone(),
            MAX_PUBLISH_ONCE_BYTES,
            RequestCancellation::new(life, None),
            elected,
        );
        let driver_open = async {
            let Some(Command::OpenNativeChatMemberGossip {
                registration,
                reply,
            }) = driver.recv().await
            else {
                panic!("missing workspace registration")
            };
            reply.send(Ok(())).unwrap();
            registration
        };
        let (receiver, registration) = tokio::join!(opening, driver_open);
        let mut receiver = receiver.unwrap();
        let carrier = ConnectionLease::default();
        let budget = event_dispatch::Budget::shared();
        let deliver = |data| {
            registration.deliver(
                Some(elected),
                data,
                Some((elected, carrier.clone())),
                &budget,
            )
        };
        // Simulate a slow durable turn: all ciphertext arrives before the next poll.
        let bytes = vec![19; MAX_PUBLISH_ONCE_BYTES];
        let hash = blake3::hash(&bytes);
        deliver(vec![3]);
        for (index, chunk) in bytes.chunks(workspace_fragments::PAYLOAD).enumerate() {
            deliver(workspace_fragments::encode(
                hash.as_bytes(),
                bytes.len(),
                index,
                chunk,
            ));
        }
        for expected in [&[3][..], bytes.as_slice()] {
            let Some(NativeWorkspaceEvent::Frame(frame)) = receiver.next().await else {
                panic!("complete funded revision was dropped")
            };
            assert_eq!(frame.current_data(), Some((&topic, elected, expected)));
        }
    }

    /// Publishers come from remote input. A flood must neither grow the queue
    /// nor push out hints that are already waiting.
    #[test]
    fn pending_losses_stay_bounded_and_fall_back_to_one_ordinary_sweep() {
        let losses = PendingLosses::default();
        assert_eq!(losses.take(), None);
        let maximum = u64::try_from(PendingLosses::MAX_PUBLISHERS).unwrap();
        for peer in 0..maximum + 10 {
            losses.note(Some(PeerId::from_u64(peer)));
        }
        // A publisher that already holds a place needs no fallback sweep.
        losses.note(Some(PeerId::from_u64(0)));
        for peer in 0..maximum {
            assert_eq!(losses.take(), Some(Some(PeerId::from_u64(peer))));
        }
        assert_eq!(losses.take(), Some(None));
        assert_eq!(losses.take(), None);
        // An unattributed loss does not hide one with a known publisher.
        losses.note(Some(PeerId::from_u64(1)));
        losses.note(None);
        assert_eq!(losses.take(), Some(Some(PeerId::from_u64(1))));
        assert_eq!(losses.take(), Some(None));
        assert_eq!(losses.take(), None);
    }

    /// A receiver saving one frame can miss losses from several publishers.
    /// Each needs its own recovery turn, so the latest cannot stand in for
    /// the rest. Repeats from one noisy publisher still coalesce.
    #[tokio::test]
    async fn every_publisher_that_loses_a_frame_leaves_its_own_recovery_hint() {
        let (commands, mut driver) = mpsc::channel(1);
        let slot = Arc::new(Semaphore::new(1));
        let ingress = NativeChatMemberIngress {
            lane: GossipLane::Chat,
            commands: commands.downgrade(),
            slot: Arc::downgrade(&slot),
        };
        let topic = Topic::new(vec![82; 32]);
        let (_owner, life) = watch::channel(false);
        let opening = ingress.open(topic, 64, RequestCancellation::new(life, None));
        let driver_open = async {
            let Some(Command::OpenNativeChatMemberGossip {
                registration,
                reply,
            }) = driver.recv().await
            else {
                panic!("missing chat registration")
            };
            reply.send(Ok(())).unwrap();
            registration
        };
        let (receiver, registration) = tokio::join!(opening, driver_open);
        let mut receiver = receiver.unwrap();
        let carrier = ConnectionLease::default();
        let budget = event_dispatch::Budget::shared();
        let relay = PeerId::from_u64(1);
        let deliver = |publisher| {
            registration.deliver(
                Some(publisher),
                vec![7],
                Some((relay, carrier.clone())),
                &budget,
            )
        };
        for _ in 0..INBOX_SLOTS {
            deliver(relay);
        }
        let lost = [
            PeerId::from_u64(2),
            PeerId::from_u64(3),
            PeerId::from_u64(4),
        ];
        for publisher in lost {
            deliver(publisher);
            deliver(publisher);
        }
        // Keep arrival order, since the oldest loss has waited longest.
        for expected in lost {
            assert!(matches!(
                receiver.next().await,
                Some(NativeChatMemberGossipEvent::RecoveryNeeded(Some(peer))) if peer == expected
            ));
        }
        // The hints neither replaced a queued original nor repeat afterwards.
        for _ in 0..INBOX_SLOTS {
            assert!(matches!(
                receiver.next().await,
                Some(NativeChatMemberGossipEvent::Frame(_))
            ));
        }
        // A publisher whose hint was already taken can report a later loss.
        for _ in 0..=INBOX_SLOTS {
            deliver(lost[0]);
        }
        assert!(matches!(
            receiver.next().await,
            Some(NativeChatMemberGossipEvent::RecoveryNeeded(Some(peer))) if peer == lost[0]
        ));
        assert!(matches!(
            receiver.next().await,
            Some(NativeChatMemberGossipEvent::Frame(_))
        ));
    }

    #[tokio::test]
    async fn native_member_gossip_uses_one_original_topic_and_revokes_handed_off_frames() {
        let mut preparation = NativeTcpPreparation::new((), Arc::new(()));
        let (receiver, id, _) = preparation
            .build(
                keypair_from_seed([118; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let (sender, _) = MeshService::new_tcp(None, &[]).unwrap();
        assert!(sender.native_chat_member_ingress().is_none());
        assert!(sender.native_workspace_ingress().is_none());
        let topic = Topic::new(vec![98; 32]);
        let (retire, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut original = receiver
                .native_chat_member_ingress()
                .unwrap()
                .open(topic.clone(), 64, scope.clone())
                .await
                .unwrap();
            assert!(matches!(
                receiver
                    .native_chat_member_ingress()
                    .unwrap()
                    .open(topic.clone(), 64, scope)
                    .await,
                Err(NativeChatMemberGossipError::Busy)
            ));
            let workspace_topic=Topic::new(vec![99;32]);
            let (workspace_owner,signal)=watch::channel(false);
            let workspace_scope=RequestCancellation::new(signal,None);
            assert!(matches!(receiver.native_workspace_ingress().unwrap().open(topic.clone(),64,workspace_scope.clone()).await, Err(NativeChatMemberGossipError::Busy)));
            let workspace_access=receiver.native_workspace_ingress().unwrap();
            let mut workspace=workspace_access.clone().open(workspace_topic.clone(),64,workspace_scope).await.unwrap();
            let address = receiver.next_listen_addr().await.unwrap();
            sender
                .dial(format!("{address}/p2p/{id}").parse().unwrap())
                .await
                .unwrap();
            sender
                .wait_for_peer_connected(receiver.local_peer())
                .await
                .unwrap();
            let send = async |first: u16, topic:&Topic| {
                for ordinal in first..first + 200 {
                    let bytes = ordinal.to_be_bytes();
                    match sender
                        .publish_once(topic.clone(), Bytes::copy_from_slice(&bytes))
                        .await
                    {
                        Ok(PublishSubmission::Submitted) => return bytes,
                        Err(PublishOnceError::NoPeers) => {
                            SystemClock.sleep(Duration::from_millis(20)).await
                        }
                        other => panic!("unexpected gossip submission {other:?}"),
                    }
                }
                panic!("the native topic did not reach the peer");
            };
            let sent = send(0,&topic).await;
            let Some(NativeChatMemberGossipEvent::Frame(original_frame)) = original.next().await
            else {
                panic!("expected the original native member frame")
            };
            assert_eq!(
                original_frame.current_data(),
                Some((&topic, sender.local_peer(), sent.as_slice()))
            );
            let dependencies = receiver.native_chat_member_dependencies().unwrap();
            let bytes=send(400,&workspace_topic).await;
            let Some(NativeWorkspaceEvent::Frame(workspace_frame))=workspace.next().await else {panic!("workspace frame not delivered")};
            assert!(workspace_access.owns_frame(&workspace_frame));
            assert_eq!(workspace_frame.current_data().unwrap().2,bytes.as_slice());
            // Even an internal caller that obtains the private carrier cannot use
            // a document frame as an ordinary chat recovery authorization.
            assert!(dependencies.capture_frame_request(&workspace_frame.0.observe()).is_none());
            let recovery = dependencies
                .capture_frame_request(&original_frame.observe())
                .expect("the original native connection can carry dependency requests");
            assert_eq!(
                recovery.route_data(),
                (receiver.local_peer(), sender.local_peer())
            );
            let route = recovery.observe_route();
            assert!(route.is_current_cached());
            retire.send_replace(true);
            assert!(original.next().await.is_none());
            assert!(original_frame.current_data().is_none());
            assert!(!route.is_current_cached());
            assert!(workspace_frame.current_data().is_some());
            workspace_owner.send_replace(true);
            assert!(workspace.next().await.is_none());
            assert!(workspace_frame.current_data().is_none());
            assert!(dependencies
                .capture_frame_request(&original_frame.observe())
                .is_none());
            let (_unrelated, signal) = watch::channel(false);
            assert!(matches!(
                recovery
                    .request(b"request", RequestCancellation::new(signal, None))
                    .await,
                Err(catcoms_rt::TransportError::Cancelled)
            ));
            assert!(dependencies.capture_request(sender.local_peer()).is_some());

            let (_owner, signal) = watch::channel(false);
            let scope = RequestCancellation::new(signal, None);
            let mut current = loop {
                match receiver
                    .native_chat_member_ingress()
                    .unwrap()
                    .open(topic.clone(), 64, scope.clone())
                    .await
                {
                    Ok(current) => break current,
                    Err(NativeChatMemberGossipError::Busy) => tokio::task::yield_now().await,
                    Err(error) => {
                        panic!("original native mesh refused a fresh subscription: {error}")
                    }
                }
            };
            let sent = send(200,&topic).await;
            let Some(NativeChatMemberGossipEvent::Frame(current_frame)) = current.next().await
            else {
                panic!("expected the fresh native member frame")
            };
            assert_eq!(
                current_frame.current_data(),
                Some((&topic, sender.local_peer(), sent.as_slice()))
            );
            // Fill the actual TCP inbox without draining it. A burst up
            // to the slot limit must arrive in order, and the next frame
            // must leave a recovery hint without replacing any of them.
            let mut queued = Vec::with_capacity(INBOX_SLOTS);
            for slot in 0..INBOX_SLOTS {
                let first = 400 + u16::try_from(slot).unwrap() * 200;
                queued.push(send(first,&topic).await);
                while current.receiver.len() < queued.len() {
                    tokio::task::yield_now().await;
                }
            }
            assert!(!current.loss.has_changed().unwrap());
            send(400 + u16::try_from(INBOX_SLOTS).unwrap() * 200,&topic).await;
            while !current.loss.has_changed().unwrap() {
                tokio::task::yield_now().await;
            }
            assert!(matches!(
                current.next().await,
                Some(NativeChatMemberGossipEvent::RecoveryNeeded(Some(peer))) if peer == sender.local_peer()
            ));
            for bytes in queued {
                let Some(NativeChatMemberGossipEvent::Frame(still_queued)) = current.next().await
                else {
                    panic!("the scheduling hint replaced a queued original");
                };
                assert_eq!(
                    still_queued.current_data(),
                    Some((&topic, sender.local_peer(), bytes.as_slice()))
                );
            }
            assert!(original_frame.current_data().is_none());
            drop(current);
            assert!(current_frame.current_data().is_none());
        })
        .await
        .unwrap();
    }

    /// Frames already on their way when a lane retires reach the actor without
    /// a registration. That race cannot be ordered over TCP, so a generic
    /// subscription stands in for it. Nothing reads such frames on a native
    /// mesh, so they must hold nothing.
    #[tokio::test]
    async fn native_mesh_drops_gossip_without_a_registered_lane_before_charging() {
        let mut preparation = NativeTcpPreparation::new((), Arc::new(()));
        let (receiver, id, _) = preparation
            .build(
                keypair_from_seed([125; 32]).unwrap(),
                &["/ip4/127.0.0.1/tcp/0".parse().unwrap()],
                &[],
            )
            .unwrap();
        let (sender, _) = MeshService::new_tcp(None, &[]).unwrap();
        let unread = Topic::new(vec![101; 32]);
        let registered = Topic::new(vec![102; 32]);
        let (_live, signal) = watch::channel(false);
        tokio::time::timeout(Duration::from_secs(10), async {
            receiver.subscribe(unread.clone()).await.unwrap();
            let mut lane = receiver
                .native_chat_member_ingress()
                .unwrap()
                .open(
                    registered.clone(),
                    64,
                    RequestCancellation::new(signal, None),
                )
                .await
                .unwrap();
            let address = receiver.next_listen_addr().await.unwrap();
            sender
                .dial(format!("{address}/p2p/{id}").parse().unwrap())
                .await
                .unwrap();
            sender
                .wait_for_peer_connected(receiver.local_peer())
                .await
                .unwrap();
            for (topic, data) in [(&unread, "unread"), (&registered, "registered")] {
                loop {
                    match sender
                        .publish_once(topic.clone(), Bytes::from_static(data.as_bytes()))
                        .await
                    {
                        Ok(PublishSubmission::Submitted) => break,
                        Err(PublishOnceError::NoPeers) => {
                            SystemClock.sleep(Duration::from_millis(20)).await
                        }
                        other => panic!("unexpected gossip submission {other:?}"),
                    }
                }
            }
            // Both frames used one connection in order, so the unread one has
            // already been handled when the registered one arrives.
            let Some(NativeChatMemberGossipEvent::Frame(frame)) = lane.next().await else {
                panic!("expected the registered native frame")
            };
            assert_eq!(frame.current_data().unwrap().2, &b"registered"[..]);
            assert_eq!(receiver.test_delivery_budget.held_records(), 1);
            drop(frame);
            assert_eq!(receiver.test_delivery_budget.held_records(), 0);
        })
        .await
        .unwrap();
    }
}
