//! Ephemeral evidence for the exact original selected from this mounted row's own
//! outbox. A peer's inventory only schedules work. It cannot add a confirmation.
use super::workspace_peer::{ExchangeMiss, PeerWait};
use catcoms_app::store::NativeTextCopyHolder;
use catcoms_replication::chat::ActionId;
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const REVISIONS: usize = 64;
// Inactive evidence is a flat list of individual exact observations. It
// retains no live grants and cannot itself schedule any network work.
const SAVED_OBSERVATIONS: usize = 256;
pub(crate) const HOLDERS: usize = 64;
const NEXT_PROBE_MS: u64 = 1_000;
const PEER_RETRY_MS: u64 = 5_000;
// Long enough to revisit a quiet holder. Losing an offer cannot pin its slot forever.
const OFFER_WAIT_MS: u64 = 120_000;

#[derive(Clone, Copy)]
pub(crate) struct Probe {
    channel: u128,
    revision: ActionId,
    digest: [u8; 32],
    holder: [u8; 32],
    started: u64,
}

struct Entry {
    channel: u128,
    create: ActionId,
    revision: ActionId,
    digest: [u8; 32],
    holders: VecDeque<[u8; 32]>,
    quiet: VecDeque<Quiet>,
}

struct Observation {
    create: ActionId,
    proof: Probe,
}

struct Quiet {
    peer: NativeTextCopyHolder,
    due: u64,
    delay: u64,
}

struct Attempt {
    holder: [u8; 32],
    revision: ActionId,
    due: u64,
    waiting: Option<(ActionId, u64)>,
}

// Reserve before the first heap allocation. Every VecDeque is reserved to its fixed
// capacity before its first push, so growing buffers never briefly doubles the quote.
// The small margin includes allocator headers for the revision and per-holder lists.
// A quiet record may be the last weak owner of a retired Arc<()> generation.
// Include the token's reference counts and allocator metadata as well as its pointer.
const QUIET_TOKEN_BYTES: usize = 64;
const WINDOW_BYTES: u32 = (REVISIONS
    * (std::mem::size_of::<Entry>()
        + 64
        + HOLDERS
            * (std::mem::size_of::<[u8; 32]>() + std::mem::size_of::<Quiet>() + QUIET_TOKEN_BYTES))
    + HOLDERS * std::mem::size_of::<Attempt>()
    + SAVED_OBSERVATIONS * std::mem::size_of::<Observation>()
    // A returning revision restores holders before evicting a live slot.
    + HOLDERS * std::mem::size_of::<[u8; 32]>()
    + 1024) as u32;
static BUDGET: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(64 * WINDOW_BYTES as usize)));

struct Window {
    entries: VecDeque<Entry>,
    inactive: VecDeque<Observation>,
    changed: Arc<tokio::sync::Notify>,
    next: u64,
    attempts: VecDeque<Attempt>,
    // LAST, including while workers retain a retired row.
    _credit: OwnedSemaphorePermit,
}

pub(crate) struct Copies(Mutex<Option<Box<Window>>>, Arc<Semaphore>);

impl Default for Copies {
    fn default() -> Self {
        Self(Mutex::default(), BUDGET.clone())
    }
}

