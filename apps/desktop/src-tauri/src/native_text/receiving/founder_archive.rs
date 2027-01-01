//! Automatic ordinary archive fetches for the original founder receiver.
//! Inventory and exact archive requests alternate on an existing slot
//! independent of live ancestry. One local checked turn borrows the
//! original receiver and then yields to live frames.
//! A holder's own posts are not in its received archive. Once it has served
//! an archive page, the same holder is asked for its own outbox as well.
use super::*;
use catcoms_app::store::{
    NativeTextFounderArchiveContinuation, NativeTextFounderArchiveInventoryReply,
    NativeTextFounderArchivePage, NativeTextFounderArchivePeer,
    NativeTextFounderDependencyResponse, NativeTextFounderOwnOutboxPosition,
};
use std::collections::VecDeque;
use tokio::task::JoinSet;

const TURN_MS: u64 = 1_000;
const RETRY_MS: u64 = 5_000;
const MAX_QUIET_MS: u64 = 60_000;
const REPLY_LOCAL_MS: u64 = 15_000;
const WALK_MS: u64 =
    DEPENDENCIES_PER_FRAME as u64 * catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS;
// A holder's cursor expires after five idle minutes. A full roster must
// leave enough turns to advance current cursors before opening new ones.
const OPEN_SWEEPS: usize = 2;
const PAGE_MS: u64 = 90_000;
// Start this clock at checked open. The provider installed the cursor
// before its ten-second wire window and our 15-second reply window.
const CURSOR_USE_MS: u64 = 270_000;
const REFRESH_LEAD_MS: u64 =
    PAGE_MS + catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS + 5 * TURN_MS;
const MAX_PAGES: usize = catcoms_app::store::NativeTextJoinedArchivedActions::MAX_INVENTORY_PAGES;
// A save or a restart can keep the holder's outbox busy for a moment.
const OWN_RETRIES: u8 = 3;

