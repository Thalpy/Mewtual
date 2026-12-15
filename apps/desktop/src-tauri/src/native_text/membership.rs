//! Inspect and remove exact published admissions through the native row.
use super::*;
use catcoms_app::store::{
    NativeTextFounderRouteGesture, NativeTextInvitePacketData, NativeTextJoinedContactConsent,
    MAX_NATIVE_TEXT_INVITE_PACKET_BYTES,
};
use catcoms_replication::chat::owner_facts::OwnerFactId;
use catcoms_replication::chat::owner_header::OwnerBodyId;
use catcoms_sync::V2_MEMBER_CONTACT_BYTES;
use std::{net::IpAddr, time::Duration};
use tauri::ipc::InvokeResponseBody;
use zeroize::Zeroizing;

mod review;
mod review_decision;

pub(super) const BUSY: &str = "Chat membership is busy. Retry the request.";
pub(super) const FAILED: &str = "Chat membership is unavailable for this conversation.";
const CONTACT_PREPARATION_WAIT: Duration = Duration::from_secs(5);
const CONTACT_PREPARATION_RETRY: Duration = Duration::from_millis(100);
const MEMBERSHIP_REPLY_WAIT: Duration = Duration::from_secs(2);
const CONTACT_REPLY_EXPIRED: &str = "Couldn't return the contact. Try sharing it again.";
const CONNECT_REPLY_EXPIRED: &str = "The contact connected. The app couldn't show the result.";
const REMOVE_REPLY_EXPIRED: &str = "The removal was saved. Refresh the member list to confirm.";
const LIST_REPLY_EXPIRED: &str = "Couldn't show the member list. Refresh to try again.";
const REVIEW_REPLY_EXPIRED: &str =
    "The check finished. Refresh Held posts to see any saved results.";
pub(super) const COMMANDS: &[&str] = &[
    "get_native_chat_members",
    "remove_native_chat_member",
    "share_native_chat_contact",
    "connect_native_chat_contact",
    "forget_native_chat_contacts",
    "check_native_chat_removed_posts",
    "decide_native_chat_held_post",
    "remember_native_chat_founder_route",
    "forget_native_chat_founder_route",
    "get_native_workspace_wiki",
    "save_native_workspace_wiki",
    "get_native_workspace_events",
    "create_native_workspace_event",
    "delete_native_workspace_event",
    "get_native_workspace_announcements",
    "apply_native_workspace_announcement",
    "get_native_workspace_files",
    "get_native_workspace_transfers",
    "read_native_workspace_file",
    "apply_native_workspace_wiki",
    "watch_native_studio_pixels",
    "get_native_server_profile",
    "set_native_server_profile",
];
const LIST: &str = COMMANDS[0];
const REMOVE: &str = COMMANDS[1];
const SHARE: &str = COMMANDS[2];
const CONNECT: &str = COMMANDS[3];
const FORGET: &str = COMMANDS[4];
const REVIEW: &str = COMMANDS[5];
const DECIDE: &str = COMMANDS[6];
const REMEMBER_FOUNDER: &str = COMMANDS[7];
const FORGET_FOUNDER: &str = COMMANDS[8];
const WIKI_READ: &str = COMMANDS[9];
const WIKI_SAVE: &str = COMMANDS[10];
const EVENTS_READ: &str = COMMANDS[11];
const EVENT_CREATE: &str = COMMANDS[12];
const EVENT_DELETE: &str = COMMANDS[13];
const ANNOUNCEMENTS: &str = COMMANDS[14];
const ANNOUNCEMENT_EDIT: &str = COMMANDS[15];
const FILES: &str = COMMANDS[16];
const TRANSFERS: &str = COMMANDS[17];
const FILE_READ: &str = COMMANDS[18];
const WIKI_MANAGE: &str = COMMANDS[19];
const FOUNDER_FAILED: &str = "Could not save the founder's address. Use the original invitation and an address your device can connect to directly.";

const _: () = assert!(size_of::<Retained>() <= NativeUiInvocationBudget::metadata_bytes());
#[expect(
    clippy::large_enum_variant,
    reason = "hold one reply inline through the publication check"
)]
enum Retained {
    Roster(#[allow(dead_code)] catcoms_app::store::NativeTextRoster),
    Wiki(catcoms_app::store::NativeWikiReply, Option<String>),
}
enum StatusInput {
    Post(Zeroizing<String>, Option<[u8; 32]>),
    Edit(String, Zeroizing<String>, Option<[u8; 32]>),
    Delete(String, Option<[u8; 32]>),
    Reaction(String, String, bool, Option<[u8; 32]>),
    Pin(String, bool),
    Policy(bool),
}
impl StatusInput {
    fn edit(&self) -> catcoms_replication::announcements::AnnouncementEdit<'_> {
        use catcoms_replication::announcements::AnnouncementEdit as E;
        match self {
            Self::Post(text, Some(grant)) => E::PostUnder(text, *grant),
            Self::Post(text, None) => E::Post(text),
            Self::Edit(id, text, Some(target)) => E::EditOn(id, text, *target),
            Self::Edit(id, text, None) => E::Edit(id, text),
            Self::Delete(id, Some(target)) => E::DeleteOn(id, *target),
            Self::Delete(id, None) => E::Delete(id),
            Self::Reaction(id, emoji, on, Some(target)) => E::ReactionOn(id, emoji, *on, *target),
            Self::Reaction(id, emoji, on, None) => E::Reaction(id, emoji, *on),
            Self::Pin(id, on) => E::Pin(id, *on),
            Self::Policy(on) => E::Policy(*on),
        }
    }
    fn parse(value: &serde_json::Value) -> Result<Self, &'static str> {
        use catcoms_replication::announcements::{
            valid_reaction_emoji, valid_status_post_id, MAX_ANNOUNCEMENT_BYTES,
        };
        let fields = value.as_object().ok_or(FAILED)?;
        let string = |name: &str| fields.get(name).and_then(|v| v.as_str()).ok_or(FAILED);
        let id = || {
            string("id").and_then(|s| valid_status_post_id(s).then(|| s.to_owned()).ok_or(FAILED))
        };
        let text = || {
            string("text").and_then(|s| {
                (s.len() <= MAX_ANNOUNCEMENT_BYTES && !s.trim().is_empty())
                    .then(|| Zeroizing::new(s.to_owned()))
                    .ok_or(FAILED)
            })
        };
        let on = || fields.get("on").and_then(|v| v.as_bool()).ok_or(FAILED);
        match (string("kind")?, fields.len()) {
            ("post", 2) => Ok(Self::Post(text()?, None)),
            ("post", 3) => Ok(Self::Post(
                text()?,
                Some(decode_exact_hex(string("postingGrant")?)?),
            )),
            ("edit", 3) => Ok(Self::Edit(id()?, text()?, None)),
            ("edit", 4) => Ok(Self::Edit(
                id()?,
                text()?,
                Some(decode_exact_hex(string("expectedTarget")?)?),
            )),
            ("delete", 2) => Ok(Self::Delete(id()?, None)),
            ("delete", 3) => Ok(Self::Delete(
                id()?,
                Some(decode_exact_hex(string("expectedTarget")?)?),
            )),
            ("pin", 3) => Ok(Self::Pin(id()?, on()?)),
            ("policy", 2) => Ok(Self::Policy(on()?)),
            ("reaction", 4 | 5) => {
                let emoji = string("emoji")?;
                if !valid_reaction_emoji(emoji) {
                    return Err(FAILED);
                }
                let target = (fields.len() == 5)
                    .then(|| decode_exact_hex(string("expectedTarget")?))
                    .transpose()?;
                Ok(Self::Reaction(id()?, emoji.into(), on()?, target))
            }
            _ => Err(FAILED),
        }
    }
}
enum WikiInput {
    Profiles,
    Profile([u8; 32]),
    SetProfile(catcoms_replication::member_profile::ProfileContent),
    Manage(
        catcoms_replication::wiki::management::WikiCommand,
        [u8; 16],
        bool,
    ),
    File(catcoms_app::store::NativeFileRequest),
    Files,
    Announcements,
    Announcement(StatusInput, [u8; 16]),
    Read(Option<String>),
    Events,
    CreateEvent {
        title: Zeroizing<String>,
        body: Zeroizing<String>,
        image: String,
        start_ts: u64,
        end_ts: u64,
        token: [u8; 16],
    },
    DeleteEvent(String, [u8; 32]),
    Save {
        page: String,
        target: Option<String>,
        body: Zeroizing<String>,
        token: [u8; 16],
    },
}
impl WikiInput {
    fn action(&self) -> catcoms_app::store::NativeWikiAction<'_> {
        use catcoms_app::store::NativeWikiAction;
        match self {
            Self::Manage(command, token, target) => {
                NativeWikiAction::Manage(command, *token, *target)
            }
            Self::Profiles => NativeWikiAction::Profiles,
            Self::Profile(id) => NativeWikiAction::Profile(*id),
            Self::SetProfile(content) => NativeWikiAction::SetProfile(content),
            Self::Announcements => NativeWikiAction::Announcements,
            Self::Announcement(edit, token) => NativeWikiAction::Announcement(edit.edit(), *token),
            Self::Events => NativeWikiAction::Events,
            Self::DeleteEvent(id, version) => NativeWikiAction::DeleteEvent(id, *version),
            Self::CreateEvent {
                title,
                body,
                image,
                start_ts,
                end_ts,
                token,
            } => NativeWikiAction::CreateEvent(
                catcoms_replication::calendar::EventDraft {
                    title,
                    body,
                    image,
                    start_ts: *start_ts,
                    end_ts: *end_ts,
                },
                *token,
            ),
            Self::File(request) => NativeWikiAction::File(request),
            Self::Files => NativeWikiAction::Files,
            Self::Read(page) => NativeWikiAction::Read {
                history: page.as_deref(),
            },
            Self::Save {
                page,
                target,
                body,
                token,
            } => NativeWikiAction::Save {
                page,
                target: target.as_deref(),
                body,
                token: *token,
            },
        }
    }
}
enum Operation {
    Studio(StudioInput),
    Wiki(WikiInput),
    List,
    Remove {
        target: OwnerBodyId,
        resume_only: bool,
    },
    Share,
    Connect([u8; V2_MEMBER_CONTACT_BYTES], IpAddr, bool),
    Forget,
    RememberFounder(Zeroizing<Vec<u8>>, IpAddr),
    ForgetFounder,
    Review {
        admission: OwnerFactId,
        contact: [u8; V2_MEMBER_CONTACT_BYTES],
        deadline: review::Deadline,
    },
    Decide(review_decision::Input),
}

