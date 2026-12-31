//! A joined row accepts only original signed Discovery holders on their
//! authenticated connection. No contact card or dial hint is created here.
use super::*;
use crate::store::{NativeVoiceExchange, NativeVoiceIncoming, V2MemberSaveRefusal as Refusal};
use catcoms_crypto::DeviceId;
use catcoms_net::{NativeChatMemberDependencyIncoming, NativeChatMemberDependencyRequests};
/// Captured under the grant lock. The original passive grant keeps checking
/// its lease, row, authenticated session and selected membership after capture.
pub(super) struct VoiceContact {
    pub(super) peer: PeerId,
    pub(super) admission: OwnerBodyId,
    pub(super) connection: ConnectionLease,
    pub(super) signal: RequestCancellation,
}

impl VoiceContact {
    fn bind(
        self,
        peer: PeerId,
        connection: &ConnectionLease,
        caller: RequestCancellation,
    ) -> Result<(OwnerBodyId, RequestCancellation), Refusal> {
        if self.peer != peer || !self.connection.is_same(connection) || !connection.is_live() {
            return Err(Refusal::Stale);
        }
        let scope = caller.require_also(Arc::new(self.signal));
        if scope.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok((self.admission, scope))
    }
}

impl NativeTextJoinedRowSelection {
    /// Negative preflight only. Refuse an unrelated holder or a replacement
    /// connection before queueing foreground work. The selected preparation
    /// must still authenticate this lane, lease and roster in open_joined_voice.
    pub fn matches_voice_holder(
        &self,
        incoming: &NativeChatMemberDependencyIncoming,
        expected: OwnerBodyId,
    ) -> bool {
        let Some((sender, _)) = incoming.current_data() else {
            return false;
        };
        let Some(connection) = incoming.observe_connection() else {
            return false;
        };
        self.original
            .passive_history_peers
            .try_lock()
            .is_ok_and(|peers| {
                peers
                    .voice_contact(|peer, id| sender == peer && id == expected)
                    .is_some_and(|holder| {
                        holder.connection.is_same(&connection) && connection.is_live()
                    })
            })
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// Install one call inbox alongside the original Discovery worker.
    pub fn open_voice_requests(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        discovery: &NativeTextJoinedDiscovery,
    ) -> Result<NativeChatMemberDependencyRequests, Refusal> {
        if !discovery.for_file_row(selection) || caller.is_cancelled() {
            return Err(Refusal::Stale);
        }
        self.with_member_receiver(selection, caller, |_| Ok(()))?;
        self.dependency_lane()
            .map_err(|_| Refusal::Unavailable)?
            .attach_call_signals(discovery.file_authority())
            .map_err(|_| Refusal::Busy)
    }

    /// Resolve the exact admission to a connected holder. Release the grant
    /// lock before entering the selected roster read or touching the mesh.
    pub fn prepare_joined_voice(
        self,
        selection: &NativeTextJoinedRowSelection,
        peer: DeviceId,
        admission: OwnerBodyId,
        caller: RequestCancellation,
    ) -> Result<NativeVoiceExchange, Refusal> {
        let holder = selection
            .original
            .passive_history_peers
            .try_lock()
            .map_err(|_| Refusal::Busy)?
            .voice_contact(|_, id| id == admission)
            .ok_or(Refusal::Unavailable)?;
        let route = self
            .dependency_lane()
            .map_err(|_| Refusal::Unavailable)?
            .capture_call_signal(holder.peer)
            .ok_or(Refusal::Unavailable)?;
        let (admission, scope) =
            holder.bind(route.route_data().1, &route.observe_connection(), caller)?;
        let roster = self.governed_roster(selection, &scope)?;
        NativeVoiceExchange::prepare(route, scope, roster, peer, admission)
    }

    /// Derive the remote admission from the live signed holder on this lease.
    pub fn open_joined_voice(
        self,
        selection: &NativeTextJoinedRowSelection,
        incoming: NativeChatMemberDependencyIncoming,
        caller: RequestCancellation,
    ) -> Result<NativeVoiceIncoming, Refusal> {
        if !self
            .dependency_lane()
            .map_err(|_| Refusal::Unavailable)?
            .owns_call_signal(&incoming)
        {
            return Err(Refusal::Stale);
        }
        let (sender, _) = incoming.current_data().ok_or(Refusal::Cancelled)?;
        let connection = incoming.observe_connection().ok_or(Refusal::Cancelled)?;
        let holder = selection
            .original
            .passive_history_peers
            .try_lock()
            .map_err(|_| Refusal::Busy)?
            .voice_contact(|peer, _| sender == peer)
            .ok_or(Refusal::Stale)?;
        let (admission, scope) = holder.bind(sender, &connection, caller)?;
        let roster = self.governed_roster(selection, &scope)?;
        NativeVoiceIncoming::open(incoming, scope, roster, admission)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_rejects_forwarders_and_same_key_reconnections() {
        let peer = PeerId::from_u64(1);
        let admission = OwnerBodyId::from_bytes([7; 32]);
        let original = ConnectionLease::default();
        let (_live, rx) = watch::channel(false);
        let scope = RequestCancellation::new(rx, None);
        let contact = || VoiceContact {
            peer,
            admission,
            connection: original.clone(),
            signal: scope.clone(),
        };
        assert_eq!(
            contact().bind(peer, &original, scope.clone()).unwrap().0,
            admission
        );
        assert!(matches!(
            contact().bind(PeerId::from_u64(2), &original, scope.clone()),
            Err(Refusal::Stale)
        ));
        assert!(matches!(
            contact().bind(peer, &ConnectionLease::default(), scope.clone()),
            Err(Refusal::Stale)
        ));
        original.revoke();
        assert!(matches!(
            contact().bind(peer, &original, scope.clone()),
            Err(Refusal::Stale)
        ));
    }

    #[test]
    fn voice_retains_both_contact_and_caller_until_delivery() {
        for retire_caller in [false, true] {
            let peer = PeerId::from_u64(1);
            let connection = ConnectionLease::default();
            let (holder, rx) = watch::channel(false);
            let (caller, request) = watch::channel(false);
            let contact = || VoiceContact {
                peer,
                admission: OwnerBodyId::from_bytes([8; 32]),
                connection: connection.clone(),
                signal: RequestCancellation::new(rx.clone(), None),
            };
            let scope = RequestCancellation::new(request, None);
            let (_, delivery) = contact().bind(peer, &connection, scope.clone()).unwrap();
            assert!(!delivery.is_cancelled());
            if retire_caller {
                caller.send_replace(true);
            } else {
                holder.send_replace(true);
            }
            assert!(delivery.is_cancelled());
            assert!(matches!(
                contact().bind(peer, &connection, scope),
                Err(Refusal::Cancelled)
            ));
        }
    }
}
