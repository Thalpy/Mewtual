//! Matching a call participant to the selected Chat V2 membership.
//! A pair is comparison data only. The installed native row owns the room,
//! cancellation and policy checks. This snapshot cannot grant any RTC work.
mod attempt;
use super::{NativeTextRoster, NativeTextRosterMember};
pub use attempt::NativeVoiceAttempt;
use catcoms_crypto::DeviceId;
use catcoms_replication::chat::{
    owner_facts::OwnerFactId,
    owner_header::{OwnerBodyId, OwnerHeaderId},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection {
    pub profile: OwnerFactId,
    pub header: OwnerHeaderId,
    pub epoch: u64,
}

/// The exact endpoints at one selected head, in increasing DeviceId order.
/// An ordinary append can change the head without changing the epoch, and a
/// founder that begins a Remove changes neither until it finishes. Comparing
/// `selection` values therefore cannot show that a kept pair is still good.
/// Before every effect, read a new roster and call
/// [`NativeTextRoster::voice_pair`] again. Stop if it returns nothing or a
/// different pair.
///
/// Equal pairs on two devices show agreement, not current membership. Only the
/// founder withholds during a Remove. A member that has not applied it yet can
/// still agree with the removed device.
///
/// The pair does not name a room: two channels of one group give equal pairs.
/// A caller must bind the channel itself before using a pair for a call.
#[derive(PartialEq, Eq)]
pub struct NativeVoicePair {
    selection: Selection,
    endpoints: [(DeviceId, OwnerBodyId); 2],
}
catcoms_rt::redacted_debug! { NativeVoicePair; }

impl NativeVoicePair {
    /// Selected signed profile, prefix tip and membership epoch.
    pub fn selection(&self) -> (OwnerFactId, OwnerHeaderId, u64) {
        let s = self.selection;
        (s.profile, s.header, s.epoch)
    }

    /// Endpoint zero is the sole offer initiator, matching the lower-device
    /// rule the existing voice confirmation and `call-identity.ts` use. The
    /// order is the same on both sides, so it does not say which endpoint is
    /// local. Admissions distinguish separate tenures of a returning signer.
    pub fn endpoints(&self) -> &[(DeviceId, OwnerBodyId); 2] {
        &self.endpoints
    }
}

impl NativeTextRoster {
    /// Resolve the original peer admission and full device together. Never
    /// retarget a stale request to the current admission of the same key.
    /// The caller must still authenticate the peer. At every effect after a
    /// suspension it must recheck the installed row and channel, and call this
    /// again on a new roster. An unchanged tip and epoch are not enough.
    pub fn voice_pair(&self, peer: DeviceId, admission: OwnerBodyId) -> Option<NativeVoicePair> {
        resolve(self.selection?, &self.members, peer, admission)
    }
}

fn resolve(
    selection: Selection,
    members: &[NativeTextRosterMember],
    peer: DeviceId,
    admission: OwnerBodyId,
) -> Option<NativeVoicePair> {
    let mut own = members.iter().filter(|m| m.you);
    let local = own.next()?;
    let device = local.device_id();
    if own.next().is_some() || device == peer || local.admission == admission {
        return None;
    }
    let mut found = false;
    for member in members.iter().filter(|m| !m.you) {
        let id = member.device_id();
        if id == device || member.admission == local.admission {
            return None;
        }
        if id == peer || member.admission == admission {
            if found || id != peer || member.admission != admission {
                return None;
            }
            found = true;
        }
    }
    let mut endpoints = [(device, local.admission), (peer, admission)];
    endpoints.sort_unstable_by_key(|entry| entry.0);
    found.then_some(NativeVoicePair {
        selection,
        endpoints,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: Selection = Selection {
        profile: OwnerFactId::from_bytes([3; 32]),
        header: OwnerHeaderId::from_bytes([4; 32]),
        epoch: 1,
    };

    fn member(id: u8, you: bool) -> NativeTextRosterMember {
        NativeTextRosterMember {
            signer: [id; 32],
            admission: OwnerBodyId::from_bytes([id; 32]),
            founder: id == 1,
            you,
        }
    }

    #[test]
    fn both_sides_observe_the_same_order_even_without_the_founder() {
        for first in [1, 2] {
            let a = member(first, true);
            let b = member(3, false);
            let left = resolve(HEAD, &[a, b], b.device_id(), b.admission).unwrap();
            let right = resolve(
                HEAD,
                &[member(3, true), member(first, false)],
                a.device_id(),
                a.admission,
            )
            .unwrap();
            assert_eq!(left, right);
            for member in [a, b] {
                assert!(left
                    .endpoints()
                    .contains(&(member.device_id(), member.admission)));
            }
            assert!(left.endpoints()[0].0 < left.endpoints()[1].0);
            assert_eq!(left.selection(), (HEAD.profile, HEAD.header, HEAD.epoch));
            for changed in [
                Selection { epoch: 2, ..HEAD },
                Selection {
                    header: OwnerHeaderId::from_bytes([9; 32]),
                    ..HEAD
                },
                Selection {
                    profile: OwnerFactId::from_bytes([8; 32]),
                    ..HEAD
                },
            ] {
                assert_ne!(
                    left,
                    resolve(changed, &[a, b], b.device_id(), b.admission).unwrap()
                );
            }
        }
    }

    #[test]
    fn rejects_self_absence_mismatched_and_ambiguous_tenures() {
        let a = member(1, true);
        let b = member(2, false);
        let other = member(3, false);
        let rejoined = NativeTextRosterMember {
            signer: b.signer,
            ..other
        };
        let substituted = NativeTextRosterMember {
            admission: b.admission,
            ..other
        };
        for roster in [
            &[][..],
            &[a],
            &[b],
            &[a, other],
            &[a, rejoined],
            &[a, substituted],
            &[a, b, rejoined],
            &[a, b, substituted],
            &[a, b, member(3, true)],
            &[a, b, member(1, false)],
            &[a, b, b],
        ] {
            assert!(resolve(HEAD, roster, b.device_id(), b.admission).is_none());
        }
        assert!(resolve(HEAD, &[a, b], a.device_id(), a.admission).is_none());
        let original = resolve(HEAD, &[a, b], b.device_id(), b.admission).unwrap();
        let replacement = resolve(HEAD, &[a, rejoined], b.device_id(), rejoined.admission).unwrap();
        assert_ne!(original, replacement);
        assert!(replacement
            .endpoints()
            .contains(&(b.device_id(), rejoined.admission)));
    }
}
