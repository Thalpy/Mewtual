//! Document traffic has its own inbox on the membership's existing mesh.
//! A complete founder pass starts at the first signed revision after reopening.
//! Periodic passes cover missed gossip without asking a reader to repair history.
use super::{connected::Source, AppState};
use crate::server_table::NativeMemberWork;
use catcoms_app::store::{
    NativeWikiAction, NativeWorkspaceChange, NativeWorkspaceSender, NativeWorkspaceSession,
    V2MemberSaveRefusal,
};
use catcoms_net::{NativeWorkspaceEvent, NativeWorkspaceFrame};
use catcoms_rt::{Clock, OsCryptoRng, PublishSubmission, RequestCancellation, SystemClock};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tauri::Manager;

use catcoms_replication::WorkspaceDocument;

/// Mock desktops on separate networks cannot hear each other's LAN beacons or
/// obtain a public route from their loopback-only listeners. Their explicitly
/// joined TCP paths still use normal bilateral Discovery and workspace sync.
#[cfg(test)]
pub(super) struct IsolatedPeerNetwork;

const IDLE: Duration = Duration::from_secs(60);
const BACKOFF: Duration = Duration::from_secs(2);
const PACE: Duration = Duration::from_millis(250);
const RECEIVE_TURN_MS: u64 = 10_000;

/// Only a local mutation makes empty journal tails due. Peer arrivals retain
/// their own coalesced flag until the publisher has a live subscriber.
async fn wait(work: &NativeMemberWork, delay: Duration, scope: &mut RequestCancellation) -> bool {
    tokio::select! {
        biased;
        _ = scope.cancelled() => false,
        _ = work.workspace_wake.notified() => work.workspace_mutation.swap(false, Ordering::AcqRel),
        _ = SystemClock.sleep(delay) => false,
    }
}

fn schedule_peer_replay<const N: usize>(
    cursors: [usize; N],
    pending: &mut [bool; N],
    ready_at: &mut [u64; N],
) {
    for (index, cursor) in cursors.into_iter().enumerate() {
        if cursor > 0 {
            pending[index] = true;
            ready_at[index] = 0;
        }
    }
}

async fn open(
    state: &AppState,
    source: &Arc<Source>,
    founder: bool,
) -> Option<NativeWorkspaceSession> {
    let channel = source.channel();
    let scope = source.negative();
    // A new subscription must eventually enter even while restored chat
    // history is continuously using this row. No permit survives mesh.open().
    let guard = source.member_work().foreground(scope.clone()).await?;
    let retained = source.clone();
    let prepared = if founder {
        let (guard, ready) = source.foreground_founder(state, guard).await.ok()?;
        let contacts = Arc::downgrade(&source.founder_archive_peers);
        tauri::async_runtime::spawn_blocking(move || {
            let _guard = (guard, retained);
            ready.prepare_workspace_subscription(channel, contacts, scope)
        })
        .await
        .ok()?
        .ok()?
    } else {
        let (ready, row) = super::membership::capture_joined_command(state, source)
            .await
            .ok()?;
        tauri::async_runtime::spawn_blocking(move || {
            let _guard = (guard, retained);
            ready.prepare_workspace_subscription(&row, channel, scope)
        })
        .await
        .ok()?
        .ok()?
    };
    prepared
        .open_with_discovery(Some(state.endpoint_dials.clone()))
        .await
        .ok()
}

