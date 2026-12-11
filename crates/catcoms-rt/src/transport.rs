//! The [`MeshTransport`] seam: pub/sub fan-out plus addressed request/response.
//!
//! This is the altitude the replication and group layers actually need:
//! - **gossip** (publish/subscribe) for live CRDT-delta fan-out, and
//! - **request/response** for anti-entropy catch-up and on-demand blob fetch.
//!
//! It maps cleanly onto rust-libp2p (gossipsub + request-response behaviours) in
//! production and onto the in-memory [`crate::mem::MemNetwork`] in tests.

use async_trait::async_trait;
use bytes::Bytes;
use std::fmt;
use std::sync::{Arc, Weak};
use thiserror::Error;
use tokio::sync::{oneshot, watch};

/// Released request/response frame ceiling. Native work allowances must also use this bound
/// for legacy CID-only blob requests, whose wire grammar cannot express a smaller response cap.
pub const MAX_REQUEST_RESPONSE_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Reserved connected member file-service kinds. Transport bounds alone do not enable their
/// application handlers or authorize forwarding; unknown/old handlers still refuse them.
pub const FILE_BRIDGE_KIND: u8 = 29;
pub const FILE_SOURCE_KIND: u8 = 30;
/// Closed frame ceilings applied before body allocation on these request/response substreams.
/// The response includes signatures and the helper wrapper, not just a 64 KiB page.
pub const FILE_SERVICE_REQUEST_MAX_BYTES: usize = 2 * 1024;
pub const FILE_SERVICE_RESPONSE_MAX_BYTES: usize = 72 * 1024;
/// Chat V2's separate connected JoinRequest service and its wire ceilings.
pub const CHAT_V2_JOIN_KIND: u8 = 31;
pub const CHAT_V2_JOIN_REQUEST_MAX_BYTES: usize = 64 * 1024;
pub const CHAT_V2_JOIN_RESPONSE_MAX_BYTES: usize = 768 * 1024;
/// One exact ordinary-action dependency exchange over an existing connection.
pub const CHAT_V2_DEPENDENCY_KIND: u8 = 32;
pub const CHAT_V2_DEPENDENCY_REQUEST_MAX_BYTES: usize = 256;
pub const CHAT_V2_DEPENDENCY_RESPONSE_MAX_BYTES: usize = 512 * 1024;
/// One immediate governing transition over an existing native connection.
pub const CHAT_V2_GOVERNING_KIND: u8 = 33;
pub const CHAT_V2_GOVERNING_REQUEST_MAX_BYTES: usize = 256;
pub const CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES: usize = 64 * 1024;
/// Passive proof exchange on an already authenticated native connection.
/// This transport class has no authority to dial or return group data.
pub const CHAT_V2_DISCOVERY_KIND: u8 = 34;
pub const CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES: usize = 256;
pub const CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES: usize = 256;

/// Direct on-demand file pages between the two original V2 members. The
/// authenticated application request must select a listed manifest and window.
pub const WORKSPACE_FILE_PAGE_KIND: u8 = 35;
pub const WORKSPACE_FILE_REQUEST_MAX_BYTES: usize = 512;
pub const WORKSPACE_FILE_RESPONSE_MAX_BYTES: usize = 256 * 1024 + 256;

/// Native Studio pulls carry P1's bounded query and original sealed operations
/// over the selected V2 connection. The outer class has its own transport quota.
pub const WORKSPACE_STUDIO_PAGE_KIND: u8 = 36;
pub const WORKSPACE_STUDIO_REQUEST_MAX_BYTES: usize = 3 * 1024;
pub const WORKSPACE_STUDIO_RESPONSE_MAX_BYTES: usize = 512 * 1024 + 256;

/// A stable peer identifier. In production this is derived from a libp2p public
/// key; here it is an opaque 32-byte value so tests need no real keys.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId([u8; 32]);

impl PeerId {
    /// Wrap a raw 32-byte identifier.
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// A deterministic test peer id derived from a small integer.
    pub fn from_u64(n: u64) -> Self {
        let mut b = [0u8; 32];
        b[24..].copy_from_slice(&n.to_be_bytes());
        Self(b)
    }

    /// The raw 32 bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "PeerId({:02x}{:02x}{:02x}{:02x}…)",
            self.0[0], self.0[1], self.0[2], self.0[3]
        )
    }
}

/// A pub/sub topic. In production this is a *blinded* topic id derived from the
/// group's metadata key; here it is an opaque label.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Topic(Bytes);

impl Topic {
    /// Construct a topic from any byte source.
    pub fn new(bytes: impl Into<Bytes>) -> Self {
        Self(bytes.into())
    }

    /// The raw topic bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Topic({})", String::from_utf8_lossy(&self.0))
    }
}

/// A request/response protocol selector (e.g. anti-entropy, blob-fetch).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProtocolId(pub &'static str);

/// Errors surfaced by a transport.
#[derive(Debug, Error)]
pub enum TransportError {
    /// The target peer is not currently reachable.
    #[error("peer {0:?} not reachable")]
    Unreachable(PeerId),
    /// A request was not answered before its deadline.
    #[error("request to {0:?} timed out")]
    Timeout(PeerId),
    /// The transport has shut down.
    #[error("transport closed")]
    Closed,
    /// The request could not obtain local capacity before entering the driver.
    #[error("local request capacity is busy")]
    Busy,
    /// The caller explicitly retired this request before a response arrived.
    #[error("request cancelled")]
    Cancelled,
    /// The remote received a request but dropped it without replying.
    #[error("request handler dropped without responding")]
    NoResponse,
    /// A caller supplied a peer-bound dial batch that violated the transport contract.
    #[error("invalid peer-bound dial batch")]
    InvalidDialBatch,
}

/// Deadline one addressed request/response exchange gets, **in both directions**.
///
/// Part of the seam rather than of one implementation, because it is the deadline every layer
/// above is really budgeting against and none of them could previously see it. Production maps
/// it onto libp2p's `request_response` timeout, which a responder applies to inbound requests
/// too: it abandons one it has not finished answering in time. So no higher layer's longer
/// budget can outlive this, however generously that budget is written, and a per-kind response
/// size only fits if it fits *here*.
///
/// Raising it is almost never the fix for a payload that does not arrive in time. That converts
/// a fast failure into a long hang and moves the cliff instead of removing it; making the
/// response smaller, so a legal answer always fits, is the fix. See `MAX_BLOB_PAGE` in
/// `catcoms-sync` for the worked case.
pub const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// [`REQUEST_TIMEOUT`] in milliseconds, for layers sizing their own budgets around it.
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;

/// Local admission bounds for one-shot publications, not a promise that the gossip protocol's
/// configured message limit accepts every payload this large. Check before queueing/copying.
pub const MAX_PUBLISH_ONCE_BYTES: usize = 512 * 1024;
pub const MAX_PUBLISH_ONCE_TOPIC_BYTES: usize = 64;

/// Result of a single driver-side gossip attempt. Neither value proves remote delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishSubmission {
    /// The gossip implementation accepted a local submission, not merely an actor command.
    Submitted,
    /// Its message cache already knew this message. This does not prove a successful prior send.
    Duplicate,
}

/// One-shot publication failure. Once the driver starts its attempt, even a refusal may leave
/// normal gossip-cache/handler state. No variant authorizes retiring a durable intent.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum PublishOnceError {
    /// The original lifecycle owner retired before the driver's admission point.
    #[error("publication authority retired before submission")]
    Revoked,
    #[error("one-shot publication is unsupported")]
    Unsupported,
    #[error("publication exceeds the payload or topic limit")]
    TooLarge,
    #[error("one-shot publication capacity is busy")]
    Busy,
    /// The driver or its acknowledgement disappeared; submission may already have happened.
    #[error("publication transport closed; submission may be unknown")]
    Closed,
    #[error("no eligible gossip subscribers")]
    NoPeers,
    #[error("gossip subscriber queues are full")]
    QueuesFull,
    /// Signing/transform failure, without exposing payload, topic or implementation diagnostics.
    #[error("gossip publication failed")]
    Failed,
}

/// Opaque accounting authority retained until a transport-owned request really terminates.
///
/// A caller future can be cancelled while a production transport still owns an outbound stream.
/// Keeping this object in the transport's pending table prevents outer concurrency permits from
/// being recycled into unbounded lower-layer work. The blanket implementation deliberately gives
/// transports no operations beyond ownership and eventual drop.
pub trait RequestKeepalive: Send + Sync + fmt::Debug {}
impl<T: Send + Sync + fmt::Debug> RequestKeepalive for T {}

/// Shared, object-safe ownership token for one transport request.
pub type SharedRequestKeepalive = Arc<dyn RequestKeepalive>;

