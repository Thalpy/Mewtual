//! Native custody for a local Chat V2 departure. A lock can revoke a caller
//! before admission, then waits for any admitted departure to finish.
use super::*;
use catcoms_app::store::{
    NativeTextLocalDepartureCapture, NativeTextPreparedLocalDeparture, NativeUiInvocationMetadata,
};

pub(super) const COMMANDS: &[&str] = &["leave_native_chat_server"];
pub(super) const COMMAND: &str = COMMANDS[0];
pub(super) const BUSY: &str = "Leaving this conversation is already in progress.";
const FAILED: &str =
    "Could not verify that this conversation was closed. Reopen the vault to check.";
const REFUSED: &str = "This conversation could not be closed. Its history is still on this device.";
pub(super) const MAX_OBSERVERS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Pending,
    NotStarted,
    Busy,
    Durable,
    Uncertain,
}

pub(super) struct Lane {
    state: StdMutex<LaneState>,
    observers: Arc<Semaphore>,
}

impl Default for Lane {
    fn default() -> Self {
        Self {
            state: StdMutex::default(),
            observers: Arc::new(Semaphore::new(MAX_OBSERVERS)),
        }
    }
}

#[derive(Default)]
struct LaneState {
    closing: bool,
    active: Option<Arc<Call>>,
}

struct Call {
    generation: u64,
    server: u64,
    context: [u8; 32],
    target: Arc<NativeTextVaultAuthenticationCheck>,
    outcome: tokio::sync::watch::Sender<Outcome>,
    _credit: NativeUiInvocationMetadata,
}

impl Call {
    fn matches(
        &self,
        server: u64,
        context: [u8; 32],
        target: &NativeTextVaultAuthenticationCheck,
    ) -> bool {
        self.server == server && self.context == context && self.target.same_original(target)
    }

    async fn wait(&self) -> Outcome {
        let mut outcome = self.outcome.subscribe();
        loop {
            let value = *outcome.borrow_and_update();
            if value != Outcome::Pending {
                return value;
            }
            // This Call itself retains the sender for the entire wait.
            outcome
                .changed()
                .await
                .expect("original Leave sender retained");
        }
    }
}

/// Declared before the Root job. If work unwinds or never runs, the Root job
/// and its physical owner leave before observers see the terminal outcome.
struct Completion {
    call: Arc<Call>,
    fallback: Outcome,
}

impl Completion {
    fn admitted(&mut self) {
        self.fallback = Outcome::Uncertain;
    }

    fn finish(mut self, outcome: Outcome) {
        self.fallback = outcome;
    }
}

impl Drop for Completion {
    fn drop(&mut self) {
        self.call.outcome.send_replace(self.fallback);
    }
}

impl Lane {
    #[cfg(test)]
    pub(super) fn available_observers(&self) -> usize {
        self.observers.available_permits()
    }