async fn enable_discovery(
    state: &AppState,
    source: &Arc<Source>,
    founder: bool,
    registration: Option<catcoms_app::store::NativeDiscoveryRegistration>,
    mut scope: RequestCancellation,
) {
    let Some(registration) = registration else {
        scope.cancelled().await;
        return;
    };
    let channel = source.channel();
    while !scope.is_cancelled() {
        let attempt = async {
            let caller = scope.clone();
            let guard = source.member_work().foreground(caller.clone()).await?;
            if founder {
                let ready = source.capture(state).await?;
                tauri::async_runtime::spawn_blocking(move || {
                    let _guard = guard;
                    ready.sign_founder_contact(channel, &caller)
                })
                .await
                .ok()?
                .ok()
            } else {
                let (ready, row) = super::membership::capture_joined_command(state, source)
                    .await
                    .ok()?;
                tauri::async_runtime::spawn_blocking(move || {
                    let _guard = guard;
                    ready.sign_member_contact(&row, &caller)
                })
                .await
                .ok()?
                .ok()
            }
        };
        if attempt
            .await
            .is_some_and(|card| !scope.is_cancelled() && registration.install(&card))
        {
            tracing::debug!("automatic discovery installed the current member contact");
            break;
        }
        tokio::select! { _=scope.cancelled()=>return, _=SystemClock.sleep(BACKOFF)=>{} }
    }
    let Some(config) = registration.active() else {
        return;
    };
    while !scope.is_cancelled() {
        if config.needs_cache_io() {
            let work = async {
                let guard = if config.needs_restore() {
                    source.member_work().foreground(scope.clone()).await?
                } else {
                    source.member_work().try_background()?
                };
                let params = config.clone();
                let caller = scope.clone();
                if founder {
                    let ready = source.capture(state).await?;
                    tauri::async_runtime::spawn_blocking(move || {
                        let _guard = guard;
                        ready.workspace_wiki(
                            NativeWikiAction::PeerRoutes(&params),
                            &caller,
                            &SystemClock,
                        )
                    })
                    .await
                    .ok()?
                    .ok()?;
                } else {
                    let (ready, row) = super::membership::capture_joined_command(state, source)
                        .await
                        .ok()?;
                    tauri::async_runtime::spawn_blocking(move || {
                        let _guard = guard;
                        ready.workspace_wiki(
                            &row,
                            &caller,
                            NativeWikiAction::PeerRoutes(&params),
                            &SystemClock,
                            &mut OsCryptoRng,
                        )
                    })
                    .await
                    .ok()?
                    .ok()?;
                }
                Some(())
            };
            let _ = work.await;
        }
        tokio::select! {_=scope.cancelled()=>return,_=SystemClock.sleep(Duration::from_secs(4))=>{}}
    }
}