/// Opaque ownership of one aggregate authenticated connection incarnation. A driver creates
/// this when the first connection to a peer becomes live and revokes it synchronously on the
/// final disconnect, before publishing events. Same-peer reconnect creates a different owner.
/// This grants no membership or dial authority and is never serialized or restored.
#[derive(Clone, Debug)]
pub struct ConnectionLease(Arc<ConnectionLeaseState>);
#[derive(Debug)]
struct ConnectionLeaseState {
    live: std::sync::atomic::AtomicBool,
    changed: watch::Sender<bool>,
    // Only MemNetwork composes two base registration owners. No recursive graph or spawned
    // forwarding task is needed; local and remote retirement wake the captured pair directly.
    parents: Option<(Arc<ConnectionLeaseState>, Arc<ConnectionLeaseState>)>,
}
impl Default for ConnectionLease {
    fn default() -> Self {
        Self(Arc::new(ConnectionLeaseState {
            live: std::sync::atomic::AtomicBool::new(true),
            changed: watch::channel(true).0,
            parents: None,
        }))
    }
}
impl ConnectionLease {
    pub fn is_live(&self) -> bool {
        self.0.live.load(std::sync::atomic::Ordering::Acquire)
            && self.0.parents.as_ref().is_none_or(|(local, remote)| {
                local.live.load(std::sync::atomic::Ordering::Acquire)
                    && remote.live.load(std::sync::atomic::Ordering::Acquire)
            })
    }
    pub(crate) fn dependent(local: &Self, remote: &Self) -> Self {
        // Registration owners are base leases, never compositions. This bounded internal seam
        // avoids letting a synthetic transport create an unbounded recursive authority chain.
        assert!(local.0.parents.is_none() && remote.0.parents.is_none());
        Self(Arc::new(ConnectionLeaseState {
            live: std::sync::atomic::AtomicBool::new(true),
            changed: watch::channel(true).0,
            parents: Some((local.0.clone(), remote.0.clone())),
        }))
    }
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Trusted transport lifecycle only. Never revive this owner after revocation.
    pub fn revoke(&self) {
        self.0
            .live
            .store(false, std::sync::atomic::Ordering::Release);
        self.0.changed.send_replace(false);
    }
    pub async fn revoked(&self) {
        let mut changed = self.0.changed.subscribe();
        let mut parents = self
            .0
            .parents
            .as_ref()
            .map(|(local, remote)| (local.changed.subscribe(), remote.changed.subscribe()));
        while self.is_live() {
            tokio::select! {
                _ = changed.changed() => {},
                _ = async { if let Some((local, remote)) = &mut parents { tokio::select! { _ = local.changed() => {}, _ = remote.changed() => {} } } else { std::future::pending::<()>().await; } } => {},
            }
        }
    }
}

/// Additional native authority for an addressed effect. This is deliberately independent of
/// accounting: revocation can stop a waiter without terminating a transport-owned stream.
///
/// `authorized` must be bounded and synchronous, with no application or transport effects
/// (bounded time/authority bookkeeping is permitted). Drivers call it at their
/// admission boundary, before submitting bytes; revocation after admission cannot recall them.
/// `revoked` must register its wakeup before rechecking authority, fail closed if its owner
/// disappears, and complete permanently after revocation. Implementations must not restore an
/// old authority on readmission, unlock or actor replacement; those operations need new owners.
#[async_trait]
pub trait RequestAuthority: Send + Sync + fmt::Debug {
    fn authorized(&self) -> bool;
    async fn revoked(&self);
}

/// Two independent gates for a single already-budgeted request. Fixed
/// protocol stages add these gates, never an input-sized list of authorities.
#[derive(Debug)]
struct BothAuthorities(Arc<dyn RequestAuthority>, Arc<dyn RequestAuthority>);

#[async_trait]
impl RequestAuthority for BothAuthorities {
    fn authorized(&self) -> bool {
        self.0.authorized() && self.1.authorized()
    }

    async fn revoked(&self) {
        tokio::select! { _ = self.0.revoked() => {}, _ = self.1.revoked() => {} }
    }
}

/// Cancellation signal, optional current-effect authority and actual-completion accounting.
#[derive(Clone)]
pub struct RequestCancellation {
    signal: watch::Receiver<bool>,
    authority: Option<Arc<dyn RequestAuthority>>,
    // Original capacity outlives final authority destruction, including a queued
    // driver owner retained after its service/Root and upper future have retired.
    keepalive: Option<SharedRequestKeepalive>,
}

/// Synchronous cancellation observation for parked, data-only work. It holds
/// no accounting or effect owner between checks.
pub struct RequestCancellationObservation {
    signal: watch::Receiver<bool>,
    authority: Option<Weak<dyn RequestAuthority>>,
    keepalive: Option<Weak<dyn RequestKeepalive>>,
}

crate::redacted_debug! { RequestCancellationObservation; }

impl RequestCancellationObservation {
    /// Check the original signal and fail closed if a captured owner disappeared.
    pub fn is_cancelled(&self) -> bool {
        if *self.signal.borrow() || self.signal.has_changed().is_err() {
            return true;
        }
        // Acquire the payer first. A concurrent request drop must not leave
        // this synchronous authority check holding the last unpaid owner.
        let _keepalive = match &self.keepalive {
            Some(keepalive) => match keepalive.upgrade() {
                Some(keepalive) => Some(keepalive),
                None => return true,
            },
            None => None,
        };
        self.authority
            .as_ref()
            .is_some_and(|owner| owner.upgrade().is_none_or(|owner| !owner.authorized()))
    }
}

impl fmt::Debug for RequestCancellation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestCancellation")
            .field("cancelled", &self.is_cancelled())
            .field("has_keepalive", &self.keepalive.is_some())
            .field("has_authority", &self.authority.is_some())
            .finish()
    }
}

/// A later stage can retain a second caller's full lifetime, including its
/// signal and custody, when detached work outlives the originating call.
#[async_trait]
impl RequestAuthority for RequestCancellation {
    fn authorized(&self) -> bool {
        !self.is_cancelled()
    }

    async fn revoked(&self) {
        self.clone().cancelled().await;
    }
}

impl RequestCancellation {
    /// Bind a native cancellation receiver to accounting that outlives the caller future.
    pub fn new(signal: watch::Receiver<bool>, keepalive: Option<SharedRequestKeepalive>) -> Self {
        Self {
            signal,
            keepalive,
            authority: None,
        }
    }

    /// Observe revocation without retaining authority or completion accounting.
    pub fn observe(&self) -> RequestCancellationObservation {
        RequestCancellationObservation {
            signal: self.signal.clone(),
            authority: self.authority.as_ref().map(Arc::downgrade),
            keepalive: self.keepalive.as_ref().map(Arc::downgrade),
        }
    }

    /// Set the complete native effect owner without changing lower-layer accounting custody.
    /// A composite supplied here must already include every required earlier gate.
    /// A queued driver checks it synchronously, so a separate task need not propagate revocation
    /// through another cancellation channel before the driver can refuse stale work.
    pub fn with_authority(mut self, authority: Arc<dyn RequestAuthority>) -> Self {
        self.authority = Some(authority);
        self
    }

    /// Add an independent necessary gate while retaining the previous authority,
    /// cancellation signal and custody. Call only a fixed number of times for
    /// a funded operation. Either revocation stops an already queued request.
    pub fn require_also(mut self, additional: Arc<dyn RequestAuthority>) -> Self {
        self.authority = Some(match self.authority.take() {
            Some(original) => Arc::new(BothAuthorities(original, additional)),
            None => additional,
        });
        self
    }

    /// Retain extra service accounting through actual lower ownership without changing this
    /// token's ORIGINAL cancellation receiver or effect authority. Existing accounting is
    /// composed, never replaced/refunded. This grants no authority and cannot revive a revoked
    /// scope. Caller prepays the fixed two-owner Arc allocation and uses this once per bounded
    /// lower attempt, not as a peer-sized or unbounded recursive owner chain.
    ///
    /// Bytes ownership protects the original input separately; this keepalive follows drivers
    /// that serialize into a new Vec and drop those original Bytes before queued work retires.
    pub fn retain_custody(mut self, additional: SharedRequestKeepalive) -> Self {
        self.keepalive = Some(match self.keepalive.take() {
            Some(original) => Arc::new(ReplyCustody {
                _driver: original,
                _service: additional,
            }),
            None => additional,
        });
        self
    }

    /// Whether cancellation was published, its publisher disappeared, or authority was revoked.
    pub fn is_cancelled(&self) -> bool {
        *self.signal.borrow()
            || self.signal.has_changed().is_err()
            || self
                .authority
                .as_ref()
                .is_some_and(|owner| !owner.authorized())
    }

    /// Wait until cancellation is published or its authority disappears.
    pub async fn cancelled(&mut self) {
        let authority = self.authority.clone();
        while !self.is_cancelled() {
            if let Some(owner) = &authority {
                tokio::select! {
                    biased;
                    _ = owner.revoked() => break,
                    changed = self.signal.changed() => if changed.is_err() { break; },
                }
            } else if self.signal.changed().await.is_err() {
                break;
            }
        }
    }

    /// Clone the accounting authority for transport actor ownership.
    pub fn keepalive(&self) -> Option<SharedRequestKeepalive> {
        self.keepalive.clone()
    }
}

/// Maximum direct routes accepted by one peer-bound reciprocal-dial batch.
///
/// One IPv4 and one IPv6 candidate are sufficient for the repair protocol. Keeping the bound in
/// the transport seam means an alternate implementation cannot accidentally turn one signed
/// helper request into an arbitrarily large dial fan-out.
pub const MAX_PEER_DIAL_BATCH: usize = 2;

/// What the transport actor did with a runtime dial command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialSubmission {
    /// The exact endpoint entered the actor's pending/socket-start path.
    Submitted,
    /// No socket will start because the actor already has this endpoint covered.
    Suppressed,
    /// The permit was committed, but the transport rejected the dial immediately afterwards.
    ///
    /// This is deliberately distinct from [`DialSubmission::Suppressed`]. The caller must keep
    /// both its shared scheduler spend and its local policy spend charged, while also avoiding a
    /// success/cooldown claim for socket work that never started.
    FailedAfterCommit,
}

impl DialSubmission {
    /// Whether the transport accepted actual pending/socket work for this command.
    pub const fn is_submitted(self) -> bool {
        matches!(self, Self::Submitted)
    }

    /// Whether a caller may return its matching local policy reservation.
    ///
    /// Scheduler permits refund themselves when dropped before commit. This parallel local
    /// refund is valid only for the same pre-commit suppression case; an immediate transport
    /// failure after commit remains conservatively charged at both layers.
    pub const fn refunds_local_budget(self) -> bool {
        matches!(self, Self::Suppressed)
    }
}

