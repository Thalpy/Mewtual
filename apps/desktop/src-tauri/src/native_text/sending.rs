//! Native ordinary actions retain the exact original from signing through actual
//! encrypted local IO. The local receipt precedes any joined outbox attempt.
use super::*;
use catcoms_app::store::{
    MemberSaveJobReport, MemberSaveNativeAdmission, NativeTextJoinedMemberFinalPreparation,
    NativeTextJoinedMemberSaveJob, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberFinalPreparation,
    NativeTextMemberPreparation, NativeTextMemberSaveJob, NativeUiInvocationMetadata,
    V2MemberSaveOutcome, V2MemberSaveRefusal, V2MemberSignRequest,
};
use catcoms_replication::chat::{ActionId, Body};
use std::borrow::Cow;
use tauri::ipc::InvokeResponseBody;
use tokio::sync::OwnedMutexGuard;

type FounderPreparation = NativeTextMemberPreparation<catcoms_net::MeshService, OsCryptoRng>;
type FounderFinal = NativeTextMemberFinalPreparation<catcoms_net::MeshService, OsCryptoRng>;
type FounderJob = NativeTextMemberSaveJob<catcoms_net::MeshService, OsCryptoRng>;

enum Preparation {
    Founder(FounderPreparation),
    Joined(
        NativeTextJoinedSelectionPreparation<OsCryptoRng>,
        NativeTextJoinedRowSelection,
    ),
}

// Both input and outcome slots are created before the critical section.
// Keep the variant transitions allocation-free under the commit and table
// guards. The existing Attempt bound covers FinalPreparation. Admitted holds
// either a SaveJob or the original refused work until those guards are gone.
#[expect(
    clippy::large_enum_variant,
    reason = "the preparation fits the bounded Attempt below"
)]
enum FinalPreparation {
    Founder(FounderFinal),
    Joined(Option<NativeTextJoinedMemberFinalPreparation<OsCryptoRng>>),
}

#[expect(
    clippy::large_enum_variant,
    reason = "do not allocate after admitting the original save"
)]
enum SaveJob {
    Founder(FounderJob),
    Joined(NativeTextJoinedMemberSaveJob<OsCryptoRng>),
}

impl SaveJob {
    fn run(self) -> MemberSaveJobReport {
        match self {
            Self::Founder(job) => job.run(),
            Self::Joined(job) => job.run(),
        }
    }
}
pub(super) const BUSY: &str = "Chat is busy. Retry with the same message.";
// Exact, non-sensitive refusals recognized by native-text-driver.ts. These
// describe local admission only. Saving does not require a peer connection.
const PRESSURE: &str = "The local outbox has reached a storage or queue limit.";
const UNAVAILABLE: &str = "The local chat store is unavailable.";
const STALE: &str = "The chat session changed. Retry with the same message.";
const TEXT_LIMIT: usize = 8 * 1024;
const SEND_CREDITS: usize = 8;
/// How long a whole send command waits out other local work, from its first
/// step to its final receipt. Past this the composer is told BUSY and repeats
/// the same token after its own backoff.
const CONTENTION_WINDOW_MS: u64 = 2_000;
/// The pause between two tries doubles between these. A lock is usually free
/// within the first one, but one that is not can take the whole window, and
/// every try prepares this message again. Receiving waits out the same locks
/// with the same pauses.
pub(super) const CONTENTION_PAUSE: Duration = Duration::from_millis(25);
pub(super) const CONTENTION_PAUSE_LONGEST: Duration = Duration::from_millis(250);

struct Payment {
    _permit: OwnedSemaphorePermit,
    _credits: Vec<NativeUiInvocationMetadata>,
}
struct Intent {
    server: u64,
    channel: u128,
    token: [u8; 32],
    context: [u8; 32],
    body: Body,
    parent: Option<ActionId>,
}
struct Invocation {
    generation: u64,
    target: Arc<NativeTextVaultAuthenticationCheck>,
    selection: server_table::NativeSelection,
    instance: u64,
    scope: RequestCancellation,
    persist: Arc<Mutex<()>>,
    member_work: Arc<server_table::NativeMemberWork>,
    intent: Intent,
    payment: Arc<Payment>, // LAST through every blocking worker/result
}
#[derive(Clone, Copy)]
enum Kind {
    Create,
    Edit,
    Delete,
}