impl Copies {
    /// Called only after native own-history selection. Keep IDs and hashes,
    /// never message bodies. Lock or membership replacement drops the owner.
    pub(crate) fn observe(
        &self,
        channel: u128,
        create: ActionId,
        revision: ActionId,
        bytes: &[u8],
    ) -> Vec<String> {
        let Ok(mut slot) = self.0.lock() else {
            return Vec::new();
        };
        if slot.is_none() {
            let Ok(credit) = self.1.clone().try_acquire_many_owned(WINDOW_BYTES) else {
                return Vec::new();
            };
            // Reserve even for the boxed controls before allocating them. The
            // common row metadata then needs just one optional pointer and the budget.
            *slot = Some(Box::new(Window {
                entries: VecDeque::with_capacity(REVISIONS),
                inactive: VecDeque::with_capacity(SAVED_OBSERVATIONS),
                changed: Arc::new(tokio::sync::Notify::new()),
                next: 0,
                attempts: VecDeque::with_capacity(HOLDERS),
                _credit: credit,
            }));
        }
        let window = slot.as_mut().expect("paid window was just installed");
        let digest = *blake3::hash(bytes).as_bytes();
        if let Some(entry) = window.entries.iter().find(|e| {
            e.channel == channel
                && e.create == create
                && e.revision == revision
                && e.digest == digest
        }) {
            return entry.holders.iter().map(hex::encode).collect();
        }
        window
            .entries
            .retain(|e| e.channel != channel || e.create != create);
        // Restore only a fresh selection of the exact signed bytes. A new
        // revision retires older observations for this target, even when
        // it has the same semantic action ID but a different signature.
        let mut holders = VecDeque::new();
        window.inactive.retain(|old| {
            if old.create != create || old.proof.channel != channel {
                return true;
            }
            if old.proof.revision == revision && old.proof.digest == digest {
                if holders.is_empty() {
                    holders.reserve_exact(HOLDERS);
                }
                holders.push_back(old.proof.holder);
            }
            false
        });
        if window.entries.len() == REVISIONS {
            let old = window.entries.pop_front().expect("full revision window");
            for holder in old.holders {
                if window.inactive.len() == SAVED_OBSERVATIONS {
                    window.inactive.pop_front();
                }
                window.inactive.push_back(Observation {
                    create: old.create,
                    proof: Probe {
                        channel: old.channel,
                        revision: old.revision,
                        digest: old.digest,
                        holder,
                        started: 0,
                    },
                });
            }
        }
        let confirmed = holders.iter().map(hex::encode).collect();
        window.entries.push_back(Entry {
            channel,
            create,
            revision,
            digest,
            holders,
            quiet: VecDeque::new(),
        });
        window.changed.notify_one();
        confirmed
    }

    /// A completed own-history lookup can also select a tombstone or a Held revision.
    /// Drop prior invitations to probe immediately, including an already outstanding response.
    pub(crate) fn forget(&self, channel: u128, create: ActionId) {
        if let Ok(mut slot) = self.0.lock() {
            if let Some(window) = slot.as_mut() {
                window
                    .entries
                    .retain(|e| e.channel != channel || e.create != create);
                window
                    .inactive
                    .retain(|e| e.proof.channel != channel || e.create != create);
            }
        }
    }

    fn active(&self) -> bool {
        self.0.lock().is_ok_and(|slot| {
            slot.as_ref()
                .is_some_and(|window| !window.entries.is_empty())
        })
    }

    /// Visit peers and revisions fairly, sharing the same quota with older
    /// holders whose only available evidence is an offered archive original.
    fn next_author_probe(
        &self,
        channel: u128,
        peer: &NativeTextCopyHolder,
        now: u64,
    ) -> Option<Probe> {
        let holder = peer.admission;
        let next = {
            let slot = self.0.lock().ok()?;
            let window = slot.as_ref()?;
            if now < window.next || window.entries.is_empty() {
                return None;
            }
            let attempt = window
                .attempts
                .iter()
                .find(|attempt| attempt.holder == holder);
            if attempt.is_some_and(|attempt| now < attempt.due) {
                return None;
            }
            let start = attempt
                .and_then(|attempt| {
                    window
                        .entries
                        .iter()
                        .position(|e| e.revision == attempt.revision)
                })
                .map_or(0, |i| i + 1);
            let wanted = |e: &&Entry| {
                e.channel == channel
                    && !e.holders.contains(&holder)
                    && !e
                        .quiet
                        .iter()
                        .any(|q| now < q.due && q.peer.generation.ptr_eq(&peer.generation))
            };
            attempt
                .and_then(|attempt| attempt.waiting)
                .filter(|(_, expiry)| *expiry > now)
                .and_then(|(rev, _)| {
                    window
                        .entries
                        .iter()
                        .filter(wanted)
                        .find(|e| e.revision == rev)
                })
                .or_else(|| {
                    window
                        .entries
                        .iter()
                        .cycle()
                        .skip(start)
                        .take(window.entries.len())
                        .find(wanted)
                })?
                .revision
        };
        self.probe(channel, next, holder, now)
    }