enum StudioInput {
    Document(catcoms_app::studio::StudioRequest),
    Media([u8; 16], catcoms_app::store::NativeStudioMedia),
}
impl StudioInput {
    fn channel(&self) -> [u8; 16] {
        match self {
            Self::Document(r) => r.target().channel(),
            Self::Media(channel, _) => *channel,
        }
    }
    fn parse(
        command: &str,
        fields: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<Self, &'static str> {
        use catcoms_app::store::NativeStudioMedia as Media;
        if !studio_media(command) {
            return crate::studio::native_document_request(command, fields)
                .map(Self::Document)
                .map_err(|_| FAILED);
        }
        let text = |key: &str| {
            fields
                .get(key)
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)
        };
        let channel = crate::studio::channel_id(text("channel")?).map_err(|_| FAILED)?;
        let job = match command {
            "publish_pix" => Media::PublishPix(Zeroizing::new(
                crate::creative_blobs::decode_pix_input(text("bytesB64")?).map_err(|_| FAILED)?,
            )),
            "publish_pixa" => {
                let data = text("bytesB64")?;
                if data.len() > catcoms_app::creative::MAX_BOUNDED_BLOB_BYTES.div_ceil(3) * 4 {
                    return Err(FAILED);
                }
                Media::PublishPixa(Zeroizing::new(B64.decode(data).map_err(|_| FAILED)?))
            }
            "request_blob_bounded" => {
                let max = fields
                    .get("maxBytes")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(FAILED)?;
                let cid = crate::creative_blobs::parse_bounded_request(text("cid")?, max)
                    .map_err(|_| FAILED)?;
                Media::Read(cid, max)
            }
            _ => return Err(FAILED),
        };
        Ok(Self::Media(channel, job))
    }
}
async fn perform_studio(
    state: &AppState,
    source: &connected::Source,
    input: StudioInput,
    founder: bool,
) -> Result<(String, Option<Retained>), &'static str> {
    use catcoms_app::store::{NativeStudioRequest, NativeStudioResult};
    use catcoms_app::studio::StudioRequest;
    let classify = |error: catcoms_app::AppError| {
        if matches!(error, catcoms_app::AppError::ChatV2RegistryBusy) {
            return BUSY;
        }
        tracing::debug!(target:"catcoms_app",%error,"selected Studio operation refused");
        FAILED
    };
    // A batch has stable per-item nonces and can commit a prefix. Slicing it
    // gives chat, removal and vault locking a turn between durable writes.
    if let StudioInput::Document(doc) = &input {
        let target = doc.target();
        if let Ok(mut selected) = source.member_work().studio_watch.lock() {
            // Refreshing the index must not displace a watched document.
            let index = matches!(
                target,
                catcoms_replication::studio::StudioTarget::Index { .. }
            );
            if (selected.is_none() || !index) && *selected != Some(target) {
                *selected = Some(target);
                source.member_work().studio_wake.notify_one();
            }
        }
    }
    let inputs = match input {
        StudioInput::Document(StudioRequest::ApplyBatch {
            target,
            epoch_id,
            operations,
        }) => {
            let mut work = Vec::new();
            let mut it = operations.into_iter();
            loop {
                let slice: Vec<_> = it.by_ref().take(4).collect();
                if slice.is_empty() {
                    break;
                }
                work.push(StudioInput::Document(StudioRequest::ApplyBatch {
                    target,
                    epoch_id,
                    operations: slice,
                }));
            }
            work
        }
        single => vec![single],
    };
    let mut last = None;
    for input in inputs {
        // A completed batch prefix needs no renderer reply. Release its bounded
        // payment before admitting the next slice; only the last result is shown.
        drop(last.take());
        let initial = match &input {
            StudioInput::Document(StudioRequest::Read { target }) => {
                NativeStudioRequest::read_or_prepare(*target)
            }
            _ => NativeStudioRequest::prepare(),
        };
        let (gate, prepared) = files::workspace_turn(source, founder, state, initial).await?;
        let (gate, result) = match prepared.take().map_err(classify)? {
            view @ NativeStudioResult::View(_) => (gate, view),
            NativeStudioResult::Preparation(receipt) => {
                #[cfg(test)]
                if matches!(&input, StudioInput::Document(StudioRequest::Read { .. })) {
                    state
                        .native_text
                        .studio_read_preparations
                        .fetch_add(1, Ordering::Relaxed);
                }
                let receipt = gate.with_publication(|_| receipt).map_err(refusal)?;
                let request = tauri::async_runtime::spawn_blocking(move || match input {
                    StudioInput::Document(request) => receipt.document(request, &mut OsCryptoRng),
                    StudioInput::Media(channel, request) => {
                        receipt.media(channel, request, &mut OsCryptoRng)
                    }
                })
                .await
                .map_err(|_| FAILED)?
                .map_err(classify)?;
                let (gate, job) = files::workspace_turn(source, founder, state, request).await?;
                (gate, job.take().map_err(classify)?)
            }
            _ => return Err(FAILED),
        };
        #[cfg(test)]
        if matches!(&result, NativeStudioResult::Physical(_))
            && state
                .native_text
                .interrupt_pixel_receipt
                .swap(false, Ordering::SeqCst)
        {
            return Err(FAILED);
        }
        let result = result
            .finish_physical(OsCryptoRng)
            .await
            .map_err(classify)?;
        let json = match result {
            NativeStudioResult::View(view) => serde_json::to_string(
                &view
                    .map(crate::studio::view)
                    .transpose()
                    .map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?,
            NativeStudioResult::Published(cid, bytes) => {
                serde_json::json!({"cid":cid.to_hex(),"bytes":bytes}).to_string()
            }
            NativeStudioResult::Bytes(bytes) => match bytes {
                Some(bytes) => {
                    serde_json::json!({"bytes_b64":B64.encode(&*bytes),"bytes":bytes.len()})
                        .to_string()
                }
                None => "null".into(),
            },
            NativeStudioResult::Preparation(_)
            | NativeStudioResult::Peer(_)
            | NativeStudioResult::Physical(_) => return Err(FAILED),
        };
        last = Some((String::new(), Some(Retained::Wiki(gate, Some(json)))));
    }
    last.ok_or(FAILED)
}
fn studio_media(cmd: &str) -> bool {
    matches!(cmd, "publish_pix" | "publish_pixa" | "request_blob_bounded")
}
pub(super) fn handles_studio(command: &str, body: &InvokeBody) -> bool {
    (studio_media(command)
        || matches!(
            command,
            "studio_list"
                | "studio_read"
                | "studio_create"
                | "studio_apply"
                | "studio_apply_index"
                | "studio_apply_batch"
        ))
        && matches!(body,InvokeBody::Json(v) if v.get("expectedContext").is_some())
}
pub(super) fn handles(command: &str) -> bool {
    COMMANDS.contains(&command)
}