/// A single-use, generation-bound authorization to submit one exact endpoint.
///
/// The object crosses the transport command boundary with the address it authorizes. Production
/// transports must keep it owned by their actor until duplicate/already-connected checks have
/// finished, then call [`DialPermit::commit_if_current`] immediately before the endpoint enters
/// the pending/socket-start path. Dropping it before that point refunds the reservation in the
/// scheduler that minted it.
///
/// Keeping this seam in `catcoms-rt` avoids making transports depend on the discovery crate while
/// still preventing a cancelled caller from reclaiming a command that is already queued.
pub trait DialPermit: Send + fmt::Debug {
    /// The exact canonical address this permit authorizes.
    fn address(&self) -> &str;

    /// Consume the permit if its accounting window is still current.
    ///
    /// `None` means the scheduler advanced to a new generation while the command was queued. The
    /// transport must suppress that stale command; it must not submit the endpoint uncharged.
    fn commit_if_current(self: Box<Self>) -> Option<String>;
}

/// Owned permit passed through an object-safe transport seam.
pub type BoxedDialPermit = Box<dyn DialPermit>;

/// Capacity-only response custody. Implementations prepay actual queued/lower response buffers
/// before accepting the bytes; they must not mutate protocol state or grant authorization.
pub trait ResponseBudget: Send + Sync + fmt::Debug {
    fn retain(
        self: Arc<Self>,
        actual_bytes: usize,
    ) -> Result<SharedRequestKeepalive, TransportError>;
}

/// An admitted response together with opaque custody for its actual lower serialized copy.
/// Native transports retain that owner until actual send/failure, separately from byte clones.
#[derive(Debug)]
pub struct ResponderReply {
    data: Bytes,
    effect: Option<Arc<dyn RequestAuthority>>,
    // Drop effect/route allocations before their original outside payer. Byte
    // owners retain separate clones while a serialized lower copy is still held.
    custody: Option<SharedRequestKeepalive>,
}
impl ResponderReply {
    /// Present-time application effect gate, independent of the driver's original ingress gate.
    /// Drivers MUST check both immediately before copying/submitting a response. Bytes/credits
    /// remain owned after revocation; a false observation grants no accounting refund.
    pub fn is_current(&self) -> bool {
        self.effect
            .as_ref()
            .is_none_or(|effect| effect.authorized())
    }
    /// Borrow the exact admitted bytes without detaching their capacity owner.
    pub fn data(&self) -> &Bytes {
        &self.data
    }
    /// Lend capacity custody only; this grants no response or application authorization.
    pub fn keepalive(&self) -> Option<SharedRequestKeepalive> {
        self.custody.clone()
    }
    /// Transfer the Bytes owner; its last clone still retains any response byte credit.
    /// This is not an authority check. Transport callers must check is_current at admission.
    pub fn into_bytes(self) -> Bytes {
        self.data
    }
}
/// Fixed two-owner composition: the driver prepays its lower serialization, while a service
/// can retain its own chain/read owner through that actual send. Never flatten either into byte
/// ownership alone: a native driver copies Bytes into a Vec and then drops those original bytes.
#[derive(Debug)]
struct ReplyCustody {
    _driver: SharedRequestKeepalive,
    _service: SharedRequestKeepalive,
}
struct OwnedReplyBytes {
    data: Bytes,
    _custody: SharedRequestKeepalive,
}
impl AsRef<[u8]> for OwnedReplyBytes {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}

/// Reply-bearing work may continue only while the driver still awaits its answer. This owner
/// is deliberately separate from ingress and byte custody: receiving a reply retires it before
/// the driver sends that reply, while the original ingress and response credits remain alive.
#[derive(Debug)]
struct ReplyLifetime {
    live: std::sync::atomic::AtomicBool,
    changed: watch::Sender<bool>,
    ingress: Option<Arc<dyn RequestAuthority>>,
}
impl ReplyLifetime {
    fn new(ingress: Option<Arc<dyn RequestAuthority>>) -> Arc<Self> {
        Arc::new(Self {
            live: std::sync::atomic::AtomicBool::new(true),
            changed: watch::channel(true).0,
            ingress,
        })
    }
    fn retire(&self) {
        self.live.store(false, std::sync::atomic::Ordering::Release);
        self.changed.send_replace(false);
    }
}
#[async_trait]
impl RequestAuthority for ReplyLifetime {
    fn authorized(&self) -> bool {
        self.live.load(std::sync::atomic::Ordering::Acquire)
            && self
                .ingress
                .as_ref()
                .is_none_or(|ingress| ingress.authorized())
    }
    async fn revoked(&self) {
        // Register before inspecting either owner, including a receiver dropped before the
        // first poll. Ingress implements the same register-before-recheck contract itself.
        let mut changed = self.changed.subscribe();
        while self.authorized() {
            if let Some(ingress) = &self.ingress {
                tokio::select! {
                    _ = ingress.revoked() => return,
                    result = changed.changed() => if result.is_err() { return; },
                }
            } else if changed.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Reply handle with optional exact driver lifetime and capacity owners. These owners grant
/// neither membership nor application effects; the handler still authenticates its request.
/// Dropping without replying surfaces honest NoResponse to the remote caller.
#[derive(Debug)]
pub struct Responder {
    reply: oneshot::Sender<ResponderReply>,
    /// Optional request accounting retained by in-memory delivery until the queued request is
    /// actually handled or dropped. Production libp2p keeps the same authority in `pending_req`.
    pub(crate) _keepalive: Option<SharedRequestKeepalive>,
    lifetime: Arc<ReplyLifetime>,
    response_budget: Option<Arc<dyn ResponseBudget>>,
    original_connection: Option<ConnectionLease>,
}

impl Responder {
    /// Send the reply back to the requester.
    pub fn respond(self, data: Bytes) {
        let _ = self.try_respond(data);
    }

    /// Hand the reply to the local forwarding channel, refusing a dropped receiver.
    /// Success means the channel accepted the bytes, even if they have not been read yet.
    /// It does NOT prove the transport driver sent them or that the remote peer received them.
    pub fn try_respond(self, data: Bytes) -> Result<(), TransportError> {
        self.try_respond_inner(data, None, None)
    }

    /// Queue a reply under an additional observing native scope/deadline authority. It must not
    /// keep its revocation publisher, Root, native entry or keys alive. Drivers repeat the check
    /// at actual response admission; success here proves only local channel acceptance.
    ///
    /// Do NOT include cancellation_authority() in this final effect gate: receiving the response
    /// retires that reply-wait lifetime BEFORE network send and would cancel every success.
    /// Deferred work uses scope + reply lifetime; final sending uses scope alone. Revocation
    /// cannot retract an already admitted send or refund still-owned buffers/lower requests.
    pub fn try_respond_with_authority(
        self,
        data: Bytes,
        authority: Arc<dyn RequestAuthority>,
    ) -> Result<(), TransportError> {
        self.try_respond_inner(data, Some(authority), None)
    }

    /// Queue a scoped response whose service capacity must follow BOTH original byte clones
    /// and the native driver's serialized lower copy until actual send/failure. The supplied
    /// owner is native accounting only: it grants no authority and does not replace the driver's
    /// independent ResponseBudget. A service must prepay it before accepting its bounded work.
    /// It must retain real buffers/credits, not an outer permit refunded when a waiter times out.
    pub fn try_respond_with_custody(
        self,
        data: Bytes,
        authority: Arc<dyn RequestAuthority>,
        service: SharedRequestKeepalive,
    ) -> Result<(), TransportError> {
        self.try_respond_inner(data, Some(authority), Some(service))
    }

    fn try_respond_inner(
        self,
        data: Bytes,
        effect: Option<Arc<dyn RequestAuthority>>,
        service: Option<SharedRequestKeepalive>,
    ) -> Result<(), TransportError> {
        // Use the SAME ordered owner on success and every early refusal: bytes
        // first, authority next, original service payment last. Separate function
        // parameters otherwise drop service before effect on an early return.
        let mut admitted = ResponderReply {
            data,
            effect,
            custody: service,
        };
        // Custody must protect the INPUT even when authority/receiver/budget refuses below.
        // This ordered owner must never return its service allowance while the final bytes
        // still exist. The later composite additionally covers actual driver serialization.
        if let Some(custody) = &admitted.custody {
            let data = std::mem::take(&mut admitted.data);
            admitted.data = Bytes::from_owner(OwnedReplyBytes {
                data,
                _custody: custody.clone(),
            });
        }
        if self
            .lifetime
            .ingress
            .as_ref()
            .is_some_and(|authority| !authority.authorized())
        {
            return Err(TransportError::Cancelled);
        }
        if admitted
            .effect
            .as_ref()
            .is_some_and(|effect| !effect.authorized())
        {
            return Err(TransportError::Cancelled);
        }
        // Preserve the ingress refusal above, but a known-dead reply receiver needs no new
        // capacity callback. Its retirement cannot refund any already-owned lower buffers.
        if self.reply.is_closed() || !self.lifetime.authorized() {
            return Err(TransportError::Closed);
        }
        let custody = self
            .response_budget
            .as_ref()
            .map(|budget| budget.clone().retain(admitted.data.len()))
            .transpose()?;
        admitted.custody = match (custody, admitted.custody.take()) {
            (Some(driver), Some(service)) => Some(Arc::new(ReplyCustody {
                _driver: driver,
                _service: service,
            }) as SharedRequestKeepalive),
            (Some(driver), None) => Some(driver),
            (None, service) => service,
        };
        if let Some(custody) = &admitted.custody {
            let data = std::mem::take(&mut admitted.data);
            admitted.data = Bytes::from_owner(OwnedReplyBytes {
                data,
                _custody: custody.clone(),
            });
        }
        self.reply
            .send(admitted)
            .map_err(|_| TransportError::Closed)
    }

    /// Driver ingress custody remains current only through its original connection and lower
    /// response owner. This is transport lifetime, not membership or application authorization.
    pub fn is_current(&self) -> bool {
        !self.reply.is_closed() && self.lifetime.authorized()
    }

    /// Attach the same transport lease that owns this request's ingress.
    /// Dedicated native services can then bind continuations to that exact
    /// connection. This lease grants no application authority by itself.
    pub fn with_original_connection(mut self, connection: ConnectionLease) -> Self {
        debug_assert!(self.original_connection.is_none());
        self.original_connection = Some(connection);
        self
    }

    pub fn original_connection(&self) -> Option<ConnectionLease> {
        self.original_connection
            .as_ref()
            .filter(|connection| connection.is_live() && self.is_current())
            .cloned()
    }

    /// A bounded native lifetime for deferred reply-bearing work. A receiver drop revokes it
    /// synchronously, so a queued lower driver can refuse work without waiting for a forwarding
    /// task to propagate cancellation. It also follows the original ingress revocation.
    ///
    /// This grants no membership, group, deadline or application authority. Compose those at
    /// each real effect edge. It ends when the receiver consumes a reply, BEFORE network send;
    /// drivers must retain their original ingress authority and actual byte/stream custody.
    /// Fire-and-forget notifications may already have no receiver and must not be discarded
    /// merely because this reply-specific lifetime is retired.
    pub fn cancellation_authority(&self) -> Arc<dyn RequestAuthority> {
        self.lifetime.clone()
    }

    /// Wait for receiver loss/consumption or original ingress revocation. Cancelling this wait
    /// does not consume the responder or release any accounting retained by other owners.
    pub async fn cancelled(&self) {
        self.lifetime.revoked().await;
    }

    /// Create a responder paired with its receiver. A transport implementation
    /// hands the [`Responder`] to the request handler (inside a
    /// [`TransportEvent::Request`]) and keeps the [`ResponderRx`] to await the
    /// reply and forward it over the wire.
    pub fn channel() -> (Responder, ResponderRx) {
        let (tx, rx) = oneshot::channel();
        let lifetime = ReplyLifetime::new(None);
        (
            Responder {
                reply: tx,
                _keepalive: None,
                lifetime: lifetime.clone(),
                response_budget: None,
                original_connection: None,
            },
            ResponderRx {
                reply: rx,
                _keepalive: None,
                lifetime,
            },
        )
    }

    /// Bind exact ingress lifetime and retained accounting before either half escapes. Both the
    /// application reply and driver waiter retain actual custody; dropping an outer waiter alone
    /// cannot refund a queued payload or a still-owned lower response channel.
    pub fn channel_owned(
        keepalive: SharedRequestKeepalive,
        authority: Arc<dyn RequestAuthority>,
        response_budget: Arc<dyn ResponseBudget>,
    ) -> (Responder, ResponderRx) {
        let (reply, receiver) = oneshot::channel();
        let lifetime = ReplyLifetime::new(Some(authority));
        (
            Responder {
                reply,
                _keepalive: Some(keepalive.clone()),
                lifetime: lifetime.clone(),
                response_budget: Some(response_budget),
                original_connection: None,
            },
            ResponderRx {
                reply: receiver,
                _keepalive: Some(keepalive),
                lifetime,
            },
        )
    }
}

/// The receiving half of a [`Responder`], held by a transport implementation.
#[derive(Debug)]
pub struct ResponderRx {
    reply: oneshot::Receiver<ResponderReply>,
    _keepalive: Option<SharedRequestKeepalive>,
    lifetime: Arc<ReplyLifetime>,
}

impl Drop for ResponderRx {
    fn drop(&mut self) {
        // Revoke before releasing any receiver/accounting field. Outstanding lower owners are
        // independent and remain charged; this only prevents another deferred effect.
        self.lifetime.retire();
    }
}

impl ResponderRx {
    /// Await the reply, or `None` if the responder was dropped without replying.
    pub async fn recv(self) -> Option<Bytes> {
        self.recv_owned().await.map(ResponderReply::into_bytes)
    }
    /// Keep the response's actual lower-owner custody distinct from its byte clones. Drivers
    /// transfer this keepalive into their pending table until real ResponseSent/Failure.
    pub async fn recv_owned(mut self) -> Option<ResponderReply> {
        // Keep the whole receiver (and its Drop) inside this future. Dropping an unpolled or
        // pending receive must synchronously revoke the authority exported to queued drivers.
        // A scope can retire after the handler queued its reply. This is the in-memory final
        // admission edge; native drivers MUST repeat it after this transfer before their copy.
        (&mut self.reply)
            .await
            .ok()
            .filter(ResponderReply::is_current)
    }
}

/// Address family used by one live transport path.
///
/// This deliberately describes the local node's observed connection endpoint, not a claim that
/// the same family is reachable from every other member. Keeping the type in `catcoms-rt` lets
/// the sync layer consume the evidence without depending on libp2p's address types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionFamily {
    /// An IPv4 endpoint.
    Ipv4,
    /// An IPv6 endpoint.
    Ipv6,
    /// A DNS-named endpoint whose eventual IP family is not represented here.
    Dns,
    /// An in-process libp2p memory endpoint (tests and local tooling).
    Memory,
    /// The endpoint did not carry a family this version understands.
    Unknown,
}

/// Transport used by one live peer connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionTransport {
    /// TCP without a WebSocket component.
    Tcp,
    /// QUIC v1 over UDP.
    QuicV1,
    /// WebSocket or secure WebSocket.
    WebSocket,
    /// A libp2p circuit-relay path. This takes precedence over the relay's underlying transport.
    CircuitRelay,
    /// An in-process libp2p memory transport.
    Memory,
    /// The endpoint did not carry a transport this version understands.
    Unknown,
}

/// Which side opened one live connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionDirection {
    /// Libp2p represented this side as the dialer endpoint. During hole punching the negotiated
    /// stream role can differ, so this must not be presented as proof of who initiated contact.
    Dialer,
    /// Libp2p represented this side as the listener endpoint.
    Listener,
}