fn parse(payload: &InvokeBody, kind: Kind) -> Result<Intent, &'static str> {
    let InvokeBody::Json(value) = payload else {
        return Err("Invalid message request.");
    };
    let object = value.as_object().ok_or("Invalid message request.")?;
    let specific: &[&str] = match kind {
        Kind::Create => &["text", "replyTo"],
        Kind::Edit => &["text", "messageId", "expectedRevision"],
        Kind::Delete => &["messageId", "expectedRevision"],
    };
    if object.len() > 8
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "server" | "channel" | "retryToken" | "expectedContext" | "trace"
            ) && !specific.contains(&key.as_str())
        })
    {
        return Err("Invalid message request.");
    }
    let field = |key: &str, max| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| s.len() <= max)
            .ok_or("Invalid message request.")
    };
    let server = object
        .get("server")
        .and_then(serde_json::Value::as_u64)
        .ok_or("Invalid server.")?;
    let channel = field("channel", 39)?
        .parse()
        .map_err(|_| "Invalid channel.")?;
    let text = || {
        let text = field("text", TEXT_LIMIT)?;
        if text.is_empty() {
            return Err("Enter a message.");
        }
        Ok(text.to_owned())
    };
    let decode = |value: &str| {
        if value.len() != 64 {
            return Err("Keep the original message token and chat context.");
        }
        let mut bytes = [0; 32];
        hex::decode_to_slice(value, &mut bytes)
            .map_err(|_| "Invalid message token or chat context.")?;
        if bytes == [0; 32] {
            return Err("Invalid message token or chat context.");
        }
        Ok(bytes)
    };
    let token = decode(field("retryToken", 64)?)?;
    let context = decode(field("expectedContext", 64)?)?;
    let decode_action = |value: &str| {
        decode(value)
            .map(ActionId::from_bytes)
            .map_err(|_| "Invalid message action.")
    };
    if object
        .get("trace")
        .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| s.len() > 128))
    {
        return Err("Invalid message request.");
    }
    let (body, parent) = match kind {
        Kind::Create => {
            let reply_to = match object.get("replyTo") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(value)) if value.is_empty() => None,
                Some(serde_json::Value::String(value)) => Some(decode_action(value)?),
                _ => return Err("Invalid reply target."),
            };
            (
                Body::Create {
                    text: text()?,
                    reply_to,
                },
                reply_to,
            )
        }
        Kind::Edit | Kind::Delete => {
            let create = decode_action(field("messageId", 64)?)?;
            let revision = decode_action(field("expectedRevision", 64)?)?;
            let body = match kind {
                Kind::Edit => Body::Edit {
                    create,
                    text: text()?,
                },
                _ => Body::Delete { create },
            };
            (body, Some(revision))
        }
    };
    Ok(Intent {
        server,
        channel,
        token,
        context,
        body,
        parent,
    })
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    let kind = match invoke.message.command() {
        "send_message" => Kind::Create,
        "edit_message" => Kind::Edit,
        "delete_message" => Kind::Delete,
        _ => return false,
    };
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
    let captured = (|| {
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
        let first = state.native_text.ui_budget.prepare().map_err(|_| BUSY)?;
        let mut credits = Vec::with_capacity(SEND_CREDITS);
        credits.push(first);
        for _ in 1..SEND_CREDITS {
            credits.push(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
        }
        let payment = Arc::new(Payment {
            _permit: permit,
            _credits: credits,
        });
        let intent = parse(invoke.message.payload(), kind)?;
        let account = keep_session::current(&state, generation).ok_or(STALE)?;
        let (selection, instance, scope, member_work) = {
            // BEFORE scheduling: delayed work cannot select a replacement row.
            let table = state.servers.try_lock().map_err(|_| BUSY)?;
            let row = table.native(&intent.server).ok_or(STALE)?;
            let data = row.data();
            if data.request != intent.context
                || data.channel != intent.channel
                || !data.target.same_original(&target)
            {
                return Err(STALE);
            }
            (
                data.selection.clone(),
                data.instance,
                row.scope(account).ok_or(STALE)?,
                data.member_work.clone(),
            )
        };
        // This helper takes a mutex and may allocate. Never call it after final
        // Source preparation or while constructing the actual commit edge.
        let persist = persist_lock_for(&state, intent.server);
        Ok(Invocation {
            generation,
            target,
            selection,
            instance,
            scope,
            persist,
            member_work,
            intent,
            payment,
        })
    })();
    let captured = match captured {
        Ok(value) => value,
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    let resolver = invoke.resolver;
    drop(invoke.message);
    spawn(Box::pin(async move {
        let state = app.state::<AppState>();
        let result = execute(&state, &captured).await;
        #[cfg(test)]
        {
            let edge = state.native_text.text_reply_edge.lock().unwrap().clone();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let wake = {
            let _commit = state.ui_session_commit.lock().await;
            // A parked original can stay live after the Store/table has been
            // replaced. Reprove the installed objects through the resolver.
            let store = state.store.lock().await;
            let table = state.servers.lock().await;
            let original_mount = store
                .as_ref()
                .and_then(MountedVault::as_text_v2)
                .is_some_and(|vault| captured.target.is_for_original_vault(vault));
            let original_row = table.native(&captured.intent.server).filter(|row| {
                row.matches(&captured.selection, captured.instance, &captured.target)
                    && row.data().request == captured.intent.context
                    && row.data().channel == captured.intent.channel
            });
            if state.ui_session_generation.load(Ordering::SeqCst) != captured.generation
                || ui_session_closed(&state)
                || !captured.target.is_live_cached()
                || captured.scope.is_cancelled()
                || state.native_text.sources.is_closing_cached()
                || !original_mount
                || original_row.is_none()
            {
                resolver.reject(STALE);
                None
            } else {
                match result {
                    Ok(reply) => {
                        resolver.resolve(InvokeResponseBody::Json(reply.body));
                        original_row
                            .filter(|_| reply.wake_publisher)
                            .map(|row| row.data().member_work.clone())
                    }
                    Err(error) => {
                        resolver.reject(error);
                        None
                    }
                }
            }
        };
        if let Some(work) = wake {
            work.publication_wake.notify_one();
        }
    }));
    true
}

/// Why one try of a send step ended without a result.
#[derive(Debug, PartialEq, Eq)]
enum SendRefusal {
    /// Another try may pass, and nothing was admitted. If the window closes
    /// first the composer is told BUSY, whatever was in the way. It repeats
    /// this message only for a text it recognises.
    Again,
    /// The answer for the composer. Another try cannot change it. A fixed text
    /// stays borrowed, because `admit` refuses while it holds the UI guards.
    Stopped(Cow<'static, str>),
}

impl From<V2MemberSaveRefusal> for SendRefusal {
    fn from(reason: V2MemberSaveRefusal) -> Self {
        match reason {
            V2MemberSaveRefusal::Busy => Self::Again,
            // `Retained` names another message that is sealed but not saved.
            // Only a repeat of that message can finish it, and it needs the one
            // command permit that this send holds. So the composer is told BUSY
            // at once, which lets the older message go first.
            _ => Self::Stopped(refusal(reason).into()),
        }
    }
}

/// Whether a capture helper only met another command for a moment.
///
/// Founding, membership and this module share those helpers, which answer in
/// plain text, so the same brief contention arrives under three texts. Each
/// caller must turn all of them into the one BUSY that its own view recognises.
pub(super) fn is_capture_busy(error: &str) -> bool {
    [BUSY, founding::BUSY, membership::BUSY].contains(&error)
}

impl SendRefusal {
    /// Read the answer of a capture helper. The composer recognises only this
    /// module's BUSY. Every other text is a real answer and passes through.
    fn from_capture(error: impl Into<String>) -> Self {
        let error = error.into();
        if is_capture_busy(&error) {
            Self::Again
        } else {
            Self::Stopped(error.into())
        }
    }
}

async fn capture(state: &AppState, invocation: &Invocation) -> Result<Preparation, SendRefusal> {
    let policy = state.native_text.sources.policy();
    let mut budget = if invocation.selection.founder().is_some() {
        Some(policy.prepare_member().map_err(|_| SendRefusal::Again)?)
    } else {
        None
    };
    let mut ui = Some(
        founding::ui_capture(state, invocation.generation, &invocation.target)
            .await
            .map_err(SendRefusal::from_capture)?,
    );
    let mut founder = None;
    let mut joined = None;
    let result = {
        let _commit = require_ui_session_generation(state, invocation.generation)
            .await
            .map_err(SendRefusal::from_capture)?;
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        (|| {
            let vault = store
                .as_ref()
                .and_then(MountedVault::as_text_v2)
                .ok_or(STALE)?;
            let row = table.native(&invocation.intent.server).ok_or(STALE)?;
            if !invocation.target.is_for_original_vault(vault)
                || invocation.scope.is_cancelled()
                || !row.matches(
                    &invocation.selection,
                    invocation.instance,
                    &invocation.target,
                )
            {
                return Err(STALE);
            }
            match &invocation.selection {
                server_table::NativeSelection::Founder(_) => {
                    state.native_text.sources.capture_member(
                        &store,
                        &mut ui,
                        &invocation.selection,
                        &mut budget,
                        &mut founder,
                    )
                }
                server_table::NativeSelection::Joined(selection) => state
                    .native_text
                    .sources
                    .capture_joined_member(&store, &mut ui, selection, &mut joined),
            }
        })()
    };
    result.map_err(SendRefusal::from_capture)?;
    match (&invocation.selection, founder, joined) {
        (server_table::NativeSelection::Founder(_), Some(original), _) => {
            Ok(Preparation::Founder(original))
        }
        (server_table::NativeSelection::Joined(row), _, Some(original)) => {
            Ok(Preparation::Joined(original, row.clone()))
        }
        _ => Err(SendRefusal::Stopped(STALE.into())),
    }
}

/// Fee/permit tail survives actual blocking execution even if the async/IPC
/// observer disappears. Root values drop/restore BEFORE this native payment.
struct Worker<T> {
    value: T,
    _payment: Arc<Payment>,
}
impl<T> Worker<T> {
    fn run<O>(self, run: impl FnOnce(T) -> O) -> O {
        run(self.value)
    }
    fn map<O>(self, map: impl FnOnce(T) -> O) -> Worker<O> {
        let value = map(self.value);
        Worker {
            value,
            _payment: self._payment,
        }
    }
}

// The spawn closure must capture ONE whole work object. Separately captured
// plaintext/scope/Worker fields have unspecified closure destruction order.
// Field order covers both an unrun queue item and unwind during real signing.
struct PrepareWork<P> {
    preparation: P,
    input: ActionInput,
    scope: RequestCancellation,
    token: [u8; 32],
    channel: u128,
    _payment: Arc<Payment>,
}
struct ActionInput {
    body: Body,
    parent: Option<ActionId>,
    #[cfg(test)]
    _notice: Option<tests::PaymentNotice>,
}
impl PrepareWork<Preparation> {
    fn run(self) -> Result<V2MemberSaveOutcome, V2MemberSaveRefusal> {
        let request = V2MemberSignRequest {
            token: self.token,
            channel: self.channel,
            body: &self.input.body,
            parents: self.input.parent.as_slice(),
            dependencies: &[],
        };
        match self.preparation {
            Preparation::Founder(original) => {
                original.finish()?.prepare_member_save(request, &self.scope)
            }
            Preparation::Joined(original, row) => {
                if original.is_capture_busy_cached() {
                    return Err(V2MemberSaveRefusal::Busy);
                }
                original.prepare_member_save(&row, request, &self.scope, &mut OsCryptoRng)
            }
        }
    }
}

/// Repeat a try that met only momentary contention, until `deadline` on
/// `clock`. A try and its queueing are never cut short, so a command can run
/// past the deadline, but no further try begins there except the one owed.
///
/// `attempt` must own its row permit and everything it prepared, so that a
/// refusal drops them all before the pause. The row then belongs to whoever is
/// queued for it. Whole-close drains counted Source work, so holding any of it
/// here would also make close wait on a sleeping send.
async fn retry_contended<T, F>(
    mut scope: RequestCancellation,
    clock: &impl Clock,
    deadline: u64,
    on_refused: impl Fn(),
    mut attempt: impl FnMut() -> F,
) -> Result<T, String>
where
    F: Future<Output = Result<T, SendRefusal>> + Send,
{
    let mut retried = false;
    let mut pause = CONTENTION_PAUSE;
    loop {
        match attempt().await {
            Ok(done) => return Ok(done),
            Err(SendRefusal::Stopped(answer)) => return Err(answer.into_owned()),
            Err(SendRefusal::Again) => {}
        }
        // A slow disk can spend the whole window on the first try. One retry
        // is always owed, or a momentary lock would still fail the send.
        let left = Duration::from_millis(deadline.saturating_sub(clock.monotonic_ms()));
        if retried && left.is_zero() {
            return Err(BUSY.into());
        }
        retried = true;
        on_refused();
        // The command keeps only its original row, action and retry token.
        // A long pause ends with the window, so that the last try is not late.
        tokio::select! {
            biased;
            _ = scope.cancelled() => return Err(STALE.into()),
            _ = clock.sleep(pause.min(left.max(CONTENTION_PAUSE))) => {},
        }
        pause = (pause * 2).min(CONTENTION_PAUSE_LONGEST);
    }
}

/// One turn on the row's local work. The blocking job of a step holds a clone,
/// so the turn also outlives a command whose observer has gone.
type RowTurn = Arc<OwnedMutexGuard<()>>;

/// Join the row's fair queue. Every try queues again, behind the work that it
/// gave way to during its pause.
async fn row_turn(invocation: &Invocation) -> Result<RowTurn, SendRefusal> {
    invocation
        .member_work
        .foreground(invocation.scope.clone())
        .await
        .map(Arc::new)
        .ok_or_else(|| SendRefusal::Stopped(STALE.into()))
}

/// Sign and preseal this request once, or find it already saved. A repeat
/// under the same token returns the same original and never signs a second.
async fn prepare(
    state: &AppState,
    invocation: &Invocation,
    turn: &RowTurn,
) -> Result<V2MemberSaveOutcome, SendRefusal> {
    let preparation = capture(state, invocation).await?;
    let work = PrepareWork {
        preparation,
        input: ActionInput {
            body: invocation.intent.body.clone(),
            parent: invocation.intent.parent,
            #[cfg(test)]
            _notice: None,
        },
        scope: invocation.scope.clone(),
        token: invocation.intent.token,
        channel: invocation.intent.channel,
        _payment: invocation.payment.clone(),
    };
    let turn = turn.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        work.run()
    })
    .await
    .map_err(|_| SendRefusal::Stopped(STALE.into()))?
    .map_err(SendRefusal::from)
}

/// Turn the presealed original into the one job that may write it.
async fn prepare_job(
    state: &AppState,
    invocation: &Invocation,
    turn: &RowTurn,
) -> Result<Worker<SaveJob>, SendRefusal> {
    let worker = Worker {
        value: capture(state, invocation).await?,
        _payment: invocation.payment.clone(),
    };
    let (turn, scope) = (turn.clone(), invocation.scope.clone());
    let token = invocation.intent.token;
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        worker.map(|value| match value {
            Preparation::Founder(original) => original
                .finish_admission(token)
                .map(FinalPreparation::Founder),
            Preparation::Joined(original, row) => {
                if original.is_capture_busy_cached() {
                    return Err(V2MemberSaveRefusal::Busy);
                }
                original
                    .finish_member_admission(row, token, &scope)
                    .map(|ready| FinalPreparation::Joined(Some(ready)))
            }
        })
    })
    .await
    .map_err(|_| SendRefusal::Stopped(STALE.into()))?;
    let ready = prepared.value?;
    #[cfg(test)]
    {
        let edge = state.native_text.send_final_edge.lock().unwrap().clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    // TRY only: preparation owns counted physical Source work. Awaiting commit
    // here would deadlock whole-close, which drains that same work.
    admit(state, invocation, ready)
}
fn refusal(reason: V2MemberSaveRefusal) -> String {
    match reason {
        // Another message's parked original clears once that message is sent
        // again. This one keeps its token and can be repeated after it.
        V2MemberSaveRefusal::Busy | V2MemberSaveRefusal::Retained { .. } => BUSY.into(),
        V2MemberSaveRefusal::Pressure => PRESSURE.into(),
        V2MemberSaveRefusal::Unavailable => UNAVAILABLE.into(),
        V2MemberSaveRefusal::Conflict => {
            "This retry belongs to a different message request.".into()
        }
        _ => format!(
            "The message was not confirmed ({reason:?}). Retry with the same message token."
        ),
    }
}

