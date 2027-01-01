//! Reconcile a joined row from its explicitly approved connected contacts.
//! Each peer gets at most one bounded page or original exchange per turn.
use super::*;
use catcoms_app::store::{
    NativeTextJoinedArchiveDependency, NativeTextJoinedArchiveReplay,
    NativeTextJoinedDependencyExchange, NativeTextJoinedDependencyResponse,
    NativeTextJoinedHistoryExchange, NativeTextJoinedHistoryPage, NativeTextJoinedHistoryResponse,
    NativeTextReviewApprovalStatus, NativeTextReviewHeaderPollStatus, NativeTextReviewHeaderStatus,
    MAX_NATIVE_HISTORY_PEERS, NATIVE_HISTORY_EXACT_TURN_BYTES, NATIVE_HISTORY_SWEEP_METADATA_BYTES,
};
use catcoms_replication::chat::{owner_bodies::ReviewStreamEntryId, ActionId};
use catcoms_rt::TransportError;
use catcoms_sync::V2_MEMBER_CONTACT_BYTES;
use std::collections::VecDeque;
use std::future::Future;
use std::ops::RangeInclusive;
use std::pin::Pin;
use std::time::Duration;
use tokio::task::JoinSet;

const TURN: Duration = Duration::from_millis(500);
const REPLAY_TURN: Duration = Duration::from_millis(100);
const REQUEST: Duration = Duration::from_secs(3);
const PAGES_PER_SLICE: u8 = 4;
const RETRY_MS: u64 = 5_000;
const RESCAN_MS: u64 = 30_000;
const REVIEW_POLL_MS: u64 = 5_000;
const REVIEW_CHECK_TIP_MS: u64 = 30_000;
const APPROVAL_COMPLETIONS: usize = 64;
const INVENTORY_ADMISSION_MS: u64 = 15_000;
const REPLAY_MS: u64 = 15_000;
const MAX_ARCHIVE_SWEEP_PAGES: usize =
    catcoms_app::store::NativeTextJoinedArchivedActions::MAX_INVENTORY_PAGES;
const MAX_ARCHIVE_CONTINUATION_FAILURES: u8 = 3;
const INITIAL_PAGE_RETRY_LIMIT: u8 = 3;
const MAX_ARCHIVE_ANCESTORS: usize = 8;
const MAX_ARCHIVE_ANCESTRY_REQUESTS: u8 = 24;
const ARCHIVE_ANCESTRY_MS: u64 = 45_000;
const EXACT_PREPARE_MS: u64 = 15_000;
const MAX_EXACT_TURNS_BEFORE_DISCOVERY: u8 = 2;
const MAX_RETAINED_PEER_PAGES: usize = 8;
const REPLAY_WAITER_BYTES: usize = 1024;

struct ReviewPollSchedule {
    due: u64,
    recheck_tip: u64,
    owe_ordinary: bool,
    deferral: MaintenanceDeferral,
}

impl ReviewPollSchedule {
    fn new(now: u64) -> Self {
        Self {
            due: now,
            recheck_tip: now.saturating_add(REVIEW_CHECK_TIP_MS),
            owe_ordinary: false,
            deferral: MaintenanceDeferral::default(),
        }
    }

    // Only admission spends a due review's priority. An inventory
    // completing between iterations must not buy another deferral window.
    fn start_if_free(&mut self, now: u64, ordinary_due: bool, free: bool) -> Option<bool> {
        free.then(|| self.start(now, ordinary_due)).flatten()
    }

    fn start(&mut self, now: u64, ordinary_due: bool) -> Option<bool> {
        if now < self.due || (self.owe_ordinary && ordinary_due) {
            return None;
        }
        self.deferral = MaintenanceDeferral::default();
        self.owe_ordinary = true;
        let check_tip = now >= self.recheck_tip;
        if check_tip {
            self.recheck_tip = now.saturating_add(REVIEW_CHECK_TIP_MS);
        }
        Some(check_tip)
    }

    fn finish(&mut self, now: u64) {
        self.deferral = MaintenanceDeferral::default();
        self.due = now.saturating_add(REVIEW_POLL_MS);
    }
}

fn may_start_history_maintenance(exact_active: bool, replay_pending: bool) -> bool {
    !exact_active && !replay_pending
}

/// Slow physical proofs can make both maintenance jobs due again between
/// successive entries of one verified page. Keep a short run of ready
/// entries moving, without resetting the original maintenance deadlines.
/// Count scheduling opportunities (including a competing discovery), not
/// successes, so even a failing peer cannot indefinitely displace review.
#[derive(Default)]
struct MaintenanceDeferral {
    turns: u8,
    since: Option<u64>,
}

impl MaintenanceDeferral {
    fn defer(&mut self, now: u64, exact_ready: bool) -> bool {
        self.defer_with_limits(now, exact_ready, 3, 2 * REVIEW_POLL_MS)
    }

    // Refreshing the relay index is a second local proof, and advertises
    // a partial page to peers who can immediately start a reverse sweep.
    // Let a short catch-up batch land first. Charge even empty inventory
    // ticks, and force a turn by the next rescan interval under load.
    fn defer_catalogue(&mut self, now: u64, catching_up: bool) -> bool {
        self.defer_with_limits(now, catching_up, 8, RESCAN_MS)
    }

    fn defer_with_limits(&mut self, now: u64, busy: bool, turns: u8, limit_ms: u64) -> bool {
        if busy
            && self.turns < turns
            && now.saturating_sub(*self.since.get_or_insert(now)) < limit_ms
        {
            self.turns += 1;
            return true;
        }
        // A free tick, a lost admission race and an exhausted budget
        // are not admissions. Preserve both counters until the caller
        // actually starts the job or clears its debt.
        false
    }

    fn admit_catalogue(&mut self, available: bool, loss_won: bool, due: bool) -> bool {
        let admitted = available && !loss_won && due;
        if admitted || !due {
            *self = Self::default();
        }
        admitted
    }
}

fn loss_may_precede_maintenance(available: bool, owe_maintenance: &mut bool) -> bool {
    // An ordinary inventory can overlap exact work. Review needs a free
    // inventory slot and an idle exact lane before repaying this debt.
    available && !std::mem::take(owe_maintenance)
}

struct ReviewContact {
    membership: ([u8; 32], u64),
    card: [u8; V2_MEMBER_CONTACT_BYTES],
    _payment: NativeUiInvocationMetadata,
}

enum InventoryResult {
    Ordinary(PeerSweep, Option<InventoryWireTimeout>),
    Review {
        contact: Option<ReviewContact>,
        frozen: bool,
    },
}

struct InventoryWireTimeout;

enum ReviewNotice {
    Covered(ActionId),
    Frozen,
}

#[derive(Default)]
struct ApprovalSweep {
    window: Option<RangeInclusive<u64>>,
    completed: VecDeque<ReviewStreamEntryId>,
    due: u64,
    owe_ordinary: bool,
}

