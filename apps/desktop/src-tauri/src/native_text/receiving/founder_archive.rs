//! Automatic ordinary archive fetches for the original founder receiver.
//! Inventory and exact archive requests alternate on an existing slot
//! independent of live ancestry. One local checked turn borrows the
//! original receiver and then yields to live frames.
//!
//! A holder's own posts are not in its received archive. Once it has served
//! an archive page, the same holder is asked for its own outbox as well. That
//! list is read in short slices, newest posts first, so that one long outbox
//! delays neither its newest post nor the other holders.
//!
//! The copy requests of `copy_receipts` use that slot too, and one silent
//! member can hold it for ten seconds. A request here therefore waits in line
//! for it. If it still gets no turn, no holder was asked, and everything that
//! led to the request is kept for another try.
use super::*;
use crate::native_text::copy_receipts::{Copies, Probe};
use catcoms_app::store::{
    NativeTextFounderArchiveContinuation, NativeTextFounderArchiveInventoryReply,
    NativeTextFounderArchivePage, NativeTextFounderArchivePeer,
    NativeTextFounderDependencyResponse,
};
use std::collections::VecDeque;
use tokio::task::JoinSet;

// How long one archive turn may hold its place while it captures the row.
const ROW_CAPTURE_WINDOW: Duration = Duration::from_millis(25);
const TURN_MS: u64 = 1_000;
const RETRY_MS: u64 = 5_000;
const MAX_QUIET_MS: u64 = 60_000;
const REPLY_LOCAL_MS: u64 = 15_000;
// The driver retires an abandoned request after its own limit, so a request
// that waits a little longer than that is next.
const SLOT_WAIT_MS: u64 = catcoms_rt::REQUEST_TIMEOUT_MS + TURN_MS;
const WALK_MS: u64 =
    DEPENDENCIES_PER_FRAME as u64 * catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS;
// A holder's cursor expires after five idle minutes. A full roster must
// leave enough turns to advance current cursors before opening new ones.
const OPEN_SWEEPS: usize = 2;
const PAGE_MS: u64 = 90_000;
// Start this clock at checked open. The provider installed the cursor
// before its ten-second wire window and our 15-second reply window. The
// request that uses the cursor may still have to wait for the slot.
const CURSOR_USE_MS: u64 = 270_000 - SLOT_WAIT_MS;
const REFRESH_LEAD_MS: u64 =
    PAGE_MS + SLOT_WAIT_MS + catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS + 5 * TURN_MS;
const MAX_PAGES: usize = catcoms_app::store::NativeTextJoinedArchivedActions::MAX_INVENTORY_PAGES;
// A save or a restart can keep the holder's outbox busy for a moment.
const OWN_RETRIES: u8 = 3;
// An own outbox can be very long, or claim to be. After this many pages it
// gives its open sweep to the next holder and continues after a short rest.
const OWN_SLICE_PAGES: usize = 8;
const OWN_PAGE_SPAN: u64 = catcoms_sync::owner_v2::V2_MEMBER_HISTORY_PAGE_SPAN as u64;
// The newest posts are the likeliest to be missing, so look at the last few
// pages of an own outbox before the walk through all of it.
const NEWEST_PAGES: u64 = 3;
// Every slice opens with one page that proves the current end. It must also
// have room for the walk, or constant new posts could hold the walk still.
const _: () = assert!(1 + (NEWEST_PAGES as usize) < OWN_SLICE_PAGES);
// One turn may pass several entries that are already saved. This stops it
// early on a slow disk, so the receiver's other work is not kept waiting.
const PASS_MS: u64 = 500;

// The type parameters let the schedule tests use a plain holder and cursor.
struct Peer<H = NativeTextFounderArchivePeer, C = NativeTextFounderArchiveContinuation> {
    holder: H,
    continuation: Option<C>,
    cursor_due: u64,
    // Pages opened in this sweep. Short retries and the rests between the
    // slices of an own outbox keep the count, so none of them buys more pages.
    pages: usize,
    lists: Lists,
    due: u64,
    quiet_delay: u64,
}

// Match the per-peer metadata reserved by App's founder Discovery provider.
const _: () = assert!(
    std::mem::size_of::<Peer>() + 2 * std::mem::size_of::<NativeTextFounderArchivePeer>() <= 256
);

// Both lists use the same number of possible starts in a page.
const _: () = assert!(
    catcoms_sync::owner_v2::V2_MEMBER_HISTORY_PAGE_SPAN
        == catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE
);

/// What an own-outbox request is for. It changes only when a page is finished
/// or the sweep restarts, so a repeated request keeps its purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnStep {
    /// The first page of a slice, which proves where the outbox ends now.
    Opening,
    /// One of the newest pages. They are read in outbox order, so a post still
    /// comes before its own edit or delete.
    Newest,
    /// The walk through the whole outbox. Only this covers every entry.
    Walking,
}

/// What follows a finished own-outbox page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnNext {
    /// Another page of this slice, starting at this position.
    Window(u64),
    /// The slice is used up. The walk goes on after a short rest.
    Rest,
    Finished,
}

/// Which of one holder's two lists its sweep reads, and where the walk through
/// its own outbox continues.
struct Lists {
    // This sweep reads the holder's own outbox instead of its archive.
    own_outbox: bool,
    // The own outbox has had its first turn on this connection. A turn that a
    // full archive took away is owed again.
    own_tried: bool,
    // A lost post moved the own outbox forward. Only a completed archive sweep
    // allows the next one.
    own_hurried: bool,
    // A page of the own outbox ran out of local time before its last entry.
    own_cut: bool,
    // Own-outbox attempts that failed since one last ended normally, or since
    // the walk last moved on.
    own_failures: u8,
    own_step: OwnStep,
    // The walk has offered every position below this one. The holder keeps
    // nothing for it, so it stays usable for as long as this `Peer` does. A new
    // connection or a changed governing head replaces that.
    own_resume: u64,
    // This sweep has already looked at the newest posts up to this position.
    own_newest: u64,
    // One start for the archive's pages and one for the own outbox's.
    first_entry: [usize; 2],
}

// Both lists need the same contact approval, so ask for the own outbox only
// after an archive page was served. A busy outbox gets a few short retries. A
// holder that used them all gets one attempt each round until it answers.
fn own_outbox_follows(own_outbox: bool, served_pages: usize, failures: u8) -> bool {
    if own_outbox {
        (1..=OWN_RETRIES).contains(&failures)
    } else {
        served_pages > 0
    }
}

impl Lists {
    fn new() -> Self {
        Self {
            own_outbox: false,
            own_tried: false,
            own_hurried: false,
            own_cut: false,
            own_failures: 0,
            own_step: OwnStep::Opening,
            own_resume: 0,
            own_newest: 0,
            first_entry: [0; 2],
        }
    }

    /// Whether the next page only proves the end of the outbox. The walk has
    /// already offered the entries at its beginning.
    fn opens_known_entries(&self) -> bool {
        self.own_outbox && self.own_step == OwnStep::Opening && self.own_resume > 0
    }

    fn first_entry(&self) -> usize {
        self.first_entry[usize::from(self.own_outbox)]
    }

    fn rotate_first_entry(&mut self) {
        let first = &mut self.first_entry[usize::from(self.own_outbox)];
        if self.own_outbox && !std::mem::take(&mut self.own_cut) {
            // Outbox order puts a post before its own edits and deletes,
            // which cannot be selected without it.
            *first = 0;
            return;
        }
        // If a page used its local budget, start at a different entry on
        // the next sweep so the entries it missed can get a turn.
        *first = (*first + 1) % catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE;
    }

    /// Record an archive page whose entries all had their turn. Returns
    /// whether this sweep ends here.
    fn finish_archive_page(&mut self, pages: usize, more: bool, paused: bool) -> bool {
        let finished = !more || pages >= MAX_PAGES;
        if finished {
            self.rotate_first_entry();
            self.own_hurried = false;
        }
        // One served archive page proves the holder's approval. Its own posts
        // must not wait behind a long archive on a short connection. During a
        // full-archive pause they could not be saved, so the archive goes on.
        finished || (!self.own_tried && !paused)
    }

    /// A live frame from this resting holder was lost. Its archive never lists
    /// its own posts, so let the own outbox follow the next archive page again.
    /// Only one such turn fits between two completed archive sweeps, or
    /// repeated losses could hold the archive at its first page.
    fn hurry_own(&mut self) {
        // An own-outbox sweep that comes next reads the newest posts anyway.
        if self.own_tried && !self.own_outbox && !self.own_hurried {
            self.own_tried = false;
            self.own_hurried = true;
        }
    }

    /// The open page ran out of local time. Returns whether a full archive
    /// kept an own-outbox entry of it from being saved, either one that still
    /// waited or the one being fetched. Such a page is read again in full.
    fn expire_page(&mut self, waiting: bool, fetching: bool, paused: bool) -> bool {
        if !self.own_outbox {
            return false;
        }
        if paused && (waiting || fetching) {
            return true;
        }
        self.own_cut |= waiting;
        false
    }

    /// Record an own-outbox page whose entries all had their turn, and choose
    /// what follows. The span is the page's first position, the position after
    /// it, and the end that the holder proved with it. The holder chooses that
    /// end, so the page limits hold whatever it claims.
    fn finish_own_page(
        &mut self,
        pages: usize,
        (_, next, end): (u64, u64, u64),
        unsaved: bool,
    ) -> OwnNext {
        if unsaved {
            // A full archive kept an entry from being fetched. Keep the
            // position, so the same page is read again after the pause.
            self.own_tried = false;
            return OwnNext::Finished;
        }
        match self.own_step {
            OwnStep::Opening => {
                if self.own_resume == 0 {
                    self.own_resume = next;
                } else if end < self.own_resume {
                    // This is no longer the outbox that the walk began in.
                    (self.own_resume, self.own_newest) = (0, 0);
                }
                let newest = end
                    .saturating_sub(NEWEST_PAGES * OWN_PAGE_SPAN)
                    .max(self.own_newest);
                if newest > self.own_resume && newest < end {
                    self.own_newest = newest;
                    self.own_step = OwnStep::Newest;
                } else {
                    // The walk itself reaches the newest posts next.
                    self.own_step = OwnStep::Walking;
                }
            }
            OwnStep::Newest => {
                self.own_newest = next;
                if next >= end {
                    self.own_step = OwnStep::Walking;
                }
            }
            OwnStep::Walking => {
                self.own_resume = next;
                self.own_failures = 0;
            }
        }
        let start = match self.own_step {
            OwnStep::Newest => self.own_newest,
            OwnStep::Opening | OwnStep::Walking => self.own_resume,
        };
        let complete = start >= end;
        if complete || pages >= MAX_PAGES {
            self.rotate_first_entry();
            if complete {
                // Start over next time, so an entry that failed gets a turn.
                self.own_resume = 0;
            }
            return OwnNext::Finished;
        }
        if pages.is_multiple_of(OWN_SLICE_PAGES) {
            OwnNext::Rest
        } else {
            OwnNext::Window(start)
        }
    }