struct Custody {
    persist: Option<OwnedMutexGuard<()>>,
    commit: Option<OwnedMutexGuard<()>>,
    _payment: Arc<Payment>,
}
// FIRST actual native custody; source preparation follows it on every early
// return/unwind. Guard refusal never destroys Source work under UI commit.
struct Attempt {
    custody: Option<Box<Custody>>,
    preparation: Option<FinalPreparation>,
    _payment: Arc<Payment>,
}
struct Admitted {
    job: Option<Result<SaveJob, SaveAdmissionRefusal>>,
    _payment: Arc<Payment>,
}
#[expect(
    clippy::large_enum_variant,
    reason = "return unentered work without allocating under the table lock"
)]
enum SaveAdmissionRefusal {
    Founder(
        Box<
            catcoms_app::store::NativeTextMemberAdmissionFailure<
                catcoms_net::MeshService,
                OsCryptoRng,
            >,
        >,
    ),
    Joined {
        reason: V2MemberSaveRefusal,
        _native: MemberSaveNativeAdmission,
        _original: Option<NativeTextJoinedMemberFinalPreparation<OsCryptoRng>>,
    },
}
/// Take the final edge without waiting for any lock.
///
/// Any refusal proves that no SaveJob exists: the presealed original is still
/// in the Store's cell under this token. That is what makes another try safe.
/// Success hands the caller the only job, which must then run and must never
/// lead back to another admission.
fn admit(
    state: &AppState,
    invocation: &Invocation,
    preparation: FinalPreparation,
) -> Result<Worker<SaveJob>, SendRefusal> {
    let mut attempt = Attempt {
        custody: Some(Box::new(Custody {
            persist: None,
            commit: None,
            _payment: invocation.payment.clone(),
        })),
        preparation: Some(preparation),
        _payment: invocation.payment.clone(),
    };
    let mut admitted = Admitted {
        job: None,
        _payment: invocation.payment.clone(),
    };
    let busy = || SendRefusal::Again;
    let stale = || SendRefusal::Stopped(Cow::Borrowed(STALE));
    let result = (|| -> Result<(), SendRefusal> {
        let custody = attempt.custody.as_mut().unwrap();
        custody.persist = Some(
            invocation
                .persist
                .clone()
                .try_lock_owned()
                .map_err(|_| busy())?,
        );
        custody.commit = Some(
            state
                .ui_session_commit
                .clone()
                .try_lock_owned()
                .map_err(|_| busy())?,
        );
        let store = state.store.try_lock().map_err(|_| busy())?;
        let table = state.servers.try_lock().map_err(|_| busy())?;
        let vault = store
            .as_ref()
            .and_then(MountedVault::as_text_v2)
            .ok_or_else(stale)?;
        let row = table.native(&invocation.intent.server).ok_or_else(stale)?;
        if state.ui_session_generation.load(Ordering::SeqCst) != invocation.generation
            || ui_session_closed(state)
            || state.native_text.sources.is_closing_cached()
            || !invocation.target.is_for_original_vault(vault)
            || !row.matches(
                &invocation.selection,
                invocation.instance,
                &invocation.target,
            )
            || invocation.scope.is_cancelled()
        {
            return Err(stale());
        }
        let native = MemberSaveNativeAdmission::from_boxed_custody(
            attempt.custody.take().unwrap(),
            invocation.scope.clone(),
        );
        admitted.job = Some(
            if let Some(FinalPreparation::Joined(original)) = attempt.preparation.as_mut() {
                match NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    original,
                    &invocation.scope,
                    native,
                ) {
                    Ok(job) => Ok(SaveJob::Joined(job)),
                    Err((native, reason)) => Err(SaveAdmissionRefusal::Joined {
                        reason,
                        _native: native,
                        _original: original.take(),
                    }),
                }
            } else {
                let Some(FinalPreparation::Founder(founder)) = attempt.preparation.take() else {
                    unreachable!("checked founder final preparation")
                };
                founder
                    .try_admit(native)
                    .map(SaveJob::Founder)
                    .map_err(SaveAdmissionRefusal::Founder)
            },
        );
        Ok(())
    })(); // Store/table guards have left before either whole owning result.
    drop(attempt); // native guards BEFORE any unentered Source preparation
    result?;
    match admitted.job.take().unwrap() {
        Ok(job) => Ok(Worker {
            value: job,
            _payment: invocation.payment.clone(),
        }),
        Err(failure) => {
            let reason = match &failure {
                SaveAdmissionRefusal::Founder(original) => original.refusal(),
                SaveAdmissionRefusal::Joined { reason, .. } => *reason,
            };
            drop(failure);
            Err(match reason {
                // The row was current a moment ago under these guards, so its
                // head moved after the original was prepared. The next try
                // prepares the same original again on the new head. If the row
                // is retired meanwhile, that try's own capture stops the send.
                V2MemberSaveRefusal::Stale => SendRefusal::Again,
                reason => reason.into(),
            })
        }
    }
}
struct Reply {
    body: String,
    /// An earlier command saved the message, or nobody knows yet whether this
    /// one did, so the publisher has not been told. A confirmed save made here
    /// wakes it at once.
    wake_publisher: bool,
}

