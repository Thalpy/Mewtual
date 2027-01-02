//! The cold founder learns unknown originals from an approved, live holder.
use super::*;
use catcoms_discovery::EndpointDialConfig;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_recovers_unseen_history_from_an_approved_holder() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "Ordinary archive after the author leaves";
    let mut founder = Desktop::unlock(&path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let original_row = founder.row.clone();

    let author = governing::join_desktop(&founder, &root.path().join("author"), group).await;
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let (mut holder, dial_clock, dial_window) = holder_desktop(&root.path().join("holder")).await;
    holder.row = holder.join_founder(&invite, group).await;
    author.await_epoch("author", 2).await;
    holder.await_epoch("holder", 2).await;
    // Discovery starts even on the original warm founder with no prior
    // share-contact action. The remote holder still gets to refuse history.
    let warm_probe = Arc::new(FounderArchiveProbe {
        denied: Notify::new(),
        exact: AdmissionBarrier::new(),
        live_publish: AdmissionBarrier::new(),
        live_action: std::sync::OnceLock::new(),
        waiting: std::sync::OnceLock::new(),
    });
    *holder
        .app
        .state::<AppState>()
        .native_text
        .founder_archive_probe
        .lock()
        .unwrap() = Some(warm_probe.clone());
    timeout(BRIDGE_SELECTION, warm_probe.denied.notified())
        .await
        .expect("a live warm founder automatically checks the holder's history permission");
    *holder
        .app
        .state::<AppState>()
        .native_text
        .founder_archive_probe
        .lock()
        .unwrap() = None;
    let warm_founder = founder.share().await;
    let author_contact = author.share().await;
    author.connect_once(&holder.share().await).await;
    assert!(holder
        .member_command(
            "remember_native_chat_founder_route",
            membership::BUSY,
            json!({"inviteHex":invite,"approvedHost":"127.0.0.1"}),
        )
        .await
        .is_null());

    founder.close().await;
    let (target, originals) = edit_then_delete(&author, &holder, author_contact.admission).await;
    author.close().await;
    wait_for_first_add_vault_release(&path).await;
    let founder = Desktop::reopen(&path, None, &original_row).await;
    let probe = Arc::new(FounderArchiveProbe {
        denied: Notify::new(),
        exact: AdmissionBarrier::new(),
        live_publish: AdmissionBarrier::new(),
        live_action: std::sync::OnceLock::new(),
        waiting: std::sync::OnceLock::new(),
    });
    *holder
        .app
        .state::<AppState>()
        .native_text
        .founder_archive_probe
        .lock()
        .unwrap() = Some(probe.clone());
    dial_clock.advance_ms(dial_window);
    timeout(BRIDGE_SELECTION, probe.denied.notified())
        .await
        .expect("the TCP holder refuses ordinary inventory without its own approval");
    assert!(audit(&founder, target).await.is_empty());
    assert!(founder.visible(target).await.is_null());

    let cold_founder = founder.share().await;
    assert_eq!(cold_founder.admission, warm_founder.admission);
    assert_eq!(cold_founder.peer, warm_founder.peer);
    let live = holder
        .save(
            "send_message",
            11,
            json!({"text":"Live while recovering","replyTo":null}),
        )
        .await;
    timeout(LOCAL_SELECTION, probe.live_publish.arrived.notified())
        .await
        .expect("the holder's live message is prepared on its original TCP lane");
    assert_eq!(probe.live_action.get(), Some(&live));
    // The author's desktop stays closed. Recovery has to use this exact
    // original holder connection, which was insufficient before approval.
    holder.connect_once(&cold_founder).await;
    assert_live_while_archive_waits(&founder, live, &probe).await;
    let work = joined_work(
        &founder.app.state::<AppState>(),
        founder.row["server"].as_u64().unwrap(),
    )
    .await;
    let selected = timeout(BRIDGE_SELECTION, async {
        loop {
            if originals
                .iter()
                .all(|(action, _)| work.archive_selection_time(*action).is_some())
            {
                return;
            }
            SystemClock.sleep(Duration::from_millis(150)).await;
        }
    })
    .await;
    assert!(
        selected.is_ok(),
        "The connected holder did not select all exact originals: {:?}",
        originals
            .each_ref()
            .map(|(action, _)| (action, work.archive_selection_time(*action)))
    );
    drop(work);
    assert_originals(
        &audit(&founder, target).await,
        &originals,
        author_contact.admission,
    );
    assert!(founder.visible(target).await.is_null());
    holder.close().await;
    founder.close().await;
    wait_for_first_add_vault_release(&path).await;
    let solo = Desktop::reopen(&path, None, &original_row).await;
    assert_originals(
        &audit(&solo, target).await,
        &originals,
        author_contact.admission,
    );
    assert!(solo.visible(target).await.is_null());
    solo.close().await;
}

