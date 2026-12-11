//! Stream one original V2 listing through the same verified, no-replace writer as
//! a legacy export. Each chunk releases the selected group's work permit before
//! the filesystem write. A chooser never holds an export or member permit.
use super::*;
use catcoms_app::{store::NativeWikiReply, FileMediaHead};

struct Source<'a, R: tauri::Runtime> {
    app: &'a AppHandle<R>,
    state: &'a AppState,
    owner: Arc<Selection>,
    cid: Cid,
    manifest: Option<[u8; 32]>,
    head: FileMediaHead,
    gate: Arc<NativeWikiReply>,
    custody: catcoms_rt::SharedRequestKeepalive,
    operation: Option<String>,
}

impl<R: tauri::Runtime> SaveSource for Source<'_, R> {
    async fn chunk(&mut self, index: usize) -> Result<(Vec<u8>, Option<String>), String> {
        let request = NativeFileRequest::range(self.cid, self.head.manifest_version, index)
            .with_manifest(self.manifest);
        let NativeFileResult::Read(mut bytes) = self.owner.perform(self.state, request).await?
        else {
            return Err(RETIRED_SAVE.into());
        };
        Ok((std::mem::take(&mut *bytes), None))
    }

    async fn still_unlocked(&self) -> Result<(), String> {
        let _commit =
            require_ui_session_generation(self.state, self.owner.source.generation_data()).await?;
        if self.owner.retired() || !self.gate.is_current() {
            return Err(RETIRED_SAVE.into());
        }
        Ok(())
    }

    async fn publish_verified(
        &self,
        file: &mut private_downloads::OnPool<std::fs::File>,
        staging: &Path,
        final_path: &Path,
    ) -> Result<(), String> {
        let (gate, request) = self
            .owner
            .work(
                self.state,
                NativeFileRequest::head(self.cid).with_manifest(self.manifest),
            )
            .await?;
        if !matches!(request.take(),Some(NativeFileResult::Head(head)) if head.manifest_version==self.head.manifest_version)
        {
            return Err(RETIRED_SAVE.into());
        }
        let mut next_gate = gate;
        let mut delay = Duration::from_millis(25);
        loop {
            let commit = self.state.ui_session_commit.clone().lock_owned().await;
            {
                let store = self.state.store.lock().await;
                let table = self.state.servers.lock().await;
                if self.owner.retired()
                    || !self
                        .owner
                        .source
                        .still_installed(self.state, &store, &table)
                {
                    return Err(RETIRED_SAVE.into());
                }
            }
            let (staging, final_path) = (staging.to_owned(), final_path.to_owned());
            let open = file.take();
            let owner = self.owner.clone();
            let gate = next_gate;
            let (open, gate, result) = private_downloads::blocking(move || {
                // The worker retains the commit even if Tauri cancels the invocation.
                // Busy is returned before the no-replace callback can run.
                let _commit = commit;
                let result = gate.with_current(|| {
                    if owner.retired() {
                        return Err(RETIRED_SAVE.into());
                    }
                    publish_staged_download(&open, &staging, &final_path)
                });
                (open, gate, result)
            })
            .await?;
            file.put(open);
            match result {
                Ok(linked) => return linked,
                Err(catcoms_app::store::V2MemberSaveRefusal::Busy) => {
                    wait_for_workspace(&self.owner.source.negative(), &mut delay).await?;
                    next_gate = gate;
                }
                Err(_) => return Err(RETIRED_SAVE.into()),
            }
        }
    }

    fn liveness(&self) -> private_downloads::Liveness {
        let (owner, gate) = (self.owner.clone(), self.gate.clone());
        Arc::new(move || !owner.retired() && gate.is_current())
    }
    fn custody(&self) -> Option<catcoms_rt::SharedRequestKeepalive> {
        Some(self.custody.clone())
    }

    fn progress(
        &self,
        done: usize,
        bytes_done: u64,
        network_bytes_done: u64,
        provider: Option<String>,
    ) {
        if self.owner.retired() || !self.gate.is_current() {
            return;
        }
        let _ = self.app.emit_to(
            "main",
            "download-progress",
            DownloadProgressEvt {
                server: self.owner.server,
                cid: self.cid.to_hex(),
                cancellation: self.operation.clone(),
                done,
                total: media_chunk_span(self.head.total_size),
                bytes_done,
                bytes_total: self.head.total_size,
                network_bytes_done,
                provider,
            },
        );
    }
}