/// Visiting a canvas is a main-window, in-memory selection. Closing it must
/// still work with every disk, graph and message permit busy. Only the matching
/// visit may clear it; a new row always cancels the previous window selection.
fn pixel_visit(state: &AppState, body: &InvokeBody) -> Result<(), &'static str> {
    let InvokeBody::Json(value) = body else {
        return Err(FAILED);
    };
    let fields = value
        .as_object()
        .filter(|fields| fields.len() == 6)
        .ok_or(FAILED)?;
    let text = |key: &str| fields.get(key).and_then(|v| v.as_str()).ok_or(FAILED);
    let server = fields
        .get("server")
        .and_then(|v| v.as_u64())
        .filter(|v| *v != 0)
        .ok_or(FAILED)?;
    let context = decode_exact_hex::<32>(text("expectedContext")?)?;
    let token = decode_exact_hex::<16>(text("visit")?)?;
    let channel = crate::studio::channel_id(text("channel")?).map_err(|_| FAILED)?;
    let target = catcoms_replication::studio::StudioTarget::Flipnote {
        channel,
        object: decode_exact_hex(text("object")?)?,
    };
    let active = fields
        .get("active")
        .and_then(|v| v.as_bool())
        .ok_or(FAILED)?;
    // This lock covers only the slot and a watch signal. It is never held
    // across an await or a blocking table acquisition.
    let mut current = state.native_text.pixel_visit.lock().map_err(|_| FAILED)?;
    let matches = current.as_ref().is_some_and(|v| {
        v.token == token && v.server == server && v.context == context && v.target == target
    });
    if !active {
        if matches {
            if let Some(old) = current.take() {
                old.ended.send_replace(true);
            }
        }
        return Ok(());
    }
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if ui_session_closed(state)
        || state.native_text.sources.is_closing_cached()
        || keep_session::current(state, generation).is_none()
    {
        return Err(listing::STALE);
    }
    let original = state
        .native_text
        .ui_state
        .original_target()
        .ok_or(listing::STALE)?;
    let table = state.servers.try_lock().map_err(|_| BUSY)?;
    let row = table.native(&server).ok_or(listing::STALE)?.data();
    if row.request != context
        || row.channel != u128::from_be_bytes(channel)
        || !Arc::ptr_eq(&row.target, &original)
    {
        return Err(listing::STALE);
    }
    if matches
        && current
            .as_ref()
            .is_some_and(|v| v.row.ptr_eq(&Arc::downgrade(&row.member_work)))
    {
        return Ok(());
    }
    if let Some(old) = current.take() {
        old.ended.send_replace(true);
    }
    *current = Some(server_table::StudioPixelVisit {
        row: Arc::downgrade(&row.member_work),
        server,
        context,
        target,
        token,
        ended: tokio::sync::watch::channel(false).0,
    });
    row.member_work.studio_wake.notify_one();
    Ok(())
}
pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(FAILED);
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    if invoke.message.command() == "watch_native_studio_pixels" {
        let result = pixel_visit(&app.state::<AppState>(), invoke.message.payload());
        match result {
            Ok(()) => invoke.resolver.resolve(()),
            Err(reason) => invoke.resolver.reject(reason),
        }
        return true;
    }
    let captured = (|| {
        let state = app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        if ui_session_closed(&state) || state.native_text.sources.is_closing_cached() {
            return Err(listing::STALE);
        }
        let target = state
            .native_text
            .ui_state
            .original_target()
            .ok_or(listing::STALE)?;
        let account = keep_session::current(&state, generation).ok_or(listing::STALE)?;
        let command = invoke.message.command();
        // These requests wait on a peer between short local turns. Keep
        // the ordinary slot available for chat and a concurrent Forget.
        let lane = match command {
            cmd if handles_studio(cmd, invoke.message.payload()) => {
                &state.native_text.studio_requests
            }
            FILE_READ => &state.native_text.file_reads,
            REVIEW => &state.native_text.removed_post_checks,
            REMEMBER_FOUNDER => &state.native_text.founder_route_requests,
            _ => &state.native_text.inflight,
        };
        let permit = lane.clone().try_acquire_owned().map_err(|_| BUSY)?;
        let mut source_payment = Some(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
        let founder_packet_payment = (command == REMEMBER_FOUNDER)
            .then(|| state.native_text.ui_budget.prepare().map_err(|_| BUSY))
            .transpose()?;
        let studio_payment = handles_studio(command, invoke.message.payload())
            .then(|| {
                state
                    .native_text
                    .ui_budget
                    .prepare_studio_input(studio_media(command))
                    .map_err(|_| BUSY)
            })
            .transpose()?;
        let profile_payment = (command == "set_native_server_profile")
            .then(|| {
                state
                    .native_text
                    .ui_budget
                    .prepare_profile_input()
                    .map_err(|_| BUSY)
            })
            .transpose()?;
        let wiki_payment = matches!(
            command,
            WIKI_SAVE | WIKI_MANAGE | EVENT_CREATE | ANNOUNCEMENT_EDIT
        )
        .then(|| {
            state
                .native_text
                .ui_budget
                .prepare_workspace_input()
                .map_err(|_| BUSY)
        })
        .transpose()?;
        let (server, context, operation) = parse(command, invoke.message.payload())?;
        let table = state.servers.try_lock().map_err(|_| BUSY)?;
        let row = table.native(&server).ok_or(listing::STALE)?;
        if row.data().request != context {
            return Err(listing::STALE);
        }
        let founder = matches!(
            &row.data().selection,
            server_table::NativeSelection::Founder(_)
        );
        if (!founder
            && matches!(
                operation,
                Operation::Remove { .. } | Operation::Review { .. } | Operation::Decide(_)
            ))
            || (founder
                && matches!(
                    operation,
                    Operation::Connect(..)
                        | Operation::Forget
                        | Operation::RememberFounder(..)
                        | Operation::ForgetFounder
                ))
        {
            return Err(FAILED);
        }
        if let Operation::Studio(request) = &operation {
            if u128::from_be_bytes(request.channel()) != row.data().channel {
                return Err(listing::STALE);
            }
        }
        if let Operation::Decide(decision) = &operation {
            if decision.channel != row.data().channel {
                return Err(listing::STALE);
            }
        }
        let consent = match (&operation, &row.data().selection) {
            (Operation::Connect(_, _, true), server_table::NativeSelection::Joined(selection)) => {
                Some(selection.capture_contact_consent().map_err(|_| BUSY)?)
            }
            _ => None,
        };
        let founder_gesture = match (&operation, &row.data().selection) {
            (Operation::RememberFounder(..), server_table::NativeSelection::Joined(selection)) => {
                Some(
                    selection
                        .capture_founder_route_gesture()
                        .map_err(|_| BUSY)?,
                )
            }
            _ => None,
        };
        let source = connected::Source::for_installed(
            generation,
            &target,
            row,
            account,
            &mut source_payment,
        )
        .ok_or(listing::STALE)?;
        Ok((
            source,
            operation,
            founder,
            consent,
            founder_gesture,
            permit,
            (
                founder_packet_payment,
                wiki_payment,
                studio_payment,
                profile_payment,
            ),
        ))
    })();
    let (source, operation, founder, consent, founder_gesture, permit, founder_packet_payment) =
        match captured {
            Ok(value) => value,
            Err(error) => {
                #[cfg(test)]
                if error == BUSY
                    && matches!(invoke.message.command(), SHARE | CONNECT | LIST | REVIEW)
                {
                    eprintln!("{} was busy at native admission", invoke.message.command());
                }
                invoke.resolver.reject(error);
                return true;
            }
        };
    let resolver = invoke.resolver;
    drop(invoke.message);
    spawn(Box::pin(async move {
        let _permit = permit;
        let _founder_packet_payment = founder_packet_payment;
        let state = app.state::<AppState>();
        let workspace_changed = matches!(
            &operation,
            Operation::Wiki(
                WikiInput::Save { .. }
                    | WikiInput::Manage(..)
                    | WikiInput::Announcement(..)
                    | WikiInput::CreateEvent { .. }
                    | WikiInput::DeleteEvent(..)
            )
        );
        let reply_expiry = match &operation {
            Operation::Share => Some(CONTACT_REPLY_EXPIRED),
            Operation::Connect(..) => Some(CONNECT_REPLY_EXPIRED),
            Operation::Remove { .. } => Some(REMOVE_REPLY_EXPIRED),
            Operation::List => Some(LIST_REPLY_EXPIRED),
            Operation::Studio(_) | Operation::Wiki(_) => {
                Some("The workspace view changed while the request was finishing.")
            }
            Operation::Review { .. } => Some(REVIEW_REPLY_EXPIRED),
            _ => None,
        };
        #[cfg(test)]
        let read_command = match &operation {
            Operation::List => Some(LIST),
            Operation::Review { .. } => Some(REVIEW),
            _ => None,
        };
        #[cfg(test)]
        let probe = match &operation {
            Operation::Share => state.native_text.share_reply_probe.lock().unwrap().clone(),
            Operation::Connect(..) => state
                .native_text
                .connect_reply_probe
                .lock()
                .unwrap()
                .clone(),
            Operation::Remove { .. } => {
                state.native_text.remove_reply_probe.lock().unwrap().clone()
            }
            Operation::List => state.native_text.list_reply_probe.lock().unwrap().clone(),
            Operation::Review { .. } => {
                state.native_text.review_reply_probe.lock().unwrap().clone()
            }
            Operation::Wiki(WikiInput::SetProfile(..)) => state
                .native_text
                .profile_save_reply_probe
                .lock()
                .unwrap()
                .clone(),
            _ => None,
        };
        let downloads_folder =
            matches!(&operation, Operation::Wiki(WikiInput::File(job)) if job.reads_transfers())
                .then(|| app.path().download_dir().ok())
                .flatten();
        let result = perform(
            &state,
            &source,
            operation,
            founder,
            consent,
            founder_gesture,
            downloads_folder,
        )
        .await;
        #[cfg(test)]
        if let (Some(command), Err(BUSY)) = (read_command, &result) {
            eprintln!("{command} was busy during its original membership work");
        }
        let result = match (result, reply_expiry) {
            (Ok(body), Some(expired)) => {
                #[cfg(test)]
                if let Some(probe) = &probe {
                    probe.record_body(body.0.as_bytes());
                    probe.ready.wait_once().await;
                }
                // The result already describes completed work. Wait for
                // the original UI with no row, metadata or key guard held.
                // Review performs no further requests in this reply wait.
                let mut stop = source.negative();
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => Err(listing::STALE),
                    _ = SystemClock.sleep(MEMBERSHIP_REPLY_WAIT) => {
                        #[cfg(test)]
                        if let Some(command) = read_command {
                            eprintln!("{command} exhausted the completed reply wait");
                        }
                        Err(expired)
                    },
                    result = async {
                        let commit = state.ui_session_commit.lock().await;
                        let store = state.store.lock().await;
                        let table = state.servers.lock();
                        #[cfg(test)]
                        let table = match &probe {
                            Some(probe) => probe.observe_table_wait(table).await,
                            None => table.await,
                        };
                        #[cfg(not(test))]
                        let table = table.await;
                        Ok((body, commit, store, table))
                    } => result,
                }
            }
            (result, _) => result.and_then(|body| {
                let commit = state.ui_session_commit.try_lock().map_err(|_| BUSY)?;
                let store = state.store.try_lock().map_err(|_| BUSY)?;
                let table = state.servers.try_lock().map_err(|_| BUSY)?;
                Ok((body, commit, store, table))
            }),
        };
        match result {
            Ok(((body, held), _commit, store, table))
                if source.still_installed(&state, &store, &table) =>
            {
                if let Some(Retained::Wiki(reply, _)) = &held {
                    if let Some(slot) = reply.profile_publication_slot() {
                        source.member_work().wake_profile(slot);
                        #[cfg(test)]
                        state
                            .native_text
                            .profile_save_wakes
                            .fetch_add(1, Ordering::SeqCst);
                    }
                }
                if workspace_changed {
                    source.member_work().wake_workspace_tail();
                }
                match held {
                    Some(Retained::Wiki(wiki, projected)) => {
                        let mut resolver = Some(resolver);
                        let sent = wiki.with_publication(|json| {
                            resolver
                                .take()
                                .unwrap()
                                .resolve(InvokeResponseBody::Json(projected.unwrap_or(json)))
                        });
                        if let (Some(closed), Err(reason)) = (resolver, sent) {
                            closed.reject(refusal(reason));
                        }
                    }
                    _ => resolver.resolve(InvokeResponseBody::Json(body)),
                }
            }
            Ok(_) => resolver.reject(listing::STALE),
            Err(error) => resolver.reject(error),
        }
    }));
    true
}