impl ApprovalSweep {
    fn selected(
        &mut self,
        entry: ReviewStreamEntryId,
        status: NativeTextReviewApprovalStatus,
    ) -> Option<ActionId> {
        use NativeTextReviewApprovalStatus::{Covered, Duplicate};
        let (Covered(action) | Duplicate(action)) = status else {
            return None;
        };
        if self.completed.contains(&entry) {
            return None;
        }
        if self.completed.len() == APPROVAL_COMPLETIONS {
            // Keep known completions when scanning a larger stream in
            // order. Replacing them here would fetch every body each pass.
            return matches!(status, Covered(_)).then_some(action);
        }
        self.completed.push_back(entry);
        // A durable receipt can outlive the reply that first selected it.
        // The first exact retry on this row can advertise the same item.
        Some(action)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HistoryTurn {
    Exact,
    Discovery,
}

/// Prefer progress on authenticated inventory already in hand, keeping FIFO
/// within both classes. A cold, slow inventory cannot take every turn ahead
/// of exact work, and exact work cannot starve discovery of another contact.
fn select_due_turn(
    due: impl Iterator<Item = Option<HistoryTurn>>,
    exact_turns: &mut u8,
) -> Option<(usize, HistoryTurn)> {
    let mut exact = None;
    let mut discovery = None;
    for (index, turn) in due.enumerate() {
        match turn {
            Some(HistoryTurn::Exact) => {
                exact.get_or_insert(index);
            }
            Some(HistoryTurn::Discovery) => {
                discovery.get_or_insert(index);
            }
            None => {}
        }
        if exact.is_some() && discovery.is_some() {
            break;
        }
    }
    match (exact, discovery) {
        (Some(exact), Some(_)) if *exact_turns < MAX_EXACT_TURNS_BEFORE_DISCOVERY => {
            *exact_turns += 1;
            Some((exact, HistoryTurn::Exact))
        }
        (exact, discovery) => {
            *exact_turns = 0;
            discovery
                .map(|index| (index, HistoryTurn::Discovery))
                .or_else(|| exact.map(|index| (index, HistoryTurn::Exact)))
        }
    }
}

/// An already paid continuation may take one ordinary exact turn's place.
/// Discovery keeps its existing turn count, and an overtake owes the next
/// available exact turn to its original queue order.
fn prefer_paid_archive_resume(
    ordinary: usize,
    ready: Option<usize>,
    owe_exact: &mut bool,
) -> usize {
    if std::mem::take(owe_exact) {
        return ordinary;
    }
    if let Some(ready) = ready.filter(|ready| *ready != ordinary) {
        *owe_exact = true;
        ready
    } else {
        ordinary
    }
}

type HistoryLossHint = (PeerId, u64);
pub(super) const LOSS_HINT_QUEUE_BYTES: usize =
    MAX_NATIVE_HISTORY_PEERS * size_of::<HistoryLossHint>();

#[derive(Default)]
pub(super) struct HistoryLossHints {
    pending: VecDeque<HistoryLossHint>,
    unnamed: receiving::UnnamedLoss,
}

impl HistoryLossHints {
    pub(super) fn observe_unnamed(&mut self) {
        self.unnamed.note();
    }

    pub(super) fn observe(&mut self, publisher: PeerId, now: u64) {
        if self.pending.iter().any(|(peer, _)| *peer == publisher) {
            return;
        }
        if self.pending.len() == MAX_NATIVE_HISTORY_PEERS {
            // Invented publishers can fill this queue before the worker drops
            // them. Count the loss instead of forgetting it.
            self.unnamed.note();
            return;
        }
        // One fixed allocation follows the original paid worker. Repeats
        // keep their first arrival time and cannot displace other peers.
        if self.pending.capacity() == 0 {
            self.pending = VecDeque::with_capacity(MAX_NATIVE_HISTORY_PEERS);
        }
        self.pending.push_back((publisher, now));
    }

    /// Make room in a full queue and answer the noted losses. The resting
    /// own-outbox sweep of a named publisher, or of every contact after an
    /// unnamed loss, then starts within the ordinary retry delay. This changes
    /// only when sweeps run, not which contacts may be asked.
    ///
    /// `in_flight` names the own-outbox sweeps that a task holds, which are
    /// missing from `peers`.
    ///
    /// A publisher that is not a contact yet normally keeps its hint for a
    /// while, since its approval may be on the way. In a full queue it would
    /// instead keep out a contact that is already approved.
    fn relieve(
        &mut self,
        peers: &mut VecDeque<PeerSweep>,
        now: u64,
        candidates: &[PeerId],
        in_flight: impl IntoIterator<Item = PeerId>,
    ) {
        if self.pending.len() == MAX_NATIVE_HISTORY_PEERS {
            self.pending.retain(|(peer, _)| candidates.contains(peer));
        }
        let soon = now.saturating_add(RETRY_MS);
        if self.unnamed.take_due(now) {
            for sweep in peers.iter_mut().filter(|sweep| !sweep.archive) {
                if sweep.page.is_none() {
                    sweep.due = sweep.due.min(soon);
                } else {
                    self.observe(sweep.peer, now);
                }
            }
            // A running sweep may already be past the lost message. A named
            // hint waits for that sweep to end.
            for peer in in_flight {
                self.observe(peer, now);
            }
        }
        for sweep in peers.iter_mut() {
            let hinted = !sweep.archive
                && sweep.page.is_none()
                && candidates.contains(&sweep.peer)
                && self.pending.iter().any(|(peer, _)| *peer == sweep.peer);
            // One contact can sign endless losses. Beyond this limit its hint
            // only gives its next ordinary sweep a better place in the queue.
            if hinted && soon < sweep.due && now >= sweep.next_early {
                sweep.due = soon;
                sweep.next_early = now.saturating_add(RESCAN_MS);
            }
        }
    }

    fn schedule<T>(
        &mut self,
        peers: &VecDeque<PeerSweep>,
        now: u64,
        can_open_page: bool,
        candidates: &[PeerId],
        schedule: impl FnOnce(&mut Option<HistoryLossHint>) -> T,
    ) -> (T, Option<HistoryLossHint>) {
        self.pending.retain(|(peer, observed)| {
            now.saturating_sub(*observed) < RESCAN_MS || candidates.contains(peer)
        });
        let index = self.pending.iter().position(|(publisher, _)| {
            eligible_loss_discovery(peers, now, can_open_page, candidates, *publisher).is_some()
        });
        let mut nominated = index.map(|index| self.pending[index]);
        // Both early and normal turns see the same oldest eligible hint.
        // An aged eligible hint can wait for its normal turn without a
        // newer hint overtaking it before maintenance.
        let result = schedule(&mut nominated);
        let consumed = index
            .filter(|_| nominated.is_none())
            .and_then(|index| self.pending.remove(index));
        (result, consumed)
    }
}

/// Every peer whose own outbox this row may already read. A founder known only
/// through Discovery is approved for that and no more, so it is missing from
/// the ordinary candidates, which also open the archive lane. Loss hints only
/// reorder due own-outbox sweeps, so they must see the founder too. Leaving it
/// out expired each hint for the founder's messages without a turn. Never use
/// this list to create an archive sweep or to approve a peer.
fn own_outbox_candidates(candidates: &[PeerId], founder_outbox: Option<PeerId>) -> Vec<PeerId> {
    let founder = founder_outbox.filter(|founder| !candidates.contains(founder));
    candidates.iter().copied().chain(founder).collect()
}

/// One hinted own-outbox turn may overtake the ordinary discovery queue.
/// A normal Discovery turn is then owed even if losses keep arriving.
fn prefer_loss_discovery(
    ordinary: usize,
    peers: &VecDeque<PeerSweep>,
    now: u64,
    can_open_page: bool,
    candidates: &[catcoms_rt::PeerId],
    hint: &mut Option<(catcoms_rt::PeerId, u64)>,
    owe_ordinary: &mut bool,
) -> (usize, bool) {
    if std::mem::take(owe_ordinary) {
        return (ordinary, false);
    }
    let Some((publisher, observed)) = *hint else {
        return (ordinary, false);
    };
    // A busy inventory or an exact replay can outlast one rescan interval.
    // Keep a hint for a current candidate until it has a normally
    // eligible discovery turn. This turn drops an aged hint when its
    // publisher is absent from the current candidates.
    if now.saturating_sub(observed) >= RESCAN_MS && !candidates.contains(&publisher) {
        *hint = None;
        return (ordinary, false);
    }
    let Some(hinted) = eligible_loss_discovery(peers, now, can_open_page, candidates, publisher)
    else {
        return (ordinary, false);
    };
    *hint = None;
    *owe_ordinary = hinted != ordinary;
    (hinted, true)
}

fn eligible_loss_discovery(
    peers: &VecDeque<PeerSweep>,
    now: u64,
    can_open_page: bool,
    candidates: &[catcoms_rt::PeerId],
    publisher: catcoms_rt::PeerId,
) -> Option<usize> {
    if !candidates.contains(&publisher) {
        return None;
    }
    peers.iter().position(|sweep| {
        !sweep.archive
            && sweep.peer == publisher
            && sweep.page.is_none()
            && sweep.due_turn(now, true, can_open_page) == Some(HistoryTurn::Discovery)
    })
}

struct LossInventoryRetry {
    peer: PeerId,
    expires: u64,
}

impl LossInventoryRetry {
    fn record_timeout(retry: &mut Option<Self>, sweep: &PeerSweep, now: u64) {
        // Include the existing retry delay and one ordinary inventory turn.
        // This deadline only limits an ordering hint.
        if retry.as_ref().is_some_and(|retry| now < retry.expires) {
            return;
        }
        *retry = Some(Self {
            peer: sweep.peer,
            expires: sweep
                .due
                .saturating_add(INVENTORY_ADMISSION_MS)
                .saturating_add(catcoms_rt::REQUEST_TIMEOUT_MS)
                .saturating_add(REPLAY_MS),
        });
    }

    fn is_current(&self, now: u64, candidates: &[PeerId]) -> bool {
        now < self.expires && candidates.contains(&self.peer)
    }

    fn consume_if_selected(retry: &mut Option<Self>, sweep: &PeerSweep, now: u64) -> bool {
        retry
            .take_if(|retry| now < retry.expires && !sweep.archive && retry.peer == sweep.peer)
            .is_some()
    }

    fn preferred_index(
        &self,
        peers: &VecDeque<PeerSweep>,
        now: u64,
        can_open_page: bool,
        candidates: &[PeerId],
        owe_ordinary: bool,
    ) -> Option<usize> {
        if owe_ordinary || !self.is_current(now, candidates) {
            return None;
        }
        eligible_loss_discovery(peers, now, can_open_page, candidates, self.peer)
    }
}

/// A free inventory slot can check one current contact's fresh loss hint
/// before optional maintenance. An otherwise due Exact turn keeps its place.
/// Even a hint for the first peer owes a normal Discovery after maintenance yields.
fn take_loss_before_maintenance(
    peers: &VecDeque<PeerSweep>,
    now: u64,
    can_open_page: bool,
    candidates: &[catcoms_rt::PeerId],
    hint: &mut Option<(catcoms_rt::PeerId, u64)>,
    owe_ordinary: &mut bool,
    exact_turns: &mut u8,
) -> Option<usize> {
    let (publisher, observed) = (*hint)?;
    if *owe_ordinary || now.saturating_sub(observed) >= RESCAN_MS {
        return None;
    }
    let hinted = eligible_loss_discovery(peers, now, can_open_page, candidates, publisher)?;
    let mut next_exact_turns = *exact_turns;
    let (_, kind) = select_due_turn(
        peers
            .iter()
            .map(|sweep| sweep.due_turn(now, true, can_open_page)),
        &mut next_exact_turns,
    )?;
    if kind != HistoryTurn::Discovery {
        return None;
    }
    *hint = None;
    *owe_ordinary = true;
    *exact_turns = next_exact_turns;
    Some(hinted)
}

struct ParkedOriginal {
    action: ActionId,
    work: ParkedWork,
    deadline: u64,
    resumed: bool,
    row_wait: Option<ReplayRowWait>,
}

impl ParkedOriginal {
    fn expired_before_write(&self) -> ReplayOutcome {
        if self.resumed {
            ReplayOutcome::Refetch
        } else {
            ReplayOutcome::Deferred(None)
        }
    }
}

/// At most one worker-wide suspended original preserves its paid stage.
/// The weak page identity cannot keep a retired inventory alive.
struct SuspendedOriginal {
    page: std::sync::Weak<NativeTextJoinedHistoryPage>,
    entry: usize,
    work: ParkedOriginal,
}

impl SuspendedOriginal {
    fn belongs_to(&self, page: &Arc<NativeTextJoinedHistoryPage>, entry: usize) -> bool {
        self.entry == entry && self.page.ptr_eq(&Arc::downgrade(page))
    }

    fn is_current(&self, now: u64) -> bool {
        now < self.work.deadline
            && self
                .page
                .upgrade()
                .is_some_and(|page| page.is_current_cached())
            && matches!(&self.work.work, ParkedWork::Replay(replay) if replay.is_current_cached())
    }

    fn can_resume(
        &self,
        page: &Arc<NativeTextJoinedHistoryPage>,
        entry: usize,
        planned: &PlannedOriginal,
        now: u64,
    ) -> bool {
        self.belongs_to(page, entry)
            && self.work.action == planned.request.action()
            && self.is_current(now)
            && matches!(
                &self.work.work,
                ParkedWork::Replay(replay)
                    if planned.expected.as_ref().is_some_and(|proof| proof.matches_child(replay))
            )
    }

    fn is_ready_in(&self, sweep: &PeerSweep, now: u64) -> bool {
        sweep.due_turn(now, false, false) == Some(HistoryTurn::Exact)
            && sweep.exact_deadline.is_none_or(|deadline| now < deadline)
            && sweep.ancestry.as_ref().is_some_and(|ancestry| {
                now < ancestry.deadline
                    && ancestry.stack.last().is_some_and(|planned| {
                        let page = sweep
                            .page
                            .as_ref()
                            .expect("due exact sweep retains its page");
                        // Scheduling needs only the cached route and correct
                        // next action. The worker rechecks the signed child
                        // and its digest before trying to consume the stage.
                        self.belongs_to(page, sweep.next_entry)
                            && self.work.action == planned.request.action()
                            && planned.expected.is_some()
                            && self.is_current(now)
                    })
            })
    }
}

type Suspended = Option<Box<SuspendedOriginal>>;

type ReplayRowWait = Pin<Box<dyn Future<Output = Option<tokio::sync::OwnedMutexGuard<()>>> + Send>>;

fn box_replay_row_wait<F>(waiting: F) -> ReplayRowWait
where
    F: Future<Output = Option<tokio::sync::OwnedMutexGuard<()>>> + Send + 'static,
{
    const { assert!(size_of::<F>() <= REPLAY_WAITER_BYTES) };
    Box::pin(waiting)
}

/// One paid lane either holds the exact wire response pending local
/// admission or a staged original. Busy cannot start another wire request.
enum ParkedWork {
    Reply {
        response: Box<NativeTextJoinedDependencyResponse>,
        expected: Option<NativeTextJoinedArchiveDependency>,
    },
    Replay(Box<NativeTextJoinedArchiveReplay>),
}

#[derive(Clone)]
enum ExactRequest {
    Offered(ActionId),
    Parent {
        proof: NativeTextJoinedArchiveDependency,
        holder_outbox: bool,
    },
}

impl ExactRequest {
    fn action(&self) -> ActionId {
        match self {
            Self::Offered(action) => *action,
            Self::Parent { proof, .. } => proof.parent_data(),
        }
    }
}

#[derive(Clone)]
struct PlannedOriginal {
    request: ExactRequest,
    expected: Option<NativeTextJoinedArchiveDependency>,
}

/// IDs and original digests track every child. One paid stage can retain
/// the latest checked original while its missing parent is fetched.
struct ArchiveAncestry {
    stack: Vec<PlannedOriginal>,
    requests: u8,
    deadline: u64,
}

impl ArchiveAncestry {
    fn new(action: ActionId) -> Self {
        let mut stack = Vec::with_capacity(MAX_ARCHIVE_ANCESTORS + 1);
        stack.push(PlannedOriginal {
            request: ExactRequest::Offered(action),
            expected: None,
        });
        Self {
            stack,
            requests: 0,
            deadline: SystemClock
                .monotonic_ms()
                .saturating_add(ARCHIVE_ANCESTRY_MS),
        }
    }

    fn note_missing(&mut self, proof: NativeTextJoinedArchiveDependency) -> bool {
        if self.stack.len() > MAX_ARCHIVE_ANCESTORS
            || self
                .stack
                .iter()
                .any(|step| step.request.action() == proof.parent_data())
        {
            return false;
        }
        self.stack
            .last_mut()
            .expect("active ancestry original")
            .expected = Some(proof.clone());
        self.stack.push(PlannedOriginal {
            request: ExactRequest::Parent {
                proof,
                holder_outbox: false,
            },
            expected: None,
        });
        true
    }
}

struct PeerSweep {
    peer: PeerId,
    archive: bool,
    /// From this time a named loss may again bring this sweep forward.
    next_early: u64,
    page: Option<Arc<NativeTextJoinedHistoryPage>>,
    next_entry: usize,
    deferred: bool,
    pages: u8,
    total_pages: u32,
    continuation_failures: u8,
    initial_page_failures: u8,
    exact_retry: bool,
    exact_deadline: Option<u64>,
    ancestry: Option<ArchiveAncestry>,
    due: u64,
}
const _: () = assert!(size_of::<PeerSweep>() <= NATIVE_HISTORY_SWEEP_METADATA_BYTES);

impl PeerSweep {
    fn new(peer: PeerId, archive: bool) -> Self {
        Self {
            peer,
            archive,
            next_early: 0,
            page: None,
            next_entry: 0,
            deferred: false,
            pages: 0,
            total_pages: 0,
            continuation_failures: 0,
            initial_page_failures: 0,
            exact_retry: false,
            exact_deadline: None,
            ancestry: None,
            due: 0,
        }
    }

    fn due_turn(&self, now: u64, inventory_idle: bool, can_open_page: bool) -> Option<HistoryTurn> {
        if now < self.due {
            return None;
        }
        if self
            .page
            .as_ref()
            .is_some_and(|page| page.action_at(self.next_entry).is_some())
        {
            return Some(HistoryTurn::Exact);
        }
        (inventory_idle && (self.page.is_some() || can_open_page)).then_some(HistoryTurn::Discovery)
    }

    fn rescan_after(&mut self, delay: u64) {
        self.page = None;
        self.next_entry = 0;
        self.deferred = false;
        self.pages = 0;
        self.total_pages = 0;
        self.continuation_failures = 0;
        self.initial_page_failures = 0;
        self.exact_retry = false;
        self.exact_deadline = None;
        self.ancestry = None;
        self.due = SystemClock.monotonic_ms().saturating_add(delay);
    }

    fn finish_original(&mut self, covered: bool) {
        self.exact_retry = false;
        self.exact_deadline = None;
        if let Some(ancestry) = self.ancestry.as_mut().filter(|_| covered) {
            ancestry.stack.pop();
            if !ancestry.stack.is_empty() {
                return;
            }
        }
        self.ancestry = None;
        self.next_entry += 1;
        self.deferred |= !covered;
    }

    fn missing_original(&mut self, action: ActionId, proof: NativeTextJoinedArchiveDependency) {
        self.exact_retry = false;
        self.exact_deadline = None;
        let ancestry = self
            .ancestry
            .get_or_insert_with(|| ArchiveAncestry::new(action));
        if !ancestry.note_missing(proof) {
            self.finish_original(false);
        }
    }

    /// Retry only an authenticated empty archive result against the
    /// holder's separate own-outbox authority.
    fn holder_archive_empty(&mut self) {
        self.exact_retry = false;
        self.exact_deadline = None;
        match self
            .ancestry
            .as_mut()
            .and_then(|chain| chain.stack.last_mut())
            .map(|step| &mut step.request)
        {
            Some(ExactRequest::Parent { holder_outbox, .. }) if !*holder_outbox => {
                *holder_outbox = true;
            }
            _ => self.finish_original(false),
        }
    }

    fn observe_replay(&mut self, outcome: ReplayOutcome) -> Option<ExactNotice> {
        match outcome {
            ReplayOutcome::Missing(action, proof) => {
                #[cfg(test)]
                eprintln!("chat history worker found a missing exact ancestor");
                self.missing_original(action, proof);
                None
            }
            ReplayOutcome::Selected(target) => {
                #[cfg(test)]
                eprintln!("chat history worker selected an exact original");
                self.finish_original(true);
                Some(ExactNotice::Received(target))
            }
            ReplayOutcome::Empty => {
                self.holder_archive_empty();
                None
            }
            // A local-only fallback keeps the original digest in the
            // existing ancestry walk and does not move the page cursor.
            ReplayOutcome::Refetch => None,
            ReplayOutcome::Deferred(notice) => {
                self.finish_original(false);
                notice.map(ExactNotice::Received)
            }
        }
    }
}

/// What the window should read again after an exact turn. The two kinds are told
/// apart here because the window looks for them in different places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExactNotice {
    /// A peer confirmed a copy of this message of the user's own.
    Own(ActionId),
    /// This received message was selected or changed.
    Received(ActionId),
}

impl ExactNotice {
    async fn send<R: tauri::Runtime>(
        self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        source: &Source,
    ) {
        match self {
            Self::Own(create) => source.notify_own(app, state, create).await,
            Self::Received(target) => source.notify_received(app, state, Some(target)).await,
        }
    }
}

type ExactTurn = (
    PeerSweep,
    Option<ParkedOriginal>,
    Suspended,
    Option<ExactNotice>,
);

fn spawn_exact_turn<F>(tasks: &mut JoinSet<ExactTurn>, turn: F)
where
    F: Future<Output = ExactTurn> + Send + 'static,
{
    // The row pays for one future and its executor bookkeeping. The sweep
    // moves into this slot, retaining the same page and receipt payments.
    const {
        assert!(
            size_of::<F>() + size_of::<SuspendedOriginal>() + 1024 + REPLAY_WAITER_BYTES
                <= NATIVE_HISTORY_EXACT_TURN_BYTES
        )
    };
    tasks.spawn(turn);
}

/// Opening a workspace or discovery session on a cold row must never
/// depend on a responsive peer. A closed channel releases both services,
/// and even an indefinitely stalled first turn gets one request window.
pub(super) async fn initial_turn(first: tokio::sync::oneshot::Receiver<()>, clock: &impl Clock) {
    tokio::select! {
        _ = first => {}
        _ = clock.sleep(REQUEST) => {}
    }
}

pub(super) async fn recover<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    first_history: tokio::sync::oneshot::Sender<()>,
) {
    let server_table::NativeSelection::Joined(row) = &source.selection else {
        return;
    };
    let mut scope = source.negative();
    let mut peers: VecDeque<PeerSweep> = VecDeque::with_capacity(2 * MAX_NATIVE_HISTORY_PEERS + 1);
    let mut pending_cursor = 0;
    let mut replay: Option<(PeerSweep, ParkedOriginal)> = None;
    let mut suspended: Suspended = None;
    let mut catalogue = MaintenanceDeferral::default();
    let mut catalogue_due = 0;
    let mut peer_due = 0;
    let mut exact_turns = 0;
    let mut owe_ordinary_exact = false;
    let mut owe_ordinary_discovery = false;
    let mut owe_maintenance_after_loss = false;
    // A timed-out loss nomination gets one extra ordering opportunity.
    // Keep it separate from any new gossip loss sampled by the receiver.
    let mut loss_retry = None::<LossInventoryRetry>;
    // A single owned inventory await can overlap exact fetch/replay. Each
    // lane has its own paid lower slot and retains the original route.
    let mut inventory = JoinSet::new();
    let mut inventory_peer = None;
    let mut exact = JoinSet::<ExactTurn>::new();
    let mut exact_peer = None;
    let mut review_schedule = ReviewPollSchedule::new(SystemClock.monotonic_ms());
    let mut review_contact = None;
    let mut review_frozen = false;
    let mut approvals = ApprovalSweep::default();
    // A peer can already be approved when the workers start. Give its
    // first inventory one opportunity before periodic review/catalogue
    // probes enter the same FIFO. Later turns retain the normal cadence.
    let mut startup = true;
    // Only a contact already approved at startup can defer subscription.
    // Drop the sender on an empty/failed inventory or first exact attempt.
    let mut first_history = row
        .history_peer_candidates()
        .is_some_and(|peers| !peers.is_empty())
        .then_some(first_history);
    loop {
        let delay = if startup {
            Duration::ZERO
        } else if replay.is_some() {
            REPLAY_TURN
        } else {
            TURN
        };
        let mut opened = None;
        let completed = tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            completed = exact.join_next(), if exact_peer.is_some() => completed,
            // Consume a verified page promptly instead of idling after
            // the provider has paid for the response. Never shorten a
            // parked replay's cooldown or advance the peer_due gate.
            result = inventory.join_next(), if !inventory.is_empty() && replay.is_none() => {
                opened = result;
                None
            }
            _ = SystemClock.sleep(delay) => None,
        };
        let first_turn = std::mem::take(&mut startup);
        let state = app.state::<AppState>();
        if let Some(completed) = completed {
            first_history = None;
            exact_peer = None;
            if let Ok((sweep, parked, retained, notice)) = completed {
                suspended = retained;
                if let Some(parked) = parked {
                    replay = Some((sweep, parked));
                    // The exact task already used its first bounded slice.
                    // Resume paid work after the normal local retry tick.
                    continue;
                }
                peers.push_back(sweep);
                if let Some(notice) = notice {
                    notice.send(app, &state, source).await;
                }
            }
        }
        if suspended
            .as_ref()
            .is_some_and(|root| !root.is_current(SystemClock.monotonic_ms()))
        {
            suspended = None;
        }
        if let Some(finished) = opened.or_else(|| inventory.try_join_next()) {
            if first_history.is_some()
                && !matches!(&finished,
                Ok(InventoryResult::Ordinary(sweep, _)) if sweep.page.is_some())
            {
                first_history = None;
            }
            if inventory_peer.take().is_none() {
                // Even a failed or slow review turn leaves ordinary
                // discovery an opportunity before starting another.
                review_schedule.finish(SystemClock.monotonic_ms());
            }
            match finished {
                Ok(InventoryResult::Ordinary(sweep, timed_out)) => {
                    if timed_out.is_some() {
                        LossInventoryRetry::record_timeout(
                            &mut loss_retry,
                            &sweep,
                            SystemClock.monotonic_ms(),
                        );
                        owe_ordinary_discovery = true;
                    }
                    peers.push_back(sweep);
                }
                Ok(InventoryResult::Review { contact, frozen }) if !review_frozen => {
                    if frozen {
                        review_frozen = true;
                        review_contact = None;
                        approvals = ApprovalSweep::default();
                        source.notify_received(app, &state, None).await;
                    } else {
                        review_contact = contact;
                    }
                }
                Ok(InventoryResult::Review { .. }) => {}
                Err(_) => {}
            }
        }
        if let Some((mut sweep, parked)) = replay.take() {
            let mut parked = Some(parked);
            if let Some(outcome) = resume_entry(&state, source, &mut parked, &mut suspended).await {
                let notice = finish_replay(&mut sweep, parked.take(), &mut suspended, outcome);
                peers.push_back(sweep);
                if let Some(notice) = notice {
                    #[cfg(test)]
                    let notify_started = SystemClock.monotonic_ms();
                    notice.send(app, &state, source).await;
                    #[cfg(test)]
                    {
                        let elapsed = SystemClock.monotonic_ms().saturating_sub(notify_started);
                        if elapsed >= 100 {
                            eprintln!("chat history notice {notice:?} took {elapsed} ms");
                        }
                    }
                }
            } else if let Some(parked) = parked {
                replay = Some((sweep, parked));
                // Exact fetches are serialized on this row. Keep making
                // bounded local progress on the paid original instead of
                // waiting for unrelated inventory or catalogue work. The
                // replay's original deadline bounds contention here.
                continue;
            }
        }
        if let Some(target) = reconcile_archive_change(&state, source, &mut pending_cursor).await {
            source.notify_received(app, &state, Some(target)).await;
        }
        let Some(candidates) = row.history_peer_candidates() else {
            continue;
        };
        let founder_outbox = row.founder_own_history_peer();
        let hint_candidates = own_outbox_candidates(&candidates, founder_outbox);
        peers.retain(|sweep| {
            let approved = candidates.contains(&sweep.peer)
                || (!sweep.archive && founder_outbox == Some(sweep.peer));
            #[cfg(test)]
            if !approved && sweep.page.is_some() {
                eprintln!("chat history worker dropped a page when its peer approval disappeared");
            }
            approved
        });
        let now = SystemClock.monotonic_ms();
        if loss_retry
            .as_ref()
            .is_some_and(|retry| !retry.is_current(now, &hint_candidates))
        {
            loss_retry = None;
        }
        if now < peer_due {
            continue;
        }
        for (peer, archive) in candidates
            .iter()
            .copied()
            .flat_map(|peer| [(peer, false), (peer, true)])
            .chain(founder_outbox.map(|founder| (founder, false)))
        {
            if inventory_peer != Some((peer, archive))
                && exact_peer != Some((peer, archive))
                && !peers
                    .iter()
                    .any(|sweep| sweep.peer == peer && sweep.archive == archive)
            {
                peers.push_back(PeerSweep::new(peer, archive));
            }
        }
        if let Ok(mut hints) = source.history_loss.lock() {
            let in_flight = [inventory_peer, exact_peer]
                .into_iter()
                .flatten()
                .filter_map(|(peer, archive): (PeerId, bool)| (!archive).then_some(peer));
            hints.relieve(&mut peers, now, &hint_candidates, in_flight);
        }
        let can_open_page = peers.iter().filter(|sweep| sweep.page.is_some()).count()
            + usize::from(exact_peer.is_some())
            < MAX_RETAINED_PEER_PAGES;
        // A due catalogue or review check keeps its place while an
        // exact exchange or its paid local replay needs this row.
        let paid_resume = suspended
            .as_ref()
            .filter(|_| exact_peer.is_none() && !owe_ordinary_exact)
            .and_then(|root| peers.iter().position(|sweep| root.is_ready_in(sweep, now)));
        let maintenance_available = may_start_history_maintenance(
            exact_peer.is_some(),
            replay.is_some() || paid_resume.is_some(),
        );
        // Respect any maintenance turn already owed after a loss hint.
        // This changes neither peer ordering nor the wire pacing gate.
        let eligible = maintenance_available && (!first_turn || peers.is_empty());
        let exact_ready = peers
            .iter()
            .any(|sweep| sweep.due_turn(now, false, can_open_page) == Some(HistoryTurn::Exact));
        // Keep review on its shorter budget. Charge the catalogue on
        // every eligible tick, even when review itself is deferred.
        let catalogue_available = eligible
            && (owe_maintenance_after_loss
                || !catalogue.defer_catalogue(now, exact_ready || inventory_peer.is_some()));
        let maintenance_available = eligible
            && (owe_maintenance_after_loss || !review_schedule.deferral.defer(now, exact_ready));
        let retry_ready = loss_retry.as_ref().is_some_and(|retry| {
            retry
                .preferred_index(
                    &peers,
                    now,
                    can_open_page,
                    &hint_candidates,
                    owe_ordinary_discovery,
                )
                .is_some()
        });
        // Repay the existing maintenance debt even when a ready retry
        // keeps a newer loss hint from passing it in the inventory queue.
        let early_discovery = if loss_may_precede_maintenance(
            maintenance_available && inventory.is_empty(),
            &mut owe_maintenance_after_loss,
        ) && !retry_ready
        {
            source.history_loss.lock().ok().and_then(|mut hints| {
                let (selected, _noted) =
                    hints.schedule(&peers, now, can_open_page, &hint_candidates, |hint| {
                        take_loss_before_maintenance(
                            &peers, now, can_open_page, &hint_candidates, hint,
                            &mut owe_ordinary_discovery, &mut exact_turns,
                        )
                    });
                drop(hints);
                #[cfg(test)]
                if let (Some(_), Some((peer, observed))) = (selected, _noted) {
                    eprintln!(
                        "chat history row {:p} took a loss hint for {peer:?} before maintenance at age {} ms",
                        Arc::as_ptr(source.member_work()),
                        now.saturating_sub(observed),
                    );
                }
                selected
            })
        } else {
            None
        };
        owe_maintenance_after_loss |= early_discovery.is_some();
        // A surviving member can serve a pinned founder's removed-post
        // review even with no approved ordinary archive peers. The local
        // catalogue preparation still checks the original selected prefix.
        // It does not wait for the founder's own outbox discovery.
        if catalogue.admit_catalogue(
            catalogue_available,
            early_discovery.is_some(),
            catalogue_due <= now
                && (!candidates.is_empty() || row.needs_removed_review_catalogue_cached()),
        ) {
            let channel = source.channel();
            let updated = with_row_until(
                &state,
                source,
                (Some(local_turn_deadline()), TURN, None),
                move |original, row, _, scope| {
                    original.maintain_archive_relay_catalogue(&row, channel, &scope)
                },
            )
            .await;
            // Continue a catalogue that made bounded progress. A missed
            // admission takes the cooldown so maintenance does not keep
            // rejoining the row queue ahead of exact recovery.
            let delay = if matches!(updated, Some(Ok(false))) {
                0
            } else {
                RETRY_MS
            };
            catalogue_due = SystemClock.monotonic_ms().saturating_add(delay);
        }
        let now = SystemClock.monotonic_ms();
        // Keep the row available to the active exact exchange and any
        // paid reply it leaves for replay. Already running work keeps its
        // custody. A due review can start before we launch the next exact.
        let review_available = early_discovery.is_none() && maintenance_available && !review_frozen;
        if review_available {
            let ordinary_due = peers.iter().any(|sweep| {
                sweep.due_turn(now, true, can_open_page) == Some(HistoryTurn::Discovery)
            });
            if let Some(check_tip) =
                review_schedule.start_if_free(now, ordinary_due, inventory.is_empty())
            {
                let app = app.clone();
                let source = source.clone();
                let cached = review_contact.take();
                // An exact history exchange can continue while this
                // inventory request waits for the original founder.
                inventory.spawn(async move {
                    let mut frozen = false;
                    let contact = poll_review_header(
                        &app.state::<AppState>(),
                        &source,
                        check_tip,
                        cached,
                        &mut frozen,
                    )
                    .await;
                    InventoryResult::Review { contact, frozen }
                });
            }
        }
        let ordinary_due = peers.iter().any(|sweep| {
            sweep
                .due_turn(now, inventory.is_empty(), can_open_page)
                .is_some_and(|turn| turn != HistoryTurn::Exact || exact_peer.is_none())
        });
        if let Some(contact) = review_contact.as_ref().filter(|_| {
            review_available && now >= approvals.due && !(approvals.owe_ordinary && ordinary_due)
        }) {
            approvals.owe_ordinary = true;
            let result = poll_review_approval(&state, source, contact.card, &mut approvals).await;
            match result {
                Some(ReviewNotice::Covered(action)) => {
                    source.notify_received(app, &state, Some(action)).await;
                }
                Some(ReviewNotice::Frozen) => {
                    review_frozen = true;
                    review_contact = None;
                    approvals = ApprovalSweep::default();
                    source.notify_received(app, &state, None).await;
                }
                None => {}
            }
            continue;
        }
        let choice = early_discovery
            .map(|index| (index, HistoryTurn::Discovery))
            .or_else(|| {
                select_due_turn(
                    peers.iter().map(|sweep| {
                        sweep
                            .due_turn(now, inventory.is_empty(), can_open_page)
                            .filter(|turn| *turn != HistoryTurn::Exact || exact_peer.is_none())
                    }),
                    &mut exact_turns,
                )
            });
        let Some((mut index, kind)) = choice else {
            continue;
        };
        let mut resume_only = false;
        let mut nominated_loss = early_discovery.is_some();
        if kind == HistoryTurn::Discovery {
            if early_discovery.is_none() {
                if let Some(retry) = loss_retry.as_ref().and_then(|retry| {
                    retry.preferred_index(
                        &peers,
                        now,
                        can_open_page,
                        &hint_candidates,
                        owe_ordinary_discovery,
                    )
                }) {
                    owe_ordinary_discovery = retry != index;
                    index = retry;
                } else if let Ok(mut hints) = source.history_loss.lock() {
                    let (next, _resolved) =
                        hints.schedule(&peers, now, can_open_page, &hint_candidates, |hint| {
                            prefer_loss_discovery(
                                index,
                                &peers,
                                now,
                                can_open_page,
                                &hint_candidates,
                                hint,
                                &mut owe_ordinary_discovery,
                            )
                        });
                    (index, nominated_loss) = next;
                    drop(hints);
                    #[cfg(test)]
                    if let Some((peer, observed)) = _resolved {
                        let age = now.saturating_sub(observed);
                        eprintln!(
                            "chat history row {:p} selected loss hint for {peer:?} at age {age} ms",
                            Arc::as_ptr(source.member_work()),
                        );
                    }
                }
            }
        } else {
            let next = prefer_paid_archive_resume(index, paid_resume, &mut owe_ordinary_exact);
            resume_only = next != index;
            index = next;
        }
        approvals.owe_ordinary = false;
        // Local replay can wake early without increasing peer request cadence.
        peer_due = now.saturating_add(TURN.as_millis() as u64);
        let mut sweep = peers.remove(index).expect("selected due history peer");
        if kind == HistoryTurn::Discovery {
            if LossInventoryRetry::consume_if_selected(&mut loss_retry, &sweep, now) {
                // A normal turn for this same own outbox also spends the
                // retry. Neither form can nominate another retry.
                nominated_loss = false;
                #[cfg(test)]
                eprintln!(
                    "chat history row {:p} retried the timed-out loss inventory for {:?}",
                    Arc::as_ptr(source.member_work()),
                    sweep.peer,
                );
            }
            review_schedule.owe_ordinary = false;
            inventory_peer = Some((sweep.peer, sweep.archive));
            let app = app.clone();
            let source = source.clone();
            inventory.spawn(async move {
                let timed_out = scan_inventory(&app.state::<AppState>(), &source, &mut sweep).await;
                InventoryResult::Ordinary(sweep, timed_out.filter(|_| nominated_loss))
            });
            continue;
        }
        exact_peer = Some((sweep.peer, sweep.archive));
        if !resume_only {
            sweep
                .exact_deadline
                .get_or_insert_with(|| now.saturating_add(EXACT_PREPARE_MS));
        }
        let app = app.clone();
        let source = source.clone();
        let mut retained = suspended.take();
        spawn_exact_turn(&mut exact, async move {
            let mut parked = None;
            let entry = sweep.next_entry;
            let notice = turn_exact(
                &app.state::<AppState>(),
                &source,
                &mut sweep,
                &mut parked,
                &mut retained,
                resume_only,
            )
            .await;
            retire_consumed_stage(&sweep, entry, &mut retained);
            (sweep, parked, retained, notice)
        });
    }
}