    /// A full archive has no room for anything an own outbox offers. Owe the
    /// holder that turn and keep the position of its walk.
    fn set_own_aside(&mut self) {
        self.own_outbox = false;
        self.own_tried = false;
    }

    /// Choose the list for this holder's next sweep. Returns whether that is
    /// its own outbox.
    fn end_sweep(&mut self, served_pages: usize, failed: bool, paused: bool) -> bool {
        if self.own_outbox {
            self.own_failures = if failed {
                self.own_failures.saturating_add(1)
            } else {
                0
            };
            if self.own_failures > OWN_RETRIES {
                // Do not repeat a position that this holder keeps refusing.
                self.own_resume = 0;
            }
        } else {
            // Each own-outbox sweep looks at the newest pages again.
            self.own_newest = 0;
        }
        self.own_outbox = own_outbox_follows(self.own_outbox, served_pages, self.own_failures);
        if self.own_outbox && paused {
            self.set_own_aside();
        }
        self.own_tried |= self.own_outbox;
        self.own_outbox
    }
}

// A new connection starts with no penalty. A long-lived holder that declines
// or offers only known history needs progressively fewer probes. A live frame
// lost during the sweep may be newer than its pages, so it lifts the penalty.
fn next_quiet_delay(previous: u64, lost_live: bool) -> u64 {
    if lost_live {
        return RETRY_MS;
    }
    previous.saturating_mul(2).clamp(RETRY_MS, MAX_QUIET_MS)
}

/// The wait and the next quiet delay after a sweep ends. An unnamed loss buys
/// one early sweep and leaves the back-off as it is. It may concern another
/// holder, and a lasting stream of them would otherwise keep an idle holder at
/// the shortest delay.
fn rest_after_sweep(previous: u64, lost_live: bool, unnamed_loss: bool) -> (u64, u64) {
    let quiet_delay = next_quiet_delay(previous, lost_live);
    let wait = if unnamed_loss { RETRY_MS } else { quiet_delay };
    (wait, quiet_delay)
}

/// When a resting holder is asked again after a loss, and its quiet delay.
/// Only a loss that named this holder lifts the back-off.
fn bring_forward((due, quiet_delay): (u64, u64), named: bool, now: u64) -> (u64, u64) {
    (
        due.min(now.saturating_add(RETRY_MS)),
        if named { 0 } else { quiet_delay },
    )
}

/// Publishers that lost a live frame while their own sweep was running. The
/// pages may already be past that message, so one more sweep must follow
/// soon. Only a holder with a sweep in progress can enter, so this never
/// grows beyond the current candidate roster.
#[derive(Default)]
struct LostDuringSweep(Vec<catcoms_rt::PeerId>);

impl LostDuringSweep {
    fn note(&mut self, publisher: catcoms_rt::PeerId) {
        if !self.0.contains(&publisher) {
            self.0.push(publisher);
        }
    }

    /// Settle this holder's hint, reporting whether there was one.
    fn take(&mut self, holder: catcoms_rt::PeerId) -> bool {
        let before = self.0.len();
        self.0.retain(|peer| *peer != holder);
        self.0.len() != before
    }
}

impl<H, C> Peer<H, C> {
    fn new(holder: H) -> Self {
        Self {
            holder,
            continuation: None,
            cursor_due: 0,
            pages: 0,
            lists: Lists::new(),
            due: 0,
            quiet_delay: 0,
        }
    }

    /// Whether a sweep of this holder is under way. Between the slices of its
    /// own outbox a holder keeps no continuation, but its sweep goes on.
    fn is_sweeping(&self) -> bool {
        self.continuation.is_some() || (self.lists.own_outbox && self.pages > 0)
    }

    /// Bring this holder forward after a loss, if it rests. Returns whether its
    /// sweep is still under way. Only a loss that named it chooses its list.
    fn sweep_sooner(&mut self, named: bool, now: u64) -> bool {
        if self.is_sweeping() {
            return true;
        }
        (self.due, self.quiet_delay) = bring_forward((self.due, self.quiet_delay), named, now);
        if named {
            self.lists.hurry_own();
        }
        false
    }

    /// Give up the open sweep and ask again after a short rest. An own outbox
    /// goes on from its saved position and so keeps its page count.
    fn restart(&mut self, now: u64) {
        self.continuation = None;
        self.cursor_due = 0;
        self.lists.own_step = OwnStep::Opening;
        if !self.lists.own_outbox {
            self.pages = 0;
        }
        self.due = now.saturating_add(RETRY_MS);
    }

    /// Act on a finished own-outbox page. Returns whether its sweep ended.
    fn follow_own(
        &mut self,
        next: OwnNext,
        (now, cursor_due): (u64, u64),
        window: impl FnOnce(u64) -> Option<C>,
    ) -> bool {
        match next {
            OwnNext::Window(start) => {
                self.continuation = window(start);
                self.cursor_due = cursor_due;
                self.continuation.is_none()
            }
            OwnNext::Rest => {
                self.restart(now);
                false
            }
            OwnNext::Finished => true,
        }
    }

    /// Choose this holder's next sweep after one ended. `take_losses` settles
    /// its named and unnamed loss hints, and runs only before a rest.
    fn end_sweep(
        &mut self,
        now: u64,
        (failed, paused): (bool, bool),
        take_losses: impl FnOnce() -> (bool, bool),
    ) {
        let was_own = self.lists.own_outbox;
        if self.lists.end_sweep(self.pages, failed, paused) {
            // Keep any loss hint. The own outbox cannot cover a lost message
            // that this holder only forwarded.
            if !was_own {
                self.pages = 0;
            }
            self.restart(now);
            return;
        }
        self.restart(now);
        let (lost_live, unnamed_loss) = take_losses();
        let (wait, quiet_delay) = rest_after_sweep(self.quiet_delay, lost_live, unnamed_loss);
        self.quiet_delay = quiet_delay;
        self.due = now.saturating_add(wait);
    }
}

/// Choose the holder that gets the next page request. A full archive could
/// save nothing from an own outbox, so those sweeps give up their places for
/// as long as it lasts. Archive pages go on, because they confirm copies.
fn choose_holder<H, C>(peers: &mut VecDeque<Peer<H, C>>, now: u64, paused: bool) -> Option<usize> {
    for peer in peers.iter_mut() {
        let set_aside = paused && peer.lists.own_outbox;
        if set_aside {
            peer.lists.set_own_aside();
        }
        if set_aside || (peer.continuation.is_some() && now >= peer.cursor_due) {
            peer.restart(now);
        }
    }
    next_inventory(
        now,
        peers.iter().map(|peer| {
            (
                peer.continuation.as_ref().map(|_| peer.cursor_due),
                peer.due <= now,
            )
        }),
    )
}

/// Whether this turn may check one more entry of its page. Each check takes
/// the row again, so a live message waits for at most one of them.
fn may_pass_more(started: u64, now: u64, live_waiting: bool) -> bool {
    !live_waiting && now.saturating_sub(started) < PASS_MS
}

fn archive_paused(local: &server_table::NativeMemberWork) -> bool {
    local
        .archive_full_wait(SystemClock.monotonic_ms())
        .is_some()
}

/// The page's next entry, and how long this device may keep trying to ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    next: usize,
    retry_until: u64,
}

impl Entry {
    fn at(next: usize) -> Self {
        Self {
            next,
            retry_until: local_deadline(),
        }
    }

    /// The entry after a walk ended, while the page stood at `waiting` during
    /// that walk. The next entry's window starts only now. One that was put back
    /// to be asked for again keeps its first window. With a new one for each try
    /// it could use up the page's whole time.
    fn after_walk(self, waiting: Option<usize>) -> Self {
        if Some(self.next) == waiting {
            Self::at(self.next)
        } else {
            self
        }
    }
}

struct Page {
    peer: Peer,
    checked: NativeTextFounderArchivePage,
    entry: Entry,
    // A full archive kept an own-outbox entry of this page from being saved.
    unsaved: bool,
    finish_by: u64,
    cursor_due: u64,
}

impl Page {
    fn action(&self) -> Option<ActionId> {
        let actions = self.checked.actions();
        let (first, next) = (self.peer.lists.first_entry(), self.entry.next);
        (next < actions.len()).then(|| actions[(first + next) % actions.len()])
    }

    /// Move past the entries that a full archive could not save.
    fn skip_unsaveable(&mut self, channel: u128, local: &server_table::NativeMemberWork) {
        let paused = archive_paused(local);
        let own_outbox = self.peer.lists.own_outbox;
        let holder = self.peer.holder.admission();
        while self.action().is_some_and(|action| {
            !may_fetch(paused, own_outbox, || {
                local.copies.wanted(channel, action, holder)
            })
        }) {
            self.unsaved |= own_outbox;
            self.entry.next += 1;
        }
    }

    /// Ask for the entry of the running walk once more when that walk ends.
    /// If it was saved after all, this costs one local check. The walk goes on
    /// for another turn at least, so `Entry::after_walk` then sees the page at
    /// this entry and gives it a fresh window.
    fn offer_again(&mut self) {
        self.entry.next = self.entry.next.saturating_sub(1);
    }
}

/// An edit can expire while its missing parent is fetched and saved. Without a
/// second offer in this page it would wait for another sweep. Every repeat
/// needs a newly written record, so a refused entry cannot keep the page.
fn may_offer_again(child_waits: bool, new_record: bool, offered_again: bool) -> bool {
    child_waits && new_record && !offered_again
}

/// Whether an offered entry may get a turn. While the archive is full, only a
/// holder's archive offer can still be useful: it can confirm that the holder
/// keeps a copy of this device's own message, which saves nothing here.
fn may_fetch(paused: bool, own_outbox: bool, wanted: impl FnOnce() -> bool) -> bool {
    !paused || (!own_outbox && wanted())
}

struct Reply {
    peer: Peer,
    wire: NativeTextFounderArchiveInventoryReply,
}

struct Walk<R = NativeTextFounderDependencyResponse> {
    /// The page entry that this walk began with.
    entry: Entry,
    copy: Option<Probe>,
    replies: Vec<R>,
    /// The verified message on top of `replies` that a busy archive refused.
    unsaved: Option<ActionId>,
    wire: JoinSet<Result<R, ExchangeMiss>>,
    remaining: usize,
    deadline: u64,
    // The page already has this walk's entry as its next one again.
    offered_again: bool,
}

/// Put a verified reply back when only a busy archive kept it from being saved.
/// Its next turn saves it before the child that waits below it, without asking
/// the holder again. The reply's own window and the walk's deadline still end
/// the wait. Returns the message that is still owed to the archive.
fn keep_unsaved<T>(
    replies: &mut Vec<T>,
    response: T,
    current: bool,
    receipt: &NativeTextFounderReceived,
) -> Option<ActionId> {
    if !receipt.archive_busy || !current {
        return None;
    }
    replies.push(response);
    Some(receipt.action)
}

