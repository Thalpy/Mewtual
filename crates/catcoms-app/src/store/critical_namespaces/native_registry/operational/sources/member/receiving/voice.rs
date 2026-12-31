//! Connected-only call control for an original founder row.
use super::*;
use crate::store::{
    NativeTextFounderArchivePeer, NativeVoiceExchange, NativeVoiceIncoming,
    V2MemberSaveRefusal as Refusal,
};
use catcoms_crypto::DeviceId;
use catcoms_replication::chat::owner_header::OwnerBodyId;

impl<R: CryptoRngCore> NativeTextMemberPreparation<catcoms_net::MeshService, R> {
    /// Resolve the selected endpoint on the holder's original live connection.
    pub fn prepare_founder_voice(
        self,
        holder: &NativeTextFounderArchivePeer,
        peer: DeviceId,
        admission: OwnerBodyId,
        caller: RequestCancellation,
    ) -> Result<NativeVoiceExchange, Refusal> {
        if holder.admission() != *admission.as_bytes() {
            return Err(Refusal::Stale);
        }
        let lane = self
            .row
            .original
            .dependency_lane
            .as_ref()
            .ok_or(Refusal::Unavailable)?;
        let route = lane
            .capture_call_signal(holder.peer())
            .ok_or(Refusal::Unavailable)?;
        holder.require_connection(&route.observe_connection())?;
        let scope = holder.constrain(caller);
        let roster = self.governed_roster(&scope)?;
        NativeVoiceExchange::prepare(route, scope, roster, peer, admission)
    }

    /// Accept only a request bound to this lane and the authenticated lease
    /// on which the remote signed its Discovery contact.
    pub fn open_founder_voice(
        self,
        provider: &NativeWorkspaceFileProvider<R>,
        incoming: NativeChatMemberDependencyIncoming,
        caller: RequestCancellation,
    ) -> Result<NativeVoiceIncoming, Refusal> {
        let lane = self
            .row
            .original
            .dependency_lane
            .as_ref()
            .ok_or(Refusal::Unavailable)?;
        if !self.row.same_original(&provider.row)
            || provider.signal.is_cancelled()
            || !lane.owns_call_signal(&incoming)
        {
            return Err(Refusal::Stale);
        }
        let (peer, _) = incoming.current_data().ok_or(Refusal::Cancelled)?;
        let connection = incoming.observe_connection().ok_or(Refusal::Cancelled)?;
        let holder = provider.state.voice_holder(peer, &connection)?;
        let admission = OwnerBodyId::from_bytes(holder.admission());
        let scope = holder.constrain(caller);
        let roster = self.governed_roster(&scope)?;
        NativeVoiceIncoming::open(incoming, scope, roster, admission)
    }
}
