//! Per-upload native membership. Every chunk returns to the exact selected
//! V2 owner. No renderer-supplied row number can redirect a pending upload.
pub(crate) mod media;
pub(super) mod remote;
pub(crate) mod save;
use super::*;
use catcoms_app::store::{
    NativeFileRequest, NativeFileResult, NativeUploadOrigin, NativeWikiAction,
};

pub(crate) struct Selection {
    source: connected::Source,
    founder: bool,
    server: u64,
    instance: u64,
    context: [u8; 32],
}

impl Selection {
    pub(crate) async fn capture(
        state: &AppState,
        server: u64,
        expected: &str,
    ) -> Result<Arc<Self>, String> {
        let generation = keep_session::invocation_generation(state).await?;
        let context = membership::decode_exact_hex(expected)?;
        let target = state
            .native_text
            .ui_state
            .original_target()
            .ok_or(listing::STALE)?;
        let account = keep_session::current(state, generation).ok_or(listing::STALE)?;
        let mut payment = Some(
            state
                .native_text
                .ui_budget
                .prepare()
                .map_err(|_| membership::BUSY)?,
        );
        let table = state.servers.lock().await;
        let row = table
            .native(&server)
            .filter(|row| row.data().request == context && context != [0; 32])
            .ok_or(listing::STALE)?;
        let source =
            connected::Source::for_installed(generation, &target, row, account, &mut payment)
                .ok_or(listing::STALE)?;
        if source.member_work().files_retired.load(Ordering::SeqCst) {
            return Err(listing::STALE.into());
        }
        let founder = matches!(
            row.data().selection,
            server_table::NativeSelection::Founder(_)
        );
        Ok(Arc::new(Self {
            source,
            founder,
            server,
            context,
            instance: row.data().instance,
        }))
    }
    pub(crate) fn matches(&self, table: &server_table::ServerTable) -> bool {
        !self.retired()
            && table.native(&self.server).is_some_and(|row| {
                row.data().instance == self.instance && row.data().request == self.context
            })
    }

    pub(crate) fn retired(&self) -> bool {
        self.source.negative().is_cancelled()
            || self
                .source
                .member_work()
                .files_retired
                .load(Ordering::SeqCst)
    }

    async fn work(
        &self,
        state: &AppState,
        request: NativeFileRequest,
    ) -> Result<(catcoms_app::store::NativeWikiReply, NativeFileRequest), String> {
        workspace_turn(&self.source, self.founder, state, request)
            .await
            .map_err(|e| format!("The file operation could not finish ({e})."))
    }
    pub(crate) async fn perform(
        &self,
        state: &AppState,
        request: NativeFileRequest,
    ) -> Result<NativeFileResult, String> {
        let (reply, result) =
            remote::read_or_perform(&self.source, self.founder, state, request).await?;
        self.publish_current(state, &reply, || result).await
    }

    /// An exported Studio GIF uses renderer-held frames. Check the exact original
    /// channel and capture its membership fence before opening a staging file.
    pub(crate) async fn export_authority(
        &self,
        state: &AppState,
        channel: &str,
        generation: u64,
    ) -> Result<catcoms_app::store::NativeWikiReply, String> {
        let channel = crate::studio::channel_id(channel)?;
        if self.source.channel() != u128::from_be_bytes(channel)
            || self.source.generation_data() != generation
        {
            return Err(listing::STALE.into());
        }
        let (reply, request) = self
            .work(state, NativeFileRequest::export_authority())
            .await?;
        if !matches!(request.take(), Some(NativeFileResult::Authorized)) {
            return Err(listing::STALE.into());
        }
        Ok(reply)
    }