/// How long a request may wait in line for the slot. A waiting child also needs
/// its parent before it expires, so leave room for the answer.
fn slot_wait(left: Duration, for_a_child: bool) -> Duration {
    let answer = if for_a_child {
        catcoms_rt::REQUEST_TIMEOUT
    } else {
        Duration::ZERO
    };
    left.saturating_sub(answer)
        .min(Duration::from_millis(SLOT_WAIT_MS))
}

/// What a walk does after its request found this device busy.
enum NotAsked<W> {
    /// The verified child asks for its parent again.
    SameParent(W),
    /// The page visits the same entry again, inside that entry's first window.
    SameEntry(Entry),
}

impl<R> Walk<R> {
    /// The last request never left this device. Spend nothing on it: not the
    /// entry, not a verified child, not a dependency credit and not the copy
    /// probe. The entry's window and the walk's deadline still end the tries.
    ///
    /// `child_left` is what remains of the time in which the waiting child may
    /// be used. If its parent could arrive too late for it, the entry starts
    /// again and fetches both.
    fn not_asked(mut self, copies: &Copies, child_left: Option<Duration>) -> NotAsked<Self> {
        if let Some(probe) = self.copy.take() {
            copies.give_back(probe);
        }
        if child_left.is_none_or(|left| slot_wait(left, true).is_zero()) {
            return NotAsked::SameEntry(self.entry);
        }
        self.remaining += 1;
        NotAsked::SameParent(self)
    }
}

impl Walk {
    fn new(
        exchange: NativeTextFounderDependencyExchange,
        entry: Entry,
        copy: Option<Probe>,
        page_deadline: u64,
    ) -> Self {
        let mut walk = Self {
            entry,
            copy,
            replies: Vec::with_capacity(DEPENDENCIES_PER_FRAME),
            unsaved: None,
            wire: JoinSet::new(),
            remaining: DEPENDENCIES_PER_FRAME,
            deadline: page_deadline.min(SystemClock.monotonic_ms().saturating_add(WALK_MS)),
            offered_again: false,
        };
        walk.request(exchange);
        walk
    }

    /// What remains of the first window to end among the waiting children.
    fn child_left(&self) -> Option<Duration> {
        let deadlines = self.replies.iter();
        let until = deadlines.filter_map(|reply| reply.archive_deadline_ms());
        Some(time_left(&SystemClock, until.min()?))
    }

    fn request(&mut self, mut exchange: NativeTextFounderDependencyExchange) {
        self.remaining -= 1;
        let deadline = self.deadline;
        let walk_left = time_left(&SystemClock, deadline);
        let slot_limit = match self.child_left() {
            Some(left) => slot_wait(left.min(walk_left), true),
            None => slot_wait(walk_left, false),
        };
        self.wire.spawn(async move {
            wait_for_slot(&SystemClock, slot_limit, exchange.admit()).await?;
            let answer_limit = time_left(&SystemClock, deadline).min(catcoms_rt::REQUEST_TIMEOUT);
            let mut reply = tokio::select! {
                result = exchange.receive() => result?,
                _ = SystemClock.sleep(answer_limit) => {
                    return Err(ExchangeMiss::Unanswered);
                }
            };
            reply.limit_archive_window(deadline);
            Ok(reply)
        });
    }
}

/// One inventory request on its way, with the loss hints that it took.
struct InventoryTurn {
    peer: Peer,
    hints: TakenHints,
    answer: Result<NativeTextFounderArchiveInventoryReply, ExchangeMiss>,
}

/// Which loss hints a first page took from its holder: a named and an unnamed one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TakenHints {
    named: bool,
    unnamed: bool,
}

#[derive(Default)]
pub(super) struct Recovery {
    // A live frame can interrupt a queued archive read. The receiver loop drains it
    // immediately after this turn, before sleeping or starting another operation.
    pending_live: Option<NativeChatMemberGossipEvent>,
    yielded_to_live: bool,
    peers: VecDeque<Peer>,
    active: Option<Page>,
    reply: Option<Reply>,
    walk: Option<Walk>,
    inventory: JoinSet<InventoryTurn>,
    // The single inventory task above owns its Peer until it returns.
    requesting: Option<catcoms_rt::PeerId>,
    lost_during_sweep: LostDuringSweep,
    // Holders whose sweep was running when an unnamed loss was answered.
    unnamed_during_sweep: LostDuringSweep,
    unnamed_loss: UnnamedLoss,
    due: u64,
}

impl Recovery {
    /// A lost live frame justifies a sooner sweep from that holder. Coalesce
    /// repeated hints behind the ordinary retry delay and retain active pages.
    /// A holder whose sweep is running keeps the hint until that sweep ends.
    pub(super) fn note_loss(&mut self, publisher: Option<catcoms_rt::PeerId>, now: u64) {
        let Some(publisher) = publisher else {
            self.unnamed_loss.note();
            return;
        };
        if self.sweep_sooner(publisher, true, now) {
            self.lost_during_sweep.note(publisher);
        }
    }

    /// Bring a resting holder forward. Returns whether a sweep of it is still
    /// running, so that the caller can remember the loss until that one ends.
    fn sweep_sooner(&mut self, holder: catcoms_rt::PeerId, named: bool, now: u64) -> bool {
        let is_holder = |peer: &Peer| peer.holder.peer() == holder;
        let mut sweeping = self.requesting == Some(holder)
            || self.reply.as_ref().is_some_and(|r| is_holder(&r.peer))
            || self.active.as_ref().is_some_and(|p| is_holder(&p.peer));
        for peer in self.peers.iter_mut().filter(|peer| is_holder(peer)) {
            sweeping |= peer.sweep_sooner(named, now);
        }
        sweeping
    }

    /// A loss without a publisher may be missing from any current holder's
    /// last sweep, so each gets one early sweep. At most one such round runs
    /// per interval, and it does not restart anybody's back-off.
    fn answer_unnamed_loss(&mut self, now: u64) {
        if !self.unnamed_loss.take_due(now) {
            return;
        }
        let holders: Vec<_> = self
            .requesting
            .into_iter()
            .chain(self.reply.iter().map(|reply| reply.peer.holder.peer()))
            .chain(self.active.iter().map(|page| page.peer.holder.peer()))
            .chain(self.peers.iter().map(|peer| peer.holder.peer()))
            .collect();
        for holder in holders {
            if self.sweep_sooner(holder, false, now) {
                self.unnamed_during_sweep.note(holder);
            }
        }
    }

    /// A first archive page covers every loss noted before it. Later hints
    /// belong to the sweep that it starts and to the own outbox read after it.
    fn take_hints(&mut self, holder: catcoms_rt::PeerId) -> TakenHints {
        TakenHints {
            named: self.lost_during_sweep.take(holder),
            unnamed: self.unnamed_during_sweep.take(holder),
        }
    }

    /// Whether a page without an answer leaves its sweep as it was. That is so
    /// if it was never requested. Its losses are then not covered yet either.
    fn sweep_goes_on(
        &mut self,
        holder: catcoms_rt::PeerId,
        hints: TakenHints,
        miss: ExchangeMiss,
    ) -> bool {
        if miss != ExchangeMiss::LocallyBusy {
            return false;
        }
        if hints.named {
            self.lost_during_sweep.note(holder);
        }
        if hints.unnamed {
            self.unnamed_during_sweep.note(holder);
        }
        true
    }

    /// Queue a holder whose sweep ended, for its own outbox or for its next
    /// archive sweep. A long quiet delay is safe only when no live frame from
    /// it was lost since the archive sweep began.
    fn end_sweep(&mut self, mut peer: Peer, failed: bool, paused: bool) {
        let holder = peer.holder.peer();
        peer.end_sweep(SystemClock.monotonic_ms(), (failed, paused), || {
            let hints = self.take_hints(holder);
            (hints.named, hints.unnamed)
        });
        self.peers.push_back(peer);
    }

    /// Queue a holder whose reply expired unread. An own outbox keeps its place,
    /// and nothing counts as a failure.
    fn ask_again(&mut self, mut peer: Peer) {
        peer.restart(SystemClock.monotonic_ms());
        self.peers.push_back(peer);
    }

    pub(super) fn take_live(&mut self) -> Option<NativeChatMemberGossipEvent> {
        self.pending_live.take()
    }

    pub(super) fn is_due(&self, now: u64) -> bool {
        now >= self.due
    }

    /// A verified message that this walk will try to save again.
    pub(super) fn unsaved(&self) -> Option<ActionId> {
        self.walk.as_ref()?.unsaved
    }

    pub(super) async fn turn<R: tauri::Runtime>(
        &mut self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        source: &Arc<Source>,
        receiver: FounderReceiver,
    ) -> Option<FounderReceiver> {
        self.answer_unnamed_loss(SystemClock.monotonic_ms());
        let receiver = self.advance(app, state, source, receiver).await?;
        self.due = SystemClock.monotonic_ms().saturating_add(TURN_MS);
        Some(receiver)
    }

    async fn advance<R: tauri::Runtime>(
        &mut self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        source: &Arc<Source>,
        receiver: FounderReceiver,
    ) -> Option<FounderReceiver> {
        if let Some(joined) = self.inventory.try_join_next() {
            self.requesting = None;
            if let Ok(InventoryTurn {
                peer,
                hints,
                answer,
            }) = joined
            {
                match answer {
                    Ok(wire) => self.reply = Some(Reply { peer, wire }),
                    // Queue the holder again with its cursor and quiet delay.
                    Err(miss) if self.sweep_goes_on(peer.holder.peer(), hints, miss) => {
                        self.peers.push_back(peer);
                    }
                    Err(_) => self.end_sweep(peer, true, archive_paused(source.member_work())),
                }
            }
        }
        if let Some(reply) = self.reply.take() {
            return self.open_reply(state, source, receiver, reply).await;
        }
        if let Some(page) = self.active.as_mut() {
            if SystemClock.monotonic_ms() >= page.finish_by {
                let fetching = self.walk.take().is_some();
                let waiting = page.action().is_some();
                let paused = archive_paused(source.member_work());
                page.unsaved |= page.peer.lists.expire_page(waiting, fetching, paused);
                page.entry.next = page.checked.actions().len();
            }
        }
        if let Some(walk) = self.walk.take() {
            let waiting = self.active.as_ref().map(|page| page.entry.next);
            let advanced = self.advance_walk(app, state, source, receiver, walk).await;
            if self.walk.is_none() {
                if let Some(page) = &mut self.active {
                    page.entry = page.entry.after_walk(waiting);
                    // This original, or a parent it needs, met the limit.
                    page.unsaved |=
                        page.peer.lists.own_outbox && archive_paused(source.member_work());
                }
            }
            return advanced;
        }
        if let Some(mut page) = self.active.take() {
            if page.peer.holder.is_current_cached() {
                page.skip_unsaveable(source.channel(), source.member_work());
                if page.action().is_some() {
                    return self.offer_entries(state, source, receiver, page).await;
                }
                self.finish_page(page, archive_paused(source.member_work()));
            }
        }
        self.start_inventory(state, source, receiver).await
    }