/// A coarse, privacy-preserving description of one live connection.
///
/// No IP address or connection identifier crosses this seam. Multiple physical connections that
/// share the same description are intentionally deduplicated in the diagnostic snapshot: the
/// product needs to explain *how* a member is reachable, not expose low-level connection state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionPath {
    /// Address family observed on the connection endpoint.
    pub family: ConnectionFamily,
    /// Transport observed on the connection endpoint.
    pub transport: ConnectionTransport,
    /// The local libp2p endpoint role (not necessarily the socket initiator during hole punching).
    pub direction: ConnectionDirection,
}

/// Maximum full-path snapshot a [`MeshTransport`] implementation may emit in one event.
///
/// Production connection limits keep snapshots much smaller. This public seam is also implemented
/// by tests and may be implemented by alternate transports, so consumers need a declared bound
/// before sorting or deduplicating caller-owned input.
pub const MAX_CONNECTION_PATH_SNAPSHOT: usize = 64;

/// Maximum peers returned by [`MeshTransport::connection_snapshot`].
///
/// Production's swarm limit is 320 established connections, so a larger alternate-transport
/// snapshot cannot describe state the product supports and would only create unbounded startup
/// work in consumers.
pub const MAX_CONNECTED_PEER_SNAPSHOT: usize = 320;

/// One peer in a transport's present-time connection snapshot.
///
/// This is deliberately a read-only, coarse companion to the ordered event stream. It lets an
/// admission or infrastructure waiter observe liveness without stealing [`TransportEvent`] values
/// from the eventual owner. A consumer must not seed state from this snapshot and then replay an
/// older queued stream unless its transport supplies a shared revision watermark; this legacy seam
/// deliberately does not. The snapshot carries no membership meaning and no network addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerConnectionSnapshot {
    /// The transport peer that is connected at the instant of the snapshot.
    pub peer: PeerId,
    /// The current privacy-preserving paths for that peer.
    pub active: Vec<ConnectionPath>,
}

/// An inbound transport event, drained via [`MeshTransport::next_event`].
#[derive(Debug)]
pub enum TransportEvent {
    /// Best-effort gossip was dropped under bounded local delivery pressure. Reconcile through
    /// existing authenticated membership/document recovery; this signal itself grants nothing.
    RecoveryNeeded,
    /// A gossip message delivered on a subscribed topic.
    Gossip {
        /// The topic it arrived on.
        topic: Topic,
        /// The originating peer.
        from: PeerId,
        /// The payload.
        data: Bytes,
    },
    /// An inbound request awaiting a reply via `responder`.
    Request {
        /// The requesting peer.
        from: PeerId,
        /// The protocol the request was sent on.
        proto: ProtocolId,
        /// The request payload.
        data: Bytes,
        /// Reply handle.
        responder: Responder,
    },
    /// A peer became reachable.
    PeerConnected(PeerId),
    /// The coarse set of paths currently carrying connections to `peer` changed.
    ///
    /// `newly_established` is present only for an establishment edge and lets consumers retain a
    /// time-bounded historical success after the connection closes. `active` is a full snapshot,
    /// not a delta, so consumers do not reconstruct path state. Events share the ordered
    /// `MeshTransport::next_event` stream; no cross-stream reordering guarantee is implied.
    /// These are aggregate liveness edges, not one event per socket. Under congestion a driver
    /// may coalesce a connection generation which was never announced to this stream. An
    /// announced generation's disconnect and empty paths precede its replacement's connect;
    /// captured connection leases still revoke immediately, before event consumption.
    PeerPathsChanged {
        /// The peer whose path set changed.
        peer: PeerId,
        /// Live path descriptions. Implementations must send at most
        /// [`MAX_CONNECTION_PATH_SNAPSHOT`] entries; production sends sorted/deduplicated rows,
        /// while consumers still validate and normalize custom implementations.
        active: Vec<ConnectionPath>,
        /// The path that caused this update, when a new connection was established.
        newly_established: Option<ConnectionPath>,
    },
    /// A peer became unreachable.
    PeerDisconnected(PeerId),
}