async fn perform(
    state: &AppState,
    source: &connected::Source,
    operation: Operation,
    founder: bool,
    consent: Option<NativeTextJoinedContactConsent>,
    founder_gesture: Option<NativeTextFounderRouteGesture>,
    downloads_folder: Option<PathBuf>,
) -> Result<(String, Option<Retained>), &'static str> {
    if let Operation::Wiki(WikiInput::File(job)) = operation {
        let (gate, result) = files::remote::read_or_perform(source, founder, state, job).await?;
        let json = files::project(result, downloads_folder.as_deref()).map_err(|_| FAILED)?;
        return Ok((String::new(), Some(Retained::Wiki(gate, Some(json)))));
    }
    if let Operation::Studio(request) = operation {
        return perform_studio(state, source, request, founder).await;
    }
    if let Operation::Review {
        admission,
        contact,
        deadline,
    } = &operation
    {
        // The main-window invocation captures this exact signed contact,
        // selected row and former Admission before scheduling any work.
        return review::check(state, source, *admission, *contact, deadline)
            .await
            .map(|body| (body, None));
    }
    if matches!(operation, Operation::Share) && !founder {
        return share_contact(state, source).await.map(|body| (body, None));
    }
    let negative = source.negative();
    let local = source
        .member_work()
        .foreground(negative.clone())
        .await
        .ok_or(listing::STALE)?;
    if founder {
        let (local, prepared) = source.foreground_founder(state, local).await?;
        let channel = source.channel();
        return tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            match operation {
                Operation::Studio(_) => Err(FAILED),
                Operation::Wiki(request) => {
                    let captured = prepared
                        .workspace_wiki(request.action(), &negative, &SystemClock)
                        .map_err(refusal)?;
                    drop(_local);
                    let reply = captured.materialize().map_err(|_| FAILED)?;
                    let projected = match request {
                        WikiInput::File(job) => Some(
                            files::project(job.take().ok_or(FAILED)?, downloads_folder.as_deref())
                                .map_err(|_| FAILED)?,
                        ),
                        _ => None,
                    };
                    Ok((String::new(), Some(Retained::Wiki(reply, projected))))
                }
                Operation::List => encode(prepared.governed_roster(&negative).map_err(refusal)?),
                Operation::Share => {
                    let card = prepared
                        .sign_founder_contact(channel, &negative)
                        .map_err(refusal)?;
                    serde_json::to_string(&hex::encode(card))
                        .map(|body| (body, None))
                        .map_err(|_| FAILED)
                }
                Operation::Remove {
                    target,
                    resume_only,
                } => {
                    if resume_only {
                        prepared.resume_governed_removal(target, &negative)
                    } else {
                        prepared.remove_governed_admission(target, &negative)
                    }
                    .map_err(refusal)?;
                    Ok(("null".into(), None))
                }
                Operation::Decide(input) => {
                    review_decision::select(prepared, input, &negative).map(|body| (body, None))
                }
                _ => Err(FAILED),
            }
        })
        .await
        .map_err(|_| FAILED)?;
    }
    let (prepared, selection) =
        capture_joined_command(state, source)
            .await
            .inspect_err(|error| {
                if matches!(&operation, Operation::Connect(..)) {
                    note_connect_busy("capturing the row for the dial", error);
                }
            })?;
    if let Operation::RememberFounder(raw, host) = operation {
        let gesture = founder_gesture.ok_or(listing::STALE)?;
        let attempt = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            let invite = NativeTextInvitePacketData::decode(&raw).map_err(|_| FOUNDER_FAILED)?;
            prepared
                .prepare_remember_founder_route(&selection, &invite, host, gesture, negative)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FOUNDER_FAILED)??;
        #[cfg(test)]
        {
            let edge = state.native_text.founder_route_edge.lock().unwrap().take();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let proof = attempt
            .connect_for_approval(&state.endpoint_dials)
            .await
            .map_err(|_| FOUNDER_FAILED)?;
        let caller = source.negative();
        let local = source
            .member_work()
            .foreground(caller.clone())
            .await
            .ok_or(listing::STALE)?;
        let (prepared, selection) = capture_joined_command(state, source).await?;
        let commit = contact_commit(state, source, &caller)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .remember_founder_route(&selection, proof, &caller, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FOUNDER_FAILED)??;
        return Ok(("null".into(), None));
    }
    if matches!(operation, Operation::ForgetFounder) {
        let commit = contact_commit(state, source, &negative)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .forget_founder_route(&selection, &negative, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)??;
        return Ok(("null".into(), None));
    }
    if let Operation::Connect(raw, host, remember) = operation {
        let attempt = tauri::async_runtime::spawn_blocking(move || {
            let _local = local;
            prepared
                .prepare_member_contact(&selection, &raw, host, negative)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)?
        .inspect_err(|error| note_connect_busy("checking the contact for the dial", error))?;
        if remember {
            let proof = attempt
                .connect_for_contact_approval(&state.endpoint_dials, consent.ok_or(listing::STALE)?)
                .await
                .map_err(|_| FAILED)?;
            let caller = source.negative();
            let local = source
                .member_work()
                .foreground(caller.clone())
                .await
                .ok_or(listing::STALE)?;
            let (prepared, selection) =
                capture_joined_command(state, source)
                    .await
                    .inspect_err(|error| {
                        note_connect_busy("capturing the row after the dial", error)
                    })?;
            let commit = contact_commit(state, source, &caller)
                .inspect_err(|error| note_connect_busy("starting the approval save", error))?;
            tauri::async_runtime::spawn_blocking(move || {
                let (_local, _commit) = (local, commit);
                prepared
                    .remember_member_contact(&selection, raw, proof, &caller, &mut OsCryptoRng)
                    .map_err(refusal)
            })
            .await
            .map_err(|_| FAILED)?
            .inspect_err(|error| note_connect_busy("preparing the approval write", error))?;
        } else {
            attempt
                .connect(&state.endpoint_dials)
                .await
                .map_err(|_| FAILED)?;
        }
        return Ok(("null".into(), None));
    }
    if matches!(operation, Operation::Forget) {
        let commit = contact_commit(state, source, &negative)?;
        tauri::async_runtime::spawn_blocking(move || {
            let (_local, _commit) = (local, commit);
            prepared
                .forget_member_contact_approvals(&selection, &negative, &mut OsCryptoRng)
                .map_err(refusal)
        })
        .await
        .map_err(|_| FAILED)??;
        return Ok(("null".into(), None));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _local = local;
        match operation {
            Operation::Studio(_) => Err(FAILED),
            Operation::Wiki(request) => {
                let captured = prepared
                    .workspace_wiki(
                        &selection,
                        &negative,
                        request.action(),
                        &SystemClock,
                        &mut OsCryptoRng,
                    )
                    .map_err(refusal)?;
                drop(_local);
                let reply = captured.materialize().map_err(|_| FAILED)?;
                let projected = match request {
                    WikiInput::File(job) => Some(
                        files::project(job.take().ok_or(FAILED)?, downloads_folder.as_deref())
                            .map_err(|_| FAILED)?,
                    ),
                    _ => None,
                };
                Ok((String::new(), Some(Retained::Wiki(reply, projected))))
            }
            Operation::List => encode(
                prepared
                    .governed_roster(&selection, &negative)
                    .map_err(refusal)?,
            ),
            _ => Err(FAILED),
        }
    })
    .await
    .map_err(|_| FAILED)?
}

