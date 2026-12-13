//! Native first-join bridge for an exact invite and an explicitly approved IP.
use super::*;
use catcoms_app::store::{
    NativeTextInvitePacketData, NativeTextJoinedReconnect, NativeTextJoinedRequestPreparation,
    NativeTextJoinedRowSelection, NativeTextJoinedSelectionPreparation, NativeTextSourceCommand,
    NativeUiInvocationMetadata, MAX_NATIVE_TEXT_INVITE_PACKET_BYTES,
};
use catcoms_app::AppError;
use catcoms_rt::RequestCancellation;
use std::net::IpAddr;
use tauri::ipc::InvokeResponseBody;

const INPUT: &str = "Enter a valid Chat V2 invite and an approved host IP address.";
pub(super) const BUSY: &str = "Chat is busy. Retry the same invitation.";
pub(super) const FOUNDER_EXISTS: &str =
    "This vault already has a Chat V2 server you created. Use a different vault to join this server.";
// This value is issued only by the renderer admission cut, before a worker
// exists. Later local Busy, lost replies and transport errors must stay distinct.
pub(super) const NOT_STARTED: &str = "Chat is busy preparing to join.";
const FAILED: &str = "Joining did not finish. Retry the same Chat V2 invitation.";
const REOPEN: &str = "Reopen the vault to finish setting up approved chat history.";
const CAPTURE_MS: u64 = 2_000;
const CREDITS: usize = 8;

type SelectionPreparation = NativeTextJoinedSelectionPreparation<OsCryptoRng>;

pub(super) trait JoinCapture {
    fn is_capture_busy(&self) -> bool;
}

impl JoinCapture for NativeTextJoinedRequestPreparation {
    fn is_capture_busy(&self) -> bool {
        self.is_capture_busy_cached()
    }
}

impl JoinCapture for SelectionPreparation {
    fn is_capture_busy(&self) -> bool {
        self.is_capture_busy_cached()
    }
}

struct Invocation {
    #[cfg(test)]
    reconnect: Option<Arc<super::tests::ReconnectProbe>>,
    generation: u64,
    target: Arc<NativeTextVaultAuthenticationCheck>,
    account: RequestCancellation,
    packet: Zeroizing<Vec<u8>>,
    host: IpAddr,
    name: String,
    display: String,
    _credits: Vec<NativeUiInvocationMetadata>,
}

impl Invocation {
    fn invite(&self) -> Result<NativeTextInvitePacketData<'_>, &'static str> {
        NativeTextInvitePacketData::decode(&self.packet).map_err(|_| INPUT)
    }
}

pub(super) fn request_token(invite: &NativeTextInvitePacketData<'_>) -> [u8; 32] {
    blake3::derive_key(
        "mewtual/native-chat-first-join/v2",
        &invite.binding().id_data(),
    )
}

