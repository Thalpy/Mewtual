//! An explicit read-only viewer for an authenticated departed vault. The
//! normal native vault slot, source controller and server table stay empty.
use super::*;
use catcoms_app::store::{
    NativeTextDepartedArchive, NativeTextFounderAudit, NativeTextHistoryResponseCredit,
    NativeTextJoinedStorage, NativeUiInvocationMetadata,
};
use catcoms_replication::chat::ActionId;
use tauri::ipc::InvokeResponseBody;

pub(super) const COMMANDS: &[&str] = &["open_departed_chat_archive", "get_departed_chat_history"];
const BUSY: &str = "Saved chat history is busy. Try again.";
const UNAVAILABLE: &str = "Could not open saved chat history.";

#[derive(Default)]
pub(super) struct Slot {
    state: StdMutex<SlotState>,
    retirement: tokio::sync::Mutex<()>,
    #[cfg(test)]
    pub(super) before_retired_drop: StdMutex<Option<Arc<tests::AdmissionBarrier>>>,
}

#[derive(Default)]
struct SlotState {
    viewer: Option<Arc<Viewer>>,
    work: Option<(u64, Arc<boot_lifetime::Control>)>,
}

struct Viewer {
    archive: NativeTextDepartedArchive,
    revoked: tokio::sync::watch::Sender<bool>,
    generation: u64,
    _payment: NativeUiInvocationMetadata,
}

impl Slot {
    pub(super) async fn retire_before(&self, cutoff: Option<u64>) {
        // Concurrent Locks and whole close must join the same retirement even
        // when an idle viewer has been taken out of the slot but still owns keys.
        // A file worker or IPC reply never needs this retirement mutex.
        let retirement = self.retirement.lock().await;
        let (retired, work) = {
            let mut slot = self.state.lock().unwrap_or_else(|err| err.into_inner());
            let retired = if slot
                .viewer
                .as_ref()
                .is_some_and(|viewer| cutoff.is_none_or(|limit| viewer.generation < limit))
            {
                slot.viewer.take()
            } else {
                None
            };
            let work = slot
                .work
                .as_ref()
                .filter(|(generation, _)| cutoff.is_none_or(|limit| *generation < limit))
                .map(|(_, work)| {
                    work.close();
                    work.clone()
                });
            (retired, work)
        };
        if let Some(viewer) = retired {
            viewer.revoked.send_replace(true);
            #[cfg(test)]
            {
                let edge = self.before_retired_drop.lock().unwrap().clone();
                if let Some(edge) = edge {
                    edge.wait_once().await;
                }
            }
            drop(viewer);
        }
        drop(retirement);
        if let Some(work) = work {
            work.wait().await;
        }
    }

    fn enter(&self, state: &AppState, generation: u64) -> Result<FileWork, &'static str> {
        let boot = state.native_text.sources.boot.enter().map_err(|_| BUSY)?;
        let payment = state.native_text.ui_budget.prepare().map_err(|_| BUSY)?;
        let mut slot = self.state.try_lock().map_err(|_| BUSY)?;
        // Lock publishes its new generation independently of the UI commit
        // mutex. Recheck inside the mutex shared with its archive drain.
        if !authorized(state, generation) {
            return Err(listing::STALE);
        }
        if let Some((current, work)) = &slot.work {
            if *current == generation {
                return Ok(FileWork {
                    _boot: boot,
                    _generation: work.enter().map_err(|_| BUSY)?,
                });
            }
            if !work.is_drained_cached() {
                return Err(BUSY);
            }
        }
        let control = boot_lifetime::Control::new(payment);
        let work = control.enter().map_err(|_| BUSY)?;
        slot.work = Some((generation, control));
        Ok(FileWork {
            _boot: boot,
            _generation: work,
        })
    }

    fn belongs_to(&self, viewer: &Arc<Viewer>) -> bool {
        self.state.lock().is_ok_and(|slot| {
            slot.viewer
                .as_ref()
                .is_some_and(|original| Arc::ptr_eq(original, viewer))
        })
    }

    #[cfg(test)]
    pub(super) fn is_draining_for_test(&self, generation: u64) -> bool {
        self.state
            .lock()
            .unwrap()
            .work
            .as_ref()
            .is_some_and(|(active, work)| {
                *active == generation && work.is_closed_cached() && !work.is_drained_cached()
            })
    }
}

