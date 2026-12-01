//! Automatic ordinary archive fetches for the original founder receiver.
//! Inventory and exact archive requests alternate on an existing slot
//! independent of live ancestry. One local checked turn borrows the
//! original receiver and then yields to live frames.
use super::*;
use catcoms_app::store::{
    NativeTextFounderArchiveContinuation, NativeTextFounderArchiveInventoryReply,
    NativeTextFounderArchivePage, NativeTextFounderArchivePeer,
    NativeTextFounderDependencyResponse,
};
use std::collections::VecDeque;
use tokio::task::JoinSet;

const TURN_MS: u64 = 1_000;
const RETRY_MS: u64 = 5_000;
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
const MAX_PAGES: usize = 256;

struct Peer {
    holder: NativeTextFounderArchivePeer,
    continuation: Option<NativeTextFounderArchiveContinuation>,
    cursor_due: u64,
    pages: usize,
    first_entry: usize,
    due: u64,
}

// Match the per-peer metadata reserved by App's founder Discovery provider.
const _: () = assert!(
    std::mem::size_of::<Peer>() + 2 * std::mem::size_of::<NativeTextFounderArchivePeer>() <= 256
);

impl Peer {
    fn restart(&mut self) {
        self.continuation = None;
        self.cursor_due = 0;
        self.pages = 0;
        self.due = SystemClock.monotonic_ms().saturating_add(RETRY_MS);
    }

    fn finish_sweep(&mut self) {
        // If a page used its local budget, start at a different entry on
        // the next sweep so the entries it missed can get a turn.
        self.first_entry =
            (self.first_entry + 1) % catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE;
        self.restart();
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
        (self.next < actions.len())
            .then(|| actions[(self.peer.first_entry + self.next) % actions.len()])
    }
}

struct Reply {
    peer: Peer,
    wire: NativeTextFounderArchiveInventoryReply,
}

struct Walk {
    replies: Vec<NativeTextFounderDependencyResponse>,
    wire: JoinSet<Option<NativeTextFounderDependencyResponse>>,
    remaining: usize,
    deadline: u64,
}

impl Walk {
    fn new(exchange: NativeTextFounderDependencyExchange, page_deadline: u64) -> Self {
        let mut walk = Self {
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
    peers: VecDeque<Peer>,
    active: Option<Page>,
    reply: Option<Reply>,
    walk: Option<Walk>,
    inventory: JoinSet<(Peer, Option<NativeTextFounderArchiveInventoryReply>)>,
    due: u64,
}

impl Recovery {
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
        if let Some(Ok((mut peer, reply))) = self.inventory.try_join_next() {
            if let Some(wire) = reply {
                self.reply = Some(Reply { peer, wire });
            } else {
                peer.restart();
                self.peers.push_back(peer);
            }
        }
        if let Some(reply) = self.reply.take() {
            return self.open_reply(state, source, receiver, reply).await;
        }
        if let Some(page) = self.active.as_mut() {
            if SystemClock.monotonic_ms() >= page.finish_by {
                self.walk = None;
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
                if let Some(action) = page.action() {
                    return self
                        .fetch_original(state, source, receiver, (page, action))
                        .await;
                }
                page.peer.continuation = page.checked.into_continuation();
                page.peer.cursor_due = page.cursor_due;
                if page.peer.continuation.is_none() || page.peer.pages == MAX_PAGES {
                    page.peer.finish_sweep();
                }
                self.peers.push_back(page.peer);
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
        let (receiver, mut reply, read) = on_row(
            state,
            source,
            receiver,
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
                reply.peer.restart();
                self.peers.push_back(reply.peer);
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
        let (receiver, mut page, received) = on_row(
            state,
            source,
            receiver,
            page,
            move |prepared, receiver, data, _| {
                prepared.prepare_founder_archive_original(receiver, &data.checked, action)
            },
        )
        .await?;
        match received {
            Ok(Some(exchange)) => {
                #[cfg(test)]
                eprintln!("founder archive requested {action:?}");
                self.walk = Some(Walk::new(exchange, page.finish_by));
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
            Ok(None) => {}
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
        let may_follow = walk.remaining > 0;
        let (receiver, response, result) = on_row(
            state,
            source,
            receiver,
            response,
            move |prepared, receiver, reply, local| {
                let result = prepared
                    .recover_founder_dependency_with_followup(receiver, reply, may_follow, local);
                if let Ok(NativeTextFounderFrameOutcome::Retained(receipt)) = &result {
                    note_founder_archive_change(local, receipt);
                    #[cfg(test)]
                    if receipt.archived == Some(true) {
                        local.record_archive_selection(receipt.action, SystemClock.monotonic_ms());
                    }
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
            Err(V2MemberSaveRefusal::Busy | V2MemberSaveRefusal::ReceiveCapacity) => {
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
                    });
                }
            }
        }
        self.peers.retain(|peer| peer.holder.is_current_cached());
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
        let (receiver, mut peer, request) = on_row(
            state,
            source,
            receiver,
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
            Ok(request) => {
                self.inventory.spawn(async move {
                    let result = tokio::select! {
                        result = request.receive() => result.ok(),
                        _ = SystemClock.sleep(catcoms_rt::REQUEST_TIMEOUT) => None,
                    };
                    (peer, result)
                });
            }
            Err(V2MemberSaveRefusal::Busy) => self.peers.push_back(peer),
            Err(_) => {
                peer.restart();
                self.peers.push_back(peer);
            }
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

async fn on_row<I: Send + 'static, T: Send + 'static>(
    state: &AppState,
    source: &Source,
    receiver: FounderReceiver,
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
    let Some(permit) = source.member_work().try_background() else {
        return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)));
    };
    let mut negative = source.negative();
    let prepared = tokio::select! {
        biased;
        _ = negative.cancelled() => None,
        _ = SystemClock.sleep(FOUNDER_CAPTURE_RETRY_DELAY) => None,
        prepared = source.capture(state) => prepared,
    };
    let Some(prepared) = prepared else {
        return Some((receiver, input, Err(V2MemberSaveRefusal::Busy)));
    };
    let work = source.member_work().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let result = run(prepared, &receiver, &input, &work);
        (receiver, input, result)
    })
    .await
    .ok()
}