pub(super) fn route<R: tauri::Runtime>(invoke: Invoke<R>, spawn: &impl Fn(Task)) -> bool {
    if invoke.acl.is_none()
        || invoke.message.webview_ref().label() != "main"
        || invoke.message.webview_ref().window().label() != "main"
    {
        invoke
            .resolver
            .reject("Joining is unavailable from this window.");
        return true;
    }
    let app = invoke.message.webview_ref().app_handle().clone();
    let captured = capture_input(&app.state::<AppState>(), invoke.message.payload());
    let (invocation, permit) = match captured {
        Ok((original, permit)) => (Arc::new(original), permit),
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    let resolver = invoke.resolver;
    drop(invoke.message);
    spawn(Box::pin(async move {
        let state = app.state::<AppState>();
        #[cfg(test)]
        join_progress("started");
        let result = complete(&state, &invocation).await;
        match result {
            Ok((selection, parked)) => {
                #[cfg(test)]
                join_progress("selected the original joined row");
                if publish(&state, &invocation, selection.clone(), permit, resolver).await {
                    #[cfg(test)]
                    {
                        join_progress("published the joined row");
                        let edge = state.native_text.join_startup_edge.lock().unwrap().clone();
                        if let Some(edge) = edge {
                            edge.wait_once().await;
                        }
                    }
                    connected::start_current(
                        &app,
                        &state,
                        invocation.generation,
                        &invocation.target,
                    )
                    .await;
                    #[cfg(test)]
                    join_progress("returned from connected worker startup");
                    if parked {
                        let Some(attempt) = prepare_reconnect(&state, &invocation, selection).await
                        else {
                            return;
                        };
                        let desktop = app.clone();
                        drop(tauri::async_runtime::spawn(async move {
                            let state = desktop.state::<AppState>();
                            let _ = attempt.connect(&state.endpoint_dials).await;
                        }));
                    }
                }
            }
            Err(error) if error == FOUNDER_EXISTS => {
                // This refusal reports a fact about the authenticated vault.
                // Keep its original generation live through IPC publication.
                let Ok(_commit) =
                    require_ui_session_generation(&state, invocation.generation).await
                else {
                    resolver.reject(listing::STALE);
                    return;
                };
                let store = state.store.lock().await;
                let original = store
                    .as_ref()
                    .and_then(MountedVault::as_text_v2)
                    .is_some_and(|vault| invocation.target.is_for_original_vault(vault));
                if original
                    && !ui_session_closed(&state)
                    && state.ui_session_generation.load(Ordering::SeqCst) == invocation.generation
                    && !invocation.account.is_cancelled()
                    && !state.native_text.sources.is_closing_cached()
                {
                    resolver.reject(error);
                } else {
                    resolver.reject(listing::STALE);
                }
            }
            Err(error) => resolver.reject(error),
        }
    }));
    true
}

fn capture_input(
    state: &AppState,
    payload: &InvokeBody,
) -> Result<(Invocation, OwnedSemaphorePermit), &'static str> {
    let generation = state.ui_session_generation.load(Ordering::SeqCst);
    if ui_session_closed(state) || state.native_text.sources.is_closing_cached() {
        return Err(listing::STALE);
    }
    let target = state
        .native_text
        .ui_state
        .original_target()
        .ok_or(listing::STALE)?;
    let account = keep_session::current(state, generation).ok_or(listing::STALE)?;
    let InvokeBody::Json(value) = payload else {
        return Err(INPUT);
    };
    let fields = value.as_object().ok_or(INPUT)?;
    // Older clients send exactly six fields and retain their original Busy
    // contract. A client that echoes the preview generation can retry an
    // unstarted Join without ever admitting it on a replacement vault.
    let busy = match (fields.len(), fields.get("expectedJoinGeneration")) {
        (6, None) => BUSY,
        (7, Some(value)) => {
            let stamp = value.as_str().ok_or(INPUT)?;
            if stamp != generation.to_string() {
                return Err(listing::STALE);
            }
            NOT_STARTED
        }
        _ => return Err(INPUT),
    };
    if fields.get("isDm").and_then(serde_json::Value::as_bool) != Some(false)
        || fields
            .get("allowSwitchboards")
            .and_then(serde_json::Value::as_bool)
            != Some(false)
    {
        return Err(INPUT);
    }
    let text = |key| {
        fields
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or(INPUT)
    };
    let hex = text("inviteHex")?;
    if hex.is_empty() || hex.len() % 2 != 0 || hex.len() > 2 * MAX_NATIVE_TEXT_INVITE_PACKET_BYTES {
        return Err(INPUT);
    }
    let host = text("approvedHost")?;
    if host.len() > 45 {
        return Err(INPUT);
    }
    let host: IpAddr = host.parse().map_err(|_| INPUT)?;
    if host.is_unspecified() || host.is_multicast() {
        return Err(INPUT);
    }
    let name = text("serverName")?;
    let display = text("displayName")?;
    if name.trim().is_empty()
        || name.len() > 256
        || display.trim().is_empty()
        || display.len() > 256
    {
        return Err(INPUT);
    }
    let permit = state
        .native_text
        .inflight
        .clone()
        .try_acquire_owned()
        .map_err(|error| match error {
            tokio::sync::TryAcquireError::NoPermits => busy,
            tokio::sync::TryAcquireError::Closed => listing::STALE,
        })?;
    let credit = || {
        state
            .native_text
            .ui_budget
            .prepare_join_input()
            .map_err(|error| match error {
                AppError::ChatV2RegistryBusy => busy,
                _ => FAILED,
            })
    };
    let first = credit()?;
    let mut credits = Vec::with_capacity(CREDITS);
    credits.push(first);
    for _ in 1..CREDITS {
        credits.push(credit()?);
    }
    let mut packet = Zeroizing::new(vec![0; hex.len() / 2]);
    hex::decode_to_slice(hex.as_bytes(), &mut packet).map_err(|_| INPUT)?;
    #[cfg(test)]
    let reconnect = state.native_text.reconnect_probe.lock().unwrap().take();
    #[cfg(test)]
    // A successful Join hands its original account to detached TCP work.
    // Only the two refusal cases have an extra test lifetime.
    let account = match reconnect.as_ref().and_then(|probe| probe.owner.as_ref()) {
        Some(owner) => owner.scope(account),
        None => account,
    };
    Ok((
        Invocation {
            #[cfg(test)]
            reconnect,
            generation,
            target,
            account,
            packet,
            host,
            name: name.to_owned(),
            display: display.to_owned(),
            _credits: credits,
        },
        permit,
    ))
}