async fn publish(
    source: &Arc<Source>,
    state: &AppState,
    founder: bool,
    session: NativeWorkspaceSender,
    mut scope: RequestCancellation,
) {
    let journals = WorkspaceDocument::ON_MESH
        .map(|_| Arc::new(catcoms_app::store::NativeWorkspaceJournal::default()));
    let mut cursors = [0; WorkspaceDocument::ON_MESH.len()];
    let mut slot = 0;
    let mut ready_at = [0u64; WorkspaceDocument::ON_MESH.len()];
    let mut replay_at = [None; WorkspaceDocument::ON_MESH.len()];
    let mut replay_for_peer = [false; WorkspaceDocument::ON_MESH.len()];
    let mut next_peer_replay = 0;
    let mut profile_dirty = 0u64;
    let mut next_profile = 0;
    let mut prefer_change = true;
    #[cfg(test)]
    let mut last_interest = None;
    while !scope.is_cancelled() {
        let changed = source
            .member_work()
            .profile_changes
            .swap(0, Ordering::AcqRel);
        if changed != 0 {
            profile_dirty |= changed;
            ready_at[WorkspaceDocument::Profiles.index()] = 0;
        }
        let interested = session.has_subscriber();
        #[cfg(test)]
        if last_interest.replace(interested) != Some(interested)
            && std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some()
        {
            eprintln!("workspace founder={founder} has subscriber={interested}");
        }
        if !interested {
            if wait(source.member_work(), BACKOFF, &mut scope).await {
                ready_at.fill(0);
            }
            continue;
        }
        // Each document has its own tail, full-replay deadline and error delay.
        // New readers still receive a completed calendar while (for example)
        // one file revision is awaiting disk recovery.
        let now = SystemClock.monotonic_ms();
        let peer_replay = &source.member_work().workspace_peer_replay;
        if now >= next_peer_replay && peer_replay.swap(false, Ordering::AcqRel) {
            // A joining member can miss packets sent before its grant. Finish
            // any pass in flight before replaying its prefix. Repeated joins
            // coalesce and cannot keep a long journal parked at revision zero.
            schedule_peer_replay(cursors, &mut replay_for_peer, &mut ready_at);
            next_peer_replay = now.saturating_add(10_000);
        }
        let Some(index) = (0..cursors.len())
            .map(|n| (slot + n) % cursors.len())
            .find(|&i| ready_at[i] <= now)
        else {
            let mut next = ready_at.iter().min().copied().unwrap_or(now);
            if peer_replay.load(Ordering::Acquire) {
                next = next.min(next_peer_replay);
            }
            if wait(
                source.member_work(),
                Duration::from_millis(next.saturating_sub(now)),
                &mut scope,
            )
            .await
            {
                ready_at.fill(0);
            }
            continue;
        };
        slot = (index + 1) % cursors.len();
        if replay_at[index].is_some_and(|deadline| now >= deadline) {
            cursors[index] = 0;
            replay_at[index] = None;
            replay_for_peer[index] = false;
        }
        // Once a live subscriber and a due document exist, queue one local
        // turn. On a returning founder, two peers catching up can keep a
        // try-lock busy for an entire journal pass. The permit pays only
        // this one export and is released before the network submit.
        let Some(guard) = source.member_work().foreground(scope.clone()).await else {
            break;
        };
        let original = scope.clone();
        // Give each document one bounded turn. A full or damaged journal cannot
        // keep the other tabs from catching up with this membership.
        let kind = WorkspaceDocument::ON_MESH[index];
        // Alternate a targeted update with ordinary catch-up when both are due.
        // Rotation keeps a repeatedly edited slot from starving another writer.
        let targeted = kind == WorkspaceDocument::Profiles && prefer_change && profile_dirty != 0;
        let cursor = if targeted {
            ((profile_dirty.rotate_right(next_profile).trailing_zeros() + next_profile) % 64)
                as usize
        } else {
            cursors[index]
        };
        #[cfg(test)]
        let relay_probe = if targeted {
            profile_receive_probe(state, kind).filter(|probe| {
                probe.slot.get() == Some(&(cursor as u8)) && probe.wakes.load(Ordering::SeqCst) != 0
            })
        } else {
            None
        };
        let pass = journals[kind.index()].clone();
        let retained = source.clone();
        let result = if founder {
            let capture = tokio::select! {
                biased;
                _ = scope.cancelled() => break,
                capture = source.foreground_founder(state, guard) => capture,
            };
            let Ok((guard, ready)) = capture else { break };
            tauri::async_runtime::spawn_blocking(move || {
                let _guard = (guard, retained);
                ready.workspace_wiki(
                    NativeWikiAction::ExportFounderDocument(kind, &pass, cursor),
                    &original,
                    &SystemClock,
                )
            })
            .await
        } else {
            let Ok((ready, row)) = super::membership::capture_joined_command(state, source).await
            else {
                drop(guard);
                if wait(source.member_work(), BACKOFF, &mut scope).await {
                    ready_at.fill(0);
                }
                continue;
            };
            tauri::async_runtime::spawn_blocking(move || {
                let _guard = (guard, retained);
                ready.workspace_wiki(
                    &row,
                    &original,
                    NativeWikiAction::ExportFounderDocument(kind, &pass, cursor),
                    &SystemClock,
                    &mut OsCryptoRng,
                )
            })
            .await
        };
        let Ok(Ok(reply)) = result else {
            #[cfg(test)]
            eprintln!("workspace publication founder={founder} {kind:?} revision {cursor} was refused: {result:?}");
            ready_at[index] = now.saturating_add(BACKOFF.as_millis() as u64);
            continue;
        };
        #[cfg(test)]
        if let Some(frame) = reply.founder_packet() {
            if cursor < frame.log_len
                || (kind == WorkspaceDocument::Wiki
                    && std::env::var_os("MEWTUAL_DISCOVERY_TRACE").is_some())
            {
                eprintln!(
                    "workspace publication founder={founder} {kind:?} revision {cursor}/{} bytes {:?}",
                    frame.log_len,
                    frame.packet.as_ref().map(Vec::len)
                );
            }
        }
        let Some(frame) = reply.founder_packet() else {
            break;
        };
        if kind == WorkspaceDocument::Profiles {
            prefer_change = !targeted;
        }
        if targeted && frame.packet.is_none() {
            profile_dirty &= !(1u64 << cursor);
            ready_at[index] = 0;
            continue;
        }
        if cursor >= frame.log_len {
            drop(reply);
            if std::mem::take(&mut replay_for_peer[index]) {
                cursors[index] = 0;
                replay_at[index] = None;
                ready_at[index] = 0;
                continue;
            }
            // A save wakes the tail immediately. The slower full pass covers
            // peers which subscribed later or lost an earlier revision.
            let deadline = replay_at[index].get_or_insert_with(|| {
                now.saturating_add(if kind == WorkspaceDocument::Profiles {
                    600_000
                } else {
                    IDLE.as_millis() as u64
                })
            });
            ready_at[index] = if kind == WorkspaceDocument::Profiles && profile_dirty != 0 {
                0
            } else {
                *deadline
            };
            continue;
        }
        // The old preview saved some member-only operations with no remote
        // semantic proof. Skip those positions; a later admitted revision
        // must still reach its peers.
        if frame.packet.is_none() {
            cursors[index] += 1;
            if wait(source.member_work(), PACE, &mut scope).await {
                ready_at.fill(0);
            }
            continue;
        }
        let submitted = session.submit(&reply).await;
        if !matches!(submitted, Ok(PublishSubmission::Submitted)) {
            tracing::debug!(?kind, cursor, ?submitted, "workspace publication deferred");
            drop(reply);
            ready_at[index] = now.saturating_add(BACKOFF.as_millis() as u64);
            continue;
        }
        #[cfg(test)]
        if let Some(probe) = relay_probe {
            probe.relayed.notify_one();
        }
        drop(reply);
        if kind == WorkspaceDocument::Profiles {
            profile_dirty &= !(1u64 << cursor);
            next_profile = (cursor as u32 + 1) % 64;
        }
        if !targeted {
            cursors[index] += 1;
        }
        if wait(source.member_work(), PACE, &mut scope).await {
            ready_at.fill(0);
        }
    }
}