/// The author's post reached one other member while the founder was away, so
/// the author never sends it again. Afterwards only the author is online.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_founder_recovers_a_settled_post_from_its_author_alone() {
    use catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE;
    // Eight originals at one local turn a second, the own outbox's turn and
    // the rest of the archive take longer than one ordinary selection.
    const RECOVERY: Duration = Duration::from_secs(240);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "Author alone after settling";
    let mut founder = Desktop::unlock(&path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let original_row = founder.row.clone();
    let author = governing::join_desktop(&founder, &root.path().join("author"), group).await;
    let third = governing::join_desktop(&founder, &root.path().join("third"), group).await;
    author.await_epoch("author", 2).await;
    third.await_epoch("third member", 2).await;
    let author_contact = author.share().await;
    let third_admission = third.share().await.admission;
    third.connect_once(&author_contact).await;
    founder.close().await;

    // The author keeps more received messages than one archive page can name.
    let mut received = Vec::new();
    for index in 0..=V2_ARCHIVE_HISTORY_PAGE_SIZE as u8 {
        let message = third
            .save(
                "send_message",
                10 + index,
                json!({"text":format!("Third member {index}"),"replyTo":null}),
            )
            .await;
        original(&author, message, third_admission).await;
        received.push(message);
    }
    let post = author
        .save(
            "send_message",
            2,
            json!({"text":"Sent while you were away","replyTo":null}),
        )
        .await;
    let digest = original(&third, post, author_contact.admission).await;
    await_submitted(&author, post).await;
    // An archive request to the author can never return this post.
    let own_copy = timeout(LOCAL_SELECTION, async {
        loop {
            match author.selected(post).await {
                Err(V2MemberSaveRefusal::Busy) => {
                    SystemClock.sleep(Duration::from_millis(150)).await
                }
                checked => return checked,
            }
        }
    })
    .await
    .expect("the author's archive is readable");
    assert_eq!(own_copy, Ok(None));
    third.close().await;

    wait_for_first_add_vault_release(&path).await;
    let founder = Desktop::reopen(&path, None, &original_row).await;
    assert!(audit(&founder, post).await.is_empty());
    let work = joined_work(
        &founder.app.state::<AppState>(),
        founder.row["server"].as_u64().unwrap(),
    )
    .await;
    // The author approves the founder. Nobody else is online.
    author.connect_once(&founder.share().await).await;
    let recovered = timeout(RECOVERY, async {
        while received
            .iter()
            .chain([&post])
            .any(|action| work.archive_selection_time(*action).is_none())
        {
            SystemClock.sleep(Duration::from_millis(150)).await;
        }
    })
    .await;
    let own = work.archive_selection_time(post);
    let archive: Vec<_> = received
        .iter()
        .map(|action| work.archive_selection_time(*action))
        .collect();
    assert!(
        recovered.is_ok(),
        "the author alone did not supply its own post ({own:?}) and its archive ({archive:?})"
    );
    // The post must not wait behind the whole archive. There is no lower limit,
    // because a loaded computer can run out of time for every entry of the
    // first page and save them all in a later sweep. The unit test
    // `founder_archive_reads_the_own_outbox_after_the_first_served_page` checks
    // that an archive page is served first, without depending on time.
    let before = archive.iter().filter(|time| **time < own).count();
    assert!(
        before <= V2_ARCHIVE_HISTORY_PAGE_SIZE,
        "the own outbox follows the first archive page, not {before} archived posts"
    );
    drop(work);
    let expected = [(post, digest)];
    assert_originals(
        &audit(&founder, post).await,
        &expected,
        author_contact.admission,
    );
    assert_eq!(
        founder.visible(post).await["text"],
        "Sent while you were away"
    );
    author.close().await;
    founder.close().await;
    wait_for_first_add_vault_release(&path).await;
    let solo = Desktop::reopen(&path, None, &original_row).await;
    assert_originals(
        &audit(&solo, post).await,
        &expected,
        author_contact.admission,
    );
    solo.close().await;
}

