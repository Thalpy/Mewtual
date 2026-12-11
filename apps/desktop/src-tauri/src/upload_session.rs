//! Session-bound streamed-upload admission. The map owns unpublished chunks until one final
//! commit transfers them to an actual publication worker. Lock drains only the map; it waits
//! for an already-admitted worker through the same native commit mutex.
use super::*;
use tokio::sync::OwnedMutexGuard;

/// A declared file reserves its complete rounded size. The reservation follows
/// in-flight sealing and detached publication even after the token leaves the map.
pub(super) struct Capacity {
    slots: Arc<tokio::sync::Semaphore>,
    chunks: Arc<tokio::sync::Semaphore>,
}
impl Default for Capacity {
    fn default() -> Self {
        Self {
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_PENDING_UPLOADS)),
            chunks: Arc::new(tokio::sync::Semaphore::new(
                (MAX_STAGED_UPLOAD_BYTES / CHUNK_BYTES as u64) as usize,
            )),
        }
    }
}
pub(super) struct Reservation {
    _slot: tokio::sync::OwnedSemaphorePermit,
    _chunks: tokio::sync::OwnedSemaphorePermit,
}
impl Capacity {
    fn reserve(&self, chunks: usize) -> Result<Arc<Reservation>, String> {
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| "too many uploads are already in flight")?;
        let chunks = self
            .chunks
            .clone()
            .try_acquire_many_owned(chunks.try_into().map_err(|_| "invalid upload size")?)
            .map_err(|_| "too much upload data is already waiting to be published")?;
        Ok(Arc::new(Reservation {
            _slot: slot,
            _chunks: chunks,
        }))
    }
}

/// Opaque ownership transfer. Callers can inspect the original actor but cannot detach the
/// upload from its commit guard. Consume synchronously in `spawn_publication`, before awaiting.
pub(super) struct AdmittedUpload {
    upload: RegisteredUpload,
    commit: OwnedMutexGuard<()>,
}
impl std::fmt::Debug for AdmittedUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdmittedUpload").finish_non_exhaustive()
    }
}
impl AdmittedUpload {
    pub(super) fn origin(&self) -> (UploadBackend, u64) {
        (self.upload.actor.clone(), self.upload.instance)
    }
}

fn current(state: &AppState, generation: u64) -> bool {
    !ui_session_closed(state) && state.ui_session_generation.load(Ordering::SeqCst) == generation
}