    fn finish_page(&mut self, page: Page, paused: bool) {
        let Page {
            mut peer,
            checked,
            unsaved,
            cursor_due,
            ..
        } = page;
        let pages = peer.pages;
        let ended = if let Some(span) = checked.own_outbox_span() {
            let next = peer.lists.finish_own_page(pages, span, unsaved);
            let times = (SystemClock.monotonic_ms(), cursor_due);
            peer.follow_own(next, times, |start| checked.into_own_outbox_window(start))
        } else {
            peer.continuation = checked.into_continuation();
            peer.cursor_due = cursor_due;
            let more = peer.continuation.is_some();
            peer.lists.finish_archive_page(pages, more, paused)
        };
        if ended {
            self.end_sweep(peer, false, paused);
        } else {
            self.peers.push_back(peer);
        }
    }

    /// Give the page's entries their turn until one needs the network. An
    /// entry that is already saved costs one local check, so a page of them
    /// takes one turn instead of eight.
    async fn offer_entries(
        &mut self,
        state: &AppState,
        source: &Source,
        mut receiver: FounderReceiver,
        mut page: Page,
    ) -> Option<FounderReceiver> {
        let started = SystemClock.monotonic_ms();
        while let Some(action) = page.action() {
            let (returned, passed) = self
                .fetch_original(state, source, receiver, (page, action))
                .await?;
            receiver = returned;
            // Anything but a passed entry is already back in its place.
            let Some(next) = passed else {
                return Some(receiver);
            };
            page = next;
            if self.pending_live.is_none() {
                tokio::select! {
                    biased;
                    event = receiver.next() => {
                        // No event means that this receiver has closed.
                        self.pending_live = Some(event?);
                    }
                    _ = std::future::ready(()) => {},
                }
            }
            let now = SystemClock.monotonic_ms();
            if !may_pass_more(started, now, self.pending_live.is_some()) {
                break;
            }
            page.skip_unsaveable(source.channel(), source.member_work());
        }
        self.active = Some(page);
        Some(receiver)
    }

    async fn open_reply(
        &mut self,
        state: &AppState,
        source: &Source,
        receiver: FounderReceiver,
        reply: Reply,
    ) -> Option<FounderReceiver> {
        if !reply.peer.holder.is_current_cached() {
            return Some(receiver);
        }
        if !reply.wire.is_current_cached() {
            self.ask_again(reply.peer);
            return Some(receiver);
        }
        let (receiver, mut reply, read) = self
            .on_row(
                state,
                source,
                receiver,
                reply.wire.local_deadline_ms(),
                reply,
                |prepared, receiver, pending, _| {
                    prepared.open_founder_archive_inventory(receiver, &pending.wire)
                },
            )
            .await?;
        match read {
            Ok(checked) => {
                #[cfg(test)]
                eprintln!(
                    "founder archive opened {} offered ids, own outbox {}",
                    checked.actions().len(),
                    reply.peer.lists.own_outbox
                );
                reply.peer.pages += 1;
                let opened = SystemClock.monotonic_ms();
                let next = if reply.peer.lists.opens_known_entries() {
                    checked.actions().len()
                } else {
                    0
                };
                self.active = Some(Page {
                    peer: reply.peer,
                    checked,
                    entry: Entry::at(next),
                    unsaved: false,
                    finish_by: opened.saturating_add(PAGE_MS),
                    cursor_due: opened.saturating_add(CURSOR_USE_MS),
                });
            }
            Err(V2MemberSaveRefusal::Busy) if reply.wire.is_current_cached() => {
                self.reply = Some(reply);
            }
            // The holder answered in time, but this device had no turn for the
            // reply before it expired. That is no failure of the holder.
            Err(V2MemberSaveRefusal::Busy) => self.ask_again(reply.peer),
            Err(_failure) => {
                #[cfg(test)]
                eprintln!("founder archive could not open inventory: {_failure:?}");
                self.end_sweep(reply.peer, true, archive_paused(source.member_work()));
            }
        }
        Some(receiver)
    }

    /// Request one entry, or find that it needs no request. Only the second
    /// case returns the page, moved on to its next entry. Otherwise the page
    /// is stored again and this turn is over.
    async fn fetch_original(
        &mut self,
        state: &AppState,
        source: &Source,
        receiver: FounderReceiver,
        (page, action): (Page, ActionId),
    ) -> Option<(FounderReceiver, Option<Page>)> {
        let channel = source.channel();
        let (receiver, mut page, received) = self
            .on_row(
                state,
                source,
                receiver,
                page.entry.retry_until.min(page.finish_by),
                page,
                move |prepared, receiver, data, local| {
                    // Read this under the permit. A live message may have
                    // met the limit since this entry was chosen.
                    let paused = archive_paused(local);
                    // Only an archive offer can confirm that this holder keeps
                    // a second copy of someone else's post.
                    let probe = if data.peer.lists.own_outbox {
                        None
                    } else {
                        local.copies.probe(
                            channel,
                            action,
                            data.peer.holder.admission(),
                            SystemClock.monotonic_ms(),
                        )
                    };
                    if let Some(probe) = probe {
                        let (request, covered) = prepared
                            .request_founder_archive_copy(receiver, &data.checked, action)
                            .inspect_err(|refused| {
                                // This page visits the same entry again at once.
                                if *refused == V2MemberSaveRefusal::Busy {
                                    local.copies.give_back(probe);
                                }
                            })?;
                        // Uncovered originals (including our own Edit) still belong to
                        // ordinary archive recovery if the holder disconnects after answering.
                        // A full archive could not save one, so drop it unsent.
                        let request = request.filter(|_| covered || !paused);
                        Ok((request, covered.then_some(probe), false))
                    } else if paused {
                        Ok((None, None, true))
                    } else {
                        prepared
                            .prepare_founder_archive_original(receiver, &data.checked, action)
                            .map(|request| (request, None, false))
                    }
                },
            )
            .await?;
        match received {
            Ok((Some(exchange), copy, _)) => {
                // Something new was found, so look again soon. A copy check
                // during a full-archive pause finds nothing new to save.
                if !archive_paused(source.member_work()) {
                    page.peer.quiet_delay = 0;
                }
                #[cfg(test)]
                eprintln!("founder archive requested {action:?}");
                self.walk = Some(Walk::new(exchange, page.entry, copy, page.finish_by));
            }
            Err(V2MemberSaveRefusal::Busy) => {
                if SystemClock.monotonic_ms() < page.entry.retry_until {
                    self.active = Some(page);
                } else {
                    // Keep the previous cursor. An unprocessed action is
                    // visited again on a new, independently checked reply.
                    page.peer.due = SystemClock.monotonic_ms().saturating_add(RETRY_MS);
                    page.peer.pages -= 1;
                    self.peers.push_back(page.peer);
                }
                return Some((receiver, None));
            }
            Ok((None, _, no_room)) => {
                page.unsaved |= no_room && page.peer.lists.own_outbox;
                page.entry = Entry::at(page.entry.next + 1);
                return Some((receiver, Some(page)));
            }
            // The cause may be a slot that is taken for a moment, so the next
            // entry waits for the next turn.
            Err(_failure) => {
                #[cfg(test)]
                eprintln!("founder archive could not prepare {action:?}: {_failure:?}");
            }
        }
        page.entry = Entry::at(page.entry.next + 1);
        self.active = Some(page);
        Some((receiver, None))
    }