async fn capture_active<T: JoinCapture>(
    state: &AppState,
    invocation: &Invocation,
    capture: impl Fn(
        &catcoms_app::store::NativeTextSources<catcoms_net::MeshService, OsCryptoRng>,
        NativeTextSourceCommand,
    ) -> T,
) -> Result<T, String> {
    capture_with_retry(
        state,
        invocation.generation,
        &invocation.target,
        &invocation.account,
        BUSY,
        capture,
    )
    .await
}

pub(super) async fn capture_with_retry<T: JoinCapture>(
    state: &AppState,
    generation: u64,
    target: &NativeTextVaultAuthenticationCheck,
    account: &RequestCancellation,
    busy: &'static str,
    capture: impl Fn(
        &catcoms_app::store::NativeTextSources<catcoms_net::MeshService, OsCryptoRng>,
        NativeTextSourceCommand,
    ) -> T,
) -> Result<T, String> {
    let deadline = SystemClock.monotonic_ms().saturating_add(CAPTURE_MS);
    loop {
        if account.is_cancelled() {
            return Err(listing::STALE.to_owned());
        }
        match capture_once(state, generation, target, &capture).await {
            Ok(original) if !original.is_capture_busy() => return Ok(original),
            Ok(_) => {
                #[cfg(test)]
                eprintln!("native capture busy in App metadata preparation");
            }
            Err(error) if [BUSY, founding::BUSY].contains(&error.as_str()) => {
                #[cfg(test)]
                eprintln!("native capture busy before App preparation: {error}");
            }
            Err(error) => return Err(error),
        }
        if SystemClock.monotonic_ms() >= deadline {
            return Err(busy.to_owned());
        }
        SystemClock.sleep(Duration::from_millis(25)).await;
    }
}

pub(super) async fn capture_once<T>(
    state: &AppState,
    generation: u64,
    target: &NativeTextVaultAuthenticationCheck,
    capture: impl FnOnce(
        &catcoms_app::store::NativeTextSources<catcoms_net::MeshService, OsCryptoRng>,
        NativeTextSourceCommand,
    ) -> T,
) -> Result<T, String> {
    let mut ui = Some(founding::ui_capture(state, generation, target).await?);
    let mut output = None;
    founding::with_current_vault(state, generation, target, |store, _| {
        state
            .native_text
            .sources
            .capture_join(store, BUSY, |sources, vault| {
                let command =
                    vault
                        .bind_native_source_command(&mut ui)
                        .map_err(|error| match error {
                            AppError::ChatV2RegistryBusy => BUSY,
                            _ => listing::STALE,
                        })?;
                output = Some(capture(sources, command));
                Ok(())
            })
    })
    .await?;
    output.ok_or_else(|| listing::STALE.to_owned())
}