    /// Record an exchange that ended without a page. Only a peer that was
    /// asked and stayed silent earns a quiet period. The one outbound slot is
    /// shared with history pages, so this device is often the busy one, and
    /// charging the peer for that would hide a tick for 30 seconds or more.
    /// `probe` already paced this attempt, so a slot that stays busy costs
    /// each holder one local try per `PEER_RETRY_MS`.
    ///
    /// A reply that this device could not open in time did cost the holder an
    /// answer. Asking again at once would make it work for nothing as long as
    /// this device stays slow, so it gets the wait of an answered peer.
    fn missed(&self, probe: Probe, peer: &NativeTextCopyHolder, now: u64, miss: ExchangeMiss) {
        match miss {
            ExchangeMiss::LocallyBusy => {}
            ExchangeMiss::Unopened => self.defer(probe, peer, now, true),
            ExchangeMiss::Unanswered => self.defer(probe, peer, now, false),
        }
    }

    /// Back off on an unchanged negative answer or a nonresponding older client.
    /// A new revision or a new authenticated connection starts fresh. A genuine
    /// archive offer has independent evidence and may still schedule an exact read.
    fn defer(&self, probe: Probe, peer: &NativeTextCopyHolder, now: u64, answered: bool) {
        let Ok(mut slot) = self.0.lock() else { return };
        let Some(window) = slot.as_mut() else { return };
        let Some(entry) = window.entries.iter_mut().find(|e| {
            e.channel == probe.channel
                && e.revision == probe.revision
                && e.digest == probe.digest
                && !e.holders.contains(&probe.holder)
        }) else {
            return;
        };
        let initial = if answered { 15_000 } else { 30_000 };
        let delay = entry
            .quiet
            .iter()
            .find(|q| q.peer.generation.ptr_eq(&peer.generation))
            .map_or(initial, |q| q.delay.saturating_mul(3).min(900_000));
        entry.quiet.retain(|q| q.peer.admission != peer.admission);
        if entry.quiet.capacity() == 0 {
            entry.quiet.reserve_exact(HOLDERS);
        }
        if entry.quiet.len() == HOLDERS {
            entry.quiet.pop_front();
        }
        entry.quiet.push_back(Quiet {
            peer: peer.clone(),
            due: now.saturating_add(delay),
            delay,
        });
    }

    /// A covered-prefix optimization must stop before skipping an eligible
    /// selected revision. Looking ahead consumes neither a retry nor a slot.
    pub(crate) fn wanted(&self, channel: u128, action: ActionId, holder: [u8; 32]) -> bool {
        self.0.lock().is_ok_and(|slot| {
            slot.as_ref().is_some_and(|window| {
                window.entries.iter().any(|e| {
                    e.channel == channel && e.revision == action && !e.holders.contains(&holder)
                })
            })
        })
    }

    pub(crate) fn probe(
        &self,
        channel: u128,
        revision: ActionId,
        holder: [u8; 32],
        now: u64,
    ) -> Option<Probe> {
        let mut slot = self.0.lock().ok()?;
        let window = slot.as_mut()?;
        let digest = window
            .entries
            .iter()
            .find(|e| {
                e.channel == channel && e.revision == revision && !e.holders.contains(&holder)
            })?
            .digest;
        let globally_busy = now < window.next;
        let eligible_waiting = window
            .attempts
            .iter()
            .find(|a| a.holder == holder)
            .and_then(|a| a.waiting)
            .is_some_and(|(id, _)| {
                window.entries.iter().any(|e| {
                    e.revision == id && e.channel == channel && !e.holders.contains(&holder)
                })
            });
        if let Some(attempt) = window.attempts.iter_mut().find(|a| a.holder == holder) {
            if !eligible_waiting || attempt.waiting.is_some_and(|(_, expiry)| now >= expiry) {
                attempt.waiting = None;
            }
            if globally_busy || now < attempt.due {
                // Give the next distinct eligible offer the next turn, even if a
                // perpetually empty first offer is advertised first in every sweep.
                if attempt.waiting.is_none() && attempt.revision != revision {
                    attempt.waiting = Some((revision, now.saturating_add(OFFER_WAIT_MS)));
                }
                return None;
            }
            if attempt.waiting.is_some_and(|(next, _)| next != revision) {
                return None;
            }
        } else if globally_busy {
            return None;
        }
        window.next = now.saturating_add(NEXT_PROBE_MS);
        window.attempts.retain(|a| a.holder != holder);
        if window.attempts.len() == HOLDERS {
            window.attempts.pop_front();
        }
        window.attempts.push_back(Attempt {
            holder,
            revision,
            due: now.saturating_add(PEER_RETRY_MS),
            waiting: None,
        });
        Some(Probe {
            channel,
            revision,
            digest,
            holder,
            started: now,
        })
    }