pub(super) async fn founder<R: tauri::Runtime>(app: &tauri::AppHandle<R>, source: &Arc<Source>) {
    synchronize(app, source, true).await;
}
pub(super) async fn joined<R: tauri::Runtime>(app: &tauri::AppHandle<R>, source: &Arc<Source>) {
    synchronize(app, source, false).await;
}

async fn synchronize<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: &Arc<Source>,
    founder: bool,
) {
    let state = app.state::<AppState>();
    let mut outer = source.negative();
    let notices = catcoms_app::store::NativeWorkspaceNotices::default();
    while !outer.is_cancelled() {
        let Some(mut session) = open(&state, source, founder).await else {
            wait(source.member_work(), BACKOFF, &mut outer).await;
            continue;
        };
        let journals =
            Arc::new(WorkspaceDocument::ON_MESH.map(|_| {
                catcoms_app::store::NativeWorkspaceJournal::with_notices(notices.clone())
            }));
        // Drain fragments even while a previous document is waiting on the
        // selected member or disk. Completed frames retain their original
        // mesh byte credit and their exact live carrier through persistence.
        let (tx, mut rx) = tokio::sync::mpsc::channel(WorkspaceDocument::ON_MESH.len());
        // Reserve space before writing. A busy row can have one queued and
        // one publishing completion, neither of which retains the paid frame.
        let (committed_tx, committed_rx) = tokio::sync::mpsc::channel(1);
        let sending = publish(
            source,
            &state,
            founder,
            session.sender(),
            session.scope.clone(),
        );
        #[cfg(test)]
        if app.try_state::<IsolatedPeerNetwork>().is_some() {
            session.discovery = None;
        }
        let discovery = enable_discovery(
            &state,
            source,
            founder,
            session.discovery.take(),
            session.scope.clone(),
        );
        let mut receiver_life = session.scope.clone();
        let completion_life = session.scope.clone();
        let ingest = async {
            while let Some(event) = session.next().await {
                if let NativeWorkspaceEvent::Frame(frame) = event {
                    if session.owns_frame(&frame) && tx.send(frame).await.is_err() {
                        break;
                    }
                }
            }
            drop(tx);
        };
        let persist = async {
            loop {
                let ticket = tokio::select! {
                    biased;
                    _ = receiver_life.cancelled() => break,
                    ticket = committed_tx.reserve() => match ticket {
                        Ok(ticket) => ticket,
                        Err(_) => break,
                    },
                };
                let frame = tokio::select! {
                    biased;
                    _ = receiver_life.cancelled() => break,
                    next = rx.recv() => match next {
                        Some(frame) => frame,
                        None => break,
                    },
                };
                if let Some(change) = receive(&state, source, founder, &journals, frame).await {
                    ticket.send(change);
                }
            }
            drop(committed_tx);
            rx.close();
        };
        let finish = publish_received(app, &state, source, committed_rx, completion_life);
        tokio::select! {_=sending=>{},_=discovery=>{},_=async{tokio::join!(ingest,persist,finish);}=>{}}
    }
}