/// A peer surfaced by rendezvous discovery (rt-native, libp2p-free). `peer` is the discovered
/// node's opaque transport-id bytes (the same encoding passed back to `dial`/used as a dedup key);
/// `addresses` are its advertised dialable addresses; `namespace` is the rendezvous namespace it
/// was found under. Surfaced only; the discovery/dial policy above the transport decides what to
/// dial (the transport never auto-dials a discovered record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredPeer {
    /// The discovered node's opaque transport-id bytes.
    pub peer: Vec<u8>,
    /// Its advertised dialable addresses.
    pub addresses: Vec<String>,
    /// The rendezvous namespace it was discovered under.
    pub namespace: String,
    /// The record's own signed sequence number, for the discovery policy's anti-replay freshness.
    pub seq: u64,
}

/// Confirmation that this node's record was registered at one rendezvous namespace.
///
/// `ttl_secs` is a lease granted by the rendezvous node, not a promise that the record remains
/// usable for that entire period. Consumers renew before it expires and stop treating a missing
/// renewal as current registration evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendezvousRegistration {
    /// Opaque transport id of the rendezvous node that granted the lease.
    pub rendezvous_node: Vec<u8>,
    /// The exact namespace registered.
    pub namespace: String,
    /// Granted lease lifetime in seconds.
    pub ttl_secs: u64,
}

/// Outbound-only handle to one original driver's bounded publication queue.
/// This handle carries neither an event consumer nor an effect authority.
#[async_trait]
pub trait AuthorizedMeshPublication: Send + Sync {
    async fn submit(
        &self,
        topic: Topic,
        data: Bytes,
        authority: RequestCancellation,
    ) -> Result<PublishSubmission, PublishOnceError>;
}

/// The messaging seam. Outbound operations take `&self` so the transport can be
/// shared (e.g. behind an `Arc`); [`MeshTransport::next_event`] is single-consumer.
#[async_trait]
pub trait MeshTransport: Send + Sync {
    /// This node's peer id.
    fn local_peer(&self) -> PeerId;

    /// Return the transport's current connected-peer/path state without consuming its ordered
    /// event stream.
    ///
    /// Transports without an independently queryable connection table may keep the empty default;
    /// their consumers continue to learn liveness from [`MeshTransport::next_event`]. Implementors
    /// must return at most [`MAX_CONNECTED_PEER_SNAPSHOT`] entries and bound each `active` vector
    /// by [`MAX_CONNECTION_PATH_SNAPSHOT`].
    fn connection_snapshot(&self) -> Vec<PeerConnectionSnapshot> {
        Vec::new()
    }
    /// Capture the actual driver's current connection owner without consuming events. Consumers
    /// must retain and recheck this exact lease at queued submission and completion. A current
    /// snapshot alone cannot distinguish disconnect/reconnect before its events are drained.
    /// Unsupported transports return None; upgraded effects must fail closed, never synthesize it.
    fn connection_lease(&self, _peer: PeerId) -> Option<ConnectionLease> {
        None
    }
    /// Legacy maintenance may use event-driven fencing on unsupported transports. Implementors
    /// with this capability return true even while a peer is disconnected (and its lease None).
    fn supports_connection_leases(&self) -> bool {
        false
    }

    /// Whether this implementation actually forwards the connected, cancellable request seam.
    ///
    /// A caller which must durably spend an execution allowance before submission needs this
    /// local capability BEFORE spending it. Connection leases alone do not imply that a wrapper
    /// implements [`MeshTransport::request_connected_cancellable`]; its default refuses. Return
    /// true only when that exact method preserves cancellation, actual-completion keepalive and
    /// no-redial admission. This is trusted implementation metadata, never remote membership,
    /// route liveness or proof that a particular request will succeed. Recheck the actual lease
    /// and authority at submission. Wrappers must forward both this flag and the method.
    fn supports_connected_cancellable_requests(&self) -> bool {
        false
    }

    /// Start receiving gossip on `topic`.
    async fn subscribe(&self, topic: Topic) -> Result<(), TransportError>;

    /// Stop receiving gossip on `topic`.
    async fn unsubscribe(&self, topic: Topic) -> Result<(), TransportError>;

    /// Fan a message out to every other subscriber of `topic` (best-effort).
    async fn publish(&self, topic: Topic, data: Bytes) -> Result<(), TransportError>;

    /// Attempt gossip once and await the DRIVER's result, without a transport-owned application
    /// retry queue. The default fails closed; falling back to `publish` would silently weaken
    /// this contract. Payload/topic lengths are capped by the `MAX_PUBLISH_ONCE_*` constants.
    ///
    /// Dropping the future cancels work if observed before driver admission. Admission and drop
    /// can race: once the synchronous gossip attempt begins it cannot be retracted. Normal gossip
    /// caching/forwarding and network buffering remain possible, even after a NoPeers/QueuesFull
    /// error. This is NOT delivery, expiry, authorization, or a "no bytes escaped" guarantee.
    /// Lifecycle-sensitive callers must hold their own authority through admission and recover
    /// uncertain results by stable operation id, never by treating failure as a clean rollback.
    async fn publish_once(
        &self,
        _topic: Topic,
        _data: Bytes,
    ) -> Result<PublishSubmission, PublishOnceError> {
        Err(PublishOnceError::Unsupported)
    }

    /// One-shot publication with original revocable custody, checked by the driver immediately
    /// before its synchronous gossip attempt. Checking only before an await/command enqueue is
    /// insufficient: the mount or admission can retire while that command is queued. A completed
    /// admission cannot be recalled, and revocation never refunds still-owned lower work.
    ///
    /// Unsupported transports fail closed; there is deliberately no legacy-publication fallback.
    async fn publish_once_authorized(
        &self,
        _topic: Topic,
        _data: Bytes,
        _authority: RequestCancellation,
    ) -> Result<PublishSubmission, PublishOnceError> {
        Err(PublishOnceError::Unsupported)
    }

    /// Capture the actual driver without lending its event stream or owning its lifecycle.
    /// Callers reserve retained-handle and queued-envelope capacity before capture.
    fn capture_authorized_publication(&self) -> Option<Box<dyn AuthorizedMeshPublication>> {
        None
    }

    /// Send an addressed request to `peer` and await its reply.
    async fn request(
        &self,
        peer: PeerId,
        proto: ProtocolId,
        data: Bytes,
    ) -> Result<Bytes, TransportError>;

    /// Send an addressed request whose caller may explicitly retire it.
    ///
    /// This has no default deliberately: every transport must state where the keepalive lives
    /// after caller cancellation. An inherited wrapper around `request` is unsafe when that future
    /// can transfer work into a lower actor before it is dropped.
    async fn request_cancellable(
        &self,
        peer: PeerId,
        proto: ProtocolId,
        data: Bytes,
        cancellation: RequestCancellation,
    ) -> Result<Bytes, TransportError>;

    /// Send an addressed request only over a connection that is live at handling time.
    ///
    /// Repair helpers use this to forward authenticated control traffic without silently dialing
    /// the target on the helper's behalf. The fail-closed default is intentional: a transport
    /// that cannot prove this property must report the target unreachable rather than delegate to
    /// [`MeshTransport::request`], whose implementation may consult a recent-address cache.
    async fn request_connected(
        &self,
        peer: PeerId,
        _proto: ProtocolId,
        _data: Bytes,
    ) -> Result<Bytes, TransportError> {
        Err(TransportError::Unreachable(peer))
    }

    /// Cancellable, accounted request over a connection that is still live at driver admission.
    ///
    /// File-provider fallback must neither redial an old route nor recycle concurrency while a
    /// cancelled stream is still owned below the caller. Implementations without both properties
    /// fail closed instead of delegating to a dialing or unaccounted request method.
    async fn request_connected_cancellable(
        &self,
        peer: PeerId,
        _proto: ProtocolId,
        _data: Bytes,
        _cancellation: RequestCancellation,
    ) -> Result<Bytes, TransportError> {
        Err(TransportError::Unreachable(peer))
    }

    /// Send an addressed message to `peer` **without waiting for a reply**, returning as soon as
    /// it is queued for sending.
    ///
    /// For traffic whose reply carries no information: call signalling, where the receiver queues
    /// the payload and deliberately never answers with data. The distinction is not cosmetic.
    /// [`MeshTransport::request`] parks its caller until the remote answers or the request/response
    /// timeout fires, which is seconds against a peer that has gone away; a caller driving an actor
    /// loop stalls every other thing that loop serves for that whole window, including the
    /// disconnect handling and re-dial that would have repaired the route. Delivery problems
    /// surface in the transport's own logs rather than in this return value, because there is no
    /// useful answer to give a caller that is not allowed to wait.
    ///
    /// The default delegates to `request` and discards the reply, which is what a transport whose
    /// requests complete immediately (the in-memory one used by tests) wants anyway.
    async fn notify(
        &self,
        peer: PeerId,
        proto: ProtocolId,
        data: Bytes,
    ) -> Result<(), TransportError> {
        self.request(peer, proto, data).await.map(|_| ())
    }

    /// Queue a notification only when `peer` is live at handling time.
    ///
    /// Addressed repair forwarding uses this form so an inbound helper request can acknowledge
    /// immediately and cannot make the sole group actor wait on a second member. As with
    /// [`MeshTransport::request_connected`], the default fails closed rather than implicitly
    /// dialing through an implementation's recent-address cache.
    async fn notify_connected(
        &self,
        peer: PeerId,
        _proto: ProtocolId,
        _data: Bytes,
    ) -> Result<(), TransportError> {
        Err(TransportError::Unreachable(peer))
    }

    /// Admit an authorized connected-only notification, acknowledging local driver admission
    /// only. The lower request retains cancellation.keepalive through actual response/failure,
    /// but response payloads are discarded in the driver, never queued as application answers.
    /// Unsupported transports fail closed; falling back to request would add unbudgeted replies.
    async fn notify_connected_cancellable(
        &self,
        peer: PeerId,
        _proto: ProtocolId,
        _data: Bytes,
        _cancellation: RequestCancellation,
    ) -> Result<(), TransportError> {
        Err(TransportError::Unreachable(peer))
    }