/// An already installed invitation shares the metadata slot with its
/// history worker. Queue once for the local reconnect proofs. Rejoining
/// at each cut would let multiple long history turns consume the next
/// capture budget. The vault has one mounted joined runtime. Its row
/// context and the invitation invocation token are distinct values.
/// Registration still checks both the original token and invite binding
/// against the mounted runtime before publication can reuse this row.
async fn selection_turn(
    state: &AppState,
    invocation: &Invocation,
) -> Result<
    (
        SelectionPreparation,
        Option<tokio::sync::OwnedMutexGuard<()>>,
    ),
    String,
> {
    #[cfg(test)]
    let started = SystemClock.monotonic_ms();
    let capture = async {
        let installed = {
            let table = state.servers.lock().await;
            let mut joined = table.native_iter().filter(|(_, row)| {
                let data = row.data();
                matches!(data.selection, server_table::NativeSelection::Joined(_))
                    && data.target.same_original(&invocation.target)
            });
            let installed = joined.next().map(|(_, row)| {
                (
                    row.data().member_work.clone(),
                    row.scope(invocation.account.clone()),
                )
            });
            // Never pick an arbitrary queue if the single-slot model changes.
            if joined.next().is_some() {
                return Err(listing::STALE.to_owned());
            }
            installed
        };
        let permit = if let Some((work, scope)) = installed {
            let scope = scope.ok_or(listing::STALE)?;
            let permit = work.foreground(scope.clone());
            #[cfg(test)]
            let permit = async {
                match &invocation.reconnect {
                    Some(probe) => super::tests::observe_queued_turn(permit, &probe.queued).await,
                    None => permit.await,
                }
            };
            let guard = permit.await.ok_or(listing::STALE)?;
            if scope.is_cancelled() {
                return Err(listing::STALE.to_owned());
            }
            Some(guard)
        } else {
            None
        };
        #[cfg(test)]
        eprintln!(
            "native Join parked runtime row wait {} ms, installed {}",
            SystemClock.monotonic_ms().saturating_sub(started),
            permit.is_some()
        );
        let prepared = capture_active(state, invocation, |sources, command| {
            sources.capture_joined_selection(command)
        })
        .await?;
        Ok((prepared, permit))
    };
    tokio::time::timeout(Duration::from_millis(CAPTURE_MS), capture)
        .await
        .map_err(|_| {
            #[cfg(test)]
            eprintln!("native Join parked runtime exceeded local admission budget");
            BUSY.to_owned()
        })?
}

async fn complete(
    state: &AppState,
    invocation: &Arc<Invocation>,
) -> Result<(NativeTextJoinedRowSelection, bool), String> {
    let (selection, turn) = selection_turn(state, invocation).await?;
    complete_admitted(state, invocation, selection, turn).await
}

/// Isolate revocation during the blocking proof from pre-admission
/// contention. The successful reconnect and queued cancellation tests
/// independently go through the router and the real selection_turn.
#[cfg(test)]
pub(super) async fn check_blocking_retirement(
    state: &AppState,
    input: &serde_json::Value,
    guard: tokio::sync::OwnedMutexGuard<()>,
) {
    let (invocation, _credit) = capture_input(state, &InvokeBody::Json(input.clone())).unwrap();
    let invocation = Arc::new(invocation);
    let selection = capture_active(state, &invocation, |sources, command| {
        sources.capture_joined_selection(command)
    })
    .await
    .unwrap();
    let result = complete_admitted(state, &invocation, selection, Some(guard)).await;
    assert!(matches!(result, Err(error) if error == listing::STALE));
}