    async fn advance_walk<R: tauri::Runtime>(
        &mut self,
        app: &tauri::AppHandle<R>,
        state: &AppState,
        source: &Arc<Source>,
        receiver: FounderReceiver,
        mut walk: Walk,
    ) -> Option<FounderReceiver> {
        if SystemClock.monotonic_ms() >= walk.deadline
            || self
                .active
                .as_ref()
                .is_none_or(|page| !page.peer.holder.is_current_cached())
        {
            return Some(receiver);
        }
        match walk.wire.try_join_next() {
            Some(Ok(Ok(reply))) => {
                #[cfg(test)]
                eprintln!("founder archive received an exact reply");
                walk.replies.push(reply);
            }
            Some(Ok(Err(ExchangeMiss::LocallyBusy))) => {
                let child_left = walk.child_left();
                match walk.not_asked(&source.member_work().copies, child_left) {
                    NotAsked::SameParent(walk) => self.walk = Some(walk),
                    NotAsked::SameEntry(entry) => {
                        if let Some(page) = &mut self.active {
                            page.entry = entry;
                        }
                    }
                }
                return Some(receiver);
            }
            Some(_) => {
                #[cfg(test)]
                eprintln!("founder archive exact reply ended without data");
                return Some(receiver);
            }
            None if !walk.wire.is_empty() => {
                self.walk = Some(walk);
                return Some(receiver);
            }
            None => {}
        }
        let Some(response) = walk.replies.pop().filter(|reply| reply.is_current_cached()) else {
            return Some(receiver);
        };
        let Some(reply_deadline) = response.archive_deadline_ms() else {
            // Only the original holder route stamps a reply for archive selection.
            return Some(receiver);
        };
        if let Some(probe) = walk.copy {
            let deadline = walk.deadline.min(reply_deadline);
            let (receiver, response, result) = self
                .on_row(
                    state,
                    source,
                    receiver,
                    deadline,
                    response,
                    move |prepared, receiver, reply, local| {
                        let copy = prepared.check_founder_archive_copy(receiver, reply)?;
                        if SystemClock.monotonic_ms() >= deadline || !reply.is_current_cached() {
                            return Err(V2MemberSaveRefusal::Stale);
                        }
                        Ok(copy.and_then(|copy| local.copies.confirm(probe, &copy)))
                    },
                )
                .await?;
            match result {
                Ok(Some(create)) => source.notify_own(app, state, create).await,
                Err(V2MemberSaveRefusal::Busy) if response.is_current_cached() => {
                    walk.replies.push(response);
                    self.walk = Some(walk);
                }
                _ => {}
            }
            return Some(receiver);
        }
        // A missing parent could not be saved while the archive is full.
        let may_follow = walk.remaining > 0 && !archive_paused(source.member_work());
        let (receiver, response, result) = self
            .on_row(
                state,
                source,
                receiver,
                walk.deadline.min(reply_deadline),
                response,
                move |prepared, receiver, reply, local| {
                    let result = prepared.recover_founder_dependency_with_followup(
                        receiver, reply, may_follow, local,
                    );
                    if let Ok(NativeTextFounderFrameOutcome::Retained(receipt)) = &result {
                        note_founder_archive_change(local, receipt);
                    }
                    result
                },
            )
            .await?;
        match result {
            // No saved text changed, and a child of this original could not be
            // selected without it. End the walk with nothing to refresh.
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) if receipt.archive_full => {}
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) => {
                #[cfg(test)]
                eprintln!(
                    "founder archive retained {:?}: {:?}",
                    receipt.action, receipt.archived
                );
                // Count the waiting child before this reply may go back above it.
                let child_waits = !walk.replies.is_empty();
                if may_offer_again(child_waits, receipt.archive_new_record, walk.offered_again) {
                    if let Some(page) = &mut self.active {
                        page.offer_again();
                        walk.offered_again = true;
                    }
                }
                let current = response.is_current_cached();
                walk.unsaved = keep_unsaved(&mut walk.replies, response, current, &receipt);
                if !walk.replies.is_empty() {
                    self.walk = Some(walk);
                }
                // The window hears of this message once: here when it is saved,
                // or from the archive reconciliation when this walk ends first.
                if !receipt.archive_busy {
                    source
                        .notify_received(app, state, Some(receipt.projection_target))
                        .await;
                }
            }
            Ok(NativeTextFounderFrameOutcome::NeedsDependency(exchange)) if may_follow => {
                #[cfg(test)]
                eprintln!("founder archive follows one missing dependency");
                walk.replies.push(response);
                walk.request(exchange);
                self.walk = Some(walk);
            }
            Err(V2MemberSaveRefusal::Busy | V2MemberSaveRefusal::ReceiveCapacity)
                if response.is_current_cached() =>
            {
                // A single local turn cannot spend the original reply or
                // restart its window because interactive work has a turn.
                walk.replies.push(response);
                self.walk = Some(walk);
            }
            _other => {
                #[cfg(test)]
                eprintln!("founder archive ended exact recovery: {_other:?}");
            }
        }
        Some(receiver)
    }

    async fn start_inventory(
        &mut self,
        state: &AppState,
        source: &Source,
        receiver: FounderReceiver,
    ) -> Option<FounderReceiver> {
        if !self.inventory.is_empty() {
            return Some(receiver);
        }
        if let Some(candidates) = source.founder_archive_candidates() {
            self.peers.retain(|p| {
                candidates
                    .iter()
                    .any(|candidate| candidate.same_original(&p.holder))
            });
            for holder in candidates {
                if !self
                    .peers
                    .iter()
                    .any(|other| holder.same_original(&other.holder))
                {
                    self.peers.push_back(Peer::new(holder));
                }
            }
        }
        self.peers.retain(|peer| peer.holder.is_current_cached());
        // No page, reply or request is outstanding here, so every live sweep
        // is in this queue. A departed holder must not leave its hint behind.
        let peers = &self.peers;
        for hints in [&mut self.lost_during_sweep, &mut self.unnamed_during_sweep] {
            hints
                .0
                .retain(|lost| peers.iter().any(|peer| peer.holder.peer() == *lost));
        }
        let paused = archive_paused(source.member_work());
        let now = SystemClock.monotonic_ms();
        let Some(index) = choose_holder(&mut self.peers, now, paused) else {
            return Some(receiver);
        };
        let peer = self
            .peers
            .remove(index)
            .expect("the scheduled holder is queued");
        let (receiver, peer, request) = self
            .on_row(
                state,
                source,
                receiver,
                local_deadline(),
                peer,
                |prepared, receiver, peer, local| {
                    // Read this under the permit. A live message may have met
                    // the limit since this holder was chosen.
                    if peer.lists.own_outbox && archive_paused(local) {
                        return Err(V2MemberSaveRefusal::Busy);
                    }
                    if let Some(continuation) = &peer.continuation {
                        prepared.continue_founder_archive_inventory(receiver, continuation)
                    } else if peer.lists.own_outbox {
                        // Each slice first proves where the outbox ends now.
                        prepared.prepare_founder_own_outbox_inventory(receiver, &peer.holder)
                    } else {
                        prepared.prepare_founder_archive_inventory(receiver, &peer.holder)
                    }
                },
            )
            .await?;
        match request {
            Ok(mut request) => {
                let holder = peer.holder.peer();
                let hints = if peer.continuation.is_none() && !peer.lists.own_outbox {
                    self.take_hints(holder)
                } else {
                    TakenHints::default()
                };
                self.requesting = Some(holder);
                self.inventory.spawn(async move {
                    let slot_wait = Duration::from_millis(SLOT_WAIT_MS);
                    let admitted = wait_for_slot(&SystemClock, slot_wait, request.admit()).await;
                    let answer = match admitted {
                        Err(miss) => Err(miss),
                        Ok(()) => tokio::select! {
                            result = request.receive() => result.map_err(ExchangeMiss::from),
                            _ = SystemClock.sleep(catcoms_rt::REQUEST_TIMEOUT) => {
                                Err(ExchangeMiss::Unanswered)
                            }
                        },
                    };
                    InventoryTurn {
                        peer,
                        hints,
                        answer,
                    }
                });
            }
            Err(V2MemberSaveRefusal::Busy) => self.peers.push_back(peer),
            Err(_) => self.end_sweep(peer, true, paused),
        }
        Some(receiver)
    }
}

fn next_inventory(now: u64, sweeps: impl Iterator<Item = (Option<u64>, bool)>) -> Option<usize> {
    let mut open = 0;
    let mut first = None;
    let mut oldest = None;
    for (index, (cursor_due, due)) in sweeps.enumerate() {
        if let Some(cursor_due) = cursor_due.filter(|cursor_due| now < *cursor_due) {
            open += 1;
            if oldest.is_none_or(|(deadline, _, _)| cursor_due < deadline) {
                oldest = Some((cursor_due, index, due));
            }
        }
        if due {
            first.get_or_insert(index);
        }
    }
    if let Some((cursor_due, index, due)) = oldest {
        if open >= OPEN_SWEEPS || cursor_due.saturating_sub(now) <= REFRESH_LEAD_MS {
            return due.then_some(index);
        }
    }
    first
}

#[cfg(test)]
#[test]
fn repeated_quiet_archive_sweeps_back_off_without_delaying_a_new_holder() {
    let mut elapsed = 0;
    let delays: Vec<_> = (0..7)
        .map(|_| {
            elapsed = next_quiet_delay(elapsed, false);
            elapsed
        })
        .collect();
    assert_eq!(
        delays,
        [5_000, 10_000, 20_000, 40_000, 60_000, 60_000, 60_000]
    );
    assert_eq!(
        next_inventory(0, [(None, false), (None, true)].into_iter()),
        Some(1)
    );
}

#[cfg(test)]
#[test]
fn an_edit_is_offered_again_once_for_each_walk_that_saved_a_parent() {
    // The first saved parent buys the repeat. A second one in the same walk
    // must not move the page back to an earlier entry.
    assert!(may_offer_again(true, true, false));
    assert!(!may_offer_again(true, true, true));
    // The repeat finds its parent saved already, so a refusal ends it there.
    assert!(!may_offer_again(true, false, false));
    // The entry itself was saved, so nothing is left to ask for.
    assert!(!may_offer_again(false, true, false));
}

#[cfg(test)]
#[test]
fn a_frame_lost_during_a_sweep_brings_its_holder_back_without_backoff() {
    let holder = catcoms_rt::PeerId::from_u64(3);
    let mut recovery = Recovery {
        requesting: Some(holder),
        ..Recovery::default()
    };
    // Repeats coalesce, and a publisher with no sweep reserves no memory.
    for publisher in [Some(holder), Some(holder), None] {
        recovery.note_loss(publisher, 0);
    }
    recovery.note_loss(Some(catcoms_rt::PeerId::from_u64(4)), 0);
    assert_eq!(recovery.lost_during_sweep.0, [holder]);

    let lost = recovery.lost_during_sweep.take(holder);
    assert_eq!(next_quiet_delay(MAX_QUIET_MS, lost), RETRY_MS);
    // One hint buys one early sweep. The ordinary backoff then resumes.
    let lost = recovery.lost_during_sweep.take(holder);
    assert_eq!(next_quiet_delay(MAX_QUIET_MS, lost), MAX_QUIET_MS);

    // The unnamed loss above may have come from this holder too. It is kept
    // apart, because it must not lift this holder's back-off.
    recovery.answer_unnamed_loss(0);
    assert!(!recovery.lost_during_sweep.take(holder));
    assert!(recovery.unnamed_during_sweep.take(holder));
    // Another one is answered as well, but only after the interval.
    recovery.note_loss(None, 1);
    recovery.answer_unnamed_loss(UNNAMED_LOSS_INTERVAL_MS - 1);
    assert!(!recovery.unnamed_during_sweep.take(holder));
    recovery.answer_unnamed_loss(UNNAMED_LOSS_INTERVAL_MS);
    assert!(recovery.unnamed_during_sweep.take(holder));
}

/// The fetched parent is verified but another reader holds the archive. It must
/// be saved on a later turn, ahead of its child, and without a second request.
#[cfg(test)]
#[test]
fn a_reply_that_met_a_busy_archive_is_saved_before_its_child() {
    let parent = ActionId::from_bytes([1; 32]);
    let other = ActionId::from_bytes([2; 32]);
    let receipt = |archived, archive_busy| NativeTextFounderReceived {
        action: parent,
        projection_target: parent,
        archived: Some(archived),
        archive_new_record: archived,
        archive_full: false,
        archive_busy,
    };
    let work = server_table::NativeMemberWork::new();
    assert_eq!(work.reserve_archive_change(parent, parent), Some(true));
    let pending = work.pending_archive_changes();

    let mut replies = vec!["child"];
    let owed = keep_unsaved(&mut replies, "parent", true, &receipt(false, true));
    assert_eq!(owed, Some(parent));
    assert_eq!(replies, ["child", "parent"]);
    // The window is told when this message is saved. Reconciling it between
    // two tries would tell it once more for each of them.
    assert_eq!(next_unsettled(&pending, 0, owed), None);
    assert_eq!(work.reserve_archive_change(other, other), Some(true));
    let both = work.pending_archive_changes();
    assert_eq!(next_unsettled(&both, 0, owed), Some(1));

    let reply = replies.pop().unwrap();
    let owed = keep_unsaved(&mut replies, reply, true, &receipt(true, false));
    assert_eq!(owed, None);
    assert_eq!(replies, ["child"]);

    // An expired reply is not kept, so the walk can end. Reconciliation then
    // has the message again and tells the window.
    let owed = keep_unsaved(&mut replies, "parent", false, &receipt(false, true));
    assert_eq!(owed, None);
    assert_eq!(replies, ["child"]);
    assert_eq!(next_unsettled(&pending, 0, owed), Some(0));
    // A write with an unknown result is not a brief refusal.
    let owed = keep_unsaved(&mut replies, "parent", true, &receipt(false, false));
    assert_eq!((owed, replies.len()), (None, 1));
}