async fn poll_review_header(
    state: &AppState,
    source: &Arc<Source>,
    check_tip: bool,
    cached: Option<ReviewContact>,
    frozen: &mut bool,
) -> Option<ReviewContact> {
    let observed = with_row_until(
        state,
        source,
        (Some(local_turn_deadline()), TURN, None),
        move |original, row, _, scope| {
            original.review_header_contact_scope(&row, check_tip, &scope)
        },
    )
    .await;
    let membership = match observed {
        Some(Ok(NativeTextReviewHeaderPollStatus::Ready(header, epoch))) => (header, epoch),
        Some(Ok(NativeTextReviewHeaderPollStatus::Frozen)) => {
            *frozen = true;
            return None;
        }
        _ => {
            // A transient refusal does not invalidate the bytes for this
            // original row or justify signing them again on the next turn.
            return cached;
        }
    };
    let contact = match cached.filter(|contact| contact.membership == membership) {
        // Sync revalidates this card with the selected member prefix on
        // every request. The original native row retains one listener.
        Some(current) => current,
        None => {
            let payment = state.native_text.ui_budget.prepare().ok()?;
            let card = with_row_until(
                state,
                source,
                (Some(local_turn_deadline()), TURN, None),
                |original, row, _, scope| original.sign_member_contact(&row, &scope).ok(),
            )
            .await
            .flatten()?;
            ReviewContact {
                membership,
                card,
                _payment: payment,
            }
        }
    };
    let card = contact.card;
    let Some(exchange) = with_row_until(
        state,
        source,
        (Some(local_turn_deadline()), TURN, None),
        move |original, row, _, scope| {
            original
                .prepare_next_review_header(&row, (&card, check_tip), scope, &mut OsCryptoRng)
                .ok()
                .flatten()
        },
    )
    .await
    .flatten() else {
        return Some(contact);
    };
    let Ok(Ok(response)) = tokio::time::timeout(REQUEST, exchange.receive()).await else {
        return Some(contact);
    };
    let selected = with_row_until(
        state,
        source,
        (Some(local_turn_deadline()), TURN, None),
        move |original, row, _, scope| {
            original.select_review_delivery_header(&row, response, &scope, &mut OsCryptoRng)
        },
    )
    .await;
    *frozen = matches!(
        selected,
        Some(Ok(Some(NativeTextReviewHeaderStatus::Frozen)))
    );
    (!*frozen).then_some(contact)
}

async fn poll_review_approval(
    state: &AppState,
    source: &Arc<Source>,
    contact: [u8; V2_MEMBER_CONTACT_BYTES],
    sweep: &mut ApprovalSweep,
) -> Option<ReviewNotice> {
    let window = sweep.window.clone();
    let channel = source.channel();
    let prepared = with_row_until(
        state,
        source,
        (Some(local_turn_deadline()), TURN, None),
        move |original, row, _, scope| {
            original.prepare_next_review_approval(
                &row,
                (channel, window),
                &contact,
                scope,
                &mut OsCryptoRng,
            )
        },
    )
    .await;
    let mut delay = REVIEW_POLL_MS;
    let result = async {
        let (next, exchange) = prepared?.ok()?;
        sweep.window = next;
        if sweep.window.is_none() {
            delay = RESCAN_MS;
        }
        // A gap, unavailable body or missing ordinary parent revisits its
        // ordinal next pass. Later approved cases can still make progress.
        let exchange = exchange?;
        let entry = exchange.approval_entry_data()?;
        if sweep.completed.contains(&entry) {
            return None;
        }
        let response = tokio::time::timeout(REQUEST, exchange.receive())
            .await
            .ok()?
            .ok()?;
        let status = with_row_until(
            state,
            source,
            (Some(local_turn_deadline()), TURN, None),
            move |original, row, _, scope| {
                original.select_review_delivery_approval(&row, response, &scope, &mut OsCryptoRng)
            },
        )
        .await?
        .ok()??;
        if status == NativeTextReviewApprovalStatus::Frozen {
            Some(ReviewNotice::Frozen)
        } else {
            sweep.selected(entry, status).map(ReviewNotice::Covered)
        }
    }
    .await;
    sweep.due = SystemClock.monotonic_ms().saturating_add(delay);
    result
}