async fn complete_admitted(
    state: &AppState,
    invocation: &Arc<Invocation>,
    selection: SelectionPreparation,
    turn: Option<tokio::sync::OwnedMutexGuard<()>>,
) -> Result<(NativeTextJoinedRowSelection, bool), String> {
    let original = invocation.clone();
    let (parked, turn) = tauri::async_runtime::spawn_blocking(move || {
        let permit = turn;
        let prepared = selection;
        // Refuse malformed/downgraded codes before any visible native work.
        original.invite()?;
        prepared
            .has_parked_runtime(&original.account)
            .map(|parked| {
                #[cfg(test)]
                if let Some(probe) = &original.reconnect {
                    assert!(parked && permit.is_some());
                    probe.completed(1);
                }
                (parked, permit)
            })
            .map_err(|_| join_phase_failed("checking for a parked runtime"))
    })
    .await
    .map_err(|_| join_phase_failed("running the parked-runtime check"))??;
    if !parked {
        // An installed runtime disappearing during capture cannot turn
        // a queued reconnect into a first Join or carry a guard onto TCP.
        if turn.is_some() {
            return Err(listing::STALE.to_owned());
        }
        let prepared: NativeTextJoinedRequestPreparation =
            capture_active(state, invocation, |sources, command| {
                sources.capture_join_request(command)
            })
            .await?;
        let original = invocation.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let invite = original.invite()?;
            prepared
                .cover(
                    &invite,
                    &invite.binding().spec_data().anchor,
                    request_token(&invite),
                    SystemClock.now_ms(),
                    &original.account,
                    &mut OsCryptoRng,
                )
                .map_err(|error| match error {
                    AppError::ChatV2FounderAlreadyExists => FOUNDER_EXISTS,
                    _ => join_phase_failed("saving the original request"),
                })
        })
        .await
        .map_err(|_| join_phase_failed("running the request save"))??;
        let prepared = capture_active(state, invocation, |sources, command| {
            sources.capture_join_request(command)
        })
        .await?;
        let original = invocation.clone();
        let exchange = tauri::async_runtime::spawn_blocking(move || {
            let invite = original.invite()?;
            prepared
                .prepare_exchange(&invite, original.account.clone())
                .map_err(|_| join_phase_failed("preparing the covered request"))
        })
        .await
        .map_err(|_| join_phase_failed("running exchange preparation"))??;
        let invite = invocation.invite()?;
        exchange
            .connect_approved_host(&invite, invocation.host, &state.endpoint_dials)
            .await
            .map_err(|_| join_phase_failed("connecting to the approved host"))?;
        #[cfg(test)]
        join_progress("connected to the approved host");
        #[cfg(test)]
        let receive_started = SystemClock.monotonic_ms();
        let mut delivery = Some(exchange.receive_with_connected_retry().await.map_err(|_| {
            #[cfg(test)]
            eprintln!(
                "native Join Welcome receive ended after {} ms",
                SystemClock.monotonic_ms().saturating_sub(receive_started),
            );
            join_phase_failed("receiving the Welcome")
        })?);
        #[cfg(test)]
        join_progress("received the Welcome");
        let mut inputs = Some((
            OsCryptoRng,
            Box::new(SystemClock) as Box<dyn catcoms_rt::Clock + Send>,
        ));
        let mut work = None;
        #[cfg(test)]
        let mut capture_refused = false;
        let captured = founding::with_current_vault(
            state,
            invocation.generation,
            &invocation.target,
            |store, _| {
                state
                    .native_text
                    .sources
                    .capture_join(store, BUSY, |sources, _| {
                        work = Some(
                            sources
                                .capture_join_installation(&mut delivery, &mut inputs)
                                .map_err(|_| {
                                    #[cfg(test)]
                                    {
                                        capture_refused = true;
                                    }
                                    FAILED
                                })?,
                        );
                        Ok(())
                    })
            },
        )
        .await;
        #[cfg(test)]
        if capture_refused {
            join_phase_failed("capturing the Welcome");
        }
        captured?;
        let mut work = work.ok_or_else(|| join_phase_failed("locating the captured Welcome"))?;
        tauri::async_runtime::spawn_blocking(move || {
            work.install()
                .map_err(|_| join_phase_failed("installing the Welcome"))
        })
        .await
        .map_err(|_| join_phase_failed("running the Welcome install"))??;
        #[cfg(test)]
        join_progress("installed the original Welcome");
    }
    // Each proof still gets fresh generation and metadata checks. Move
    // the turn into each blocking cut, including when its observer drops.
    let selection = capture_active(state, invocation, |sources, command| {
        sources.capture_joined_selection(command)
    })
    .await?;
    let original = invocation.clone();
    let permit = tauri::async_runtime::spawn_blocking(move || {
        let permit = turn;
        let prepared = selection;
        let invite = original.invite()?;
        prepared
            .register(
                &invite,
                request_token(&invite),
                original.name.clone(),
                original.display.clone(),
                &original.account,
                &mut OsCryptoRng,
            )
            .map(|_| {
                #[cfg(test)]
                if let Some(probe) = &original.reconnect {
                    probe.completed(2);
                }
                permit
            })
            .map_err(|error| observed_join_error("registered", error))
    })
    .await
    .map_err(|_| FAILED)??;
    #[cfg(test)]
    join_progress("registered the original membership");
    let selection = capture_active(state, invocation, |sources, command| {
        sources.capture_joined_selection(command)
    })
    .await?;
    #[cfg(test)]
    join_progress("captured registered selection");
    let original = invocation.clone();
    #[cfg(test)]
    let before_receiver = *state.native_text.review_layout_fixture.lock().unwrap()
        == ReviewLayoutFixture::BeforeReceiver;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let prepared = selection;
        #[cfg(test)]
        join_progress("started blocking registered selection");
        #[cfg(test)]
        if let Some(edge) = original
            .reconnect
            .as_ref()
            .and_then(|probe| probe.selection_edge.as_ref())
        {
            edge.wait_once();
        }
        #[cfg(test)]
        let observed = |selection| {
            if let Some(probe) = &original.reconnect {
                probe.completed(3);
            }
            (selection, parked)
        };
        #[cfg(not(test))]
        let observed = |selection| (selection, parked);
        #[cfg(test)]
        if before_receiver {
            return prepared
                .select_registered(&original.account)
                .map(observed)
                .map_err(|error| observed_join_error("selected", error).to_owned());
        }
        // The same parked original provisions its receiver before the
        // first row and background workers can observe the joined state.
        prepared
            .select_registered_with_review_storage(&original.account, &mut OsCryptoRng)
            .map(observed)
            .map_err(|error| observed_join_error("selected", error).to_owned())
    })
    .await
    .map_err(|_| FAILED)?
}