    /// Give a probe back that asked nobody, because this device was too busy to
    /// send its request. An archive lane comes back to the same entry within the
    /// second. Without its turn it would take the entry as covered by the outbox
    /// and only ask for the copy in a later sweep. A turn that somebody took
    /// since then stays theirs.
    pub(crate) fn give_back(&self, probe: Probe) {
        let Ok(mut slot) = self.0.lock() else { return };
        let Some(window) = slot.as_mut() else { return };
        if let Some(attempt) = window.attempts.iter_mut().find(|attempt| {
            attempt.holder == probe.holder
                && attempt.revision == probe.revision
                && attempt.due == probe.started.saturating_add(PEER_RETRY_MS)
        }) {
            attempt.due = probe.started;
            if window.next == probe.started.saturating_add(NEXT_PROBE_MS) {
                window.next = probe.started;
            }
        }
    }

    /// The caller has opened an exact original from the same live archive
    /// page and connection. A different signature, holder or revision cannot
    /// credit the target. Disconnect after verification preserves the observation.
    pub(crate) fn confirm(
        &self,
        probe: Probe,
        copy: &catcoms_app::store::NativeTextArchiveCopy,
    ) -> Option<ActionId> {
        copy.matches(probe.holder, probe.revision, probe.digest)
            .then(|| self.record(probe))
            .flatten()
    }

    /// A semantic action ID does not cover the signature. Only the exact selected
    /// signed revision earns credit. A different positive answer still costs a probe.
    fn record_author_answer(
        &self,
        probe: Probe,
        peer: &NativeTextCopyHolder,
        evidence: ([u8; 32], ActionId, [u8; 32]),
        now: u64,
    ) -> Option<ActionId> {
        if evidence != (probe.holder, probe.revision, probe.digest) {
            self.defer(probe, peer, now, true);
            return None;
        }
        self.record(probe)
    }

    fn record(&self, probe: Probe) -> Option<ActionId> {
        let Probe {
            holder,
            revision,
            digest,
            ..
        } = probe;
        let mut slot = self.0.lock().ok()?;
        let window = slot.as_mut()?;
        let entry = window
            .entries
            .iter_mut()
            .find(|e| e.channel == probe.channel && e.revision == revision && e.digest == digest)?;
        if entry.holders.contains(&holder) {
            return None;
        }
        if entry.holders.capacity() == 0 {
            entry.holders.reserve_exact(HOLDERS);
        }
        if entry.holders.len() == HOLDERS {
            entry.holders.pop_front();
        }
        entry.holders.push_back(holder);
        // A verified success can move on to a different revision on the
        // next global tick. A late answer cannot shorten a newer retry.
        if let Some(attempt) = window.attempts.iter_mut().find(|attempt| {
            attempt.holder == holder
                && attempt.revision == revision
                && attempt.due == probe.started.saturating_add(PEER_RETRY_MS)
        }) {
            attempt.due = attempt.due.min(window.next);
        }
        Some(entry.create)
    }
}

