//! Four real joined peers form two offline bubbles, then exchange their
//! selected history through a single authenticated TCP connection.
use super::*;
use catcoms_app::store::V2MemberSaveRefusal;
use catcoms_replication::chat::{owner_facts::OwnerFactId, ActionId};
use catcoms_rt::PeerId;
use serde_json::{json, Value};
use tauri::Listener;

const LOCAL_SELECTION: Duration = Duration::from_secs(45);
const BRIDGE_SELECTION: Duration = Duration::from_secs(90);

mod founder_archive;
mod governing;
mod rollback;
mod scale;
mod voice;
type Original = (OwnerFactId, [u8; 32]);
type OriginalObservation = Result<Option<Original>, V2MemberSaveRefusal>;

#[derive(Clone, Copy)]
enum OriginalDigestKind {
    RawBytes,
    Audit,
}

struct ArmedGoverningReadback {
    original: std::sync::Weak<server_table::NativeMemberWork>,
    readback: oneshot::Receiver<server_table::GoverningReadbackProof>,
}

struct Desktop {
    app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
    queue: Queue,
    row: Value,
}

async fn upload_member_text(member: &Desktop, name: &str, contents: &[u8]) -> String {
    let server = member.row["server"].as_u64().unwrap();
    let upload = begin_file_upload(
        member.app.state(),
        server,
        Some(member.row["context"].as_str().unwrap().into()),
        "share".into(),
        "text/plain".into(),
        contents.len() as u64,
        None,
    )
    .await
    .unwrap();
    push_file_chunk(
        member.app.handle().clone(),
        member.app.state(),
        server,
        upload.token.clone(),
        0,
        B64.encode(contents),
        None,
    )
    .await
    .unwrap();
    finish_file_upload(
        member.app.handle().clone(),
        member.app.state(),
        server,
        upload.token,
        name.into(),
        "".into(),
        None,
    )
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_empty_founder_receives_its_members_first_upload() {
    let root = tempfile::tempdir().unwrap();
    let group = "First member upload";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = governing::join_desktop(&founder, &root.path().join("member"), group).await;
    let cid = upload_member_text(&member, "first.txt", b"Only the member holds this").await;
    timeout(Duration::from_secs(120), async {
        loop {
            let files = founder
                .member_command("get_native_workspace_files", membership::BUSY, json!({}))
                .await;
            if files["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["cid"] == cid && f["author_verified"] == true)
            {
                return;
            }
            SystemClock.sleep(Duration::from_millis(300)).await;
        }
    })
    .await
    .expect("an idle founder receives its member's first verified listing");
    let opened = founder
        .member_command(
            "read_native_workspace_file",
            membership::BUSY,
            json!({"cid":cid,"maxBytes":512}),
        )
        .await;
    assert_eq!(
        B64.decode(opened.as_str().unwrap()).unwrap(),
        b"Only the member holds this"
    );
    member.close().await;
    founder.close().await;
}

/// Found before joining and publish a second edit afterwards. No archive,
/// manual refresh action, shared store, or mock transport connects the apps.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_workspace_founder_wiki_reaches_joined_desktop_over_original_mesh() {
    let root = tempfile::tempdir().unwrap();
    let group = "Workspace Wiki delivery";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let save = |page: &str, body: &str, token: u8| json!({"page":page,"target":null,"body":body,"token":format!("{token:02x}").repeat(16)});
    // Exactly 64 KiB of deterministic, high-entropy UTF-8 must travel on the
    // unchanged 64 KiB mesh RPC. A smaller successor proves the cursor advanced.
    let mut random = <rand_chacha::ChaCha20Rng as rand_core::SeedableRng>::seed_from_u64(84731);
    let large: String = (0..16384)
        .map(|_| {
            char::from_u32(0x20000 + (rand_core::RngCore::next_u32(&mut random) % 0x80000)).unwrap()
        })
        .collect();
    founder
        .member_command(
            "save_native_workspace_wiki",
            membership::BUSY,
            save("Large page", &large, 71),
        )
        .await;
    founder.member_command("create_native_workspace_event",membership::BUSY,
        json!({"title":"Picnic","body":"Bring tea","startTs":1000,"endTs":0,"image":"","token":"15".repeat(16)})).await;
    let server = founder.row["server"].as_u64().unwrap();
    // More than a wire window: the second page reuses the same verified
    // source read and must continue on the same Discovery grant and connection.
    let shared = b"Picnic provisions. ".repeat(16_000);
    let ticket = begin_file_upload(
        founder.app.state(),
        server,
        Some(founder.row["context"].as_str().unwrap().into()),
        "share".into(),
        "text/plain".into(),
        shared.len() as u64,
        None,
    )
    .await
    .unwrap();
    push_file_chunk(
        founder.app.handle().clone(),
        founder.app.state(),
        server,
        ticket.token.clone(),
        0,
        B64.encode(&shared),
        None,
    )
    .await
    .unwrap();
    let file_cid = finish_file_upload(
        founder.app.handle().clone(),
        founder.app.state(),
        server,
        ticket.token,
        "picnic.txt".into(),
        "".into(),
        None,
    )
    .await
    .unwrap();
    let member = governing::join_desktop(&founder, &root.path().join("member"), group).await;
    founder
        .member_command(
            "save_native_workspace_wiki",
            membership::BUSY,
            save("Shared Wiki", "After joining", 72),
        )
        .await;
    founder
        .member_command(
            "apply_native_workspace_announcement",
            membership::BUSY,
            json!({"edit":{"kind":"post","text":"Picnic is on"},"token":"12".repeat(16)}),
        )
        .await;
    let mut observed = [false; 5];
    let settled = timeout(std::time::Duration::from_secs(180), async {
        loop {
            let wiki = member
                .member_command("get_native_workspace_wiki", membership::BUSY, json!({}))
                .await;
            let events = member
                .member_command("get_native_workspace_events", membership::BUSY, json!({}))
                .await;
            let news = member
                .member_command(
                    "get_native_workspace_announcements",
                    membership::BUSY,
                    json!({}),
                )
                .await;
            let files = member
                .member_command("get_native_workspace_files", membership::BUSY, json!({}))
                .await;
            observed = [
                wiki["pages"]["Large page"] == large,
                wiki["pages"]["Shared Wiki"] == "After joining",
                events[0]["title"] == "Picnic",
                news["rows"][0]["text"] == "Picnic is on",
                files["files"][0]["cid"] == file_cid,
            ];
            if observed.iter().all(|v| *v) {
                assert_eq!(events[0]["mine"], false);
                assert_eq!(news["rows"][0]["mine"], false);
                assert_eq!(files["files"][0]["author_verified"], true);
                break;
            }
            catcoms_rt::Clock::sleep(&SystemClock, std::time::Duration::from_secs(2)).await;
        }
    })
    .await;
    assert!(
        settled.is_ok(),
        "founder revisions present [large wiki, new wiki, event, announcement, file]: {observed:?}"
    );
    let fetched = member
        .member_command(
            "read_native_workspace_file",
            membership::BUSY,
            json!({"cid":file_cid,"maxBytes":shared.len()}),
        )
        .await;
    assert_eq!(B64.decode(fetched.as_str().unwrap()).unwrap(), shared);
    let files = member
        .member_command("get_native_workspace_files", membership::BUSY, json!({}))
        .await;
    assert_eq!(files["files"][0]["held"], files["files"][0]["total"]);

    // Only the former reader holds these two windows after the founder closes.
    // The final member has the attested manifest but must fetch from a joined holder.
    let reader = governing::join_desktop(&founder, &root.path().join("reader"), group).await;
    member
        .await_epoch("holder selects the reader's admission", 2)
        .await;
    reader.await_epoch("reader selects the same epoch", 2).await;
    timeout(Duration::from_secs(120), async {
        loop {
            let index = reader
                .member_command("get_native_workspace_files", membership::BUSY, json!({}))
                .await;
            if let Some(row) = index["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["cid"] == file_cid)
            {
                assert_eq!(row["held"], 0);
                break;
            }
            SystemClock.sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("the new reader has only the verified listing");
    let contact = member.share().await;
    reader.connect_once(&contact).await;
    founder.close().await;
    let copy = reader
        .member_command(
            "read_native_workspace_file",
            membership::BUSY,
            json!({"cid":file_cid,"maxBytes":shared.len()}),
        )
        .await;
    assert_eq!(B64.decode(copy.as_str().unwrap()).unwrap(), shared);
    let verified = reader
        .member_command("get_native_workspace_files", membership::BUSY, json!({}))
        .await;
    assert_eq!(verified["files"][0]["held"], verified["files"][0]["total"]);
    // A member can also introduce a completely new listing after the founder
    // has gone. The final byte read must originate at the new uploader.
    let contents = b"Member upload while founder is offline";
    let new_cid = upload_member_text(&member, "member.txt", contents).await;
    timeout(Duration::from_secs(150), async {
        loop {
            let items = reader
                .member_command("get_native_workspace_files", membership::BUSY, json!({}))
                .await;
            if items["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["cid"] == new_cid && f["author_verified"] == true)
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(750)).await;
        }
    })
    .await
    .expect("the new member-authored listing reached the other desktop");
    let read = reader
        .member_command(
            "read_native_workspace_file",
            membership::BUSY,
            json!({"cid":new_cid,"maxBytes":contents.len()}),
        )
        .await;
    assert_eq!(B64.decode(read.as_str().unwrap()).unwrap(), contents);
    // Each ordinary member creates directly while the founder is closed.
    let add_event = |title: &str, token: &str| json!({"title":title,"body":"","startTs":2000,"endTs":0,"image":"","token":token.repeat(16)});
    member
        .member_command(
            "create_native_workspace_event",
            membership::BUSY,
            add_event("Practice", "16"),
        )
        .await;
    reader
        .member_command(
            "create_native_workspace_event",
            membership::BUSY,
            add_event("Concert", "17"),
        )
        .await;
    let mut deletion = serde_json::Value::Null;
    timeout(Duration::from_secs(150), async {
        loop {
            let mut ready = true;
            for (desktop, own) in [(&member, "Practice"), (&reader, "Concert")] {
                let events = desktop
                    .member_command("get_native_workspace_events", membership::BUSY, json!({}))
                    .await;
                let rows = events.as_array().unwrap();
                for title in ["Practice", "Concert"] {
                    if let Some(row) = rows.iter().find(|e| e["title"] == title) {
                        assert_eq!(row["mine"], title == own);
                        if title == "Practice" {
                            deletion = json!({"id":row["id"],"version":row["version"]});
                        }
                    } else {
                        ready = false;
                    }
                }
            }
            if ready {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("both peers see both events with the founder offline");
    member
        .member_command("delete_native_workspace_event", membership::BUSY, deletion)
        .await;
    timeout(Duration::from_secs(150), async {
        loop {
            let events = reader
                .member_command("get_native_workspace_events", membership::BUSY, json!({}))
                .await;
            let rows = events.as_array().unwrap();
            if rows.iter().all(|e| e["title"] != "Practice")
                && rows.iter().any(|e| e["title"] == "Concert")
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the creator's delete reaches the other peer");
    let page = "Member notebook";
    let first = member
        .member_command(
            "save_native_workspace_wiki",
            membership::BUSY,
            save(page, "Written with the founder offline", 80),
        )
        .await;
    let target = first["target"].as_str().unwrap();
    timeout(Duration::from_secs(150), async {
        loop {
            let wiki = reader
                .member_command("get_native_workspace_wiki", membership::BUSY, json!({}))
                .await;
            if wiki["pages"][page] == "Written with the founder offline" {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("reader sees a new ordinary Wiki page with founder offline");
    reader.member_command("save_native_workspace_wiki",membership::BUSY,
        json!({"page":page,"target":target,"body":"Updated by its reader","token":"51".repeat(16)})).await;
    timeout(Duration::from_secs(150), async {
        loop {
            let wiki = member
                .member_command("get_native_workspace_wiki", membership::BUSY, json!({}))
                .await;
            if wiki["pages"][page] == "Updated by its reader" {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the original writer sees the reader's edit while founder is offline");
    reader.close().await;
    member.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_members_exchange_announcement_posts_and_reactions_while_the_founder_is_offline() {
    async fn observed(d: &Desktop, owners: &[&str]) -> (String, String, String) {
        timeout(Duration::from_secs(150), async {
            loop {
                let view = d
                    .member_command(
                        "get_native_workspace_announcements",
                        membership::BUSY,
                        json!({}),
                    )
                    .await;
                if let Some(row) = view["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["text"] == "Meet at noon")
                {
                    let by = row["reactions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| r["emoji"] == "tea")
                        .and_then(|r| r["by"].as_array())
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_str().unwrap())
                        .collect::<std::collections::BTreeSet<_>>();
                    if by == owners.iter().copied().collect() {
                        return (
                            row["id"].as_str().unwrap().to_owned(),
                            row["target"].as_str().unwrap().to_owned(),
                            view["identity"].as_str().unwrap().to_owned(),
                        );
                    }
                }
                SystemClock.sleep(Duration::from_millis(600)).await;
            }
        })
        .await
        .expect("selected member received the announcement and expected reaction owners")
    }
    let root = tempfile::tempdir().unwrap();
    async fn find_post(d: &Desktop, text: &str, present: bool) -> serde_json::Value {
        timeout(Duration::from_secs(150), async {
            loop {
                let board = d
                    .member_command(
                        "get_native_workspace_announcements",
                        membership::BUSY,
                        json!({}),
                    )
                    .await;
                let post = board["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["text"] == text);
                if post.is_some() == present {
                    return post.cloned().unwrap_or(serde_json::Value::Null);
                }
                SystemClock.sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .expect("member noticeboard reached requested state")
    }
    let group = "Member announcement posts and reactions";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let a = governing::join_desktop(&founder, &root.path().join("a"), group).await;
    let b = governing::join_desktop(&founder, &root.path().join("b"), group).await;
    a.await_epoch("first reader sees second admission", 2).await;
    b.await_epoch("second reader sees first admission", 2).await;
    founder
        .member_command(
            "apply_native_workspace_announcement",
            membership::BUSY,
            json!({
                "edit":{"kind":"post","text":"Meet at noon"},"token":"28".repeat(16)
            }),
        )
        .await;
    founder
        .member_command(
            "apply_native_workspace_announcement",
            membership::BUSY,
            json!({"edit":{"kind":"policy","on":true},"token":"32".repeat(16)}),
        )
        .await;
    let grant = timeout(Duration::from_secs(150), async {
        loop {
            let board = a
                .member_command(
                    "get_native_workspace_announcements",
                    membership::BUSY,
                    json!({}),
                )
                .await;
            if let Some(grant) = board["postingGrant"].as_str() {
                break grant.to_owned();
            }
            SystemClock.sleep(Duration::from_millis(300)).await;
        }
    })
    .await
    .unwrap();
    let (id, target, alice) = observed(&a, &[]).await;
    let (bid, btarget, bob) = observed(&b, &[]).await;
    assert_eq!((&id, &target), (&bid, &btarget));
    assert_ne!(alice, bob);
    b.connect_once(&a.share().await).await;
    founder.close().await;
    let create = json!({"edit":{"kind":"post","text":"Ordinary member notice","postingGrant":grant},"token":"33".repeat(16)});
    for _ in 0..2 {
        a.member_command(
            "apply_native_workspace_announcement",
            membership::BUSY,
            create.clone(),
        )
        .await;
    }
    let notice = find_post(&b, "Ordinary member notice", true).await;
    assert_eq!(notice["mine"], false);
    assert_eq!(notice["privateDraft"], false);
    a.member_command("apply_native_workspace_announcement",membership::BUSY,json!({"edit":{"kind":"edit",
        "id":notice["id"],"expectedTarget":notice["target"],"text":"Updated ordinary notice"},"token":"34".repeat(16)})).await;
    find_post(&b, "Updated ordinary notice", true).await;
    a.member_command(
        "apply_native_workspace_announcement",
        membership::BUSY,
        json!({"edit":{"kind":"delete",
        "id":notice["id"],"expectedTarget":notice["target"]},"token":"35".repeat(16)}),
    )
    .await;
    find_post(&b, "Updated ordinary notice", false).await;
    let reaction = |on, token: &str, shown: &str| json!({"edit":{"kind":"reaction","id":id,"expectedTarget":shown,"emoji":"tea","on":on},"token":token.repeat(16)});
    a.member_command(
        "apply_native_workspace_announcement",
        membership::BUSY,
        reaction(true, "27", &"00".repeat(32)),
    )
    .await;
    observed(&a, &[]).await;
    for _ in 0..2 {
        a.member_command(
            "apply_native_workspace_announcement",
            membership::BUSY,
            reaction(true, "29", &target),
        )
        .await;
    }
    observed(&b, &[&alice]).await;
    b.member_command(
        "apply_native_workspace_announcement",
        membership::BUSY,
        reaction(true, "30", &target),
    )
    .await;
    observed(&a, &[&alice, &bob]).await;
    a.member_command(
        "apply_native_workspace_announcement",
        membership::BUSY,
        reaction(false, "31", &target),
    )
    .await;
    observed(&b, &[&bob]).await;
    let rows = [("a", a.row.clone()), ("b", b.row.clone())];
    a.close().await;
    b.close().await;
    for (dir, row) in rows {
        let cold = Desktop::reopen(&root.path().join(dir), None, &row).await;
        assert_eq!(observed(&cold, &[&bob]).await.0, id);
        find_post(&cold, "Updated ordinary notice", false).await;
        cold.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_departed_studio_requester_cancels_an_already_detached_workspace_turn() {
    use catcoms_app::store::{NativeStudioRequest, NativeWikiAction};
    struct Paused {
        original: Arc<NativeStudioRequest>,
        edge: Arc<BlockingIoBarrier>,
    }
    impl files::WorkspaceJob for Paused {
        fn completed(&self) -> bool {
            self.original.completed()
        }
        fn action(&self) -> NativeWikiAction<'_> {
            self.edge.wait_once();
            NativeWikiAction::Studio(&self.original)
        }
    }

    let root = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&desktop.window, 1, "Scoped Studio reply");
    run(&desktop.queue).await;
    desktop.row = found_value(found.await.unwrap());
    let state = desktop.app.state::<AppState>();
    let source = desktop
        .installed_source(&state, state.ui_session_generation.load(Ordering::SeqCst))
        .await;
    let (depart, signal) = tokio::sync::watch::channel(false);
    let scope = source
        .negative()
        .require_also(Arc::new(catcoms_rt::RequestCancellation::new(signal, None)));
    let (edge, release) = BlockingIoBarrier::new();
    let original = Arc::new(NativeStudioRequest::prepare());
    let job = Paused {
        original: original.clone(),
        edge: edge.clone(),
    };
    let mut waiting = Box::pin(files::workspace_turn_scoped(
        &source, true, &state, job, scope,
    ));
    tokio::select! {
        _ = edge.arrived.notified() => {}
        _ = &mut waiting => panic!("workspace turn returned before its blocking worker entered"),
    }
    // Dropping the async waiter cannot abort spawn_blocking. Its original
    // cancellation must travel into the store before authorization or graph work.
    depart.send_replace(true);
    drop(waiting);
    drop(release);
    let turn = timeout(
        LOCAL_SELECTION,
        source.member_work().foreground(source.negative()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!original.completed());
    drop(turn);
    drop(source);
    desktop.close().await;
}

/// Exercise the same guarded own-history read the timeline requests. A read
/// selects the revision to watch and only returns evidence the background
/// recovery worker has already obtained from a real silent holder.
async fn await_silent_copies(
    author: &Desktop,
    create: ActionId,
    revision: ActionId,
    expected: &[String],
) {
    let original = id_hex(create);
    let revision = id_hex(revision);
    let mut last = Value::Null;
    timeout(Duration::from_secs(150), async {
        loop {
            last = author
                .row_command(
                    "get_message_page",
                    history::BUSY,
                    json!({"ownAction": original, "presentation":"confirmed-copies"}),
                )
                .await;
            if last["item"]["revision"] == revision
                && last["item"]["holders"].as_array().is_some_and(|holders| {
                    holders.len() == expected.len()
                        && expected.iter().all(|admission| {
                            holders
                                .iter()
                                .any(|holder| holder.as_str() == Some(admission))
                        })
                })
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("silent peers did not confirm {revision}: {last:?}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn automatic_discovery_reconnects_two_members_without_the_founder_or_saved_contacts() {
    let root = tempfile::tempdir().unwrap();
    let group = "Automatic member discovery";
    let a = root.path().join("author");
    let b = root.path().join("reader");
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let author = governing::join_desktop(&founder, &a, group).await;
    let reader = governing::join_desktop(&founder, &b, group).await;
    author.await_epoch("author selects reader", 2).await;
    reader.await_epoch("reader selects author", 2).await;
    let founder_row = founder.row.clone();
    founder.close().await;
    async fn exchange(author: &Desktop, reader: &Desktop, page: &str, token: &str) {
        use tauri::Listener;
        // The renderer subscribes once and reads the projection on native
        // change. Require that very wake: repeated refresh IPC must not be
        // what drives peer discovery or a cold reader's catch-up.
        let changed = Arc::new(tokio::sync::Notify::new());
        let notify = changed.clone();
        let listener = reader
            .app
            .listen_any("chat-v2-workspace-document", move |event| {
                if serde_json::from_str::<Value>(event.payload())
                    .is_ok_and(|event| event["document"] == "wiki")
                {
                    notify.notify_one();
                }
            });
        let saved = author
            .member_command(
                "save_native_workspace_wiki",
                membership::BUSY,
                json!({
                    "page":page,"target":null,"body":"Direct member edit","token":token.repeat(16)
                }),
            )
            .await;
        assert!(
            saved["target"].is_string(),
            "author must commit {page}: {saved}"
        );
        let local = author
            .member_command("get_native_workspace_wiki", membership::BUSY, json!({}))
            .await;
        assert_eq!(
            local["pages"][page], "Direct member edit",
            "author's durable projection for {page}"
        );
        eprintln!("automatic discovery: waiting for native notification for {page}");
        let result = timeout(Duration::from_secs(100), async {
            loop {
                changed.notified().await;
                let wiki = reader
                    .member_command("get_native_workspace_wiki", membership::BUSY, json!({}))
                    .await;
                if wiki["pages"][page] == "Direct member edit" {
                    break;
                }
            }
        })
        .await;
        reader.app.unlisten(listener);
        if result.is_err() {
            // The writer in the last phase is the returned founder. Only the
            // receiving ordinary member owns a joined-row diagnostic.
            let holders = reader
                .inspect_joined(|_, row, _, _| row.copy_holders().map(|peers| peers.len()))
                .await;
            panic!(
                "automatic discovery missed {page}. Receiving member's live grants: {holders:?}"
            );
        }
    }
    exchange(&author, &reader, "After founder closed", "61").await;
    let rows = (author.row.clone(), reader.row.clone());
    author.close().await;
    reader.close().await;
    let reader = Desktop::reopen(&b, None, &rows.1).await;
    let author = Desktop::reopen(&a, None, &rows.0).await;
    exchange(&reader, &author, "After both restarted", "62").await;
    let returned = Desktop::reopen(&root.path().join("founder"), None, &founder_row).await;
    exchange(&returned, &reader, "After founder returns", "63").await;
    returned.close().await;
    author.close().await;
    reader.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn silent_holders_confirm_the_exact_outbox_revision_without_posting_replies() {
    let root = tempfile::tempdir().unwrap();
    let group = "Silent delivery";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let author = governing::join_desktop(&founder, &root.path().join("author"), group).await;
    let reader = governing::join_desktop(&founder, &root.path().join("reader"), group).await;
    author.await_epoch("author selects reader", 2).await;
    reader.await_epoch("reader selects author", 2).await;
    reader.connect_once(&author.share().await).await;
    let mut holders = Vec::new();
    for member in [&author, &reader] {
        let roster = member
            .member_command("get_native_chat_members", membership::BUSY, json!({}))
            .await;
        holders.push(
            roster["members"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["you"] == true)
                .unwrap()["admission"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let create = founder
        .save(
            "send_message",
            91,
            json!({"text":"Two silent holders","replyTo":null}),
        )
        .await;
    await_silent_copies(&founder, create, create, &holders).await;
    // B just proved possession of F's post. Asking B for exactly that same ID
    // from A must produce the successful empty response, never F's bytes.
    let target_peer = reader.share().await.peer;
    let stale = author
        .inspect_joined(move |ready, row, channel, scope| {
            let holders = row.copy_holders().expect("current Discovery contacts");
            let mut old = holders
                .iter()
                .find(|h| h.peer == target_peer)
                .unwrap()
                .clone();
            old.generation = holders
                .iter()
                .find(|h| h.peer != target_peer)
                .unwrap()
                .generation
                .clone();
            ready.prepare_author_copy_exchange(&row, channel, old, create, scope, &mut OsCryptoRng)
        })
        .await;
    assert!(
        matches!(stale, Err(V2MemberSaveRefusal::Stale)),
        "a replaced grant cannot transmit the selected ActionId"
    );
    timeout(LOCAL_SELECTION, async {
        loop {
            let prepared = author
                .inspect_joined(move |ready, row, channel, scope| {
                    let holder = row
                        .copy_holders()
                        .unwrap_or_default()
                        .into_iter()
                        .find(|h| h.peer == target_peer)
                        .ok_or(V2MemberSaveRefusal::Stale)?;
                    ready.prepare_author_copy_exchange(
                        &row,
                        channel,
                        holder,
                        create,
                        scope,
                        &mut OsCryptoRng,
                    )
                })
                .await;
            if let Ok(exchange) = prepared {
                if let Ok(response) = exchange.receive().await {
                    if let Ok(page) = author
                        .inspect_joined(move |ready, row, _, scope| {
                            ready.open_history_response(&row, response, &scope)
                        })
                        .await
                    {
                        assert!(page.is_current_cached() && page.author_copy().is_none());
                        break;
                    }
                }
            }
            SystemClock.sleep(Duration::from_millis(650)).await;
        }
    })
    .await
    .expect("third-party archive record receives an authenticated negative answer");
    let founder_contact = founder.share().await;
    let founder_admission = hex::encode(founder_contact.admission.as_bytes());
    let post = author
        .save(
            "send_message",
            92,
            json!({"text":"Original","replyTo":null}),
        )
        .await;
    let busy_open = Arc::new(super::super::copy_receipts::OpenProbe {
        revision: post,
        peer: founder_contact.peer,
        received: Default::default(),
        attempts: Default::default(),
    });
    *author
        .app
        .state::<AppState>()
        .native_text
        .copy_reply_probe
        .lock()
        .unwrap() = Some(busy_open.clone());
    await_silent_copies(
        &author,
        post,
        post,
        &[founder_admission, holders[1].clone()],
    )
    .await;
    assert_eq!(
        busy_open.received.load(Ordering::SeqCst),
        1,
        "one physical founder reply"
    );
    assert!(
        busy_open.attempts.load(Ordering::SeqCst) >= 2,
        "the busy opener replayed that reply"
    );
    founder.close().await;
    let edit = author
        .save(
            "edit_message",
            93,
            json!({"messageId":id_hex(post),"expectedRevision":id_hex(post),"text":"Changed"}),
        )
        .await;
    await_silent_copies(&author, post, edit, &holders[1..]).await;
    reader.close().await;
    author.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_server_profiles_cold_solo_save_after_its_only_media_bank_is_lost() {
    fn first_bank(path: &Path, depth: u8) -> Option<std::path::PathBuf> {
        assert!(depth < 12, "bounded isolated fixture tree");
        std::fs::read_dir(path).unwrap().find_map(|entry| {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                first_bank(&entry.path(), depth + 1)
            } else {
                let name = entry.file_name();
                let name = name.to_str()?;
                (name.starts_with("workspace-profiles-") && name.ends_with(".slot-0-1"))
                    .then(|| entry.path())
            }
        })
    }

    let root = tempfile::tempdir().unwrap();
    // The normal first-launch path creates the vault itself.
    let path = &root.path().join("solo");
    let mut d = Desktop::unlock(path, None).await;
    let found = found_request(&d.window, 1, "Solo");
    run(&d.queue).await;
    d.row = found_value(found.await.unwrap());
    let row = d.row.clone();
    let mut profile = json!({"name":"Meower","color":"#4488ff","font":"system","effect":"none",
        "description":"First","bubble":"","avatar":"","banner":""});
    let old = d
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    let get = json!({"admission":old["admission"]});
    d.close().await;
    // Damage just the media in our closed, isolated fixture, preserving its authenticated index.
    std::fs::write(first_bank(path, 0).unwrap(), b"lost media").unwrap();
    let d = Desktop::reopen(path, None, &row).await;
    assert_eq!(
        d.member_command("get_native_server_profile", membership::BUSY, get.clone())
            .await,
        Value::Null
    );
    profile["description"] = json!("New bio");
    let saved = d
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    assert_ne!(saved["version"], old["version"]);
    assert_eq!(saved["profile"], profile);
    d.close().await;
    let d = Desktop::reopen(path, None, &row).await;
    assert_eq!(
        d.member_command("get_native_server_profile", membership::BUSY, get)
            .await,
        saved
    );
    d.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_server_profiles_save_solo_and_relay_the_latest_after_both_authors_leave() {
    let root = tempfile::tempdir().unwrap();
    let group = "Server profiles";
    let founder_path = root.path().join("founder");
    let mut founder = Desktop::unlock(&founder_path, None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let profile = json!({"name":"Meower","color":"#4488ff","font":"system","effect":"none",
        "description":"Founder bio","bubble":"","avatar":"","banner":""});
    assert_eq!(
        founder
            .member_command("get_native_server_profile", membership::BUSY, json!({}))
            .await,
        json!({})
    );
    let solo = founder
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    assert_eq!(solo["profile"], profile);
    let founder_row = founder.row.clone();
    founder.close().await;
    let founder = Desktop::reopen(&founder_path, None, &founder_row).await;
    assert_eq!(
        founder
            .member_command(
                "get_native_server_profile",
                membership::BUSY,
                json!({"admission":solo["admission"]})
            )
            .await,
        solo
    );
    // Both joins and the writer's subsequent catch-up use one recovered
    // founder. Defer redundant at-tip polls until the reader has its Welcome,
    // then give the writer a chance to request the missing Add. Inbound
    // handlers and the real Join, governing and publication paths stay live.
    let join = async |name: &str| {
        let invite = founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await;
        let mut desktop = Desktop::unlock(&root.path().join(name), None).await;
        let start = park_governing_start(&desktop.app);
        desktop.row = desktop.join_founder(&invite, group).await;
        (desktop, start)
    };
    let (member, writer_start) = join("member").await;
    let (reader, reader_start) = join("reader").await;
    writer_start.release.notify_one();
    member
        .await_epoch("profile writer sees the reader", 2)
        .await;
    reader_start.release.notify_one();
    reader
        .await_epoch("profile reader sees the writer", 2)
        .await;
    reader.connect_once(&member.share().await).await;
    // Drain the founder's earlier record before arming a probe for the joined
    // author's change. A later relay of the founder's revision is then equal.
    let founder_query = json!({"admission":solo["admission"]});
    timeout(Duration::from_secs(60), async {
        while reader
            .member_command(
                "get_native_server_profile",
                membership::BUSY,
                founder_query.clone(),
            )
            .await
            != solo
        {
            SystemClock.sleep(Duration::from_millis(400)).await;
        }
    })
    .await
    .expect("the joined reader catches up to the founder's earlier profile");
    founder.close().await;
    // The founder is offline. A solo edit, including media, is readable locally
    // immediately and converges to the author's latest signed revision on the other member.
    let mut profile = json!({"name":"Rowan","color":"#4488ff","font":"system","effect":"none",
        "description":"First bio","bubble":"","avatar":"R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==","banner":""});
    let first = member
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    let query = json!({"admission":first["admission"]});
    timeout(Duration::from_secs(45), async {
        loop {
            if reader
                .member_command("get_native_server_profile", membership::BUSY, query.clone())
                .await
                == first
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the reader sees the earlier profile before the retry scenario");

    profile["description"] = json!("Settled bio");
    let state = member.app.state::<AppState>();
    let wakes = &state.native_text.profile_save_wakes;
    let earlier_wakes = wakes.load(Ordering::SeqCst);
    let settled = {
        let probe = MembershipReplyProbe::new();
        *state.native_text.profile_save_reply_probe.lock().unwrap() = Some(probe.clone());
        let mut workers = tokio::task::JoinSet::new();
        let save_once = command_after_busy_at(
            &member.window,
            &member.queue,
            "set_native_server_profile",
            membership::BUSY,
            json!({"server": member.row["server"], "expectedContext": member.row["context"], "profile": profile}),
            CommandCompletion::Reply(&mut workers),
        );
        let expired = timeout(Duration::from_secs(45), async {
            let mut save_once = std::pin::pin!(save_once);
            let table = tokio::select! {
                _ = save_once.as_mut() => panic!("Profile returned before waiting for its result"),
                table = async {
                    probe.ready.arrived.notified().await;
                    let table = state.servers.lock().await;
                    probe.ready.release.notify_one();
                    probe.waiting_for_table.notified().await;
                    table
                } => table,
            };
            let reply = save_once.await;
            drop(table);
            reply
        })
        .await
        .expect("the completed save expires before it can wake publication");
        let tauri::ipc::InvokeResponse::Err(expired) = expired else {
            panic!("The original profile save unexpectedly returned success");
        };
        assert_eq!(
            expired.0,
            "The workspace view changed while the request was finishing."
        );
        while let Some(worker) = workers.join_next().await {
            worker.unwrap();
        }
        *state.native_text.profile_save_reply_probe.lock().unwrap() = None;
        member
            .member_command("get_native_server_profile", membership::BUSY, query.clone())
            .await
    };
    assert_ne!(settled["version"], first["version"]);
    assert_eq!(settled["profile"], profile);
    assert_eq!(wakes.load(Ordering::SeqCst), earlier_wakes);
    let retried = member
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    assert_eq!(retried, settled, "the retry reuses the settled revision");
    assert_eq!(wakes.load(Ordering::SeqCst), earlier_wakes + 1);
    // Periodic replay is also allowed to deliver the settled revision. Observe
    // the author's targeted wake directly, then start a distinct receive turn.
    timeout(Duration::from_secs(60), async {
        while reader
            .member_command("get_native_server_profile", membership::BUSY, query.clone())
            .await
            != settled
        {
            SystemClock.sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the reader sees the settled revision before the next save");

    // Capture an actual joined UI reply before the next receive. It can enter
    // the same publication fence after the foreground permit has been released.
    let competing = timeout(Duration::from_secs(45), async {
        loop {
            match reader
                .inspect_joined(|ready, row, _, scope| {
                    ready.workspace_wiki(
                        &row,
                        &scope,
                        catcoms_app::store::NativeWikiAction::Profiles,
                        &SystemClock,
                        &mut OsCryptoRng,
                    )
                })
                .await
            {
                Ok(reply) => break reply,
                Err(V2MemberSaveRefusal::Busy) => {
                    SystemClock.sleep(Duration::from_millis(200)).await;
                }
                Err(other) => panic!("the competing profile reply was refused: {other:?}"),
            }
        }
    })
    .await
    .expect("capture the competing publication before the remote save");
    let probe = ProfileReceiveProbe::new();
    *reader
        .app
        .state::<AppState>()
        .native_text
        .profile_receive_probe
        .lock()
        .unwrap() = Some(probe.clone());
    let invalidated = Arc::new(Notify::new());
    let notice_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let watch_notice = Arc::new(AtomicBool::new(false));
    let listener = reader.app.listen_any("chat-v2-workspace-document", {
        let invalidated = invalidated.clone();
        let notice_count = notice_count.clone();
        let watch_notice = watch_notice.clone();
        let context = reader.row["context"].clone();
        move |event| {
            if watch_notice.load(Ordering::SeqCst)
                && serde_json::from_str::<Value>(event.payload()).is_ok_and(|event| {
                    event["document"] == "profiles" && event["context"] == context
                })
            {
                notice_count.fetch_add(1, Ordering::SeqCst);
                invalidated.notify_one();
            }
        }
    });
    profile["description"] = json!("Latest bio");
    let latest = member
        .member_command(
            "set_native_server_profile",
            membership::BUSY,
            json!({"profile":profile}),
        )
        .await;
    assert_ne!(latest["version"], settled["version"]);
    timeout(Duration::from_secs(120), probe.saved.arrived.notified())
        .await
        .expect("the joined receiver persisted the new revision and reached its completion turn");
    watch_notice.store(true, Ordering::SeqCst);
    // Cross the original receive deadline after the write. The competing
    // publication fence below is only held for the actual Busy attempt.
    let receive_deadline = *probe.receive_deadline.get().unwrap();
    SystemClock
        .sleep(Duration::from_millis(
            receive_deadline.saturating_sub(SystemClock.monotonic_ms()),
        ))
        .await;
    let (fence, release) = BlockingIoBarrier::new();
    let holder = tokio::spawn({
        let fence = fence.clone();
        async move {
            let mut reply = competing;
            let end = SystemClock.monotonic_ms().saturating_add(5_000);
            loop {
                let fence = fence.clone();
                let (original, result) = tauri::async_runtime::spawn_blocking(move || {
                    let result = reply.with_current(|| fence.wait_once());
                    (reply, result)
                })
                .await
                .unwrap();
                if !matches!(result, Err(V2MemberSaveRefusal::Busy))
                    || SystemClock.monotonic_ms() >= end
                {
                    return result;
                }
                reply = original;
                SystemClock.sleep(Duration::from_millis(25)).await;
            }
        }
    });
    timeout(Duration::from_secs(5), fence.arrived.notified())
        .await
        .expect("the earlier reply owns the real publication fence");
    assert!(SystemClock.monotonic_ms() >= receive_deadline);
    probe.saved.release.notify_one();
    timeout(Duration::from_secs(5), probe.busy.notified())
        .await
        .expect("final receive publication encountered Busy after persistence");
    assert_eq!(notice_count.load(Ordering::SeqCst), 0);
    drop(release);
    holder.await.unwrap().unwrap();

    timeout(Duration::from_secs(15), invalidated.notified())
        .await
        .expect("the guarded retry invalidates the existing renderer projection");
    assert_eq!(
        reader
            .member_command("get_native_server_profile", membership::BUSY, query.clone())
            .await,
        latest,
        "an event-driven profile read sees the exact saved revision"
    );
    timeout(Duration::from_secs(45), probe.relayed.notified())
        .await
        .expect("the joined receiver submits a targeted relay before periodic replay");

    probe.watch_duplicate.store(true, Ordering::SeqCst);
    assert_eq!(
        member
            .member_command(
                "set_native_server_profile",
                membership::BUSY,
                json!({"profile":profile}),
            )
            .await,
        latest,
        "the author republishes the same signed revision"
    );
    timeout(Duration::from_secs(45), probe.duplicate.notified())
        .await
        .expect("the receiver handles an equal profile quietly");
    assert_eq!(notice_count.load(Ordering::SeqCst), 1);
    assert_eq!(probe.wakes.load(Ordering::SeqCst), 1);
    reader.app.unlisten(listener);
    *reader
        .app
        .state::<AppState>()
        .native_text
        .profile_receive_probe
        .lock()
        .unwrap() = None;
    member.close().await;
    let founder = Desktop::reopen(&founder_path, None, &founder_row).await;
    // A recovered founder rebuilds its view under the same row permit as
    // incoming profiles. Observe invalidations before connecting instead
    // of constantly competing with the relay. Keep a missed-event fallback.
    let changed = Arc::new(Notify::new());
    let listener = founder.app.listen_any("chat-v2-workspace-document", {
        let changed = changed.clone();
        let context = founder.row["context"].clone();
        move |event| {
            if serde_json::from_str::<Value>(event.payload())
                .is_ok_and(|event| event["document"] == "profiles" && event["context"] == context)
            {
                changed.notify_one();
            }
        }
    });
    reader.connect_once(&founder.share().await).await;
    timeout(Duration::from_secs(150), async {
        loop {
            let relayed = founder
                .member_command("get_native_server_profile", membership::BUSY, query.clone())
                .await;
            if relayed == latest {
                break;
            }
            tokio::select! {
                _ = changed.notified() => {}
                _ = SystemClock.sleep(Duration::from_secs(10)) => {}
            }
        }
    })
    .await
    .expect("a current holder forwards the writer's last profile after the writer goes offline");
    founder.app.unlisten(listener);
    reader.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_studio_two_members_share_new_score_without_founder_and_reopen() {
    let root = tempfile::tempdir().unwrap();
    let group = "Studio member collaboration";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = governing::join_desktop(&founder, &root.path().join("member"), group).await;
    let reader = governing::join_desktop(&founder, &root.path().join("reader"), group).await;
    member
        .await_epoch("Studio writer selects the reader's admission", 2)
        .await;
    reader
        .await_epoch("Studio reader selects the writer's epoch", 2)
        .await;
    let contact = member.share().await;
    reader.connect_once(&contact).await;
    let founder_row = founder.row.clone();
    founder.close().await;
    const TITLE: &str = "/content/title/selected/value";
    let object = "9c".repeat(16);
    let list = |d: &Desktop| json!({"channel":d.row["channel"]});
    let read =
        |d: &Desktop| json!({"channel":d.row["channel"],"object":object,"objectKind":"score"});
    let score=member.member_command("studio_create",membership::BUSY,json!({
        "channel":member.row["channel"],"object":object,"objectKind":"score","title":"Created without founder",
        "nonce":"7a".repeat(16),"createdAtMs":840})).await;
    assert_eq!(score["content"]["kind"], "score");
    timeout(Duration::from_secs(150), async {
        loop {
            let index = reader
                .member_command("studio_list", membership::BUSY, list(&reader))
                .await;
            if index["content"]["objects"].get(&object).is_some() {
                let held = reader
                    .member_command("studio_read", membership::BUSY, read(&reader))
                    .await;
                if held.pointer(TITLE).and_then(|v| v.as_str()) == Some("Created without founder") {
                    break;
                }
            }
            SystemClock.sleep(Duration::from_millis(700)).await;
        }
    })
    .await
    .expect("second joined desktop discovered and opened the first member's Score");
    let mut edit = read(&reader);
    edit["nonce"] = "6c".repeat(16).into();
    edit["epochId"] = score["epochId"].clone();
    edit["body"] = json!({"op":"set_header","field":"title","value":"From the other member"})
        .to_string()
        .into();
    reader
        .member_command("studio_apply", membership::BUSY, edit)
        .await;
    timeout(Duration::from_secs(150), async {
        loop {
            if member
                .member_command("studio_read", membership::BUSY, read(&member))
                .await
                .pointer(TITLE)
                .and_then(|v| v.as_str())
                == Some("From the other member")
            {
                break;
            }
            SystemClock.sleep(Duration::from_millis(700)).await;
        }
    })
    .await
    .expect("the first desktop receives the second member's edit while founder remains offline");
    let returned = Desktop::reopen(&root.path().join("founder"), None, &founder_row).await;
    // Re-establish one approved connection to the returning founder. The Studio
    // tab must find the ordinary member's state without re-authoring the score.
    let founder_contact = returned.share().await;
    member.connect_once(&founder_contact).await;
    // Follow the renderer's invalidation path. Even a negative read on a
    // recovered founder takes the same member turn as the background pull.
    // Subscribe before the first list selects the channel for Studio sync.
    let changed = Arc::new(tokio::sync::Notify::new());
    let listener = returned.app.listen_any("studio-updated", {
        let changed = changed.clone();
        let server = returned.row["server"].clone();
        let channel = returned.row["channel"].clone();
        let score_id = object.clone();
        move |event| {
            if serde_json::from_str::<Value>(event.payload()).is_ok_and(|event| {
                event["server"] == server
                    && event["channel"] == channel
                    && event.get("object").is_some_and(|target| {
                        target.is_null() || target.as_str() == Some(score_id.as_str())
                    })
            }) {
                // Keep a permit if the notice races a read already in progress.
                changed.notify_one();
            }
        }
    });
    let mut found_index = false;
    let mut last_title = serde_json::Value::Null;
    let recovered = timeout(Duration::from_secs(150), async {
        loop {
            if !found_index {
                found_index = returned
                    .member_command("studio_list", membership::BUSY, list(&returned))
                    .await["content"]["objects"]
                    .get(&object)
                    .is_some();
            }
            if found_index {
                let document = returned
                    .member_command("studio_read", membership::BUSY, read(&returned))
                    .await;
                last_title = document
                    .pointer(TITLE)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                if last_title.as_str() == Some("From the other member") {
                    // A direct document read can outlive its index entry.
                    // Require a fresh listing before reporting recovery.
                    found_index = returned
                        .member_command("studio_list", membership::BUSY, list(&returned))
                        .await["content"]["objects"]
                        .get(&object)
                        .is_some();
                    if found_index {
                        break;
                    }
                }
            }
            // A missed notice must not stall the projection indefinitely.
            tokio::select! {
                _ = changed.notified() => {}
                _ = SystemClock.sleep(Duration::from_secs(12)) => {}
            }
        }
    })
    .await;
    returned.app.unlisten(listener);
    assert!(
        recovered.is_ok(),
        "returning founder's Studio index contains Score: {found_index}, last title: {last_title}"
    );
    returned.close().await;
    let reader_row = reader.row.clone();
    let member_row = member.row.clone();
    reader.close().await;
    member.close().await;
    for (path, row) in [("reader", reader_row), ("member", member_row)] {
        let cold = Desktop::reopen(&root.path().join(path), None, &row).await;
        let held = cold
            .member_command("studio_read", membership::BUSY, read(&cold))
            .await;
        assert_eq!(
            held.pointer(TITLE).and_then(|v| v.as_str()),
            Some("From the other member")
        );
        cold.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_studio_frame_pixels_reach_another_member_with_founder_offline_and_survive_reopen() {
    let root = tempfile::tempdir().unwrap();
    let group = "Studio frame collaboration";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let author = governing::join_desktop(&founder, &root.path().join("artist"), group).await;
    let reader = governing::join_desktop(&founder, &root.path().join("viewer"), group).await;
    author.await_epoch("artist knows reader", 2).await;
    reader.await_epoch("viewer knows artist", 2).await;
    reader.connect_once(&author.share().await).await;
    founder.close().await;

    let object = "9b".repeat(16);
    let mut pix = b"PIX1".to_vec();
    pix.extend([
        191, 143, 3, 0, 0, 0, 0, 1, 16, 16, 16, 2, 64, 64, 64, 3, 255, 255, 255,
    ]);
    for _ in 0..108 {
        pix.extend([255, 0]);
    }
    let cid = Cid::of(&pix).to_hex();
    let create = json!({"channel":author.row["channel"],"object":object,"objectKind":"flipnote","title":"Peer drawing","nonce":"21".repeat(16),"createdAtMs":841});
    let note = author
        .member_command("studio_create", membership::BUSY, create)
        .await;
    let upload = json!({"channel":author.row["channel"],"bytesB64":B64.encode(&pix)});
    let published = author
        .member_command("publish_pix", membership::BUSY, upload)
        .await;
    assert_eq!(published["cid"], cid);
    let read =
        |d: &Desktop| json!({"channel":d.row["channel"],"object":object,"objectKind":"flipnote"});
    let lookup = |d: &Desktop| json!({"channel":d.row["channel"],"cid":cid,"maxBytes":pix.len()});
    // Upload alone is private. No Studio selection licenses a request for it.
    assert!(reader
        .member_command("request_blob_bounded", membership::BUSY, lookup(&reader))
        .await
        .is_null());
    let mut frame = read(&author);
    frame["epochId"] = note["epochId"].clone();
    frame["nonce"] = "22".repeat(16).into();
    frame["body"]=json!({"op":"insert_frame","frame":"55".repeat(16),"after":null,"cid":cid,"bytes":pix.len()}).to_string().into();
    // The signed operation reaches disk but the process loses the follow-up
    // receipt. A reopened author must repair precisely this request on demand.
    author
        .app
        .state::<AppState>()
        .native_text
        .interrupt_pixel_receipt
        .store(true, Ordering::SeqCst);
    frame["expectedContext"] = author.row["context"].clone();
    frame["server"] = author.row["server"].clone();
    assert!(matches!(
        command_after_busy(
            &author.window,
            &author.queue,
            "studio_apply",
            membership::BUSY,
            frame
        )
        .await,
        tauri::ipc::InvokeResponse::Err(_)
    ));
    let author_row = author.row.clone();
    author.close().await;
    let author = Desktop::reopen(&root.path().join("artist"), None, &author_row).await;
    assert!(author
        .member_command("studio_read", membership::BUSY, read(&author))
        .await
        .to_string()
        .contains(&cid));
    reader.connect_once(&author.share().await).await;
    timeout(Duration::from_secs(240), async {
        loop {
            let installed = reader
                .member_command(
                    "studio_list",
                    membership::BUSY,
                    json!({"channel":reader.row["channel"]}),
                )
                .await;
            if installed.to_string().contains(&object) {
                let frame = reader
                    .member_command("studio_read", membership::BUSY, read(&reader))
                    .await;
                if frame.to_string().contains(&cid) {
                    break;
                }
            }
            SystemClock.sleep(Duration::from_millis(650)).await;
        }
    })
    .await
    .expect("peer opened the signed frame with the founder offline");
    let (edge, release) = BlockingIoBarrier::new();
    *reader
        .app
        .state::<AppState>()
        .native_text
        .pixel_disk_probe
        .lock()
        .unwrap() = Some(edge.clone());
    let mut visit = json!({"channel":reader.row["channel"],"object":object,"visit":"71".repeat(16),"active":true});
    reader
        .member_command(
            "watch_native_studio_pixels",
            membership::BUSY,
            visit.clone(),
        )
        .await;
    timeout(Duration::from_secs(160), edge.arrived.notified())
        .await
        .expect("peer staged the frame outside the member turn");
    let roster = reader
        .member_command("get_native_chat_members", membership::BUSY, json!({}))
        .await;
    assert!(!roster.is_null());
    visit["active"] = false.into();
    reader
        .member_command(
            "watch_native_studio_pixels",
            membership::BUSY,
            visit.clone(),
        )
        .await;
    drop(release);
    assert!(reader
        .member_command("request_blob_bounded", membership::BUSY, lookup(&reader))
        .await
        .is_null());
    visit["active"] = true.into();
    visit["visit"] = "72".repeat(16).into();
    reader
        .member_command("watch_native_studio_pixels", membership::BUSY, visit)
        .await;
    // A read for a linked score does not take the drawing's active media visit.
    reader
        .member_command(
            "studio_read",
            membership::BUSY,
            json!({"channel":reader.row["channel"],"object":"19".repeat(16),"objectKind":"score"}),
        )
        .await;
    timeout(Duration::from_secs(160), async {
        loop {
            let bytes = reader
                .member_command("request_blob_bounded", membership::BUSY, lookup(&reader))
                .await;
            if !bytes.is_null() {
                assert_eq!(bytes["bytes_b64"], B64.encode(&pix));
                break;
            }
            SystemClock.sleep(Duration::from_millis(700)).await;
        }
    })
    .await
    .expect("the open viewer automatically fetched the author's exact pixels");
    let row = reader.row.clone();
    author.close().await;
    reader.close().await;
    let cold = Desktop::reopen(&root.path().join("viewer"), None, &row).await;
    assert_eq!(
        cold.member_command("request_blob_bounded", membership::BUSY, lookup(&cold))
            .await["bytes_b64"],
        B64.encode(&pix)
    );
    cold.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn legacy_leave_refuses_a_live_native_text_row() {
    let root = tempfile::tempdir().unwrap();
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, "Original native row");
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let server = founder.row["server"].as_u64().unwrap();
    let state = founder.app.state::<AppState>();
    assert!(matches!(
        crate::leaving::stop_server(&state, server, &SystemClock).await,
        Err(error) if error == "Leaving this Chat V2 server is currently unavailable."
    ));
    assert!(state.servers.lock().await.native(&server).is_some());
    founder
        .save(
            "send_message",
            2,
            json!({"text": "The original row still saves", "replyTo": null}),
        )
        .await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_text_paid_history_stage_selects_before_the_next_row_waiter() {
    let root = tempfile::tempdir().unwrap();
    let group = "Original history row custody";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let action = founder
        .save(
            "send_message",
            2,
            json!({"text":"Sent before the member joined","replyTo":null}),
        )
        .await;
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let wire = AdmissionBarrier::new();
    *founder
        .app
        .state::<AppState>()
        .native_text
        .founder_exact_history_request
        .lock()
        .unwrap() = Some(wire.clone());
    let live = AdmissionBarrier::new();
    let mut member = Desktop::unlock(&root.path().join("member"), Some(&live)).await;
    let (staged, release_stage) = BlockingIoBarrier::new();
    let probe = Arc::new(HistoryReplyProbe {
        action,
        edge: AdmissionBarrier::new(),
        staging_retry: AdmissionBarrier::new(),
        capture_busy: AdmissionBarrier::new(),
        staged: Some(staged.clone()),
        waiter_retained: AtomicBool::new(false),
        attempts: std::sync::atomic::AtomicUsize::new(0),
        selection: None,
    });
    for barrier in [&probe.edge, &probe.staging_retry, &probe.capture_busy] {
        barrier.release.notify_one();
    }
    *member
        .app
        .state::<AppState>()
        .native_text
        .join_history_reply_probe
        .lock()
        .unwrap() = Some(probe.clone());
    member.row = member.join_founder(&invite, group).await;
    timeout(LOCAL_SELECTION, live.arrived.notified())
        .await
        .unwrap();
    timeout(LOCAL_SELECTION, wire.arrived.notified())
        .await
        .expect("the exact request reached the paid TCP responder");
    SystemClock.sleep(Duration::from_millis(3_250)).await;
    wire.release.notify_one();
    timeout(LOCAL_SELECTION, staged.arrived.notified())
        .await
        .expect("the missed signed Create was staged over the real founder connection");

    let state = member.app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    let id = member.row["server"].as_u64().unwrap();
    let work = joined_work(&state, id).await;
    let scope = keep_session::current(&state, generation).unwrap();
    let mut following = Box::pin(work.foreground(scope));
    pending_once(following.as_mut()).await;
    drop(release_stage);
    let following = timeout(LOCAL_SELECTION, following).await.unwrap().unwrap();
    let (prepared, row, channel, scope) = capture_joined_worker(&state, id, generation).await;
    assert!(
        !prepared.is_capture_busy_cached(),
        "the history worker must release metadata before handing off the row"
    );
    let covered = tauri::async_runtime::spawn_blocking(move || {
        let _following = following;
        prepared.selected_archive_target_data(&row, channel, action, &scope)
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(covered, Some(action));
    assert_eq!(probe.attempts.load(Ordering::SeqCst), 1);
    member.close().await;
    founder.close().await;
}

impl Desktop {
    async fn unlock(path: &Path, pause: Option<&Arc<AdmissionBarrier>>) -> Self {
        Self::start(path, pause, false).await
    }

    async fn start(
        path: &Path,
        pause: Option<&Arc<AdmissionBarrier>>,
        isolated_link: bool,
    ) -> Self {
        let (app, window, queue) = app(path.to_owned(), None, true);
        if isolated_link {
            app.manage(super::super::workspace_delivery::IsolatedPeerNetwork);
        }
        if let Some(pause) = pause {
            *app.state::<AppState>()
                .native_text
                .join_history_receive_edge
                .lock()
                .unwrap() = Some(pause.clone());
        }
        unlock_current(&app, &window, &queue).await;
        Self {
            app,
            window,
            queue,
            row: Value::Null,
        }
    }

    async fn reopen(path: &Path, pause: Option<&Arc<AdmissionBarrier>>, prior: &Value) -> Self {
        Self::unlock(path, pause).await.resume_row(prior).await
    }

    async fn resume_row(mut self, prior: &Value) -> Self {
        let resume = resume_request(&self.window);
        run(&self.queue).await;
        let resumed = found_value(resume.await.unwrap());
        let [row] = resumed["servers"].as_array().unwrap().as_slice() else {
            panic!("a cold bubble holder has its one original Chat V2 row");
        };
        for field in ["server", "context", "channel"] {
            assert_eq!(row[field], prior[field]);
        }
        self.row = row.clone();
        self
    }

    async fn close(self) {
        close_fixture_vault(&self.app).await;
        drop(self);
    }

    async fn row_command(&self, command: &str, busy: &str, extra: Value) -> Value {
        command_value_after_busy(
            &self.window,
            &self.queue,
            command,
            busy,
            removal_history_args(&self.row, extra),
        )
        .await
    }

    async fn member_command(&self, command: &str, busy: &str, mut extra: Value) -> Value {
        extra["server"] = self.row["server"].clone();
        extra["expectedContext"] = self.row["context"].clone();
        command_value_after_busy(&self.window, &self.queue, command, busy, extra).await
    }

    async fn inspect_joined<T: Send + 'static>(
        &self,
        inspect: impl FnOnce(
                catcoms_app::store::NativeTextJoinedSelectionPreparation<OsCryptoRng>,
                catcoms_app::store::NativeTextJoinedRowSelection,
                u128,
                catcoms_rt::RequestCancellation,
            ) -> T
            + Send
            + 'static,
    ) -> T {
        let state = self.app.state::<AppState>();
        let id = self.row["server"].as_u64().unwrap();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let local = joined_work(&state, id).await;
        let permit = local
            .foreground(keep_session::current(&state, generation).unwrap())
            .await
            .unwrap();
        let (prepared, selected, channel, scope) =
            capture_joined_worker(&state, id, generation).await;
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            inspect(prepared, selected, channel, scope)
        })
        .await
        .unwrap()
    }

    async fn arm_governing_readback(&self, epoch: u64) -> ArmedGoverningReadback {
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = self.installed_source(&state, generation).await;
        let (answer, readback) = oneshot::channel();
        let prior = source
            .member_work()
            .governing_readback
            .lock()
            .unwrap()
            .replace(server_table::GoverningReadback {
                generation,
                epoch,
                answer,
            });
        assert!(prior.is_none_or(|waiting| waiting.answer.is_closed()));
        ArmedGoverningReadback {
            original: Arc::downgrade(source.member_work()),
            readback,
        }
    }

    async fn await_epoch(
        &self,
        peer_label: &str,
        epoch: u64,
    ) -> catcoms_replication::chat::owner_header::OwnerHeaderId {
        self.await_epoch_with_readback(peer_label, epoch, None)
            .await
    }

    async fn await_epoch_with_readback(
        &self,
        peer_label: &str,
        epoch: u64,
        readback: Option<ArmedGoverningReadback>,
    ) -> catcoms_replication::chat::owner_header::OwnerHeaderId {
        use connected::JoinedCaptureRefusal;
        use V2MemberSaveRefusal as Refusal;
        let mut last = None;
        let deadline = SystemClock
            .monotonic_ms()
            .saturating_add(LOCAL_SELECTION.as_millis() as u64);
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let remaining =
            || Duration::from_millis(deadline.saturating_sub(SystemClock.monotonic_ms()));
        let source = timeout(remaining(), self.installed_source(&state, generation))
            .await
            .expect("the exact installed row is captured within the readback deadline");
        let original = source.member_work();
        let mut selection_wake = original.last_governing_selection.subscribe();
        let last_native =
            |wake: &tokio::sync::watch::Receiver<Option<server_table::GoverningSelection>>| {
                wake.borrow()
                    .filter(|observation| observation.generation == generation)
            };
        let worker_checked = async {
            if let Some(witness) =
                readback.filter(|witness| witness.original.ptr_eq(&Arc::downgrade(original)))
            {
                if let Ok(proof) = witness.readback.await {
                    if proof.generation == generation
                        && proof.position.1 == epoch
                        && proof.checked_at <= deadline
                        && !source.negative().is_cancelled()
                    {
                        eprintln!("{peer_label} independently checked epoch {epoch} at {} ms on the apply turn", proof.checked_at);
                        return proof.position.0;
                    }
                }
            }
            std::future::pending().await
        };
        let inspect = async {
            loop {
                // Only clear wakes that precede this inspection. An apply
                // during the proof wakes another checked read immediately.
                selection_wake.borrow_and_update();
                let scope = source.negative();
                let permit = source
                    .member_work()
                    .foreground(scope.clone())
                    .await
                    .unwrap();
                let observed = match source.try_capture_joined(&state).await {
                    Ok((prepared, row)) if !prepared.is_capture_busy_cached() => {
                        tauri::async_runtime::spawn_blocking(move || {
                            let _permit = permit;
                            prepared.checked_governing_position_for_test(&row, &scope)
                        })
                        .await
                        .unwrap()
                    }
                    Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                        drop(permit);
                        Err(Refusal::Busy)
                    }
                    Err(JoinedCaptureRefusal::Stale) => Err(Refusal::Stale),
                };
                if let Ok((head, current)) = observed {
                    assert!(
                        current <= epoch,
                        "{peer_label} passed expected epoch {epoch}"
                    );
                    if current == epoch && SystemClock.monotonic_ms() <= deadline {
                        return head;
                    }
                }
                let native = last_native(&selection_wake);
                let retry_own_cut = matches!(observed, Err(Refusal::Busy))
                    && native.is_some_and(|observation| observation.position.1 >= epoch);
                last = Some(observed);
                // Each inspection needs the real row permit and disk proof.
                // Observe the original worker's apply wake first. Under scale load the
                // disk proof can take longer than a two-second fallback and
                // queue ahead of the very Add the fixture is waiting for.
                let fallback = if retry_own_cut {
                    100
                } else {
                    deadline
                        .saturating_sub(SystemClock.monotonic_ms())
                        .saturating_sub(2_000)
                        .clamp(150, 8_000)
                };
                tokio::select! {
                    _ = selection_wake.changed() => {}
                    _ = SystemClock.sleep(Duration::from_millis(fallback)) => {}
                }
            }
        };
        let selected = timeout(remaining(), async {
            tokio::select! {
                biased;
                head = worker_checked => head,
                head = inspect => head,
            }
        })
        .await;
        // Dropping the raced receiver retires an unclaimed test request.
        original
            .governing_readback
            .lock()
            .unwrap()
            .take_if(|request| request.answer.is_closed());
        if let Ok(head) = selected {
            return head;
        }

        // Probe the mounted worker's actual outgoing lane only on failure.
        // Preparing a route while waiting would compete for worker resources.
        let route = timeout(
            Duration::from_secs(3),
            self.inspect_joined(|prepared, row, _, scope| {
                prepared.prepare_governing_exchange(&row, scope).map(|_| ())
            }),
        )
        .await;
        let id = self.row["server"].as_u64().unwrap();
        let worker = original.worker_generation.load(Ordering::SeqCst);
        let native = last_native(&selection_wake)
            .map(|observation| (observation.position, observation.selected_at));
        panic!(
            "{peer_label} could not prove epoch {epoch} for row {id} by {deadline} ms, last checked {last:?}, \
             worker last selected {native:?}, original governing route {route:?}, worker generation {worker}, local row {:p}",
            Arc::as_ptr(original),
        );
    }

    async fn installed_source(&self, state: &AppState, generation: u64) -> connected::Source {
        let target = state.native_text.ui_state.original_target().unwrap();
        let account = keep_session::current(state, generation).unwrap();
        let mut payment = Some(state.native_text.ui_budget.prepare().unwrap());
        let table = state.servers.lock().await;
        let id = self.row["server"].as_u64().unwrap();
        let row = table.native(&id).unwrap();
        connected::Source::for_installed(generation, &target, row, account, &mut payment).unwrap()
    }

    async fn share(&self) -> Contact {
        let code = self
            .member_command("share_native_chat_contact", membership::BUSY, json!({}))
            .await;
        let bytes = hex::decode(code.as_str().unwrap()).unwrap();
        let card = catcoms_sync::V2MemberContactData::decode(&bytes).unwrap();
        Contact {
            code,
            peer: PeerId::new(*blake3::hash(card.address_data().0).as_bytes()),
            admission: OwnerFactId::from_bytes(*card.admission_data().as_bytes()),
        }
    }

    /// Join a bubble with the normal explicit one-shot native contact flow.
    async fn connect_once(&self, destination: &Contact) {
        let result = self
            .member_command(
                "connect_native_chat_contact",
                membership::BUSY,
                json!({"contact":destination.code,"approvedHost":"127.0.0.1","remember":false}),
            )
            .await;
        assert!(result.is_null());
    }

    async fn open_bridge_route(&self, destination: &Contact) {
        use connected::JoinedCaptureRefusal;
        let raw = Arc::new(hex::decode(destination.code.as_str().unwrap()).unwrap());
        let state = self.app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        let source = self.installed_source(&state, generation).await;
        let proof = timeout(LOCAL_SELECTION, async {
            loop {
                let scope = source.negative();
                let permit = source
                    .member_work()
                    .foreground(scope.clone())
                    .await
                    .unwrap();
                let prepared = match source.try_capture_joined(&state).await {
                    Ok((prepared, row)) if !prepared.is_capture_busy_cached() => {
                        let raw = raw.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let _permit = permit;
                            let consent = row.capture_contact_consent().unwrap();
                            let attempt = prepared.prepare_member_contact(
                                &row,
                                &raw,
                                std::net::Ipv4Addr::LOCALHOST.into(),
                                scope,
                            )?;
                            Ok((attempt, consent))
                        })
                        .await
                        .unwrap()
                    }
                    Ok(_) | Err(JoinedCaptureRefusal::Busy | JoinedCaptureRefusal::TableBusy) => {
                        drop(permit);
                        Err(V2MemberSaveRefusal::Busy)
                    }
                    Err(JoinedCaptureRefusal::Stale) => Err(V2MemberSaveRefusal::Stale),
                };
                match prepared {
                    Ok((attempt, consent)) => {
                        return attempt
                            .connect_for_contact_approval(&state.endpoint_dials, consent)
                            .await;
                    }
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(25)).await
                    }
                    Err(error) => {
                        panic!("the original bridge contact preparation refused: {error:?}")
                    }
                }
            }
        })
        .await
        .expect("the original holder connects to the other signed TCP peer")
        .unwrap();
        // This cut creates the actual approved connection but deliberately
        // drops the proof before Remember can install a history grant. The
        // normal one-shot IPC also grants the dialer an in-memory contact,
        // which would mask a broken passive discovery path on that side.
        drop(proof);
    }

    async fn grant(&self, holder: &str, expected: PeerId, offline: [PeerId; 2]) {
        let mut last_candidates = None;
        let mut last_saved_count = None;
        let result = timeout(LOCAL_SELECTION, async {
            loop {
                let (grants, saved) = self
                    .inspect_joined(|prepared, row, _, scope| {
                        (
                            row.history_peer_candidates(),
                            prepared.read_member_contact_approvals(&row, &scope),
                        )
                    })
                    .await;
                last_candidates = grants.clone();
                last_saved_count = saved.as_ref().ok().map(|approvals| approvals.len());
                if let (Some(grants), Ok(saved)) = (grants, saved) {
                    assert!(saved.is_empty(), "the history edge must stay temporary");
                    if grants == [expected] && offline.iter().all(|peer| !grants.contains(peer)) {
                        return;
                    }
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await;
        assert!(
            result.is_ok(),
            "{holder} failed to earn a temporary grant for {expected:?}. Candidates: \
             {last_candidates:?}. Saved grants: {last_saved_count:?}",
        );
    }

    async fn selected(
        &self,
        id: ActionId,
    ) -> Result<Option<Original>, catcoms_app::store::V2MemberSaveRefusal> {
        self.selected_with_digest(id, OriginalDigestKind::RawBytes)
            .await
    }

    async fn selected_with_digest(
        &self,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> OriginalObservation {
        self.inspect_joined(move |prepared, row, channel, scope| {
            if prepared.is_capture_busy_cached() {
                return Err(catcoms_app::store::V2MemberSaveRefusal::Busy);
            }
            match digest {
                OriginalDigestKind::RawBytes => {
                    prepared.selected_archive_original_for_test(&row, channel, id, &scope)
                }
                OriginalDigestKind::Audit => {
                    prepared.selected_archive_audit_original_for_test(&row, channel, id, &scope)
                }
            }
        })
        .await
    }

    async fn await_original(&self, recipient: &str, operation: &str, id: ActionId) -> Original {
        self.await_original_with_digest(recipient, operation, id, OriginalDigestKind::RawBytes)
            .await
    }

    async fn await_original_with_digest(
        &self,
        recipient: &str,
        operation: &str,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> Original {
        self.wait_for_original(id, digest)
            .await
            .unwrap_or_else(|last_observation| {
                panic!(
                    "{recipient} never selected {operation} ({}). Last archive observation was {last_observation:?}",
                    id_hex(id),
                )
            })
    }

    async fn wait_for_original(
        &self,
        id: ActionId,
        digest: OriginalDigestKind,
    ) -> Result<Original, Option<OriginalObservation>> {
        let began = SystemClock.monotonic_ms();
        let cutoff = began.saturating_add(LOCAL_SELECTION.as_millis() as u64);
        let state = self.app.state::<AppState>();
        let row_id = self.row["server"].as_u64().unwrap();
        let mut original_work = None;
        let mut last_observation = None;
        let mut last_completed = None;
        let selected = timeout(LOCAL_SELECTION, async {
            original_work = Some(joined_work(&state, row_id).await);
            loop {
                match self.selected_with_digest(id, digest).await {
                    Ok(Some(selected)) => return (selected, SystemClock.monotonic_ms()),
                    other => last_observation = Some(other),
                }
                last_completed = Some(SystemClock.monotonic_ms());
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await;
        let selected = match selected {
            Ok((original, completed)) if completed < cutoff => return Ok(original),
            later => later,
        };
        let selection_time = original_work
            .as_ref()
            .and_then(|work| work.archive_selection_time(id));
        eprintln!(
            "archive observation for {} from {began} ms to {} ms, last checked read at {last_completed:?} ms, selected at {selection_time:?} ms",
            id_hex(id),
            SystemClock.monotonic_ms()
        );
        if let Some(work) =
            original_work.filter(|_| selection_time.is_some_and(|time| time < cutoff))
        {
            // Selection met the original cutoff. A later checked read of
            // the identical signed bytes can wait behind unrelated row
            // work while the scenario is still in this same topology.
            return timeout(LOCAL_SELECTION, async {
                if !Arc::ptr_eq(&work, &joined_work(&state, row_id).await) {
                    return Err(last_observation);
                }
                if let Ok((original, _)) = selected {
                    return Ok(original);
                }
                loop {
                    match self.selected_with_digest(id, digest).await {
                        Ok(Some(original)) => {
                            return if Arc::ptr_eq(&work, &joined_work(&state, row_id).await) {
                                Ok(original)
                            } else {
                                Err(last_observation)
                            };
                        }
                        Err(catcoms_app::store::V2MemberSaveRefusal::Busy) => {}
                        other => return Err(Some(other)),
                    }
                    SystemClock.sleep(Duration::from_millis(150)).await;
                }
            })
            .await
            .unwrap_or(Err(last_observation));
        }
        Err(last_observation)
    }

    async fn save(&self, command: &str, token: u8, mut extra: Value) -> ActionId {
        extra["retryToken"] = json!(hex::encode([token; 32]));
        let receipt = self.row_command(command, sending::BUSY, extra).await;
        assert_eq!(receipt["disposition"], "saved-local");
        ActionId::from_bytes(
            membership::decode_exact_hex(receipt["message_id"].as_str().unwrap()).unwrap(),
        )
    }

    async fn visible(&self, target: ActionId) -> Value {
        self.row_command(
            "get_message_page",
            history::BUSY,
            json!({"receivedAction": id_hex(target)}),
        )
        .await["item"]
            .clone()
    }

    async fn founder_outbox_original(&self, action: ActionId) -> [u8; 32] {
        let state = self.app.state::<AppState>();
        let source = {
            let generation = state.ui_session_generation.load(Ordering::SeqCst);
            let table = state.servers.lock().await;
            let row = table.native(&self.row["server"].as_u64().unwrap()).unwrap();
            connected::Source::for_row(
                generation,
                &state.native_text.ui_state.original_target().unwrap(),
                row,
                keep_session::current(&state, generation).unwrap(),
                &mut Some(state.native_text.ui_budget.prepare().unwrap()),
            )
            .unwrap()
        };
        let (permit, prepared) = receiving::capture_founder_frame(&state, &source)
            .await
            .expect("original founder outbox capture");
        let caller = source.negative();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let page = prepared
                .finish()
                .unwrap()
                .prepare_member_history(0, None, 8, &caller)
                .unwrap();
            let item = page
                .items()
                .find(|item| item.action().id() == action)
                .expect("original in the founder's exact selected outbox");
            *blake3::hash(item.original_bytes()).as_bytes()
        })
        .await
        .unwrap()
    }

    async fn join_founder(&self, invite: &Value, group: &str) -> Value {
        timeout(
            LOCAL_SELECTION,
            command_value_after_busy(
                &self.window,
                &self.queue,
                "join_server",
                JOIN_BUSY,
                json!({"inviteHex":invite,"approvedHost":"127.0.0.1","displayName":"Member",
                       "serverName":group,"isDm":false,"allowSwitchboards":false}),
            ),
        )
        .await
        .expect("the original signed invitation route uses real TCP")
    }

    async fn require_founder_outbox_only(&self, founder: PeerId) {
        timeout(LOCAL_SELECTION, async {
            loop {
                let (own, ordinary, saved) = self
                    .inspect_joined(|prepared, row, _, scope| {
                        (
                            row.founder_own_history_peer(),
                            row.history_peer_candidates(),
                            prepared
                                .read_member_contact_approvals(&row, &scope)
                                .map(|approvals| approvals.len()),
                        )
                    })
                    .await;
                if let (Some(founder_outbox), Ok(saved)) = (own, saved) {
                    assert_eq!(founder_outbox, founder);
                    assert!(ordinary.unwrap().is_empty(), "no generic history approval");
                    assert_eq!(saved, 0, "no saved history approval");
                    let archive = self
                        .inspect_joined(move |prepared, row, channel, scope| {
                            prepared.prepare_archive_history_exchange(
                                &row,
                                channel,
                                founder,
                                scope,
                                &mut OsCryptoRng,
                            )
                        })
                        .await;
                    assert!(
                        matches!(archive, Err(V2MemberSaveRefusal::Stale)),
                        "the founder grant cannot open archive inventory",
                    );
                    return;
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
        })
        .await
        .expect("the current pinned founder proves the connected own-outbox route");
    }
}

struct Contact {
    code: Value,
    peer: PeerId,
    admission: OwnerFactId,
}

struct Bubble {
    removed: ActionId,
    survivor: ActionId,
    label: &'static str,
    originals: [(ActionId, Original); 4],
}

fn id_hex(id: ActionId) -> String {
    hex::encode(id.as_bytes())
}

async fn write_bubble(
    author: &Desktop,
    holder: &Desktop,
    holder_name: &str,
    admission: OwnerFactId,
    base: ActionId,
    token: u8,
    label: &'static str,
) -> Bubble {
    let removed = author
        .save(
            "send_message",
            token,
            json!({"text":format!("{label} original"),"replyTo":null}),
        )
        .await;
    let first = holder.await_original(holder_name, "create", removed).await;
    let edit = author
        .save(
            "edit_message",
            token + 1,
            json!({"messageId":id_hex(removed),"expectedRevision":id_hex(removed),
                   "text":format!("{label} edit")}),
        )
        .await;
    let revised = holder.await_original(holder_name, "edit", edit).await;
    assert_eq!(
        holder.visible(removed).await["text"],
        format!("{label} edit")
    );
    let delete = author
        .save(
            "delete_message",
            token + 2,
            json!({"messageId":id_hex(removed),"expectedRevision":id_hex(edit)}),
        )
        .await;
    let deleted = holder.await_original(holder_name, "delete", delete).await;
    assert!(holder.visible(removed).await.is_null());
    let survivor = author
        .save(
            "send_message",
            token + 3,
            json!({"text":label,"replyTo":id_hex(base)}),
        )
        .await;
    let retained = holder.await_original(holder_name, "reply", survivor).await;
    // The desktop's delivery mark consumes the authenticated admission and the
    // exact parent from this read, including when the founder is unreachable.
    let projected = holder
        .row_command(
            "get_message_page",
            history::BUSY,
            json!({"archivedAction": id_hex(survivor), "presentation": "signed-reply"}),
        )
        .await;
    assert_eq!(projected["item"]["presentation"]["reply_to"], id_hex(base));
    assert_eq!(
        projected["item"]["presentation"]["reply_admission"],
        hex::encode(admission.as_bytes())
    );
    let originals = [
        (removed, first),
        (edit, revised),
        (delete, deleted),
        (survivor, retained),
    ];
    for (_, original) in &originals {
        assert_eq!(original.0, admission);
    }
    Bubble {
        removed,
        survivor,
        label,
        originals,
    }
}

async fn require_union(
    holder: &Desktop,
    left: &Bubble,
    right: &Bubble,
    base: (ActionId, Original),
) {
    use catcoms_app::store::V2MemberSaveRefusal;

    timeout(LOCAL_SELECTION, async {
        let originals = std::iter::once(base)
            .chain(left.originals.iter().copied())
            .chain(right.originals.iter().copied());
        for (id, original) in originals {
            // Background workers may hold the metadata slot even when all
            // expected originals are already durable. Only Busy retries.
            loop {
                match holder.selected(id).await {
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(25)).await;
                    }
                    result => {
                        assert_eq!(result, Ok(Some(original)), "signed original {}", id_hex(id));
                        break;
                    }
                }
            }
        }
        for bubble in [left, right] {
            assert!(holder.visible(bubble.removed).await.is_null());
            assert_eq!(holder.visible(bubble.survivor).await["text"], bubble.label);
        }
    })
    .await
    .expect("the selected signed union and its projections remain readable");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_recovers_warm_and_cold_founder_outbox_with_live_receive_parked() {
    let temp = tempfile::tempdir().unwrap();
    let founder_path = temp.path().join("founder");
    let joined_path = temp.path().join("member");
    let group = "Founder outbox";
    let mut founder = Desktop::unlock(&founder_path, None).await;
    let request = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(request.await.unwrap());
    let invite = founder
        .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
        .await;
    let bytes = hex::decode(invite.as_str().unwrap()).unwrap();
    let packet = catcoms_app::store::NativeTextInvitePacketData::decode(&bytes).unwrap();
    let founder_peer = packet.connected_peer_data();
    let founder_admission = OwnerFactId::from_bytes(packet.binding().spec_data().anchor.admission);
    let idle = AdmissionBarrier::new();
    {
        let state = founder.app.state::<AppState>();
        *state
            .native_text
            .founder_publication_idle_edge
            .lock()
            .unwrap() = Some(idle.clone());
    }
    let park = AdmissionBarrier::new();
    let mut joined = Desktop::unlock(&joined_path, Some(&park)).await;
    joined.row = joined.join_founder(&invite, group).await;
    timeout(LOCAL_SELECTION, park.arrived.notified())
        .await
        .unwrap();
    timeout(LOCAL_SELECTION, idle.arrived.notified())
        .await
        .expect("the founder's real Join wake produced one idle scan");
    // Even an empty warm founder verifies a joined member's Discovery so
    // that member can publish the group's first workspace document.
    joined.require_founder_outbox_only(founder_peer).await;

    let turn = Arc::new(PublicationTurnProbe {
        before: AdmissionBarrier::new(),
        queued: Notify::new(),
        woke_from_idle: AtomicBool::new(false),
    });
    {
        let state = founder.app.state::<AppState>();
        *state.native_text.publication_turn_probe.lock().unwrap() = Some(turn.clone());
    }
    let create = founder
        .save(
            "send_message",
            71,
            json!({"text":"Warm founder original","replyTo":null}),
        )
        .await;
    idle.release.notify_one();
    timeout(LOCAL_SELECTION, turn.before.arrived.notified())
        .await
        .expect("the original founder worker observed the saved message");
    assert!(turn.woke_from_idle.load(Ordering::SeqCst));
    turn.before.release.notify_one();
    assert_eq!(
        joined
            .await_original("member", "warm founder create", create)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(create).await
        ),
    );
    joined.require_founder_outbox_only(founder_peer).await;

    use catcoms_replication::chat::{ActionState, V2OrdinaryReceiveStatus};
    for (id, expected) in [
        (
            create,
            (
                Some(V2OrdinaryReceiveStatus::Retained(ActionState::Valid)),
                0,
            ),
        ),
        (ActionId::from_bytes([0xa5; 32]), (None, 1)),
    ] {
        let actual = timeout(LOCAL_SELECTION, async {
            loop {
                match joined
                    .inspect_joined(move |prepared, row, channel, scope| {
                        if prepared.is_capture_busy_cached() {
                            return Err(V2MemberSaveRefusal::Busy);
                        }
                        prepared.check_local_archive_ancestry_for_test(&row, channel, id, &scope)
                    })
                    .await
                {
                    Err(V2MemberSaveRefusal::Busy) => {
                        SystemClock.sleep(Duration::from_millis(100)).await
                    }
                    checked => return checked.expect("the local archive replay was checked"),
                }
            }
        })
        .await
        .expect("the local archive replay completed");
        assert_eq!(actual, expected);
    }
    let edit = founder
        .save(
            "edit_message",
            72,
            json!({"messageId":id_hex(create), "expectedRevision":id_hex(create), "text":"Edited"}),
        )
        .await;
    assert_eq!(
        joined
            .await_original("member", "warm founder edit", edit)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(edit).await
        ),
    );
    assert_eq!(joined.visible(create).await["text"], "Edited");
    let delete = founder
        .save(
            "delete_message",
            73,
            json!({"messageId":id_hex(create), "expectedRevision":id_hex(edit)}),
        )
        .await;
    assert_eq!(
        joined
            .await_original("member", "warm founder delete", delete)
            .await,
        (
            founder_admission,
            founder.founder_outbox_original(delete).await
        ),
    );
    assert!(joined.visible(create).await.is_null());

    let joined_row = joined.row.clone();
    let founder_row = founder.row.clone();
    // Close the authenticated route before saving one more original. Nothing
    // on the joined peer knew its ActionId before the cold inventory round.
    joined.close().await;
    let cold_original = founder
        .save(
            "send_message",
            74,
            json!({"text":"Saved with member offline","replyTo":null}),
        )
        .await;
    let exact = founder.founder_outbox_original(cold_original).await;
    founder.close().await;
    let founder = Desktop::reopen(&founder_path, None, &founder_row).await;
    let park_cold = AdmissionBarrier::new();
    let joined = Desktop::reopen(&joined_path, Some(&park_cold), &joined_row).await;
    timeout(LOCAL_SELECTION, park_cold.arrived.notified())
        .await
        .unwrap();
    assert_eq!(joined.selected(cold_original).await.unwrap(), None);
    assert_eq!(joined.join_founder(&invite, group).await, joined_row);
    joined.require_founder_outbox_only(founder_peer).await;
    assert_eq!(
        joined
            .await_original(
                "reopened member",
                "founder create saved offline",
                cold_original
            )
            .await,
        (founder_admission, exact),
    );
    assert_eq!(
        joined.visible(cold_original).await["text"],
        "Saved with member offline"
    );
    assert!(joined.visible(create).await.is_null());
    joined.close().await;
    founder.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_text_offline_bubbles_merge_through_the_only_remaining_tcp_bridge() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    // The devices can use the explicit TCP routes below. The host's shared
    // loopback LAN must not short-circuit the network partition proof.
    let mut founder = Desktop::start(&root.join("founder"), None, true).await;
    let request = found_request(&founder.window, 1, "Offline bubbles");
    run(&founder.queue).await;
    founder.row = found_value(request.await.unwrap());

    let mut peers = Vec::with_capacity(4);
    for name in ["author-left", "holder-left", "holder-right", "author-right"] {
        let invite = founder
            .member_command("mint_invite_fresh", invite_mint::BUSY, json!({}))
            .await;
        let mut joined = Desktop::start(&root.join(name), None, true).await;
        joined.row = timeout(
            LOCAL_SELECTION,
            command_value_after_busy(
                &joined.window,
                &joined.queue,
                "join_server",
                JOIN_BUSY,
                json!({"inviteHex":invite,"approvedHost":"127.0.0.1","displayName":name,
                       "serverName":"Offline bubbles","isDm":false,"allowSwitchboards":false}),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("the real TCP Welcome must register {name}"));
        peers.push(joined);
    }
    let [author_left, holder_left, holder_right, author_right]: [Desktop; 4] = peers
        .try_into()
        .unwrap_or_else(|_| panic!("four independently joined native vaults"));
    let selected_head = author_right.await_epoch("author-right", 4).await;
    for (label, peer) in [
        ("author-left", &author_left),
        ("holder-left", &holder_left),
        ("holder-right", &holder_right),
    ] {
        assert_eq!(peer.await_epoch(label, 4).await, selected_head);
    }
    let left_writer = author_left.share().await;
    let right_writer = author_right.share().await;
    assert_ne!(left_writer.admission, right_writer.admission);

    let base_id = founder
        .save(
            "send_message",
            41,
            json!({"text":"Before the split","replyTo":null}),
        )
        .await;
    let base = holder_left
        .await_original("holder-left", "founder create before the split", base_id)
        .await;
    for (name, peer) in [
        ("author-left", &author_left),
        ("holder-right", &holder_right),
        ("author-right", &author_right),
    ] {
        assert_eq!(
            peer.await_original(name, "founder create before the split", base_id)
                .await,
            base
        );
    }
    founder.close().await;

    holder_left.connect_once(&left_writer).await;
    holder_right.connect_once(&right_writer).await;
    let (left, right) = tokio::join!(
        write_bubble(
            &author_left,
            &holder_left,
            "holder-left",
            left_writer.admission,
            base_id,
            42,
            "Left reply"
        ),
        write_bubble(
            &author_right,
            &holder_right,
            "holder-right",
            right_writer.admission,
            base_id,
            48,
            "Right reply"
        ),
    );
    // The independent groups could obtain the common parent while the
    // founder lived. Neither holder has selected an action from the other.
    // A busy archive gives no evidence of absence. Retry only that case
    // while both groups are still isolated, before closing either author.
    timeout(LOCAL_SELECTION, async {
        for (holder, absent) in [(&holder_left, &right), (&holder_right, &left)] {
            for (id, _) in absent.originals {
                loop {
                    match holder.selected(id).await {
                        Err(V2MemberSaveRefusal::Busy) => {
                            SystemClock.sleep(Duration::from_millis(25)).await;
                        }
                        result => {
                            assert_eq!(result, Ok(None), "unexpected original {}", id_hex(id));
                            break;
                        }
                    }
                }
            }
        }
    })
    .await
    .expect("both isolated holders prove absence before the bridge opens");
    author_left.close().await;
    author_right.close().await;

    let left_path = root.join("holder-left");
    let right_path = root.join("holder-right");
    let left_row = holder_left.row.clone();
    let right_row = holder_right.row.clone();
    holder_left.close().await;
    holder_right.close().await;
    let park_left = AdmissionBarrier::new();
    let park_right = AdmissionBarrier::new();
    let holder_left = Desktop::start(&left_path, Some(&park_left), true)
        .await
        .resume_row(&left_row)
        .await;
    let holder_right = Desktop::start(&right_path, Some(&park_right), true)
        .await
        .resume_row(&right_row)
        .await;
    timeout(LOCAL_SELECTION, async {
        tokio::join!(park_left.arrived.notified(), park_right.arrived.notified());
    })
    .await
    .expect("both original live receive loops are parked before dialing the bridge");

    assert_eq!(
        holder_left.await_epoch("cold holder-left", 4).await,
        selected_head
    );
    assert_eq!(
        holder_right.await_epoch("cold holder-right", 4).await,
        selected_head
    );
    let left_contact = holder_left.share().await;
    let right_contact = holder_right.share().await;
    for holder in [&holder_left, &holder_right] {
        assert!(holder
            .inspect_joined(|_, row, _, _| row.history_peer_candidates())
            .await
            .unwrap()
            .is_empty());
    }
    holder_left.open_bridge_route(&right_contact).await;
    let offline = [left_writer.peer, right_writer.peer];
    tokio::join!(
        holder_left.grant("holder-left", right_contact.peer, offline),
        holder_right.grant("holder-right", left_contact.peer, offline),
    );
    let mut received_left = [false; 4];
    let mut received_right = [false; 4];
    let bridge = async |holder: &Desktop, remote: &Bubble, received: &mut [bool; 4]| {
        // Check outstanding originals in turn. A late first record must
        // not hide progress on the other records in the timeout report.
        loop {
            for (index, (id, original)) in remote.originals.iter().copied().enumerate() {
                if received[index] {
                    continue;
                }
                if let Ok(Some(found)) = holder.selected(id).await {
                    assert_eq!(found, original);
                    received[index] = true;
                }
                SystemClock.sleep(Duration::from_millis(150)).await;
            }
            if received.iter().all(|present| *present) {
                return;
            }
        }
    };
    let settled = timeout(BRIDGE_SELECTION, async {
        tokio::join!(
            bridge(&holder_left, &right, &mut received_left),
            bridge(&holder_right, &left, &mut received_right),
        )
    })
    .await;
    let missing = |bubble: &Bubble, received: [bool; 4]| {
        bubble
            .originals
            .iter()
            .zip(received)
            .filter_map(|((id, _), present)| (!present).then_some(*id))
            .collect::<Vec<_>>()
    };
    if settled.is_ok() {
        require_union(&holder_left, &left, &right, (base_id, base)).await;
        require_union(&holder_right, &left, &right, (base_id, base)).await;
    }
    // Retire the original worker lifetimes even on timeout so this
    // fixture cannot leave active vaults behind for a later native test.
    park_left.release.notify_one();
    park_right.release.notify_one();
    holder_right.close().await;
    holder_left.close().await;
    assert!(
        settled.is_ok(),
        "passive bridge stalled with live receive parked. Missing on left: {:?}. Missing on right: {:?}",
        missing(&right, received_left),
        missing(&left, received_right),
    );

    rollback::check_with_pinned_main(&left_path).await;
    let solo = Desktop::start(&left_path, None, true)
        .await
        .resume_row(&left_row)
        .await;
    require_union(&solo, &left, &right, (base_id, base)).await;
    solo.close().await;
}

/// Both sides must derive the same ordered endpoints from their own
/// selected MLS membership, without installing a legacy server actor.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_voice_pair_matches_across_two_vaults() {
    let root = tempfile::tempdir().unwrap();
    let group = "Native call";
    let mut founder = Desktop::unlock(&root.path().join("founder"), None).await;
    let found = found_request(&founder.window, 1, group);
    run(&founder.queue).await;
    founder.row = found_value(found.await.unwrap());
    let member = governing::join_desktop(&founder, &root.path().join("member"), group).await;
    for desktop in [&founder, &member] {
        let state = desktop.app.state::<AppState>();
        let id = desktop.row["server"].as_u64().unwrap();
        assert!(state.servers.lock().await.legacy(&id).is_none());
    }
    let state = founder.app.state::<AppState>();
    let source = founder
        .installed_source(&state, state.ui_session_generation.load(Ordering::SeqCst))
        .await;
    let scope = source.negative();
    let turn = source
        .member_work()
        .foreground(scope.clone())
        .await
        .unwrap();
    let (turn, prepared) = source.foreground_founder(&state, turn).await.unwrap();
    let left = tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        prepared.governed_roster(&scope).unwrap()
    })
    .await
    .unwrap();
    let room = source.channel();
    let right = member
        .inspect_joined(move |prepared, selection, channel, caller| {
            assert_eq!(channel, room);
            prepared.governed_roster(&selection, &caller).unwrap()
        })
        .await;
    let a = left.members().iter().find(|m| m.you).unwrap();
    let b = right.members().iter().find(|m| m.you).unwrap();
    let pair = left.voice_pair(b.device_id(), b.admission).unwrap();
    assert_eq!(pair, right.voice_pair(a.device_id(), a.admission).unwrap());
    assert!(left.voice_pair(b.device_id(), a.admission).is_none());
    assert!(right.voice_pair(b.device_id(), b.admission).is_none());
    // Exercise the real installed row and account authorities on both
    // devices. The local owner stays alive across close, so dropping that
    // owner cannot hide a broken cancellation chain.
    let member_state = member.app.state::<AppState>();
    let joined = member
        .installed_source(
            &member_state,
            member_state.ui_session_generation.load(Ordering::SeqCst),
        )
        .await;
    assert_eq!(joined.channel(), room);
    let outgoing = catcoms_app::store::NativeVoiceAttempt::begin(
        source.negative(),
        room,
        &left,
        b.device_id(),
        b.admission,
    )
    .unwrap();
    let incoming = catcoms_app::store::NativeVoiceAttempt::begin(
        joined.negative(),
        room,
        &right,
        a.device_id(),
        a.admission,
    )
    .unwrap();
    let local = outgoing.recheck(room, Some(&left)).unwrap();
    let remote = incoming.recheck(room, Some(&right)).unwrap();
    drop((left, right, source, joined));
    assert!(!local.is_cancelled());
    assert!(!remote.is_cancelled());

    member.close().await;
    assert!(remote.is_cancelled());
    // A local row observer cannot detect a remote hangup. The signalling
    // layer must separately enforce liveness and explicit peer withdrawal.
    assert!(!local.is_cancelled());
    founder.close().await;
    assert!(local.is_cancelled());
    drop((outgoing, incoming));
}