// Integration traces locate the slow failure without echoing the invite,
// route, request, Welcome or vault details. The renderer message is stable.
#[cfg(test)]
fn join_progress(phase: &'static str) {
    eprintln!(
        "native first Join {phase} at {} ms",
        SystemClock.monotonic_ms()
    );
}

fn join_phase_failed(_phase: &'static str) -> &'static str {
    #[cfg(test)]
    eprintln!("native first Join could not finish {_phase}");
    FAILED
}

fn observed_join_error(_phase: &str, error: AppError) -> &'static str {
    #[cfg(test)]
    eprintln!("native first Join could not finish {_phase}: {error:?}");
    match error {
        AppError::ChatV2JoinReviewReopen => REOPEN,
        AppError::ChatV2ArchiveBusy => BUSY,
        _ => FAILED,
    }
}

async fn prepare_reconnect(
    state: &AppState,
    invocation: &Arc<Invocation>,
    selection: NativeTextJoinedRowSelection,
) -> Option<NativeTextJoinedReconnect> {
    let (work, scope) = {
        let table = state.servers.lock().await;
        let row = table.native(&selection.id_data())?;
        let data = row.data();
        let original = server_table::NativeSelection::Joined(selection.clone());
        if !row.matches(&original, data.instance, &invocation.target) {
            return None;
        }
        (
            data.member_work.clone(),
            row.scope(invocation.account.clone())?,
        )
    };
    let foreground = work.foreground(scope.clone()).await?;
    let prepared = capture_active(state, invocation, |sources, command| {
        sources.capture_joined_selection(command)
    })
    .await
    .ok()?;
    let original = invocation.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Keep the turn through the physical proof even if the caller
        // drops its join handle. TCP starts only after this closure exits.
        let _foreground = foreground;
        let selection_preparation = prepared;
        let invite = original.invite().ok()?;
        selection_preparation
            .prepare_reconnect(
                &selection,
                &invite,
                request_token(&invite),
                original.host,
                scope,
            )
            .ok()
    })
    .await
    .ok()?
}