#[cfg(test)]
fn history_selection_readback(
    state: &AppState,
    source: &Source,
) -> Option<Arc<super::super::tests::HistorySelectionReadback>> {
    state
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|probe| probe.selection.as_ref())
        .filter(|observer| observer.is_for(source.member_work()))
        .cloned()
}

async fn reconcile_archive_change(
    state: &AppState,
    source: &Arc<Source>,
    cursor: &mut usize,
) -> Option<ActionId> {
    let pending = source.member_work().pending_archive_changes();
    // This point lookup may finish a durable WAL. It is scoped to the
    // installed local row, even if the peer that supplied the action left.
    let index = (0..pending.len())
        .map(|offset| (*cursor + offset) % pending.len())
        .find(|index| pending[*index].is_some())?;
    *cursor = (index + 1) % pending.len();
    let change = pending[index]?;
    let channel = source.channel();
    #[cfg(test)]
    let readback = history_selection_readback(state, source);
    with_row_until(
        state,
        source,
        (Some(local_turn_deadline()), TURN, None),
        move |original, row, local, scope| {
            // The timer can observe a reservation mid-write and wait
            // behind the very selector that clears it. Recheck under
            // that same permit before paying for another physical proof.
            // Interrupted writes (including invalidated ones) remain due.
            if !local.archive_change_pending(change) {
                #[cfg(test)]
                eprintln!("chat history skipped settled write {:?}", change.action);
                return None;
            }
            let selected =
                original.selected_archive_target_data(&row, channel, change.action, &scope);
            #[cfg(test)]
            let checked_at = SystemClock.monotonic_ms();
            if scope.is_cancelled() {
                return None;
            }
            #[cfg(test)]
            if selected == Ok(Some(change.target)) {
                // Record the checked durable result of an interrupted
                // write alongside ordinary live and exact-replay success.
                local.record_archive_selection(change.action, checked_at);
                if let Some(readback) = &readback {
                    readback.record(change.action, change.target, checked_at);
                }
            }
            selected
                .ok()
                .and_then(|target| local.reconcile_archive_change(change, target))
                .or_else(|| local.take_archive_invalidation(change))
        },
    )
    .await
    .flatten()
}

async fn turn_exact(
    state: &AppState,
    source: &Arc<Source>,
    sweep: &mut PeerSweep,
    parked: &mut Option<ParkedOriginal>,
    suspended: &mut Suspended,
    resume_only: bool,
) -> Option<ExactNotice> {
    let page = sweep.page.clone()?;
    let Some(action) = page.action_at(sweep.next_entry) else {
        // The verified page may retire between the scheduler and this
        // check. Leave its cursor for the next inventory turn to close.
        return None;
    };
    let now = SystemClock.monotonic_ms();
    if resume_only
        && !suspended
            .as_ref()
            .is_some_and(|root| root.is_ready_in(sweep, now))
    {
        return None;
    }
    let mut deadline = if resume_only {
        // This turn uses the original stage deadline. Skipping a revoked
        // continuation must not start the later ordinary wire deadline.
        sweep.exact_deadline.unwrap_or(u64::MAX)
    } else {
        *sweep
            .exact_deadline
            .get_or_insert_with(|| now.saturating_add(EXACT_PREPARE_MS))
    };
    if now >= deadline {
        sweep.finish_original(false);
        return None;
    }
    let planned = if let Some(ancestry) = &mut sweep.ancestry {
        if now >= ancestry.deadline {
            sweep.finish_original(false);
            return None;
        }
        deadline = deadline.min(ancestry.deadline);
        ancestry.stack.last().expect("active original").clone()
    } else {
        PlannedOriginal {
            request: ExactRequest::Offered(action),
            expected: None,
        }
    };
    if let Some(saved) = suspended.as_ref().filter(|saved| {
        saved.belongs_to(&page, sweep.next_entry) && saved.work.action == planned.request.action()
    }) {
        let reusable = saved.can_resume(&page, sweep.next_entry, &planned, now);
        let mut saved = suspended.take().expect("matched suspended original");
        if reusable {
            saved.work.deadline = saved.work.deadline.min(deadline);
            saved.work.resumed = true;
            #[cfg(test)]
            eprintln!(
                "chat history resumed exact staged original {:?}",
                saved.work.action
            );
            *parked = Some(saved.work);
            return resume_entry(state, source, parked, suspended)
                .await
                .and_then(|outcome| finish_replay(sweep, parked.take(), suspended, outcome));
        }
    }
    if resume_only {
        // Cancellation between scheduling and local replay must not turn
        // a one-time preference into an early new network request.
        return None;
    }
    if let Some(ancestry) = &mut sweep.ancestry {
        if ancestry.requests == MAX_ARCHIVE_ANCESTRY_REQUESTS {
            sweep.finish_original(false);
            return None;
        }
        ancestry.requests += 1;
    }
    #[cfg(test)]
    let requested = planned.request.action();
    #[cfg(test)]
    eprintln!(
        "chat history worker preparing {} entry {} for {action:?}, requesting {requested:?}",
        if sweep.archive {
            "archive"
        } else {
            "own-outbox"
        },
        sweep.next_entry,
    );
    let covered_prefix = sweep.ancestry.is_none().then_some(sweep.next_entry);
    let fetched = fetch_entry(
        state,
        source,
        page.clone(),
        (planned, covered_prefix),
        ExactFetchDeadline {
            prepare_by: deadline,
            ancestry_until: sweep.ancestry.as_ref().map(|walk| walk.deadline),
        },
        parked,
    )
    .await;
    #[cfg(test)]
    if let Some(result) = &fetched {
        eprintln!(
            "chat history worker fetch {requested:?} for entry {} ({action:?}): {result:?}",
            sweep.next_entry
        );
    }
    match fetched {
        Some(EntryResult::Copy(confirmed)) => {
            sweep.finish_original(true);
            return confirmed.map(ExactNotice::Own);
        }
        Some(EntryResult::Covered(count)) => {
            for _ in 0..count.get() {
                sweep.finish_original(true);
            }
        }
        Some(EntryResult::Deferred) => sweep.finish_original(false),
        Some(EntryResult::TryAgain) => {
            let due = SystemClock
                .monotonic_ms()
                .saturating_add(TURN.as_millis() as u64);
            if !sweep.exact_retry && due < deadline {
                sweep.exact_retry = true;
                sweep.due = due;
            } else {
                sweep.finish_original(false);
            }
        }
        Some(EntryResult::LocallyBusy) => {
            // Holding the child must not use the last credit its parent
            // needs. Preserve the original ID/digest walk and retry normally.
            *suspended = None;
            // No wire attempt entered the driver. Local admission
            // can retry within the same original deadline.
            if let Some(ancestry) = &mut sweep.ancestry {
                ancestry.requests -= 1;
            }
            // Read the clock again. Preparing the entry can take longer than a
            // turn on a slow machine, and the pause would already be over.
            sweep.due = SystemClock
                .monotonic_ms()
                .saturating_add(TURN.as_millis() as u64);
        }
        // Start bounded local replay on the same exact task. If it yields,
        // the main loop retains the original reply or staged proof.
        None => {
            return resume_entry(state, source, parked, suspended)
                .await
                .and_then(|outcome| finish_replay(sweep, parked.take(), suspended, outcome));
        }
    }
    None
}

fn finish_replay(
    sweep: &mut PeerSweep,
    work: Option<ParkedOriginal>,
    suspended: &mut Suspended,
    outcome: ReplayOutcome,
) -> Option<ExactNotice> {
    let missing = matches!(&outcome, ReplayOutcome::Missing(..));
    let prior_entry = sweep.next_entry;
    let requested = if missing {
        sweep
            .ancestry
            .as_ref()
            .and_then(|walk| walk.stack.last())
            .map(|planned| planned.request.action())
            .or_else(|| sweep.page.as_ref()?.action_at(prior_entry))
    } else {
        None
    };
    let notice = sweep.observe_replay(outcome);
    retire_consumed_stage(sweep, prior_entry, suspended);
    if sweep.next_entry != prior_entry {
        return notice;
    }
    let (Some(requested), Some(mut work), Some(page), Some(ancestry)) = (
        requested,
        work,
        sweep.page.as_ref(),
        sweep.ancestry.as_ref(),
    ) else {
        return notice;
    };
    work.deadline = work.deadline.min(ancestry.deadline);
    let now = SystemClock.monotonic_ms();
    if !may_suspend_original(
        suspended.as_ref().map(|old| (&old.page, old.entry)),
        page,
        prior_entry,
        requested,
        work.action,
        work.deadline,
        now,
    ) {
        return notice;
    }
    let held = SuspendedOriginal {
        page: Arc::downgrade(page),
        entry: prior_entry,
        work,
    };
    // Reuse the next child on the way back up the walk. This can leave an
    // older child to refetch. It never adds a second suspended stage or
    // takes a slot from a different page or offered entry.
    if held.is_current(now) {
        match suspended {
            Some(slot) => **slot = held,
            None => *suspended = Some(Box::new(held)),
        }
    }
    notice
}

fn may_suspend_original<P>(
    previous: Option<(&std::sync::Weak<P>, usize)>,
    page: &Arc<P>,
    entry: usize,
    requested: ActionId,
    staged: ActionId,
    stage_deadline: u64,
    now: u64,
) -> bool {
    requested == staged
        && now < stage_deadline
        && previous.is_none_or(|(held_page, held_entry)| {
            held_entry == entry && std::ptr::eq(held_page.as_ptr(), Arc::as_ptr(page))
        })
}

fn retire_consumed_stage(sweep: &PeerSweep, entry: usize, suspended: &mut Suspended) {
    if sweep.next_entry != entry
        && suspended
            .as_ref()
            .zip(sweep.page.as_ref())
            .is_some_and(|(held, page)| held.belongs_to(page, entry))
    {
        *suspended = None;
    }
}

pub(in crate::native_text) async fn receive_history_inventory(
    exchange: NativeTextJoinedHistoryExchange,
) -> Result<Result<NativeTextJoinedHistoryResponse, TransportError>, tokio::time::error::Elapsed> {
    // The lower transport keeps this inventory slot charged through its own
    // deadline. Keep listening for the original reply while it can still arrive.
    tokio::time::timeout(catcoms_rt::REQUEST_TIMEOUT, exchange.receive()).await
}

async fn scan_inventory(
    state: &AppState,
    source: &Arc<Source>,
    sweep: &mut PeerSweep,
) -> Option<InventoryWireTimeout> {
    let page = sweep.page.clone();
    if let Some(page) = page.as_ref().filter(|page| !page.is_current_cached()) {
        #[cfg(test)]
        eprintln!(
            "chat history worker dropped an expired page (row, route, authority): {:?}",
            page.current_checks_for_test()
        );
        let _ = page;
        sweep.rescan_after(RETRY_MS);
        return None;
    }
    if sweep.archive && sweep.total_pages as usize >= MAX_ARCHIVE_SWEEP_PAGES {
        sweep.rescan_after(if sweep.deferred { RETRY_MS } else { RESCAN_MS });
        return None;
    }
    if sweep.pages == PAGES_PER_SLICE {
        // Bound continuous scans even for a member advertising an inflated
        // end. Preserve the actual cursor for the next slice.
        sweep.pages = 0;
        sweep.due = SystemClock.monotonic_ms().saturating_add(RETRY_MS);
        return None;
    }
    let peer = sweep.peer;
    let archive = sweep.archive;
    let channel = source.channel();
    // Only this row's single inventory task queues. Keep its original
    // FIFO position through a busy period instead of repeatedly dropping
    // it after a short turn. Admission, capture and wire work stay bounded.
    let queued_at = SystemClock.monotonic_ms();
    let queued_until = queued_at.saturating_add(INVENTORY_ADMISSION_MS);
    let observed_page = page.clone();
    let prepared = with_row_until(
        state,
        source,
        (
            Some(queued_until),
            Duration::from_millis(INVENTORY_ADMISSION_MS),
            Some(TURN),
        ),
        move |original, row, _, scope| match page {
            Some(page) => {
                original.prepare_history_continuation(&row, &page, scope, &mut OsCryptoRng)
            }
            None if archive => original
                .prepare_archive_history_exchange(&row, channel, peer, scope, &mut OsCryptoRng)
                .map(Some),
            None => original
                .prepare_history_exchange(&row, channel, peer, scope, &mut OsCryptoRng)
                .map(Some),
        },
    );
    let request = if let Some(page) = observed_page {
        tokio::select! {
            biased;
            _ = page.retired() => None,
            request = prepared => request,
        }
    } else {
        prepared.await
    }?;
    let exchange = match request {
        Ok(Some(exchange)) => exchange,
        Ok(None) => {
            sweep.rescan_after(if sweep.deferred { RETRY_MS } else { RESCAN_MS });
            return None;
        }
        Err(V2MemberSaveRefusal::Busy) => return None,
        Err(failure) => {
            #[cfg(test)]
            eprintln!("chat history worker could not prepare page: {failure:?}");
            let _ = failure;
            sweep.rescan_after(RETRY_MS);
            return None;
        }
    };
    #[cfg(test)]
    let request_at = SystemClock.monotonic_ms();
    let requested = receive_history_inventory(exchange).await;
    #[cfg(test)]
    let received_at = SystemClock.monotonic_ms();
    if matches!(&requested, Ok(Err(TransportError::Busy))) {
        sweep.due = SystemClock
            .monotonic_ms()
            .saturating_add(TURN.as_millis() as u64);
        return None;
    }
    let Ok(Ok(reply)) = requested else {
        #[cfg(test)]
        eprintln!(
            "chat history worker row {:p} page request stopped for {peer:?}, archive {archive}, queued {queued_at} ms, request started {request_at} ms, ended {received_at} ms: {requested:?}",
            Arc::as_ptr(source.member_work())
        );
        // Retain the exact earlier cursor on refused or lost replies. Slow
        // peers still yield their turn after each bounded network wait.
        if sweep.archive && sweep.page.is_some() {
            sweep.continuation_failures += 1;
            if sweep.continuation_failures == MAX_ARCHIVE_CONTINUATION_FAILURES {
                // The holder may have expired the original sweep. After a
                // few exact retries start again with a fresh first request.
                sweep.rescan_after(RETRY_MS);
                return None;
            }
        }
        let delay = if sweep.total_pages == 0 {
            // An archive may still be building its catalogue. A member with
            // no local outbox also cannot prove an empty selected page.
            // Give both a few quick retries before the normal rescan.
            sweep.initial_page_failures =
                (sweep.initial_page_failures + 1).min(INITIAL_PAGE_RETRY_LIMIT);
            if sweep.initial_page_failures == INITIAL_PAGE_RETRY_LIMIT {
                RESCAN_MS
            } else {
                RETRY_MS
            }
        } else {
            RETRY_MS
        };
        sweep.due = SystemClock.monotonic_ms().saturating_add(delay);
        return matches!(&requested, Err(_) | Ok(Err(TransportError::Timeout(_))))
            .then_some(InventoryWireTimeout);
    };
    // The exact worker may be selecting a durable record. Retain this
    // paid reply through a bounded wait for the original local permit,
    // with the original route, approval and response scope still attached.
    let deadline = SystemClock.monotonic_ms().saturating_add(REPLAY_MS);
    let mut retained = Some(reply);
    let mut caller = source.negative();
    let page = loop {
        let (page, reply) = with_row_until(
            state,
            source,
            (Some(deadline), Duration::from_millis(REPLAY_MS), None),
            move |original, row, _, scope| {
                let mut reply = retained;
                let page = original.open_retained_history_response(&row, &mut reply, &scope);
                (page, reply)
            },
        )
        .await?;
        let remaining = time_remaining(Some(deadline), REPLAY_TURN);
        if remaining.is_zero() || caller.is_cancelled() {
            return None;
        }
        if !matches!(&page, Err(V2MemberSaveRefusal::Busy)) {
            break page;
        }
        if !reply
            .as_ref()
            .is_some_and(|reply| reply.is_current_cached())
        {
            sweep.rescan_after(RETRY_MS);
            return None;
        }
        // The blocking cut released its row. A new wire request would
        // discard the paid original and lose its place in this sweep.
        retained = reply;
        tokio::select! {
            biased;
            _ = caller.cancelled() => return None,
            _ = SystemClock.sleep(remaining) => {},
        }
    };
    match page {
        Ok(page) => {
            #[cfg(test)]
            eprintln!(
                "chat history worker opened {} page with {} entries from {:?} on row {:p}, queued {queued_at} ms, request started {request_at} ms, received {received_at} ms, opened {} ms",
                if sweep.archive {
                    "an archive"
                } else {
                    "an own-outbox"
                },
                (0..8)
                    .filter(|index| page.action_at(*index).is_some())
                    .count(),
                sweep.peer,
                Arc::as_ptr(source.member_work()),
                SystemClock.monotonic_ms()
            );
            sweep.page = Some(Arc::new(page));
            sweep.next_entry = 0;
            sweep.pages += 1;
            sweep.total_pages = sweep.total_pages.saturating_add(1);
            sweep.continuation_failures = 0;
            sweep.initial_page_failures = 0;
        }
        Err(failure) => {
            #[cfg(test)]
            eprintln!("chat history worker refused page: {failure:?}");
            let _ = failure;
            sweep.rescan_after(RETRY_MS);
        }
    }
    None
}