async fn share_contact(
    state: &AppState,
    source: &connected::Source,
) -> Result<String, &'static str> {
    let mut stop = source.negative();
    let mut retry_until = None;
    loop {
        if stop.is_cancelled() {
            return Err(listing::STALE);
        }
        let capture = async {
            let local = source
                .member_work()
                .foreground(source.negative())
                .await
                .ok_or(listing::STALE)?;
            let (prepared, selection) = capture_joined_command(state, source).await?;
            Ok((local, prepared, selection))
        };
        let captured = match retry_until {
            Some(until) => {
                let now = SystemClock.monotonic_ms();
                if now >= until {
                    return Err(BUSY);
                }
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => return Err(listing::STALE),
                    _ = SystemClock.sleep(Duration::from_millis(until - now)) => return Err(BUSY),
                    captured = capture => captured,
                }
            }
            None => capture.await,
        };
        let result = match captured {
            Ok((local, prepared, selection)) => {
                if stop.is_cancelled() {
                    return Err(listing::STALE);
                }
                if retry_until.is_some_and(|until| SystemClock.monotonic_ms() >= until) {
                    return Err(BUSY);
                }
                let caller = source.negative();
                // Once admitted, this blocking attempt owns the row and
                // returns its actual result. The retry timer cannot abandon it.
                tauri::async_runtime::spawn_blocking(move || {
                    let _local = local;
                    let result = prepared
                        .sign_member_contact(&selection, &caller)
                        .map_err(refusal);
                    #[cfg(test)]
                    if matches!(result, Err(BUSY)) {
                        eprintln!("share contact was busy before signing");
                    }
                    result
                })
                .await
                .map_err(|_| FAILED)?
            }
            Err(error) => {
                #[cfg(test)]
                if error == BUSY {
                    eprintln!(
                        "share contact row {:p} was busy while capturing the original row",
                        Arc::as_ptr(source.member_work())
                    );
                }
                Err(error)
            }
        };
        match result {
            Ok(raw) => return serde_json::to_string(&hex::encode(raw)).map_err(|_| FAILED),
            Err(BUSY) => {}
            Err(error) => return Err(error),
        }
        // Both Busy paths precede first signature use. The old row permit
        // and preparation have dropped before the same IPC joins the FIFO again.
        let now = SystemClock.monotonic_ms();
        let until = *retry_until
            .get_or_insert_with(|| now.saturating_add(CONTACT_PREPARATION_WAIT.as_millis() as u64));
        #[cfg(test)]
        {
            let pause = state.native_text.share_prepare_busy.lock().unwrap().take();
            if let Some(pause) = pause {
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => return Err(listing::STALE),
                    _ = pause.wait_once() => {}
                }
            }
        }
        let delay = CONTACT_PREPARATION_RETRY.min(Duration::from_millis(until.saturating_sub(now)));
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Err(listing::STALE),
            _ = SystemClock.sleep(delay) => {}
        }
    }
}

