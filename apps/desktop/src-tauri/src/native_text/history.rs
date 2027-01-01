//! Bounded own receipts and separately guarded live and archived projections.
//! Root owns the reads. Native pays its response copies and rechecks the
//! installed objects before resolving an invocation.
use super::*;
use catcoms_app::store::{
    NativeTextFounderAudit, NativeTextHistoryResponseCredit, NativeTextJoinedMemberProjection,
    NativeTextJoinedReviewedPage, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberHistoryPage,
    NativeTextMemberHistoryStatus, NativeTextMemberPreparation, V2MemberSaveRefusal,
};
use catcoms_replication::chat::{
    ActionId, Body, GuardedProjection, ProjectionCertainty, SignedAction,
};
use serde::Serialize;
use std::io::Write;
use tauri::ipc::InvokeResponseBody;
use tokio::sync::OwnedMutexGuard;

pub(super) mod held_posts;

enum Preparation {
    Founder(NativeTextMemberPreparation<catcoms_net::MeshService, OsCryptoRng>),
    Joined(
        NativeTextJoinedSelectionPreparation<OsCryptoRng>,
        NativeTextJoinedRowSelection,
    ),
}
pub(super) const STALE: &str = "The chat session changed. Refresh this chat.";
pub(super) const BUSY: &str = "Chat history is busy. Try again.";
// Eight maximum-size texts, even with sixfold JSON escaping, fit below this
// cap. Another MiB of the invoice covers bounded metadata and semantic-ID
// scratch. IPC, WebView and allocator overhead are not claimed as bounded RSS.
const SERIALIZED_LIMIT: usize = 4 * 1024 * 1024;

struct Payment {
    _permit: OwnedSemaphorePermit,
    _credit: NativeTextHistoryResponseCredit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    None,
    Message,
    SignedReply,
    Copies,
}