async fn execute(state: &AppState, invocation: &Invocation) -> Result<Reply, String> {
    // One deadline for the whole command. A window per phase would let a
    // contended send keep its composer waiting several times as long.
    let deadline = SystemClock
        .monotonic_ms()
        .saturating_add(CONTENTION_WINDOW_MS);
    let on_refused = || {
        #[cfg(test)]
        state.native_text.send_preparation_busy.notify_one();
    };
    // Prepare and admit form one retried step inside one row turn. The turn
    // ends before each pause, so another user of the row can move its head in
    // between, and only preparing again brings the original onto that head.
    // A refused try has started nothing. The save itself runs after this loop,
    // so one token can never save twice from here.
    let (mut outcome, admitted) = retry_contended(
        invocation.scope.clone(),
        &SystemClock,
        deadline,
        on_refused,
        || async move {
            let turn = row_turn(invocation).await?;
            let outcome = prepare(state, invocation, &turn).await?;
            if outcome != V2MemberSaveOutcome::Ready {
                return Ok((outcome, None));
            }
            let job = prepare_job(state, invocation, &turn).await?;
            Ok((outcome, Some((job, turn))))
        },
    )
    .await?;
    let wake_publisher = admitted.is_none();
    if let Some((job, turn)) = admitted {
        let token = invocation.intent.token;
        #[cfg(test)]
        let io_edge = state.native_text.send_io_edge.lock().unwrap().clone();
        let turn_during_save = turn.clone();
        let report = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn_during_save;
            #[cfg(test)]
            if let Some(edge) = io_edge {
                edge.wait_once();
            }
            job.run(|value| value.run())
        })
        .await
        .map_err(|_| STALE)?;
        if report == MemberSaveJobReport::RefusedBeforeWrite {
            return Err(
                "Chat changed before the message was saved. Retry with the same message.".into(),
            );
        }
        if report == MemberSaveJobReport::Uncertain {
            return Ok(Reply {
                body: serde_json::json!({"backend":"text-v2","disposition":"uncertain","retry_token":hex::encode(token)}).to_string(),
                // The commit may have reached the disk. If it did not, this
                // costs the publisher one short look at the outbox.
                wake_publisher: true,
            });
        }
        // The message is in the outbox now, whatever becomes of its receipt
        // below. Without this wake it could wait for the publisher's own timer.
        // The publisher still queues for the row behind this send.
        invocation.member_work.publication_wake.notify_one();
        #[cfg(test)]
        {
            let edge = state.native_text.send_receipt_edge.lock().unwrap().clone();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        // Read the exact saved receipt. The first try still has the turn that
        // saved it. A later try has given that turn up and queues for its own.
        let mut kept = Some(turn);
        outcome = retry_contended(
            invocation.scope.clone(),
            &SystemClock,
            deadline,
            on_refused,
            || {
                let kept = kept.take();
                async move {
                    let turn = match kept {
                        Some(turn) => turn,
                        None => row_turn(invocation).await?,
                    };
                    prepare(state, invocation, &turn).await
                }
            },
        )
        .await?;
    }
    match outcome {
        V2MemberSaveOutcome::Saved{action,ordinal}=>Ok(Reply {
            body: serde_json::json!({"backend":"text-v2","disposition":"saved-local",
                "message_id":hex::encode(action.as_bytes()),"ordinal":ordinal.to_string(),"retry_token":hex::encode(invocation.intent.token)}).to_string(),
            wake_publisher,
        }),
        V2MemberSaveOutcome::Ready=>Err("The message outcome is still being checked. Retry with the same message token.".into()),
    }
}