fn note_connect_busy(_phase: &str, _error: &str) {
    #[cfg(test)]
    if _error == BUSY {
        eprintln!("connect contact was busy while {_phase}");
    }
}

fn contact_commit(
    state: &AppState,
    source: &connected::Source,
    caller: &RequestCancellation,
) -> Result<tokio::sync::OwnedMutexGuard<()>, &'static str> {
    // The row permit is already held. Never wait on the UI fence in this
    // order. A successful guard covers the entire physical save.
    let commit = state
        .ui_session_commit
        .clone()
        .try_lock_owned()
        .map_err(|_| BUSY)?;
    if state.ui_session_generation.load(Ordering::SeqCst) != source.generation_data()
        || ui_session_closed(state)
        || state.native_text.sources.is_closing_cached()
        || caller.is_cancelled()
    {
        return Err(listing::STALE);
    }
    Ok(commit)
}

pub(super) async fn capture_joined_command(
    state: &AppState,
    source: &connected::Source,
) -> Result<connected::JoinedPreparation, &'static str> {
    let captured = source
        .try_capture_joined(state)
        .await
        .map_err(joined_capture_refusal)?;
    // The preparation still owns the paid UI observation when the physical
    // metadata slot was busy. Don't ask it to enter a signing cut.
    if captured.0.is_capture_busy_cached() {
        return Err(BUSY);
    }
    Ok(captured)
}

fn joined_capture_refusal(error: connected::JoinedCaptureRefusal) -> &'static str {
    match error {
        connected::JoinedCaptureRefusal::TableBusy | connected::JoinedCaptureRefusal::Busy => BUSY,
        connected::JoinedCaptureRefusal::Stale => listing::STALE,
    }
}

pub(super) fn refusal(error: catcoms_app::store::V2MemberSaveRefusal) -> &'static str {
    use catcoms_app::store::V2MemberSaveRefusal;
    match error {
        V2MemberSaveRefusal::Busy => BUSY,
        V2MemberSaveRefusal::Cancelled | V2MemberSaveRefusal::Stale => listing::STALE,
        _ => FAILED,
    }
}

fn encode(
    roster: catcoms_app::store::NativeTextRoster,
) -> Result<(String, Option<Retained>), &'static str> {
    let data: Vec<_> = roster
        .members()
        .iter()
        .map(|member| {
            let identity = member.device_id();
            let full = hex::encode(identity.as_bytes());
            serde_json::json!({
                "fingerprint": &full[..16], "identity": full, "you": member.you,
                "founder": member.founder, "admission": hex::encode(member.admission.as_bytes()),
            })
        })
        .collect();
    let review_removals: Vec<_> = roster
        .review_removals()
        .iter()
        .map(|removed| {
            let fingerprint = hex::encode(removed.device.as_bytes());
            serde_json::json!({
                "admission": hex::encode(removed.admission.as_bytes()),
                "epoch": removed.epoch.to_string(),
                "fingerprint": &fingerprint[..16],
            })
        })
        .collect();
    // The signed message projection identifies its author by Ed25519 public key. A
    // roster identity is the DeviceId derived from that key. Return only our selected
    // public signer for client-side self filtering; removal continues to use admissions.
    let own_signer = roster
        .members()
        .iter()
        .find(|member| member.you)
        .map(|member| hex::encode(member.signer));
    let body = serde_json::to_string(&serde_json::json!({
        "ownSigner": own_signer,
        "members": data,
        "canRemove": roster.can_remove(),
        "pendingRemoval": roster.pending_removal().map(|id| hex::encode(id.as_bytes())),
        "canRememberFounderRoute": roster.can_remember_founder_route(),
        "reviewRemovals": review_removals,
    }))
    .map_err(|_| FAILED)?;
    Ok((body, Some(Retained::Roster(roster))))
}