/// Wait until one accepted publication has settled this device's only post.
async fn await_submitted(author: &Desktop, post: ActionId) {
    timeout(LOCAL_SELECTION, async {
        loop {
            let read = command_after_busy(
                &author.window,
                &author.queue,
                "get_message_page",
                history::BUSY,
                removal_history_args(
                    &author.row,
                    json!({"start":"0","endExclusive":null,"limit":8}),
                ),
            )
            .await;
            // A read refused under load says nothing about the post.
            if let tauri::ipc::InvokeResponse::Ok(body) = read {
                let page: Value = body.deserialize().unwrap();
                let items = page["items"].as_array().unwrap();
                let own = items.iter().find(|item| item["action"] == id_hex(post));
                if own.is_some_and(|item| item["status"] == "submitted") {
                    return;
                }
            }
            SystemClock.sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .expect("one other member is enough for the author to settle its post");
}

async fn assert_live_while_archive_waits(
    founder: &Desktop,
    live: ActionId,
    probe: &FounderArchiveProbe,
) {
    let original = joined_work(
        &founder.app.state::<AppState>(),
        founder.row["server"].as_u64().unwrap(),
    )
    .await;
    timeout(BRIDGE_SELECTION, probe.exact.arrived.notified())
        .await
        .expect("the approved holder receives a real archive original request");
    let waiting = probe.waiting.get().unwrap();
    assert!(waiting.authorized());
    if original.archive_selection_time(live).is_some() {
        // The holder refreshes its archive list every 20 seconds. If the
        // founder met the older, empty list first, it went on to the holder's
        // own outbox and found this post there before its live delivery.
        probe.live_publish.release.notify_one();
        probe.exact.release.notify_one();
        assert_eq!(founder.visible(live).await["text"], "Live while recovering");
        return;
    }
    let observation = original.observe_archive_overlap(live, waiting.clone());
    probe.live_publish.release.notify_one();
    assert!(
        timeout(BRIDGE_SELECTION, observation)
            .await
            .expect("the founder selects the live action")
            .expect("the original row reports its selection"),
        "live delivery waited beyond the held archive request"
    );
    probe.exact.release.notify_one();
    assert_eq!(founder.visible(live).await["text"], "Live while recovering");
}

async fn holder_desktop(path: &Path) -> (Desktop, Arc<catcoms_rt::ManualClock>, u64) {
    let clock = Arc::new(catcoms_rt::ManualClock::new(0));
    let dial = EndpointDialConfig::default();
    let window_ms = dial.window_ms;
    let (app, window, queue) = app_with_dial_scheduler(
        path.to_owned(),
        None,
        true,
        Some(EndpointDialScheduler::new_with_clock(dial, clock.clone())),
    );
    unlock_current(&app, &window, &queue).await;
    (
        Desktop {
            app,
            window,
            queue,
            row: Value::Null,
        },
        clock,
        window_ms,
    )
}

async fn edit_then_delete(
    author: &Desktop,
    holder: &Desktop,
    admission: OwnerFactId,
) -> (ActionId, [(ActionId, String); 3]) {
    let create = author
        .save(
            "send_message",
            2,
            json!({"text":"Original text","replyTo":null}),
        )
        .await;
    let create_digest = original(holder, create, admission).await;
    let edit = author
        .save(
            "edit_message",
            3,
            json!({
                "messageId":id_hex(create),"expectedRevision":id_hex(create),"text":"Edited text",
            }),
        )
        .await;
    let edit_digest = original(holder, edit, admission).await;
    assert_eq!(holder.visible(create).await["text"], "Edited text");
    let delete = author
        .save(
            "delete_message",
            4,
            json!({
                "messageId":id_hex(create),"expectedRevision":id_hex(edit),
            }),
        )
        .await;
    let delete_digest = original(holder, delete, admission).await;
    assert!(holder.visible(create).await.is_null());
    (
        create,
        [
            (create, create_digest),
            (edit, edit_digest),
            (delete, delete_digest),
        ],
    )
}

async fn original(holder: &Desktop, action: ActionId, admission: OwnerFactId) -> String {
    let (selected_admission, digest) = holder
        .await_original_with_digest(
            "holder",
            "exact original",
            action,
            OriginalDigestKind::Audit,
        )
        .await;
    assert_eq!(selected_admission, admission);
    hex::encode(digest)
}

async fn audit(founder: &Desktop, target: ActionId) -> Vec<Value> {
    let result = founder
        .row_command(
            "get_message_page",
            history::BUSY,
            json!({"auditAction":id_hex(target),"auditAfter":null,"limit":8}),
        )
        .await;
    assert_eq!(result["scope"], "selected-shared-history-audit");
    result["items"]
        .as_array()
        .expect("the selected archive is readable")
        .clone()
}

fn assert_originals(entries: &[Value], originals: &[(ActionId, String)], author: OwnerFactId) {
    assert_eq!(entries.len(), originals.len());
    for (action, digest) in originals {
        assert!(
            entries.iter().any(|entry| {
                entry["action"] == id_hex(*action)
                    && entry["admission"] == hex::encode(author.as_bytes())
                    && entry["original_digest"] == *digest
            }),
            "selected audit is missing the exact signed original {}",
            id_hex(*action)
        );
    }
}