/// Another request owned the slot for the whole wait, so no holder was asked.
/// The next try must start from everything that led to this one.
#[cfg(test)]
#[test]
fn a_request_that_got_no_slot_spends_nothing() {
    let walk = |replies: Vec<&'static str>, copy| Walk {
        entry: Entry {
            next: 3,
            retry_until: 900,
        },
        copy,
        replies,
        unsaved: None,
        wire: JoinSet::new(),
        remaining: DEPENDENCIES_PER_FRAME - 1,
        deadline: 5_000,
        offered_again: false,
    };
    let (copies, revision) = (Copies::default(), ActionId::from_bytes([2; 32]));
    copies.observe(7, revision, revision, b"own message");
    let probe = || copies.probe(7, revision, [1; 32], 0);
    let taken = probe();
    assert!(taken.is_some() && probe().is_none());
    let NotAsked::SameEntry(entry) = walk(Vec::new(), taken).not_asked(&copies, None) else {
        panic!("the entry itself was never requested");
    };
    // The same entry keeps its first window, and its copy can be asked for.
    assert_eq!((entry.next, entry.retry_until), (3, 900));
    assert!(probe().is_some());

    let child = |left| walk(vec!["child"], None).not_asked(&copies, Some(left));
    let whole = Duration::from_millis(REPLY_LOCAL_MS);
    let NotAsked::SameParent(kept) = child(whole) else {
        panic!("a verified child was waiting for its parent");
    };
    assert_eq!(kept.replies, ["child"]);
    assert_eq!(kept.remaining, DEPENDENCIES_PER_FRAME);
    assert_eq!(kept.deadline, 5_000);
    // A child may be used for fifteen seconds and its parent's answer can take
    // ten, so the slot gets the other five. After that both are fetched again.
    assert_eq!(slot_wait(whole, true), Duration::from_secs(5));
    assert_eq!(slot_wait(whole, false).as_millis() as u64, SLOT_WAIT_MS);
    let NotAsked::SameEntry(entry) = child(whole - Duration::from_secs(5)) else {
        panic!("the parent could arrive after its child has expired");
    };
    assert_eq!((entry.next, entry.retry_until), (3, 900));

    // While that entry was asked for, the page already stood at the next one.
    assert_eq!(entry.after_walk(Some(4)), entry);
    let next = Entry {
        next: 4,
        retry_until: 0,
    };
    assert!(next.after_walk(Some(4)).retry_until > 0);

    let holder = catcoms_rt::PeerId::from_u64(3);
    let mut recovery = Recovery::default();
    recovery.lost_during_sweep.note(holder);
    let hints = recovery.take_hints(holder);
    assert!(hints.named && !hints.unnamed);
    assert_eq!(recovery.take_hints(holder), TakenHints::default());
    assert!(!recovery.sweep_goes_on(holder, hints, ExchangeMiss::Unanswered));
    assert_eq!(recovery.take_hints(holder), TakenHints::default());
    assert!(recovery.sweep_goes_on(holder, hints, ExchangeMiss::LocallyBusy));
    assert_eq!(recovery.take_hints(holder), hints);
}

/// Anyone on the topic can cause unnamed losses for as long as they like. An
/// idle holder must not lose its back-off to them.
#[cfg(test)]
#[test]
fn a_lasting_stream_of_unnamed_losses_adds_one_sweep_per_interval() {
    let clock = catcoms_rt::ManualClock::new(0);
    let mut losses = UnnamedLoss::default();
    let (mut due, mut quiet_delay) = (MAX_QUIET_MS, MAX_QUIET_MS);
    let mut sweeps = 0;
    while clock.monotonic_ms() < 300_000 {
        let now = clock.monotonic_ms();
        losses.note();
        if losses.take_due(now) {
            (due, quiet_delay) = bring_forward((due, quiet_delay), false, now);
        }
        if now >= due {
            sweeps += 1;
            let (wait, next_delay) = rest_after_sweep(quiet_delay, false, false);
            (due, quiet_delay) = (now + wait, next_delay);
        }
        clock.advance_ms(1_000);
    }
    // Five minutes hold ten intervals. Restarting the back-off after each
    // answer made this thirty sweeps.
    assert_eq!((sweeps, quiet_delay), (10, MAX_QUIET_MS));

    // An answer during a sweep buys the one after it, and nothing more.
    assert_eq!(
        rest_after_sweep(MAX_QUIET_MS, false, true),
        (RETRY_MS, MAX_QUIET_MS)
    );
    // A loss that names this holder still lifts the back-off.
    assert_eq!(
        rest_after_sweep(MAX_QUIET_MS, true, false),
        (RETRY_MS, RETRY_MS)
    );
    assert_eq!(
        bring_forward((MAX_QUIET_MS, MAX_QUIET_MS), true, 0),
        (RETRY_MS, 0)
    );
}

#[cfg(test)]
#[test]
fn a_full_archive_pauses_fetches_and_early_sweeps_but_not_copy_checks() {
    // Copy checks of our own messages save nothing here, so they go on. A
    // holder's own outbox can never confirm one.
    assert!(may_fetch(false, true, || false));
    assert!(!may_fetch(true, false, || false));
    assert!(may_fetch(true, false, || true));
    assert!(!may_fetch(true, true, || true));

    let local = server_table::NativeMemberWork::new();
    let action = ActionId::from_bytes([1; 32]);
    let holder = catcoms_rt::PeerId::from_u64(3);
    let mut recovery = Recovery {
        requesting: Some(holder),
        ..Recovery::default()
    };
    local.refuse_full_archive_change(action, action, 1_000);
    let left = local.archive_full_wait(1_000).expect("the archive is full");
    // Losses during the pause keep the holder's ordinary backoff.
    note_founder_loss(&mut recovery, &local, Some(holder), 1_000);
    note_founder_loss(&mut recovery, &local, Some(holder), 999 + left);
    assert!(!recovery.lost_during_sweep.take(holder));
    // The first loss after it may start one more attempt.
    note_founder_loss(&mut recovery, &local, Some(holder), 1_000 + left);
    assert!(recovery.lost_during_sweep.take(holder));
}

#[cfg(test)]
#[test]
fn founder_archive_reads_the_own_outbox_after_the_first_served_page() {
    let mut lists = Lists::new();
    // A holder that refuses its archive gets no request for its own posts.
    assert!(!lists.end_sweep(0, true, false));
    // The first served page is enough, however long the archive is.
    assert!(lists.finish_archive_page(1, true, false));
    assert!(lists.end_sweep(1, false, false));
    assert_eq!(
        lists.finish_own_page(1, (0, 1, 1), false),
        OwnNext::Finished
    );
    assert!(!lists.end_sweep(1, false, false));
    // The archive then keeps its whole sweep and the two lists alternate.
    assert!(!lists.finish_archive_page(1, true, false));
    assert!(lists.finish_archive_page(2, false, false));
    assert!(lists.end_sweep(2, false, false));

    for _ in 0..OWN_RETRIES {
        assert!(
            lists.end_sweep(0, true, false),
            "a brief refusal is tried again"
        );
    }
    assert!(!lists.end_sweep(0, true, false));
    // Without an answer, later rounds spend one request instead of four.
    assert!(lists.end_sweep(1, false, false));
    assert!(!lists.end_sweep(0, true, false));
    // One answer restores the short retries.
    assert!(lists.end_sweep(1, false, false));
    assert!(!lists.end_sweep(1, false, false));
    assert!(lists.end_sweep(1, false, false));
    assert!(lists.end_sweep(0, true, false));
}

#[cfg(test)]
#[test]
fn founder_archive_keeps_own_outbox_order_unless_a_page_was_cut_short() {
    let mut lists = Lists::new();
    assert!(lists.finish_archive_page(1, false, false));
    // Each archive sweep starts at a different entry.
    assert_eq!(lists.first_entry(), 1);
    assert!(lists.end_sweep(1, false, false));
    assert_eq!(lists.first_entry(), 0);
    let finish =
        |lists: &mut Lists| lists.finish_own_page(1, (0, 1, 1), false) == OwnNext::Finished;
    assert!(finish(&mut lists));
    assert_eq!(lists.first_entry(), 0, "a post stays before its own edit");
    lists.own_cut = true;
    assert!(finish(&mut lists));
    assert_eq!(lists.first_entry(), 1, "a missed entry gets a turn");
    assert!(finish(&mut lists));
    assert_eq!(lists.first_entry(), 0);
}

/// One holder in the schedule tests, with the length of its own outbox. Its
/// pages name no entries, because the order of requests never depends on them.
#[cfg(test)]
type TestPeer = Peer<u64, catcoms_sync::owner_v2::V2MemberHistoryCursor>;

/// Serve this holder's next page under the real page rules and finish it. Its
/// archive has one page. Returns the positions that an own-outbox page offers.
#[cfg(test)]
fn serve_page(peer: &mut TestPeer, now: u64, paused: bool) -> Option<(u64, u64)> {
    serve_page_of(peer, 1, now, paused)
}

/// The same for a holder whose archive has this many pages.
#[cfg(test)]
fn serve_page_of(
    peer: &mut TestPeer,
    archive_pages: usize,
    now: u64,
    paused: bool,
) -> Option<(u64, u64)> {
    use catcoms_sync::owner_v2::{V2MemberHistoryCursor, V2MemberHistoryPage};
    peer.pages += 1;
    let pages = peer.pages;
    let (ended, offered) = if peer.lists.own_outbox {
        let cursor = peer
            .continuation
            .take()
            .unwrap_or_else(V2MemberHistoryCursor::first);
        let end = cursor.bounds().1.unwrap_or(peer.holder);
        let page = V2MemberHistoryPage::new(cursor, end, vec![]).unwrap();
        let (start, next, _) = page.span();
        let known = peer.lists.opens_known_entries();
        let follows = peer.lists.finish_own_page(pages, page.span(), paused);
        let times = (now, now + CURSOR_USE_MS);
        let ended = peer.follow_own(follows, times, |start| page.window(start));
        (ended, Some((start, if known { start } else { next })))
    } else {
        // The rules only ask whether a cursor is open, not which list it reads.
        let more = pages < archive_pages;
        peer.continuation = more.then(V2MemberHistoryCursor::first);
        peer.cursor_due = now + CURSOR_USE_MS;
        (peer.lists.finish_archive_page(pages, more, paused), None)
    };
    if ended {
        peer.end_sweep(now, (false, paused), || (false, false));
    }
    offered
}

/// Let the real schedule choose a holder, and serve that one. Returns the
/// length of its outbox with the positions offered.
#[cfg(test)]
fn serve_turn(
    peers: &mut VecDeque<TestPeer>,
    now: u64,
    paused: bool,
) -> Option<(u64, Option<(u64, u64)>)> {
    let index = choose_holder(peers, now, paused)?;
    let mut peer = peers.remove(index).expect("the chosen holder is queued");
    let served = (peer.holder, serve_page(&mut peer, now, paused));
    peers.push_back(peer);
    Some(served)
}