fn parse(command: &str, body: &InvokeBody) -> Result<(u64, [u8; 32], Operation), &'static str> {
    let InvokeBody::Json(value) = body else {
        return Err(FAILED);
    };
    let fields = value.as_object().ok_or(FAILED)?;
    let server = fields
        .get("server")
        .and_then(serde_json::Value::as_u64)
        .filter(|id| *id != 0)
        .ok_or(FAILED)?;
    let context = decode_exact_hex(
        fields
            .get("expectedContext")
            .and_then(serde_json::Value::as_str)
            .ok_or(FAILED)?,
    )?;
    if context == [0; 32] {
        return Err(FAILED);
    }
    let operation = match command {
        TRANSFERS if fields.len() == 2 => Operation::Wiki(WikiInput::File(
            catcoms_app::store::NativeFileRequest::transfers(),
        )),
        cmd if handles_studio(cmd, body) => Operation::Studio(StudioInput::parse(cmd, fields)?),
        FILE_READ
            if fields.len() == 4
                || (fields.len() == 5 && fields.contains_key("manifestVersion")) =>
        {
            let manifest = fields
                .get("manifestVersion")
                .map(|v| serde_json::from_value::<[u8; 32]>(v.clone()).map_err(|_| FAILED))
                .transpose()?;
            let cid = fields
                .get("cid")
                .and_then(|v| v.as_str())
                .and_then(Cid::from_hex)
                .ok_or(FAILED)?;
            let max = fields
                .get("maxBytes")
                .and_then(|v| v.as_u64())
                .filter(|size| *size <= MAX_INLINE_DOWNLOAD_BYTES)
                .ok_or(FAILED)?;
            Operation::Wiki(WikiInput::File(
                catcoms_app::store::NativeFileRequest::read(cid, max).with_manifest(manifest),
            ))
        }
        "get_native_server_profile" if fields.len() == 2 => Operation::Wiki(WikiInput::Profiles),
        "get_native_server_profile" if fields.len() == 3 => {
            Operation::Wiki(WikiInput::Profile(decode_exact_hex(
                fields
                    .get("admission")
                    .and_then(|v| v.as_str())
                    .ok_or(FAILED)?,
            )?))
        }
        "set_native_server_profile" if fields.len() == 3 => {
            let raw = fields
                .get("profile")
                .and_then(|v| v.as_object())
                .filter(|v| {
                    v.len() == 8
                        && [
                            "name",
                            "color",
                            "font",
                            "effect",
                            "description",
                            "bubble",
                            "avatar",
                            "banner",
                        ]
                        .iter()
                        .all(|k| v.contains_key(*k))
                })
                .ok_or(FAILED)?;
            // Check types and the aggregate bound on borrowed IPC strings before
            // creating owned strings. Unknown and nested fields never get cloned.
            let bytes = raw
                .values()
                .try_fold(0usize, |n, v| n.checked_add(v.as_str()?.len()))
                .ok_or(FAILED)?;
            if bytes > catcoms_replication::member_profile::MAX_RECORD {
                return Err(FAILED);
            }
            let profile: catcoms_replication::member_profile::ProfileContent =
                serde::Deserialize::deserialize(fields.get("profile").ok_or(FAILED)?)
                    .map_err(|_| FAILED)?;
            profile
                .validate()
                .map_err(|_| "Choose a shorter profile or a smaller image.")?;
            Operation::Wiki(WikiInput::SetProfile(profile))
        }
        FILES if fields.len() == 2 => Operation::Wiki(WikiInput::Files),
        ANNOUNCEMENTS if fields.len() == 2 => Operation::Wiki(WikiInput::Announcements),
        ANNOUNCEMENT_EDIT if fields.len() == 4 => {
            let edit = StatusInput::parse(fields.get("edit").ok_or(FAILED)?)?;
            let token =
                decode_exact_hex(fields.get("token").and_then(|v| v.as_str()).ok_or(FAILED)?)?;
            Operation::Wiki(WikiInput::Announcement(edit, token))
        }
        EVENTS_READ if fields.len() == 2 => Operation::Wiki(WikiInput::Events),
        EVENT_CREATE if fields.len() == 8 => {
            use catcoms_replication::calendar::*;
            let string = |name: &str, limit: usize| {
                fields
                    .get(name)
                    .and_then(|v| v.as_str())
                    .filter(|s| s.len() <= limit)
                    .ok_or(FAILED)
            };
            // Timestamps cross a Javascript number boundary before Automerge's signed integer.
            let time = |name: &str| {
                fields
                    .get(name)
                    .and_then(|v| v.as_u64())
                    .filter(|ts| *ts <= 9_007_199_254_740_991)
                    .ok_or(FAILED)
            };
            let title = string("title", MAX_EVENT_TITLE_BYTES)?;
            let body = string("body", MAX_EVENT_BODY_BYTES)?;
            let image = string("image", MAX_EVENT_IMAGE_HEX)?;
            let start_ts = time("startTs")?;
            let end_ts = time("endTs")?;
            EventDraft {
                title,
                body,
                image,
                start_ts,
                end_ts,
            }
            .validated()
            .map_err(|_| FAILED)?;
            let token = decode_exact_hex(string("token", 32)?)?;
            Operation::Wiki(WikiInput::CreateEvent {
                title: Zeroizing::new(title.into()),
                body: Zeroizing::new(body.into()),
                image: image.into(),
                start_ts,
                end_ts,
                token,
            })
        }
        EVENT_DELETE if fields.len() == 4 => {
            let id = fields
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(FAILED)?;
            let version = decode_exact_hex(
                fields
                    .get("version")
                    .and_then(|v| v.as_str())
                    .ok_or(FAILED)?,
            )?;
            Operation::Wiki(WikiInput::DeleteEvent(id.into(), version))
        }
        WIKI_MANAGE if fields.len() == 4 || fields.len() == 5 => {
            let target = fields.len() == 5;
            if target
                && (fields.get("returnRenameTarget").and_then(|v| v.as_bool()) != Some(true)
                    || fields
                        .get("edit")
                        .and_then(|v| v.get("kind"))
                        .and_then(|v| v.as_str())
                        != Some("rename"))
            {
                return Err(FAILED);
            }
            let token =
                decode_exact_hex(fields.get("token").and_then(|v| v.as_str()).ok_or(FAILED)?)?;
            let command = catcoms_replication::wiki::management::WikiCommand::parse(
                fields.get("edit").ok_or(FAILED)?,
            )
            .map_err(|_| FAILED)?;
            Operation::Wiki(WikiInput::Manage(command, token, target))
        }
        WIKI_READ if fields.len() == 2 => Operation::Wiki(WikiInput::Read(None)),
        WIKI_READ if fields.len() == 3 => {
            let name = fields.get("page").and_then(|v| v.as_str()).ok_or(FAILED)?;
            let page = catcoms_replication::wiki::WikiPageName::parse(name).map_err(|_| FAILED)?;
            Operation::Wiki(WikiInput::Read(Some(page.as_str().into())))
        }
        WIKI_SAVE if fields.len() == 6 => {
            // Null explicitly creates an absent page. Missing or malformed selection is refused.
            let target = match fields.get("target").ok_or(FAILED)? {
                serde_json::Value::Null => None,
                serde_json::Value::String(value)
                    if value.len() == 64
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
                {
                    Some(value.clone())
                }
                _ => return Err(FAILED),
            };
            let name = fields.get("page").and_then(|v| v.as_str()).ok_or(FAILED)?;
            let page = catcoms_replication::wiki::WikiPageName::parse(name).map_err(|_| FAILED)?;
            let body = fields
                .get("body")
                .and_then(|v| v.as_str())
                .filter(|s| s.len() <= catcoms_sync::workspace_wiki::MAX_PAGE_BYTES)
                .ok_or(FAILED)?;
            let token =
                decode_exact_hex(fields.get("token").and_then(|v| v.as_str()).ok_or(FAILED)?)?;
            Operation::Wiki(WikiInput::Save {
                target,
                page: page.as_str().into(),
                body: Zeroizing::new(body.into()),
                token,
            })
        }
        LIST if fields.len() == 2 => Operation::List,
        SHARE if fields.len() == 2 => Operation::Share,
        CONNECT if (4..=5).contains(&fields.len()) => {
            let contact = fields
                .get("contact")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            let host: IpAddr = fields
                .get("approvedHost")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?
                .parse()
                .map_err(|_| FAILED)?;
            if host.is_unspecified() || host.is_multicast() {
                return Err(FAILED);
            }
            let remember = if fields.len() == 5 {
                fields
                    .get("remember")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or(FAILED)?
            } else {
                false
            };
            Operation::Connect(decode_exact_hex(contact)?, host, remember)
        }
        FORGET if fields.len() == 2 => Operation::Forget,
        REMEMBER_FOUNDER if fields.len() == 4 => {
            const _: () = assert!(
                MAX_NATIVE_TEXT_INVITE_PACKET_BYTES + 512
                    <= catcoms_app::store::NativeUiInvocationBudget::metadata_bytes()
            );
            let hex = fields
                .get("inviteHex")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            if hex.is_empty()
                || hex.len() % 2 != 0
                || hex.len() > 2 * MAX_NATIVE_TEXT_INVITE_PACKET_BYTES
                || hex
                    .bytes()
                    .any(|byte| !byte.is_ascii_digit() && !(b'a'..=b'f').contains(&byte))
            {
                return Err(FAILED);
            }
            let host: IpAddr = fields
                .get("approvedHost")
                .and_then(serde_json::Value::as_str)
                .filter(|host| host.len() <= 45)
                .ok_or(FAILED)?
                .parse()
                .map_err(|_| FAILED)?;
            if host.is_unspecified() || host.is_multicast() {
                return Err(FAILED);
            }
            let mut packet = Zeroizing::new(vec![0; hex.len() / 2]);
            hex::decode_to_slice(hex, packet.as_mut_slice()).map_err(|_| FAILED)?;
            Operation::RememberFounder(packet, host)
        }
        FORGET_FOUNDER if fields.len() == 2 => Operation::ForgetFounder,
        REVIEW if fields.len() == 4 => {
            let raw = decode_exact_hex(
                fields
                    .get("expectedAdmission")
                    .and_then(serde_json::Value::as_str)
                    .ok_or(FAILED)?,
            )?;
            let contact = decode_exact_hex(
                fields
                    .get("contact")
                    .and_then(serde_json::Value::as_str)
                    .ok_or(FAILED)?,
            )?;
            if raw == [0; 32] {
                return Err(FAILED);
            }
            Operation::Review {
                admission: OwnerFactId::from_bytes(raw),
                contact,
                deadline: review::Deadline::new(Arc::new(SystemClock)),
            }
        }
        DECIDE => Operation::Decide(review_decision::parse(fields)?),
        REMOVE
            if fields.len() == 3
                || (fields.len() == 4
                    && fields
                        .get("resumeOnly")
                        .and_then(serde_json::Value::as_bool)
                        == Some(true)) =>
        {
            let label = fields
                .get("expectedAdmission")
                .and_then(serde_json::Value::as_str)
                .ok_or(FAILED)?;
            let id = decode_exact_hex(label)?;
            if id == [0; 32] {
                return Err(FAILED);
            }
            Operation::Remove {
                target: OwnerBodyId::from_bytes(id),
                resume_only: fields.len() == 4,
            }
        }
        _ => return Err(FAILED),
    };
    Ok((server, context, operation))
}