async fn publish<R: tauri::Runtime>(
    state: &AppState,
    invocation: &Invocation,
    original: NativeTextJoinedRowSelection,
    permit: OwnedSemaphorePermit,
    resolver: tauri::ipc::InvokeResolver<R>,
) -> bool {
    let id = original.id_data();
    let request = original.request_data();
    let channel = channel_id("general");
    let label = original.name_data();
    let display = original.display_name_data().unwrap_or("me");
    if display != invocation.display {
        resolver.reject("The invitation already has a registered display name.");
        return false;
    }
    let response = serde_json::json!({"backend":"text-v2", "server":id,
        "context":hex::encode(request), "channel":channel.to_string(),
        "name":label, "display_name":display, "is_dm":false})
    .to_string();
    let budget = state.servers.lock().await.native_budget();
    let built = budget
        .prepare()
        .map_err(|_| BUSY.to_owned())
        .and_then(|credit| {
            server_table::PreparedNativeRow::new(
                server_table::NativeRowSpec {
                    selection: server_table::NativeSelection::Joined(original.clone()),
                    instance: state.next_server_instance.fetch_add(1, Ordering::Relaxed),
                    target: invocation.target.clone(),
                    request,
                    name: label,
                    display_name: display,
                    is_dm: false,
                    channel,
                },
                credit,
            )
        });
    let mut candidate = match built {
        Ok(row) => Some(row),
        Err(error) => {
            resolver.reject(error);
            return false;
        }
    };
    let selection = server_table::NativeSelection::Joined(original.clone());
    let Ok(_commit) = require_ui_session_generation(state, invocation.generation).await else {
        resolver.reject(listing::STALE);
        return false;
    };
    let store = state.store.lock().await;
    let mut table = state.servers.lock().await;
    let current = store
        .as_ref()
        .and_then(MountedVault::as_text_v2)
        .is_some_and(|vault| {
            invocation.target.is_for_original_vault(vault)
                && original.is_from_original_vault_cached(vault)
        });
    if !current
        || !original.is_current_cached()
        || invocation.account.is_cancelled()
        || state.native_text.sources.is_closing_cached()
    {
        resolver.reject(listing::STALE);
        return false;
    }
    let admitted = match table.native(&id) {
        Some(row)
            if row.matches(&selection, row.data().instance, &invocation.target)
                && row.data().request == request
                && row.data().name == label
                && row.data().display_name == invocation.display =>
        {
            Ok(())
        }
        Some(_) => Err(listing::STALE),
        None => table.install_native(&mut candidate),
    };
    match admitted {
        Ok(()) => {
            // The installed row can service history while its guarded
            // background receiver and optional reconnect are starting.
            drop(permit);
            resolver.resolve(InvokeResponseBody::Json(response));
            true
        }
        Err(error) => {
            resolver.reject(error);
            false
        }
    }
}