struct FileWork {
    _boot: boot_lifetime::End,
    _generation: boot_lifetime::End,
}

fn authorized(state: &AppState, generation: u64) -> bool {
    state.ui_session_generation.load(Ordering::SeqCst) == generation
        && state.session_lock_requested.load(Ordering::SeqCst)
        && state.native_text.preludes.is_idle_cached()
        && !state.native_text.sources.is_closing_cached()
}

pub(super) fn handles(command: &str) -> bool {
    COMMANDS.contains(&command)
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(listing::STALE);
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let state = app.state::<AppState>();
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if !authorized(&state, generation) {
        invoke.resolver.reject(listing::STALE);
        return true;
    }
    let permit = match state.native_text.inflight.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            invoke.resolver.reject(BUSY);
            return true;
        }
    };
    if invoke.message.command() == COMMANDS[0] {
        let secret = match arguments(invoke.message.payload(), generation) {
            Ok(secret) => secret,
            Err(error) => {
                invoke.resolver.reject(error);
                return true;
            }
        };
        #[cfg(test)]
        let directory = state.native_text.directory.clone();
        #[cfg(not(test))]
        let directory: Option<PathBuf> = None;
        let directory = directory
            .map(Ok)
            .unwrap_or_else(|| app.path().app_data_dir().map(|dir| dir.join("vault")));
        let Ok(directory) = directory else {
            invoke.resolver.reject(UNAVAILABLE);
            return true;
        };
        let resolver = invoke.resolver;
        drop(invoke.message);
        drop(state);
        spawn(Box::pin(async move {
            let _permit = permit;
            let state = app.state::<AppState>();
            let result = open(&state, generation, secret, directory).await;
            let _commit = state.ui_session_commit.lock().await;
            match &result {
                Ok(opened)
                    if authorized(&state, generation)
                        && state.native_text.archive.belongs_to(&opened.viewer) =>
                {
                    resolver.resolve(serde_json::json!({
                        "generation": generation.to_string(),
                        "canAudit": opened.viewer.archive.can_audit(),
                    }))
                }
                Ok(_) => resolver.reject(listing::STALE),
                Err(error) => resolver.reject(*error),
            };
        }));
        return true;
    }

    let query = match query(invoke.message.payload(), generation) {
        Ok(query) => query,
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    let original = state
        .native_text
        .archive
        .state
        .try_lock()
        .ok()
        .and_then(|slot| {
            slot.viewer
                .as_ref()
                .filter(|viewer| viewer.generation == generation)
                .map(Arc::downgrade)
        });
    let Some(original) = original else {
        invoke.resolver.reject(listing::STALE);
        return true;
    };
    let payment = match state.native_text.history_budget.prepare() {
        Ok(payment) => payment,
        Err(_) => {
            invoke.resolver.reject(BUSY);
            return true;
        }
    };
    let resolver = invoke.resolver;
    drop(invoke.message);
    drop(state);
    spawn(Box::pin(async move {
        let _permit = permit;
        let state = app.state::<AppState>();
        let mut result = read(&state, generation, original, query, payment).await;
        #[cfg(test)]
        if result.is_ok() {
            let edge = state
                .native_text
                .archive_before_reply
                .lock()
                .unwrap()
                .clone();
            if let Some(edge) = edge {
                edge.wait_once().await;
            }
        }
        let _commit = state.ui_session_commit.lock().await;
        match result.as_mut() {
            Ok(reply)
                if authorized(&state, generation)
                    && state.native_text.archive.belongs_to(&reply.opened.viewer)
                    && reply.page.is_current_cached() =>
            {
                resolver.resolve(InvokeResponseBody::Json(
                    reply.body.take().expect("original archive reply"),
                ))
            }
            Ok(_) => resolver.reject(listing::STALE),
            Err(error) => resolver.reject(*error),
        };
    }));
    true
}

struct Opened {
    viewer: Arc<Viewer>,
    // A queued or returned blocking job must release the original files first.
    _end: FileWork,
}