    /// Await the next inbound event. Returns `None` once the transport is closed.
    /// Intended to be driven by a single consumer task.
    async fn next_event(&self) -> Option<TransportEvent>;

    // --- rendezvous discovery (optional; default no-op for transports without it) -----------
    //
    // These let a higher layer drive steady-state rendezvous discovery generically. `rz_node` is
    // the rendezvous node's opaque transport-id bytes; `namespace` is a (member-only-derived)
    // rendezvous namespace; addresses are dialable address strings. The defaults make a transport
    // without rendezvous support inert: the control verbs succeed as no-ops and `next_discovered`
    // never resolves (so a `select!` arm awaiting it simply never fires; returning `None` would
    // busy-loop the caller's loop).

    /// Register our advertised external addresses under `namespace` at rendezvous `rz_node`.
    async fn rendezvous_register(
        &self,
        _namespace: &str,
        _rz_node: &[u8],
    ) -> Result<(), TransportError> {
        Ok(())
    }

    /// Ask `rz_node` for peers registered under `namespace`; results surface via
    /// [`MeshTransport::next_discovered`] and are NEVER auto-dialed.
    async fn rendezvous_discover(
        &self,
        _namespace: &str,
        _rz_node: &[u8],
    ) -> Result<(), TransportError> {
        Ok(())
    }

    /// Dial a peer address string at runtime (the higher layer's chosen dial, post-policy).
    async fn dial_addr(&self, _addr: &str) -> Result<(), TransportError> {
        Ok(())
    }

    /// Dial with actor acknowledgement. Transports without an actor preserve their existing
    /// behavior and report submission after `dial_addr` succeeds.
    async fn dial_addr_outcome(&self, addr: &str) -> Result<DialSubmission, TransportError> {
        self.dial_addr(addr).await?;
        Ok(DialSubmission::Submitted)
    }

    /// Submit one scheduler permit through this transport's dial boundary.
    ///
    /// Actor-backed transports override this and transfer ownership into the actor. The fallback
    /// commits before awaiting the legacy dial call. That may conservatively spend a permit when
    /// an alternate transport later suppresses or rejects it, but it can never refund a queued
    /// attempt after caller cancellation.
    async fn dial_permit(&self, permit: BoxedDialPermit) -> Result<DialSubmission, TransportError> {
        let Some(address) = permit.commit_if_current() else {
            return Ok(DialSubmission::Suppressed);
        };
        // The scheduler spend became irreversible above. Preserve that fact even when a legacy
        // transport reports suppression or an error after the commit; returning `Suppressed`
        // would make the caller refund a second, local policy budget for work that is already
        // charged globally.
        Ok(match self.dial_addr_outcome(&address).await {
            Ok(DialSubmission::Submitted) => DialSubmission::Submitted,
            Ok(DialSubmission::Suppressed | DialSubmission::FailedAfterCommit) | Err(_) => {
                DialSubmission::FailedAfterCommit
            }
        })
    }

    /// Submit a small direct-route batch explicitly bound to `peer`.
    ///
    /// Production revalidates every terminal `/p2p` component inside its actor before any socket
    /// can start. The default is fail-closed because a generic string-only transport cannot prove
    /// that relationship. Callers must already have applied their discovery policy and shared
    /// endpoint scheduler; this seam is the final confused-deputy guard, not a replacement for
    /// those budgets.
    async fn dial_peer_batch(
        &self,
        peer: PeerId,
        _addresses: &[String],
    ) -> Result<Vec<DialSubmission>, TransportError> {
        Err(TransportError::Unreachable(peer))
    }

    /// Submit a small peer-bound batch while retaining each scheduler permit across the transport
    /// ownership boundary.
    ///
    /// The fallback commits before its first await and then calls the legacy batch seam. It is
    /// intentionally conservative; production overrides this so actor-side suppression refunds
    /// permits. A stale permit is represented as `Suppressed` in its original result position.
    async fn dial_peer_permits(
        &self,
        peer: PeerId,
        permits: Vec<BoxedDialPermit>,
    ) -> Result<Vec<DialSubmission>, TransportError> {
        if permits.is_empty() || permits.len() > MAX_PEER_DIAL_BATCH {
            return Err(TransportError::InvalidDialBatch);
        }
        let mut addresses = Vec::with_capacity(permits.len());
        let mut current = Vec::with_capacity(permits.len());
        for permit in permits {
            match permit.commit_if_current() {
                Some(address) => {
                    current.push(true);
                    addresses.push(address);
                }
                None => current.push(false),
            }
        }
        if addresses.is_empty() {
            return Ok(vec![DialSubmission::Suppressed; current.len()]);
        }
        // Every address in this downstream call has already committed its permit. A transport
        // error, a shorter-than-promised outcome vector, or downstream suppression must therefore
        // remain charged rather than being rewritten as pre-commit `Suppressed`.
        let mut submitted = self
            .dial_peer_batch(peer, &addresses)
            .await
            .ok()
            .map(Vec::into_iter);
        Ok(current
            .into_iter()
            .map(|is_current| {
                if is_current {
                    match submitted.as_mut().and_then(Iterator::next) {
                        Some(DialSubmission::Submitted) => DialSubmission::Submitted,
                        Some(DialSubmission::Suppressed | DialSubmission::FailedAfterCommit)
                        | None => DialSubmission::FailedAfterCommit,
                    }
                } else {
                    DialSubmission::Suppressed
                }
            })
            .collect())
    }

    /// Advertise `addr` as an externally-reachable address, so a rendezvous registration can flush.
    async fn add_external_addr(&self, _addr: &str) -> Result<(), TransportError> {
        Ok(())
    }

    /// Await the next rendezvous-discovered peer. The default never resolves (a transport without
    /// rendezvous never surfaces one), so a `select!` arm awaiting it is inert.
    async fn next_discovered(&self) -> Option<DiscoveredPeer> {
        std::future::pending().await
    }

    /// Await a successful rendezvous registration and its granted TTL. The inert default mirrors
    /// [`MeshTransport::next_discovered`] for transports without rendezvous support.
    async fn next_registered(&self) -> Option<RendezvousRegistration> {
        std::future::pending().await
    }

    // --- eviction (optional; default no-op for transports without a connection to sever) ------

    /// **Evict** `peer`: sever any live connection to it and refuse new ones from it.
    ///
    /// The membership layer calls this when a Remove commit is applied. Rotating the routing
    /// secret takes the removed member's *keys* away; without this it stays **attached**, which
    /// is what lets it keep a granted circuit reservation and keep observing that the group is
    /// active over a link it already holds. That is not a removal.
    ///
    /// **Best-effort by construction, in two ways, and neither is a bug to be fixed here.**
    ///
    /// 1. The caller only knows the peer id the removed device **asserted about itself** (the
    ///    `peer_id` field of its own signed peer record). The signature binds that value to its
    ///    signer, but nothing binds it to *naming* its signer, so the value is attacker-chosen:
    ///    a member that lied about its peer id evades the disconnect, and one that named a third
    ///    party can aim it at somebody else. Binding a device key to a transport identity is a
    ///    documented deferral; until it lands, the caller is responsible for the checks that
    ///    make acting on the value safe (see `ChannelSync::queue_eviction`), and an implementor
    ///    of this trait must refuse to evict any peer its own configuration relies on.
    /// 2. A transport with no notion of a connection (the in-memory test network) cannot honour
    ///    it at all, which is why the default is inert rather than an error: a caller must not
    ///    have to know which transport it is on, and a failure here must never abort a removal
    ///    that has already been committed to the MLS group.
    ///
    /// Treat it as defence in depth on top of the key rotation, never as the thing that keeps a
    /// removed member out.
    async fn evict_peer(&self, _peer: PeerId) -> Result<(), TransportError> {
        Ok(())
    }

    /// Lift an eviction, because `peer`'s device has been **admitted to the group again**.
    ///
    /// Removal is not the end of a relationship in this product: it ships a re-invite, and a
    /// node's transport identity is stable across restarts, so without this a re-invited member
    /// would dial its inviter, be refused at the connection handler, and see the join time out
    /// with nothing to diagnose. Every peer holding the old eviction would refuse it too.
    ///
    /// The membership layer, not a timer, decides when this fires: readmission is an
    /// authenticated group event, and elapsed time is not evidence of anything.
    async fn unevict_peer(&self, _peer: PeerId) -> Result<(), TransportError> {
        Ok(())
    }
}