#[cfg(test)]
#[test]
fn founder_archive_bounds_and_resumes_an_own_outbox_with_a_huge_claimed_end() {
    let mut peer = TestPeer::new(u64::MAX);
    let mut walked = 0;
    for _ in 0..2 {
        // The archive has a turn before each sweep of the own outbox.
        assert_eq!(serve_page(&mut peer, 0, false), None);
        let (mut pages, before) = (0, walked);
        while peer.lists.own_outbox {
            let mut slice = 0;
            loop {
                let (start, next) = serve_page(&mut peer, 0, false).expect("an own-outbox page");
                slice += 1;
                if start == walked {
                    walked = next;
                }
                // A rest holds no cursor, so another holder can take its place.
                if peer.continuation.is_none() {
                    break;
                }
            }
            assert_eq!(slice, OWN_SLICE_PAGES);
            pages += slice;
        }
        assert_eq!(pages, MAX_PAGES);
        assert_eq!(peer.lists.own_resume, walked);
        // Most pages serve the walk, whatever end the holder claims.
        assert!(walked - before > MAX_PAGES as u64 / 2 * OWN_PAGE_SPAN);
    }

    // A brief refusal keeps the position and the page count. A holder that
    // refuses every retry is asked from the beginning next time.
    assert_eq!(serve_page(&mut peer, 0, false), None);
    assert_eq!(serve_page(&mut peer, 0, false), Some((0, 0)));
    for _ in 0..=OWN_RETRIES {
        assert!(peer.lists.own_outbox);
        assert_eq!((peer.lists.own_resume, peer.pages), (walked, 1));
        peer.end_sweep(0, (true, false), || (false, false));
    }
    assert!(!peer.lists.own_outbox);
    assert_eq!(peer.lists.own_resume, 0);
    // A complete sweep also starts over, so later posts are found.
    peer.holder = 3;
    assert_eq!(serve_page(&mut peer, 0, false), None);
    assert_eq!(serve_page(&mut peer, 0, false), Some((0, 3)));
    assert!(!peer.lists.own_outbox);
    assert_eq!(peer.lists.own_resume, 0);
}

/// Two holders with endless own outboxes used to keep both open sweeps for
/// 256 pages each, and everybody else waited.
#[cfg(test)]
#[test]
fn two_endless_own_outboxes_leave_room_for_a_third_holder() {
    // A request, its reply and the page's entries take a turn each.
    const PAGE_TURNS_MS: u64 = 3 * TURN_MS;
    let clock = catcoms_rt::ManualClock::new(0);
    let mut peers: VecDeque<TestPeer> = [u64::MAX; 2].map(TestPeer::new).into();
    let next = |peers: &mut VecDeque<TestPeer>| {
        let served = serve_turn(peers, clock.monotonic_ms(), false);
        clock.advance_ms(PAGE_TURNS_MS);
        served
    };
    let open = |peers: &VecDeque<TestPeer>| {
        peers
            .iter()
            .filter(|peer| peer.continuation.is_some())
            .count()
    };
    for _ in 0..2 * OWN_SLICE_PAGES {
        if open(&peers) < OPEN_SWEEPS {
            next(&mut peers);
        }
    }
    assert_eq!(open(&peers), OPEN_SWEEPS, "both places are taken");

    peers.push_back(TestPeer::new(3));
    let first = (1..=MAX_PAGES).find(|_| next(&mut peers).is_some_and(|(end, _)| end == 3));
    assert!(
        first.is_some_and(|pages| pages <= 2 * OWN_SLICE_PAGES),
        "the third holder waited for {first:?} pages"
    );
    // Its own outbox gets a place in the same way.
    let own = (1..=MAX_PAGES).find(|_| next(&mut peers) == Some((3, Some((0, 3)))));
    assert!(
        own.is_some_and(|pages| pages <= 4 * OWN_SLICE_PAGES),
        "its own outbox waited for {own:?} pages"
    );
}

/// The walk reads the oldest post first, and each saved entry used to take a
/// turn of its own. The newest post of a long outbox came after 20 minutes.
#[cfg(test)]
#[test]
fn a_post_missed_after_a_thousand_saved_ones_is_found_within_a_few_turns() {
    const POSTS: u64 = 1_001;
    // What one local check of a saved entry may cost.
    const CHECK_MS: u64 = 50;
    let clock = catcoms_rt::ManualClock::new(0);
    let mut peers: VecDeque<TestPeer> = [TestPeer::new(POSTS)].into();
    let mut offered = vec![false; POSTS as usize];
    let (mut turns, mut found) = (0, None);
    while !peers[0].lists.own_tried || peers[0].lists.own_outbox {
        let served = serve_turn(&mut peers, clock.monotonic_ms(), false);
        // An idle turn, or the request and its reply.
        let mut spent = if served.is_some() { 2 } else { 1 };
        let (mut entry, next) = served.and_then(|(_, page)| page).unwrap_or_default();
        while entry < next {
            spent += 1;
            let started = clock.monotonic_ms();
            loop {
                offered[entry as usize] = true;
                if entry == POSTS - 1 {
                    found.get_or_insert(turns + spent);
                }
                clock.advance_ms(CHECK_MS);
                entry += 1;
                if entry == next || !may_pass_more(started, clock.monotonic_ms(), false) {
                    break;
                }
            }
        }
        turns += spent;
        clock.advance_ms(spent * TURN_MS);
        assert!(turns < 600, "the walk through the outbox did not end");
    }
    assert!(
        found.is_some_and(|turns| turns <= 20),
        "the missed post took {found:?} turns"
    );
    assert!(
        offered.iter().all(|offered| *offered),
        "the walk offers every entry"
    );

    // A live message ends the turn after one check, and so does a slow disk.
    assert!(may_pass_more(0, PASS_MS - 1, false));
    assert!(!may_pass_more(0, PASS_MS, false));
    assert!(!may_pass_more(0, 0, true));

    // A post that is added during the walk is asked for in the next slice,
    // before the walk goes on from its saved position.
    let mut peer = TestPeer::new(POSTS);
    assert_eq!(serve_page(&mut peer, 0, false), None);
    for _ in 0..OWN_SLICE_PAGES {
        assert!(serve_page(&mut peer, 0, false).is_some());
    }
    assert!(peer.continuation.is_none() && peer.is_sweeping());
    let resume = peer.lists.own_resume;
    peer.holder = POSTS + 1;
    let pages = [(); 3].map(|()| serve_page(&mut peer, 0, false).unwrap());
    assert_eq!(
        pages,
        [(0, 0), (POSTS, POSTS + 1), (resume, resume + OWN_PAGE_SPAN)]
    );
}

#[cfg(test)]
#[test]
fn a_full_archive_pauses_own_outbox_pages_and_keeps_their_position() {
    const RESUME: u64 = 10 * OWN_PAGE_SPAN;
    let action = ActionId::from_bytes([1; 32]);
    for page_was_open in [false, true] {
        let clock = catcoms_rt::ManualClock::new(1_000);
        let local = server_table::NativeMemberWork::new();
        let paused = || local.archive_full_wait(clock.monotonic_ms()).is_some();
        let mut peers: VecDeque<TestPeer> = [TestPeer::new(1_001)].into();
        let next = |peers: &mut VecDeque<TestPeer>| {
            let served = serve_turn(peers, clock.monotonic_ms(), paused());
            clock.advance_ms(TURN_MS);
            served
        };
        for _ in 0..100 {
            if peers[0].lists.own_resume < RESUME {
                next(&mut peers);
            }
        }
        assert!(peers[0].continuation.is_some());

        local.refuse_full_archive_change(action, action, clock.monotonic_ms());
        if page_was_open {
            // Its entries could not be saved, so the page does not count.
            serve_page(&mut peers[0], clock.monotonic_ms(), paused());
            assert!(!peers[0].lists.own_outbox);
        }
        let mut archive_pages = 0;
        while paused() {
            if let Some((_, own)) = next(&mut peers) {
                assert_eq!(own, None, "an own-outbox page was requested");
                archive_pages += 1;
            }
        }
        assert!(archive_pages > 1, "archive pages go on during the pause");
        assert_eq!(peers[0].lists.own_resume, RESUME);

        let resumed = (0..200).find_map(|_| {
            next(&mut peers)
                .and_then(|(_, own)| own)
                .filter(|(start, _)| *start == RESUME)
        });
        assert_eq!(resumed, Some((RESUME, RESUME + OWN_PAGE_SPAN)));
    }

    // The own outbox is owed its first turn, but not before the pause ends.
    let mut lists = Lists::new();
    assert!(!lists.finish_archive_page(1, true, true));
    assert!(lists.finish_archive_page(2, true, false));
}

/// A page near its time limit when the archive fills up expires before its
/// other entries are looked at. It used to count as read.
#[cfg(test)]
#[test]
fn an_own_page_that_expires_during_a_full_archive_pause_is_read_again() {
    const RESUME: u64 = 10 * OWN_PAGE_SPAN;
    const NEXT: u64 = RESUME + OWN_PAGE_SPAN;
    let walking = || Lists {
        own_outbox: true,
        own_tried: true,
        own_step: OwnStep::Walking,
        own_resume: RESUME,
        ..Lists::new()
    };
    let span = (RESUME, NEXT, 2 * RESUME);
    // An entry that still waits is owed, and so is the one being fetched.
    for (waiting, fetching) in [(true, false), (false, true), (true, true)] {
        let mut lists = walking();
        let unsaved = lists.expire_page(waiting, fetching, true);
        assert_eq!(lists.finish_own_page(5, span, unsaved), OwnNext::Finished);
        assert_eq!(lists.own_resume, RESUME, "the page is read again");
        // Nothing was missed for good, and the holder is owed this turn.
        assert!(!lists.own_cut && !lists.own_tried);
    }

    // Without a pause the walk moves on, and the next one starts the page at
    // another entry.
    let mut lists = walking();
    let unsaved = lists.expire_page(true, true, false);
    assert_eq!(
        lists.finish_own_page(5, span, unsaved),
        OwnNext::Window(NEXT)
    );
    assert_eq!((lists.own_resume, lists.own_cut), (NEXT, true));
    // A page whose entries all had their turn is done, also during a pause.
    let mut lists = walking();
    assert!(!lists.expire_page(false, false, true));
    // An archive page keeps no position in the own outbox.
    let mut lists = Lists::new();
    assert!(!lists.expire_page(true, true, true));
    assert!(!lists.own_cut);
}