const _: () = assert!(
    std::mem::size_of::<Invocation>() + std::mem::size_of::<Attempt>() + 3 * TEXT_LIMIT + 4096
        <= SEND_CREDITS * 4096
);
// Keep the original headroom check above. During admission both slots can
// coexist until the store and table guards leave. Also bound that overlap
// against the actual metadata quote, including the boxed native custody.
const _: () = assert!(
    size_of::<Invocation>()
        + size_of::<Attempt>()
        + size_of::<Custody>()
        + size_of::<Admitted>()
        + 3 * TEXT_LIMIT
        <= SEND_CREDITS * NativeUiInvocationBudget::metadata_bytes()
);

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicUsize, Weak};

    #[test]
    fn local_save_refusals_distinguish_contention_capacity_and_unavailable_store() {
        use V2MemberSaveRefusal::*;
        assert_eq!(refusal(Busy), BUSY);
        assert_eq!(
            refusal(Pressure),
            "The local outbox has reached a storage or queue limit."
        );
        assert_eq!(refusal(Unavailable), "The local chat store is unavailable.");
        for other in [ReceiveCapacity, Failed, Incomplete, Stale] {
            assert_ne!(refusal(other), PRESSURE);
        }
    }

    #[test]
    fn capture_contention_is_retried_whichever_helper_reported_it() {
        for busy in [BUSY, founding::BUSY, membership::BUSY] {
            assert_eq!(
                SendRefusal::from_capture(busy),
                SendRefusal::Again,
                "{busy}"
            );
        }
        // A changed session or closed store is an answer. Waiting cannot help.
        for error in [STALE, UNAVAILABLE, PRESSURE] {
            assert_eq!(
                SendRefusal::from_capture(error),
                SendRefusal::Stopped(error.into())
            );
        }
        assert_eq!(
            SendRefusal::from(V2MemberSaveRefusal::Busy),
            SendRefusal::Again
        );
        // Another send's parked original cannot clear while this send holds the
        // command permit, and a store refusal does not clear by itself.
        let parked = V2MemberSaveRefusal::Retained { token: [9; 32] };
        assert_eq!(SendRefusal::from(parked), SendRefusal::Stopped(BUSY.into()));
        assert_eq!(
            SendRefusal::from(V2MemberSaveRefusal::Pressure),
            SendRefusal::Stopped(PRESSURE.into())
        );
    }

    /// The composer repeats only a send whose answer it recognises, so both
    /// cases end as BUSY. Each try prepares the message again. Waiting behind
    /// a parked message is useless, and waiting for a lock must stay cheap.
    #[test]
    fn a_contended_send_ends_busy_at_once_or_after_a_few_prepares() {
        use std::cell::Cell;
        use std::future::ready;
        use std::task::{Context, Poll, Waker};

        let mut cx = Context::from_waker(Waker::noop());
        let clock = catcoms_rt::ManualClock::new(0);
        let (_cancel, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        let prepares = Cell::new(0);
        let mut behind = std::pin::pin!(retry_contended(
            scope.clone(),
            &clock,
            CONTENTION_WINDOW_MS,
            || {},
            || {
                prepares.set(prepares.get() + 1);
                let parked = V2MemberSaveRefusal::Retained { token: [9; 32] };
                ready(Err::<(), _>(SendRefusal::from(parked)))
            },
        ));
        assert_eq!(behind.as_mut().poll(&mut cx), Poll::Ready(Err(BUSY.into())));
        assert_eq!(prepares.replace(0), 1);

        let mut send = std::pin::pin!(retry_contended(
            scope,
            &clock,
            CONTENTION_WINDOW_MS,
            || {},
            || {
                prepares.set(prepares.get() + 1);
                ready(Err::<(), _>(SendRefusal::from(V2MemberSaveRefusal::Busy)))
            },
        ));
        for elapsed in 0..CONTENTION_WINDOW_MS {
            assert!(send.as_mut().poll(&mut cx).is_pending(), "{elapsed} ms");
            clock.advance_ms(1);
        }
        // The last pause is cut short, so the answer is not late either.
        assert_eq!(send.as_mut().poll(&mut cx), Poll::Ready(Err(BUSY.into())));
        assert_eq!(prepares.get(), 12);
    }

    #[test]
    fn contended_attempts_stop_at_success_refusal_deadline_or_cancellation() {
        use catcoms_rt::ManualClock;
        use std::cell::Cell;
        use std::future::ready;
        use std::task::{Context, Poll, Waker};

        let mut cx = Context::from_waker(Waker::noop());
        let clock = ManualClock::new(0);
        let (cancel, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        let busy = || SendRefusal::Again;
        let attempts = Cell::new(0);
        let count = || {
            attempts.set(attempts.get() + 1);
            attempts.get()
        };

        // Success ends the loop. For admission, another pass is a second job.
        let mut saved = std::pin::pin!(retry_contended(
            scope.clone(),
            &clock,
            60_000,
            || {},
            || ready(if count() < 3 { Err(busy()) } else { Ok(7) }),
        ));
        assert!(saved.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(24);
        assert!(saved.as_mut().poll(&mut cx).is_pending());
        assert_eq!(attempts.get(), 1, "the pause has not ended");
        clock.advance_ms(1);
        assert!(saved.as_mut().poll(&mut cx).is_pending());
        // The second pause is twice as long as the first.
        clock.advance_ms(49);
        assert!(saved.as_mut().poll(&mut cx).is_pending());
        assert_eq!(attempts.get(), 2);
        clock.advance_ms(1);
        assert_eq!(saved.as_mut().poll(&mut cx), Poll::Ready(Ok(7)));
        assert_eq!(attempts.replace(0), 3);

        // Even a spent window owes one retry, then reports the exact text the
        // composer recognises. The deadline is absolute, so a later phase of
        // the same command gets no window of its own.
        let mut spent = std::pin::pin!(retry_contended(
            scope.clone(),
            &clock,
            clock.monotonic_ms(),
            || {},
            || {
                count();
                ready(Err::<(), _>(busy()))
            },
        ));
        assert!(spent.as_mut().poll(&mut cx).is_pending());
        clock.advance_ms(25);
        assert_eq!(spent.as_mut().poll(&mut cx), Poll::Ready(Err(BUSY.into())));
        assert_eq!(attempts.replace(0), 2);

        let mut refused = std::pin::pin!(retry_contended(
            scope.clone(),
            &clock,
            u64::MAX,
            || {},
            || {
                count();
                ready(Err::<(), _>(SendRefusal::from(
                    V2MemberSaveRefusal::Pressure,
                )))
            },
        ));
        assert_eq!(
            refused.as_mut().poll(&mut cx),
            Poll::Ready(Err(PRESSURE.into()))
        );
        assert_eq!(attempts.replace(0), 1);

        // Locking the vault ends the wait without another pass, even when the
        // pause ended at the same moment.
        let mut cancelled = std::pin::pin!(retry_contended(
            scope,
            &clock,
            u64::MAX,
            || {},
            || {
                count();
                ready(Err::<(), _>(busy()))
            },
        ));
        assert!(cancelled.as_mut().poll(&mut cx).is_pending());
        cancel.send_replace(true);
        clock.advance_ms(25);
        assert_eq!(
            cancelled.as_mut().poll(&mut cx),
            Poll::Ready(Err(STALE.into()))
        );
        assert_eq!(attempts.get(), 1);
    }

    /// The row belongs to its other users while a contended send pauses, and
    /// the next try waits its turn behind them.
    #[test]
    fn contended_send_gives_the_row_to_others_during_its_pause() {
        use std::task::{Context, Poll, Waker};

        let mut cx = Context::from_waker(Waker::noop());
        let clock = catcoms_rt::ManualClock::new(0);
        let work = server_table::NativeMemberWork::new();
        let (_cancel, signal) = watch::channel(false);
        let scope = RequestCancellation::new(signal, None);
        let tries = AtomicUsize::new(0);
        let (work, tries, permit_scope) = (&work, &tries, &scope);
        let mut send = std::pin::pin!(retry_contended(
            scope.clone(),
            &clock,
            2_000,
            || {},
            || async move {
                let _turn = work
                    .foreground(permit_scope.clone())
                    .await
                    .ok_or_else(|| SendRefusal::Stopped(STALE.into()))?;
                if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                    return Err(SendRefusal::Again);
                }
                Ok(())
            },
        ));
        assert!(send.as_mut().poll(&mut cx).is_pending());
        let reader = work
            .try_background()
            .expect("the pause leaves the row to its other users");
        clock.advance_ms(25);
        assert!(
            send.as_mut().poll(&mut cx).is_pending(),
            "the next try queues behind the reader"
        );
        assert_eq!(tries.load(Ordering::SeqCst), 1);
        drop(reader);
        assert_eq!(send.as_mut().poll(&mut cx), Poll::Ready(Ok(())));
        assert_eq!(tries.load(Ordering::SeqCst), 2);
    }

    pub(super) struct PaymentNotice {
        payment: Weak<Payment>,
        observed: Arc<AtomicUsize>,
        covered: Arc<AtomicBool>,
    }
    impl Drop for PaymentNotice {
        fn drop(&mut self) {
            if self.payment.upgrade().is_none() {
                self.covered.store(false, Ordering::SeqCst);
            }
            self.observed.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn payment() -> Arc<Payment> {
        let budget = NativeUiInvocationBudget::new(
            catcoms_app::store::CriticalCatalogReadPool::new(
                NativeUiInvocationBudget::required_capacity(),
            )
            .unwrap(),
        )
        .unwrap();
        Arc::new(Payment {
            _permit: Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap(),
            _credits: vec![budget.prepare().unwrap()],
        })
    }
    #[test]
    fn native_text_prepare_work_unrun_and_unwind_keep_real_input_payment_last() {
        // This checks the ACTUAL work wrapper/closure ownership, not native
        // authentication. The separate router cases execute genuine signing.
        for unwind in [false, true] {
            let payment = payment();
            let weak = Arc::downgrade(&payment);
            let observed = Arc::new(AtomicUsize::new(0));
            let covered = Arc::new(AtomicBool::new(true));
            let notice = || PaymentNotice {
                payment: weak.clone(),
                observed: observed.clone(),
                covered: covered.clone(),
            };
            let (_sender, signal) = watch::channel(false);
            let work = PrepareWork {
                preparation: notice(),
                input: ActionInput {
                    body: Body::Create {
                        text: "paid plaintext".into(),
                        reply_to: None,
                    },
                    parent: None,
                    _notice: Some(notice()),
                },
                scope: RequestCancellation::new(signal, None),
                token: [1; 32],
                channel: 7,
                _payment: payment,
            };
            if unwind {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let _work = work;
                    panic!("actual work-wrapper unwind");
                }));
                assert!(result.is_err());
            } else {
                drop(move || drop(work)); // actual unrun whole-object capture
            }
            assert_eq!(observed.load(Ordering::SeqCst), 2);
            assert!(
                covered.load(Ordering::SeqCst),
                "native data outlived its actual payment"
            );
            assert!(weak.upgrade().is_none());
        }
    }
    #[test]
    fn native_text_worker_map_keeps_payment_through_queued_and_returned_owners() {
        for run in [false, true] {
            let payment = payment();
            let weak = Arc::downgrade(&payment);
            let observed = Arc::new(AtomicUsize::new(0));
            let covered = Arc::new(AtomicBool::new(true));
            let worker = Worker {
                value: PaymentNotice {
                    payment: weak.clone(),
                    observed: observed.clone(),
                    covered: covered.clone(),
                },
                _payment: payment,
            };
            let queued = move || worker.map(|value| value);
            if run {
                drop(queued());
            } else {
                drop(queued);
            }
            assert_eq!(observed.load(Ordering::SeqCst), 1);
            assert!(
                covered.load(Ordering::SeqCst),
                "native data outlived its actual payment"
            );
            assert!(weak.upgrade().is_none());
        }
    }
    #[test]
    fn native_text_send_parser_requires_exact_token_context_and_bounded_reply() {
        let base = serde_json::json!({"server":1,"channel":"7","text":"hello","replyTo":null,
            "retryToken":"01".repeat(32),"expectedContext":"02".repeat(32)});
        let accepted = parse(&InvokeBody::Json(base.clone()), Kind::Create).unwrap();
        assert_eq!(accepted.token, [1; 32]);
        assert_eq!(accepted.context, [2; 32]);
        assert!(accepted.parent.is_none());
        let mut reply = base.clone();
        reply["replyTo"] = serde_json::json!("03".repeat(32));
        assert_eq!(
            parse(&InvokeBody::Json(reply), Kind::Create)
                .unwrap()
                .parent,
            Some(ActionId::from_bytes([3; 32])),
        );
        for (key, value) in [
            ("retryToken", serde_json::json!("01".repeat(16))),
            ("expectedContext", serde_json::json!("00".repeat(32))),
            ("channel", serde_json::json!("x")),
            ("text", serde_json::json!("x".repeat(TEXT_LIMIT + 1))),
            ("text", serde_json::json!("")),
            ("replyTo", serde_json::json!("00".repeat(32))),
            ("replyTo", serde_json::json!("01".repeat(33))),
            ("replyTo", serde_json::json!([1])),
            ("trace", serde_json::json!("x".repeat(129))),
            ("protocol", serde_json::json!("legacy")),
        ] {
            let mut changed = base.clone();
            changed[key] = value;
            assert!(
                parse(&InvokeBody::Json(changed), Kind::Create).is_err(),
                "{key}"
            );
        }
        let mut edit = base;
        edit.as_object_mut().unwrap().remove("replyTo");
        edit["messageId"] = serde_json::json!("04".repeat(32));
        edit["expectedRevision"] = serde_json::json!("05".repeat(32));
        let parsed = parse(&InvokeBody::Json(edit.clone()), Kind::Edit).unwrap();
        assert!(
            matches!(parsed.body, Body::Edit { create, .. } if create == ActionId::from_bytes([4; 32]))
        );
        assert_eq!(parsed.parent, Some(ActionId::from_bytes([5; 32])));
        assert!(parse(&InvokeBody::Json(edit.clone()), Kind::Delete).is_err());
        edit.as_object_mut().unwrap().remove("text");
        assert!(matches!(
            parse(&InvokeBody::Json(edit.clone()), Kind::Delete)
                .unwrap()
                .body,
            Body::Delete { .. }
        ));
        edit.as_object_mut().unwrap().remove("expectedRevision");
        assert!(parse(&InvokeBody::Json(edit), Kind::Delete).is_err());
    }
}