enum Fetch {
    Copy(
        NativeTextJoinedDependencyExchange,
        crate::native_text::copy_receipts::Probe,
    ),
    Covered(std::num::NonZeroUsize),
    Request(NativeTextJoinedDependencyExchange),
}

#[cfg_attr(test, derive(Debug))]
enum EntryResult {
    /// A peer's copy was checked. It names the user's own message if the copy
    /// was not known before.
    Copy(Option<ActionId>),
    Covered(std::num::NonZeroUsize),
    Deferred,
    TryAgain,
    LocallyBusy,
}

struct ExactFetchDeadline {
    prepare_by: u64,
    ancestry_until: Option<u64>,
}

impl ExactFetchDeadline {
    fn within_ancestry(&self, deadline: u64) -> u64 {
        self.ancestry_until
            .map_or(deadline, |end| deadline.min(end))
    }

    fn receive_by(&self, prepared_at: u64) -> Option<u64> {
        if prepared_at >= self.prepare_by {
            return None;
        }
        let wire = self.within_ancestry(prepared_at.saturating_add(catcoms_rt::REQUEST_TIMEOUT_MS));
        (prepared_at < wire).then_some(wire)
    }

    fn replay_until(&self, receive_by: u64, received_at: u64) -> Option<u64> {
        if received_at >= receive_by {
            return None;
        }
        // Only a timely reply gets one fixed local turn budget. The
        // existing ancestry deadline still covers every parent and retry.
        Some(self.within_ancestry(received_at.saturating_add(REPLAY_MS)))
    }
}

async fn fetch_entry(
    state: &AppState,
    source: &Arc<Source>,
    page: Arc<NativeTextJoinedHistoryPage>,
    (planned, covered_prefix): (PlannedOriginal, Option<usize>),
    deadline: ExactFetchDeadline,
    parked: &mut Option<ParkedOriginal>,
) -> Option<EntryResult> {
    let action = planned.request.action();
    let request = planned.request.clone();
    let check_local = planned.expected.is_none();
    let observed_page = page.clone();
    let holder = page.archive_holder();
    let channel = source.channel();
    // Only the offered top-level entry may be checked. Never displace the
    // authenticated ancestry of another message or probe an unoffered ID.
    let copy_probe = covered_prefix.and(holder).and_then(|admission| {
        source
            .member_work()
            .copies
            .probe(channel, action, admission, SystemClock.monotonic_ms())
    });
    // No request left this device and the entry is tried again soon.
    let locally_busy = move || {
        if let Some(probe) = copy_probe {
            source.member_work().copies.give_back(probe);
        }
        Some(EntryResult::LocallyBusy)
    };
    let covered_prefix = covered_prefix.filter(|start| {
        !holder.is_some_and(|admission| {
            (1..=2)
                .filter_map(|offset| page.action_at(start + offset))
                .any(|next| source.member_work().copies.wanted(channel, next, admission))
        })
    });
    #[cfg(test)]
    let preparation_started = SystemClock.monotonic_ms();
    let prepared = with_row_until(
        state,
        source,
        (
            Some(deadline.prepare_by),
            Duration::from_millis(EXACT_PREPARE_MS),
            Some(TURN),
        ),
        move |original, row, _, scope| {
            if !page.is_current_cached() {
                return Err(V2MemberSaveRefusal::Stale);
            }
            match (request, covered_prefix) {
                (ExactRequest::Offered(_), _) if copy_probe.is_some() => {
                    let (exchange, covered) = original.prepare_archive_copy_candidate(
                        &row,
                        &page,
                        action,
                        scope,
                        &mut OsCryptoRng,
                    )?;
                    Ok(match copy_probe.filter(|_| covered) {
                        Some(probe) => Fetch::Copy(exchange, probe),
                        None => Fetch::Request(exchange),
                    })
                }
                (ExactRequest::Offered(_), Some(start)) => {
                    let (covered, exchange) = original.prepare_uncovered_discovered_prefix(
                        &row,
                        &page,
                        start,
                        scope,
                        &mut OsCryptoRng,
                    )?;
                    match (covered, exchange) {
                        (Some(covered), None) => Ok(Fetch::Covered(covered)),
                        (None, Some(exchange)) => Ok(Fetch::Request(exchange)),
                        _ => Err(V2MemberSaveRefusal::Failed),
                    }
                }
                (ExactRequest::Offered(action), None) if check_local => original
                    .prepare_uncovered_discovered_original(
                        &row,
                        &page,
                        action,
                        scope,
                        &mut OsCryptoRng,
                    )
                    .map(|exchange| {
                        exchange.map_or(Fetch::Covered(std::num::NonZeroUsize::MIN), Fetch::Request)
                    }),
                (ExactRequest::Offered(action), None) => original
                    .prepare_discovered_original(&row, &page, action, scope, &mut OsCryptoRng)
                    .map(Fetch::Request),
                (
                    ExactRequest::Parent {
                        proof,
                        holder_outbox,
                    },
                    _,
                ) => original
                    .prepare_archive_parent_request_if_needed(
                        &row,
                        (&page, &proof),
                        (holder_outbox, check_local),
                        scope,
                        &mut OsCryptoRng,
                    )
                    .map(|exchange| {
                        exchange.map_or(Fetch::Covered(std::num::NonZeroUsize::MIN), Fetch::Request)
                    }),
            }
        },
    );
    let fetched = tokio::select! {
        biased;
        _ = observed_page.retired() => {
            #[cfg(test)]
            eprintln!("chat history page retired before preparing {action:?}");
            return Some(EntryResult::Deferred);
        },
        fetched = prepared => fetched,
    };
    let Some(fetch) = fetched else {
        #[cfg(test)]
        eprintln!("chat history exact fetch could not use its original row");
        return locally_busy();
    };
    let prepared_at = SystemClock.monotonic_ms();
    #[cfg(test)]
    eprintln!(
        "chat history prepared {action:?} for {} ms",
        prepared_at.saturating_sub(preparation_started),
    );
    let (exchange, copy_probe) = match fetch {
        Ok(Fetch::Covered(count)) => {
            return Some(
                if observed_page.is_current_cached()
                    && SystemClock.monotonic_ms() < deadline.prepare_by
                {
                    EntryResult::Covered(count)
                } else {
                    EntryResult::Deferred
                },
            );
        }
        Ok(Fetch::Copy(exchange, probe)) => (exchange, Some(probe)),
        Ok(Fetch::Request(exchange)) => (exchange, None),
        Err(V2MemberSaveRefusal::Busy) => {
            #[cfg(test)]
            eprintln!("chat history exact fetch preparation was busy");
            return locally_busy();
        }
        Err(failure) => {
            #[cfg(test)]
            eprintln!("chat history worker could not prepare exact fetch: {failure:?}");
            let _ = failure;
            return Some(EntryResult::Deferred);
        }
    };
    // Queueing and proof use the original preparation budget. A timely
    // checked exchange then gets the existing Net window, bounded by the
    // original page authority and any active ancestry walk.
    let Some(receive_by) = deadline.receive_by(prepared_at) else {
        #[cfg(test)]
        eprintln!("chat history preparation deadline before requesting {action:?}");
        return Some(EntryResult::Deferred);
    };
    let request_time = time_remaining(Some(receive_by), catcoms_rt::REQUEST_TIMEOUT);
    if request_time.is_zero() {
        #[cfg(test)]
        eprintln!("chat history exact receive deadline before requesting {action:?}");
        return Some(EntryResult::Deferred);
    }
    #[cfg(test)]
    let requested_at = SystemClock.monotonic_ms();
    let requested = tokio::time::timeout(request_time, exchange.receive()).await;
    let received_at = SystemClock.monotonic_ms();
    #[cfg(test)]
    eprintln!(
        "chat history request for {action:?} took {} ms",
        received_at.saturating_sub(requested_at),
    );
    if matches!(&requested, Ok(Err(TransportError::Busy))) {
        #[cfg(test)]
        eprintln!("chat history exact fetch transport was busy");
        return locally_busy();
    }
    #[cfg(test)]
    let probe = state
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap()
        .clone()
        .filter(|probe| probe.action == action);
    #[cfg(test)]
    if let Some(probe) = &probe {
        probe.attempts.fetch_add(1, Ordering::SeqCst);
    }
    let Ok(Ok(reply)) = requested else {
        #[cfg(test)]
        eprintln!("chat history worker exact request stopped: {requested:?}");
        return Some(EntryResult::TryAgain);
    };
    let Some(replay_until) = deadline
        .replay_until(receive_by, received_at)
        .filter(|_| reply.is_current_cached())
    else {
        return Some(EntryResult::Deferred);
    };
    if let Some(probe) = copy_probe {
        let result = with_row_until(
            state,
            source,
            (
                Some(replay_until),
                Duration::from_millis(REPLAY_MS),
                Some(TURN),
            ),
            move |ready, row, local, scope| {
                let copy = ready.check_joined_archive_copy(&row, &observed_page, &reply, &scope)?;
                if SystemClock.monotonic_ms() >= replay_until || !reply.is_current_cached() {
                    return Err(V2MemberSaveRefusal::Stale);
                }
                Ok(copy.and_then(|copy| local.copies.confirm(probe, &copy)))
            },
        )
        .await;
        return Some(match result {
            Some(Ok(notice)) => EntryResult::Copy(notice),
            _ => EntryResult::Deferred,
        });
    }
    *parked = Some(ParkedOriginal {
        action,
        work: ParkedWork::Reply {
            response: Box::new(reply),
            expected: planned.expected,
        },
        deadline: replay_until,
        resumed: false,
        row_wait: None,
    });
    #[cfg(test)]
    if let Some(probe) = probe {
        probe.edge.wait_once().await;
    }
    None
}

enum ReplayOutcome {
    Missing(ActionId, NativeTextJoinedArchiveDependency),
    Selected(ActionId),
    Empty,
    Refetch,
    Deferred(Option<ActionId>),
}

enum ArchiveReplayStep {
    Yield,
    Pressure,
    Done(ReplayOutcome),
}

fn stage_parked_reply(
    work: &mut ParkedOriginal,
    original: NativeTextJoinedSelectionPreparation<OsCryptoRng>,
    row: &NativeTextJoinedRowSelection,
    scope: RequestCancellation,
) -> Option<ReplayOutcome> {
    if SystemClock.monotonic_ms() >= work.deadline {
        return Some(ReplayOutcome::Deferred(None));
    }
    let ParkedWork::Reply { response, expected } = &work.work else {
        unreachable!("staging requires the retained wire response");
    };
    let deadline = work.deadline;
    let replay = match original.prepare_parked_discovered_archive_with_local_ancestry(
        row,
        response,
        scope,
        &mut OsCryptoRng,
        || SystemClock.monotonic_ms() < deadline,
    ) {
        Ok(Some(replay)) => replay,
        Ok(None) => return Some(ReplayOutcome::Empty),
        Err(V2MemberSaveRefusal::Busy) => return None,
        Err(failure) => {
            #[cfg(test)]
            eprintln!("chat history worker could not stage exact original: {failure:?}");
            let _ = failure;
            return Some(ReplayOutcome::Deferred(None));
        }
    };
    if expected
        .as_ref()
        .is_some_and(|proof| !proof.matches_child(&replay))
    {
        return Some(ReplayOutcome::Deferred(None));
    }
    // The wire buffer retires now. The stage retains the exact route
    // negative and invocation it needs through archive selection.
    work.work = ParkedWork::Replay(Box::new(replay));
    None
}

enum ReplayAdmissionRefusal {
    WaitingForRow,
    CaptureTurnElapsed,
    Expired,
    Capture(JoinedCaptureRefusal),
}

async fn admit_replay_row<T>(
    clock: &impl Clock,
    deadline: u64,
    row_wait: &mut Option<ReplayRowWait>,
    capture: impl Future<Output = Result<T, JoinedCaptureRefusal>>,
) -> Result<(tokio::sync::OwnedMutexGuard<()>, T), ReplayAdmissionRefusal> {
    use ReplayAdmissionRefusal::*;

    let wait = || Duration::from_millis(deadline.saturating_sub(clock.monotonic_ms())).min(TURN);
    if wait().is_zero() {
        return Err(Expired);
    }
    let Some(waiting) = row_wait.as_mut() else {
        return Err(Capture(JoinedCaptureRefusal::Stale));
    };
    let permit = tokio::select! {
        biased;
        _ = clock.sleep(wait()) => {
            return Err(if wait().is_zero() { Expired } else { WaitingForRow });
        }
        permit = waiting.as_mut() => permit,
    };
    *row_wait = None;
    let permit = permit.ok_or(Capture(JoinedCaptureRefusal::Stale))?;

    // A late FIFO grant still gets a short capture turn. It can't buy
    // more time for this paid response beyond its original deadline.
    if wait().is_zero() {
        return Err(Expired);
    }
    let result = tokio::select! {
        biased;
        _ = clock.sleep(wait()) => {
            return Err(if wait().is_zero() { Expired } else { CaptureTurnElapsed });
        }
        result = capture => result,
    };
    if wait().is_zero() {
        return Err(Expired);
    }
    result.map(|value| (permit, value)).map_err(Capture)
}