/// Only an authenticated live peer and an already selected own revision can
/// trigger I/O. A one-member group never enters network or vault preparation.
pub(super) async fn run<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<super::connected::Source>,
    founder: bool,
) {
    use catcoms_rt::{Clock, SystemClock};
    use std::time::Duration;
    use tauri::Manager;
    let mut scope = source.negative();
    let copies = &source.member_work().copies;
    let mut offset = 0;
    let mut idle = false;
    loop {
        // Avoid rebuilding an unchanged candidate list every second when
        // nothing is eligible. A newly selected message can wake us sooner.
        let changed = if idle {
            copies
                .0
                .lock()
                .ok()
                .and_then(|slot| slot.as_ref().map(|w| w.changed.clone()))
        } else {
            None
        };
        let delay = if changed.is_some() {
            PEER_RETRY_MS
        } else {
            NEXT_PROBE_MS
        };
        tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            _ = async { if let Some(wake) = &changed { wake.notified().await } }, if changed.is_some() => {}
            _ = SystemClock.sleep(Duration::from_millis(delay)) => {}
        }
        idle = false;
        if !copies.active() {
            continue;
        }
        let Some(peers) = source.copy_holders() else {
            continue;
        };
        let mut selected = None;
        for n in 0..peers.len() {
            let index = (n + offset) % peers.len();
            let holder = &peers[index];
            if let Some(probe) =
                copies.next_author_probe(source.channel(), holder, SystemClock.monotonic_ms())
            {
                selected = Some((holder, probe));
                offset = index + 1;
                break;
            }
        }
        let Some((holder, probe)) = selected else {
            idle = true;
            continue;
        };
        let peer = holder.peer;
        let state = app.state::<super::AppState>();
        let lifetime = Duration::from_secs(9);
        let deadline = SystemClock
            .monotonic_ms()
            .saturating_add(lifetime.as_millis() as u64);
        let waiting = PeerWait::default();
        let exchange = async {
            if founder {
                super::workspace_peer::founder_exchange_observed(
                    source,
                    &state,
                    peer,
                    catcoms_app::store::NativeWorkspaceQuery::AuthorCopy(
                        probe.revision,
                        holder.clone(),
                    ),
                    None,
                    // The select below ends this exchange after its lifetime.
                    super::workspace_peer::LocalWait::UntilCallerStops,
                    &waiting,
                )
                .await
            } else {
                joined_copy(source, &state, holder.clone(), probe.revision, &waiting).await
            }
        };
        let page = tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            result = tokio::time::timeout(lifetime, exchange) => {
                result.unwrap_or_else(|_| Err(waiting.timed_out()))
            }
        };
        let page = match page {
            Ok(page) => page,
            Err(miss) => {
                copies.missed(probe, holder, SystemClock.monotonic_ms(), miss);
                continue;
            }
        };
        let Some(copy) = page.author_copy() else {
            copies.defer(
                probe,
                holder,
                SystemClock.monotonic_ms(),
                page.is_current_cached(),
            );
            continue;
        };
        let (admission, revision, digest) = copy.evidence();
        let now = SystemClock.monotonic_ms();
        if now >= deadline || scope.is_cancelled() || !page.is_current_cached() {
            continue;
        }
        if let Some(create) = copies.record_author_answer(
            probe,
            holder,
            (*admission.as_bytes(), revision, digest),
            now,
        ) {
            source.notify_own(app, &state, create).await;
        }
    }
}

/// Inject a single temporary refusal only after this tested peer has supplied
/// its paid response. The integration test distinguishes replay from redial.
#[cfg(test)]
pub(super) struct OpenProbe {
    pub(super) revision: ActionId,
    pub(super) peer: catcoms_rt::PeerId,
    pub(super) received: std::sync::atomic::AtomicUsize,
    pub(super) attempts: std::sync::atomic::AtomicUsize,
}