pub(super) fn decode_exact_hex<const N: usize>(text: &str) -> Result<[u8; N], &'static str> {
    if text.len() != 2 * N
        || text
            .bytes()
            .any(|b| !b.is_ascii_digit() && !(b'a'..=b'f').contains(&b))
    {
        return Err(FAILED);
    }
    let mut bytes = [0; N];
    hex::decode_to_slice(text, &mut bytes).map_err(|_| FAILED)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_founder_route_consent_requires_an_explicit_exact_operation() {
        let context = hex::encode([0x3c; 32]);
        let mut remember = serde_json::json!({
            "server": 7, "expectedContext": context,
            "inviteHex": "aabb", "approvedHost": "127.0.0.1",
        });
        assert!(matches!(
            parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())),
            Ok((7, _, Operation::RememberFounder(packet, host)))
                if packet.as_slice() == [0xaa, 0xbb] && host.is_loopback()
        ));
        assert!(parse(FORGET_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        for host in ["localhost", "0.0.0.0", "224.0.0.1", "127.0.0.1:1234"] {
            remember["approvedHost"] = host.into();
            assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        }
        remember["approvedHost"] = "127.0.0.1".into();
        for invite in ["", "a", "AABB", "111g"] {
            remember["inviteHex"] = invite.into();
            assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(remember.clone())).is_err());
        }
        let short = serde_json::json!({"server": 7, "expectedContext": context});
        assert!(parse(REMEMBER_FOUNDER, &InvokeBody::Json(short.clone())).is_err());
        assert!(matches!(
            parse(FORGET_FOUNDER, &InvokeBody::Json(short)),
            Ok((7, _, Operation::ForgetFounder))
        ));
    }

    #[test]
    fn native_membership_requires_the_exact_admission() {
        let original_context = [0x3c; 32];
        let body = |mut json: serde_json::Value| {
            json["expectedContext"] = serde_json::json!(hex::encode(original_context));
            InvokeBody::Json(json)
        };
        assert!(!handles("get_members"));
        assert!(!handles("remove_member"));
        assert!(matches!(
            parse(LIST, &body(serde_json::json!({"server": 1}))),
            Ok((1, context, Operation::List)) if context == original_context
        ));
        let label = "ab".repeat(32);
        let target = OwnerBodyId::from_bytes([0xab; 32]);
        assert!(
            matches!(parse(REMOVE, &body(serde_json::json!({"server": 1, "expectedAdmission": &label}))), Ok((1, context, Operation::Remove {target: actual, resume_only: false})) if context == original_context && actual == target)
        );
        assert!(
            matches!(parse(REMOVE, &body(serde_json::json!({"server": 1, "expectedAdmission": &label, "resumeOnly": true}))), Ok((1, context, Operation::Remove {target: actual, resume_only: true})) if context == original_context && actual == target)
        );
        for invalid in [
            serde_json::json!({"server": 1}),
            serde_json::json!({"server": 1, "expectedContext": "00".repeat(32)}),
            serde_json::json!({"server": 1, "expectedContext": "3c".repeat(8)}),
        ] {
            assert!(parse(LIST, &InvokeBody::Json(invalid)).is_err());
        }
        for value in [
            serde_json::json!({"server": 1, "fp": &label}),
            serde_json::json!({"server": 1, "expectedAdmission": &label[..16]}),
            serde_json::json!({"server": 1, "expectedAdmission": label.to_ascii_uppercase()}),
            serde_json::json!({"server": 1, "expectedAdmission": "00".repeat(32)}),
            serde_json::json!({"server": 1, "expectedAdmission": &label, "force": true}),
            serde_json::json!({"server": 1, "expectedAdmission": &label, "resumeOnly": false}),
            serde_json::json!({"server": 1, "expectedAdmission": &label, "resumeOnly": "true"}),
            serde_json::json!({"server": 0, "expectedAdmission": &label}),
        ] {
            assert!(parse(REMOVE, &body(value)).is_err());
        }
        let contact = "ab".repeat(V2_MEMBER_CONTACT_BYTES);
        assert!(matches!(
            parse(REVIEW, &body(serde_json::json!({
                "server": 1, "expectedAdmission": &label, "contact": &contact,
            }))),
            Ok((1, context, Operation::Review { admission, .. }))
                if context == original_context && admission.as_bytes() == target.as_bytes()
        ));
        assert!(parse(
            REVIEW,
            &body(serde_json::json!({
                "server": 1, "expectedAdmission": &label, "contact": &contact,
                "approvedHost": "127.0.0.1",
            }))
        )
        .is_err());
        assert!(matches!(
            parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": "127.0.0.1",
                }))
            ),
            Ok((1, context, Operation::Connect(_, _, false))) if context == original_context
        ));
        assert!(matches!(
            parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": "127.0.0.1", "remember": true,
                }))
            ),
            Ok((1, context, Operation::Connect(_, _, true))) if context == original_context
        ));
        assert!(parse(
            CONNECT,
            &body(serde_json::json!({
                "server": 1, "contact": &contact, "approvedHost": "127.0.0.1", "remember": "true",
            }))
        )
        .is_err());
        for host in ["0.0.0.0", "localhost", "ff01::1", "::"] {
            assert!(parse(
                CONNECT,
                &body(serde_json::json!({
                    "server": 1, "contact": &contact, "approvedHost": host,
                }))
            )
            .is_err());
        }
        assert!(parse(
            CONNECT,
            &body(serde_json::json!({
                "server": 1, "contact": &contact,
            }))
        )
        .is_err());
    }
}