async fn resume_entry(
    state: &AppState,
    source: &Arc<Source>,
    parked: &mut Option<ParkedOriginal>,
    suspended: &mut Suspended,
) -> Option<ReplayOutcome> {
    let original = parked.as_mut()?;
    let remaining = original.deadline.saturating_sub(SystemClock.monotonic_ms());
    if remaining == 0
        || matches!(&original.work, ParkedWork::Reply { response, .. } if !response.is_current_cached())
    {
        #[cfg(test)]
        eprintln!(
            "chat history paused original {:?} retired with {remaining} ms remaining",
            original.action
        );
        let outcome = if remaining == 0 {
            original.expired_before_write()
        } else {
            ReplayOutcome::Deferred(None)
        };
        *parked = None;
        return Some(outcome);
    }
    // Keep the original queue registration with the paid continuation
    // across pacing turns until it receives its FIFO grant.
    original.row_wait.get_or_insert_with(|| {
        let member_work = source.member_work.clone();
        let scope = source.negative();
        box_replay_row_wait(async move { member_work.foreground(scope).await })
    });
    #[cfg(test)]
    let mut metadata_busy = false;
    // Sample the accepted replay turn without writing to the test log while
    // it is waiting for admission or the blocking executor.
    #[cfg(test)]
    let admission_started = SystemClock.monotonic_ms();
    #[cfg(test)]
    let mut capture_started = None;
    let admitted = admit_replay_row(
        &SystemClock,
        original.deadline,
        &mut original.row_wait,
        async {
            #[cfg(test)]
            {
                capture_started = Some(SystemClock.monotonic_ms());
            }
            let (prepared, row) = source.try_capture_joined(state).await?;
            if prepared.is_capture_busy_cached() {
                #[cfg(test)]
                {
                    metadata_busy = true;
                }
                return Err(JoinedCaptureRefusal::Busy);
            }
            Ok((prepared, row))
        },
    )
    .await;
    #[cfg(test)]
    let admitted_at = SystemClock.monotonic_ms();
    let (mut permit, mut original, row) = match admitted {
        Ok((permit, (prepared, row))) => (permit, prepared, row),
        Err(
            ReplayAdmissionRefusal::Capture(
                JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy,
            )
            | ReplayAdmissionRefusal::CaptureTurnElapsed,
        ) => {
            // Temporary refusal before App sees the reply cannot consume it.
            // The next turn still owns the original wire bytes or replay and
            // their original deadline. Retire only this local permit.
            #[cfg(test)]
            if metadata_busy {
                let probe = state
                    .native_text
                    .join_history_reply_probe
                    .lock()
                    .unwrap()
                    .clone()
                    .filter(|probe| probe.action == original.action);
                if let Some(probe) = probe {
                    probe.capture_busy.wait_once().await;
                }
            }
            *suspended = None;
            return None;
        }
        Err(ReplayAdmissionRefusal::Capture(JoinedCaptureRefusal::Stale)) => {
            *parked = None;
            return Some(ReplayOutcome::Deferred(None));
        }
        Err(ReplayAdmissionRefusal::Expired) => {
            #[cfg(test)]
            eprintln!(
                "chat history replay deadline during row admission for {:?}",
                original.action
            );
            let outcome = original.expired_before_write();
            *parked = None;
            return Some(outcome);
        }
        Err(ReplayAdmissionRefusal::WaitingForRow) => {
            #[cfg(test)]
            if matches!(&original.work, ParkedWork::Reply { .. }) {
                state.native_text.join_history_staging_wait.notify_one();
                let probe = state
                    .native_text
                    .join_history_reply_probe
                    .lock()
                    .unwrap()
                    .clone()
                    .filter(|probe| probe.action == original.action);
                if let Some(probe) = probe {
                    probe
                        .waiter_retained
                        .store(original.row_wait.is_some(), Ordering::SeqCst);
                    probe.staging_retry.wait_once().await;
                }
            }
            return None;
        }
    };
    let mut work = parked.take()?;
    if matches!(&work.work, ParkedWork::Reply { .. }) {
        let scope = source.negative();
        #[cfg(test)]
        let stage_probe = state
            .native_text
            .join_history_reply_probe
            .lock()
            .unwrap()
            .as_ref()
            .filter(|probe| probe.action == work.action)
            .and_then(|probe| probe.staged.clone());
        // Staging consumes its own App preparation. Keep the native row
        // across that blocking work, including if the async observer leaves.
        let staged = tauri::async_runtime::spawn_blocking(move || {
            #[cfg(test)]
            let started = SystemClock.monotonic_ms();
            let outcome = stage_parked_reply(&mut work, original, &row, scope);
            #[cfg(test)]
            eprintln!(
                "chat history stage for {:?} at {started} ms took {} ms, staged {}",
                work.action,
                SystemClock.monotonic_ms().saturating_sub(started),
                matches!(&work.work, ParkedWork::Replay(_))
            );
            #[cfg(test)]
            if let Some(probe) = stage_probe.filter(|_| matches!(&work.work, ParkedWork::Replay(_)))
            {
                probe.wait_once();
            }
            (work, permit, outcome)
        })
        .await;
        let Ok((staged_work, original_permit, outcome)) = staged else {
            return Some(ReplayOutcome::Deferred(None));
        };
        if outcome.is_some() {
            return outcome;
        }
        work = staged_work;
        permit = original_permit;
        let ParkedWork::Replay(replay) = &mut work.work else {
            // App refused before it could stage the retained parent. Give
            // its existing paid reply the space occupied by the child.
            *suspended = None;
            *parked = Some(work);
            return None;
        };
        let remaining = time_remaining(Some(work.deadline), TURN);
        if remaining.is_zero() || source.scope.is_cancelled() {
            return Some(ReplayOutcome::Deferred(None));
        }
        if replay.take_initial_ancestry_yield() {
            // This turn already advanced one scratch slice. Park the paid
            // original just as an ordinary incomplete advance would.
            #[cfg(test)]
            eprintln!(
                "chat history staged {:?} yielded its initial ancestry at {} ms",
                work.action,
                SystemClock.monotonic_ms()
            );
            *parked = Some(work);
            return None;
        }
        // A fresh short capture proves the same installed row under its
        // existing permit before the next ancestry or selection cut.
        #[cfg(test)]
        let capture_started = SystemClock.monotonic_ms();
        let capture = tokio::time::timeout(remaining, source.try_capture_joined(state)).await;
        #[cfg(test)]
        {
            let phase = match &capture {
                Ok(Ok((next, _))) if !next.is_capture_busy_cached() => "ready",
                Ok(Err(JoinedCaptureRefusal::Stale)) => "stale",
                Err(_) => "elapsed",
                _ => "busy",
            };
            eprintln!(
                "chat history staged {:?} capture at {capture_started} ms took {} ms ({phase})",
                work.action,
                SystemClock.monotonic_ms().saturating_sub(capture_started)
            );
        }
        match capture {
            Ok(Ok((next, _))) if !next.is_capture_busy_cached() => original = next,
            Ok(Err(JoinedCaptureRefusal::Stale)) => return Some(ReplayOutcome::Deferred(None)),
            _ => {
                *suspended = None;
                *parked = Some(work);
                return None;
            }
        }
    }
    let source = source.clone();
    #[cfg(test)]
    let selection_readback = history_selection_readback(state, &source);
    #[cfg(test)]
    let dispatched_at = SystemClock.monotonic_ms();
    let processing = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(test)]
        let blocking_started = SystemClock.monotonic_ms();
        let _permit = permit;
        // The preparation owns the single metadata slot. Move it out of the
        // closure's captures into a local *after* the permit so early returns
        // also release the slot before waking the next row waiter.
        let prepared = original;
        if SystemClock.monotonic_ms() >= work.deadline {
            #[cfg(test)]
            eprintln!(
                "chat history replay deadline before blocking work for {:?}",
                work.action
            );
            let outcome = work.expired_before_write();
            return (work, ArchiveReplayStep::Done(outcome));
        }
        let scope = source.negative();
        let local = source.member_work();
        let ParkedWork::Replay(replay) = &mut work.work else {
            unreachable!("the exact response was staged");
        };
        let target = replay.target_data();
        let action = work.action;
        #[cfg(test)]
        let advance_started = SystemClock.monotonic_ms();
        let ready = prepared.advance_discovered_archive(replay, &scope, &mut OsCryptoRng);
        #[cfg(test)]
        let advance_ms = SystemClock.monotonic_ms().saturating_sub(advance_started);
        match ready {
            Ok(false) => return (work, ArchiveReplayStep::Yield),
            Err(V2MemberSaveRefusal::Busy) => return (work, ArchiveReplayStep::Pressure),
            Err(V2MemberSaveRefusal::Unavailable) => {
                let missing = replay
                    .missing_archive_dependency()
                    .map(|proof| ReplayOutcome::Missing(action, proof));
                let outcome = missing.unwrap_or(if work.resumed {
                    ReplayOutcome::Refetch
                } else {
                    ReplayOutcome::Deferred(None)
                });
                return (work, ArchiveReplayStep::Done(outcome));
            }
            Err(refusal) => {
                #[cfg(test)]
                eprintln!("chat history replay refused {action:?}: {refusal:?}");
                let _ = refusal;
                return (work, ArchiveReplayStep::Done(ReplayOutcome::Deferred(None)));
            }
            Ok(true) => {}
        }
        if SystemClock.monotonic_ms() >= work.deadline {
            #[cfg(test)]
            eprintln!("chat history replay deadline before selection for {action:?}");
            let outcome = work.expired_before_write();
            return (work, ArchiveReplayStep::Done(outcome));
        }
        // Register the exact debt after the App's pre-write checks. After
        // admission, a refusal can still leave a durable original to reconcile.
        let mut admission = None;
        let mut expired_before_admission = false;
        let deadline = work.deadline;
        #[cfg(test)]
        let selection_started = SystemClock.monotonic_ms();
        let selected = prepared.select_discovered_archive_with_admission(
            replay,
            &scope,
            &mut OsCryptoRng,
            || {
                expired_before_admission = SystemClock.monotonic_ms() >= deadline;
                let allowed = !expired_before_admission
                    && local.reserve_archive_change(action, target).is_some();
                admission = Some(allowed);
                allowed
            },
        );
        #[cfg(test)]
        let checked_at = SystemClock.monotonic_ms();
        let result = match &selected {
            Ok(Some(_)) => {
                #[cfg(test)]
                local.record_archive_selection(action, checked_at);
                local.settle_archive_change(action, target);
                #[cfg(test)]
                if let Some(observer) = &selection_readback {
                    observer.record(action, target, checked_at);
                }
                ArchiveReplayStep::Done(ReplayOutcome::Selected(target))
            }
            // A busy source keeps the paid replay. A refused debt slot must
            // yield so the worker can reconcile existing entries.
            Err(V2MemberSaveRefusal::Busy) if admission.is_none() => ArchiveReplayStep::Pressure,
            _ if expired_before_admission => ArchiveReplayStep::Done(work.expired_before_write()),
            _ => ArchiveReplayStep::Done(ReplayOutcome::Deferred(
                (admission == Some(true)).then_some(target),
            )),
        };
        drop(prepared);
        drop(_permit);
        #[cfg(test)]
        {
            eprintln!(
                "chat history row {:p} selection of {action:?} at {checked_at} ms, turn {admission_started}, capture poll {capture_started:?}, captured {admitted_at}, dispatched {dispatched_at}, blocking start {blocking_started}, ancestry slice {advance_ms} ms, selection {} ms, admission {admission:?}, expired before admission {expired_before_admission}, result {:?}",
                Arc::as_ptr(local),
                checked_at.saturating_sub(selection_started),
                selected.as_ref().map(Option::is_some),
            );
        }
        (work, result)
    })
    .await;
    let Ok((work, result)) = processing else {
        return Some(ReplayOutcome::Deferred(None));
    };
    match result {
        ArchiveReplayStep::Done(outcome) => {
            if matches!(&outcome, ReplayOutcome::Missing(..)) {
                *parked = Some(work);
            }
            Some(outcome)
        }
        ArchiveReplayStep::Yield => {
            *parked = Some(work);
            None
        }
        ArchiveReplayStep::Pressure => {
            *suspended = None;
            *parked = Some(work);
            None
        }
    }
}

fn time_remaining(deadline: Option<u64>, maximum: Duration) -> Duration {
    deadline.map_or(maximum, |end| {
        Duration::from_millis(end.saturating_sub(SystemClock.monotonic_ms())).min(maximum)
    })
}

fn local_turn_deadline() -> u64 {
    SystemClock
        .monotonic_ms()
        .saturating_add(TURN.as_millis() as u64)
}