struct ReceivedWorkspaceChange {
    kind: WorkspaceDocument,
    change: NativeWorkspaceChange,
    #[cfg(test)]
    probe: Option<Arc<super::tests::ProfileReceiveProbe>>,
}

async fn receive(
    state: &AppState,
    source: &Arc<Source>,
    founder: bool,
    journals: &Arc<[catcoms_app::store::NativeWorkspaceJournal; WorkspaceDocument::ON_MESH.len()]>,
    frame: NativeWorkspaceFrame,
) -> Option<ReceivedWorkspaceChange> {
    let frame = Arc::new(frame);
    let scope = frame.constrain(source.negative());
    // A busy vault gets another full journal pass. Release a paid frame after
    // one bounded turn so unrelated authors and tabs can continue meanwhile.
    let end = SystemClock.monotonic_ms().saturating_add(RECEIVE_TURN_MS);
    let (kind, reply) = loop {
        if scope.is_cancelled() || SystemClock.monotonic_ms() >= end {
            return None;
        }
        // A fully assembled and budgeted frame gets one FIFO turn, including
        // when chat history is continuously active. Its original live carrier
        // and the selected row remain mandatory at every write.
        let remaining = Duration::from_millis(end.saturating_sub(SystemClock.monotonic_ms()));
        let guard = tokio::select! {
            biased;
            _ = SystemClock.sleep(remaining) => return None,
            permit = source.member_work().foreground(scope.clone()) => permit?,
        };
        let current_frame = frame.clone();
        let current_scope = scope.clone();
        let journals = journals.clone();
        let retained = source.clone();
        let result = if founder {
            let Some(ready) = source.capture(state).await else {
                drop(guard);
                SystemClock.sleep(PACE).await;
                continue;
            };
            tauri::async_runtime::spawn_blocking(move || {
                let _guard = (guard, retained);
                let (_, _, wire) = current_frame
                    .current_data()
                    .ok_or(V2MemberSaveRefusal::Stale)?;
                let kind = kind_from_wire(wire)?;
                let reply = ready.workspace_wiki(
                    NativeWikiAction::ReceiveDocument(kind, &journals[kind.index()], wire),
                    &current_scope,
                    &SystemClock,
                )?;
                Ok::<_, V2MemberSaveRefusal>((kind, reply))
            })
            .await
        } else {
            let (ready, row) = match super::membership::capture_joined_command(state, source).await
            {
                Ok(selected) => selected,
                Err(super::membership::BUSY) => {
                    drop(guard);
                    // A capture can own its UI observation while another operation
                    // holds the physical metadata slot. Reacquire before the cut.
                    SystemClock.sleep(PACE).await;
                    continue;
                }
                Err(_) => return None,
            };
            tauri::async_runtime::spawn_blocking(move || {
                let _guard = (guard, retained);
                let (_, _, wire) = current_frame
                    .current_data()
                    .ok_or(V2MemberSaveRefusal::Stale)?;
                let kind = kind_from_wire(wire)?;
                let reply = ready.workspace_wiki(
                    &row,
                    &current_scope,
                    NativeWikiAction::ReceiveDocument(kind, &journals[kind.index()], wire),
                    &SystemClock,
                    &mut OsCryptoRng,
                )?;
                Ok::<_, V2MemberSaveRefusal>((kind, reply))
            })
            .await
        };
        match result {
            Ok(Ok(saved)) => break saved,
            Ok(Err(V2MemberSaveRefusal::Busy)) => {}
            _ => {
                // Diagnostics carry no group, endpoint, contents, or retained
                // command token. Genuine retirement invalidates this exact frame.
                tracing::debug!(
                    source_current = !source.negative().is_cancelled(),
                    carrier_current = !scope.is_cancelled(),
                    "workspace update deferred until a later signed journal pass"
                );
                #[cfg(test)]
                eprintln!("workspace receive refused {result:?}, frame {:?}, source live {}, carrier live {}", frame.current_data().map(|(_,_,wire)|(kind_from_wire(wire),wire.len())), !source.negative().is_cancelled(), !scope.is_cancelled());
                return None;
            }
        }
        SystemClock.sleep(PACE).await;
    };
    // A successful write passes only its effects and exact publication
    // observation to the reserved lane. Release both allocations before a
    // busy publication can wait, even if persistence used the entire turn.
    #[cfg(test)]
    let slot = reply.profile_publication_slot();
    let change = reply.into_received_change();
    drop(frame);
    #[cfg(test)]
    let probe = profile_receive_probe(state, kind).filter(|probe| {
        if change.is_some() {
            if slot.is_some_and(|slot| probe.slot.set(slot).is_ok()) {
                probe.receive_deadline.set(end).unwrap();
                return true;
            }
        } else if probe.watch_duplicate.load(Ordering::SeqCst) {
            probe.duplicate.notify_one();
        }
        false
    });
    change.map(|change| ReceivedWorkspaceChange {
        kind,
        change,
        #[cfg(test)]
        probe,
    })
}