    /// Retain the original result while a live membership writer finishes. The
    /// effect runs exactly once under its membership, vault, and window guards.
    pub(crate) async fn publish_current<T>(
        &self,
        state: &AppState,
        reply: &catcoms_app::store::NativeWikiReply,
        publish: impl FnOnce() -> T,
    ) -> Result<T, String> {
        let mut publish = Some(publish);
        let mut delay = Duration::from_millis(25);
        loop {
            let publication = {
                let _commit = state.ui_session_commit.lock().await;
                let store = state.store.lock().await;
                let table = state.servers.lock().await;
                if self.retired() || !self.source.still_installed(state, &store, &table) {
                    return Err(listing::STALE.into());
                }
                reply.with_current(|| {
                    publish
                        .take()
                        .expect("a published effect returns immediately")()
                })
            };
            match publication {
                Ok(value) => return Ok(value),
                Err(catcoms_app::store::V2MemberSaveRefusal::Busy) => {
                    wait_for_workspace(&self.source.negative(), &mut delay).await?
                }
                Err(_) => return Err(listing::STALE.into()),
            }
        }
    }
    /// Commit the menu operation against its captured manifest, then wake
    /// automatic publication only after this same original member accepted it.
    pub(crate) async fn change_listing(
        &self,
        state: &AppState,
        job: NativeFileRequest,
    ) -> Result<(), String> {
        if !matches!(
            self.perform(state, job).await?,
            NativeFileResult::ListingChanged
        ) {
            return Err(listing::STALE.into());
        }
        if self.founder {
            self.source.member_work().wake_workspace_tail();
        }
        Ok(())
    }
    pub(crate) async fn begin(
        self: Arc<Self>,
        state: &AppState,
        size: u64,
    ) -> Result<(Arc<Upload>, u64), String> {
        let NativeFileResult::Begin(origin) =
            self.perform(state, NativeFileRequest::begin(size)).await?
        else {
            return Err(listing::STALE.into());
        };
        let instance = self.instance;
        Ok((
            Arc::new(Upload {
                source: self,
                origin,
            }),
            instance,
        ))
    }
}

pub(super) trait WorkspaceJob: Send + Sync + 'static {
    fn completed(&self) -> bool;
    fn action(&self) -> NativeWikiAction<'_>;
}
impl WorkspaceJob for NativeFileRequest {
    fn completed(&self) -> bool {
        self.completed()
    }
    fn action(&self) -> NativeWikiAction<'_> {
        NativeWikiAction::File(self)
    }
}
impl WorkspaceJob for catcoms_app::store::NativeStudioRequest {
    fn completed(&self) -> bool {
        self.completed()
    }
    fn action(&self) -> NativeWikiAction<'_> {
        NativeWikiAction::Studio(self)
    }
}
pub(super) async fn workspace_turn<T: WorkspaceJob>(
    source: &connected::Source,
    founder: bool,
    state: &AppState,
    request: T,
) -> Result<(catcoms_app::store::NativeWikiReply, T), &'static str> {
    workspace_turn_scoped(source, founder, state, request, source.negative()).await
}

/// A detached blocking turn must still observe the original waiter's cancellation.
/// The membership and store checks consume this same scope after queue admission.
pub(super) async fn workspace_turn_scoped<T: WorkspaceJob>(
    source: &connected::Source,
    founder: bool,
    state: &AppState,
    request: T,
    lifetime: RequestCancellation,
) -> Result<(catcoms_app::store::NativeWikiReply, T), &'static str> {
    if source.member_work().files_retired.load(Ordering::SeqCst) {
        return Err(listing::STALE.into());
    }
    let mut request = request;
    let mut delay = Duration::from_millis(25);
    loop {
        let negative = lifetime.clone();
        let turn = source
            .member_work()
            .foreground(negative.clone())
            .await
            .ok_or(listing::STALE)?;
        let (reply, original) = if founder {
            let (turn, prepared) = source.foreground_founder(state, turn).await?;
            tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                (
                    prepared.workspace_wiki(request.action(), &negative, &SystemClock),
                    request,
                )
            })
            .await
        } else {
            let (prepared, row) = match membership::capture_joined_command(state, source).await {
                Ok(selected) => selected,
                Err(membership::BUSY) => {
                    drop(turn);
                    wait_for_workspace(&negative, &mut delay).await?;
                    continue;
                }
                Err(other) => return Err(other),
            };
            tauri::async_runtime::spawn_blocking(move || {
                let _turn = turn;
                (
                    prepared.workspace_wiki(
                        &row,
                        &negative,
                        request.action(),
                        &SystemClock,
                        &mut OsCryptoRng,
                    ),
                    request,
                )
            })
            .await
        }
        .map_err(|_| "The workspace operation stopped.")?;
        match reply {
            Ok(reply) => return Ok((reply, original)),
            Err(catcoms_app::store::V2MemberSaveRefusal::Busy) if !original.completed() => {
                request = original;
                wait_for_workspace(&lifetime, &mut delay).await?;
            }
            Err(error) => return Err(membership::refusal(error)),
        }
    }
}

