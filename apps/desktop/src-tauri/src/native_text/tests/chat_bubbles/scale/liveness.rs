//! Real native Chat V2 contention acceptance, distinct from the existing partition tests.
//! All original IPC workers are polled together; each vault has its own row and queue.
//! No transport, authorization, archive, resource-limit or retry-token test bypass.
use super::*;
use std::{
    future::{poll_fn, Future},
    task::Poll,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native concurrent-send acceptance with 3 independent TCP vaults"]
async fn native_text_3_members_concurrent_sends() {
    concurrent_sends(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native concurrent-send acceptance with 8 independent TCP vaults"]
async fn native_text_8_members_concurrent_sends() {
    concurrent_sends(8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native concurrent-send acceptance with 20 independent TCP vaults"]
async fn native_text_20_members_concurrent_sends() {
    concurrent_sends(20).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scheduled native concurrent-send acceptance with 50 independent TCP vaults"]
async fn native_text_50_members_concurrent_sends() {
    concurrent_sends(50).await;
}

// Poll every outstanding future on the same turn, retaining results in input order.
// Desktop fixtures need not be Send, and no new crate or detached test task is needed.
// A ready future is dropped and never polled a second time.
async fn collect_all<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut pending: Vec<_> = futures.into_iter().map(Box::pin).map(Some).collect();
    let mut results: Vec<_> = (0..pending.len()).map(|_| None).collect();
    poll_fn(|cx| {
        let mut complete = true;
        for (slot, result) in pending.iter_mut().zip(&mut results) {
            if let Some(work) = slot {
                match work.as_mut().poll(cx) {
                    Poll::Ready(value) => {
                        *result = Some(value);
                        *slot = None;
                    }
                    Poll::Pending => complete = false,
                }
            }
        }
        if complete {
            Poll::Ready(
                results
                    .iter_mut()
                    .map(|result| result.take().unwrap())
                    .collect(),
            )
        } else {
            Poll::Pending
        }
    })
    .await
}

#[tokio::test]
async fn concurrent_send_harness_polls_later_workers_while_first_waits() {
    let (release, wait) = oneshot::channel();
    let mut release = Some(release);
    let mut wait = Some(wait);
    let workers = (0..2)
        .map(|index| {
            let release = if index == 1 { release.take() } else { None };
            let wait = if index == 0 { wait.take() } else { None };
            async move {
                if let Some(wait) = wait {
                    wait.await.unwrap();
                }
                if let Some(release) = release {
                    release.send(()).unwrap();
                }
                index
            }
        })
        .collect();
    assert_eq!(
        timeout(Duration::from_secs(1), collect_all(workers))
            .await
            .expect("the later worker releases the first"),
        vec![0, 1]
    );
}

async fn concurrent_sends(size: usize) {
    let Enrolled {
        _temp,
        founder,
        peers,
        base,
        parent,
    } = enroll_members(size).await;
    let mut founder = Some(founder);
    let mut admissions = Vec::with_capacity(peers.len());
    for (_, _, peer) in &peers {
        admissions.push(peer.share().await.admission);
    }
    let mut seen = HashSet::new();
    assert!(seen.insert(base));
    let mut outcome = Ok(());
    // Two full-population bursts, followed by a burst with the founder genuinely closed.
    // These are finite repeated bursts, not a claim of continuous-load or full-mesh acceptance.
    for wave in 0..3_u8 {
        if wave == 2 {
            founder.take().unwrap().close().await;
        }
        outcome = wave_sends(
            founder.as_ref(),
            &peers,
            &admissions,
            base,
            parent,
            wave,
            &mut seen,
        )
        .await;
        if outcome.is_err() {
            break;
        }
    }
    // On an ordinary observation failure, return the actual original desktop owners
    // before reporting it. A stuck worker/panic is still a harness failure, not success.
    for (_, _, peer) in peers {
        peer.close().await;
    }
    if let Some(founder) = founder {
        founder.close().await;
    }
    outcome.unwrap_or_else(|error| panic!("{size} members: {error}"));
}

fn payload(label: &str, wave: u8, base: ActionId) -> Value {
    json!({"text":format!("liveness wave {wave}: {label}"),"replyTo":id_hex(base)})
}

async fn wave_sends(
    founder: Option<&Desktop>,
    peers: &[(String, PathBuf, Desktop)],
    admissions: &[OwnerFactId],
    base: ActionId,
    parent: Original,
    wave: u8,
    seen: &mut HashSet<ActionId>,
) -> Result<(), String> {
    let token = 20 + wave;
    let writers = peers
        .iter()
        .map(|(label, _, peer)| async move {
            peer.save("send_message", token, payload(label, wave, base))
                .await
        })
        .collect();
    let founder_write = async {
        match founder {
            Some(peer) => Some(
                peer.save("send_message", token, payload("founder", wave, base))
                    .await,
            ),
            None => None,
        }
    };
    let (mut ids, founder_id) = timeout(LOCAL_SELECTION, async {
        tokio::join!(collect_all(writers), founder_write)
    })
    .await
    .map_err(|_| format!("wave {wave}: concurrent local save cutoff"))?;
    ids.extend(founder_id);
    if ids.iter().any(|id| !seen.insert(*id)) {
        return Err(format!("wave {wave}: duplicate action identity"));
    }

    // Every joined writer has an independent reader, and for >=3 joined
    // peers a second distinct reader. The founder's action has two readers.
    // Do not accidentally count a sender's own local receipt as remote evidence.
    let count = peers.len();
    let mut targets = Vec::new();
    for reader in 0..count {
        let previous = (reader + count - 1) % count;
        let next = (reader + 1) % count;
        targets.push((reader, previous, ids[previous]));
        if next != previous {
            targets.push((reader, next, ids[next]));
        }
    }
    if let Some(id) = founder_id {
        targets.push((0, count, id));
        targets.push((count - 1, count, id));
    }
    // Arm all observations in the same phase, using the existing monotonic
    // archive-selection bound and independent checked readback from scale.rs.
    // A separate late readback never excuses a late original selection.
    let observations = collect_all(
        targets
            .iter()
            .map(|&(reader, _, id)| wait_for_fresh_original(&peers[reader].2, id))
            .collect(),
    )
    .await;

    let mut originals = BTreeMap::new();
    for ((reader, author, id), observation) in targets.into_iter().zip(observations) {
        let actual = observation.map_err(|last| {
            format!(
                "wave {wave}: {} missed {}: {last:?}",
                peers[reader].0,
                id_hex(id)
            )
        })?;
        let expected = if author == count {
            parent.0
        } else {
            admissions[author]
        };
        if actual.0 != expected {
            return Err(format!("wave {wave}: wrong admission for {}", id_hex(id)));
        }
        if let Some(previous) = originals.insert(id, actual) {
            if previous != actual {
                return Err(format!(
                    "wave {wave}: differing signed bytes for {}",
                    id_hex(id)
                ));
            }
        }
    }
    if originals.len() != ids.len() {
        return Err(format!("wave {wave}: missing independent observations"));
    }
    if let (Some(founder), Some(id)) = (founder, founder_id) {
        let digest = timeout(LOCAL_SELECTION, founder.founder_outbox_original(id))
            .await
            .map_err(|_| format!("wave {wave}: original founder outbox read cutoff"))?;
        if originals[&id].1 != digest {
            return Err(format!("wave {wave}: founder original digest differs"));
        }
    }
    // A same-token retry must resolve the original exact saved-local identity,
    // not generate a fresh action. Use a different joined author each wave.
    let retry = usize::from(wave) % count;
    let (label, _, writer) = &peers[retry];
    let recovered = timeout(
        LOCAL_SELECTION,
        writer.save("send_message", token, payload(label, wave, base)),
    )
    .await
    .map_err(|_| format!("wave {wave}: same-token retry cutoff"))?;
    if recovered != ids[retry] {
        return Err(format!("wave {wave}: same-token retry changed action identity"));
    }
    eprintln!(
        "native liveness wave {wave}: {} exact saved actions observed independently",
        ids.len()
    );
    Ok(())
}