async fn open(
    state: &AppState,
    generation: u64,
    secret: Zeroizing<Vec<u8>>,
    directory: PathBuf,
) -> Result<Opened, &'static str> {
    let _mount = state.vault_mount.lock().await;
    if !authorized(state, generation) || state.store.lock().await.is_some() {
        return Err(listing::STALE);
    }
    let payment = state.native_text.ui_budget.prepare().map_err(|_| BUSY)?;
    let end = state.native_text.archive.enter(state, generation)?;
    let opened = tauri::async_runtime::spawn_blocking(move || {
        let archive = NativeTextJoinedStorage::open_departed_archive(
            &directory,
            &secret,
            &mut OsCryptoRng,
            boot::current_policy().map_err(|_| UNAVAILABLE)?,
        )
        .map_err(|_| UNAVAILABLE)?;
        Ok::<_, &'static str>(Opened {
            viewer: Arc::new(Viewer {
                archive,
                revoked: tokio::sync::watch::channel(false).0,
                generation,
                _payment: payment,
            }),
            _end: end,
        })
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    #[cfg(test)]
    {
        let edge = state
            .native_text
            .archive_before_install
            .lock()
            .unwrap()
            .clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    {
        let _commit = state.ui_session_commit.lock().await;
        if state.store.lock().await.is_some() {
            return Err(listing::STALE);
        }
        let mut slot = state
            .native_text
            .archive
            .state
            .try_lock()
            .map_err(|_| BUSY)?;
        // Retirement can pass an empty slot while the blocking open holds
        // keys. The final check and insertion must share its slot mutex.
        if !authorized(state, generation)
            || !slot
                .work
                .as_ref()
                .is_some_and(|(active, work)| *active == generation && !work.is_closed_cached())
        {
            return Err(listing::STALE);
        }
        if slot.viewer.is_some() {
            return Err(BUSY);
        }
        slot.viewer = Some(opened.viewer.clone());
    }
    Ok(opened)
}

struct Query {
    target: Option<ActionId>,
    after: Option<ActionId>,
}

fn query(body: &InvokeBody, generation: u64) -> Result<Query, &'static str> {
    let InvokeBody::Json(body) = body else {
        return Err(UNAVAILABLE);
    };
    if body
        .get("expectedUiGeneration")
        .and_then(|value| value.as_str())
        .and_then(|value| parse_unlock_generation(value).ok())
        != Some(generation)
    {
        return Err(listing::STALE);
    }
    let action = |name| match body.get(name) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(value)) if value.len() == 64 => {
            let mut id = [0; 32];
            hex::decode_to_slice(value, &mut id).map_err(|_| UNAVAILABLE)?;
            Ok(Some(ActionId::from_bytes(id)))
        }
        _ => Err(UNAVAILABLE),
    };
    Ok(Query {
        target: action("target")?,
        after: action("after")?,
    })
}

struct ReadReply {
    page: NativeTextFounderAudit,
    body: Option<String>,
    opened: Opened,
    _payment: NativeTextHistoryResponseCredit,
}

async fn read(
    state: &AppState,
    generation: u64,
    original: std::sync::Weak<Viewer>,
    query: Query,
    payment: NativeTextHistoryResponseCredit,
) -> Result<ReadReply, &'static str> {
    if !authorized(state, generation) {
        return Err(listing::STALE);
    }
    let end = state.native_text.archive.enter(state, generation)?;
    let opened = Opened {
        viewer: original.upgrade().ok_or(listing::STALE)?,
        _end: end,
    };
    if !state.native_text.archive.belongs_to(&opened.viewer) {
        return Err(listing::STALE);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let opened = opened; // Move the entire file owner plus its End.
        let caller = RequestCancellation::new(opened.viewer.revoked.subscribe(), None);
        let page = opened
            .viewer
            .archive
            .read_founder_history(query.target, query.after, 8, &caller)
            .map_err(|_| UNAVAILABLE)?;
        let body = history::serialize_audit(&page, query.target).map_err(|_| UNAVAILABLE)?;
        Ok(ReadReply {
            page,
            body: Some(body),
            opened,
            _payment: payment,
        })
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}