    fn current(
        &self,
        server: u64,
        context: [u8; 32],
        target: &NativeTextVaultAuthenticationCheck,
    ) -> Result<Option<Arc<Call>>, &'static str> {
        let state = self.state.try_lock().map_err(|_| BUSY)?;
        if state.closing {
            return Err(listing::STALE);
        }
        Ok(state
            .active
            .as_ref()
            .filter(|call| {
                !matches!(*call.outcome.borrow(), Outcome::NotStarted | Outcome::Busy)
                    && call.matches(server, context, target)
            })
            .cloned())
    }

    /// Publish before the final generation recheck, while the caller still
    /// holds native session commit custody. A lock that saw no job has
    /// already invalidated the old generation.
    fn enter(
        &self,
        candidate: &mut Option<Arc<Call>>,
        previous: &mut Option<Arc<Call>>,
    ) -> Result<Completion, &'static str> {
        let mut state = self.state.try_lock().map_err(|_| BUSY)?;
        if state.closing {
            return Err(listing::STALE);
        }
        if state.active.as_ref().is_some_and(|call| {
            !matches!(*call.outcome.borrow(), Outcome::NotStarted | Outcome::Busy)
        }) {
            return Err(BUSY);
        }
        let call = candidate.take().expect("prepaid departure admission");
        *previous = state.active.replace(call.clone());
        Ok(Completion {
            call,
            fallback: Outcome::NotStarted,
        })
    }

    pub(super) async fn wait_before(&self, generation: u64) -> Result<(), String> {
        let active = self
            .state
            .lock()
            .map_err(|_| FAILED)?
            .active
            .as_ref()
            .filter(|call| call.generation < generation)
            .cloned();
        if let Some(call) = active {
            call.wait().await;
        }
        Ok(())
    }

    /// Whole-vault close excludes future departures before waiting. In
    /// particular it may not close the original physical storage first.
    pub(super) async fn shut_down(&self) -> Result<(), String> {
        let active = {
            let mut state = self.state.lock().map_err(|_| FAILED)?;
            state.closing = true;
            state.active.clone()
        };
        if let Some(call) = active {
            call.wait().await;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) async fn assert_coalesced_busy_for_test(
    state: &AppState,
    server: u64,
    context: [u8; 32],
) {
    // The barrier-backed command installed this exact live Call. A direct
    // BUSY reply alone cannot prove that its published receipt agrees.
    let lane = &state.native_text.departure;
    let retained = lane.state.lock().unwrap().active.clone().unwrap();
    let target = state.native_text.ui_state.original_target().unwrap();
    assert!(retained.matches(server, context, &target));
    assert!(matches!(*retained.outcome.borrow(), Outcome::Busy));
    assert!(lane.current(server, context, &target).unwrap().is_none());

    let lane = Lane::default();
    let prepare = || {
        Some(Arc::new(Call {
            generation: state.ui_session_generation.load(Ordering::SeqCst),
            server,
            context,
            target: target.clone(),
            outcome: tokio::sync::watch::channel(Outcome::Pending).0,
            _credit: state.native_text.ui_budget.prepare().unwrap(),
        }))
    };
    let mut prior = None;
    let completion = lane.enter(&mut prepare(), &mut prior).unwrap();
    let waiting = lane.current(server, context, &target).unwrap().unwrap();
    completion.finish(Outcome::Busy);
    assert!(matches!(waiting.wait().await, Outcome::Busy));
    assert!(lane.current(server, context, &target).unwrap().is_none());
    let retry = lane.enter(&mut prepare(), &mut prior).unwrap();
    assert!(prior.is_some_and(|call| Arc::ptr_eq(&call, &waiting)));
    drop(retry);
}

struct Original {
    selection: server_table::NativeSelection,
    instance: u64,
}

// Whole close may begin before final departure admission. Its boot file
// counter must still cover the physical owner held by this read-only plan.
struct Prepared {
    plan: Option<NativeTextPreparedLocalDeparture>,
    _file_end: boot_lifetime::End,
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    let message = &invoke.message;
    if invoke.acl.is_none()
        || message.webview_ref().label() != "main"
        || message.webview_ref().window().label() != "main"
    {
        invoke.resolver.reject(listing::STALE);
        return true;
    }
    let app = message.webview_ref().app_handle().clone();
    let admission = (|| {
        let InvokeBody::Json(payload) = message.payload() else {
            return Err(listing::STALE);
        };
        let server = payload
            .get("server")
            .and_then(|n| n.as_u64())
            .ok_or(listing::STALE)?;
        let context = payload
            .get("expectedContext")
            .and_then(|text| text.as_str())
            .ok_or(listing::STALE)?;
        let mut expected = [0; 32];
        hex::decode_to_slice(context, &mut expected).map_err(|_| listing::STALE)?;
        let state = app.state::<AppState>();
        let generation = state.ui_session_generation.load(Ordering::SeqCst);
        if ui_session_closed(&state) {
            return Err(listing::STALE);
        }
        let caller = keep_session::current(&state, generation).ok_or(listing::STALE)?;
        let target = state
            .native_text
            .ui_state
            .original_target()
            .ok_or(listing::STALE)?;
        let lane = &state.native_text.departure;
        // Each IPC resolver occupies a slot even when it coalesces onto the
        // same durable operation. Charge before scheduling, including retries.
        let observer = lane
            .observers
            .clone()
            .try_acquire_owned()
            .map_err(|_| BUSY)?;
        if let Some(call) = lane.current(server, expected, &target)? {
            return Ok((generation, caller, observer, call, None));
        }
        let credit = state.native_text.ui_budget.prepare().map_err(|_| BUSY)?;
        let table = state.servers.try_lock().map_err(|_| BUSY)?;
        let row = table
            .native(&server)
            .filter(|row| {
                row.data().request == expected && row.data().target.same_original(&target)
            })
            .ok_or(listing::STALE)?;
        let original = Original {
            selection: row.data().selection.clone(),
            instance: row.data().instance,
        };
        drop(table);
        let call = Arc::new(Call {
            generation,
            server,
            context: expected,
            target,
            outcome: tokio::sync::watch::channel(Outcome::Pending).0,
            _credit: credit,
        });
        Ok((generation, caller, observer, call, Some(original)))
    })();
    let (generation, mut caller, observer, call, original) = match admission {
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
        let work = async {
            match &original {
                Some(original) => run(&state, &call, original).await,
                None => Ok(call.wait().await),
            }
        };
        tokio::pin!(work);
        let result = tokio::select! {
            biased;
            _ = caller.cancelled() => {
                drop(observer);
                resolver.reject(listing::STALE);
                // Lock retires the original IPC observer immediately. The
                // admitted worker still owns the physical Leave and its receipt.
                if original.is_some() {
                    let _ = work.await;
                }
                return;
            }
            result = work.as_mut() => result,
        };
        let cut = tokio::select! {
            biased;
            _ = caller.cancelled() => None,
            cut = require_ui_session_generation(&state, generation) => cut.ok(),
        };
        let Some(_cut) = cut else {
            resolver.reject(listing::STALE);
            return;
        };
        match result {
            Ok(Outcome::Durable) => resolver.resolve(()),
            Ok(Outcome::NotStarted) => resolver.reject(REFUSED),
            Ok(Outcome::Busy) => resolver.reject(BUSY),
            Ok(Outcome::Uncertain | Outcome::Pending) => resolver.reject(FAILED),
            Err(error) => resolver.reject(error),
        };
    }));
    true
}

