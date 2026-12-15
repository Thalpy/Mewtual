use super::*;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native-scale acceptance with 20 independent TCP vaults"]
async fn native_text_twenty_members_converge_through_one_remaining_bridge() {
    partitioned_members(20).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native-scale acceptance with 50 independent TCP vaults"]
async fn native_text_fifty_members_converge_through_one_remaining_bridge() {
    partitioned_members(50).await;
}

async fn finish_join_startups(
    startups: &mut tokio::task::JoinSet<()>,
) -> Result<(), tokio::task::JoinError> {
    while let Some(finished) = startups.join_next().await {
        finished?;
    }
    Ok(())
}

#[tokio::test]
async fn scale_acceptance_observes_a_worker_panic_after_the_join_reply() {
    let (reply, selected) = tokio::sync::oneshot::channel();
    let (release, parked) = tokio::sync::oneshot::channel();
    let mut startups = tokio::task::JoinSet::new();
    startups.spawn(async move {
        reply.send(()).unwrap();
        parked.await.unwrap();
        panic!("startup failed after publishing its reply");
    });
    selected.await.unwrap();
    release.send(()).unwrap();
    assert!(finish_join_startups(&mut startups)
        .await
        .unwrap_err()
        .is_panic());
}

mod liveness;

struct Enrolled {
    _temp: tempfile::TempDir,
    founder: Desktop,
    peers: Vec<(String, PathBuf, Desktop)>,
    base: ActionId,
    parent: Original,
}

async fn enroll_members(size: usize) -> Enrolled {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let group = "Independent chat bubbles";
    let mut founder = Desktop::unlock(&root.join("founder"), None).await;

    // Give each prospective member its own native window and unlocked,
    // empty vault before the shared test process starts the group workers.
    // Keep each original desktop through its genuine Join below.
    let mut vacant = Vec::with_capacity(size - 1);
    for index in 0..size - 1 {
        let label = format!("member-{index:02}");
        let path = root.join(&label);
        let started = SystemClock.monotonic_ms();
        let peer = Desktop::unlock(&path, None).await;
        assert_eq!(peer.app.state::<AppState>().servers.lock().await.len(), 0);
        eprintln!(
            "native scale {size}: {label} unlocked an empty vault in {} ms",
            SystemClock.monotonic_ms().saturating_sub(started),
        );
        vacant.push((label, path, peer));
    }

    let request = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(request.await.unwrap());

    let mut peers: Vec<(String, PathBuf, Desktop)> = Vec::with_capacity(size - 1);
    let mut startups = tokio::task::JoinSet::new();
    for (index, (label, path, mut peer)) in vacant.into_iter().enumerate() {
        let epoch = (index + 1) as u64;
        let started = SystemClock.monotonic_ms();
        let readback = if let Some((_, _, oldest)) = peers.first() {
            Some(oldest.arm_governing_readback(epoch).await)
        } else {
            None
        };
        let armed = SystemClock.monotonic_ms();
        let invite = founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await;
        let minted = SystemClock.monotonic_ms();
        eprintln!(
            "native scale {size}: {label} prepared its invite in {} ms (readback arm {} ms, mint {} ms)",
            minted.saturating_sub(started),
            armed.saturating_sub(started),
            minted.saturating_sub(armed),
        );
        // Native IPC already returns the selected row before starting its
        // connected workers. Observe that reply within the same deadline,
        // even when this machine is hosting all the other peers' workers.
        let joined = command_after_busy_at(
            &peer.window,
            &peer.queue,
            "join_server",
            JOIN_BUSY,
            json!({
                "inviteHex":invite,"approvedHost":"127.0.0.1","displayName":"Member",
                "serverName":group,"isDm":false,"allowSwitchboards":false,
            }),
            CommandCompletion::Reply(&mut startups),
        );
        peer.row = found_value(
            timeout(LOCAL_SELECTION, joined)
                .await
                .unwrap_or_else(|_| panic!("{label} failed to select its signed Welcome")),
        );
        eprintln!(
            "native scale {size}: {label} selected its Welcome at {} ms",
            SystemClock.monotonic_ms(),
        );
        peers.push((label, path, peer));
        if index > 0 {
            // Pace each Add against one genuine old row. Its ordinary
            // governing worker requests one successor per poll interval.
            let started = SystemClock.monotonic_ms();
            peers[0]
                .2
                .await_epoch_with_readback("first admission", epoch, readback)
                .await;
            eprintln!(
                "native scale {size}: oldest peer verified epoch {epoch} in {} ms",
                SystemClock.monotonic_ms().saturating_sub(started),
            );
        }
    }
    // A resolver success must not hide a panic in the remaining work.
    timeout(LOCAL_SELECTION, finish_join_startups(&mut startups))
        .await
        .expect("the connected startup workers finish after their IPC reply")
        .expect("the connected startup workers finish without a panic");
    let epoch = (size - 1) as u64;
    let head = peers
        .last()
        .unwrap()
        .2
        .await_epoch("last member", epoch)
        .await;
    let mut identities = HashSet::new();
    let mut admissions = HashSet::new();
    for (label, _, peer) in &peers {
        assert_eq!(peer.await_epoch(label, epoch).await, head);
        let contact = peer.share().await;
        assert!(
            identities.insert(contact.peer),
            "duplicate transport identity at {label}"
        );
        assert!(
            admissions.insert(contact.admission),
            "duplicate MLS admission at {label}"
        );
    }

    let base = founder
        .save(
            "send_message",
            11,
            json!({"text":"Before the split","replyTo":null}),
        )
        .await;
    let parent = await_fresh_original(&peers[0].2, &peers[0].0, "common parent", base).await;
    assert_eq!(parent.1, founder.founder_outbox_original(base).await);
    assert!(!admissions.contains(&parent.0));
    for (label, _, peer) in peers.iter().skip(1) {
        assert_eq!(
            await_fresh_original(peer, label, "common parent", base).await,
            parent
        );
    }
    eprintln!("native scale {size}: all peers verified the common parent");
    Enrolled {
        _temp: temp,
        founder,
        peers,
        base,
        parent,
    }
}

async fn partitioned_members(size: usize) {
    let Enrolled {
        _temp,
        founder,
        mut peers,
        base,
        parent,
    } = enroll_members(size).await;
    founder.close().await;

    let (left_label, left_path, left) = peers.remove(0);
    let (right_label, right_path, right) = peers.remove(0);
    let right_writers = peers.split_off(peers.len() / 2);
    let (left_bubble, right_bubble) = tokio::join!(
        write_replies(&left, &left_label, peers, base),
        write_replies(&right, &right_label, right_writers, base),
    );
    for (holder, other) in [(&left, &right_bubble), (&right, &left_bubble)] {
        for id in other.originals.keys() {
            assert_eq!(
                selected_after_busy(holder, *id).await,
                None,
                "record crossed the partition early"
            );
        }
    }
    eprintln!("native scale {size}: both bubbles selected their own writes and verified isolation");
    let left_row = left.row.clone();
    let right_row = right.row.clone();
    left.close().await;
    right.close().await;
    eprintln!("native scale {size}: both holders closed");

    let park_left = AdmissionBarrier::new();
    let park_right = AdmissionBarrier::new();
    let left = Desktop::reopen(&left_path, Some(&park_left), &left_row).await;
    eprintln!("native scale {size}: left holder reopened");
    let right = Desktop::reopen(&right_path, Some(&park_right), &right_row).await;
    eprintln!("native scale {size}: right holder reopened");
    timeout(LOCAL_SELECTION, async {
        tokio::join!(park_left.arrived.notified(), park_right.arrived.notified());
    })
    .await
    .expect("both original live receivers must be parked before linking the archives");
    let left_contact = left.share().await;
    let right_contact = right.share().await;
    left.open_bridge_route(&right_contact).await;
    let offline = [left_bubble.offline, right_bubble.offline];
    tokio::join!(
        left.grant("left scale holder", right_contact.peer, offline),
        right.grant("right scale holder", left_contact.peer, offline),
    );
    eprintln!("native scale {size}: both live receivers parked and archive grants installed");

    // Both holders have only this TCP bridge and neither can use live
    // receive. Apply the five-client allowance per bounded inventory page.
    let span = catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE;
    let largest = left_bubble
        .originals
        .len()
        .max(right_bubble.originals.len())
        + 1;
    let bound = BRIDGE_SELECTION.saturating_mul(largest.div_ceil(span) as u32);
    assert!(right_bubble
        .originals
        .keys()
        .all(|id| !left_bubble.originals.contains_key(id)));
    let mut missing_left = right_bubble.originals.clone();
    let mut missing_right = left_bubble.originals.clone();
    let recovered = timeout(bound, async {
        tokio::join!(
            observe_missing(&left, &mut missing_left),
            observe_missing(&right, &mut missing_right),
        );
    })
    .await;
    eprintln!(
        "native scale {size}: remaining after bridge selection: left {}, right {}",
        missing_left.len(),
        missing_right.len(),
    );
    let bubbles = [&left_bubble, &right_bubble];
    if recovered.is_ok() {
        tokio::join!(
            verify_originals(&left, base, parent, bubbles),
            verify_originals(&right, base, parent, bubbles),
        );
    }
    park_left.release.notify_one();
    park_right.release.notify_one();
    left.close().await;
    right.close().await;
    assert!(
        recovered.is_ok(),
        "{size} members: missing on left {:?}, missing on right {:?}",
        missing_left
            .keys()
            .map(|id| id_hex(*id))
            .collect::<Vec<_>>(),
        missing_right
            .keys()
            .map(|id| id_hex(*id))
            .collect::<Vec<_>>(),
    );

    for (side, path, row) in [
        ("left", &left_path, &left_row),
        ("right", &right_path, &right_row),
    ] {
        let solo = Desktop::reopen(path, None, row).await;
        verify_originals(&solo, base, parent, bubbles).await;
        solo.close().await;
        eprintln!("native scale {size}: {side} holder verified its full archive alone");
    }
}

async fn verify_originals(
    holder: &Desktop,
    base: ActionId,
    parent: Original,
    bubbles: [&Partition; 2],
) {
    assert_eq!(selected_after_busy(holder, base).await, Some(parent));
    for bubble in bubbles {
        for (id, original) in &bubble.originals {
            assert_eq!(selected_after_busy(holder, *id).await, Some(*original));
        }
        assert!(holder.visible(bubble.removed).await.is_null());
    }
}

struct Partition {
    originals: BTreeMap<ActionId, Original>,
    offline: PeerId,
    removed: ActionId,
}

async fn write_replies(
    holder: &Desktop,
    holder_label: &str,
    writers: Vec<(String, PathBuf, Desktop)>,
    base: ActionId,
) -> Partition {
    let contact = holder.share().await;
    let mut authors = Vec::with_capacity(writers.len());
    for (_, _, writer) in &writers {
        authors.push(writer.share().await);
        writer.connect_once(&contact).await;
    }
    let offline = authors[0].peer;
    let mut replies = Vec::with_capacity(writers.len());
    // The whole bubble remains connected while each member submits its
    // reply. Local saves return independently of the publication workers.
    for (label, _, writer) in &writers {
        let id = writer
            .save(
                "send_message",
                12,
                json!({"text":label,"replyTo":id_hex(base)}),
            )
            .await;
        eprintln!(
            "native scale bubble {holder_label}: {label} saved reply {}",
            id_hex(id)
        );
        replies.push(id);
    }
    let mut originals = BTreeMap::new();
    let mut removed = None;
    for (index, (((label, _, writer), author), id)) in
        writers.iter().zip(authors).zip(replies).enumerate()
    {
        let original = match wait_for_fresh_original(holder, id).await {
            Ok(original) => original,
            Err(last) => {
                // Inspect only cached grants after a failed selection.
                // A fresh disk proof would queue behind the work being
                // diagnosed and could hide a live grant in the report.
                let peer = author.peer;
                let details = timeout(Duration::from_secs(5), async {
                    let state = holder.app.state::<AppState>();
                    let (selection, work) = {
                        let table = state.servers.lock().await;
                        let row = table.native(&holder.row["server"].as_u64()?)?.data();
                        let server_table::NativeSelection::Joined(selection) = &row.selection
                        else {
                            return None;
                        };
                        (selection.clone(), row.member_work.clone())
                    };
                    let offers = selection
                        .history_peer_candidates()
                        .map(|peers| (peers.contains(&peer), peers.len()));
                    Some((format!("{:p}", Arc::as_ptr(&work)), offers))
                })
                .await
                .ok()
                .flatten();
                panic!(
                    "{holder_label} missed {label}'s offline reply {} from {peer:?}. Last archive read {last:?}. Holder row and cached (author candidate, candidate count) {details:?}",
                    id_hex(id),
                );
            }
        };
        assert_eq!(original.0, author.admission);
        assert!(originals.insert(id, original).is_none());
        if index == 0 {
            let edit = writer
                .save(
                    "edit_message",
                    13,
                    json!({"messageId":id_hex(id),
                "expectedRevision":id_hex(id),"text":"Edited during the partition"}),
                )
                .await;
            let operation = format!("offline edit from {label}");
            let revision = await_fresh_original(holder, holder_label, &operation, edit).await;
            assert_eq!(revision.0, author.admission);
            assert!(originals.insert(edit, revision).is_none());
            let delete = writer
                .save(
                    "delete_message",
                    14,
                    json!({"messageId":id_hex(id),
                "expectedRevision":id_hex(edit)}),
                )
                .await;
            let operation = format!("offline delete from {label}");
            let tombstone = await_fresh_original(holder, holder_label, &operation, delete).await;
            assert_eq!(tombstone.0, author.admission);
            assert!(originals.insert(delete, tombstone).is_none());
            removed = Some(id);
        }
    }
    for (_, _, writer) in writers {
        writer.close().await;
    }
    Partition {
        originals,
        offline,
        removed: removed.unwrap(),
    }
}

async fn await_fresh_original(
    holder: &Desktop,
    label: &str,
    operation: &str,
    action: ActionId,
) -> Original {
    wait_for_fresh_original(holder, action)
        .await
        .unwrap_or_else(|observation| {
            panic!(
                "{label} never checked {operation} ({}). Archive observation: {observation:?}",
                id_hex(action),
            )
        })
}

/// Observe the scheduled write without putting foreground archive reads
/// ahead of it. Only a timely write in the original installed row earns
/// the separate readback turn. Cold reads use their own verified path.
async fn wait_for_fresh_original(
    holder: &Desktop,
    action: ActionId,
) -> Result<Original, Option<OriginalObservation>> {
    let began = SystemClock.monotonic_ms();
    let deadline = began.saturating_add(LOCAL_SELECTION.as_millis() as u64);
    let state = holder.app.state::<AppState>();
    let row = holder.row["server"].as_u64().expect("original joined row");
    let mut work = None;
    let _ = timeout(LOCAL_SELECTION, async {
        let original = work.insert(joined_work(&state, row).await);
        while original.archive_selection_time(action).is_none() {
            SystemClock.sleep(Duration::from_millis(150)).await;
        }
    })
    .await;
    let original = work.ok_or(None)?;
    let selected = original.archive_selection_time(action);
    if selected.is_none_or(|selected| selected >= deadline) {
        eprintln!(
            "archive observation on row {:p} for {} began at {began} ms, cutoff {deadline} ms, selected at {selected:?} ms",
            Arc::as_ptr(&original),
            id_hex(action),
        );
        return Err(None);
    }
    timeout(LOCAL_SELECTION, async {
        loop {
            if !Arc::ptr_eq(&original, &joined_work(&state, row).await) {
                return Err(None);
            }
            match holder.selected(action).await {
                Ok(Some(original_bytes)) => {
                    return Arc::ptr_eq(&original, &joined_work(&state, row).await)
                        .then_some(original_bytes)
                        .ok_or(None);
                }
                Err(V2MemberSaveRefusal::Busy) => {
                    SystemClock.sleep(Duration::from_millis(150)).await;
                }
                checked => return Err(Some(checked)),
            }
        }
    })
    .await
    .unwrap_or(Err(None))
}

/// A busy local row cannot prove an entry or establish its absence.
async fn selected_after_busy(holder: &Desktop, id: ActionId) -> Option<Original> {
    timeout(LOCAL_SELECTION, async {
        loop {
            match holder.selected(id).await {
                Err(V2MemberSaveRefusal::Busy) => {
                    SystemClock.sleep(Duration::from_millis(100)).await;
                }
                checked => return checked.expect("the original archive read succeeds"),
            }
        }
    })
    .await
    .expect("archive read remains busy past the local selection deadline")
}

async fn observe_missing(holder: &Desktop, missing: &mut BTreeMap<ActionId, Original>) {
    while !missing.is_empty() {
        let ids: Vec<_> = missing.keys().copied().collect();
        for id in ids {
            if let Ok(Some(original)) = holder.selected(id).await {
                assert_eq!(missing.remove(&id), Some(original));
            }
        }
        if !missing.is_empty() {
            SystemClock.sleep(Duration::from_secs(4)).await;
        }
    }
}