#[derive(Clone, Copy)]
struct Read {
    presentation: Presentation,
    server: u64,
    channel: u128,
    context: [u8; 32],
    request: ReadRequest,
}
#[derive(Clone, Copy)]
enum ReadRequest {
    Own(OwnRead),
    Live(ActionId),
    Archived(ArchiveRead),
    Audit {
        target: Option<ActionId>,
        after: Option<ActionId>,
        limit: usize,
    },
    HeldPosts {
        cursor: Option<[u8; 32]>,
        limit: usize,
    },
    ReviewedPosts {
        cursor: Option<[u8; NativeTextJoinedReviewedPage::CURSOR_BYTES]>,
    },
}
#[derive(Clone, Copy)]
enum OwnRead {
    Originals {
        start: u64,
        end: Option<u64>,
        maximum: usize,
    },
    Latest {
        maximum: usize,
    },
    Revision(ActionId),
}
#[derive(Clone, Copy)]
enum ArchiveRead {
    Page {
        after: Option<ActionId>,
        limit: usize,
    },
    Message(ActionId),
}
struct Invocation {
    generation: u64,
    target: Arc<NativeTextVaultAuthenticationCheck>,
    selection: server_table::NativeSelection,
    instance: u64,
    scope: RequestCancellation,
    member_work: Arc<server_table::NativeMemberWork>,
    read: Read,
    payment: Arc<Payment>, // LAST, including unpolled/cancelled reply futures
}
fn decimal(value: &str) -> Result<u64, &'static str> {
    let parsed = value
        .parse::<u64>()
        .map_err(|_| "Invalid history cursor.")?;
    if parsed.to_string() != value {
        return Err("Invalid history cursor.");
    }
    Ok(parsed)
}
fn parse(payload: &InvokeBody) -> Result<Read, &'static str> {
    let InvokeBody::Json(value) = payload else {
        return Err("Invalid history request.");
    };
    let object = value.as_object().ok_or("Invalid history request.")?;
    if object.len() > 7
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "server"
                    | "channel"
                    | "expectedContext"
                    | "start"
                    | "endExclusive"
                    | "latest"
                    | "limit"
                    | "ownAction"
                    | "receivedAction"
                    | "presentation"
                    | "archivedAction"
                    | "archiveAfter"
                    | "auditAction"
                    | "auditAfter"
                    | "heldAfter"
                    | "reviewedAfter"
                    | "trace"
            )
        })
    {
        return Err("Invalid history request.");
    }
    // Older clients get their original exact schema. Presentation is an
    // opt-in only on individual guarded message reads, never on audit/index reads.
    let presentation = match object.get("presentation") {
        None => Presentation::None,
        Some(value) if value.as_bool() == Some(true) => Presentation::Message,
        Some(value) if value.as_str() == Some("signed-reply") => Presentation::SignedReply,
        Some(value) if value.as_str() == Some("confirmed-copies") => Presentation::Copies,
        _ => return Err("Invalid history request."),
    };
    if presentation == Presentation::Copies
        && (!object.contains_key("ownAction")
            || object.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "server"
                        | "channel"
                        | "expectedContext"
                        | "ownAction"
                        | "presentation"
                        | "trace"
                )
            }))
    {
        return Err("Invalid history request.");
    }
    if matches!(
        presentation,
        Presentation::Message | Presentation::SignedReply
    ) && (!(object.contains_key("receivedAction") ^ object.contains_key("archivedAction"))
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "server"
                    | "channel"
                    | "expectedContext"
                    | "presentation"
                    | "receivedAction"
                    | "archivedAction"
                    | "trace"
            )
        }))
    {
        return Err("Invalid history request.");
    }
    let string = |key: &str, max| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| s.len() <= max)
            .ok_or("Invalid history request.")
    };
    let server = object
        .get("server")
        .and_then(serde_json::Value::as_u64)
        .ok_or("Invalid server.")?;
    let channel_string = string("channel", 39)?;
    let channel = channel_string
        .parse::<u128>()
        .map_err(|_| "Invalid channel.")?;
    if channel.to_string() != channel_string {
        return Err("Invalid channel.");
    }
    let encoded = string("expectedContext", 64)?;
    if encoded.len() != 64 {
        return Err("Invalid chat context.");
    }
    let mut context = [0; 32];
    hex::decode_to_slice(encoded, &mut context).map_err(|_| "Invalid chat context.")?;
    if context == [0; 32] {
        return Err("Invalid chat context.");
    }
    let action_id = |encoded: &str| -> Result<ActionId, &'static str> {
        let mut id = [0; 32];
        hex::decode_to_slice(encoded, &mut id).map_err(|_| "Invalid message.")?;
        Ok(ActionId::from_bytes(id))
    };
    let limit = || {
        object
            .get("limit")
            .and_then(serde_json::Value::as_u64)
            .filter(|n| (1..=8).contains(n))
            .map(|n| n as usize)
            .ok_or("Invalid history page size.")
    };
    if let Some(latest) = object.get("latest") {
        // Tail and range are disjoint. The ordinary page output keeps the
        // selected end so callers can use it for exact backward navigation.
        if latest.as_bool() != Some(true) || object.len() != 5 || presentation != Presentation::None
        {
            return Err("Invalid latest history request.");
        }
        return Ok(Read {
            server,
            channel,
            context,
            request: ReadRequest::Own(OwnRead::Latest { maximum: limit()? }),
            presentation,
        });
    }
    if let Some(after) = object.get("heldAfter") {
        if object.len() != 5 {
            return Err("Invalid held-post request.");
        }
        let cursor = match after {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => {
                Some(membership::decode_exact_hex(value).map_err(|_| "Invalid held-post cursor.")?)
            }
            _ => return Err("Invalid held-post cursor."),
        };
        let limit = limit()?;
        if limit > 2 {
            return Err("Invalid history page size.");
        }
        return Ok(Read {
            server,
            channel,
            context,
            request: ReadRequest::HeldPosts { cursor, limit },
            presentation,
        });
    }
    if let Some(after) = object.get("reviewedAfter") {
        if object.len() != 4 {
            return Err("Invalid reviewed history request.");
        }
        let cursor = match after {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => Some(
                membership::decode_exact_hex(value)
                    .map_err(|_| "Invalid reviewed history cursor.")?,
            ),
            _ => return Err("Invalid reviewed history cursor."),
        };
        return Ok(Read {
            server,
            channel,
            context,
            request: ReadRequest::ReviewedPosts { cursor },
            presentation,
        });
    }
    if object.contains_key("auditAction") || object.contains_key("auditAfter") {
        if object.len() != 6 {
            return Err("Invalid audit request.");
        }
        let canonical_action = |value: &str| {
            if value.len() != 64 || value.bytes().any(|byte| byte.is_ascii_uppercase()) {
                return Err("Invalid audit message.");
            }
            action_id(value)
        };
        let nullable_action = |key| match object.get(key) {
            Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(value)) => canonical_action(value).map(Some),
            _ => Err("Invalid audit request."),
        };
        return Ok(Read {
            server,
            channel,
            context,
            request: ReadRequest::Audit {
                target: nullable_action("auditAction")?,
                after: nullable_action("auditAfter")?,
                limit: limit()?,
            },
            presentation,
        });
    }
    let own = object.contains_key("start") || object.contains_key("endExclusive");
    let request = match (
        object.contains_key("receivedAction"),
        object.contains_key("archivedAction"),
        object.get("archiveAfter"),
        own,
        object.contains_key("ownAction"),
    ) {
        (false, false, None, false, true) if !object.contains_key("limit") => {
            let action = string("ownAction", 64)?;
            if action.bytes().any(|byte| byte.is_ascii_uppercase()) {
                return Err("Invalid message.");
            }
            ReadRequest::Own(OwnRead::Revision(action_id(action)?))
        }
        (true, false, None, false, false) if !object.contains_key("limit") => {
            ReadRequest::Live(action_id(string("receivedAction", 64)?)?)
        }
        (false, true, None, false, false) if !object.contains_key("limit") => {
            ReadRequest::Archived(ArchiveRead::Message(action_id(string(
                "archivedAction",
                64,
            )?)?))
        }
        (false, false, Some(after), false, false) => {
            let after = match after {
                serde_json::Value::Null => None,
                serde_json::Value::String(value)
                    if value.len() == 64 && !value.bytes().any(|c| c.is_ascii_uppercase()) =>
                {
                    Some(action_id(value)?)
                }
                _ => return Err("Invalid history cursor."),
            };
            ReadRequest::Archived(ArchiveRead::Page {
                after,
                limit: limit()?,
            })
        }
        (false, false, None, true, false) => {
            let start = decimal(string("start", 20)?)?;
            let end = match object.get("endExclusive") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(value)) if value.len() <= 20 => {
                    Some(decimal(value)?)
                }
                _ => return Err("Invalid history cursor."),
            };
            if end.is_some_and(|end| start > end) {
                return Err("Invalid history cursor.");
            }
            ReadRequest::Own(OwnRead::Originals {
                start,
                end,
                maximum: limit()?,
            })
        }
        _ => return Err("Invalid history request."),
    };
    if object
        .get("trace")
        .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| s.len() > 128))
    {
        return Err("Invalid history request.");
    }
    Ok(Read {
        server,
        channel,
        context,
        request,
        presentation,
    })
}
pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke
            .resolver
            .reject("Chat is not available from this window.");
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let capture = (|| {
        let state = app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        if ui_session_closed(&state) || state.native_text.sources.is_closing_cached() {
            return Err(STALE);
        }
        let target = state.native_text.ui_state.original_target().ok_or(STALE)?;
        let permit = state
            .native_text
            .inflight
            .clone()
            .try_acquire_owned()
            .map_err(|_| BUSY)?;
        // Full native response payment precedes parsing copies and Root work.
        let credit = state
            .native_text
            .history_budget
            .prepare()
            .map_err(|_| BUSY)?;
        let payment = Arc::new(Payment {
            _permit: permit,
            _credit: credit,
        });
        let read = parse(invoke.message.payload())?;
        let account = keep_session::current(&state, generation).ok_or(STALE)?;
        let (selection, instance, scope, member_work) = {
            let table = state.servers.try_lock().map_err(|_| BUSY)?;
            let row = table.native(&read.server).ok_or(STALE)?;
            if row.data().request != read.context
                || row.data().channel != read.channel
                || !row.data().target.same_original(&target)
            {
                return Err(STALE);
            }
            (
                row.data().selection.clone(),
                row.data().instance,
                row.scope(account).ok_or(STALE)?,
                row.data().member_work.clone(),
            )
        };
        Ok(Invocation {
            generation,
            target,
            selection,
            instance,
            scope,
            member_work,
            read,
            payment,
        })
    })();
    let invocation = match capture {
        Ok(value) => value,
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    let resolver = invoke.resolver;
    drop(invoke.message);
    spawn(Box::pin(async move {
        // Owning result is outside ALL final guards. Resolver unwind must not
        // destroy the paid Root page or its invoice while those guards exist.
        let state = app.state::<AppState>();
        let mut result = match invocation.read.request {
            ReadRequest::Live(action) => execute_received(&state, &invocation, action)
                .await
                .map(Response::Received),
            ReadRequest::Own(read) => execute(&state, &invocation, read)
                .await
                .map(Response::Saved),
            ReadRequest::Archived(read) => execute_archive(&state, &invocation, read).await,
            ReadRequest::Audit {
                target,
                after,
                limit,
            } => execute_audit(&state, &invocation, target, after, limit)
                .await
                .map(Response::Audit),
            ReadRequest::HeldPosts { cursor, limit } => {
                held_posts::execute(&state, &invocation, cursor, limit)
                    .await
                    .map(Response::HeldPosts)
            }
            ReadRequest::ReviewedPosts { cursor } => execute_reviewed(
                &state,
                &invocation,
                cursor.as_ref().map(|raw| raw.as_slice()),
            )
            .await
            .map(|output| Response::ReviewedPage(Box::new(output))),
        };
        #[cfg(test)]
        {
            let edge = state.native_text.text_reply_edge.lock().unwrap().clone();
            let audit_succeeded = !matches!(invocation.read.request, ReadRequest::Audit { .. })
                || matches!(&result, Ok(Response::Audit(_)));
            if let Some(edge) = edge.filter(|_| audit_succeeded) {
                edge.wait_once().await;
            }
        }
        let _commit = state.ui_session_commit.lock().await;
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !current(&state, &invocation, &store, &table) {
            resolver.reject(STALE);
        } else {
            match &mut result {
                Ok(Response::Saved(output)) => {
                    resolver.resolve(InvokeResponseBody::Json(output.body.take().unwrap()))
                }
                Ok(Response::Received(output)) => {
                    output.resolve(resolver, invocation.read.presentation)
                }
                Ok(Response::ArchivePage(output)) => {
                    resolver.resolve(InvokeResponseBody::Json(output.body.take().unwrap()))
                }
                Ok(Response::Audit(output)) if output.audit.is_current_cached() => {
                    resolver.resolve(InvokeResponseBody::Json(output.body.take().unwrap()))
                }
                Ok(Response::Audit(_)) => resolver.reject(STALE),
                Ok(Response::HeldPosts(output)) => output.resolve(&state, resolver),
                Ok(Response::ReviewedPage(output)) => output.resolve(resolver),
                Err(error) => resolver.reject(&*error),
            }
        }
    }));
    true
}
fn current(
    state: &AppState,
    call: &Invocation,
    store: &Option<MountedVault>,
    table: &server_table::ServerTable,
) -> bool {
    state.ui_session_generation.load(Ordering::SeqCst) == call.generation
        && !ui_session_closed(state)
        && !call.scope.is_cancelled()
        && !state.native_text.sources.is_closing_cached()
        && store
            .as_ref()
            .and_then(MountedVault::as_text_v2)
            .is_some_and(|vault| call.target.is_for_original_vault(vault))
        && table.native(&call.read.server).is_some_and(|row| {
            row.matches(&call.selection, call.instance, &call.target)
                && row.data().request == call.read.context
                && row.data().channel == call.read.channel
        })
}
/// Read a shared capture helper's answer. The chat repeats only this module's
/// BUSY, so brief contention must not arrive under another command's text.
fn capture_refusal(error: impl Into<String>) -> String {
    let error = error.into();
    if sending::is_capture_busy(&error) {
        BUSY.into()
    } else {
        error
    }
}