async fn run(state: &AppState, call: &Arc<Call>, original: &Original) -> Result<Outcome, String> {
    let mut ui = Some(founding::ui_capture(state, call.generation, &call.target).await?);
    let mut credit = Some(state.native_text.ui_budget.prepare().map_err(|_| BUSY)?);
    let mut command = None;
    let file_end = state.native_text.sources.boot.enter().map_err(|_| BUSY)?;
    let capture = {
        let _cut = require_ui_session_generation(state, call.generation).await?;
        let store = state.store.lock().await;
        let table = state.servers.lock().await;
        if !original.is_live(call, &table) {
            return Err(listing::STALE.into());
        }
        drop(table);
        capture(
            state,
            &store,
            call,
            original,
            &mut ui,
            &mut command,
            &mut credit,
        )?
    };
    let original_work = (capture, file_end);
    let mut prepared = tauri::async_runtime::spawn_blocking(move || {
        // Capture the entire pair so dropping an unrun closure retires the
        // physical capture before the boot file end.
        let original = original_work;
        let (capture, file_end) = original;
        capture.finish(&mut OsCryptoRng).map(|plan| Prepared {
            plan: Some(plan),
            _file_end: file_end,
        })
    })
    .await
    .map_err(|_| REFUSED)?
    .map_err(|error| {
        if matches!(error, catcoms_app::AppError::ChatV2RegistryBusy) {
            BUSY
        } else {
            REFUSED
        }
    })?;
    #[cfg(test)]
    {
        let edge = state
            .native_text
            .departure_before_admission
            .lock()
            .unwrap()
            .clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    let mut previous = None;
    // Reverse local drop order also applies on interruption between admission
    // and handing the owned Root job to the blocking executor.
    let mut completion;
    let mut admitted = None;
    let mut departure = {
        let _cut = require_ui_session_generation(state, call.generation).await?;
        let store = state.store.lock().await;
        let mut table = state.servers.lock().await;
        if !original.is_live(call, &table) || table.len() != 1 {
            return Err(listing::STALE.into());
        }
        completion = state
            .native_text
            .departure
            .enter(&mut Some(call.clone()), &mut previous)?;
        let result = state
            .native_text
            .sources
            .capture_join(&store, BUSY, |sources, vault| {
                if !call.target.is_for_original_vault(vault)
                    || ui_session_closed(state)
                    || state.ui_session_generation.load(Ordering::SeqCst) != call.generation
                {
                    return Err(listing::STALE);
                }
                completion.admitted();
                match sources.admit_local_departure(&mut prepared.plan) {
                    Ok(work) => admitted = Some(work),
                    Err(catcoms_app::AppError::ChatV2RegistryBusy) => return Err(BUSY),
                    Err(_) => {
                        // All fallible Root admission checks precede its fence.
                        completion.fallback = Outcome::NotStarted;
                        return Err(REFUSED);
                    }
                }
                Ok(())
            });
        if let Err(error) = result {
            if error == BUSY {
                // Neither controller nor Root contention enters the fence.
                // Publish the same retryable result to every exact observer.
                completion.fallback = Outcome::Busy;
            }
            return Err(error.into());
        }
        table.fence_native_departure(call.server);
        admitted
            .take()
            .expect("exact local departure admitted before table fence")
    };
    drop(prepared);
    drop(previous);
    #[cfg(test)]
    {
        let edge = state
            .native_text
            .departure_after_admission
            .lock()
            .unwrap()
            .clone();
        if let Some(edge) = edge {
            edge.wait_once().await;
        }
    }
    loop {
        let running = (departure, completion);
        let (work, guard, result) = match tauri::async_runtime::spawn_blocking(move || {
            let mut original = running;
            let result = original.0.try_finish();
            (original, result)
        })
        .await
        {
            Ok(((work, guard), result)) => (work, guard, result),
            Err(_) => return Err(FAILED.into()),
        };
        departure = work;
        completion = guard;
        match result {
            Ok(Some(receipt)) if receipt.row_data() == call.server => break,
            Ok(None) => SystemClock.sleep(Duration::from_millis(20)).await,
            _ => return Err(FAILED.into()),
        }
    }
    drop(departure);
    let removed = {
        let store = state.store.lock().await;
        let mut table = state.servers.lock().await;
        if !table.matches_native_departure(
            call.server,
            &original.selection,
            original.instance,
            &call.target,
        ) {
            return Err(FAILED.into());
        }
        state
            .native_text
            .sources
            .finish_local_departure(&store, &call.target)?;
        table.take_native_departure(call.server)
    };
    drop(removed);
    upload_session::retire_native(state, call.server, original.instance).await;
    completion.finish(Outcome::Durable);
    Ok(Outcome::Durable)
}

impl Original {
    fn is_live(&self, call: &Call, table: &server_table::ServerTable) -> bool {
        table.native(&call.server).is_some_and(|row| {
            row.data().request == call.context
                && row.matches(&self.selection, self.instance, &call.target)
        })
    }
}

fn capture(
    state: &AppState,
    store: &Option<MountedVault>,
    call: &Call,
    original: &Original,
    ui: &mut Option<catcoms_app::store::NativeTextUiObservation>,
    command: &mut Option<catcoms_app::store::NativeTextSourceCommand>,
    credit: &mut Option<NativeUiInvocationMetadata>,
) -> Result<NativeTextLocalDepartureCapture, String> {
    let mut captured = None;
    state
        .native_text
        .sources
        .capture_join(store, BUSY, |sources, vault| {
            if !call.target.is_for_original_vault(vault) {
                return Err(listing::STALE);
            }
            *command = Some(
                vault
                    .bind_native_source_command(ui)
                    .map_err(|error| match error {
                        catcoms_app::AppError::ChatV2RegistryBusy => BUSY,
                        _ => listing::STALE,
                    })?,
            );
            captured = Some(
                match &original.selection {
                    server_table::NativeSelection::Founder(founder) => {
                        sources.capture_founder_local_departure(command, founder, credit)
                    }
                    server_table::NativeSelection::Joined(joined) => {
                        sources.capture_joined_local_departure(command, joined, credit)
                    }
                }
                .map_err(|_| REFUSED)?,
            );
            Ok(())
        })?;
    Ok(captured.expect("exact local departure capture"))
}