#[cfg(test)]
mod authority_tests {
    use super::*;
    use std::future::Future;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn request_custody_retains_both_original_and_additional_through_lower_clones() {
        #[derive(Debug)]
        struct Credit(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for Credit {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let retired = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (owner, receiver) = watch::channel(false);
        let cancellation =
            RequestCancellation::new(receiver, Some(Arc::new(Credit(retired.clone()))))
                .retain_custody(Arc::new(Credit(retired.clone())));
        let clone = cancellation.clone();
        let lower = clone.keepalive().unwrap();
        drop(cancellation);
        drop(clone);
        assert_eq!(retired.load(Ordering::SeqCst), 0);
        drop(owner); // accounting owners cannot renew the retired original signal
        assert_eq!(retired.load(Ordering::SeqCst), 0);
        drop(lower);
        assert_eq!(retired.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn request_custody_preserves_original_signal_and_effect_refusal() {
        let (owner, receiver) = watch::channel(true);
        let mut cancellation =
            RequestCancellation::new(receiver, None).retain_custody(Arc::new(()));
        assert!(cancellation.is_cancelled());
        cancellation.cancelled().await;
        drop(owner);
        let (_owner, receiver) = watch::channel(false);
        let authority = Gate::new(false);
        let mut cancellation = RequestCancellation::new(receiver, None)
            .with_authority(authority.clone())
            .retain_custody(Arc::new(()));
        assert!(!cancellation.is_cancelled());
        authority.revoke();
        assert!(cancellation.is_cancelled());
        cancellation.cancelled().await;
    }

    #[derive(Debug)]
    struct DropOrderPayer(Arc<AtomicBool>);
    impl Drop for DropOrderPayer {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    #[derive(Debug)]
    struct DropOrderAuthority {
        payer_live: Arc<AtomicBool>,
        dropped: Arc<AtomicBool>,
        allowed: bool,
    }
    impl Drop for DropOrderAuthority {
        fn drop(&mut self) {
            assert!(
                self.payer_live.load(Ordering::Acquire),
                "original outside payer must outlive final authority destruction"
            );
            self.dropped.store(true, Ordering::Release);
        }
    }
    #[async_trait]
    impl RequestAuthority for DropOrderAuthority {
        fn authorized(&self) -> bool {
            self.allowed
        }
        async fn revoked(&self) {
            if self.allowed {
                std::future::pending::<()>().await;
            }
        }
    }
    type DropOrderOwners = (
        Arc<AtomicBool>,
        Arc<AtomicBool>,
        Arc<dyn RequestAuthority>,
        SharedRequestKeepalive,
    );
    fn drop_order_owners(allowed: bool) -> DropOrderOwners {
        let live = Arc::new(AtomicBool::new(true));
        let dropped = Arc::new(AtomicBool::new(false));
        let authority = Arc::new(DropOrderAuthority {
            payer_live: live.clone(),
            dropped: dropped.clone(),
            allowed,
        });
        let payer = Arc::new(DropOrderPayer(live.clone()));
        (live, dropped, authority, payer)
    }
    #[test]
    fn request_cancellation_destroys_final_authority_before_original_keepalive() {
        let (live, dropped, authority, payer) = drop_order_owners(true);
        let (_signal, receive) = watch::channel(false);
        let cancellation = RequestCancellation::new(receive, Some(payer)).with_authority(authority);
        drop(cancellation);
        assert!(dropped.load(Ordering::Acquire));
        assert!(!live.load(Ordering::Acquire));
    }
    #[test]
    fn parked_cancellation_observation_does_not_retain_request_owners() {
        let (live, dropped, authority, payer) = drop_order_owners(true);
        let (signal, receive) = watch::channel(false);
        let cancellation = RequestCancellation::new(receive, Some(payer)).with_authority(authority);
        let observation = cancellation.observe();
        assert!(!observation.is_cancelled());
        drop(cancellation);
        assert!(dropped.load(Ordering::Acquire));
        assert!(!live.load(Ordering::Acquire));
        assert!(observation.is_cancelled());

        let cancellation = RequestCancellation::new(signal.subscribe(), None);
        let observation = cancellation.observe();
        drop(cancellation);
        assert!(!observation.is_cancelled());
        signal.send_replace(true);
        assert!(observation.is_cancelled());
    }
    #[tokio::test]
    async fn responder_reply_success_and_refusal_destroy_authority_before_service_payer() {
        #[derive(Debug)]
        struct RefusingBudget;
        impl ResponseBudget for RefusingBudget {
            fn retain(self: Arc<Self>, _: usize) -> Result<SharedRequestKeepalive, TransportError> {
                Err(TransportError::Closed)
            }
        }
        for mode in [0, 1, 2] {
            let allowed = mode != 1;
            let (live, dropped, authority, payer) = drop_order_owners(allowed);
            let (mut responder, receive) = Responder::channel();
            if mode == 2 {
                responder.response_budget = Some(Arc::new(RefusingBudget));
            }
            let result = responder.try_respond_with_custody(
                Bytes::from_static(b"paid response"),
                authority,
                payer,
            );
            if mode == 0 {
                result.unwrap();
                let reply = receive.recv_owned().await.unwrap();
                assert!(live.load(Ordering::Acquire));
                assert!(!dropped.load(Ordering::Acquire));
                drop(reply);
            } else if mode == 1 {
                assert!(matches!(result, Err(TransportError::Cancelled)));
            } else {
                assert!(matches!(result, Err(TransportError::Closed)));
            }
            assert!(dropped.load(Ordering::Acquire));
            assert!(!live.load(Ordering::Acquire));
        }
    }

    #[derive(Debug)]
    struct Gate {
        live: AtomicBool,
        changed: watch::Sender<bool>,
        revoke_at_registration: bool,
    }
    impl Gate {
        fn new(revoke_at_registration: bool) -> Arc<Self> {
            Arc::new(Self {
                live: AtomicBool::new(true),
                changed: watch::channel(false).0,
                revoke_at_registration,
            })
        }
        fn revoke(&self) {
            self.live.store(false, Ordering::Release);
            self.changed.send_replace(true);
        }
    }
    #[async_trait]
    impl RequestAuthority for Gate {
        fn authorized(&self) -> bool {
            self.live.load(Ordering::Acquire)
        }
        async fn revoked(&self) {
            // Exercise revocation between the caller's first check and wake registration.
            if self.revoke_at_registration {
                self.revoke();
            }
            let mut receiver = self.changed.subscribe();
            while self.authorized() {
                if receiver.changed().await.is_err() {
                    break;
                }
            }
        }
    }

    #[tokio::test]
    async fn request_authority_refuses_stale_queued_work_without_a_propagation_task() {
        let (_cancel, receiver) = watch::channel(false);
        let authority = Gate::new(false);
        let mut cancellation =
            RequestCancellation::new(receiver, None).with_authority(authority.clone());
        assert!(!cancellation.is_cancelled());
        authority.revoke();
        assert!(cancellation.is_cancelled());
        cancellation.cancelled().await;
    }

    #[tokio::test]
    async fn each_independent_workspace_gate_retires_the_original_waiter() {
        for lost in 0..4 {
            let (cancel, receiver) = watch::channel(false);
            let gates = [Gate::new(false), Gate::new(false), Gate::new(false)];
            let scope = RequestCancellation::new(receiver, None)
                .with_authority(gates[0].clone())
                .require_also(gates[1].clone())
                .require_also(gates[2].clone());
            let mut queued = scope.clone();
            let mut waiting = std::pin::pin!(queued.cancelled());
            std::future::poll_fn(|cx| {
                assert!(waiting.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            if lost < 3 {
                gates[lost].revoke();
            } else {
                cancel.send_replace(true);
            }
            assert!(scope.is_cancelled());
            waiting.await;
        }
    }

    #[tokio::test]
    async fn request_authority_registration_race_and_pending_revocation_wake() {
        for at_registration in [true, false] {
            let (_cancel, receiver) = watch::channel(false);
            let authority = Gate::new(at_registration);
            let mut cancellation =
                RequestCancellation::new(receiver, None).with_authority(authority.clone());
            // Poll once to prove the ordinary path registered a pending waiter. The race path
            // revokes while that waiter is being registered and must already be ready.
            let mut waiting = std::pin::pin!(cancellation.cancelled());
            std::future::poll_fn(|cx| {
                let polled = waiting.as_mut().poll(cx);
                if at_registration {
                    assert!(polled.is_ready());
                } else {
                    assert!(polled.is_pending());
                }
                std::task::Poll::Ready(())
            })
            .await;
            authority.revoke();
            if !at_registration {
                waiting.await;
            }
        }
    }

    #[test]
    fn a_closed_cancellation_owner_refuses_queued_work() {
        let (cancel, receiver) = watch::channel(false);
        let cancellation = RequestCancellation::new(receiver, None);
        drop(cancel);
        assert!(cancellation.is_cancelled());
    }

    #[derive(Debug)]
    struct UnusedBudget;
    impl ResponseBudget for UnusedBudget {
        fn retain(self: Arc<Self>, _: usize) -> Result<SharedRequestKeepalive, TransportError> {
            panic!("revoked ingress must refuse before retaining response bytes")
        }
    }

    #[test]
    fn refused_service_reply_releases_original_bytes_before_its_last_capacity_owner() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Input {
            data: Vec<u8>,
            dropped: Arc<AtomicBool>,
        }
        impl AsRef<[u8]> for Input {
            fn as_ref(&self) -> &[u8] {
                &self.data
            }
        }
        impl Drop for Input {
            fn drop(&mut self) {
                self.dropped.store(true, Ordering::SeqCst);
            }
        }
        #[derive(Debug)]
        struct Credit {
            input_dropped: Arc<AtomicBool>,
            observed_retired: Arc<AtomicBool>,
        }
        impl Drop for Credit {
            fn drop(&mut self) {
                self.observed_retired
                    .store(self.input_dropped.load(Ordering::SeqCst), Ordering::SeqCst);
            }
        }
        #[derive(Debug)]
        struct Refuse;
        impl ResponseBudget for Refuse {
            fn retain(self: Arc<Self>, _: usize) -> Result<SharedRequestKeepalive, TransportError> {
                Err(TransportError::NoResponse)
            }
        }
        // Exercise every refusal BEFORE the accepted-response composite is created.
        for boundary in 0..4 {
            let input_dropped = Arc::new(AtomicBool::new(false));
            let observed_retired = Arc::new(AtomicBool::new(false));
            let data = Bytes::from_owner(Input {
                data: vec![7; 1024],
                dropped: input_dropped.clone(),
            });
            let service: SharedRequestKeepalive = Arc::new(Credit {
                input_dropped,
                observed_retired: observed_retired.clone(),
            });
            let effect = Gate::new(false);
            let ingress = Gate::new(false);
            let (responder, receiver) =
                Responder::channel_owned(Arc::new(()), ingress.clone(), Arc::new(Refuse));
            if boundary == 0 {
                effect.revoke();
            }
            if boundary == 3 {
                ingress.revoke();
            }
            let receiver = if boundary == 1 {
                drop(receiver);
                None
            } else {
                Some(receiver)
            };
            assert!(responder
                .try_respond_with_custody(data, effect, service)
                .is_err());
            assert!(
                observed_retired.load(Ordering::SeqCst),
                "boundary {boundary} refunded live input bytes"
            );
            drop(receiver);
        }
    }

    #[tokio::test]
    async fn deferred_reply_authority_follows_original_ingress_and_registration_race() {
        for at_registration in [true, false] {
            let ingress = Gate::new(at_registration);
            let (responder, _receiver) =
                Responder::channel_owned(Arc::new(()), ingress.clone(), Arc::new(UnusedBudget));
            let authority = responder.cancellation_authority();
            assert!(authority.authorized());
            let mut waiting = std::pin::pin!(authority.revoked());
            std::future::poll_fn(|cx| {
                let polled = waiting.as_mut().poll(cx);
                assert_eq!(polled.is_ready(), at_registration);
                std::task::Poll::Ready(())
            })
            .await;
            ingress.revoke();
            if !at_registration {
                waiting.await;
            }
            assert!(!authority.authorized());
            assert!(!responder.is_current());
            assert!(matches!(
                responder.try_respond(Bytes::new()),
                Err(TransportError::Cancelled)
            ));
        }
    }

    #[tokio::test]
    async fn revoked_reply_effect_refuses_before_budget_and_queued_receive() {
        let effect = Gate::new(false);
        effect.revoke();
        let (responder, receiver) =
            Responder::channel_owned(Arc::new(()), Gate::new(false), Arc::new(UnusedBudget));
        assert!(matches!(
            responder.try_respond_with_authority(Bytes::new(), effect),
            Err(TransportError::Cancelled)
        ));
        assert!(receiver.recv_owned().await.is_none());

        let effect = Gate::new(false);
        let (responder, receiver) = Responder::channel();
        responder
            .try_respond_with_authority(Bytes::from_static(b"queued"), effect.clone())
            .unwrap();
        effect.revoke();
        assert!(receiver.recv_owned().await.is_none());
    }

    #[tokio::test]
    async fn reply_effect_outlives_wait_transfer_but_not_its_scope() {
        let effect = Gate::new(false);
        let (responder, receiver) = Responder::channel();
        let work = responder.cancellation_authority();
        responder
            .try_respond_with_authority(Bytes::from_static(b"valid"), effect.clone())
            .unwrap();
        let response = receiver.recv_owned().await.unwrap();
        assert!(!work.authorized());
        assert!(
            response.is_current(),
            "final scope excludes the retired reply wait"
        );
        effect.revoke();
        assert!(!response.is_current());
        assert_eq!(
            response.data().as_ref(),
            b"valid",
            "revocation cannot recall owned buffers"
        );
    }

    #[derive(Debug)]
    struct RetainedResponseOwner(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for RetainedResponseOwner {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    #[derive(Debug)]
    struct CountedResponseBudget(Arc<std::sync::atomic::AtomicUsize>);
    impl ResponseBudget for CountedResponseBudget {
        fn retain(self: Arc<Self>, _: usize) -> Result<SharedRequestKeepalive, TransportError> {
            Ok(Arc::new(RetainedResponseOwner(self.0.clone())))
        }
    }

    #[tokio::test]
    async fn explicit_service_custody_follows_byte_clones_and_actual_lower_independently() {
        use std::sync::atomic::AtomicUsize;
        for driver_budget in [false, true] {
            let lower_drops = Arc::new(AtomicUsize::new(0));
            let service_drops = Arc::new(AtomicUsize::new(0));
            let effect = Gate::new(false);
            let (responder, receiver) = if driver_budget {
                Responder::channel_owned(
                    Arc::new(()),
                    Gate::new(false),
                    Arc::new(CountedResponseBudget(lower_drops.clone())),
                )
            } else {
                Responder::channel()
            };
            responder
                .try_respond_with_custody(
                    Bytes::from_static(b"exact page"),
                    effect.clone(),
                    Arc::new(RetainedResponseOwner(service_drops.clone())),
                )
                .unwrap();
            let response = receiver.recv_owned().await.unwrap();
            let actual_lower = response
                .keepalive()
                .expect("explicit service custody transfers even without driver budget");
            let byte_clone = response.data().clone();
            drop(response);
            effect.revoke();
            assert_eq!(service_drops.load(Ordering::SeqCst), 0);
            drop(byte_clone);
            assert_eq!(
                service_drops.load(Ordering::SeqCst),
                0,
                "actual lower serialization still owns service capacity"
            );
            assert_eq!(lower_drops.load(Ordering::SeqCst), 0);
            drop(actual_lower);
            assert_eq!(service_drops.load(Ordering::SeqCst), 1);
            assert_eq!(
                lower_drops.load(Ordering::SeqCst),
                usize::from(driver_budget)
            );
        }
    }

    #[tokio::test]
    async fn dropped_owned_receiver_refuses_before_response_budget_admission() {
        let (responder, receiver) =
            Responder::channel_owned(Arc::new(()), Gate::new(false), Arc::new(UnusedBudget));
        drop(receiver);
        assert!(matches!(
            responder.try_respond(Bytes::from_static(b"late response")),
            Err(TransportError::Closed)
        ));
    }
}

#[cfg(test)]
mod response_tests {
    use super::*;
    use std::future::Future;

    #[tokio::test]
    async fn checked_response_accepts_an_unread_channel_but_refuses_a_dropped_receiver() {
        let bytes = Bytes::from_static(b"exact response");
        let (tx, rx) = Responder::channel();
        assert!(tx.try_respond(bytes.clone()).is_ok());
        assert_eq!(rx.recv().await, Some(bytes.clone()));
        let (tx, rx) = Responder::channel();
        drop(rx);
        assert!(matches!(tx.try_respond(bytes), Err(TransportError::Closed)));
        // The legacy fire-and-forget API keeps its existing dropped-receiver behavior.
        let (tx, rx) = Responder::channel();
        drop(rx);
        tx.respond(Bytes::new());
    }

    #[tokio::test]
    async fn receiver_drop_synchronously_retires_queued_authority_without_a_wait_task() {
        let (responder, receiver) = Responder::channel();
        let authority = responder.cancellation_authority();
        let (_cancel, signal) = watch::channel(false);
        let queued = RequestCancellation::new(signal, None).with_authority(authority.clone());
        assert!(!queued.is_cancelled());
        drop(receiver);
        assert!(
            queued.is_cancelled(),
            "driver checks require no propagation poll"
        );
        authority.revoked().await;
        let (_replacement, _replacement_receiver) = Responder::channel();
        assert!(
            !authority.authorized(),
            "another request cannot revive this owner"
        );
        assert!(!responder.is_current());
    }

    #[tokio::test]
    async fn abandoned_unpolled_or_pending_receive_retires_deferred_reply_work() {
        for poll_receive in [false, true] {
            let (responder, receiver) = Responder::channel();
            let authority = responder.cancellation_authority();
            let mut receiving = Box::pin(receiver.recv_owned());
            if poll_receive {
                std::future::poll_fn(|cx| {
                    assert!(receiving.as_mut().poll(cx).is_pending());
                    std::task::Poll::Ready(())
                })
                .await;
            }
            assert!(authority.authorized());
            drop(receiving);
            assert!(!authority.authorized());
            responder.cancelled().await;
        }
    }

    #[tokio::test]
    async fn pending_deferred_wait_wakes_and_reply_transfer_ends_only_reply_authority() {
        let (responder, receiver) = Responder::channel();
        let mut waiting = std::pin::pin!(responder.cancelled());
        std::future::poll_fn(|cx| {
            assert!(waiting.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(receiver);
        waiting.await;

        let (responder, receiver) = Responder::channel();
        let authority = responder.cancellation_authority();
        responder.try_respond(Bytes::from_static(b"reply")).unwrap();
        assert!(
            authority.authorized(),
            "unread reply remains owned by its receiver"
        );
        let reply = receiver.recv_owned().await.unwrap();
        assert!(!authority.authorized());
        assert_eq!(reply.data().as_ref(), b"reply");
    }
}

#[cfg(test)]
mod publication_tests {
    use super::*;

    /// An existing transport which knows only retrying publication. The additive API must not
    /// silently inherit weaker send semantics or require unrelated test transports to migrate.
    struct LegacyOnly;

    #[async_trait]
    impl MeshTransport for LegacyOnly {
        fn local_peer(&self) -> PeerId {
            unreachable!()
        }
        async fn subscribe(&self, _: Topic) -> Result<(), TransportError> {
            unreachable!()
        }
        async fn unsubscribe(&self, _: Topic) -> Result<(), TransportError> {
            unreachable!()
        }
        async fn publish(&self, _: Topic, _: Bytes) -> Result<(), TransportError> {
            panic!("one-shot must never fall back to legacy publish")
        }
        async fn request(
            &self,
            _: PeerId,
            _: ProtocolId,
            _: Bytes,
        ) -> Result<Bytes, TransportError> {
            unreachable!()
        }
        async fn request_cancellable(
            &self,
            _: PeerId,
            _: ProtocolId,
            _: Bytes,
            _: RequestCancellation,
        ) -> Result<Bytes, TransportError> {
            unreachable!()
        }
        async fn next_event(&self) -> Option<TransportEvent> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn connected_cancellable_unsupported_transport_fails_closed() {
        let transport: &dyn MeshTransport = &LegacyOnly;
        let (_sender, receiver) = watch::channel(false);
        let peer = PeerId::from_u64(1);
        assert!(!transport.supports_connection_leases());
        assert!(!transport.supports_connected_cancellable_requests());
        assert!(transport.connection_lease(peer).is_none());
        assert!(matches!(
            transport.request_connected_cancellable(peer, ProtocolId("test"), Bytes::new(),
                RequestCancellation::new(receiver, None)).await,
            Err(TransportError::Unreachable(p)) if p == peer
        ));
    }

    #[tokio::test]
    async fn publish_once_unsupported_transport_fails_closed_without_legacy_fallback() {
        let transport: &dyn MeshTransport = &LegacyOnly;
        assert_eq!(
            transport
                .publish_once(Topic::new("no-fallback"), Bytes::new())
                .await,
            Err(PublishOnceError::Unsupported)
        );
    }
}