/// What the chat is told when the founder's captured command cannot start.
/// Another job can hold its registry for a moment, which changes no session.
fn start_refusal(refusal: V2MemberSaveRefusal) -> &'static str {
    match refusal {
        V2MemberSaveRefusal::Busy => BUSY,
        _ => STALE,
    }
}

#[cfg(test)]
#[test]
fn a_founder_read_that_only_met_contention_asks_for_another_try() {
    for busy in [sending::BUSY, founding::BUSY, membership::BUSY] {
        assert_eq!(capture_refusal(busy), BUSY);
    }
    assert_eq!(capture_refusal(STALE), STALE);
    assert_eq!(start_refusal(V2MemberSaveRefusal::Busy), BUSY);
    for lasting in [
        V2MemberSaveRefusal::Unavailable,
        V2MemberSaveRefusal::Stale,
        V2MemberSaveRefusal::Failed,
    ] {
        assert_eq!(start_refusal(lasting), STALE);
    }
}

async fn capture(state: &AppState, call: &Invocation) -> Result<Preparation, String> {
    let mut budget = if call.selection.founder().is_some() {
        Some(
            state
                .native_text
                .sources
                .policy()
                .prepare_member()
                .map_err(|_| BUSY)?,
        )
    } else {
        None
    };
    let mut ui = Some(
        founding::ui_capture(state, call.generation, &call.target)
            .await
            .map_err(capture_refusal)?,
    );
    let mut founder = None;
    let mut joined = None;
    let result = {
        let _commit = require_ui_session_generation(state, call.generation).await?;
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !current(state, call, &store, &table) {
            Err(STALE)
        } else {
            match &call.selection {
                server_table::NativeSelection::Founder(_) => state
                    .native_text
                    .sources
                    .capture_member(&store, &mut ui, &call.selection, &mut budget, &mut founder),
                server_table::NativeSelection::Joined(selection) => state
                    .native_text
                    .sources
                    .capture_joined_member(&store, &mut ui, selection, &mut joined),
            }
        }
    };
    result.map_err(capture_refusal)?;
    match (&call.selection, founder, joined) {
        (server_table::NativeSelection::Founder(_), Some(original), _) => {
            Ok(Preparation::Founder(original))
        }
        (server_table::NativeSelection::Joined(row), _, Some(original)) => {
            // The App captured the original command, but another worker
            // still owns its physical metadata slot. No read was admitted.
            if original.is_capture_busy_cached() {
                return Err(BUSY.to_owned());
            }
            Ok(Preparation::Joined(original, row.clone()))
        }
        _ => Err(STALE.to_owned()),
    }
}
struct Work {
    copies: Option<Arc<server_table::NativeMemberWork>>,
    preparation: Preparation,
    scope: RequestCancellation,
    read: OwnRead,
    channel: u128,
    local: OwnedMutexGuard<()>,
    #[cfg(test)]
    watch: Option<Arc<DropWatch>>,
    payment: Arc<Payment>, // LAST during unrun/unwind/returned response
}
struct Output {
    _page: Option<NativeTextMemberHistoryPage>,
    body: Option<String>,
    _local: Option<OwnedMutexGuard<()>>,
    #[cfg(test)]
    _notice: Option<DropNotice>, // actual page/body have dropped, credit is live
    _payment: Arc<Payment>,
}

// Bound the inline response separately from the already reserved page bodies.
const _: () = assert!(size_of::<Response>() <= NativeUiInvocationBudget::metadata_bytes());
#[expect(
    clippy::large_enum_variant,
    reason = "avoid an allocation on each received history page"
)]
enum Response {
    Saved(Output),
    Received(ReceivedOutput),
    ArchivePage(ArchivePageOutput),
    Audit(AuditOutput),
    HeldPosts(held_posts::Output),
    ReviewedPage(Box<ReviewedPageOutput>),
}

struct AuditOutput {
    audit: NativeTextFounderAudit,
    body: Option<String>,
    _payment: Arc<Payment>,
}

struct ArchivePageOutput {
    body: Option<String>,
    _payment: Arc<Payment>,
}

struct ReviewedPageOutput {
    page: NativeTextJoinedReviewedPage,
    row: Option<NativeTextJoinedRowSelection>,
    channel: u128,
    _permit: OwnedMutexGuard<()>,
    _payment: Arc<Payment>,
}