async fn joined_copy(
    source: &super::connected::Source,
    state: &super::AppState,
    holder: NativeTextCopyHolder,
    action: ActionId,
    waiting: &PeerWait,
) -> Result<catcoms_app::store::NativeWorkspacePage, ExchangeMiss> {
    use super::files::remote::joined_turn;
    use catcoms_app::store::V2MemberSaveRefusal as Refusal;
    use ExchangeMiss::{LocallyBusy, Unanswered};
    let (turn, (ready, row)) = joined_turn(source, state).await.ok_or(Unanswered)?;
    #[cfg(test)]
    let tested = state
        .native_text
        .copy_reply_probe
        .lock()
        .unwrap()
        .clone()
        .filter(|probe| probe.peer == holder.peer && probe.revision == action);
    let channel = source.channel();
    let scope = source.negative();
    let exchange = tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        ready.prepare_author_copy_exchange(
            &row,
            channel,
            holder,
            action,
            scope,
            &mut catcoms_rt::OsCryptoRng,
        )
    })
    .await
    .map_err(|_| Unanswered)?
    .map_err(|refusal| match refusal {
        Refusal::Busy => LocallyBusy,
        _ => Unanswered,
    })?;
    let mut reply = Some(waiting.answer(exchange.receive()).await?);
    #[cfg(test)]
    if let Some(probe) = &tested {
        probe
            .received
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    let mut delay = std::time::Duration::from_millis(40);
    loop {
        let (turn, (ready, row)) = joined_turn(source, state).await.ok_or(Unanswered)?;
        let scope = source.negative();
        #[cfg(test)]
        let busy_once = tested
            .as_ref()
            .is_some_and(|p| p.attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0);
        let (result, held) = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            #[cfg(test)]
            if busy_once {
                return (Err(Refusal::Busy), reply);
            }
            let result = ready.open_retained_history_response(&row, &mut reply, &scope);
            (result, reply)
        })
        .await
        .map_err(|_| Unanswered)?;
        match result {
            Ok(page) => {
                return Ok(catcoms_app::store::NativeWorkspacePage::Joined(Box::new(
                    page,
                )))
            }
            Err(Refusal::Busy) => reply = held,
            Err(_) => return Err(Unanswered),
        }
        super::files::wait_for_workspace(&source.negative(), &mut delay)
            .await
            .map_err(|_| Unanswered)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn contact(n: u8) -> (Arc<()>, NativeTextCopyHolder) {
        let generation: Arc<()> = Arc::new(());
        let peer = NativeTextCopyHolder {
            peer: catcoms_rt::PeerId::from_u64(n as u64 + 1),
            admission: [n; 32],
            generation: Arc::downgrade(&generation),
        };
        (generation, peer)
    }

    #[test]
    fn exact_success_allows_the_next_revision_at_the_global_tick() {
        let copies = Copies::default();
        let (_live, peer) = contact(3);
        let first = ActionId::from_bytes([1; 32]);
        let second = ActionId::from_bytes([2; 32]);
        copies.observe(1, first, first, b"first");
        copies.observe(1, second, second, b"second");
        let proof = copies.next_author_probe(1, &peer, 0).unwrap();
        assert_eq!(copies.record(proof), Some(first));
        assert!(copies
            .next_author_probe(1, &peer, NEXT_PROBE_MS - 1)
            .is_none());
        assert_eq!(
            copies
                .next_author_probe(1, &peer, NEXT_PROBE_MS)
                .unwrap()
                .revision,
            second
        );
        assert!(copies
            .next_author_probe(1, &peer, 2 * NEXT_PROBE_MS)
            .is_none());
    }

    #[test]
    fn inactive_evidence_needs_exact_reselection_and_expires_on_forget() {
        let copies = Copies::default();
        let action = ActionId::from_bytes([0; 32]);
        let holder = [99; 32];
        let evict = || {
            for n in 1..=REVISIONS as u8 {
                let id = ActionId::from_bytes([n; 32]);
                copies.observe(1, id, id, &[n]);
            }
        };
        copies.observe(1, action, action, b"original");
        let proof = copies.probe(1, action, holder, 0).unwrap();
        assert_eq!(copies.record(proof), Some(action));
        evict();
        assert!(copies.record(proof).is_none());
        assert_eq!(
            copies.observe(1, action, action, b"original"),
            vec![hex::encode(holder)]
        );
        evict();
        assert!(copies
            .observe(1, action, action, b"other signature")
            .is_empty());
        assert!(copies.observe(1, action, action, b"original").is_empty());
        let probe = copies.probe(1, action, holder, PEER_RETRY_MS).unwrap();
        assert_eq!(copies.record(probe), Some(action));
        evict();
        copies.forget(1, action);
        assert!(copies.observe(1, action, action, b"original").is_empty());
    }

    #[test]
    fn empty_and_unsupported_peers_quiet_down_and_rearm_on_new_evidence() {
        for answered in [false, true] {
            let copies = Copies::default();
            let create = ActionId::from_bytes([1; 32]);
            let edit = ActionId::from_bytes([2; 32]);
            let (_old, peer) = contact(3);
            copies.observe(1, create, create, b"signed");
            let mut requests = 0;
            let mut last = 0;
            for now in (0..3_600_000).step_by(1000) {
                if let Some(probe) = copies.next_author_probe(1, &peer, now) {
                    copies.defer(probe, &peer, now, answered);
                    requests += 1;
                    last = now;
                }
            }
            assert!((4..12).contains(&requests));
            let now = last + PEER_RETRY_MS;
            assert!(copies.next_author_probe(1, &peer, now).is_none());
            let (_new, returning) = contact(3);
            let probe = copies.next_author_probe(1, &returning, now).unwrap();
            copies.defer(probe, &returning, now, answered);
            // An actual archive offer can corroborate the same revision immediately.
            assert!(copies
                .probe(1, create, returning.admission, now + PEER_RETRY_MS)
                .is_some());
            copies.observe(1, create, edit, b"edited");
            assert_eq!(
                copies
                    .next_author_probe(1, &returning, now + 2 * PEER_RETRY_MS)
                    .unwrap()
                    .revision,
                edit
            );
        }
    }

    /// History pages share the one outbound slot, so a probe can be refused
    /// before anyone is asked. The holder must not be treated as silent.
    #[test]
    fn a_locally_busy_probe_neither_starts_nor_lengthens_a_quiet_period() {
        let copies = Copies::default();
        let action = ActionId::from_bytes([1; 32]);
        let (_live, peer) = contact(3);
        copies.observe(1, action, action, b"signed");
        // A slot that stays busy costs one local try per holder interval.
        for turn in 0..10 {
            let now = turn * PEER_RETRY_MS;
            let probe = copies.next_author_probe(1, &peer, now).unwrap();
            copies.missed(probe, &peer, now, ExchangeMiss::LocallyBusy);
            assert!(copies
                .next_author_probe(1, &peer, now + PEER_RETRY_MS - 1)
                .is_none());
        }
        // Real silence still waits 30 s. A busy retry afterwards leaves the
        // next silent answer its ordinary 90 s, not a further multiple.
        let silent = 10 * PEER_RETRY_MS;
        let probe = copies.next_author_probe(1, &peer, silent).unwrap();
        copies.missed(probe, &peer, silent, ExchangeMiss::Unanswered);
        assert!(copies
            .next_author_probe(1, &peer, silent + 29_999)
            .is_none());
        let busy = silent + 30_000;
        let probe = copies.next_author_probe(1, &peer, busy).unwrap();
        copies.missed(probe, &peer, busy, ExchangeMiss::LocallyBusy);
        let again = busy + PEER_RETRY_MS;
        let probe = copies.next_author_probe(1, &peer, again).unwrap();
        copies.missed(probe, &peer, again, ExchangeMiss::Unanswered);
        assert!(copies.next_author_probe(1, &peer, again + 89_999).is_none());
        assert!(copies.next_author_probe(1, &peer, again + 90_000).is_some());
    }

    /// The holder did answer, and this device was too slow to open the reply.
    #[test]
    fn an_unopened_reply_waits_as_long_as_an_answered_one() {
        let copies = Copies::default();
        let action = ActionId::from_bytes([1; 32]);
        let (_live, peer) = contact(3);
        copies.observe(1, action, action, b"signed");
        let mut now = 0;
        for wait in [15_000, 45_000] {
            let probe = copies.next_author_probe(1, &peer, now).unwrap();
            copies.missed(probe, &peer, now, ExchangeMiss::Unopened);
            assert!(copies.next_author_probe(1, &peer, now + wait - 1).is_none());
            now += wait;
        }
        assert!(copies.next_author_probe(1, &peer, now).is_some());
    }

    #[test]
    fn a_different_signature_on_the_same_action_quiets_the_peer_without_receipt() {
        let copies = Copies::default();
        let action = ActionId::from_bytes([5; 32]);
        let (_live, peer) = contact(3);
        copies.observe(1, action, action, b"local signed revision");
        let probe = copies.next_author_probe(1, &peer, 0).unwrap();
        let other = *blake3::hash(b"same action with another signature").as_bytes();
        assert!(copies
            .record_author_answer(probe, &peer, (peer.admission, action, other), 0)
            .is_none());
        assert!(copies
            .observe(1, action, action, b"local signed revision")
            .is_empty());
        assert!(copies.next_author_probe(1, &peer, PEER_RETRY_MS).is_none());
        assert!(copies.next_author_probe(1, &peer, 15_000).is_some());
    }

    #[test]
    fn a_persistently_empty_first_offer_yields_to_the_next_eligible_revision() {
        let copies = Copies::default();
        let first = ActionId::from_bytes([1; 32]);
        let second = ActionId::from_bytes([2; 32]);
        let holder = [3; 32];
        for revision in [first, second] {
            copies.observe(1, revision, revision, b"signed");
        }
        assert!(copies.probe(1, first, holder, 0).is_some());
        assert!(copies.probe(1, second, holder, 10).is_none());
        assert!(copies.probe(1, first, holder, 30_000).is_none());
        let proof = copies.probe(1, second, holder, 30_010).unwrap();
        assert_eq!(copies.record(proof), Some(second));
    }

    #[test]
    fn full_cache_credit_follows_the_last_row_worker() {
        let budget = Arc::new(Semaphore::new(WINDOW_BYTES as usize));
        let row = Arc::new(Copies(Mutex::default(), budget.clone()));
        let worker = row.clone();
        let other = Copies(Mutex::default(), budget.clone());
        let mut clock = 0;
        for r in 0..REVISIONS {
            let revision = ActionId::from_bytes([r as u8; 32]);
            row.observe(1, revision, revision, &[r as u8]);
            for h in 0..HOLDERS {
                clock += PEER_RETRY_MS;
                let probe = row.probe(1, revision, [h as u8; 32], clock).unwrap();
                let (_generation, peer) = contact(h as u8);
                row.defer(probe, &peer, clock, true);
                assert_eq!(row.record(probe), Some(revision));
            }
            assert_eq!(
                row.observe(1, revision, revision, &[r as u8]).len(),
                HOLDERS
            );
        }
        let revision = ActionId::from_bytes([99; 32]);
        drop(row);
        assert_eq!(budget.available_permits(), 0);
        other.observe(1, revision, revision, b"other row");
        assert!(!other.wanted(1, revision, [1; 32]));
        drop(worker);
        assert_eq!(budget.available_permits(), WINDOW_BYTES as usize);
        other.observe(1, revision, revision, b"other row");
        assert!(other.wanted(1, revision, [1; 32]));
    }

    #[test]
    fn a_probe_that_asked_nobody_is_given_back_and_a_sent_one_still_waits() {
        let copies = Copies::default();
        let (first, second) = (ActionId::from_bytes([1; 32]), ActionId::from_bytes([2; 32]));
        let (holder, other) = ([3; 32], [4; 32]);
        for (id, bytes) in [(first, b"first".as_slice()), (second, b"second")] {
            assert!(copies.observe(1, id, id, bytes).is_empty());
        }
        let unsent = copies.probe(1, first, holder, 10).unwrap();
        assert!(copies.probe(1, first, holder, 510).is_none());
        copies.give_back(unsent);
        // The same entry has its turn again after the short local retry.
        let sent = copies.probe(1, first, holder, 510).unwrap();
        assert!(copies
            .probe(1, first, holder, 509 + PEER_RETRY_MS)
            .is_none());
        // A late return of the old probe changes nothing for the new one, for
        // another holder's turn or for the slot that all holders share.
        copies.give_back(unsent);
        assert!(copies
            .probe(1, first, holder, 509 + PEER_RETRY_MS)
            .is_none());
        let next = 510 + NEXT_PROBE_MS;
        assert!(copies.probe(1, second, other, next).is_some());
        copies.give_back(sent);
        assert!(copies
            .probe(1, first, holder, next + NEXT_PROBE_MS - 1)
            .is_none());
        assert!(copies
            .probe(1, first, holder, next + NEXT_PROBE_MS)
            .is_some());
    }

    #[test]
    fn a_holder_must_return_the_selected_signed_bytes_and_cannot_credit_a_later_edit() {
        let copies = Copies::default();
        let create = ActionId::from_bytes([1; 32]);
        let edit = ActionId::from_bytes([2; 32]);
        let holder = [3; 32];
        let bytes = b"canonical signed Create";
        let digest = *blake3::hash(bytes).as_bytes();
        assert!(copies.observe(1, create, create, bytes).is_empty());
        let probe = copies.probe(1, create, holder, 10).unwrap();
        assert!(copies.probe(1, create, holder, 11).is_none());
        assert_eq!(probe.digest, digest);
        assert_eq!(copies.record(probe), Some(create));
        assert!(copies.probe(1, create, holder, 10000).is_none());
        assert_eq!(
            copies.observe(1, create, create, bytes),
            vec![hex::encode(holder)]
        );
        assert!(copies
            .observe(1, create, edit, b"canonical signed Edit")
            .is_empty());
        assert!(copies.record(probe).is_none());
        assert!(!copies.wanted(1, create, holder));
        assert!(copies.wanted(1, edit, holder));
        let pending = copies.probe(1, edit, holder, 10000).unwrap();
        copies.forget(1, create);
        assert!(copies.record(pending).is_none());
        assert!(!copies.wanted(1, edit, holder));
    }
}
