//! Core runtime **seams** that every Mewtual layer is written against.
//!
//! Two dependency-injection points are mandatory so the whole stack is
//! deterministically testable on one machine:
//!
//! - [`Clock`]; all time flows through this. No layer may read the OS clock
//!   directly; only [`SystemClock`] does, and CI enforces it
//!   (`scripts/check-no-ambient.sh`). Tests use [`ManualClock`].
//! - [`MeshTransport`]; pub/sub fan-out plus addressed request/response. The
//!   same node logic runs over the in-memory [`MemNetwork`] in tests and over
//!   rust-libp2p in production, unchanged.
//!
//! Keeping these abstractions small and correct now avoids a costly refactor of
//! every consumer later.

pub mod clock;
pub mod mem;
mod native_chat_key;
pub mod protocol_rng;
pub mod rng;
pub mod transport;

/// Implements Debug for opaque values without formatting any of their fields.
#[macro_export]
macro_rules! redacted_debug {
    ($($( [$($generics:tt)+] )? $name:ident $(< $($arguments:tt),+ >)?;)+) => {
        $(
            impl $(<$($generics)+>)? ::core::fmt::Debug for $name $(<$($arguments),+>)? {
                fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                    f.debug_struct(stringify!($name)).finish_non_exhaustive()
                }
            }
        )+
    };
}

pub use clock::{Clock, ManualClock, SystemClock};
pub use mem::{Hub, MemNetwork};
pub use native_chat_key::{
    NativeChatKeyCurrentCheck, NativeChatKeyDrain, NativeChatKeyEnds, NativeChatKeyPurpose,
    NativeChatKeyRefusal, NativeChatPreparedKeyCut, NativeChatSdkRestoreEnds,
    NativeChatSourceClose, NativeChatSourceObservation, NativeChatSourceOwner, NativeChatUiBinding,
    NativeChatUiCommand, NativeChatUiCurrentCheck, NativeChatUiMountObservation,
    NativeChatUiSessionOwner, NativeChatUiSessionPreparation, NativeChatWarmSdkReopenCut,
    NATIVE_CHAT_UI_FIXED_METADATA_BYTES,
};
pub use protocol_rng::SeededProtocolRng;
pub use rng::{CryptoRng, CryptoRngCore, OsCryptoRng, RngCore};
pub use transport::{
    AuthorizedMeshPublication, BoxedDialPermit, ConnectionDirection, ConnectionFamily,
    ConnectionLease, ConnectionPath, ConnectionTransport, DialPermit, DialSubmission,
    DiscoveredPeer, MeshTransport, PeerConnectionSnapshot, PeerId, ProtocolId, PublishOnceError,
    PublishSubmission, RendezvousRegistration, RequestAuthority, RequestCancellation,
    RequestKeepalive, Responder, ResponderReply, ResponderRx, ResponseBudget,
    SharedRequestKeepalive, Topic, TransportError, TransportEvent, CHAT_V2_CALL_KIND,
    CHAT_V2_CALL_REQUEST_MAX_BYTES, CHAT_V2_CALL_RESPONSE_MAX_BYTES, CHAT_V2_DEPENDENCY_KIND,
    CHAT_V2_DEPENDENCY_REQUEST_MAX_BYTES, CHAT_V2_DEPENDENCY_RESPONSE_MAX_BYTES,
    CHAT_V2_DISCOVERY_KIND, CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES,
    CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES, CHAT_V2_GOVERNING_KIND,
    CHAT_V2_GOVERNING_REQUEST_MAX_BYTES, CHAT_V2_GOVERNING_RESPONSE_MAX_BYTES, CHAT_V2_JOIN_KIND,
    CHAT_V2_JOIN_REQUEST_MAX_BYTES, CHAT_V2_JOIN_RESPONSE_MAX_BYTES, FILE_BRIDGE_KIND,
    FILE_SERVICE_REQUEST_MAX_BYTES, FILE_SERVICE_RESPONSE_MAX_BYTES, FILE_SOURCE_KIND,
    MAX_CONNECTED_PEER_SNAPSHOT, MAX_CONNECTION_PATH_SNAPSHOT, MAX_PEER_DIAL_BATCH,
    MAX_PUBLISH_ONCE_BYTES, MAX_PUBLISH_ONCE_TOPIC_BYTES, MAX_REQUEST_RESPONSE_FRAME_BYTES,
    REQUEST_TIMEOUT, REQUEST_TIMEOUT_MS, WORKSPACE_FILE_PAGE_KIND,
    WORKSPACE_FILE_REQUEST_MAX_BYTES, WORKSPACE_FILE_RESPONSE_MAX_BYTES,
    WORKSPACE_STUDIO_PAGE_KIND, WORKSPACE_STUDIO_REQUEST_MAX_BYTES,
    WORKSPACE_STUDIO_RESPONSE_MAX_BYTES,
};