async fn with_row_until<T: Send + 'static>(
    state: &AppState,
    source: &Arc<Source>,
    (deadline, maximum_wait, capture_limit): (Option<u64>, Duration, Option<Duration>),
    perform: impl FnOnce(
            NativeTextJoinedSelectionPreparation<OsCryptoRng>,
            NativeTextJoinedRowSelection,
            &server_table::NativeMemberWork,
            RequestCancellation,
        ) -> T
        + Send
        + 'static,
) -> Option<T> {
    // A blocking cut retains the original row, native permit, and fees until
    // the actual work leaves, even if lock drops the async observer earlier.
    #[cfg(test)]
    let mut admission_step = "starting row admission";
    let admit = async {
        loop {
            #[cfg(test)]
            {
                admission_step = "waiting for the row permit";
            }
            let permit = source.member_work.foreground(source.negative()).await?;
            #[cfg(test)]
            {
                admission_step = "capturing the selected row";
            }
            // The exact queue may use the original entry deadline, but
            // native capture must still release its row after a short turn.
            let capture = source.try_capture_joined(state);
            let captured = match capture_limit {
                Some(limit) => tokio::time::timeout(time_remaining(deadline, limit), capture)
                    .await
                    .ok()?,
                None => capture.await,
            };
            let captured = captured.and_then(|(original, row)| {
                if original.is_capture_busy_cached() {
                    Err(JoinedCaptureRefusal::Busy)
                } else {
                    Ok((original, row))
                }
            });
            match captured {
                Ok((original, row)) => return Some((permit, original, row)),
                Err(JoinedCaptureRefusal::TableBusy | JoinedCaptureRefusal::Busy) => {
                    drop(permit);
                    #[cfg(test)]
                    {
                        admission_step = "retrying a busy original row capture";
                    }
                    SystemClock.sleep(REPLAY_TURN).await;
                }
                Err(JoinedCaptureRefusal::Stale) => {
                    #[cfg(test)]
                    {
                        drop(permit);
                        eprintln!("chat history could no longer capture the original row");
                    }
                    return None;
                }
            }
        }
    };
    #[cfg(test)]
    let queued_at = SystemClock.monotonic_ms();
    let wait = time_remaining(deadline, maximum_wait);
    if wait.is_zero() {
        return None;
    }
    let admitted = tokio::time::timeout(wait, admit).await;
    #[cfg(test)]
    if admitted.is_err() {
        eprintln!(
            "chat history row {:p} reached its {} ms local wait limit while {admission_step}",
            Arc::as_ptr(source.member_work()),
            wait.as_millis()
        );
    }
    let (permit, original, row) = admitted.ok()??;
    #[cfg(test)]
    let admitted_at = SystemClock.monotonic_ms();
    let source = source.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let preparation = original;
        if time_remaining(deadline, TURN).is_zero() {
            #[cfg(test)]
            {
                drop(preparation);
                drop(_permit);
                eprintln!("chat history reached its original deadline before the blocking cut");
            }
            return None;
        }
        let result = perform(preparation, row, source.member_work(), source.negative());
        drop(_permit);
        #[cfg(test)]
        eprintln!(
            "chat history row {:p} queued {queued_at}, admitted {admitted_at}, finished {} ms",
            Arc::as_ptr(source.member_work()),
            SystemClock.monotonic_ms()
        );
        Some(result)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_loss_uses_the_free_inventory_slot_before_maintenance_once() {
        let peer = PeerId::from_u64;
        let peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
        ]);
        let candidates = [peer(1), peer(2)];
        // The earlier inventory just finished. One additional maintenance
        // wait would make the original hint expire.
        let now = RESCAN_MS - 1;
        for (publisher, position) in [(peer(1), 0), (peer(2), 1)] {
            let mut hint = Some((publisher, 0));
            let mut owe = false;
            let mut exact_turns = MAX_EXACT_TURNS_BEFORE_DISCOVERY;
            assert_eq!(
                take_loss_before_maintenance(
                    &peers,
                    now,
                    true,
                    &candidates,
                    &mut hint,
                    &mut owe,
                    &mut exact_turns,
                ),
                Some(position)
            );
            assert_eq!(hint, None);
            assert_eq!(exact_turns, 0);
            assert!(owe);

            hint = Some((peer(2), now));
            assert_eq!(
                take_loss_before_maintenance(
                    &peers,
                    now,
                    true,
                    &candidates,
                    &mut hint,
                    &mut owe,
                    &mut exact_turns,
                ),
                None
            );
            assert_eq!(
                prefer_loss_discovery(0, &peers, now, true, &candidates, &mut hint, &mut owe),
                (0, false)
            );
            assert_eq!(hint, Some((peer(2), now)));
            assert!(!owe);
        }
    }

    #[test]
    fn loss_before_maintenance_preserves_retry_and_capacity_refusals() {
        let peer = PeerId::from_u64;
        let mut peers = VecDeque::from([PeerSweep::new(peer(1), false)]);
        peers[0].due = 50;
        let candidates = [peer(1)];
        let mut hint = Some((peer(1), 0));
        let mut owe = false;
        let mut exact_turns = 1;
        for (now, can_open, approved) in [
            (49, true, candidates.as_slice()),
            (50, false, candidates.as_slice()),
            (50, true, [].as_slice()),
            (RESCAN_MS, true, candidates.as_slice()),
        ] {
            assert_eq!(
                take_loss_before_maintenance(
                    &peers,
                    now,
                    can_open,
                    approved,
                    &mut hint,
                    &mut owe,
                    &mut exact_turns,
                ),
                None
            );
            assert_eq!(hint, Some((peer(1), 0)));
            assert_eq!(exact_turns, 1);
            assert!(!owe);
            assert_eq!(peers[0].due, 50);
        }
    }

    #[test]
    fn a_discovery_overlapping_exact_work_keeps_the_owed_maintenance_slot() {
        let peer = PeerId::from_u64;
        let peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
        ]);
        let candidates = [peer(1), peer(2)];
        let mut hint = Some((peer(2), 0));
        let mut owe_ordinary = true;
        let mut owe_maintenance = true;
        let now = 1;
        let available_during_exact = may_start_history_maintenance(true, false);
        assert!(!loss_may_precede_maintenance(
            available_during_exact,
            &mut owe_maintenance
        ));
        assert_eq!(
            prefer_loss_discovery(
                0,
                &peers,
                now,
                true,
                &candidates,
                &mut hint,
                &mut owe_ordinary,
            ),
            (0, false)
        );
        assert!(!owe_ordinary);
        assert!(owe_maintenance);
        assert_eq!(hint, Some((peer(2), 0)));

        let idle = may_start_history_maintenance(false, false);
        assert!(!loss_may_precede_maintenance(idle, &mut owe_maintenance));
        let mut review = ReviewPollSchedule::new(now);
        assert_eq!(review.start(now, true), Some(false));
        assert!(!owe_maintenance);
    }

    #[test]
    fn distinct_loss_hints_get_their_own_turns_with_an_ordinary_turn_between() {
        let peer = PeerId::from_u64;
        let mut hints = HistoryLossHints::default();
        hints.observe(peer(9), 4); // A publisher without a current contact grant.
        hints.observe(peer(2), 5);
        hints.observe(peer(3), 6);
        hints.observe(peer(2), 7);
        let peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(3), false),
            PeerSweep::new(peer(2), true),
            PeerSweep::new(peer(2), false),
        ]);
        let candidates = [peer(1), peer(2), peer(3)];
        let mut owe = false;
        let mut select = || {
            hints.schedule(&peers, 8, true, &candidates, |hint| {
                prefer_loss_discovery(0, &peers, 8, true, &candidates, hint, &mut owe)
            })
        };
        assert_eq!(select(), ((3, true), Some((peer(2), 5))));
        assert_eq!(select(), ((0, false), None));
        assert_eq!(select(), ((1, true), Some((peer(3), 6))));
        assert_eq!(hints.pending, [(peer(9), 4)]);
    }

    #[test]
    fn a_fresh_loss_cannot_overtake_an_aged_eligible_loss_before_maintenance() {
        let peer = PeerId::from_u64;
        let now = RESCAN_MS;
        let mut hints = HistoryLossHints::default();
        hints.observe(peer(9), 0); // Stale and absent from the complete roster.
        hints.observe(peer(2), 0);
        hints.observe(peer(3), now);
        let peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
            PeerSweep::new(peer(3), false),
        ]);
        let candidates = [peer(1), peer(2), peer(3)];
        let mut owe = false;
        let mut exact = 0;
        let early = hints.schedule(&peers, now, true, &candidates, |hint| {
            take_loss_before_maintenance(&peers, now, true, &candidates, hint, &mut owe, &mut exact)
        });
        assert_eq!(early, (None, None));
        assert_eq!(hints.pending, [(peer(2), 0), (peer(3), now)]);
        let ordinary = hints.schedule(&peers, now, true, &candidates, |hint| {
            prefer_loss_discovery(0, &peers, now, true, &candidates, hint, &mut owe)
        });
        assert_eq!(ordinary, ((1, true), Some((peer(2), 0))));
        assert_eq!(hints.pending, [(peer(3), now)]);
    }

    #[test]
    fn history_loss_queue_preserves_pending_hints_at_capacity() {
        let mut hints = HistoryLossHints::default();
        for seed in 1..=MAX_NATIVE_HISTORY_PEERS as u64 {
            hints.observe(PeerId::from_u64(seed), seed);
        }
        let first = hints.pending.front().copied();
        let last = hints.pending.back().copied();
        hints.observe(PeerId::from_u64(1), 1000);
        hints.observe(PeerId::from_u64(1000), 1000);
        assert_eq!(hints.pending.len(), MAX_NATIVE_HISTORY_PEERS);
        assert_eq!(hints.pending.front().copied(), first);
        assert_eq!(hints.pending.back().copied(), last);
    }

    /// Anyone who can publish on the topic can sign with fresh keys. That must
    /// not switch off recovery for the members the row really knows.
    #[test]
    fn invented_publishers_cannot_hide_a_real_members_loss() {
        let real = PeerId::from_u64(5_000);
        let candidates = [real];
        let mut peers = VecDeque::from([PeerSweep::new(real, false), PeerSweep::new(real, true)]);
        for sweep in &mut peers {
            sweep.due = RESCAN_MS;
        }
        let mut hints = HistoryLossHints::default();
        for seed in 1..=MAX_NATIVE_HISTORY_PEERS as u64 {
            hints.observe(PeerId::from_u64(seed), 0);
        }
        hints.observe(real, 0);
        hints.relieve(&mut peers, 0, &candidates, None);
        // The own outbox comes forward. The archive list keeps its own pace.
        assert_eq!((peers[0].due, peers[1].due), (RETRY_MS, RESCAN_MS));
        // The invented keys are gone, so the next loss has its own hint.
        assert!(hints.pending.is_empty());
        hints.observe(real, 1);
        assert_eq!(hints.pending.front(), Some(&(real, 1)));
        // That named hint has its own schedule, so take it out of the way.
        hints.pending.clear();

        // A lasting flood cannot ask for sweeps faster than one per interval,
        // and a loss inside that interval is still answered afterwards.
        peers[0].due = 90_000;
        hints.observe_unnamed();
        hints.relieve(&mut peers, RESCAN_MS - 1, &candidates, None);
        assert_eq!(peers[0].due, 90_000);
        hints.relieve(&mut peers, RESCAN_MS, &candidates, None);
        assert_eq!(peers[0].due, RESCAN_MS + RETRY_MS);

        // A queue full of real contacts keeps every one of them.
        let known: Vec<_> = (1..=MAX_NATIVE_HISTORY_PEERS as u64)
            .map(PeerId::from_u64)
            .collect();
        let mut hints = HistoryLossHints::default();
        for peer in &known {
            hints.observe(*peer, 0);
        }
        hints.relieve(&mut peers, 0, &known, None);
        assert_eq!(hints.pending.len(), known.len());
    }

    /// A lost frame with a known publisher must not wait longer than one that
    /// named nobody, and one contact cannot use it to ask for endless sweeps.
    #[test]
    fn a_named_loss_brings_one_resting_outbox_forward_once_per_interval() {
        let peer = PeerId::from_u64;
        let candidates = [peer(1), peer(2)];
        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(1), true),
            PeerSweep::new(peer(2), false),
        ]);
        for sweep in &mut peers {
            sweep.due = RESCAN_MS;
        }
        let dues = |peers: &VecDeque<PeerSweep>| [0, 1, 2].map(|index: usize| peers[index].due);
        let mut hints = HistoryLossHints::default();
        // A publisher that is no contact changes nothing.
        hints.observe(peer(9), 0);
        hints.relieve(&mut peers, 0, &candidates, None);
        assert_eq!(dues(&peers), [RESCAN_MS; 3]);

        hints.observe(peer(1), 0);
        // The hint stays queued until its turn, and later ticks do not move it.
        for now in [0, 1_000] {
            hints.relieve(&mut peers, now, &candidates, None);
            assert_eq!(dues(&peers), [RETRY_MS, RESCAN_MS, RESCAN_MS]);
        }

        // That sweep ran and rests again while more frames are lost.
        hints.pending.clear();
        peers[0].due = 90_000;
        hints.observe(peer(1), RETRY_MS);
        for now in [RETRY_MS, RESCAN_MS - 1] {
            hints.relieve(&mut peers, now, &candidates, None);
            assert_eq!(peers[0].due, 90_000);
        }
        hints.relieve(&mut peers, RESCAN_MS, &candidates, None);
        assert_eq!(peers[0].due, RESCAN_MS + RETRY_MS);
    }

    /// The page on its way back may be older than the lost message.
    #[test]
    fn an_unnamed_loss_is_remembered_for_a_contact_whose_inventory_is_in_flight() {
        let peer = PeerId::from_u64;
        let candidates = [peer(1), peer(2)];
        let mut peers = VecDeque::from([PeerSweep::new(peer(2), false)]);
        peers[0].due = RESCAN_MS;
        let mut hints = HistoryLossHints::default();
        // A whole queue of frames can lose its carrier at once. One answer
        // covers them all.
        for _ in 0..8 {
            hints.observe_unnamed();
        }
        hints.relieve(&mut peers, 0, &candidates, Some(peer(1)));
        assert_eq!(peers[0].due, RETRY_MS);
        assert_eq!(hints.pending, [(peer(1), 0)]);

        // Its request returned after a second and the sweep went to rest.
        let mut returned = PeerSweep::new(peer(1), false);
        returned.due = 1_000 + RESCAN_MS;
        peers.push_back(returned);
        hints.relieve(&mut peers, 1_000, &candidates, None);
        assert_eq!(peers[1].due, 1_000 + RETRY_MS);
        // The other contact was already answered.
        assert_eq!(peers[0].due, RETRY_MS);
    }

    #[test]
    fn one_loss_hint_advances_an_approved_outbox_without_resetting_fairness() {
        use catcoms_rt::PeerId;

        let peer = PeerId::from_u64;
        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), true),
            PeerSweep::new(peer(9), true),
            PeerSweep::new(peer(9), false),
        ]);
        let now = 100;
        let candidates = [peer(1), peer(9)];
        let mut hint = Some((peer(9), now));
        let mut owe = false;
        assert_eq!(
            prefer_loss_discovery(0, &peers, now, true, &candidates, &mut hint, &mut owe),
            (2, true)
        );
        assert_eq!(hint, None);
        assert!(owe);
        hint = Some((peer(9), now));
        assert_eq!(
            prefer_loss_discovery(0, &peers, now, true, &candidates, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(hint, Some((peer(9), now)));
        assert!(!owe);

        peers[2].due = now + 1;
        assert_eq!(
            prefer_loss_discovery(0, &peers, now, true, &candidates, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(peers[2].due, now + 1);
        assert_eq!(
            prefer_loss_discovery(0, &peers, now + 1, false, &candidates, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(
            prefer_loss_discovery(0, &peers, now + 1, true, &[peer(1)], &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(peers.len(), 3);
    }

    #[test]
    fn aged_loss_waits_for_one_due_approved_turn_while_unknown_publishers_expire() {
        let peer = catcoms_rt::PeerId::from_u64;
        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
        ]);
        let at = RESCAN_MS + 12_000;
        let approved = [peer(1), peer(2)];
        let observed = Some((peer(2), 0));
        let mut hint = observed;
        let mut owe = false;
        // A live candidate keeps its hint through page pressure and backoff.
        assert_eq!(
            prefer_loss_discovery(0, &peers, at, false, &approved, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(hint, observed);
        peers[1].due = at + 1;
        assert_eq!(
            prefer_loss_discovery(0, &peers, at, true, &approved, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(hint, observed);
        assert_eq!(
            prefer_loss_discovery(0, &peers, at + 1, true, &approved, &mut hint, &mut owe),
            (1, true)
        );
        assert_eq!(peers[1].due, at + 1);
        assert_eq!(hint, None);
        assert!(owe);

        // Another aged hint cannot displace the owed turn. If the publisher
        // then loses approval, it cannot take any priority from its old hint.
        hint = observed;
        assert_eq!(
            prefer_loss_discovery(0, &peers, at + 1, true, &approved, &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(hint, observed);
        assert!(!owe);
        assert_eq!(
            prefer_loss_discovery(0, &peers, at + 1, true, &[peer(1)], &mut hint, &mut owe),
            (0, false)
        );
        assert_eq!(hint, None);
    }

    #[test]
    fn loss_for_the_ordinary_peer_still_nominates_its_own_outbox() {
        let author = PeerId::from_u64(1);
        let now = 100;
        let peers = VecDeque::from([PeerSweep::new(author, false)]);
        let mut hint = Some((author, now));
        let mut owe = false;
        assert_eq!(
            prefer_loss_discovery(0, &peers, now, true, &[author], &mut hint, &mut owe),
            (0, true)
        );
        assert_eq!(hint, None);
        assert!(!owe);
    }

    #[test]
    fn timed_out_loss_waits_for_an_ordinary_turn_then_retries_only_its_own_outbox() {
        let peer = PeerId::from_u64;
        let candidates = [peer(1), peer(2), peer(3)];
        let now = 100;
        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), true),
            PeerSweep::new(peer(2), false),
            PeerSweep::new(peer(3), false),
        ]);
        peers[2].due = now + RETRY_MS;
        let mut retry = None;
        LossInventoryRetry::record_timeout(&mut retry, &peers[2], now);
        let newer_hint = Some((peer(3), now));
        let mut hint = newer_hint;
        let mut owe = true;
        let due = peers[2].due;
        assert_eq!(
            retry
                .as_ref()
                .unwrap()
                .preferred_index(&peers, due, true, &candidates, owe),
            None
        );
        assert_eq!(
            prefer_loss_discovery(0, &peers, due, true, &candidates, &mut hint, &mut owe),
            (0, false)
        );
        assert!(!LossInventoryRetry::consume_if_selected(
            &mut retry, &peers[0], due
        ));
        assert!(!LossInventoryRetry::consume_if_selected(
            &mut retry, &peers[1], due
        ));
        let pending = retry.as_ref().unwrap();
        assert!(!owe);
        assert_eq!(hint, newer_hint);

        assert_eq!(
            pending.preferred_index(&peers, due - 1, true, &candidates, owe),
            None
        );
        assert_eq!(
            pending.preferred_index(&peers, due, false, &candidates, owe),
            None
        );
        assert_eq!(
            pending.preferred_index(&peers, due, true, &[peer(1), peer(3)], owe),
            None
        );
        assert_eq!(
            pending.preferred_index(&peers, pending.expires, true, &candidates, owe),
            None
        );
        assert_eq!(
            pending.preferred_index(&peers, due, true, &candidates, owe),
            Some(2)
        );
        assert!(LossInventoryRetry::consume_if_selected(
            &mut retry, &peers[2], due
        ));
        assert!(retry.is_none());
        assert_eq!(hint, newer_hint);
        assert!(!LossInventoryRetry::consume_if_selected(
            &mut retry, &peers[2], due
        ));
    }

    /// A founder known only through Discovery offers its own outbox. It is no
    /// ordinary candidate, but its lost messages need the same early turn.
    #[test]
    fn a_founder_known_only_by_its_own_outbox_keeps_its_loss_turn() {
        let peer = PeerId::from_u64;
        let founder = peer(9);
        let members = [peer(1), peer(2)];
        let candidates = own_outbox_candidates(&members, Some(founder));
        assert_eq!(candidates, [peer(1), peer(2), founder]);
        assert_eq!(
            own_outbox_candidates(&candidates, Some(founder)),
            candidates
        );
        assert_eq!(own_outbox_candidates(&members, None), members);

        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
            PeerSweep::new(founder, false),
        ]);
        // An aged hint survives until the founder's sweep is really due.
        let mut hints = HistoryLossHints::default();
        hints.observe(founder, 0);
        peers[2].due = RESCAN_MS + 1;
        let mut owe = false;
        let mut take = |hints: &mut HistoryLossHints, now| {
            hints
                .schedule(&peers, now, true, &candidates, |hint| {
                    prefer_loss_discovery(0, &peers, now, true, &candidates, hint, &mut owe)
                })
                .0
        };
        assert_eq!(take(&mut hints, RESCAN_MS), (0, false));
        assert_eq!(take(&mut hints, RESCAN_MS + 1), (2, true));

        // The one retry after a timed out inventory applies to it as well.
        let mut retry = None;
        LossInventoryRetry::record_timeout(&mut retry, &peers[2], RESCAN_MS);
        let retry = retry.unwrap();
        let due = peers[2].due;
        assert!(retry.is_current(due, &candidates));
        assert_eq!(
            retry.preferred_index(&peers, due, true, &candidates, false),
            Some(2)
        );

        // The hint opens no archive lane, even with the founder in the list.
        let archive = VecDeque::from([PeerSweep::new(founder, true)]);
        assert_eq!(
            eligible_loss_discovery(&archive, due, true, &candidates, founder),
            None
        );
    }

    #[test]
    fn expired_inventory_retry_cannot_spend_or_displace_a_new_nomination() {
        let peer = PeerId::from_u64;
        let candidates = [peer(1), peer(2)];
        let mut peers = VecDeque::from([
            PeerSweep::new(peer(1), false),
            PeerSweep::new(peer(2), false),
        ]);
        peers[0].due = RETRY_MS;
        let mut retry = None;
        LossInventoryRetry::record_timeout(&mut retry, &peers[0], 0);
        let expires = retry.as_ref().unwrap().expires;
        let mut hint = Some((peer(1), expires));
        let mut owe = false;
        assert_eq!(
            prefer_loss_discovery(0, &peers, expires, true, &candidates, &mut hint, &mut owe),
            (0, true)
        );
        assert!(!LossInventoryRetry::consume_if_selected(
            &mut retry, &peers[0], expires,
        ));

        peers[1].due = expires + RETRY_MS;
        LossInventoryRetry::record_timeout(&mut retry, &peers[1], expires - 1);
        assert_eq!(retry.as_ref().unwrap().peer, peer(1));
        LossInventoryRetry::record_timeout(&mut retry, &peers[1], expires);
        let fresh = retry.unwrap();
        assert_eq!(fresh.peer, peer(2));
        assert!(fresh.expires > expires);
    }

    #[tokio::test]
    async fn timely_exact_reply_can_take_its_row_after_the_receive_deadline() {
        use catcoms_rt::ManualClock;
        use std::task::{Context, Poll, Waker};

        let deadline = ExactFetchDeadline {
            prepare_by: EXACT_PREPARE_MS,
            ancestry_until: None,
        };
        let receive_by = deadline.receive_by(EXACT_PREPARE_MS - 1_000).unwrap();
        let clock = ManualClock::new(receive_by - 100);
        let replay_until = deadline
            .replay_until(receive_by, clock.monotonic_ms())
            .unwrap();
        let local = Arc::new(tokio::sync::Mutex::new(()));
        let held = local.clone().try_lock_owned().unwrap();
        let mut row_wait = Some(box_replay_row_wait(async move {
            Some(local.lock_owned().await)
        }));
        let mut waiting = std::pin::pin!(admit_replay_row(
            &clock,
            replay_until,
            &mut row_wait,
            std::future::ready(Ok(())),
        ));
        let mut context = Context::from_waker(Waker::noop());
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        clock.advance_ms(200);
        assert!(clock.monotonic_ms() >= receive_by);
        drop(held);
        assert!(matches!(
            waiting.as_mut().poll(&mut context),
            Poll::Ready(Ok(_))
        ));
    }

    #[test]
    fn timely_preparation_leaves_the_exact_request_its_transport_window() {
        use catcoms_rt::ManualClock;

        let deadline = ExactFetchDeadline {
            prepare_by: EXACT_PREPARE_MS,
            ancestry_until: None,
        };
        // The Windows partition needed this much time on the original row
        // before a valid request for the exact offline reply could leave.
        let clock = ManualClock::new(8_748);
        let receive_by = deadline.receive_by(clock.monotonic_ms()).unwrap();
        assert_eq!(receive_by, 8_748 + catcoms_rt::REQUEST_TIMEOUT_MS);
        clock.advance_ms(9_000);
        assert!(clock.monotonic_ms() >= deadline.prepare_by);
        assert_eq!(
            deadline.replay_until(receive_by, clock.monotonic_ms()),
            Some(17_748 + REPLAY_MS),
        );
        // The reply may be timely even though the same entry has no more
        // preparation time for a second attempt.
        assert_eq!(deadline.receive_by(clock.monotonic_ms()), None);
        assert_eq!(deadline.receive_by(EXACT_PREPARE_MS), None);
        assert_eq!(deadline.replay_until(receive_by, receive_by), None);
    }

    #[test]
    fn exact_reply_keeps_the_original_ancestry_and_rejects_late_receive() {
        let deadline = ExactFetchDeadline {
            prepare_by: 15_000,
            ancestry_until: Some(17_000),
        };
        let early_wire = deadline.receive_by(1_000).unwrap();
        assert_eq!(deadline.replay_until(early_wire, 1_000), Some(16_000));
        let late_wire = deadline.receive_by(14_999).unwrap();
        assert_eq!(late_wire, 17_000);
        assert_eq!(deadline.replay_until(late_wire, 16_999), Some(17_000));
        assert_eq!(deadline.replay_until(late_wire, 17_000), None);
    }

    #[tokio::test]
    async fn late_fifo_grant_keeps_a_short_turn_for_paid_capture() {
        use catcoms_rt::ManualClock;
        use std::task::{Context, Poll, Waker};

        let clock = ManualClock::default();
        let local = Arc::new(tokio::sync::Mutex::new(()));
        let held = local.clone().try_lock_owned().unwrap();
        let waiting = local.clone();
        let mut row_wait = Some(box_replay_row_wait(async move {
            Some(waiting.lock_owned().await)
        }));
        let (finish, capture_ready) = tokio::sync::oneshot::channel();
        let mut admission = std::pin::pin!(admit_replay_row(&clock, 1_500, &mut row_wait, async {
            Ok(capture_ready.await.unwrap())
        }));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(admission.as_mut().poll(&mut cx).is_pending());
        let mut competitor = std::pin::pin!(local.lock_owned());
        assert!(competitor.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(490);
        drop(held);
        assert!(admission.as_mut().poll(&mut cx).is_pending());
        assert!(competitor.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(400);
        finish.send(7_u8).unwrap();
        let Poll::Ready(Ok((permit, value))) = admission.as_mut().poll(&mut cx) else {
            panic!("the late FIFO grant must still get time to capture");
        };
        assert_eq!(value, 7);
        assert!(competitor.as_mut().poll(&mut cx).is_pending());
        drop(permit);
        assert!(competitor.as_mut().poll(&mut cx).is_ready());
    }

    #[tokio::test]
    async fn paid_capture_does_not_outlive_its_original_deadline() {
        use catcoms_rt::ManualClock;
        use std::task::{Context, Poll, Waker};

        let clock = ManualClock::default();
        let local = Arc::new(tokio::sync::Mutex::new(()));
        let held = local.clone().try_lock_owned().unwrap();
        let waiting = local.clone();
        let mut row_wait = Some(box_replay_row_wait(async move {
            Some(waiting.lock_owned().await)
        }));
        let (finish, capture_ready) = tokio::sync::oneshot::channel();
        let mut admission = std::pin::pin!(admit_replay_row(&clock, 550, &mut row_wait, async {
            capture_ready.await.unwrap();
            Ok(())
        }));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(admission.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(490);
        drop(held);
        assert!(admission.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(60);
        finish.send(()).unwrap();
        assert!(matches!(
            admission.as_mut().poll(&mut cx),
            Poll::Ready(Err(ReplayAdmissionRefusal::Expired))
        ));
        assert!(
            local.try_lock_owned().is_ok(),
            "expiration releases the permit"
        );
    }

    #[tokio::test]
    async fn paid_capture_can_retry_after_a_short_turn_expires() {
        use catcoms_rt::ManualClock;
        use std::task::{Context, Poll, Waker};

        let clock = ManualClock::default();
        let local = Arc::new(tokio::sync::Mutex::new(()));
        let waiting = local.clone();
        let mut row_wait = Some(box_replay_row_wait(async move {
            Some(waiting.lock_owned().await)
        }));
        {
            let mut admission = std::pin::pin!(admit_replay_row::<()>(
                &clock,
                1_500,
                &mut row_wait,
                std::future::pending(),
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(admission.as_mut().poll(&mut cx).is_pending());
            assert!(local.clone().try_lock_owned().is_err());
            clock.advance_ms(500);
            assert!(matches!(
                admission.as_mut().poll(&mut cx),
                Poll::Ready(Err(ReplayAdmissionRefusal::CaptureTurnElapsed))
            ));
        }
        assert!(row_wait.is_none(), "the prior waiter received its grant");
        assert!(
            local.try_lock_owned().is_ok(),
            "the paid turn released its row"
        );
    }

    #[tokio::test]
    async fn startup_subscriptions_resume_on_release_or_one_request_window() {
        use catcoms_rt::ManualClock;
        use std::task::Poll;

        for release in [true, false] {
            let clock = ManualClock::default();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let mut wait = std::pin::pin!(initial_turn(receiver, &clock));
            std::future::poll_fn(|cx| {
                assert!(wait.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
            if release {
                drop(sender);
            } else {
                clock.advance_ms(REQUEST.as_millis() as u64);
            }
            std::future::poll_fn(|cx| {
                assert!(wait.as_mut().poll(cx).is_ready());
                Poll::Ready(())
            })
            .await;
        }
    }

    #[test]
    fn catalogue_yields_to_a_short_batch_but_not_to_continuous_inventory() {
        let mut catalogue = MaintenanceDeferral::default();
        for tick in 0..8 {
            assert!(catalogue.defer_catalogue(tick * 500, true));
        }
        assert!(!catalogue.defer_catalogue(4000, true));
        assert!(!catalogue.admit_catalogue(true, true, true));
        assert!(
            !catalogue.defer_catalogue(4100, true),
            "loss won, debt survives"
        );
        assert!(catalogue.admit_catalogue(true, false, true));
        assert!(catalogue.defer_catalogue(4500, true));
        assert!(!catalogue.defer_catalogue(4500 + RESCAN_MS, true));
        assert!(!catalogue.admit_catalogue(true, false, false));
        assert!(catalogue.defer_catalogue(5000 + RESCAN_MS, true));
        assert!(!catalogue.defer_catalogue(5500 + RESCAN_MS, false));
    }

    #[test]
    fn due_review_retains_priority_when_inventory_slot_is_busy() {
        let mut review = ReviewPollSchedule::new(100);
        for now in [100, 600, 1100] {
            assert!(review.deferral.defer(now, true));
        }
        assert!(!review.deferral.defer(1600, true));
        assert_eq!(review.start_if_free(1600, false, false), None);
        assert!(!review.deferral.defer(2100, true));
        assert_eq!(review.start_if_free(2100, false, true), Some(false));
        assert!(review.deferral.defer(2600, true));

        // Time exhaustion also survives an owed ordinary discovery.
        let due = 2600 + 2 * REVIEW_POLL_MS;
        assert!(!review.deferral.defer(due, true));
        assert_eq!(review.start_if_free(due, true, true), None);
        review.owe_ordinary = false;
        assert!(!review.deferral.defer(due + 500, true));
        assert_eq!(review.start_if_free(due + 500, false, true), Some(false));
    }

    #[test]
    fn ready_history_only_defers_maintenance_for_a_bounded_run() {
        let mut maintenance = MaintenanceDeferral::default();
        for now in [100, 600, 1100] {
            assert!(maintenance.defer(now, true));
        }
        assert!(!maintenance.defer(1600, true));
        assert!(!maintenance.defer(1700, true));
        maintenance = MaintenanceDeferral::default(); // admitted
        assert!(maintenance.defer(2100, true));
        assert!(!maintenance.defer(2100 + 2 * REVIEW_POLL_MS, true));
        assert!(!maintenance.defer(15000, true));
        maintenance = MaintenanceDeferral::default(); // admitted
        assert!(maintenance.defer(15000, true));
        assert!(!maintenance.defer(15500, false));
        assert!(!maintenance.defer(30000, true));
    }

    #[test]
    fn due_maintenance_waits_for_the_active_exact_turn_and_its_paid_replay() {
        let mut schedule = ReviewPollSchedule::new(1);
        let catalogue_due = 1;
        let now = 35_000;
        // Catalogue and review stay due when an exact exchange owns
        // the next turn, including when it has yielded a paid replay.
        for (active, replay) in [(true, false), (false, true)] {
            let available = may_start_history_maintenance(active, replay);
            assert!(!(available && catalogue_due <= now));
            assert_eq!(available.then(|| schedule.start(now, true)).flatten(), None);
            assert_eq!(schedule.due, 1);
            assert!(!schedule.owe_ordinary);
        }
        let available = may_start_history_maintenance(false, false);
        assert!(available && catalogue_due <= now);
        assert_eq!(
            available.then(|| schedule.start(now, true)).flatten(),
            Some(true)
        );
        assert!(schedule.owe_ordinary);
    }

    #[test]
    fn slow_review_turns_leave_a_turn_for_due_ordinary_discovery() {
        let mut schedule = ReviewPollSchedule::new(1);
        assert_eq!(schedule.start(1, true), Some(false));
        schedule.finish(10_000);
        assert_eq!(schedule.start(14_999, false), None);
        assert_eq!(schedule.start(15_000, true), None);
        schedule.owe_ordinary = false;
        assert_eq!(schedule.start(15_000, true), Some(false));
        schedule.finish(35_000);
        assert_eq!(schedule.start(40_000, false), Some(true));
    }

    #[test]
    fn approval_sweep_completes_only_covered_or_duplicate_bodies() {
        use NativeTextReviewApprovalStatus::{Covered, Duplicate, WaitingForReplyParent};
        let mut sweep = ApprovalSweep::default();
        let first = ReviewStreamEntryId::from_bytes_data([1; 32]).unwrap();
        let deferred = ReviewStreamEntryId::from_bytes_data([2; 32]).unwrap();
        let duplicate = ReviewStreamEntryId::from_bytes_data([3; 32]).unwrap();
        let action = ActionId::from_bytes([9; 32]);
        assert_eq!(sweep.selected(first, Covered(action)), Some(action));
        assert_eq!(
            sweep.selected(deferred, WaitingForReplyParent(action)),
            None
        );
        assert_eq!(sweep.selected(duplicate, Duplicate(action)), Some(action));
        assert_eq!(sweep.selected(duplicate, Duplicate(action)), None);
        assert!(sweep.completed.contains(&first));
        assert!(sweep.completed.contains(&duplicate));
        assert!(!sweep.completed.contains(&deferred));
        for id in 4..=APPROVAL_COMPLETIONS as u8 + 1 {
            let entry = ReviewStreamEntryId::from_bytes_data([id; 32]).unwrap();
            assert_eq!(sweep.selected(entry, Duplicate(action)), Some(action));
        }
        assert_eq!(sweep.completed.len(), APPROVAL_COMPLETIONS);
        assert_eq!(sweep.selected(deferred, Duplicate(action)), None);
        assert_eq!(sweep.selected(deferred, Covered(action)), Some(action));
        assert!(sweep.completed.contains(&first));
    }

    #[test]
    fn ready_exact_history_has_bounded_preference_over_inventory() {
        use HistoryTurn::{Discovery, Exact};
        let mut consecutive = 0;
        let mut queued = VecDeque::from([
            ("sleeping", None),
            ("D1", Some(Discovery)),
            ("A", Some(Exact)),
            ("B", Some(Exact)),
            ("D2", Some(Discovery)),
        ]);
        for expected in ["A", "B", "D1", "A", "B", "D2"] {
            let (index, kind) =
                select_due_turn(queued.iter().map(|(_, turn)| *turn), &mut consecutive)
                    .expect("one ready history sweep");
            let selected = queued.remove(index).expect("index in queue");
            assert_eq!(selected.1, Some(kind));
            assert_eq!(selected.0, expected);
            queued.push_back(selected);
        }
        assert_eq!(consecutive, 0);
        assert_eq!(
            select_due_turn([None, Some(Exact)].into_iter(), &mut consecutive),
            Some((1, Exact))
        );
        assert_eq!(consecutive, 0);
        assert_eq!(
            select_due_turn([None, Some(Discovery)].into_iter(), &mut consecutive),
            Some((1, Discovery))
        );
        assert_eq!(select_due_turn([None].into_iter(), &mut consecutive), None);
    }

    #[test]
    fn ready_paid_history_resume_overtakes_only_one_exact_turn() {
        use HistoryTurn::{Discovery, Exact};
        let turns = [Some(Exact), Some(Discovery), Some(Exact)];
        let mut consecutive = 0;
        let mut owe_exact = false;
        let (index, kind) = select_due_turn(turns.into_iter(), &mut consecutive).unwrap();
        assert_eq!(kind, Exact);
        assert_eq!(
            prefer_paid_archive_resume(index, Some(2), &mut owe_exact),
            2
        );
        assert!(owe_exact);
        let (index, kind) = select_due_turn(turns.into_iter(), &mut consecutive).unwrap();
        assert_eq!(kind, Exact);
        assert_eq!(
            prefer_paid_archive_resume(index, Some(2), &mut owe_exact),
            0
        );
        assert!(!owe_exact);
        assert_eq!(
            select_due_turn(turns.into_iter(), &mut consecutive),
            Some((1, Discovery))
        );
        assert_eq!(prefer_paid_archive_resume(0, None, &mut owe_exact), 0);
        assert_eq!(prefer_paid_archive_resume(0, Some(0), &mut owe_exact), 0);
        assert!(!owe_exact);
    }

    #[test]
    fn history_retains_a_later_ancestor_stage_only_on_its_original_walk() {
        use catcoms_rt::ManualClock;

        let clock = ManualClock::new(7_000);
        let page = Arc::new(());
        let original_page = Arc::downgrade(&page);
        let replacement_page = Arc::new(());
        let entry = 3;
        let delete = ActionId::from_bytes([1; 32]);
        let edit = ActionId::from_bytes([2; 32]);
        let delete_deadline = 15_000;
        let edit_deadline = 22_000;
        let retained = Some((&original_page, entry));
        assert!(may_suspend_original(
            retained,
            &page,
            entry,
            edit,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));
        assert!(!may_suspend_original(
            retained,
            &replacement_page,
            entry,
            edit,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));
        assert!(!may_suspend_original(
            retained,
            &page,
            entry + 1,
            edit,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));
        assert!(!may_suspend_original(
            retained,
            &page,
            entry,
            delete,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));

        clock.advance_ms(9_000);
        assert!(!may_suspend_original(
            retained,
            &page,
            entry,
            delete,
            delete,
            delete_deadline,
            clock.monotonic_ms()
        ));
        assert!(may_suspend_original(
            retained,
            &page,
            entry,
            edit,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));
        clock.advance_ms(6_000);
        assert!(!may_suspend_original(
            retained,
            &page,
            entry,
            edit,
            edit,
            edit_deadline,
            clock.monotonic_ms()
        ));
    }
}
