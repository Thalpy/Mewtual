//! Native-vault persistence is asynchronous. The swarm holds only this small
//! in-memory set, containing subjects previously authenticated on the exact
//! outbound socket. New route proposals never enter a restart snapshot.
use super::*;

const COUNT: usize = 32;
struct Entry {
    offer: Offer,
    next: u64,
    delay: u64,
}
#[derive(Default)]
pub(super) struct Cache {
    routes: BTreeMap<Id, Entry>,
    loaded: bool,
    revision: u64,
    saved: u64,
}
impl MemberDiscovery {
    pub const MAX_CACHE_BYTES: usize = COUNT * OFFER;

    pub fn needs_cache_io(&self) -> bool {
        self.recovery
            .try_lock()
            .is_ok_and(|s| !s.loaded || s.revision != s.saved)
    }
    pub fn needs_restore(&self) -> bool {
        self.recovery.try_lock().is_ok_and(|s| !s.loaded)
    }
    /// Accept only current, valid member offers recovered by the selected
    /// vault's authenticated local cache reader. Recheck again at dial time.
    pub fn restore_cache(&self, raw: &[u8], wall: u64) {
        let valid = if raw.len() <= Self::MAX_CACHE_BYTES && raw.len().is_multiple_of(OFFER) {
            raw.chunks_exact(OFFER)
                .filter_map(|w| Offer::verify_saved(self, w, wall))
                .filter(|o| public(o.socket.ip()))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let Ok(mut state) = self.recovery.lock() else {
            return;
        };
        if state.loaded {
            return;
        }
        if valid.len() * OFFER != raw.len() {
            state.revision = state.revision.saturating_add(1)
        }
        for offer in valid {
            if state.routes.len() >= COUNT {
                break;
            }
            state.routes.entry(offer.owner).or_insert(Entry {
                offer,
                next: 0,
                delay: 4000,
            });
        }
        state.loaded = true;
    }
    pub fn cache_snapshot(&self) -> Option<(u64, Vec<u8>)> {
        let state = self.recovery.lock().ok()?;
        if !state.loaded || state.saved == state.revision {
            return None;
        }
        Some((
            state.revision,
            state.routes.values().flat_map(|v| v.offer.wire).collect(),
        ))
    }
    pub fn saved_cache(&self, revision: u64) {
        if let Ok(mut state) = self.recovery.lock() {
            state.saved = state.saved.max(revision)
        }
    }
    pub(super) fn remember(&self, offer: &Offer, wall: u64) {
        let Ok(mut state) = self.recovery.try_lock() else {
            return;
        };
        // Repeated probes must not turn an unchanged path into disk writes.
        if state.routes.get(&offer.owner).is_some_and(|e| {
            e.offer.socket == offer.socket && e.offer.until.saturating_add(600_000) > offer.until
        }) {
            return;
        }
        state.routes.retain(|_, e| e.offer.until > wall);
        if state.routes.len() >= COUNT && !state.routes.contains_key(&offer.owner) {
            return;
        }
        state.routes.insert(
            offer.owner,
            Entry {
                offer: offer.clone(),
                next: 0,
                delay: 4000,
            },
        );
        state.revision = state.revision.saturating_add(1);
    }
    pub(super) fn next_reconnect(
        &self,
        connected: impl Fn(Id) -> bool,
        wall: u64,
        now: u64,
    ) -> Option<Offer> {
        let mut state = self.recovery.try_lock().ok()?;
        let before = state.routes.len();
        state.routes.retain(|_, route| route.offer.until > wall);
        if state.routes.len() != before {
            state.revision = state.revision.saturating_add(1)
        }
        let node = state
            .routes
            .values_mut()
            .filter(|e| e.next <= now && e.offer.until > wall && !connected(e.offer.owner))
            .min_by_key(|e| e.next)?;
        node.next = now.saturating_add(node.delay);
        node.delay = node.delay.saturating_mul(2).min(300_000);
        Offer::verify_saved(self, &node.offer.wire, wall)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_confirmed_routes_survive_restart_and_their_longer_consent_expires() {
        let a = keypair_from_seed([31; 32]).unwrap();
        let peer = a.public().to_peer_id();
        let config = || {
            MemberDiscovery::new(
                Default::default(),
                zeroize::Zeroizing::new([9; 32]),
                b"original",
                Arc::new(move |card, id| {
                    (card == b"original" && id == to_peer(&peer)).then_some(4100)
                }),
            )
            .unwrap()
        };
        let d = config();
        d.restore_cache(&[], 1000);
        let offer = Offer::issue(
            &a,
            &d.scope,
            "1.1.1.1:41789".parse().unwrap(),
            &d.card,
            1000,
        )
        .unwrap();
        assert!(d.cache_snapshot().is_none());
        d.remember(&offer, 1000);
        let (version, bytes) = d.cache_snapshot().unwrap();
        d.saved_cache(version);
        assert!(!d.needs_cache_io());
        let cold = config();
        let later = 1000 + FRESH_MS;
        assert!(Offer::verify(&cold, &bytes, later).is_none());
        cold.restore_cache(&bytes, later);
        assert!(cold.next_reconnect(|_| true, later, 0).is_none());
        assert_eq!(
            cold.next_reconnect(|_| false, later, 0).unwrap().socket,
            offer.socket
        );
        assert!(cold.next_reconnect(|_| false, later, 1).is_none());
        assert!(cold.next_reconnect(|_| false, offer.until, 8000).is_none());
    }
}