/// Install only into the session/registry incarnation captured before begin's actor awaits.
/// Retired uploads are cleaned on quota refusal too, without holding the shared uploads map.
pub(super) async fn register(
    state: &AppState,
    token: String,
    mut upload: RegisteredUpload,
    now: u64,
) -> Result<usize, String> {
    let _commit = require_ui_session_generation(state, upload.generation).await?;
    let servers = state.servers.lock().await;
    if !upload
        .actor
        .installed(&servers, upload.server, upload.instance)
    {
        return Err("the server changed while the upload was starting".into());
    }
    // Registry removal also needs commit. Release its guard before waiting for the map, then
    // repeat the synchronous session gate: a lock request can arrive during that map wait.
    drop(servers);
    let retired = {
        let mut uploads = state.uploads.lock().await;
        let keys = uploads
            .iter()
            .filter(|(key, old)| {
                (key.0 == upload.server && old.upload_id == upload.upload_id)
                    || old.idle_since(now.saturating_sub(UPLOAD_IDLE_TIMEOUT_MS))
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        keys.iter()
            .filter_map(|key| uploads.remove(key))
            .collect::<Vec<_>>()
    };
    let count = retired.len();
    for old in retired {
        discard_pending_upload(old).await;
    }
    upload.reservation = Some(state.upload_capacity.reserve(upload.chunk_total)?);
    let mut uploads = state.uploads.lock().await;
    if !current(state, upload.generation)
        || matches!(&upload.actor, UploadBackend::Native(actor) if actor.source.retired())
    {
        return Err("the UI session changed while the upload was starting".into());
    }
    uploads.insert((upload.server, token), upload);
    Ok(count)
}

/// The original UI generation is read from native custody, never supplied by the WebView.
/// Acquire commit BEFORE map removal; all refusal cleanup runs outside the map guard.
pub(super) async fn take(state: &AppState, key: &UploadKey) -> Result<AdmittedUpload, String> {
    let (generation, instance, actor) = state
        .uploads
        .lock()
        .await
        .get(key)
        .map(|upload| (upload.generation, upload.instance, upload.actor.clone()))
        .ok_or("no such upload")?;
    // Owned form of require_ui_session_generation: this guard must follow detached actual
    // publication, rather than borrow the invoke future. Preserve that helper's full gates.
    let commit = state.ui_session_commit.clone().lock_owned().await;
    let mut refusal = require_unlocked_session(state).await.err();
    let same_actor = {
        let table = state.servers.lock().await;
        actor.installed(&table, key.0, instance)
    };
    let upload = state
        .uploads
        .lock()
        .await
        .remove(key)
        .ok_or("no such upload")?;
    // Repeat after the map await, before the transfer's linearization point. A lock request
    // publishes its atomic generation before waiting for our commit mutex.
    if upload.generation != generation || !current(state, upload.generation) {
        refusal = Some("the UI session changed while the upload was in progress".into());
    } else if !same_actor || upload.instance != instance || !upload.actor.same_instance(&actor) {
        refusal = Some("the server changed while the upload was in progress".into());
    } else if !upload.is_complete() {
        refusal = Some("the upload did not send every chunk".into());
    }
    if let Some(error) = refusal {
        discard_pending_upload(upload).await;
        return Err(error);
    }
    Ok(AdmittedUpload { upload, commit })
}

/// Transfer admission directly into a detached worker. Dropping its JoinHandle does not abort
/// queued actor work or return commit early. Only this worker may discard its chunk references.
/// The second stage runs after commit release: ordinary persistence takes the per-server lock,
/// and leave_server orders that lock BEFORE commit. Reversing those locks can deadlock a leave.
pub(super) fn spawn_publication<T, R, P, PF, S, SF>(
    admitted: AdmittedUpload,
    publish: P,
    settled: S,
) -> tokio::task::JoinHandle<R>
where
    T: Send + 'static,
    R: Send + 'static,
    P: FnOnce(RegisteredUpload) -> PF + Send + 'static,
    PF: Future<Output = Result<T, String>> + Send + 'static,
    S: FnOnce(Result<T, String>) -> SF + Send + 'static,
    SF: Future<Output = R> + Send + 'static,
{
    tokio::spawn(async move {
        let AdmittedUpload { upload, commit } = admitted;
        // Native publication enters its own original UI/key drain. It must be
        // free to acquire the commit mutex while recapturing that same source.
        let legacy_commit = matches!(upload.actor, UploadBackend::Legacy(_)).then_some(commit);
        let outcome = publish(upload).await;
        drop(legacy_commit);
        settled(outcome).await
    })
}

#[cfg(test)]
mod tests;

/// Called for a confirmed departure or removal. Detach and clean only tokens
/// from the incarnation that was retired; a new registration can already exist.
pub(super) async fn retire_native(state: &AppState, server: u64, instance: u64) {
    let retired = {
        let mut uploads = state.uploads.lock().await;
        let keys = uploads
            .iter()
            .filter(|((id, _), up)| {
                *id == server
                    && up.instance == instance
                    && matches!(up.actor, UploadBackend::Native(_))
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        keys.iter()
            .filter_map(|key| uploads.remove(key))
            .collect::<Vec<_>>()
    };
    for old in retired {
        discard_pending_upload(old).await;
    }
}

#[cfg(test)]
#[test]
fn reserved_declared_chunks_and_detached_workers_share_one_budget() {
    let capacity = Capacity::default();
    let half = (MAX_STAGED_UPLOAD_BYTES / CHUNK_BYTES as u64 / 2) as usize;
    let a = capacity.reserve(half).unwrap();
    let b = capacity.reserve(half).unwrap();
    let detached = a.clone();
    drop(a);
    assert!(capacity.reserve(1).is_err());
    drop(detached);
    assert!(capacity.reserve(half).is_ok());
    drop(b);
}