impl ReviewedPageOutput {
    fn resolve<R: tauri::Runtime>(&self, resolver: tauri::ipc::InvokeResolver<R>) {
        let body = |status, ids: &[ActionId], next: Option<&[u8]>| {
            serde_json::json!({
                "backend": "text-v2",
                "scope": "reviewed-archive-index",
                "status": status,
                "ids": ids.iter().map(|id| hex::encode(id.as_bytes())).collect::<Vec<_>>(),
                "next": next.map(hex::encode),
            })
            .to_string()
        };
        match (&self.page, &self.row) {
            (NativeTextJoinedReviewedPage::Unavailable, _) => {
                resolver.resolve(InvokeResponseBody::Json(body("unavailable", &[], None)))
            }
            (NativeTextJoinedReviewedPage::StaleCursor, _) => {
                resolver.resolve(InvokeResponseBody::Json(body("stale", &[], None)))
            }
            (NativeTextJoinedReviewedPage::Current(page), Some(row)) => {
                let mut resolver = Some(resolver);
                let _ = page.with_publication(row, self.channel, |ids, next| {
                    resolver
                        .take()
                        .unwrap()
                        .resolve(InvokeResponseBody::Json(body("current", ids, next)));
                });
                if let Some(resolver) = resolver {
                    resolver.reject(STALE);
                }
            }
            (NativeTextJoinedReviewedPage::Current(_), None) => resolver.reject(STALE),
        }
    }
}

async fn execute_reviewed(
    state: &AppState,
    call: &Invocation,
    cursor: Option<&[u8]>,
) -> Result<ReviewedPageOutput, String> {
    let scope = call.scope.clone();
    let permit = call
        .member_work
        .foreground(scope.clone())
        .await
        .ok_or(STALE)?;
    let original = capture(state, call).await?;
    let channel = call.read.channel;
    let payment = call.payment.clone();
    let cursor = cursor.map(<[u8]>::to_vec);
    tauri::async_runtime::spawn_blocking(move || {
        let (page, row) = match original {
            Preparation::Joined(original, row) => {
                let page = original
                    .reviewed_action_page(
                        &row,
                        channel,
                        cursor.as_deref(),
                        &scope,
                        &mut OsCryptoRng,
                    )
                    .map_err(|error| match error {
                        V2MemberSaveRefusal::Busy => BUSY,
                        V2MemberSaveRefusal::Stale | V2MemberSaveRefusal::Cancelled => STALE,
                        _ => "Approved posts could not be read.",
                    })?;
                (page, Some(row))
            }
            Preparation::Founder(_) => (NativeTextJoinedReviewedPage::Unavailable, None),
        };
        Ok(ReviewedPageOutput {
            page,
            row,
            channel,
            _permit: permit,
            _payment: payment,
        })
    })
    .await
    .map_err(|_| STALE.to_owned())?
}

struct ReceivedOutput {
    scope: &'static str,
    projection: Option<NativeTextJoinedMemberProjection>,
    _archive_permit: Option<OwnedMutexGuard<()>>,
    _payment: Arc<Payment>,
}

impl ReceivedOutput {
    fn resolve<R: tauri::Runtime>(
        &self,
        resolver: tauri::ipc::InvokeResolver<R>,
        presentation: Presentation,
    ) {
        let Some(projection) = &self.projection else {
            resolver.resolve(InvokeResponseBody::Json(received_body(
                self.scope,
                None,
                false,
                presentation,
            )));
            return;
        };
        let mut resolver = Some(resolver);
        let _ = projection.with_publication(|result| {
            resolver
                .take()
                .unwrap()
                .resolve(InvokeResponseBody::Json(received_body(
                    self.scope,
                    Some(result),
                    projection.is_reviewed_only(),
                    presentation,
                )));
        });
        if let Some(resolver) = resolver {
            resolver.reject(STALE);
        }
    }
}

fn received_body(
    scope: &'static str,
    projection: Option<&GuardedProjection>,
    reviewed_only: bool,
    presentation: Presentation,
) -> String {
    let mut item = match projection {
        Some(GuardedProjection::Visible {
            create,
            text,
            certainty,
            ..
        }) => serde_json::json!({
            "action": hex::encode(create.as_bytes()),
            "text": text,
            "certainty": match certainty {
                ProjectionCertainty::Proven => "proven",
                ProjectionCertainty::Provisional => "provisional",
            }
        }),
        _ => serde_json::Value::Null,
    };
    if reviewed_only && item.is_object() {
        item["replyAllowed"] = false.into();
    }
    if let (
        true,
        Some(GuardedProjection::Visible {
            author,
            presented_ms,
            reply_to,
            reply_admission,
            author_admission,
            ..
        }),
    ) = (presentation != Presentation::None, projection)
    {
        item["presentation"] = serde_json::json!({
            "signer": hex::encode(author), "presented_ms": presented_ms.to_string(),
            "reply_to": reply_to.map(|action| hex::encode(action.as_bytes())),
        });
        if let (Presentation::SignedReply, false, Some(admission)) =
            (presentation, reviewed_only, author_admission)
        {
            item["presentation"]["author_admission"] = hex::encode(admission.as_bytes()).into();
        }
        if let (Presentation::SignedReply, false, Some(admission)) =
            (presentation, reviewed_only, reply_admission)
        {
            item["presentation"]["reply_admission"] = hex::encode(admission.as_bytes()).into();
        }
    }
    serde_json::json!({"backend":"text-v2","scope":scope,"item":item}).to_string()
}

async fn execute_received(
    state: &AppState,
    call: &Invocation,
    action: ActionId,
) -> Result<ReceivedOutput, String> {
    let local = call.member_work.clone();
    let guard = local.foreground(call.scope.clone()).await.ok_or(STALE)?;
    let reader = capture(state, call).await?;
    let channel = call.read.channel;
    let scope = call.scope.clone();
    let payment = call.payment.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let projection =
            read_archived_target(reader, channel, action, &scope, &local, TargetRead::Refresh)?;
        Ok(ReceivedOutput {
            scope: "received-live",
            projection,
            _archive_permit: Some(guard),
            _payment: payment,
        })
    })
    .await
    .map_err(|_| STALE.to_owned())?
}

enum TargetRead {
    Refresh,
    Archive,
}

