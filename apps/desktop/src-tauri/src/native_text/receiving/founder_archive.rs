//! Automatic ordinary archive fetches for the original founder receiver.
//! Inventory and exact archive requests alternate on an existing slot
//! independent of live ancestry. One local checked turn borrows the
//! original receiver and then yields to live frames.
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

struct Peer {
    holder: NativeTextFounderArchivePeer,
    continuation: Option<NativeTextFounderArchiveContinuation>,
    cursor_due: u64,
    pages: usize,
    first_entry: usize,
    due: u64,
    quiet_delay: u64,
}

// Match the per-peer metadata reserved by App's founder Discovery provider.
const _: () = assert!(
    std::mem::size_of::<Peer>() + 2 * std::mem::size_of::<NativeTextFounderArchivePeer>() <= 256
);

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

impl Peer {
    fn restart(&mut self) {
        self.continuation = None;
        self.cursor_due = 0;
        self.pages = 0;
        self.due = SystemClock.monotonic_ms().saturating_add(RETRY_MS);
    }

    fn wait_after_sweep(&mut self, lost_live: bool, unnamed_loss: bool) {
        self.restart();
        let (wait, quiet_delay) = rest_after_sweep(self.quiet_delay, lost_live, unnamed_loss);
        self.quiet_delay = quiet_delay;
        self.due = SystemClock.monotonic_ms().saturating_add(wait);
    }

    fn rotate_first_entry(&mut self) {
        // If a page used its local budget, start at a different entry on
        // the next sweep so the entries it missed can get a turn.
        self.first_entry =
            (self.first_entry + 1) % catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE;
    }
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
    finish_by: u64,
    cursor_due: u64,
}

impl Page {
    fn action(&self) -> Option<ActionId> {
        let actions = self.checked.actions();
        (self.entry.next < actions.len())
            .then(|| actions[(self.peer.first_entry + self.entry.next) % actions.len()])
    }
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
            if peer.continuation.is_some() {
                sweeping = true;
            } else {
                (peer.due, peer.quiet_delay) =
                    bring_forward((peer.due, peer.quiet_delay), named, now);
            }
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

    /// A first page covers every loss noted before it. Later hints belong to
    /// the sweep that it starts.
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

    /// Queue a holder whose sweep ended. A long quiet delay is safe only when
    /// no live frame from it was lost since that sweep began.
    fn end_sweep(&mut self, mut peer: Peer) {
        let hints = self.take_hints(peer.holder.peer());
        peer.wait_after_sweep(hints.named, hints.unnamed);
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
                    Err(_) => self.end_sweep(peer),
                }
            }
        }
        if let Some(reply) = self.reply.take() {
            return self.open_reply(state, source, receiver, reply).await;
        }
        if let Some(page) = self.active.as_mut() {
            if SystemClock.monotonic_ms() >= page.finish_by {
                self.walk = None;
                page.entry.next = page.checked.actions().len();
            }
        }
        if let Some(walk) = self.walk.take() {
            let waiting = self.active.as_ref().map(|page| page.entry.next);
            let advanced = self.advance_walk(app, state, source, receiver, walk).await;
            if self.walk.is_none() {
                if let Some(page) = &mut self.active {
                    page.entry = page.entry.after_walk(waiting);
                }
            }
            return advanced;
        }
        if let Some(mut page) = self.active.take() {
            if page.peer.holder.is_current_cached() {
                if let Some(action) = page.action() {
                    return self
                        .fetch_original(state, source, receiver, (page, action))
                        .await;
                }
                page.peer.continuation = page.checked.into_continuation();
                page.peer.cursor_due = page.cursor_due;
                if page.peer.continuation.is_none() || page.peer.pages == MAX_PAGES {
                    page.peer.rotate_first_entry();
                    self.end_sweep(page.peer);
                } else {
                    self.peers.push_back(page.peer);
                }
            }
        }
        self.start_inventory(state, source, receiver).await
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
            let mut peer = reply.peer;
            peer.restart();
            self.peers.push_back(peer);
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
                    "founder archive opened {} offered ids",
                    checked.actions().len()
                );
                reply.peer.pages += 1;
                let opened = SystemClock.monotonic_ms();
                self.active = Some(Page {
                    peer: reply.peer,
                    checked,
                    entry: Entry::at(0),
                    finish_by: opened.saturating_add(PAGE_MS),
                    cursor_due: opened.saturating_add(CURSOR_USE_MS),
                });
            }
            Err(V2MemberSaveRefusal::Busy) if reply.wire.is_current_cached() => {
                self.reply = Some(reply);
            }
            Err(_failure) => {
                #[cfg(test)]
                eprintln!("founder archive could not open inventory: {_failure:?}");
                self.end_sweep(reply.peer);
            }
        }
        Some(receiver)
    }

    async fn fetch_original(
        &mut self,
        state: &AppState,
        source: &Source,
        receiver: FounderReceiver,
        (page, action): (Page, ActionId),
    ) -> Option<FounderReceiver> {
        let channel = source.channel();
        let (receiver, mut page, received) = self
            .on_row(
                state,
                source,
                receiver,
                page.entry.retry_until.min(page.finish_by),
                page,
                move |prepared, receiver, data, local| {
                    let probe = local.copies.probe(
                        channel,
                        action,
                        data.peer.holder.admission(),
                        SystemClock.monotonic_ms(),
                    );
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
                        Ok((request, covered.then_some(probe)))
                    } else {
                        prepared
                            .prepare_founder_archive_original(receiver, &data.checked, action)
                            .map(|request| (request, None))
                    }
                },
            )
            .await?;
        match received {
            Ok((Some(exchange), copy)) => {
                page.peer.quiet_delay = 0;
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
                return Some(receiver);
            }
            Ok((None, _)) => {}
            Err(_failure) => {
                #[cfg(test)]
                eprintln!("founder archive could not prepare {action:?}: {_failure:?}");
            }
        }
        page.entry = Entry::at(page.entry.next + 1);
        self.active = Some(page);
        Some(receiver)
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
        let may_follow = walk.remaining > 0;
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
            Ok(NativeTextFounderFrameOutcome::Retained(receipt)) => {
                #[cfg(test)]
                eprintln!(
                    "founder archive retained {:?}: {:?}",
                    receipt.action, receipt.archived
                );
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
                    self.peers.push_back(Peer {
                        holder,
                        continuation: None,
                        cursor_due: 0,
                        pages: 0,
                        first_entry: 0,
                        due: 0,
                        quiet_delay: 0,
                    });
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
        let now = SystemClock.monotonic_ms();
        for peer in &mut self.peers {
            if peer.continuation.is_some() && now >= peer.cursor_due {
                peer.restart();
            }
        }
        let Some(index) = next_inventory(
            now,
            self.peers.iter().map(|peer| {
                (
                    peer.continuation.as_ref().map(|_| peer.cursor_due),
                    peer.due <= now,
                )
            }),
        ) else {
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
                |prepared, receiver, peer, _| {
                    if let Some(continuation) = &peer.continuation {
                        prepared.continue_founder_archive_inventory(receiver, continuation)
                    } else {
                        prepared.prepare_founder_archive_inventory(receiver, &peer.holder)
                    }
                },
            )
            .await?;
        match request {
            Ok(mut request) => {
                let holder = peer.holder.peer();
                let hints = if peer.continuation.is_none() {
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
            Err(_) => self.end_sweep(peer),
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