#[cfg(test)]
fn profile_receive_probe(
    state: &AppState,
    kind: WorkspaceDocument,
) -> Option<Arc<super::tests::ProfileReceiveProbe>> {
    if kind != WorkspaceDocument::Profiles {
        return None;
    }
    state
        .native_text
        .profile_receive_probe
        .lock()
        .unwrap()
        .clone()
}

async fn publish_received<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    source: &Source,
    mut inbox: tokio::sync::mpsc::Receiver<ReceivedWorkspaceChange>,
    mut scope: RequestCancellation,
) {
    loop {
        let next = tokio::select! {
            biased;
            _ = scope.cancelled() => return,
            next = inbox.recv() => next,
        };
        let Some(next) = next else { return };
        let ReceivedWorkspaceChange {
            kind,
            change,
            #[cfg(test)]
            probe,
        } = next;
        #[cfg(test)]
        if let Some(probe) = &probe {
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = probe.saved.wait_once() => {}
            }
        }
        // This is already durable. A temporary fence conflict can defer the
        // effects to a later turn until the original publication scope retires.
        loop {
            let result = tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                result = source.publish_workspace_change(app, state, kind, &change) => result,
            };
            match result {
                Ok(()) => {
                    #[cfg(test)]
                    if let Some(probe) = &probe {
                        probe.wakes.fetch_add(1, Ordering::SeqCst);
                    }
                    break;
                }
                Err(V2MemberSaveRefusal::Busy) =>
                {
                    #[cfg(test)]
                    if let Some(probe) = &probe {
                        probe.busy.notify_one();
                    }
                }
                Err(_) => {
                    tracing::debug!(?kind, "saved workspace receive lost its publication scope");
                    break;
                }
            }
            tokio::select! {
                biased;
                _ = scope.cancelled() => return,
                _ = SystemClock.sleep(PACE) => {}
            }
        }
    }
}