fn read_archived_target(
    original: Preparation,
    channel: u128,
    action: ActionId,
    scope: &RequestCancellation,
    local: &server_table::NativeMemberWork,
    read: TargetRead,
) -> Result<Option<NativeTextJoinedMemberProjection>, String> {
    const INCOMPLETE: &str = "A received change is waiting to be saved.";
    let unsettled = local.unsettled_archive_changes(action).ok_or(INCOMPLETE)?;
    let founder = matches!(&original, Preparation::Founder(_));
    let projection = match original {
        Preparation::Founder(original) => match read {
            TargetRead::Refresh => original.read_founder_target_projection(channel, action, scope),
            TargetRead::Archive => {
                original.archived_founder_message_projection(channel, action, scope)
            }
        },
        Preparation::Joined(original, row) => original
            .received_archive_lookup(&row, channel, action, scope.clone(), &mut OsCryptoRng)
            .and_then(|(mounted, projection)| {
                if mounted || matches!(read, TargetRead::Archive) {
                    return Ok(projection);
                }
                let slot = local
                    .received
                    .lock()
                    .map_err(|_| V2MemberSaveRefusal::Stale)?;
                slot.as_ref()
                    .map(|ledger| ledger.read_message_projection(action))
                    .transpose()
                    .map(Option::flatten)
            }),
    }
    .map_err(|failure| {
        #[cfg(test)]
        eprintln!("native archive lookup refused (founder {founder}): {failure:?}");
        archive_refusal(failure)
    })?;
    // A selected change can retire its exact slot while other changes
    // still block this target. Never retire unresolved debt by association.
    let mut incomplete = false;
    for change in unsettled.into_iter().flatten() {
        if projection
            .as_ref()
            .is_some_and(|original| original.archived_includes(change))
        {
            if founder {
                local.settle_archive_change(change, action);
            }
        } else {
            incomplete = true;
        }
    }
    if incomplete {
        return Err(INCOMPLETE.into());
    }
    Ok(projection)
}

/// What the chat is told when the saved received messages refuse a read.
///
/// The chat counts every answer but `BUSY` as a fault and gives a list up after
/// six of them, which hides whatever is behind it. Short contention must
/// therefore keep its own text, for the list as well as for each message.
fn archive_refusal(refusal: V2MemberSaveRefusal) -> &'static str {
    match refusal {
        V2MemberSaveRefusal::Busy => BUSY,
        _ => "Saved received messages could not be read. Try again.",
    }
}

#[cfg(test)]
#[test]
fn a_busy_archive_is_never_reported_as_a_fault() {
    assert_eq!(archive_refusal(V2MemberSaveRefusal::Busy), BUSY);
    for lasting in [
        V2MemberSaveRefusal::Unavailable,
        V2MemberSaveRefusal::Stale,
        V2MemberSaveRefusal::Failed,
    ] {
        assert_ne!(archive_refusal(lasting), BUSY);
    }
}

async fn execute_archive(
    state: &AppState,
    call: &Invocation,
    read: ArchiveRead,
) -> Result<Response, String> {
    let channel = call.read.channel;
    let scope = call.scope.clone();
    let payment = call.payment.clone();
    let local = call.member_work.clone();
    let permit = local.foreground(scope.clone()).await.ok_or(STALE)?;
    let original = capture(state, call).await?;
    tauri::async_runtime::spawn_blocking(move || match read {
        ArchiveRead::Page { after, limit } => {
            let page = match original {
                Preparation::Founder(original) => {
                    original.archived_founder_action_page(channel, after, limit, &scope)
                }
                Preparation::Joined(original, row) => {
                    original.archived_action_page(&row, channel, after, limit, &scope)
                }
            }
            .map_err(archive_refusal)?;
            let ids = page.as_ref().map_or_else(Vec::new, |page| {
                page.actions()
                    .iter()
                    .map(|id| hex::encode(id.as_bytes()))
                    .collect()
            });
            let mut body = serde_json::json!({
                "backend": "text-v2",
                "scope": "received-archive-index",
                "available": page.is_some(),
                "ids": ids,
                "more": page.as_ref().is_some_and(|page| page.has_more()),
            });
            // The stored count stays below the byte limit when the next record
            // would pass it. A refused save shows that the archive is full too.
            // Only an available archive may report this. The window refuses the
            // whole reply otherwise.
            if page
                .as_ref()
                .is_some_and(|page| page.at_capacity() || local.archive_full())
            {
                body["atCapacity"] = true.into();
            }
            Ok(Response::ArchivePage(ArchivePageOutput {
                body: Some(body.to_string()),
                _payment: payment,
            }))
        }
        ArchiveRead::Message(action) => {
            let projection = read_archived_target(
                original,
                channel,
                action,
                &scope,
                &local,
                TargetRead::Archive,
            )?;
            Ok(Response::Received(ReceivedOutput {
                scope: "received-archive",
                projection,
                _archive_permit: Some(permit),
                _payment: payment,
            }))
        }
    })
    .await
    .map_err(|_| STALE.to_owned())?
}

