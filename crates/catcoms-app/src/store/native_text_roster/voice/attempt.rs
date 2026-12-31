//! One local two-person call attempt. The owner stays with the installed
//! conversation. Lower requests receive only cancellation, never the owner.
use super::{NativeTextRoster, NativeVoicePair};
use catcoms_crypto::DeviceId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use catcoms_rt::RequestCancellation;
use std::sync::Arc;
use tokio::sync::watch;

/// A negative gate for one original row, channel and remote admission.
/// This is neither a membership grant nor evidence of remote participation.
/// Drop on End, lock or failed revalidation. A new attempt never revives
/// observers of an earlier one, even with identical devices and selection.
pub struct NativeVoiceAttempt {
    channel: u128,
    peer: DeviceId,
    admission: OwnerBodyId,
    pair: NativeVoicePair,
    scope: RequestCancellation,
    end: watch::Sender<bool>,
}
catcoms_rt::redacted_debug! { NativeVoiceAttempt; }

impl NativeVoiceAttempt {
    /// Trusted native callers supply the original installed row's cancellation
    /// and canonical channel after checking local context and explicit consent.
    /// The selected pair alone must never cause a call to start.
    pub fn begin(
        row: RequestCancellation,
        channel: u128,
        roster: &NativeTextRoster,
        peer: DeviceId,
        admission: OwnerBodyId,
    ) -> Option<Self> {
        let pair = roster.voice_pair(peer, admission)?;
        Self::new(row, channel, peer, admission, pair)
    }

    fn new(
        row: RequestCancellation,
        channel: u128,
        peer: DeviceId,
        admission: OwnerBodyId,
        pair: NativeVoicePair,
    ) -> Option<Self> {
        if row.is_cancelled() {
            return None;
        }
        let (end, stopped) = watch::channel(false);
        let scope = row.require_also(Arc::new(RequestCancellation::new(stopped, None)));
        Some(Self {
            channel,
            peer,
            admission,
            pair,
            scope,
            end,
        })
    }

    /// Synchronously retire every observer, even if a pending task still
    /// borrows this attempt. Dropping the sole owner also closes the signal.
    pub fn end(&self) {
        self.end.send_replace(true);
    }

    /// Re-read the roster under the original installed row after every await
    /// and immediately before an effect. Pass None on failed capture. A
    /// pending Remove can leave the old tip unchanged, so always resolve the
    /// peer again. Failure irreversibly retires already queued work too.
    ///
    /// The returned token only vetoes work. It cannot detect a later roster
    /// change on its own or replace peer authentication or media consent.
    pub fn recheck(
        &self,
        channel: u128,
        current: Option<&NativeTextRoster>,
    ) -> Option<RequestCancellation> {
        let pair = current.and_then(|r| r.voice_pair(self.peer, self.admission));
        self.checked_scope(channel, pair.as_ref())
    }

    /// Compare the exact requested remote endpoint before using a route.
    pub fn matches_peer(&self, peer: DeviceId, admission: OwnerBodyId) -> bool {
        self.peer == peer && self.admission == admission
    }

    /// A transport preparation can re-resolve the pair under its own store
    /// fence. The route must separately match the original remote endpoint.
    pub fn recheck_pair(
        &self,
        channel: u128,
        pair: &NativeVoicePair,
    ) -> Option<RequestCancellation> {
        self.checked_scope(channel, Some(pair))
    }

    fn checked_scope(
        &self,
        channel: u128,
        pair: Option<&NativeVoicePair>,
    ) -> Option<RequestCancellation> {
        if channel != self.channel || pair != Some(&self.pair) || self.scope.is_cancelled() {
            self.end();
            return None;
        }
        Some(self.scope.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::native_text_roster::voice::{resolve, Selection};
    use crate::store::NativeTextRosterMember;
    use catcoms_replication::chat::{owner_facts::OwnerFactId, owner_header::OwnerHeaderId};

    fn attempt(row: RequestCancellation, epoch: u64) -> Option<NativeVoiceAttempt> {
        let member = |id, you| NativeTextRosterMember {
            admission: OwnerBodyId::from_bytes([id; 32]),
            signer: [id; 32],
            founder: you,
            you,
        };
        let remote = member(2, false);
        let peer = remote.device_id();
        let selected = Selection {
            profile: OwnerFactId::from_bytes([3; 32]),
            header: OwnerHeaderId::from_bytes([4; 32]),
            epoch,
        };
        let pair = resolve(selected, &[member(1, true), remote], peer, remote.admission)?;
        NativeVoiceAttempt::new(row, 7, peer, remote.admission, pair)
    }

    #[tokio::test]
    async fn hangup_and_row_retirement_wake_pending_requests_without_reviving_them() {
        let (owner, signal) = watch::channel(false);
        let row = RequestCancellation::new(signal, None);
        let first = attempt(row.clone(), 1).unwrap();
        let mut queued = first.checked_scope(7, Some(&first.pair)).unwrap();
        let mut waiting = Box::pin(queued.cancelled());
        assert!(futures::poll!(&mut waiting).is_pending());
        drop(first);
        assert!(futures::poll!(&mut waiting).is_ready());
        drop(waiting);
        let second = attempt(row.clone(), 1).unwrap();
        assert!(queued.is_cancelled());
        let third = attempt(row.clone(), 1).unwrap();
        let ended = third.checked_scope(7, Some(&third.pair)).unwrap();
        third.end();
        assert!(ended.is_cancelled());
        assert!(third.checked_scope(7, Some(&third.pair)).is_none());

        // A still-open entry signal must not mask independent account
        // revocation. Replacing the previous authority would lose this.
        let (account, unlocked) = watch::channel(false);
        let composed = row
            .clone()
            .require_also(Arc::new(RequestCancellation::new(unlocked, None)));
        let scoped = attempt(composed, 1).unwrap();
        let observer = scoped.checked_scope(7, Some(&scoped.pair)).unwrap();
        account.send_replace(true);
        assert!(observer.is_cancelled());
        assert!(!row.is_cancelled());

        let mut active = second.checked_scope(7, Some(&second.pair)).unwrap();
        assert!(!active.is_cancelled());
        let mut waiting = Box::pin(active.cancelled());
        assert!(futures::poll!(&mut waiting).is_pending());
        drop(owner);
        assert!(futures::poll!(&mut waiting).is_ready());
        drop(waiting);
        assert!(active.is_cancelled());

        assert!(attempt(row, 1).is_none());
    }

    #[test]
    fn wrong_room_lost_roster_or_new_selection_permanently_closes_the_attempt() {
        let (_owner, signal) = watch::channel(false);
        let row = RequestCancellation::new(signal, None);
        let changed = attempt(row.clone(), 2).unwrap();
        for case in 0..3 {
            let call = attempt(row.clone(), 1).unwrap();
            let held = call.checked_scope(7, Some(&call.pair)).unwrap();
            let refused = match case {
                0 => call.checked_scope(8, Some(&call.pair)),
                1 => call.recheck(7, None),
                _ => call.checked_scope(7, Some(&changed.pair)),
            };
            assert!(refused.is_none());
            assert!(held.is_cancelled());
            assert!(call.checked_scope(7, Some(&call.pair)).is_none());
        }
    }
}