pub(super) async fn wait_for_workspace(
    scope: &RequestCancellation,
    delay: &mut Duration,
) -> Result<(), &'static str> {
    let mut scope = scope.clone();
    tokio::select! {biased; _=scope.cancelled()=>Err(listing::STALE), _=catcoms_rt::Clock::sleep(&SystemClock,*delay)=>{
        *delay=(*delay * 2).min(Duration::from_millis(500));Ok(())
    }}
}

pub(crate) struct Upload {
    pub(crate) source: Arc<Selection>,
    origin: NativeUploadOrigin,
}
impl Upload {
    pub(crate) async fn seal(
        &self,
        state: &AppState,
        bytes: Vec<u8>,
        mime: String,
    ) -> Result<FileRef, String> {
        match self
            .source
            .perform(
                state,
                NativeFileRequest::seal(self.origin.clone(), bytes, mime),
            )
            .await?
        {
            NativeFileResult::Chunk(chunk) => Ok(chunk),
            _ => Err(listing::STALE.into()),
        }
    }
    pub(crate) async fn publish(
        &self,
        state: &AppState,
        name: String,
        path: String,
        pending: PendingUpload,
    ) -> Result<String, String> {
        loop {
            let job = NativeFileRequest::publish(
                self.origin.clone(),
                name.clone(),
                path.clone(),
                pending.mime.clone(),
                pending.address.cid(),
                pending.declared_size,
                pending.chunks.clone(),
            );
            let NativeFileResult::Plan(plan) = self.source.perform(state, job).await? else {
                return Err(listing::STALE.into());
            };
            loop {
                match self.source.perform(state, plan.verify()).await? {
                    NativeFileResult::Checked(true) => break,
                    NativeFileResult::Checked(false) => {}
                    _ => return Err(listing::STALE.into()),
                }
            }
            match self.source.perform(state, plan.commit()).await? {
                NativeFileResult::Published(cid) => {
                    self.source.source.member_work().wake_workspace_tail();
                    self.discard(pending.chunks).await;
                    return Ok(cid.to_hex());
                }
                // A newer listing overtook this upload. Reconcile on the live index.
                NativeFileResult::IndexChanged => continue,
                _ => return Err(listing::STALE.into()),
            }
        }
    }
    pub(crate) async fn discard(&self, chunks: Vec<FileRef>) {
        let owner = self.origin.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || owner.discard(&chunks)).await;
    }
}

/// The old Transfers pane consumes only projected progress and display names.
/// Export journals, local filesystem identities and wrapped references remain native.
pub(super) fn project(
    result: NativeFileResult,
    folder: Option<&std::path::Path>,
) -> Result<String, String> {
    let (saved, downloads) = match result {
        NativeFileResult::Read(bytes) => {
            return serde_json::to_string(&B64.encode(bytes.as_slice()))
                .map_err(|_| "File preview could not be encoded.".into())
        }
        NativeFileResult::Transfers { saved, downloads } => (saved, downloads),
        _ => return Err(listing::STALE.into()),
    };
    let rows = downloads
        .into_iter()
        .map(|(row, journal)| {
            let in_downloads = folder
                .zip(journal.as_ref())
                .map(|(dir, journal)| journal.is_in_folder(dir));
            let entry = match (&saved, &journal) {
                (catcoms_app::store::SavedFilesLoad::Found(list), Some(journal)) => {
                    list.for_journal(journal).map(|e| e.id.to_hex())
                }
                _ => None,
            };
            private_downloads::project(row, in_downloads, entry)
        })
        .collect::<Vec<_>>();
    Ok(
        serde_json::json!({"downloads":rows,"saved":saved_files::native_projection(&saved,folder)})
            .to_string(),
    )
}