async fn execute_audit(
    state: &AppState,
    call: &Invocation,
    target: Option<ActionId>,
    after: Option<ActionId>,
    limit: usize,
) -> Result<AuditOutput, String> {
    if call.selection.founder().is_none() {
        return Err("Only the server owner can inspect retained records.".into());
    }
    let scope = call.scope.clone();
    let local = call
        .member_work
        .foreground(scope.clone())
        .await
        .ok_or(STALE)?;
    let Preparation::Founder(original) = capture(state, call).await? else {
        return Err(STALE.into());
    };
    let channel = call.read.channel;
    let payment = call.payment.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _local = local;
        let audit = original
            .audit_founder_history(channel, target, after, limit, &scope)
            .map_err(|failure| match failure {
                V2MemberSaveRefusal::Busy => BUSY,
                V2MemberSaveRefusal::Cancelled | V2MemberSaveRefusal::Stale => STALE,
                _ => "The retained records could not be verified. Try again.",
            })?;
        let body = serialize_audit(&audit, target)?;
        Ok(AuditOutput {
            audit,
            body: Some(body),
            _payment: payment,
        })
    })
    .await
    .map_err(|_| STALE.to_owned())?
}
impl Work {
    fn run(self) -> Result<Output, String> {
        let page = match (self.preparation, self.read) {
            (
                Preparation::Founder(original),
                OwnRead::Originals {
                    start,
                    end,
                    maximum,
                },
            ) => original
                .finish()
                .map_err(start_refusal)?
                .prepare_member_history(start, end, maximum, &self.scope),
            (
                Preparation::Joined(original, row),
                OwnRead::Originals {
                    start,
                    end,
                    maximum,
                },
            ) => original.prepare_member_history(
                &row,
                start,
                end,
                maximum,
                &self.scope,
                &mut OsCryptoRng,
            ),
            (Preparation::Founder(original), OwnRead::Latest { maximum }) => original
                .finish()
                .map_err(start_refusal)?
                .prepare_member_history_tail(maximum, &self.scope),
            (Preparation::Joined(original, row), OwnRead::Latest { maximum }) => {
                original.prepare_member_history_tail(&row, maximum, &self.scope, &mut OsCryptoRng)
            }
            (Preparation::Founder(original), OwnRead::Revision(target)) => original
                .finish()
                .map_err(start_refusal)?
                .prepare_own_message_revision(self.channel, target, &self.scope),
            (Preparation::Joined(original, row), OwnRead::Revision(target)) => original
                .prepare_own_message_revision(
                    &row,
                    self.channel,
                    target,
                    &self.scope,
                    &mut OsCryptoRng,
                ),
        };
        // Consuming the Root job restores its runtime before any native await.
        let (page, body, local) = match self.read {
            OwnRead::Originals { .. } | OwnRead::Latest { .. } => {
                let page = page.map_err(|failure| match failure {
                    V2MemberSaveRefusal::Busy => BUSY,
                    _ => "Chat history could not be read. Try again.",
                })?;
                let body = serialize_page(&page, self.channel, SERIALIZED_LIMIT)?;
                (Some(page), body, None)
            }
            OwnRead::Revision(target) => {
                let page = match page {
                    Ok(page) => Some(page),
                    Err(V2MemberSaveRefusal::Busy) => None,
                    Err(_) => return Err("The saved message could not be read. Try again.".into()),
                };
                let body = serialize_revision(
                    page.as_ref(),
                    target,
                    self.channel,
                    self.copies.as_deref(),
                )?;
                (page, body, Some(self.local))
            }
        };
        Ok(Output {
            _page: page,
            body: Some(body),
            _local: local,
            #[cfg(test)]
            _notice: self.watch.map(|watch| DropNotice {
                watch,
                payment: Arc::downgrade(&self.payment),
            }),
            _payment: self.payment,
        })
    }
}
async fn execute(state: &AppState, call: &Invocation, read: OwnRead) -> Result<Output, String> {
    let local = call
        .member_work
        .foreground(call.scope.clone())
        .await
        .ok_or(STALE)?;
    let preparation = capture(state, call).await?;
    #[cfg(test)]
    {
        let edge = state
            .native_text
            .history_capture_edge
            .lock()
            .unwrap()
            .clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    let work = Work {
        copies: (call.read.presentation == Presentation::Copies).then(|| call.member_work.clone()),
        preparation,
        scope: call.scope.clone(),
        read,
        channel: call.read.channel,
        local,
        #[cfg(test)]
        watch: state.native_text.history_drop_watch.lock().unwrap().clone(),
        payment: call.payment.clone(),
    };
    tauri::async_runtime::spawn_blocking(move || work.run())
        .await
        .map_err(|_| STALE.to_owned())?
}

/// Observation only, after actual page/body destruction. The callback records
/// atomics rather than panicking during another panic's cleanup.
#[cfg(test)]
pub(super) struct DropWatch {
    pub(super) commit: Arc<Mutex<()>>,
    pub(super) store: Arc<Mutex<Option<MountedVault>>>,
    pub(super) table: Arc<Mutex<server_table::ServerTable>>,
    pub(super) observed: std::sync::atomic::AtomicUsize,
    pub(super) outside: AtomicBool,
}
#[cfg(test)]
struct DropNotice {
    watch: Arc<DropWatch>,
    payment: std::sync::Weak<Payment>,
}
#[cfg(test)]
impl Drop for DropNotice {
    fn drop(&mut self) {
        if self.watch.commit.try_lock().is_err()
            || self.watch.store.try_lock().is_err()
            || self.watch.table.try_lock().is_err()
            || self.payment.upgrade().is_none()
        {
            self.watch.outside.store(false, Ordering::SeqCst);
        }
        self.watch.observed.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum BodyData<'a> {
    Create {
        text: &'a str,
        reply_to: Option<String>,
    },
    Edit {
        create: String,
        text: &'a str,
    },
    Delete {
        create: String,
    },
    Join {
        create: String,
    },
}
#[derive(Serialize)]
struct Record<'a> {
    ordinal: String,
    action: String,
    signer: String,
    channel: String,
    presented_ms: String,
    status: &'static str,
    body: BodyData<'a>,
}
fn status_data(status: NativeTextMemberHistoryStatus) -> &'static str {
    match status {
        NativeTextMemberHistoryStatus::Pending => "pending",
        NativeTextMemberHistoryStatus::Submitted => "submitted",
        NativeTextMemberHistoryStatus::Held => "held",
    }
}
fn record<'a>(
    action: &'a SignedAction,
    ordinal: u64,
    status: NativeTextMemberHistoryStatus,
) -> Record<'a> {
    Record {
        ordinal: ordinal.to_string(),
        action: hex::encode(action.id().as_bytes()),
        signer: hex::encode(action.signer()),
        channel: action.spec().realm.channel().to_string(),
        presented_ms: action.spec().presented_ms.to_string(),
        status: status_data(status),
        body: action_body(action),
    }
}

fn action_body(action: &SignedAction) -> BodyData<'_> {
    match &action.spec().body {
        Body::Create { text, reply_to } => BodyData::Create {
            text,
            reply_to: reply_to.map(|id| hex::encode(id.as_bytes())),
        },
        Body::Edit { create, text } => BodyData::Edit {
            create: hex::encode(create.as_bytes()),
            text,
        },
        Body::Delete { create } => BodyData::Delete {
            create: hex::encode(create.as_bytes()),
        },
        Body::Join { create } => BodyData::Join {
            create: hex::encode(create.as_bytes()),
        },
    }
}

#[derive(Serialize)]
struct AuditRecord<'a> {
    action: String,
    signer: String,
    admission: String,
    original_digest: String,
    presented_ms: String,
    parents: Vec<String>,
    body: BodyData<'a>,
}

#[derive(Serialize)]
struct AuditPage<'a> {
    backend: &'static str,
    scope: &'static str,
    target: Option<String>,
    next: Option<String>,
    items: Option<Vec<AuditRecord<'a>>>,
}

pub(super) fn serialize_audit(
    audit: &NativeTextFounderAudit,
    target: Option<ActionId>,
) -> Result<String, String> {
    audit
        .with_records(|records, next| {
            let items = records.map(|records| {
                records
                    .iter()
                    .map(|(admission, original)| {
                        let action = original.action();
                        AuditRecord {
                            action: hex::encode(action.id().as_bytes()),
                            signer: hex::encode(action.signer()),
                            admission: hex::encode(admission.as_bytes()),
                            original_digest: hex::encode(original.original_digest().as_bytes()),
                            presented_ms: action.spec().presented_ms.to_string(),
                            parents: action
                                .spec()
                                .parents
                                .iter()
                                .map(|id| hex::encode(id.as_bytes()))
                                .collect(),
                            body: action_body(action),
                        }
                    })
                    .collect()
            });
            encode(
                &AuditPage {
                    backend: "text-v2",
                    scope: "selected-shared-history-audit",
                    target: target.map(|id| hex::encode(id.as_bytes())),
                    next: next.map(|id| hex::encode(id.as_bytes())),
                    items,
                },
                SERIALIZED_LIMIT,
            )
        })
        .map_err(|_| STALE.to_owned())?
}

#[derive(Serialize)]
struct SelectedOwnMessage<'a> {
    backend: &'static str,
    scope: &'static str,
    action: String,
    scanning: bool,
    item: Option<OwnMessageRevision<'a>>,
}

