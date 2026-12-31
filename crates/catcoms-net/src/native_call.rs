//! Call signalling admission by authenticated transport peer. These limits
//! bound simultaneous work, not membership or the number of Sybil identities.
use catcoms_rt::{PeerId, TransportError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::Semaphore;

pub(super) const PEERS: usize = 4;

#[derive(Default)]
pub(super) struct Outbound(Mutex<HashMap<PeerId, Weak<Semaphore>>>);

catcoms_rt::redacted_debug! { Outbound; }

impl Outbound {
    /// Look up at send time, never at route capture. A cloned route must
    /// neither occupy a slot nor evade one. The standard connected request
    /// retains the owned permit (and hence this semaphore) until retirement.
    pub(super) fn for_peer(&self, peer: PeerId) -> Result<Arc<Semaphore>, TransportError> {
        let mut slots = self.0.lock().map_err(|_| TransportError::Closed)?;
        if let Some(slot) = slots.get(&peer).and_then(Weak::upgrade) {
            return Ok(slot);
        }
        slots.retain(|_, slot| slot.strong_count() != 0);
        if slots.len() >= PEERS {
            return Err(TransportError::Busy);
        }
        let slot = Arc::new(Semaphore::new(1));
        slots.insert(peer, Arc::downgrade(&slot));
        Ok(slot)
    }
}

// Keep history across connection churn. Refuse unseen senders when all
// windows are occupied rather than evicting a peer's live rate limit.
const WINDOWS: usize = 64;
const BURST: u8 = 8;
#[derive(Default)]
pub(super) struct Rates(HashMap<PeerId, (u64, u8)>);

impl Rates {
    pub(super) fn admit(&mut self, peer: PeerId, now: u64) -> bool {
        if self.0.len() == WINDOWS && !self.0.contains_key(&peer) {
            self.0
                .retain(|_, (start, _)| now.saturating_sub(*start) < 1000);
            if self.0.len() == WINDOWS {
                return false;
            }
        }
        let window = self.0.entry(peer).or_insert((now, 0));
        if now.saturating_sub(window.0) >= 1000 {
            *window = (now, 0);
        }
        if window.1 == BURST {
            return false;
        }
        window.1 += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_caller_does_not_recycle_a_lower_owned_peer_slot() {
        let pool = Outbound::default();
        let peer = PeerId::from_u64;
        let held: Vec<_> = (0..PEERS)
            .map(|i| {
                pool.for_peer(peer(i as u64))
                    .unwrap()
                    .try_acquire_owned()
                    .unwrap()
            })
            .collect();
        assert!(pool.for_peer(peer(0)).unwrap().try_acquire_owned().is_err());
        assert!(matches!(pool.for_peer(peer(99)), Err(TransportError::Busy)));
        drop(held);
        assert!(pool.for_peer(peer(99)).unwrap().try_acquire_owned().is_ok());
    }

    #[test]
    fn saturated_call_windows_do_not_evict_a_limited_peer() {
        let mut rates = Rates::default();
        let peer = PeerId::from_u64;
        for _ in 0..BURST {
            assert!(rates.admit(peer(0), 100));
        }
        for i in 1..WINDOWS {
            assert!(rates.admit(peer(i as u64), 101));
        }
        assert!(!rates.admit(peer(99), 1099));
        assert!(!rates.admit(peer(0), 1099));
        assert!(rates.admit(peer(1), 1099));
        assert!(rates.admit(peer(99), 1100));
        assert!(!rates.admit(peer(0), 1100));
        assert!(rates.admit(peer(0), 1101));
    }
}
