//! Real TCP recovery of a missed membership change from a surviving member.
use super::*;
use catcoms_app::store::NativeTextJoinedGoverningExchange;

async fn assert_removal_resume_refused(founder: &Desktop, target: &Value) {
    let response = command_after_busy(
        &founder.window,
        &founder.queue,
        "remove_native_chat_member",
        membership::BUSY,
        json!({"server": founder.row["server"], "expectedContext": founder.row["context"],
            "expectedAdmission": target, "resumeOnly": true}),
    )
    .await;
    let tauri::ipc::InvokeResponse::Err(error) = response else {
        panic!("unentered removal resumed");
    };
    assert_eq!(
        error.0,
        json!("Chat membership is unavailable for this conversation.")
    );
}

pub(super) async fn join_desktop(founder: &Desktop, path: &Path, group: &str) -> Desktop {
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let mut desktop = Desktop::unlock(path, None).await;
    desktop.row = desktop.join_founder(&invite, group).await;
    desktop
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_first_join_recovers_its_saved_welcome_after_both_requests_expire() {
    let root = tempfile::tempdir().unwrap();
    let group = "Recover an original Welcome";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let probe = Arc::new(FounderJoinRecoveryProbe::default());
    let state = founder.app.state::<AppState>();
    *state
        .native_text
        .founder_join_recovery_probe
        .lock()
        .unwrap() = Some(probe.clone());

    // A local roster change must be visible even while both original Welcome
    // responses are lost. The third attempt is the first successful delivery.
    use tauri::Listener;
    let observed = probe.clone();
    let (notices, mut changes) = tokio::sync::mpsc::unbounded_channel();
    let listener = founder.app.listen_any("chat-v2-membership", move |event| {
        let body: Value = serde_json::from_str(event.payload()).unwrap();
        let _ = notices.send((observed.replies.lock().unwrap().len(), body));
    });
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let mut member = Desktop::unlock(&root.path().join("member"), None).await;
    member.row = timeout(LOCAL_SELECTION, member.join_founder(&invite, group))
        .await
        .expect("the original Welcome arrives within the normal selection cutoff");
    let replies = probe.replies.lock().unwrap().clone();
    let [first, second, recovered] = replies.as_slice() else {
        panic!("the two expired requests and one recovery assembled a Welcome");
    };
    assert_eq!(first, second);
    assert_eq!(first, recovered);
    let (attempts, notice) = changes
        .try_recv()
        .expect("local Add invalidates the founder roster");
    assert!((1..=2).contains(&attempts), "waited for Welcome delivery");
    assert_eq!(notice["server"], founder.row["server"]);
    assert_eq!(notice["context"], founder.row["context"]);
    assert_eq!(notice["removed"], false);
    founder.app.unlisten(listener);
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(roster["members"].as_array().unwrap().len(), 2);
    member.await_epoch("joined member", 1).await;
    member.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_founder_checks_a_connected_holder_for_the_selected_removal() {
    use catcoms_discovery::EndpointDialConfig;

    let root = tempfile::tempdir().unwrap();
    let founder_path = root.path().join("founder");
    let group = "Check a connected device for held posts";
    let mut founder = Desktop::unlock(&founder_path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let founder_row = founder.row.clone();

    let author = join_desktop(&founder, &root.path().join("author"), group).await;
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let dial_config = EndpointDialConfig::default();
    let dial_window = dial_config.window_ms;
    let dial_clock = Arc::new(catcoms_rt::ManualClock::new(0));
    let (app, window, queue) = app_with_dial_scheduler(
        root.path().join("holder"),
        None,
        true,
        Some(EndpointDialScheduler::new_with_clock(
            dial_config,
            dial_clock.clone(),
        )),
    );
    unlock_current(&app, &window, &queue).await;
    let mut holder = Desktop {
        app,
        window,
        queue,
        row: Value::Null,
    };
    holder.row = holder.join_founder(&invite, group).await;
    author.await_epoch("author", 2).await;
    let prior_card = holder.share().await;
    let author_roster = author
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    let author_identity = author_roster["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["you"] == true)
        .unwrap();
    let admission = author_identity["admission"].as_str().unwrap();
    let fingerprint = author_identity["fingerprint"].as_str().unwrap();
    author.connect_once(&prior_card).await;
    assert!(holder
        .member_command(
            "remember_native_chat_founder_route",
            membership::BUSY,
            json!({"inviteHex": invite, "approvedHost": "127.0.0.1"}),
        )
        .await
        .is_null());

    // The holder receives the exact original while the founder is absent.
    // The author then goes offline and only the holder can deliver it.
    founder.close().await;
    let message = "A post the founder never received";
    let action = author
        .save("send_message", 2, json!({"text": message, "replyTo": null}))
        .await;
    let (author_admission, original_digest) = holder
        .await_original_with_digest("holder", "unseen post", action, OriginalDigestKind::Audit)
        .await;
    assert_eq!(hex::encode(author_admission.as_bytes()), admission);
    author.close().await;
    wait_for_first_add_vault_release(&founder_path).await;

    let founder = Desktop::reopen(&founder_path, None, &founder_row).await;
    // Refill the endpoint's original dial window only after the real
    // listener is back. The holder still has to authenticate its route.
    dial_clock.advance_ms(dial_window);
    assert!(founder.visible(action).await.is_null());
    let state = founder.app.state::<AppState>();
    let probe = MembershipReplyProbe::new();
    *state.native_text.remove_reply_probe.lock().unwrap() = Some(probe.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let remove = command_after_busy_at(
        &founder.window,
        &founder.queue,
        "remove_native_chat_member",
        membership::BUSY,
        json!({
            "server": founder_row["server"],
            "expectedContext": founder_row["context"],
            "expectedAdmission": admission,
        }),
        CommandCompletion::Reply(&mut tasks),
    );
    let contend = async {
        probe.ready.arrived.notified().await;
        let table = state.servers.lock().await;
        probe.ready.release.notify_one();
        probe.waiting_for_table.notified().await;
        drop(table);
    };
    let (response, ()) = timeout(LOCAL_SELECTION, async { tokio::join!(remove, contend) })
        .await
        .expect("the saved removal kept its reply while the table was busy");
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    assert!(found_value(response).is_null());
    assert_eq!(*probe.body.lock().unwrap(), Some(blake3::hash(b"null")));
    let head = holder.await_epoch("holder", 3).await;
    let channel = holder.row["channel"].as_str().unwrap().parse().unwrap();
    let selected_holder = {
        let state = holder.app.state::<AppState>();
        let table = state.servers.lock().await;
        let selection = &table
            .native(&holder.row["server"].as_u64().unwrap())
            .unwrap()
            .data()
            .selection;
        let server_table::NativeSelection::Joined(selection) = selection else {
            panic!("the surviving holder retains its original joined row")
        };
        selection.clone()
    };
    timeout(LOCAL_SELECTION, async {
        loop {
            if selected_holder
                .history_peer_candidates()
                .is_some_and(|peers| peers.is_empty())
                && selected_holder.removed_review_catalogue_prepared_for_test(head, 3, channel)
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect(
        "the real holder prepares the selected review catalogue without ordinary archive peers",
    );
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(
        roster["reviewRemovals"],
        json!([{"admission": admission, "epoch": "3", "fingerprint": fingerprint}])
    );
    let member_roster = holder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(member_roster["reviewRemovals"], json!([]));
    let fresh_card = holder.share().await;
    let review = |card: &Contact| {
        json!({
            "server": founder_row["server"],
            "expectedContext": founder_row["context"],
            "expectedAdmission": admission,
            "contact": card.code,
        })
    };
    refused(
        command_after_busy(
            &founder.window,
            &founder.queue,
            "check_native_chat_removed_posts",
            membership::BUSY,
            review(&prior_card),
        )
        .await,
    );
    let probe = MembershipReplyProbe::new();
    *state.native_text.review_reply_probe.lock().unwrap() = Some(probe.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let reply = command_after_busy_at(
        &founder.window,
        &founder.queue,
        "check_native_chat_removed_posts",
        membership::BUSY,
        review(&fresh_card),
        CommandCompletion::Reply(&mut tasks),
    );
    // The review has a 60-second work deadline and a separate reply wait.
    let response = timeout(Duration::from_secs(70), async {
        let mut reply = std::pin::pin!(reply);
        let table = tokio::select! {
            _ = reply.as_mut() => panic!("the saved check escaped before its reply wait"),
            table = async {
                probe.ready.arrived.notified().await;
                let table = state.servers.lock().await;
                probe.ready.release.notify_one();
                probe.waiting_for_table.notified().await;
                table
            } => table,
        };
        let response = reply.await;
        drop(table);
        response
    })
    .await
    .expect("the held-post reply reaches its own bounded wait");
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    let tauri::ipc::InvokeResponse::Err(error) = response else {
        panic!("the check reported success while the original table was held");
    };
    assert_eq!(
        error.0,
        json!("The check finished. Refresh Held posts to see any saved results.")
    );
    let expected = json!({"complete":true, "held":1, "alreadyInHistory":0, "unavailable":0});
    assert_eq!(
        *probe.body.lock().unwrap(),
        Some(blake3::hash(expected.to_string().as_bytes()))
    );
    *state.native_text.review_reply_probe.lock().unwrap() = None;
    let check_held_page = async |founder: &Desktop| {
        let page = founder
            .row_command(
                "get_message_page",
                history::BUSY,
                json!({"heldAfter":null,"limit":2}),
            )
            .await;
        assert_eq!(page["scope"], "selected-held-posts");
        let [held] = page["items"].as_array().unwrap().as_slice() else {
            panic!("the authorized founder can read the exact original from the connected holder")
        };
        assert_eq!(held["action"], id_hex(action));
        assert_eq!(held["admission"], admission);
        assert_eq!(held["originalDigest"], hex::encode(original_digest));
        assert_eq!(held["body"]["text"], message);
        assert_eq!(held["decision"]["status"], "undecided");
        assert!(founder.visible(action).await.is_null());
    };
    check_held_page(&founder).await;
    holder.close().await;
    founder.close().await;
    wait_for_first_add_vault_release(&founder_path).await;
    let solo = Desktop::reopen(&founder_path, None, &founder_row).await;
    check_held_page(&solo).await;
    solo.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_invite_mint_keeps_its_place_in_the_original_founder_queue() {
    let root = tempfile::tempdir().unwrap();
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let workers = AdmissionBarrier::new();
    let state = founder.app.state::<AppState>();
    *state.native_text.founder_workers_edge.lock().unwrap() = Some(workers.clone());
    let found = found_request(&founder.window, 1, "Queued invitation");
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    timeout(LOCAL_SELECTION, workers.arrived.notified())
        .await
        .expect("background founder work is parked before testing the queue");
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let source = founder.installed_source(&state, generation).await;
    let held = source
        .member_work()
        .foreground(source.negative())
        .await
        .unwrap();

    let reply = invite_command(
        &founder.window,
        "mint_invite_fresh",
        json!({"server": founder.row["server"], "expectedContext": founder.row["context"]}),
    );
    let mut task = founder.queue.lock().unwrap().pop().unwrap();
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(task.as_mut(), context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;

    let mut later = Box::pin(source.member_work().foreground(source.negative()));
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(later.as_mut(), context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    drop(held);
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(later.as_mut(), context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    timeout(LOCAL_SELECTION, task).await.unwrap();
    let code = found_value(reply.await.unwrap());
    let bytes = hex::decode(code.as_str().unwrap()).unwrap();
    catcoms_app::store::NativeTextInvitePacketData::decode(&bytes).unwrap();
    drop(later.await.unwrap());
    drop(source);
    assert_eq!(
        founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await,
        code,
    );
    workers.release.notify_one();
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_governing_accepts_the_original_reply_after_a_short_queue_delay() {
    let root = tempfile::tempdir().unwrap();
    let group = "Governing reply lifetime";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());

    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let mut first = Desktop::unlock(&root.path().join("first"), None).await;
    let start = AdmissionBarrier::new();
    *first
        .app
        .state::<AppState>()
        .native_text
        .join_governing_start
        .lock()
        .unwrap() = Some(start.clone());
    first.row = first.join_founder(&invite, group).await;
    timeout(LOCAL_SELECTION, start.arrived.notified())
        .await
        .expect("the original member is parked before it can request a successor");
    first.await_epoch("first admission", 1).await;
    let checked = first.arm_governing_readback(2).await;
    let second = join_desktop(&founder, &root.path().join("second"), group).await;
    let selected = second.await_epoch("second admission", 2).await;

    let probe = Arc::new(FounderGoverningReplyProbe {
        peer: first.share().await.peer,
        hold: AdmissionBarrier::new(),
        batch: None,
        requests: std::sync::atomic::AtomicUsize::new(0),
    });
    *founder
        .app
        .state::<AppState>()
        .native_text
        .founder_governing_reply_probe
        .lock()
        .unwrap() = Some(probe.clone());
    start.release.notify_one();
    timeout(LOCAL_SELECTION, probe.hold.arrived.notified())
        .await
        .expect("the expected peer's original request reached the founder over TCP");
    // Measure from real ingress. The former three-second waiter expired
    // here even though the responder and its paid request were still live.
    SystemClock.sleep(Duration::from_secs(4)).await;
    probe.hold.release.notify_one();
    let readback = timeout(LOCAL_SELECTION, checked.readback)
        .await
        .expect("the apply turn independently checked the covered epoch")
        .unwrap();
    assert_eq!(readback.position, (selected, 2));
    assert_eq!(
        first.await_epoch("delayed governing reply", 2).await,
        selected
    );
    assert_eq!(
        probe.requests.load(Ordering::SeqCst),
        1,
        "the first exchange supplied the successor"
    );

    second.close().await;
    first.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_governing_exact_batch_survives_the_first_connection_closing() {
    async fn join_parked(founder: &Desktop, path: &Path, group: &str) -> Desktop {
        let invite = founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await;
        let mut joined = Desktop::unlock(path, None).await;
        let start = AdmissionBarrier::new();
        *joined
            .app
            .state::<AppState>()
            .native_text
            .join_governing_start
            .lock()
            .unwrap() = Some(start.clone());
        joined.row = joined.join_founder(&invite, group).await;
        timeout(LOCAL_SELECTION, start.arrived.notified())
            .await
            .expect("the original autonomous governing worker is parked");
        joined
    }

    async fn select(
        desktop: &Desktop,
        response: catcoms_app::store::NativeTextJoinedGoverningResponse,
    ) -> (catcoms_replication::chat::owner_header::OwnerHeaderId, u64) {
        desktop
            .inspect_joined(move |prepared, row, _, scope| {
                prepared.apply_governing_response(&row, &response, &scope, &mut OsCryptoRng)
            })
            .await
            .unwrap()
    }

    let root = tempfile::tempdir().unwrap();
    let group = "Three identical governing polls";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let first = join_parked(&founder, &root.path().join("first"), group).await;
    let survivor = join_parked(&founder, &root.path().join("survivor"), group).await;
    let at_two = survivor.await_epoch("second admission", 2).await;
    let successor = exchange(&first).await.unwrap().receive().await.unwrap();
    assert_eq!(select(&first, successor).await, (at_two, 2));
    let other = join_parked(&founder, &root.path().join("other"), group).await;
    let at_three = other.await_epoch("third admission", 3).await;
    for member in [&first, &survivor] {
        let successor = exchange(member).await.unwrap().receive().await.unwrap();
        assert_eq!(select(member, successor).await, (at_three, 3));
        assert_eq!(
            request_at_selected_head(member).await.as_slice(),
            request_at_selected_head(&other).await.as_slice()
        );
    }
    let newest = join_parked(&founder, &root.path().join("newest"), group).await;
    let at_four = newest.await_epoch("fourth admission", 4).await;
    let first_exchange = exchange(&first).await.unwrap();
    let survivor_exchange = exchange(&survivor).await.unwrap();
    let other_exchange = exchange(&other).await.unwrap();

    let probe = Arc::new(FounderGoverningReplyProbe {
        peer: first.share().await.peer,
        hold: AdmissionBarrier::new(),
        batch: Some(FounderGoverningBatchProbe {
            expected: 2,
            queued: Notify::new(),
            continued: Notify::new(),
            admitted: AdmissionBarrier::new(),
        }),
        requests: std::sync::atomic::AtomicUsize::new(0),
    });
    let state = founder.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let work = joined_work(&state, founder.row["server"].as_u64().unwrap()).await;
    let scope = keep_session::current(&state, generation).unwrap();
    let held = work.foreground(scope.clone()).await.unwrap();
    *state
        .native_text
        .founder_governing_reply_probe
        .lock()
        .unwrap() = Some(probe.clone());
    let batch = probe.batch.as_ref().unwrap();
    let first_wait = tokio::spawn(first_exchange.receive());
    timeout(LOCAL_SELECTION, probe.hold.arrived.notified())
        .await
        .expect("founder received the first original TCP request");
    let survivor_wait = tokio::spawn(survivor_exchange.receive());
    let other_wait = tokio::spawn(other_exchange.receive());
    probe.hold.release.notify_one();
    timeout(catcoms_rt::REQUEST_TIMEOUT, batch.queued.notified())
        .await
        .expect("both identical requests arrived before the first entered the held row queue");
    let mut later = Box::pin(work.foreground(scope));
    pending_once(later.as_mut()).await;
    first_wait.abort();
    assert!(first_wait.await.unwrap_err().is_cancelled());
    let ((), (survivor_reply, other_reply)) = tokio::join!(first.close(), async {
        timeout(catcoms_rt::REQUEST_TIMEOUT, batch.continued.notified())
            .await
            .expect("a queued survivor takes over while the original row is still held");
        drop(held);
        timeout(
            catcoms_rt::REQUEST_TIMEOUT,
            batch.admitted.arrived.notified(),
        )
        .await
        .expect("the original batch owns the FIFO position ahead of the later waiter");
        pending_once(later.as_mut()).await;
        batch.admitted.release.notify_one();
        let (survivor_reply, other_reply) = timeout(catcoms_rt::REQUEST_TIMEOUT, async {
            tokio::join!(survivor_wait, other_wait)
        })
        .await
        .expect("both surviving original requests receive on their own connections");
        drop(timeout(LOCAL_SELECTION, later).await.unwrap().unwrap());
        (
            survivor_reply.unwrap().unwrap(),
            other_reply.unwrap().unwrap(),
        )
    });
    for (member, reply) in [(&survivor, survivor_reply), (&other, other_reply)] {
        assert_eq!(select(member, reply).await, (at_four, 4));
        assert_eq!(member.await_epoch("surviving original", 4).await, at_four);
    }
    assert_eq!(probe.requests.load(Ordering::SeqCst), 1);
    newest.close().await;
    other.close().await;
    survivor.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_founder_retries_both_request_listeners_after_table_contention() {
    let root = tempfile::tempdir().unwrap();
    let group = "Founder listener retry";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let state = founder.app.state::<AppState>();
    let probe = Arc::new(FounderStartupProbe {
        before: AdmissionBarrier::new(),
        join_busy: Notify::new(),
        governing_busy: Notify::new(),
        join_ready: Notify::new(),
    });
    *state.native_text.founder_startup_probe.lock().unwrap() = Some(probe.clone());
    let reply = found_request(&founder.window, 1, group);
    let founding = tokio::spawn(run(&founder.queue));
    timeout(LOCAL_SELECTION, probe.before.arrived.notified())
        .await
        .expect("the installed original founder reached listener setup");

    let table = state.servers.lock().await;
    probe.before.release.notify_one();
    timeout(LOCAL_SELECTION, async {
        tokio::join!(probe.join_busy.notified(), probe.governing_busy.notified());
    })
    .await
    .expect("both original listener captures observed the held server table");
    drop(table);
    founder.row = found_value(timeout(LOCAL_SELECTION, reply).await.unwrap().unwrap());
    founding.await.unwrap();
    timeout(LOCAL_SELECTION, probe.join_ready.notified())
        .await
        .expect("the same founder attaches its original Join ingress");

    let first = timeout(
        LOCAL_SELECTION,
        join_desktop(&founder, &root.path().join("first"), group),
    )
    .await
    .expect("the original Join listener recovers without unlocking again");
    first.await_epoch("first admission", 1).await;
    let second = timeout(
        LOCAL_SELECTION,
        join_desktop(&founder, &root.path().join("second"), group),
    )
    .await
    .expect("the same founder serves the second signed Welcome");
    let head = second.await_epoch("second admission", 2).await;
    assert_eq!(
        first
            .await_epoch("first admission after contention", 2)
            .await,
        head
    );

    second.close().await;
    first.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_reopened_founder_removes_the_exact_live_admission() {
    use catcoms_app::store::NativeTextColdFounderSource;
    use catcoms_discovery::{EndpointDialConfig, EndpointDialScheduler};
    use catcoms_replication::chat::owner_header::OwnerBodyId;
    use catcoms_rt::ManualClock;
    use catcoms_storage::kept::session_id;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "Remove after founder restart";
    let mut warm = Desktop::unlock(&path, None).await;
    let found = found_request(&warm.window, 1, group);
    run(&warm.queue).await;
    warm.row = found_value(found.await.unwrap());
    let original = warm.row.clone();
    let invite = warm
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let dial_config = EndpointDialConfig::default();
    let dial_window = dial_config.window_ms;
    let dial_clock = Arc::new(ManualClock::new(0));
    let (app, window, queue) = app_with_dial_scheduler(
        root.path().join("member"),
        None,
        true,
        Some(EndpointDialScheduler::new_with_clock(
            dial_config,
            dial_clock.clone(),
        )),
    );
    unlock_current(&app, &window, &queue).await;
    let mut member = Desktop {
        app,
        window,
        queue,
        row: Value::Null,
    };
    member.row = member.join_founder(&invite, group).await;
    assert!(member
        .member_command(
            "remember_native_chat_founder_route",
            membership::BUSY,
            json!({"inviteHex": invite, "approvedHost": "127.0.0.1"})
        )
        .await
        .is_null());
    let history = archive_originals_before_removal(
        (&warm.window, &warm.queue, &warm.row),
        (&member.window, &member.queue, &member.row),
    )
    .await;
    let head = first_add_fixture_directory(&path, 0)
        .unwrap()
        .join("head.bin");
    let preceding_head = std::fs::read(&head).unwrap();
    warm.close().await;
    wait_for_first_add_vault_release(&path).await;

    let founder = Desktop::reopen(&path, None, &original).await;
    // Join and a failed attempt during restart can spend this endpoint's
    // whole window. Refill the real scheduler only after the original
    // listener is back. The live worker still has to dial and authenticate.
    dial_clock.advance_ms(dial_window);
    timeout(LOCAL_SELECTION, async {
        loop {
            let route = member
                .inspect_joined(|prepared, row, _, scope| {
                    prepared.prepare_governing_exchange(&row, scope).map(drop)
                })
                .await;
            if route.is_ok() {
                break;
            }
            SystemClock.sleep(Duration::from_secs(2)).await;
        }
    })
    .await
    .expect(
        "the still-live member reconnects to the original reopened founder over its saved route",
    );
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(roster["canRemove"], true);
    let member_data = |is_founder| {
        roster["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["founder"] == is_founder)
            .unwrap()["admission"]
            .clone()
    };
    for invalid in [member_data(true), json!("f1".repeat(32))] {
        refused(command_after_busy(&founder.window, &founder.queue, "remove_native_chat_member", membership::BUSY,
            json!({"server": original["server"], "expectedContext": original["context"], "expectedAdmission": invalid})).await);
    }
    // An automatic retry can never start a new Remove, even when it names a
    // real non-founder admission on this very row.
    assert_removal_resume_refused(&founder, &member_data(false)).await;
    assert_eq!(std::fs::read(&head).unwrap(), preceding_head);

    let (notice, eviction) = oneshot::channel();
    member.app.once_any("chat-v2-membership", move |event| {
        let _ = notice.send(serde_json::from_str::<Value>(event.payload()).unwrap());
    });
    let admission = member_data(false);
    let target =
        OwnerBodyId::from_bytes(membership::decode_exact_hex(admission.as_str().unwrap()).unwrap());
    let interrupted = timeout(LOCAL_SELECTION, async {
        let state = founder.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let target = state.native_text.ui_state.original_target().unwrap();
        let account = keep_session::current(&state, generation).unwrap();
        let mut payment = Some(state.native_text.ui_budget.prepare().unwrap());
        let table = state.servers.lock().await;
        let row = table.native(&original["server"].as_u64().unwrap()).unwrap();
        let source =
            connected::Source::for_row(generation, &target, row, account, &mut payment).unwrap();
        drop(table);
        let caller = source.negative();
        let local = source
            .member_work()
            .foreground(caller.clone())
            .await
            .unwrap();
        let prepared = source.capture(&state).await.unwrap();
        (local, prepared, caller)
    })
    .await
    .unwrap();
    let (local, prepared, caller) = interrupted;
    let interrupted_caller = caller.clone();
    let (refusal, reached) = tauri::async_runtime::spawn_blocking(move || {
        let _local = local;
        NativeTextColdFounderSource::with_selected_removal_refusal_for_test(|| {
            prepared.remove_governed_admission(target, &caller)
        })
    })
    .await
    .unwrap();
    assert!(
        reached,
        "the original Remove selected Head before losing its reply: {refusal:?}"
    );
    assert!(refusal.is_err());
    let selected_head = std::fs::read(&head).unwrap();
    let selected_identity = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
    assert_ne!(selected_head, preceding_head);

    {
        let state = founder.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        lock_session_outcome_inner(&state, None).await;
        assert_locked(&state).await;
        assert!(interrupted_caller.is_cancelled());
        assert_ne!(
            state.ui_session_generation.load(Ordering::SeqCst),
            generation
        );
        unlock_current(&founder.app, &founder.window, &founder.queue).await;
    }
    let pending = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(pending["pendingRemoval"], admission);
    assert_eq!(pending["canRemove"], false);
    assert_eq!(pending["members"], json!([]));
    let remove = json!({"expectedAdmission": pending["pendingRemoval"]});
    assert_removal_resume_refused(&founder, &member_data(true)).await;
    assert!(founder
        .member_command(
            "remove_native_chat_member",
            membership::BUSY,
            json!({"expectedAdmission": pending["pendingRemoval"], "resumeOnly": true})
        )
        .await
        .is_null());
    assert_eq!(std::fs::read(&head).unwrap(), selected_head);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        selected_identity
    );
    let eviction = timeout(LOCAL_SELECTION, eviction)
        .await
        .expect("the live original member receives the exact Remove")
        .unwrap();
    assert_eq!(
        eviction,
        json!({"server": member.row["server"], "context": member.row["context"], "removed": true})
    );
    let post = native_send_request(
        &member.window,
        &member.row,
        45,
        "Removed admission cannot send",
    );
    run(&member.queue).await;
    refused(post.await.unwrap());
    check_retained_removal_history(&founder.window, &founder.queue, &founder.row, &history).await;
    check_reply_to_removed_author(
        &founder.window,
        &founder.queue,
        &founder.row,
        &history.visible,
        91,
    )
    .await;
    founder.close().await;
    wait_for_first_add_vault_release(&path).await;

    let founder = Desktop::reopen(&path, None, &original).await;
    let state = founder.app.state::<AppState>();
    let probe = MembershipReplyProbe::new();
    *state.native_text.remove_reply_probe.lock().unwrap() = Some(probe.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let reply = command_after_busy_at(
        &founder.window,
        &founder.queue,
        "remove_native_chat_member",
        membership::BUSY,
        json!({
            "server": original["server"],
            "expectedContext": original["context"],
            "expectedAdmission": admission,
        }),
        CommandCompletion::Reply(&mut tasks),
    );
    let response = timeout(LOCAL_SELECTION, async {
        let mut reply = std::pin::pin!(reply);
        let table = tokio::select! {
            _ = reply.as_mut() => panic!("the saved result escaped before its final wait"),
            table = async {
                probe.ready.arrived.notified().await;
                let table = state.servers.lock().await;
                probe.ready.release.notify_one();
                probe.waiting_for_table.notified().await;
                table
            } => table,
        };
        let response = reply.await;
        drop(table);
        response
    })
    .await
    .expect("the completed reply expires while the original table is held");
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    let tauri::ipc::InvokeResponse::Err(error) = response else {
        panic!("a reply succeeded while the table was held");
    };
    assert_eq!(
        error.0,
        json!("The removal was saved. Refresh the member list to confirm.")
    );
    assert_eq!(*probe.body.lock().unwrap(), Some(blake3::hash(b"null")));
    *state.native_text.remove_reply_probe.lock().unwrap() = None;
    assert!(founder
        .member_command("remove_native_chat_member", membership::BUSY, remove)
        .await
        .is_null());
    assert_eq!(std::fs::read(&head).unwrap(), selected_head);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        selected_identity
    );
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert!(roster["pendingRemoval"].is_null());
    assert_eq!(roster["members"].as_array().unwrap().len(), 1);
    assert_removal_resume_refused(&founder, &admission).await;
    assert_eq!(std::fs::read(&head).unwrap(), selected_head);
    check_retained_removal_history(&founder.window, &founder.queue, &founder.row, &history).await;
    member.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_recovers_an_unentered_remove_reservation() {
    use catcoms_app::store::NativeTextColdFounderSource;
    use catcoms_replication::chat::owner_header::OwnerBodyId;
    use catcoms_storage::kept::session_id;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "Unentered Remove recovery";
    let mut founder = Desktop::unlock(&path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let original = founder.row.clone();
    let member = join_desktop(&founder, &root.path().join("member"), group).await;
    member.close().await;
    founder.close().await;

    let founder = Desktop::reopen(&path, None, &original).await;
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    let admission = roster["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["founder"] == false)
        .unwrap()["admission"]
        .clone();
    let target =
        OwnerBodyId::from_bytes(membership::decode_exact_hex(admission.as_str().unwrap()).unwrap());
    let directory = first_add_fixture_directory(&path, 0).unwrap();
    let head = directory.join("head.bin");
    let parent = std::fs::read(&head).unwrap();
    let identity = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
    {
        let state = founder.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = founder.installed_source(&state, generation).await;
        let caller = source.negative();
        let local = source
            .member_work()
            .foreground(caller.clone())
            .await
            .unwrap();
        let prepared = source.capture(&state).await.unwrap();
        let (result, reached) = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            NativeTextColdFounderSource::with_reserved_removal_refusal_for_test(|| {
                prepared.remove_governed_admission(target, &caller)
            })
        })
        .await
        .unwrap();
        assert!(reached, "the real Remove intent was covered: {result:?}");
        assert!(result.is_err());
    }
    founder.close().await;
    wait_for_first_add_vault_release(&path).await;

    assert_eq!(std::fs::read(&head).unwrap(), parent);
    let name = std::fs::read_dir(&directory)
        .unwrap()
        .find_map(|record| {
            let name = record.unwrap().file_name().into_string().unwrap();
            name.starts_with("text.wal.stage.v1.next.").then_some(name)
        })
        .unwrap();
    let entry = directory.join(name.replacen("text.wal.stage.v1", "text.remove.sdk-entry.v1", 1));
    let intent = directory.join(name);
    let reserved = std::fs::read(&intent).unwrap();
    assert!(!entry.exists());

    // Any possible entry, even a torn one, must preserve the original intent.
    std::fs::write(&entry, b"torn Remove Entry").unwrap();
    {
        let (app, window, queue) = app(path.clone(), None, true);
        let unlock = invoke(&window, "1", SECRET);
        run(&queue).await;
        refused(unlock.await.unwrap());
        let state = app.state::<AppState>();
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
    }
    wait_for_first_add_vault_release(&path).await;
    assert_eq!(std::fs::read(&intent).unwrap(), reserved);
    assert_eq!(std::fs::read(&entry).unwrap(), b"torn Remove Entry");
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    std::fs::remove_file(&entry).unwrap();

    let founder = Desktop::reopen(&path, None, &original).await;
    assert!(!intent.exists());
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        identity
    );
    let still_selected = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(still_selected["members"], roster["members"]);
    assert!(founder
        .member_command(
            "remove_native_chat_member",
            membership::BUSY,
            json!({"expectedAdmission": admission}),
        )
        .await
        .is_null());
    let selected = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(selected["members"].as_array().unwrap().len(), 1);
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_contact_share_keeps_its_signed_reply_until_publication() {
    let root = tempfile::tempdir().unwrap();
    let group = "Contact reply custody";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = join_desktop(&founder, &root.path().join("member"), group).await;
    let state = member.app.state::<AppState>();
    let request = || {
        json!({
            "server": member.row["server"],
            "expectedContext": member.row["context"],
        })
    };
    let mut tasks = tokio::task::JoinSet::new();
    let probe = MembershipReplyProbe::new();
    *state.native_text.share_reply_probe.lock().unwrap() = Some(probe.clone());
    let share = command_after_busy_at(
        &member.window,
        &member.queue,
        "share_native_chat_contact",
        membership::BUSY,
        request(),
        CommandCompletion::Reply(&mut tasks),
    );
    let contend = async {
        probe.ready.arrived.notified().await;
        let table = state.servers.lock().await;
        probe.ready.release.notify_one();
        probe.waiting_for_table.notified().await;
        drop(table);
    };
    let (response, ()) = timeout(LOCAL_SELECTION, async { tokio::join!(share, contend) })
        .await
        .expect("the signed reply kept its original work during table contention");
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    let body = found_value(response);
    assert!(body.is_string());
    let published = blake3::hash(body.to_string().as_bytes());
    assert_eq!(Some(published), *probe.body.lock().unwrap());

    let probe = MembershipReplyProbe::new();
    *state.native_text.share_reply_probe.lock().unwrap() = Some(probe.clone());
    let share = command_after_busy_at(
        &member.window,
        &member.queue,
        "share_native_chat_contact",
        membership::BUSY,
        request(),
        CommandCompletion::Reply(&mut tasks),
    );
    let response = timeout(LOCAL_SELECTION, async {
        let mut share = std::pin::pin!(share);
        let table = tokio::select! {
            _ = share.as_mut() => panic!("the reply escaped before its final lock wait"),
            table = async {
                probe.ready.arrived.notified().await;
                let table = state.servers.lock().await;
                probe.ready.release.notify_one();
                probe.waiting_for_table.notified().await;
                table
            } => table,
        };
        let mut close = std::pin::pin!(lock_session_outcome_inner(&state, None));
        let response = tokio::select! {
            response = share.as_mut() => response,
            _ = close.as_mut() => panic!("the lock crossed the held table"),
        };
        // The reply must retire even while the table is still unavailable.
        assert!(ui_session_closed(&state));
        drop(table);
        close.await;
        response
    })
    .await
    .expect("locking revokes the original contact reply during its table wait");
    assert!(matches!(
        response,
        tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(listing::STALE)
    ));
    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }
    drop(member);
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_contact_share_retries_original_capture_and_retires_on_lock() {
    let root = tempfile::tempdir().unwrap();
    let group = "Contact preparation custody";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = join_desktop(&founder, &root.path().join("member"), group).await;
    let state = member.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let source = member.installed_source(&state, generation).await;

    for lock in [false, true] {
        let metadata = hold_vault_metadata(&state).await;
        let probe = AdmissionBarrier::new();
        *state.native_text.share_prepare_busy.lock().unwrap() = Some(probe.clone());
        let (mut reply, task) = timeout(LOCAL_SELECTION, async {
            loop {
                let reply = invite_command(
                    &member.window,
                    "share_native_chat_contact",
                    json!({
                        "server": member.row["server"],
                        "expectedContext": member.row["context"],
                    }),
                );
                let pending = member.queue.lock().unwrap().pop();
                if let Some(task) = pending {
                    break (reply, task);
                }
                // A synchronous refusal owns no invocation. Once admitted,
                // this fixture never submits a replacement.
                assert!(matches!(
                    reply.await.unwrap(),
                    tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(membership::BUSY)
                ));
                SystemClock.sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("exactly one Share is admitted by the real router");
        let task = tokio::spawn(task);
        timeout(LOCAL_SELECTION, probe.arrived.notified())
            .await
            .expect("the one Share IPC hit the original pre-sign contention");
        assert!(matches!(
            reply.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        let other_turn = timeout(
            LOCAL_SELECTION,
            source.member_work().foreground(source.negative()),
        )
        .await
        .expect("the retry released the original row")
        .unwrap();
        drop((other_turn, metadata));

        if lock {
            timeout(LOCAL_SELECTION, lock_session_outcome_inner(&state, None))
                .await
                .expect("Lock drains a parked original Share");
        } else {
            probe.release.notify_one();
        }
        let result = timeout(LOCAL_SELECTION, reply).await.unwrap().unwrap();
        timeout(LOCAL_SELECTION, task).await.unwrap().unwrap();
        assert!(member.queue.lock().unwrap().is_empty());
        if lock {
            assert!(matches!(
                result,
                tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(listing::STALE)
            ));
        } else {
            let code = found_value(result);
            let bytes = hex::decode(code.as_str().unwrap()).unwrap();
            catcoms_sync::V2MemberContactData::decode(&bytes).unwrap();
        }
    }
    drop(source);
    drop(member);
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_finishes_a_complete_staged_remove() {
    interrupted_remove_selection(RemoveRecoveryCut::Complete).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_preserves_remove_stage_without_its_archive() {
    interrupted_remove_selection(RemoveRecoveryCut::LegacyStageOnly).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_finishes_remove_from_its_original_pair() {
    interrupted_remove_selection(RemoveRecoveryCut::PairOnly).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_completes_remove_stage_from_its_original_pair() {
    interrupted_remove_selection(RemoveRecoveryCut::StageAndPair).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_cold_founder_completes_remove_archive_prefix_from_its_original_pair() {
    interrupted_remove_selection(RemoveRecoveryCut::PartialArchive).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RemoveRecoveryCut {
    PairOnly,
    StageAndPair,
    LegacyStageOnly,
    PartialArchive,
    Complete,
}

async fn interrupted_remove_selection(cut: RemoveRecoveryCut) {
    use catcoms_app::store::NativeTextColdFounderSource;
    use catcoms_replication::chat::owner_header::OwnerBodyId;
    use catcoms_storage::kept::session_id;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "Covered Remove recovery";
    let mut founder = Desktop::unlock(&path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let original_row = founder.row.clone();
    let member = join_desktop(&founder, &root.path().join("member"), group).await;
    member.close().await;
    let archive_covered = matches!(
        cut,
        RemoveRecoveryCut::Complete | RemoveRecoveryCut::PartialArchive
    );
    let stage_covered = cut != RemoveRecoveryCut::PairOnly;
    let founder = if matches!(
        cut,
        RemoveRecoveryCut::Complete
            | RemoveRecoveryCut::PairOnly
            | RemoveRecoveryCut::PartialArchive
    ) {
        founder
    } else {
        // Exercise the recovered writer at the earlier cut, and the warm
        // writer at the later cut. Both use the same physical write order.
        founder.close().await;
        Desktop::reopen(&path, None, &original_row).await
    };
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    let members = roster["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    let old = members
        .iter()
        .find(|entry| entry["founder"] == false)
        .unwrap();
    let target = OwnerBodyId::from_bytes(
        membership::decode_exact_hex(old["admission"].as_str().unwrap()).unwrap(),
    );
    let expected = json!([members
        .iter()
        .find(|entry| entry["founder"] == true)
        .unwrap()]);
    let directory = first_add_fixture_directory(&path, 0).unwrap();
    let head = directory.join("head.bin");
    let parent = std::fs::read(&head).unwrap();
    let parent_identity = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
    let archives = || {
        std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("h-") && name.ends_with(".bin"))
            })
            .collect::<Vec<_>>()
    };
    let prior_archives = archives();
    {
        let state = founder.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = founder.installed_source(&state, generation).await;
        let caller = source.negative();
        let local = source
            .member_work()
            .foreground(caller.clone())
            .await
            .unwrap();
        let prepared = source.capture(&state).await.unwrap();
        let (result, reached) = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            let run = || prepared.remove_governed_admission(target, &caller);
            if stage_covered {
                NativeTextColdFounderSource::with_staged_removal_refusal_for_test(
                    archive_covered,
                    run,
                )
            } else {
                NativeTextColdFounderSource::with_removal_copy_refusal_for_test(run)
            }
        })
        .await
        .unwrap();
        assert!(
            reached,
            "the original Remove reached the requested cut: {result:?}"
        );
        assert!(result.is_err());
    }
    founder.close().await;
    wait_for_first_add_vault_release(&path).await;
    assert_eq!(
        archives().len(),
        prior_archives.len() + usize::from(archive_covered)
    );
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        parent_identity
    );

    let suffix = std::fs::read_dir(&directory)
        .unwrap()
        .find_map(|record| {
            let name = record.unwrap().file_name();
            name.to_str()?
                .strip_prefix("text.remove.header-attempt.v1.next.")
                .map(str::to_owned)
        })
        .unwrap();
    let attempt = directory.join(format!("text.remove.header-attempt.v1.next.{suffix}"));
    let stage = directory.join(format!("text.remove.head-stage.v1.next.{suffix}"));
    let copy = directory.join(format!("text.remove.output-pair.v1.next.{suffix}"));
    let sealed = std::fs::read(&copy).unwrap();
    let (selected, original_archive) = sealed.split_at(parent.len());
    assert!(!original_archive.is_empty());
    let copy_identity = session_id(&std::fs::File::open(&copy).unwrap()).unwrap();
    let parked = attempt.with_extension("held-attempt");
    let competitor = directory.join(format!("text.add.request.v2.next.{suffix}"));
    assert_ne!(selected, parent);
    let stage_identity = if stage_covered {
        assert_eq!(std::fs::read(&stage).unwrap(), selected);
        Some(session_id(&std::fs::File::open(&stage).unwrap()).unwrap())
    } else {
        assert!(!stage.exists());
        None
    };
    let expect_stage_at_cut = || {
        if stage_covered {
            assert_eq!(std::fs::read(&stage).unwrap(), selected);
            assert_eq!(
                Some(session_id(&std::fs::File::open(&stage).unwrap()).unwrap()),
                stage_identity
            );
        } else {
            assert!(!stage.exists());
        }
    };
    let refuse = || async {
        let (app, window, queue) = app(path.clone(), None, true);
        let unlock = invoke(&window, "1", SECRET);
        run(&queue).await;
        refused(unlock.await.unwrap());
        let state = app.state::<AppState>();
        assert!(state.store.lock().await.is_none());
        assert!(state.servers.lock().await.is_empty());
        assert_eq!(
            session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
            parent_identity
        );
    };
    if cut == RemoveRecoveryCut::LegacyStageOnly {
        let intent = directory.join(format!("text.wal.stage.v1.next.{suffix}"));
        let original_intent = std::fs::read(&intent).unwrap();
        let held_copy = copy.with_extension("parked-modern-recovery-copy");
        std::fs::rename(&copy, &held_copy).unwrap();
        refuse().await;
        wait_for_first_add_vault_release(&path).await;
        assert_eq!(archives().len(), prior_archives.len());
        assert_eq!(std::fs::read(&intent).unwrap(), original_intent);
        assert_eq!(std::fs::read(&head).unwrap(), parent);
        expect_stage_at_cut();
        std::fs::rename(held_copy, &copy).unwrap();
        return;
    }

    std::fs::rename(&attempt, &parked).unwrap();
    refuse().await;
    wait_for_first_add_vault_release(&path).await;
    assert!(!attempt.exists());
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    expect_stage_at_cut();
    std::fs::rename(&parked, &attempt).unwrap();

    std::fs::write(&competitor, b"conflicting Add journal").unwrap();
    refuse().await;
    wait_for_first_add_vault_release(&path).await;
    assert_eq!(
        std::fs::read(&competitor).unwrap(),
        b"conflicting Add journal"
    );
    assert_eq!(std::fs::read(&head).unwrap(), parent);
    expect_stage_at_cut();
    std::fs::remove_file(&competitor).unwrap();

    let mut interrupted_archive = None;
    if cut == RemoveRecoveryCut::PairOnly {
        let torn = &sealed[..sealed.len() - 1];
        std::fs::write(&copy, torn).unwrap();
        refuse().await;
        wait_for_first_add_vault_release(&path).await;
        assert_eq!(std::fs::read(&copy).unwrap(), torn);
        assert!(!stage.exists());
        assert_eq!(archives().len(), prior_archives.len());
        std::fs::write(&copy, &sealed).unwrap();
    } else if cut == RemoveRecoveryCut::StageAndPair {
        let prefix = &selected[..selected.len() / 2];
        let mut wrong = prefix.to_vec();
        wrong[0] ^= 1;
        std::fs::write(&stage, &wrong).unwrap();
        refuse().await;
        wait_for_first_add_vault_release(&path).await;
        assert_eq!(std::fs::read(&stage).unwrap(), wrong);
        assert_eq!(std::fs::read(&copy).unwrap(), sealed);
        assert_eq!(archives().len(), prior_archives.len());
        std::fs::write(&stage, prefix).unwrap();
    } else if cut == RemoveRecoveryCut::PartialArchive {
        let archive = archives()
            .into_iter()
            .find(|path| !prior_archives.contains(path))
            .unwrap();
        let identity = session_id(&std::fs::File::open(&archive).unwrap()).unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(), original_archive);
        let prefix = &original_archive[..original_archive.len() / 2];
        let mut wrong = prefix.to_vec();
        wrong[0] ^= 1;
        std::fs::write(&archive, &wrong).unwrap();
        refuse().await;
        wait_for_first_add_vault_release(&path).await;
        assert_eq!(std::fs::read(&archive).unwrap(), wrong);
        assert_eq!(
            session_id(&std::fs::File::open(&archive).unwrap()).unwrap(),
            identity
        );
        assert_eq!(std::fs::read(&copy).unwrap(), sealed);
        expect_stage_at_cut();
        std::fs::write(&archive, prefix).unwrap();
        interrupted_archive = Some((archive, identity));
    } else if cut == RemoveRecoveryCut::Complete {
        std::fs::write(&copy, b"unreadable private copy").unwrap();
    }

    let mut recovered = Desktop::unlock(&path, None).await;
    recovered.row = original_row.clone();
    assert!(!stage.exists());
    assert_eq!(std::fs::read(&head).unwrap(), selected);
    assert_eq!(archives().len(), prior_archives.len() + 1);
    assert!(archives()
        .iter()
        .any(|archive| std::fs::read(archive).unwrap() == original_archive));
    if let Some((archive, identity)) = interrupted_archive {
        assert_eq!(std::fs::read(&archive).unwrap(), original_archive);
        assert_eq!(
            session_id(&std::fs::File::open(&archive).unwrap()).unwrap(),
            identity
        );
    }
    let installed_id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
    if let Some(id) = stage_identity {
        assert_eq!(installed_id, id);
    }
    if cut == RemoveRecoveryCut::Complete {
        assert_eq!(std::fs::read(&copy).unwrap(), b"unreadable private copy");
        assert_eq!(
            session_id(&std::fs::File::open(&copy).unwrap()).unwrap(),
            copy_identity
        );
    } else {
        assert!(
            !copy.try_exists().unwrap(),
            "the trusted copy is retired after selection"
        );
    }
    let roster = recovered
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(roster["members"], expected);
    recovered.close().await;
    wait_for_first_add_vault_release(&path).await;

    // Once selected, the original archive carries its own complete proof.
    std::fs::rename(&attempt, &parked).unwrap();
    let mut recovered = Desktop::unlock(&path, None).await;
    recovered.row = original_row;
    assert_eq!(
        session_id(&std::fs::File::open(&head).unwrap()).unwrap(),
        installed_id
    );
    let roster = recovered
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(roster["members"], expected);
    recovered.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_reopened_genesis_returns_its_warm_invite_and_accepts_first_join() {
    first_join_after_founder_restart(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_reopened_genesis_mints_and_accepts_its_first_join() {
    first_join_after_founder_restart(false).await;
}

async fn first_join_after_founder_restart(covered_invite: bool) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("founder");
    let group = "First membership after reopen";
    let mut warm = Desktop::unlock(&path, None).await;
    let found = found_request(&warm.window, 1, group);
    run(&warm.queue).await;
    warm.row = found_value(found.await.unwrap());
    let original = warm.row.clone();
    let args = json!({});
    let saved = if covered_invite {
        Some(
            warm.member_command("mint_invite_fresh", invite_mint::BUSY, args.clone())
                .await,
        )
    } else {
        None
    };
    warm.close().await;

    let mut founder = Desktop::unlock(&path, None).await;
    founder.row = original;
    let before_join = founder
        .save(
            "send_message",
            23,
            json!({"text":"Saved before the first Add","replyTo":null}),
        )
        .await;
    let exact = founder.founder_outbox_original(before_join).await;
    if covered_invite {
        let raw = first_add_fixture_directory(&path, 0)
            .unwrap()
            .join("text.pages")
            .join("invite.raw.v1");
        let original = std::fs::read(&raw).unwrap();
        let parked = raw.with_extension("held-raw");
        std::fs::rename(&raw, &parked).unwrap();
        let missing = command_after_busy(
            &founder.window,
            &founder.queue,
            "mint_invite_fresh",
            invite_mint::BUSY,
            json!({"server":founder.row["server"],"expectedContext":founder.row["context"]}),
        )
        .await;
        refused(missing);
        assert!(!raw.exists(), "the incomplete journal was not re-signed");
        assert_eq!(std::fs::read(&parked).unwrap(), original);
        std::fs::rename(parked, raw).unwrap();
    }
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, args.clone())
        .await;
    if let Some(saved) = saved {
        assert_eq!(invite, saved);
    }
    assert_eq!(
        founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, args)
            .await,
        invite,
    );

    let mut joined = Desktop::unlock(&root.path().join("joined"), None).await;
    joined.row = timeout(LOCAL_SELECTION, joined.join_founder(&invite, group))
        .await
        .expect("the actual TCP first Join completed from the restored genesis");
    joined.await_epoch("first joined member", 1).await;
    let roster = founder
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(roster["members"].as_array().unwrap().len(), 2);
    assert_eq!(founder.founder_outbox_original(before_join).await, exact);
    let after_join = founder
        .save(
            "send_message",
            24,
            json!({"text":"Saved after the first Add","replyTo":null}),
        )
        .await;
    let received = joined
        .await_original("first joined member", "new founder message", after_join)
        .await;
    assert_eq!(
        received.1,
        founder.founder_outbox_original(after_join).await
    );

    let original = founder.row.clone();
    founder.close().await;
    let mut reopened = Desktop::unlock(&path, None).await;
    reopened.row = original;
    let retained = reopened
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert_eq!(retained, roster);
    assert_eq!(reopened.founder_outbox_original(before_join).await, exact);
    reopened.close().await;
    joined.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_discovery_yields_before_preparing_the_tcp_probe() {
    let root = tempfile::tempdir().unwrap();
    let group = "Discovery row fairness";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let left_path = root.path().join("left");
    let left = join_desktop(&founder, &left_path, group).await;
    let right = join_desktop(&founder, &root.path().join("right"), group).await;
    left.await_epoch("left", 2).await;
    let expected = right.share().await;
    founder.close().await;
    // Enter this test with no discovery card for the new worker even if
    // the previous connected founder gave the old worker time to sign one.
    let old_row = left.row.clone();
    left.close().await;
    let left = Desktop::reopen(&left_path, None, &old_row).await;

    let requester = left.share().await.peer;
    let state = left.app.state::<AppState>();
    let responder = right.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let work = joined_work(&state, left.row["server"].as_u64().unwrap()).await;
    let scope = keep_session::current(&state, generation).unwrap();
    let (refreshed, release) = BlockingIoBarrier::new();
    let probe = Arc::new(DiscoveryTurnProbe {
        peer: expected.peer,
        requester,
        received: AdmissionBarrier::new(),
        refreshed,
        prepared: AtomicBool::new(false),
        refreshes: std::sync::atomic::AtomicUsize::new(0),
        attempts: std::sync::atomic::AtomicUsize::new(0),
        held_attempt: std::sync::OnceLock::new(),
        first_verified: std::sync::OnceLock::new(),
        verified: Notify::new(),
    });
    *state.native_text.join_discovery_turn_probe.lock().unwrap() = Some(probe.clone());
    *responder
        .native_text
        .join_discovery_turn_probe
        .lock()
        .unwrap() = Some(probe.clone());
    left.open_bridge_route(&expected).await;
    timeout(LOCAL_SELECTION, probe.refreshed.arrived.notified())
        .await
        .expect("the actual signed card refreshed while holding the original row");

    let mut competing = Box::pin(work.foreground(scope));
    pending_once(competing.as_mut()).await;
    drop(release);
    let permit = timeout(LOCAL_SELECTION, competing).await.unwrap().unwrap();
    assert!(
        !probe.prepared.load(Ordering::SeqCst),
        "the already queued row operation enters before any discovery probe is prepared"
    );
    drop(permit);
    timeout(LOCAL_SELECTION, probe.received.arrived.notified())
        .await
        .expect("the first original probe reached the actual TCP responder");
    let held_attempt = *probe.held_attempt.get().unwrap();
    assert!(held_attempt > 0);
    // Cross the former observer timeout while the same paid request still
    // has time to receive and verify its original response.
    SystemClock.sleep(Duration::from_millis(2_250)).await;
    probe.received.release.notify_one();
    timeout(LOCAL_SELECTION, probe.verified.notified())
        .await
        .expect("normal signed discovery finished on the permitted TCP link");
    assert_eq!(probe.first_verified.get(), Some(&held_attempt));
    let refreshes = probe.refreshes.load(Ordering::SeqCst);
    assert!(refreshes > 0);
    timeout(LOCAL_SELECTION, probe.verified.notified())
        .await
        .expect("the same original peer returned a second verified reply");
    assert_eq!(
        probe.refreshes.load(Ordering::SeqCst),
        refreshes,
        "a current signed card skips the refresh turn on the next probe"
    );
    state
        .native_text
        .join_discovery_turn_probe
        .lock()
        .unwrap()
        .take();
    responder
        .native_text
        .join_discovery_turn_probe
        .lock()
        .unwrap()
        .take();
    assert!(probe.prepared.load(Ordering::SeqCst));
    left.close().await;
    right.close().await;
}

async fn exchange(
    desktop: &Desktop,
) -> Result<NativeTextJoinedGoverningExchange, V2MemberSaveRefusal> {
    desktop
        .inspect_joined(|prepared, selection, _, scope| {
            prepared.prepare_governing_exchange(&selection, scope)
        })
        .await
}

async fn no_governing_route(desktop: &Desktop) -> bool {
    desktop
        .inspect_joined(|prepared, row, _, scope| {
            prepared.observe_governing_poll(&row).can_defer(&scope)
        })
        .await
}

async fn request_at_selected_head(desktop: &Desktop) -> zeroize::Zeroizing<Vec<u8>> {
    // This read constructs fixture input before any wire request exists.
    // A contended metadata slot says nothing about the selected head.
    // Release the turn before another read and keep all proof assertions.
    let state = desktop.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let request = timeout(LOCAL_SELECTION, async {
        loop {
            assert_eq!(
                state.ui_session_generation.load(Ordering::SeqCst),
                generation
            );
            match desktop
                .inspect_joined(|prepared, row, _, scope| {
                    prepared.member_add_request_data(&row, &scope)
                })
                .await
            {
                Err(V2MemberSaveRefusal::Busy) => {
                    SystemClock.sleep(Duration::from_millis(25)).await
                }
                result => break result.unwrap(),
            }
        }
    })
    .await
    .expect("read the original selected governing head");
    let mut wire = zeroize::Zeroizing::new(vec![catcoms_rt::CHAT_V2_GOVERNING_KIND]);
    wire.extend_from_slice(&request.encode().unwrap());
    wire
}

async fn founder_is_at_request_head(founder: &Desktop, wire: &[u8]) -> bool {
    let state = founder.app.state::<AppState>();
    let id = founder.row["server"].as_u64().unwrap();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let row = joined_work(&state, id).await;
    let _permit = row
        .foreground(keep_session::current(&state, generation).unwrap())
        .await
        .unwrap();
    let table = state.servers.lock().await;
    table
        .native(&id)
        .unwrap()
        .data()
        .selection
        .founder()
        .unwrap()
        .is_at_cached_governing_tip(catcoms_rt::ProtocolId("/catcoms/rr/1"), wire)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_joined_governing_bridge_keeps_the_original_request_through_contention() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let group = "Membership recovery without the founder";
    let mut founder = Desktop::unlock(&root.join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());

    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let mut bridge = Desktop::unlock(&root.join("bridge"), None).await;
    let bridge_state = bridge.app.state::<AppState>();
    let bridge_startup = AdmissionBarrier::new();
    let governing_start = AdmissionBarrier::new();
    let publication_idle = AdmissionBarrier::new();
    *bridge_state.native_text.join_startup_edge.lock().unwrap() = Some(bridge_startup.clone());
    *bridge_state
        .native_text
        .join_publication_idle_edge
        .lock()
        .unwrap() = Some(publication_idle.clone());
    *bridge_state
        .native_text
        .join_governing_start
        .lock()
        .unwrap() = Some(governing_start.clone());
    let join = invite_command(
        &bridge.window,
        "join_server",
        json!({"inviteHex":invite,"approvedHost":"127.0.0.1","displayName":"Member",
               "serverName":group,"isDm":false,"allowSwitchboards":false}),
    );
    let join_task = tokio::spawn(run(&bridge.queue));
    bridge.row = found_value(timeout(LOCAL_SELECTION, join).await.unwrap().unwrap());
    timeout(LOCAL_SELECTION, bridge_startup.arrived.notified())
        .await
        .unwrap();

    // The installed row's workers are parked. Leave its command exactly
    // in the original UI generation while the physical or UI slot is busy.
    let contact = || {
        invite_command(
            &bridge.window,
            "share_native_chat_contact",
            json!({"server":bridge.row["server"],"expectedContext":bridge.row["context"]}),
        )
    };
    let share = contact();
    let queued = run(&bridge.queue);
    let mut filler = Vec::new();
    while let Ok(credit) = bridge_state.native_text.ui_budget.prepare() {
        filler.push(credit);
    }
    queued.await;
    assert!(matches!(
        share.await.unwrap(),
        tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(membership::BUSY)
    ));
    drop(filler);

    let occupied = hold_vault_metadata(&bridge_state).await;
    let share = contact();
    run(&bridge.queue).await;
    assert!(matches!(
        share.await.unwrap(),
        tauri::ipc::InvokeResponse::Err(error) if error.0.as_str() == Some(membership::BUSY)
    ));
    drop(occupied);
    bridge.share().await;
    assert!(
        !no_governing_route(&bridge).await,
        "original founder is connected"
    );
    bridge_startup.release.notify_one();
    join_task.await.unwrap();
    timeout(LOCAL_SELECTION, publication_idle.arrived.notified())
        .await
        .expect("the original joined outbox checked empty before the next Add");
    let apply = Arc::new(GoverningApplyProbe {
        preparation_busy: AdmissionBarrier::new(),
        short_capture: AtomicBool::new(false),
        submissions: std::sync::atomic::AtomicUsize::new(0),
        received: AdmissionBarrier::new(),
        local_busy: AdmissionBarrier::new(),
        fast_selected: StdMutex::new(None),
        fast_applied: tokio::sync::Notify::new(),
    });
    *bridge_state
        .native_text
        .join_governing_apply_probe
        .lock()
        .unwrap() = Some(apply.clone());
    let lagging_path = root.join("offline");
    let lagging = join_desktop(&founder, &lagging_path, group).await;
    timeout(LOCAL_SELECTION, governing_start.arrived.notified())
        .await
        .unwrap();
    let bridge_id = bridge.row["server"].as_u64().unwrap();
    let generation = bridge_state.ui_session_generation.load(Ordering::SeqCst);
    let local = joined_work(&bridge_state, bridge_id).await;
    let held = local
        .foreground(keep_session::current(&bridge_state, generation).unwrap())
        .await
        .unwrap();
    let (first, ..) = capture_joined_worker(&bridge_state, bridge_id, generation).await;
    let (second, ..) = capture_joined_worker(&bridge_state, bridge_id, generation).await;
    assert!(!first.is_capture_busy_cached());
    assert!(second.is_capture_busy_cached());
    drop(held);
    governing_start.release.notify_one();
    timeout(LOCAL_SELECTION, apply.preparation_busy.arrived.notified())
        .await
        .expect("the first poll reached the occupied preparation slots");
    drop((first, second));
    apply.preparation_busy.release.notify_one();
    timeout(LOCAL_SELECTION, apply.received.arrived.notified())
        .await
        .expect("bridge received the original Add reply");
    assert!(
        apply.short_capture.load(Ordering::SeqCst),
        "the short retry itself got the reply"
    );
    assert_eq!(apply.submissions.load(Ordering::SeqCst), 1);
    let held = bridge_state.servers.lock().await;
    apply.received.release.notify_one();
    timeout(LOCAL_SELECTION, apply.local_busy.arrived.notified())
        .await
        .expect("paid reply hit the held local server table");
    drop(held);
    apply.local_busy.release.notify_one();
    timeout(LOCAL_SELECTION, apply.fast_applied.notified())
        .await
        .expect("the short local retry itself applies the original paid reply");
    // The idle barrier keeps the worker from consuming a redundant wake.
    // Completion above observes the actual applied Add and its wake decision.
    let mut wake = Box::pin(local.publication_wake.notified());
    pending_once(wake.as_mut()).await;
    drop(wake);
    publication_idle.release.notify_one();
    let common = bridge.await_epoch("bridge before disconnection", 2).await;
    assert_eq!(*apply.fast_selected.lock().unwrap(), Some((common, 2)));
    assert_eq!(
        lagging
            .await_epoch("recipient before disconnection", 2)
            .await,
        common
    );
    let previous_poll = request_at_selected_head(&lagging).await;
    assert!(founder_is_at_request_head(&founder, &previous_poll).await);
    assert!(!founder_is_at_request_head(&founder, &previous_poll[..previous_poll.len() - 1]).await);
    let mut wrong_proof = previous_poll.clone();
    *wrong_proof.last_mut().unwrap() ^= 1;
    assert!(!founder_is_at_request_head(&founder, &wrong_proof).await);
    // The original bridge Admission was already in the recipient's prefix.
    let bridge_contact = bridge.share().await;
    let prior = lagging.row.clone();
    lagging.close().await;

    let later = join_desktop(&founder, &root.join("later"), group).await;
    let next = bridge.await_epoch("bridge after the later Add", 3).await;
    assert_eq!(later.await_epoch("later admission", 3).await, next);
    assert!(!founder_is_at_request_head(&founder, &previous_poll).await);
    let current_poll = request_at_selected_head(&later).await;
    assert!(founder_is_at_request_head(&founder, &current_poll).await);
    founder.close().await;
    later.close().await;

    let (app, window, queue) = app(lagging_path.clone(), None, true);
    let startup = AdmissionBarrier::new();
    *app.state::<AppState>()
        .native_text
        .join_governing_start
        .lock()
        .unwrap() = Some(startup.clone());
    // Unlock itself starts recovered workers. Arm the fixture before that
    // command can expose the original recipient.
    unlock_current(&app, &window, &queue).await;
    let mut recipient = Desktop {
        app,
        window,
        queue,
        row: Value::Null,
    };
    let resume = resume_request(&recipient.window);
    run(&recipient.queue).await;
    let resumed = found_value(resume.await.unwrap());
    let [row] = resumed["servers"].as_array().unwrap().as_slice() else {
        panic!("the original offline recipient must have one cold row");
    };
    for field in ["server", "channel", "context"] {
        assert_eq!(row[field], prior[field]);
    }
    recipient.row = row.clone();
    timeout(LOCAL_SELECTION, startup.arrived.notified())
        .await
        .expect("park the recipient's autonomous membership requests");
    timeout(LOCAL_SELECTION, async {
        while !no_governing_route(&recipient).await {
            // A competing cached history read may temporarily make the
            // nonwaiting negative inconclusive.
            SystemClock.sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("founder is offline without an approved helper");
    let recipient_state = recipient.app.state::<AppState>();
    let generation = recipient_state.ui_session_generation.load(Ordering::SeqCst);
    let recipient_source = recipient
        .installed_source(&recipient_state, generation)
        .await;
    let mut observed = Some(
        recipient
            .inspect_joined(|prepared, row, _, _| prepared.observe_governing_poll(&row))
            .await,
    );
    let held = recipient_source
        .member_work()
        .foreground(recipient_source.negative())
        .await
        .unwrap();
    assert!(!timeout(
        LOCAL_SELECTION,
        connected::governing_poll_needs_fifo_for_test(
            &recipient_state,
            &recipient_source,
            &mut observed
        ),
    )
    .await
    .expect("a no-route poll does not queue behind the held row"));
    // Force a fresh observation (no negative cache), then queue a real
    // successor behind the poll before either can acquire the row.
    let mut fresh = None;
    let mut first = Box::pin(connected::governing_poll_needs_fifo_for_test(
        &recipient_state,
        &recipient_source,
        &mut fresh,
    ));
    pending_once(first.as_mut()).await;
    let successor = async {
        let _turn = recipient_source
            .member_work()
            .foreground(recipient_source.negative())
            .await
            .unwrap();
        let (prepared, _) = recipient_source
            .capture_joined(&recipient_state)
            .await
            .unwrap();
        assert!(
            !prepared.is_capture_busy_cached(),
            "poll returned metadata before handoff"
        );
    };
    let mut successor = Box::pin(successor);
    pending_once(successor.as_mut()).await;
    drop(held);
    assert!(!timeout(LOCAL_SELECTION, first).await.unwrap());
    timeout(LOCAL_SELECTION, successor).await.unwrap();
    recipient.connect_once(&bridge_contact).await;
    assert!(
        !no_governing_route(&recipient).await,
        "the original bridge is now approved"
    );
    let held = recipient_source
        .member_work()
        .foreground(recipient_source.negative())
        .await
        .unwrap();
    let mut poll = Box::pin(connected::governing_poll_needs_fifo_for_test(
        &recipient_state,
        &recipient_source,
        &mut observed,
    ));
    pending_once(poll.as_mut()).await;
    let mut successor = Box::pin(
        recipient_source
            .member_work()
            .foreground(recipient_source.negative()),
    );
    pending_once(successor.as_mut()).await;
    drop(held);
    assert!(timeout(LOCAL_SELECTION, poll)
        .await
        .expect("the same observer sees the approved helper and enters the regular FIFO"));
    // The probe drops the entire successful capture without consuming it.
    let turn = timeout(LOCAL_SELECTION, successor).await.unwrap().unwrap();
    let (prepared, _) = recipient_source
        .capture_joined(&recipient_state)
        .await
        .unwrap();
    assert!(!prepared.is_capture_busy_cached());
    drop(prepared);
    drop(turn);
    drop((recipient_source, recipient_state));

    // Wait for the surviving provider's real post-Add attachment. A probe
    // does not apply the returned data or advance the recipient's prefix.
    timeout(LOCAL_SELECTION, async {
        loop {
            if let Ok(input) = exchange(&recipient).await {
                if matches!(
                    timeout(Duration::from_secs(3), input.receive()).await,
                    Ok(Ok(_))
                ) {
                    break;
                }
            }
            SystemClock.sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("the surviving member serves from the common signed prefix");
    assert_eq!(
        recipient.await_epoch("original offline recipient", 2).await,
        common
    );

    let input = timeout(LOCAL_SELECTION, async {
        loop {
            match exchange(&recipient).await {
                Ok(input) => break input,
                Err(V2MemberSaveRefusal::Busy | V2MemberSaveRefusal::Unavailable) => {
                    SystemClock.sleep(Duration::from_millis(25)).await;
                }
                Err(failure) => {
                    panic!("successor preparation failed before submission {failure:?}")
                }
            }
        }
    })
    .await
    .expect("prepare one original governing exchange before occupying the provider");
    let bridge_state = bridge.app.state::<AppState>();
    let id = bridge.row["server"].as_u64().unwrap();
    let generation = bridge_state.ui_session_generation.load(Ordering::SeqCst);
    let work = joined_work(&bridge_state, id).await;
    let held = work
        .foreground(keep_session::current(&bridge_state, generation).unwrap())
        .await
        .unwrap();
    let (pending, waiting) = oneshot::channel();
    let (busy, contended) = oneshot::channel();
    *bridge_state
        .native_text
        .join_governing_pending
        .lock()
        .unwrap() = Some(pending);
    *bridge_state
        .native_text
        .join_governing_table_busy
        .lock()
        .unwrap() = Some(busy);
    let reply = tokio::spawn(input.receive());
    timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap();
    assert!(!reply.is_finished());
    let table = bridge_state.servers.lock().await;
    drop(held);
    timeout(Duration::from_secs(5), contended)
        .await
        .unwrap()
        .unwrap();
    assert!(!reply.is_finished());
    drop(table);
    let paid = timeout(Duration::from_secs(5), reply)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let selected = recipient
        .inspect_joined(move |prepared, row, _, scope| {
            prepared.apply_governing_response(&row, &paid, &scope, &mut OsCryptoRng)
        })
        .await
        .unwrap();
    assert_eq!(selected, (next, 3));
    startup.release.notify_one();
    recipient.close().await;
    bridge.close().await;

    let alone = Desktop::reopen(&lagging_path, None, &prior).await;
    assert_eq!(
        alone.await_epoch("recipient after solo reopen", 3).await,
        next
    );
    alone.close().await;
}