#[derive(Serialize)]
struct OwnMessageRevision<'a> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    holders: Vec<String>,
    revision: String,
    text: &'a str,
    status: &'static str,
}

fn serialize_revision(
    page: Option<&NativeTextMemberHistoryPage>,
    target: ActionId,
    channel: u128,
    owner: Option<&server_table::NativeMemberWork>,
) -> Result<String, String> {
    let selected = page.and_then(|page| page.items().next());
    let item = if let Some(item) = &selected {
        let action = item.action();
        let text = match &action.spec().body {
            Body::Create { text, .. } if action.id() == target => text,
            Body::Edit { create, text } if *create == target => text,
            _ => return Err(STALE.into()),
        };
        let revision = action.id();
        let holders = owner.map_or_else(Vec::new, |work| {
            if matches!(item.status(), NativeTextMemberHistoryStatus::Held) {
                work.copies.forget(channel, target);
                Vec::new()
            } else {
                work.copies
                    .observe(channel, target, revision, item.original_bytes())
            }
        });
        Some(OwnMessageRevision {
            holders,
            revision: hex::encode(revision.as_bytes()),
            text,
            status: status_data(item.status()),
        })
    } else {
        // A partial scan has no conclusion. A completed empty selection does.
        if let (Some(_), Some(work)) = (page, owner) {
            work.copies.forget(channel, target);
        }
        None
    };
    encode(
        &SelectedOwnMessage {
            backend: "text-v2",
            scope: "own-message-revision",
            action: hex::encode(target.as_bytes()),
            scanning: page.is_none(),
            item,
        },
        6 * catcoms_replication::chat::MAX_TEXT_BYTES + 1024 + 68 * super::copy_receipts::HOLDERS,
    )
}
#[derive(Serialize)]
struct Page<'a> {
    backend: &'static str,
    scope: &'static str,
    next: String,
    end_exclusive: String,
    items: Vec<Record<'a>>,
}
fn serialize_page(
    page: &NativeTextMemberHistoryPage,
    channel: u128,
    cap: usize,
) -> Result<String, String> {
    // The Root cursor is CONTEXT-wide. Empty channel-filtered pages still carry
    // its next/end; never infer group completeness/unread totals from items.
    let borrowed: Vec<_> = page.items().collect();
    let items = borrowed
        .iter()
        .map(|item| record(item.action(), item.ordinal(), item.status()))
        .collect();
    encode(
        &channel_page(items, page.next(), page.end_exclusive(), channel),
        cap,
    )
}
fn channel_page(items: Vec<Record<'_>>, next: u64, end: u64, channel: u128) -> Page<'_> {
    let channel = channel.to_string();
    Page {
        backend: "text-v2",
        scope: "own-saved-originals",
        next: next.to_string(),
        end_exclusive: end.to_string(),
        items: items
            .into_iter()
            .filter(|item| item.channel == channel)
            .collect(),
    }
}
struct Capped {
    bytes: Vec<u8>,
    cap: usize,
}
impl Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self
            .bytes
            .len()
            .checked_add(bytes.len())
            .is_none_or(|len| len > self.cap)
        {
            return Err(std::io::Error::other("History response limit reached"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn encode(value: &impl Serialize, cap: usize) -> Result<String, String> {
    // No serde_json::Value/whole-page clone and no Vec growth past fixed cap.
    if cap > SERIALIZED_LIMIT {
        return Err("Invalid history response limit.".into());
    }
    let mut writer = Capped {
        bytes: Vec::with_capacity(cap),
        cap,
    };
    serde_json::to_writer(&mut writer, value).map_err(|_| "Chat history response is too large.")?;
    String::from_utf8(writer.bytes).map_err(|_| "Invalid history response.".into())
}
const _: () =
    assert!(SERIALIZED_LIMIT + 1024 * 1024 <= NativeTextHistoryResponseBudget::response_bytes());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_history_request_is_bounded_and_disjoint_from_cursor_reads() {
        let exact = serde_json::json!({
            "server": 7, "channel": "9", "expectedContext": "03".repeat(32),
            "latest": true, "limit": 8
        });
        assert!(matches!(
            parse(&InvokeBody::Json(exact.clone())).unwrap().request,
            ReadRequest::Own(OwnRead::Latest { maximum: 8 })
        ));
        for (field, value) in [
            ("limit", serde_json::json!(9)),
            ("latest", serde_json::json!(false)),
            ("start", serde_json::json!("0")),
            ("presentation", serde_json::json!(true)),
        ] {
            let mut ambiguous = exact.clone();
            ambiguous[field] = value;
            assert!(parse(&InvokeBody::Json(ambiguous)).is_err());
        }
    }
    #[test]
    fn presentation_is_opt_in_and_only_leaves_a_visible_projection() {
        let id = ActionId::from_bytes([7; 32]);
        let args = serde_json::json!({
            "server": 1, "channel": "2", "expectedContext": hex::encode([3; 32]),
            "receivedAction": hex::encode(id.as_bytes()), "presentation": true
        });
        assert_eq!(
            parse(&InvokeBody::Json(args.clone())).unwrap().presentation,
            Presentation::Message
        );
        let mut other = args.clone();
        other.as_object_mut().unwrap().remove("receivedAction");
        other["ownAction"] = args["receivedAction"].clone();
        assert!(parse(&InvokeBody::Json(other)).is_err());
        let visible = GuardedProjection::Visible {
            create: id,
            author: [6; 32],
            presented_ms: u64::MAX,
            reply_to: Some(id),
            author_admission: Some(
                catcoms_replication::chat::owner_facts::OwnerFactId::from_bytes([8; 32]),
            ),
            reply_admission: Some(
                catcoms_replication::chat::owner_facts::OwnerFactId::from_bytes([8; 32]),
            ),
            selected: id,
            text: "Selected revision".into(),
            certainty: ProjectionCertainty::Proven,
        };
        let item = |projection: &GuardedProjection, rich| {
            serde_json::from_str::<serde_json::Value>(&received_body(
                "received-archive",
                Some(projection),
                true,
                if rich {
                    Presentation::Message
                } else {
                    Presentation::None
                },
            ))
            .unwrap()["item"]
                .clone()
        };
        assert!(item(&visible, false).get("presentation").is_none());
        let rich = item(&visible, true);
        assert_eq!(rich["replyAllowed"], false);
        assert_eq!(
            rich["presentation"],
            serde_json::json!({
                "signer": hex::encode([6; 32]), "presented_ms": u64::MAX.to_string(), "reply_to": hex::encode(id.as_bytes())
            })
        );
        for reviewed in [false, true] {
            let body = received_body(
                "received-archive",
                Some(&visible),
                reviewed,
                Presentation::SignedReply,
            );
            let result: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(
                result["item"]["presentation"].get("author_admission"),
                (!reviewed)
                    .then(|| serde_json::json!(hex::encode([8; 32])))
                    .as_ref()
            );
            let admission = result["item"]["presentation"].get("reply_admission");
            assert_eq!(
                admission.and_then(|value| value.as_str()),
                (!reviewed).then_some(hex::encode([8; 32])).as_deref()
            );
        }
        assert!(item(&GuardedProjection::Held { create: id }, true).is_null());
    }

    #[test]
    fn audit_requests_are_disjoint_and_require_canonical_cursors() {
        let action = hex::encode([0xab; 32]);
        let valid = serde_json::json!({
            "server": 1, "channel": "2", "expectedContext": hex::encode([3; 32]),
            "auditAction": action, "auditAfter": null, "limit": 8,
        });
        let action_id = ActionId::from_bytes([0xab; 32]);
        assert!(matches!(
            parse(&InvokeBody::Json(valid.clone())).unwrap().request,
            ReadRequest::Audit { target: Some(target), after: None, limit: 8 } if target == action_id
        ));
        let mut list = valid.clone();
        list["auditAction"] = serde_json::Value::Null;
        assert!(matches!(
            parse(&InvokeBody::Json(list)).unwrap().request,
            ReadRequest::Audit {
                target: None,
                after: None,
                limit: 8
            }
        ));
        for (field, invalid) in [
            ("archiveAfter", serde_json::Value::Null),
            ("ownAction", serde_json::json!(action)),
            ("auditAfter", serde_json::json!(action.to_uppercase())),
            ("limit", serde_json::json!(9)),
        ] {
            let mut request = valid.clone();
            request[field] = invalid;
            assert!(parse(&InvokeBody::Json(request)).is_err());
        }
    }

    #[test]
    fn held_posts_accept_only_their_own_small_page_and_cursor() {
        let cursor = "ab".repeat(32);
        let mut payload = serde_json::json!({
            "server": 1, "channel": "2", "expectedContext": hex::encode([3; 32]),
            "heldAfter": null, "limit": 2,
        });
        assert!(matches!(
            parse(&InvokeBody::Json(payload.clone())).unwrap().request,
            ReadRequest::HeldPosts {
                cursor: None,
                limit: 2
            }
        ));
        payload["heldAfter"] = serde_json::json!(cursor);
        assert!(
            matches!(parse(&InvokeBody::Json(payload.clone())).unwrap().request,
            ReadRequest::HeldPosts { cursor: Some(value), limit: 2 } if value == [0xab; 32])
        );
        for (field, invalid) in [
            ("limit", serde_json::json!(3)),
            ("heldAfter", serde_json::json!("AB".repeat(32))),
            ("heldAfter", serde_json::json!("ab".repeat(31))),
            ("auditAction", serde_json::Value::Null),
            ("ownAction", serde_json::json!(cursor)),
        ] {
            let mut request = payload.clone();
            request[field] = invalid;
            assert!(parse(&InvokeBody::Json(request)).is_err());
        }
    }

    #[test]
    fn reviewed_history_requires_one_exact_opaque_cursor() {
        let mut payload = serde_json::json!({
            "server": 1, "channel": "7", "expectedContext": "01".repeat(32),
            "reviewedAfter": null,
        });
        assert!(matches!(
            parse(&InvokeBody::Json(payload.clone())).unwrap().request,
            ReadRequest::ReviewedPosts { cursor: None }
        ));
        let width = NativeTextJoinedReviewedPage::CURSOR_BYTES;
        assert_eq!(width, 219, "the frontend must use the same opaque width");
        payload["reviewedAfter"] = "ab".repeat(width).into();
        assert!(matches!(
            parse(&InvokeBody::Json(payload.clone())).unwrap().request,
            ReadRequest::ReviewedPosts { cursor: Some(raw) } if raw == [0xab; 219]
        ));
        for (field, value) in [
            ("reviewedAfter", "ab".repeat(width - 1).into()),
            ("reviewedAfter", "AB".repeat(width).into()),
            ("archiveAfter", serde_json::Value::Null),
            ("limit", 2.into()),
        ] {
            let mut invalid = payload.clone();
            invalid[field] = value;
            assert!(parse(&InvokeBody::Json(invalid)).is_err());
        }
    }

    #[test]
    fn history_cursor_is_lossless_canonical_and_bounded() {
        assert_eq!(decimal("18446744073709551615"), Ok(u64::MAX));
        for bad in ["", "01", "-1", "+1", "18446744073709551616"] {
            assert!(decimal(bad).is_err());
        }
    }
    #[test]
    fn history_empty_channel_page_still_advances_context_cursor() {
        let key = catcoms_crypto::DeviceKeypair::from_seed(&[7; 32]);
        let action = SignedAction::sign(
            &key,
            catcoms_replication::chat::ActionSpec {
                realm: catcoms_replication::chat::Realm::new(b"history-context", 2).unwrap(),
                basis: catcoms_replication::chat::BasisId::from_bytes([4; 32]),
                grant: catcoms_replication::chat::GrantId::from_bytes([5; 32]),
                nonce: [3; 16],
                presented_ms: u64::MAX,
                parents: vec![],
                body: Body::Create {
                    text: "another channel".into(),
                    reply_to: None,
                },
            },
        )
        .unwrap();
        let page = channel_page(
            vec![record(&action, 0, NativeTextMemberHistoryStatus::Submitted)],
            1,
            3,
            1,
        );
        let json: serde_json::Value =
            serde_json::from_str(&encode(&page, SERIALIZED_LIMIT).unwrap()).unwrap();
        assert!(json["items"].as_array().unwrap().is_empty());
        assert_eq!(json["next"], "1");
        assert_eq!(json["end_exclusive"], "3");
        let page = channel_page(
            vec![record(&action, 0, NativeTextMemberHistoryStatus::Held)],
            1,
            3,
            2,
        );
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].status, "held");
    }
    #[test]
    fn history_serializer_handles_eight_maximum_escaped_texts_without_copying_them() {
        let text = "\0".repeat(catcoms_replication::chat::MAX_TEXT_BYTES);
        let items = (0..8)
            .map(|i| Record {
                ordinal: i.to_string(),
                action: "f".repeat(64),
                signer: "e".repeat(64),
                channel: u128::MAX.to_string(),
                presented_ms: u64::MAX.to_string(),
                status: "pending",
                body: BodyData::Create {
                    text: &text,
                    reply_to: Some("d".repeat(64)),
                },
            })
            .collect();
        let page = Page {
            backend: "text-v2",
            scope: "own-saved-originals",
            next: "8".into(),
            end_exclusive: "8".into(),
            items,
        };
        let encoded = encode(&page, SERIALIZED_LIMIT).unwrap();
        assert!(encoded.len() > 3 * 1024 * 1024);
        assert!(encode(&page, encoded.len() - 1).is_err());
        assert_eq!(encode(&page, encoded.len()).unwrap(), encoded);
        assert!(encode(&page, SERIALIZED_LIMIT + 1).is_err());
    }
}