// The outer type selects a bounded workspace domain. The issuing
// runtime opens the ciphertext and verifies that exact inner type before I/O.
fn kind_from_wire(wire: &[u8]) -> Result<WorkspaceDocument, V2MemberSaveRefusal> {
    if wire.len() > catcoms_storage::pad::OP_PAD_CEILING + 1024 {
        return Err(V2MemberSaveRefusal::Failed);
    }
    let op =
        catcoms_replication::SealedOp::decode(wire).map_err(|_| V2MemberSaveRefusal::Failed)?;
    if op.doc_type == WorkspaceDocument::Profiles.doc_type()
        && op.doc_id == catcoms_replication::member_profile::DOCUMENT
    {
        return Ok(WorkspaceDocument::Profiles);
    }
    WorkspaceDocument::from_doc_type(op.doc_type).ok_or(V2MemberSaveRefusal::Failed)
}

#[cfg(test)]
mod replay_scheduling_tests {
    use super::*;

    #[test]
    fn repeated_profile_edits_wake_only_their_own_slots() {
        let work = NativeMemberWork::new();
        work.wake_profile(0);
        work.wake_profile(63);
        work.wake_profile(0);
        assert_eq!(
            work.profile_changes.swap(0, Ordering::AcqRel),
            1 | (1u64 << 63)
        );
        assert!(!work.workspace_mutation.load(Ordering::Acquire));
        assert!(!work.workspace_peer_replay.load(Ordering::Acquire));
    }

    #[test]
    fn a_new_reader_only_replays_previously_walked_prefixes() {
        // Empty, active, still awaiting its first export, and already at tail.
        let mut deadlines = [60_000, 0, 2_000, 50_000];
        let mut pending = [false; 4];
        schedule_peer_replay([0, 3, 0, 1], &mut pending, &mut deadlines);
        assert_eq!(deadlines, [60_000, 0, 2_000, 0]);
        assert_eq!(pending, [false, true, false, true]);
    }

    #[tokio::test]
    async fn a_peer_wake_preserves_a_concurrent_local_save() {
        let work = NativeMemberWork::new();
        let (_stop, signal) = tokio::sync::watch::channel(false);
        let mut scope = RequestCancellation::new(signal, None);
        work.request_workspace_replay();
        assert!(!wait(&work, IDLE, &mut scope).await);
        assert!(work.workspace_peer_replay.swap(false, Ordering::AcqRel));

        work.request_workspace_replay();
        work.wake_workspace_tail();
        assert!(wait(&work, Duration::ZERO, &mut scope).await);
        assert!(!wait(&work, Duration::ZERO, &mut scope).await);
        assert!(work.workspace_peer_replay.load(Ordering::Acquire));
    }
}