struct Peer {
    holder: NativeTextFounderArchivePeer,
    continuation: Option<NativeTextFounderArchiveContinuation>,
    cursor_due: u64,
    pages: usize,
    lists: Lists<NativeTextFounderOwnOutboxPosition>,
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

/// Which of one holder's two lists its sweep reads, and where the next part of
/// its own outbox continues. A position is opaque to this schedule.
struct Lists<P> {
    // This sweep reads the holder's own outbox instead of its archive.
    own_outbox: bool,
    // The own outbox has had its first turn on this connection.
    own_tried: bool,
    // A page of the own outbox ran out of local time before its last entry.
    own_cut: bool,
    // Own-outbox attempts that failed since one last ended normally.
    own_failures: u8,
    // Where the next own-outbox request continues. The holder keeps nothing
    // for it, so it stays usable for as long as this connection does.
    own_resume: Option<P>,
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

impl<P> Lists<P> {
    fn new() -> Self {
        Self {
            own_outbox: false,
            own_tried: false,
            own_cut: false,
            own_failures: 0,
            own_resume: None,
            first_entry: [0; 2],
        }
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

    /// Record a page whose entries all had their turn. `position` is where
    /// the own outbox continues. Returns whether this sweep ends here.
    fn finish_page(&mut self, pages: usize, more: bool, position: Option<P>) -> bool {
        // The page limit holds whatever end the holder claims.
        let finished = !more || pages == MAX_PAGES;
        if finished {
            self.rotate_first_entry();
        }
        if self.own_outbox {
            // A sweep stopped by the page limit resumes here. Its last posts
            // are the newest, and starting over would never reach them.
            self.own_resume = position;
            return finished;
        }
        // One served archive page proves the holder's approval. Its own posts
        // must not wait behind a long archive on a short connection.
        finished || !self.own_tried
    }

    /// Choose the list for this holder's next sweep. Returns whether that is
    /// its own outbox.
    fn end_sweep(&mut self, served_pages: usize, failed: bool) -> bool {
        if self.own_outbox {
            self.own_failures = if failed {
                self.own_failures.saturating_add(1)
            } else {
                0
            };
            if self.own_failures > OWN_RETRIES && served_pages == 0 {
                // Do not repeat a position that this holder keeps refusing.
                self.own_resume = None;
            }
        }
        self.own_outbox = own_outbox_follows(self.own_outbox, served_pages, self.own_failures);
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
}

struct Page {
    peer: Peer,
    checked: NativeTextFounderArchivePage,
    next: usize,
    retry_until: u64,
    finish_by: u64,
    cursor_due: u64,
}

impl Page {
    fn action(&self) -> Option<ActionId> {
        let actions = self.checked.actions();
        let first = self.peer.lists.first_entry();
        (self.next < actions.len()).then(|| actions[(first + self.next) % actions.len()])
    }

    /// Move past the entries that a full archive could not save.
    fn skip_unsaveable(&mut self, channel: u128, local: &server_table::NativeMemberWork) {
        let paused = local
            .archive_full_wait(SystemClock.monotonic_ms())
            .is_some();
        let own_outbox = self.peer.lists.own_outbox;
        let holder = self.peer.holder.admission();
        while self.action().is_some_and(|action| {
            !may_fetch(paused, own_outbox, || {
                local.copies.wanted(channel, action, holder)
            })
        }) {
            self.next += 1;
        }
    }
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

struct Walk {
    copy: Option<crate::native_text::copy_receipts::Probe>,
    replies: Vec<NativeTextFounderDependencyResponse>,
    wire: JoinSet<Option<NativeTextFounderDependencyResponse>>,
    remaining: usize,
    deadline: u64,
}

impl Walk {
    fn new(exchange: NativeTextFounderDependencyExchange, page_deadline: u64) -> Self {
        let mut walk = Self {
            copy: None,
            replies: Vec::with_capacity(DEPENDENCIES_PER_FRAME),
            wire: JoinSet::new(),
            remaining: DEPENDENCIES_PER_FRAME,
            deadline: page_deadline.min(SystemClock.monotonic_ms().saturating_add(WALK_MS)),
        };
        walk.request(exchange);
        walk
    }

    fn request(&mut self, exchange: NativeTextFounderDependencyExchange) {
        self.remaining -= 1;
        let deadline = self.deadline;
        let wait_ms = deadline
            .saturating_sub(SystemClock.monotonic_ms())
            .min(catcoms_rt::REQUEST_TIMEOUT_MS);
        self.wire.spawn(async move {
            let mut reply = tokio::select! {
                result = exchange.receive() => result.ok()?,
                _ = SystemClock.sleep(Duration::from_millis(wait_ms)) => return None,
            };
            reply.limit_archive_window(deadline);
            Some(reply)
        });
    }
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
    inventory: JoinSet<(Peer, Option<NativeTextFounderArchiveInventoryReply>)>,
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

    /// Queue a holder whose sweep ended, for its own outbox or for its next
    /// archive sweep. A long quiet delay is safe only when no live frame from
    /// it was lost since the archive sweep began.
    fn end_sweep(&mut self, mut peer: Peer, failed: bool) {
        let was_own = peer.lists.own_outbox;
        let served_pages = peer.pages;
        if peer.lists.end_sweep(served_pages, failed) {
            // Keep any loss hint. The own outbox cannot cover a lost message
            // that this holder only forwarded.
            peer.restart();
            if was_own {
                // Short retries share one page limit, so a holder cannot buy
                // more pages by failing between them.
                peer.pages = served_pages;
            }
        } else {
            let lost_live = self.lost_during_sweep.take(peer.holder.peer());
            let unnamed_loss = self.unnamed_during_sweep.take(peer.holder.peer());
            peer.wait_after_sweep(lost_live, unnamed_loss);
        }
        self.peers.push_back(peer);
    }

    pub(super) fn take_live(&mut self) -> Option<NativeChatMemberGossipEvent> {
        self.pending_live.take()
    }

    pub(super) fn is_due(&self, now: u64) -> bool {
        now >= self.due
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
            match joined {
                Ok((peer, Some(wire))) => self.reply = Some(Reply { peer, wire }),
                Ok((peer, None)) => self.end_sweep(peer, true),
                Err(_) => {}
            }
        }
        if let Some(reply) = self.reply.take() {
            return self.open_reply(state, source, receiver, reply).await;
        }
        if let Some(page) = self.active.as_mut() {
            if SystemClock.monotonic_ms() >= page.finish_by {
                self.walk = None;
                page.peer.lists.own_cut |= page.peer.lists.own_outbox && page.action().is_some();
                page.next = page.checked.actions().len();
            }
        }
        if let Some(walk) = self.walk.take() {
            let advanced = self.advance_walk(app, state, source, receiver, walk).await;
            if self.walk.is_none() {
                if let Some(page) = &mut self.active {
                    page.retry_until = local_deadline();
                }
            }
            return advanced;
        }
        if let Some(mut page) = self.active.take() {
            if page.peer.holder.is_current_cached() {
                page.skip_unsaveable(source.channel(), source.member_work());
                if let Some(action) = page.action() {
                    return self
                        .fetch_original(state, source, receiver, (page, action))
                        .await;
                }
                page.peer.continuation = page.checked.into_continuation();
                page.peer.cursor_due = page.cursor_due;
                let next = page.peer.continuation.as_ref();
                let more = next.is_some();
                let position = next.and_then(|next| next.own_outbox_position());
                let pages = page.peer.pages;
                if page.peer.lists.finish_page(pages, more, position) {
                    self.end_sweep(page.peer, false);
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
                    "founder archive opened {} offered ids, own outbox {}",
                    checked.actions().len(),
                    reply.peer.lists.own_outbox
                );
                reply.peer.pages += 1;
                let opened = SystemClock.monotonic_ms();
                self.active = Some(Page {
                    peer: reply.peer,
                    checked,
                    next: 0,
                    retry_until: local_deadline(),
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
                self.end_sweep(reply.peer, true);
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
                page.retry_until.min(page.finish_by),
                page,
                move |prepared, receiver, data, local| {
                    // Read this under the permit. A live message may have
                    // met the limit since this entry was chosen.
                    let paused = local
                        .archive_full_wait(SystemClock.monotonic_ms())
                        .is_some();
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
                        let (request, covered) = prepared.request_founder_archive_copy(
                            receiver,
                            &data.checked,
                            action,
                        )?;
                        // Uncovered originals (including our own Edit) still belong to
                        // ordinary archive recovery if the holder disconnects after answering.
                        // A full archive could not save one, so drop it unsent.
                        let request = request.filter(|_| covered || !paused);
                        Ok((request, covered.then_some(probe)))
                    } else if paused {
                        Ok((None, None))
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
                // Something new was found, so look again soon. A copy check
                // during a full-archive pause finds nothing new to save.
                if source
                    .member_work()
                    .archive_full_wait(SystemClock.monotonic_ms())
                    .is_none()
                {
                    page.peer.quiet_delay = 0;
                }
                #[cfg(test)]
                eprintln!("founder archive requested {action:?}");
                let mut walk = Walk::new(exchange, page.finish_by);
                walk.copy = copy;
                self.walk = Some(walk);
            }
            Err(V2MemberSaveRefusal::Busy) => {
                if SystemClock.monotonic_ms() < page.retry_until {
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
        page.next += 1;
        page.retry_until = local_deadline();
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
            Some(Ok(Some(reply))) => {
                #[cfg(test)]
                eprintln!("founder archive received an exact reply");
                walk.replies.push(reply);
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
                Ok(Some(create)) => source.notify_received(app, state, Some(create)).await,
                Err(V2MemberSaveRefusal::Busy) if response.is_current_cached() => {
                    walk.replies.push(response);
                    self.walk = Some(walk);
                }
                _ => {}
            }
            return Some(receiver);
        }
        // A missing parent could not be saved while the archive is full.
        let may_follow = walk.remaining > 0
            && source
                .member_work()
                .archive_full_wait(SystemClock.monotonic_ms())
                .is_none();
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
                if !walk.replies.is_empty() {
                    self.walk = Some(walk);
                }
                source
                    .notify_received(app, state, Some(receipt.projection_target))
                    .await;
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
                        lists: Lists::new(),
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
                    } else if peer.lists.own_outbox {
                        prepared.prepare_founder_own_outbox_inventory(
                            receiver,
                            &peer.holder,
                            peer.lists.own_resume,
                        )
                    } else {
                        prepared.prepare_founder_archive_inventory(receiver, &peer.holder)
                    }
                },
            )
            .await?;
        match request {
            Ok(request) => {
                let holder = peer.holder.peer();
                if peer.continuation.is_none() && !peer.lists.own_outbox {
                    // A first archive page covers every loss noted before it.
                    // Later hints belong to this new sweep and to the own
                    // outbox read that follows it.
                    self.lost_during_sweep.take(holder);
                    self.unnamed_during_sweep.take(holder);
                }
                self.requesting = Some(holder);
                self.inventory.spawn(async move {
                    let result = tokio::select! {
                        result = request.receive() => result.ok(),
                        _ = SystemClock.sleep(catcoms_rt::REQUEST_TIMEOUT) => None,
                    };
                    (peer, result)
                });
            }
            Err(V2MemberSaveRefusal::Busy) => self.peers.push_back(peer),
            Err(_) => self.end_sweep(peer, true),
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
    let mut lists = Lists::<()>::new();
    // A holder that refuses its archive gets no request for its own posts.
    assert!(!lists.end_sweep(0, true));
    // The first served page is enough, however long the archive is.
    assert!(lists.finish_page(1, true, None));
    assert!(lists.end_sweep(1, false));
    assert!(lists.finish_page(1, false, None));
    assert!(!lists.end_sweep(1, false));
    // The archive then keeps its whole sweep and the two lists alternate.
    assert!(!lists.finish_page(1, true, None));
    assert!(lists.finish_page(2, false, None));
    assert!(lists.end_sweep(2, false));

    for _ in 0..OWN_RETRIES {
        assert!(lists.end_sweep(0, true), "a brief refusal is tried again");
    }
    assert!(!lists.end_sweep(0, true));
    // Without an answer, later rounds spend one request instead of four.
    assert!(lists.end_sweep(1, false));
    assert!(!lists.end_sweep(0, true));
    // One answer restores the short retries.
    assert!(lists.end_sweep(1, false));
    assert!(!lists.end_sweep(1, false));
    assert!(lists.end_sweep(1, false));
    assert!(lists.end_sweep(0, true));
}

#[cfg(test)]
#[test]
fn founder_archive_keeps_own_outbox_order_unless_a_page_was_cut_short() {
    let mut lists = Lists::<()>::new();
    assert!(lists.finish_page(1, false, None));
    // Each archive sweep starts at a different entry.
    assert_eq!(lists.first_entry(), 1);
    assert!(lists.end_sweep(1, false));
    assert_eq!(lists.first_entry(), 0);
    assert!(lists.finish_page(1, false, None));
    assert_eq!(lists.first_entry(), 0, "a post stays before its own edit");
    lists.own_cut = true;
    assert!(lists.finish_page(1, false, None));
    assert_eq!(lists.first_entry(), 1, "a missed entry gets a turn");
    assert!(lists.finish_page(1, false, None));
    assert_eq!(lists.first_entry(), 0);
}

#[cfg(test)]
#[test]
fn founder_archive_bounds_and_resumes_an_own_outbox_with_a_huge_claimed_end() {
    use catcoms_sync::owner_v2::{
        V2MemberHistoryCursor, V2MemberHistoryPage, V2_MEMBER_HISTORY_PAGE_SPAN,
    };
    let mut lists = Lists::new();
    assert!(lists.finish_page(1, true, None));
    assert!(lists.end_sweep(1, false));
    let mut cursor = V2MemberHistoryCursor::first();
    for slice in 1..=2 {
        let mut pages = 0;
        loop {
            let page = V2MemberHistoryPage::new(cursor, u64::MAX, vec![]).unwrap();
            pages += 1;
            cursor = page.continuation().expect("the claimed end is far away");
            if lists.finish_page(pages, true, Some(cursor)) {
                break;
            }
        }
        assert_eq!(pages, MAX_PAGES);
        let read = (slice * MAX_PAGES * V2_MEMBER_HISTORY_PAGE_SPAN) as u64;
        assert_eq!(cursor.bounds(), (read, Some(u64::MAX)));
        assert_eq!(lists.own_resume, Some(cursor));
        // The archive has a turn before the next slice. The stopped sweep
        // holds no cursor, so another holder is not kept waiting for it.
        assert!(!lists.end_sweep(pages, false));
        assert_eq!(
            next_inventory(0, [(None, false), (None, true)].into_iter()),
            Some(1)
        );
        assert!(lists.end_sweep(1, false));
    }

    // A brief refusal keeps the position. A holder that refuses every retry
    // is asked from the beginning next time.
    for _ in 0..=OWN_RETRIES {
        assert_eq!(lists.own_resume, Some(cursor));
        lists.end_sweep(0, true);
    }
    assert_eq!(lists.own_resume, None);
    // A complete sweep also starts over, so later posts are found.
    assert!(lists.end_sweep(1, false));
    assert!(!lists.finish_page(1, true, Some(cursor)));
    assert!(lists.finish_page(2, false, None));
    assert_eq!(lists.own_resume, None);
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
        clock.advance_ms(PAGE_MS + catcoms_rt::REQUEST_TIMEOUT_MS + REPLY_LOCAL_MS);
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
                .min(ROW_RETRY_DELAY);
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