/// The external path is chosen by the OS or by Downloads. The renderer supplies
/// only a display name. An interrupted native stream can be restarted by CID.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn save(
    app: &AppHandle,
    state: &AppState,
    owner: Arc<Selection>,
    generation: u64,
    cid: Cid,
    manifest: Option<[u8; 32]>,
    name: &str,
    operation: Option<String>,
    save_as: bool,
    replace: bool,
) -> Result<SavedFileResult, String> {
    if generation != owner.source.generation_data() {
        return Err(RETIRED_SAVE.into());
    }
    let folder = app.path().download_dir().ok();
    let chosen = if save_as {
        let mut origin = owner.source.negative();
        let chooser = private_downloads::NativeChooser::new(app.clone());
        Some(
            private_downloads::choose_destination(&chooser, folder.clone(), name, async move {
                origin.cancelled().await
            })
            .await?
            .ok_or(private_downloads::SAVE_AS_CANCELLED)?,
        )
    } else {
        None
    };
    save_verified(
        app,
        state,
        owner,
        cid,
        manifest,
        name,
        operation,
        folder,
        chosen,
        replace,
        reveal_path,
    )
    .await
}

/// The chooser and OS reveal are the only platform-specific parts of a native save.
/// Tests use a real destination directory and drive the same verified writer and ledger.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn save_verified<R: tauri::Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    owner: Arc<Selection>,
    cid: Cid,
    manifest: Option<[u8; 32]>,
    name: &str,
    operation: Option<String>,
    folder: Option<PathBuf>,
    chosen: Option<catcoms_storage::kept::ChosenDestination>,
    replace: bool,
    reveal: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<SavedFileResult, String> {
    let generation = owner.source.generation_data();
    let slot = private_downloads::export_slot()?;
    let (gate, request) = owner
        .work(state, NativeFileRequest::head(cid).with_manifest(manifest))
        .await?;
    let Some(NativeFileResult::Head(head)) = request.take() else {
        return Err(RETIRED_SAVE.into());
    };
    let size = head.total_size;
    if size > MAX_FILE_BYTES as u64 {
        return Err("The file exceeds the save limit.".into());
    }
    let total = media_chunk_span(size);
    let mut source = Source {
        app,
        state,
        owner: owner.clone(),
        cid,
        manifest,
        head,
        custody: slot,
        gate: Arc::new(gate),
        operation,
    };
    let (path, note) = if let Some(choice) = chosen {
        stream_download_to_chosen(&choice, total, size, cid.as_bytes(), &mut source).await?
    } else {
        stream_download_to_disk(
            folder.as_deref().ok_or("Downloads is unavailable.")?,
            name,
            total,
            size,
            cid.as_bytes(),
            &mut source,
        )
        .await?
    };
    let recorded = if let Some(location) = catcoms_storage::kept::SavedLocation::unidentified(&path)
    {
        let entry = catcoms_storage::kept::SavedFile {
            id: catcoms_storage::kept::SavedFileId::fresh(&mut OsCryptoRng),
            cid,
            size,
            saved_at_ms: SystemClock.now_ms(),
            location,
        };
        matches!(
            owner
                .perform(state, NativeFileRequest::record_saved(entry))
                .await,
            Ok(NativeFileResult::Recorded(true))
        )
    } else {
        false
    };
    let mut result = finish_saved_read_if(
        state,
        generation,
        &owner.source.negative(),
        &path,
        &source.head.mime,
        inspect_published,
        |path| {
            source
                .gate
                .with_current(|| reveal(path))
                .map_err(|_| RETIRED_SAVE.to_owned())?
        },
        || !owner.retired() && source.gate.is_current(),
    )
    .await?;
    result.in_downloads = private_downloads::saved_in_downloads(folder.as_deref(), &path);
    if !recorded {
        private_downloads::append_warning(
            &mut result,
            "The saved copy could not be added to Transfers.",
        );
    }
    if replace {
        private_downloads::append_warning(&mut result, saved_files::NOT_REPLACED_THIS_TIME);
    }
    if !note.is_empty() {
        private_downloads::append_warning(&mut result, &note);
    }
    Ok(result)
}