/// A lost post of the holder itself is only in its own outbox. That list used
/// to wait for every page of a long archive, after the first round.
#[cfg(test)]
#[test]
fn a_named_loss_moves_the_own_outbox_forward_once_for_each_archive_sweep() {
    const ARCHIVE_PAGES: usize = 40;
    const POSTS: u64 = 3;
    let serve = |peer: &mut TestPeer| serve_page_of(peer, ARCHIVE_PAGES, 0, false);
    let mut peer = TestPeer::new(POSTS);
    // The first round on a connection reads one archive page.
    assert_eq!(serve(&mut peer), None);
    assert_eq!(serve(&mut peer), Some((0, POSTS)));

    // The holder rests and a live frame with its next post is lost. A loss
    // without a name may belong to anybody, so it changes no order.
    peer.holder = POSTS + 1;
    assert!(!peer.sweep_sooner(false, 0));
    assert!(peer.lists.own_tried);
    assert!(!peer.sweep_sooner(true, 0));
    assert_eq!(serve(&mut peer), None);
    assert_eq!(
        serve(&mut peer),
        Some((0, POSTS + 1)),
        "the lost post is offered after one archive page"
    );

    // A loss before every page cuts only every second archive sweep short. One
    // round is a whole sweep, a cut one and an own-outbox page after each.
    let (mut completed, mut own_sweeps) = (0, 0);
    for _ in 0..3 * (ARCHIVE_PAGES + 3) {
        peer.sweep_sooner(true, 0);
        let archive_ends = !peer.lists.own_outbox && peer.pages + 1 == ARCHIVE_PAGES;
        own_sweeps += usize::from(serve(&mut peer).is_some());
        completed += usize::from(archive_ends);
    }
    assert_eq!((completed, own_sweeps), (3, 6));
}

#[cfg(test)]
#[test]
fn founder_archive_continues_each_holder_before_its_cursor_expires() {
    let clock = catcoms_rt::ManualClock::new(0);
    let mut peers: VecDeque<_> = (0..49).map(|peer| (peer, None)).collect();
    let mut completed = Vec::new();
    while !peers.is_empty() {
        let index = next_inventory(
            clock.monotonic_ms(),
            peers.iter().map(|(_, expiry)| (*expiry, true)),
        )
        .expect("an existing continuation has a turn even with new holders waiting");
        let (peer, expiry) = peers.remove(index).unwrap();
        if let Some(expiry) = expiry {
            assert!(
                clock.monotonic_ms() < expiry,
                "holder {peer}'s cursor expired"
            );
            completed.push(peer);
        } else {
            peers.push_back((peer, Some(clock.monotonic_ms() + CURSOR_USE_MS)));
        }
        // Each page can use its full local budget, a wire turn and the
        // stamped reply's open window. A large roster must still progress.
        clock.advance_ms(PAGE_MS + SLOT_WAIT_MS + catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS);
    }
    assert_eq!(completed, (0..49).collect::<Vec<_>>());
}

#[cfg(test)]
#[test]
fn founder_archive_leaves_room_for_a_due_continuation_and_discards_expired_claims() {
    let now = CURSOR_USE_MS;
    let rows = [
        (None, true),
        (Some(now), false),
        (Some(now + REFRESH_LEAD_MS), false),
    ];
    // The urgent valid turn is cooling down. Starting a full new page
    // would take too long and the expired cursor grants no priority.
    assert_eq!(next_inventory(now, rows.into_iter()), None);
    assert_eq!(
        next_inventory(now + 1, [rows[0], rows[1], (rows[2].0, true)].into_iter()),
        Some(2)
    );
    assert_eq!(
        next_inventory(now + REFRESH_LEAD_MS, rows.into_iter()),
        Some(0)
    );
}

fn local_deadline() -> u64 {
    SystemClock.monotonic_ms().saturating_add(REPLY_LOCAL_MS)
}

/// A queued archive read holds neither a Core loan nor a row permit. Keep its
/// FIFO position while another worker is busy, but relinquish that position
/// before handing a live frame back to the consumer of the same row.
enum ArchiveAdmission {
    Row(tokio::sync::OwnedMutexGuard<()>),
    ServeLive,
    Elapsed,
    Retired,
}

impl Recovery {
    async fn archive_admission(
        &mut self,
        work: &server_table::NativeMemberWork,
        mut scope: RequestCancellation,
        clock: &impl Clock,
        deadline: u64,
        incoming: impl std::future::Future<Output = Option<NativeChatMemberGossipEvent>>,
    ) -> ArchiveAdmission {
        let remaining = deadline.saturating_sub(clock.monotonic_ms());
        if remaining == 0 {
            return ArchiveAdmission::Elapsed;
        }
        let permit = work.foreground(scope.clone());
        let timeout = clock.sleep(Duration::from_millis(remaining));
        tokio::pin!(permit, timeout, incoming);
        loop {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return ArchiveAdmission::Retired,
                _ = &mut timeout => return ArchiveAdmission::Elapsed,
                grant = &mut permit => {
                    self.yielded_to_live = false;
                    return match grant {
                        Some(permit) if clock.monotonic_ms() < deadline => ArchiveAdmission::Row(permit),
                        Some(_) => ArchiveAdmission::Elapsed,
                        None => ArchiveAdmission::Retired,
                    };
                }
                event = &mut incoming, if self.pending_live.is_none() => {
                    let Some(event) = event else { return ArchiveAdmission::Retired };
                    self.pending_live = Some(event);
                    // A burst can interrupt one wait. On the following attempt keep
                    // the FIFO position and one original ingress event until the
                    // granted operation or expiry, then immediately deliver it.
                    if !std::mem::replace(&mut self.yielded_to_live, true) {
                        return ArchiveAdmission::ServeLive;
                    }
                }
            }
        }
    }

    async fn on_row<I: Send + 'static, T: Send + 'static>(
        &mut self,
        state: &AppState,
        source: &Source,
        mut receiver: FounderReceiver,
        deadline: u64,
        input: I,
        run: impl FnOnce(
                FounderPreparation,
                &FounderReceiver,
                &I,
                &server_table::NativeMemberWork,
            ) -> Result<T, V2MemberSaveRefusal>
            + Send
            + 'static,
    ) -> Option<(FounderReceiver, I, Result<T, V2MemberSaveRefusal>)> {
        let permit = match self
            .archive_admission(
                source.member_work(),
                source.negative(),
                &SystemClock,
                deadline,
                receiver.next(),
            )
            .await
        {
            ArchiveAdmission::Row(permit) => permit,
            ArchiveAdmission::ServeLive => {
                return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)));
            }
            ArchiveAdmission::Retired => return None,
            ArchiveAdmission::Elapsed => {
                return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)))
            }
        };
        let mut negative = source.negative();
        let capture_window =
            Duration::from_millis(deadline.saturating_sub(SystemClock.monotonic_ms()))
                .min(ROW_CAPTURE_WINDOW);
        let prepared = tokio::select! {
            biased;
            _ = negative.cancelled() => return None,
            _ = SystemClock.sleep(capture_window) => None,
            prepared = source.capture(state) => prepared,
        };
        let Some(prepared) = prepared else {
            return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)));
        };
        let work = source.member_work().clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let result = if SystemClock.monotonic_ms() >= deadline {
                Err(V2MemberSaveRefusal::Busy)
            } else {
                run(prepared, &receiver, &input, &work)
            };
            (receiver, input, result)
        })
        .await
        .ok()
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use catcoms_rt::ManualClock;
    use std::future::ready;

    #[tokio::test]
    async fn checked_archive_turn_keeps_its_place_behind_a_long_local_operation() {
        let work = server_table::NativeMemberWork::new();
        let mut recovery = Recovery::default();
        let clock = ManualClock::new(0);
        let (_owner, signal) = tokio::sync::watch::channel(false);
        let registration = RequestCancellation::new(signal, None);
        let first = work.try_background().unwrap();
        let notice = || ready(Some(NativeChatMemberGossipEvent::RecoveryNeeded(None)));
        assert!(matches!(
            recovery
                .archive_admission(&work, registration.clone(), &clock, 15_000, notice())
                .await,
            ArchiveAdmission::ServeLive
        ));
        assert!(recovery.take_live().is_some());
        let archive =
            recovery.archive_admission(&work, registration.clone(), &clock, 15_000, notice());
        tokio::pin!(archive);
        tokio::select! {
            biased;
            _ = &mut archive => panic!("the first writer still owns the row"),
            _ = ready(()) => {},
        }
        let next_writer = work.foreground(registration);
        tokio::pin!(next_writer);
        tokio::select! {
            biased;
            _ = &mut next_writer => panic!("a later writer cannot bypass the waiting reader"),
            _ = ready(()) => {},
        }
        // A periodic try_lock would still be losing at multiple tick boundaries.
        clock.advance_ms(2_400);
        drop(first);
        tokio::select! {
            biased;
            _ = &mut next_writer => panic!("the archive lost its FIFO position"),
            admitted = archive => {
                assert!(matches!(admitted, ArchiveAdmission::Row(_)));
            }
        }
        assert!(next_writer.await.is_some());
    }

    #[tokio::test]
    async fn live_input_releases_the_archive_waiter_and_original_deadlines_win() {
        let work = server_table::NativeMemberWork::new();
        let mut recovery = Recovery::default();
        let clock = ManualClock::new(0);
        let (owner, signal) = tokio::sync::watch::channel(false);
        let registration = RequestCancellation::new(signal, None);
        let first = work.try_background().unwrap();
        {
            let (send, arrive) = tokio::sync::oneshot::channel();
            let archive =
                recovery.archive_admission(&work, registration.clone(), &clock, 15_000, async {
                    arrive.await.unwrap();
                    Some(NativeChatMemberGossipEvent::RecoveryNeeded(None))
                });
            tokio::pin!(archive);
            tokio::select! {
                biased;
                _ = &mut archive => panic!("neither the frame nor the row is ready"),
                _ = ready(()) => {},
            }
            send.send(()).unwrap();
            assert!(matches!(archive.await, ArchiveAdmission::ServeLive));
        }
        assert!(recovery.take_live().is_some());
        drop(first);
        let first = work
            .try_background()
            .expect("live ingress can take the same row");

        // Only one millisecond remains from receipt when this exact reply
        // reaches admission. A second notification cannot renew the interval.
        clock.advance_ms(499);
        {
            let expiring = recovery.archive_admission(
                &work,
                registration.clone(),
                &clock,
                500,
                ready(Some(NativeChatMemberGossipEvent::RecoveryNeeded(None))),
            );
            tokio::pin!(expiring);
            tokio::select! {
                biased;
                _ = &mut expiring => panic!("the next notice cannot take a second archive turn"),
                _ = ready(()) => {},
            }
            clock.advance_ms(1);
            drop(first);
            assert!(matches!(expiring.await, ArchiveAdmission::Elapsed));
        }
        assert!(recovery.take_live().is_some());
        owner.send(true).unwrap();
        assert!(matches!(
            recovery
                .archive_admission(&work, registration, &clock, 15_000, ready(None))
                .await,
            ArchiveAdmission::Retired
        ));
        assert!(work.try_background().is_some());
    }
}
