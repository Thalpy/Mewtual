//! Short-lived call control on the original authenticated member connection.
//! Discovery binds its signed Admission to that lease. The application still
//! owns room binding, consent, replay checks and a fresh check at each effect.
use super::{NativeTextRoster, NativeVoicePair, V2MemberSaveRefusal as Refusal};
use catcoms_crypto::DeviceId;
use catcoms_net::{NativeCallExchange, NativeChatMemberDependencyIncoming};
use catcoms_replication::chat::owner_header::OwnerBodyId;
use catcoms_rt::{RequestCancellation, TransportError};
use std::sync::Arc;

catcoms_rt::redacted_debug! { NativeVoiceExchange; NativeVoiceIncoming; }

/// One outgoing exchange. No address, dial capability or history publication.
pub struct NativeVoiceExchange {
    route: NativeCallExchange,
    scope: RequestCancellation,
    pair: NativeVoicePair,
}

impl NativeVoiceExchange {
    pub(super) fn prepare(
        route: NativeCallExchange,
        scope: RequestCancellation,
        roster: NativeTextRoster,
        device: DeviceId,
        admission: OwnerBodyId,
    ) -> Result<Self, Refusal> {
        let pair = roster.voice_pair(device, admission).ok_or(Refusal::Stale)?;
        if scope.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(Self { route, scope, pair })
    }

    /// Compare this selection against the locally approved attempt before use.
    pub fn pair(&self) -> &NativeVoicePair {
        &self.pair
    }

    /// Hold the original grant and the latest application cancellation together
    /// through transport delivery. Recheck the attempt before applying the reply.
    pub async fn request(
        self,
        wire: &[u8],
        caller: RequestCancellation,
    ) -> Result<Vec<u8>, Refusal> {
        let scope = self.scope.require_also(Arc::new(caller));
        let reply = self
            .route
            .request(wire, scope.clone())
            .await
            .map_err(transport_refusal)?;
        if scope.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(reply.to_vec())
    }
}

/// A single peer-authenticated control request, never an invitation by itself.
pub struct NativeVoiceIncoming {
    incoming: NativeChatMemberDependencyIncoming,
    pair: NativeVoicePair,
    scope: RequestCancellation,
    device: DeviceId,
    admission: OwnerBodyId,
}

impl NativeVoiceIncoming {
    pub(super) fn open(
        incoming: NativeChatMemberDependencyIncoming,
        scope: RequestCancellation,
        roster: NativeTextRoster,
        admission: OwnerBodyId,
    ) -> Result<Self, Refusal> {
        // Derive the full device from the selected signed Admission, never
        // from a sender field or a truncated identifier supplied on the wire.
        let member = roster
            .members()
            .iter()
            .find(|m| m.admission == admission)
            .ok_or(Refusal::Stale)?;
        let device = member.device_id();
        let pair = roster.voice_pair(device, admission).ok_or(Refusal::Stale)?;
        Ok(Self {
            incoming,
            pair,
            scope,
            device,
            admission,
        })
    }

    /// The exact selection read while opening this request. Consume only
    /// synchronously after checking the original installation and grant.
    /// Re-read membership after any intervening asynchronous work.
    pub fn pair(&self) -> &NativeVoicePair {
        &self.pair
    }

    /// Combine with the request waiter to stop work while the application
    /// checks its own consent and session. This token cannot authorize media.
    pub fn grant(&self) -> RequestCancellation {
        self.scope.clone()
    }

    /// Expose bytes only while both the authenticated request and grant live.
    pub fn data(&self) -> Option<(DeviceId, OwnerBodyId, &[u8])> {
        if self.scope.is_cancelled() {
            return None;
        }
        Some((self.device, self.admission, self.incoming.current_data()?.1))
    }

    /// Respond once, retaining the application attempt authority until delivery.
    pub fn respond(self, wire: Vec<u8>, caller: RequestCancellation) -> Result<(), Refusal> {
        let scope = self.scope.require_also(Arc::new(caller));
        if scope.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        // Retain grant custody through the bounded call lane's actual write.
        let owner = Arc::new(scope);
        self.incoming
            .respond(wire.into(), owner.clone(), owner)
            .map_err(transport_refusal)
    }
}

fn transport_refusal(error: TransportError) -> Refusal {
    match error {
        TransportError::Busy => Refusal::Busy,
        TransportError::Cancelled => Refusal::Cancelled,
        _ => Refusal::Unavailable,
    }
}
