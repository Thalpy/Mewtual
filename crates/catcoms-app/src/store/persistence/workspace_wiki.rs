//! One local replica of the v0.20 Wiki on its original V2 membership. The
//! Automerge snapshot contains plaintext and a log of exact signed operations.
//! Keep the publication cursor in the same encrypted replacement as that log.
use super::v2_member_outbox::fs::{observe, read_bounded_held, require_exact_held, Presence};
use super::{atomic_write_checked, frame, sync_directory, unframe, ServerStore};
use crate::store::critical_namespaces::refused;
use crate::AppError;
use catcoms_crypto::{seal, unseal, DeviceId};
use catcoms_replication::{EncryptedDoc, WorkspaceDocument};
use catcoms_rt::CryptoRngCore;
use catcoms_wire::{Decoder, Encoder};
use zeroize::Zeroizing;

mod files;
mod profiles;
mod studio;
pub use files::{
    NativeFileRequest, NativeFileResult, NativeMissingFileChunk, NativeUploadOrigin,
    NativeUploadPlan,
};
pub(in crate::store) use studio::{MountSlot as StudioMountSlot, StudioQueryGrant};
pub use studio::{
    NativeStudioAnswer, NativeStudioInbound, NativeStudioMedia, NativeStudioPager,
    NativeStudioPeerAction, NativeStudioPeerResult, NativeStudioPreparation, NativeStudioRequest,
    NativeStudioResult,
};

const FORMAT: &[u8] = b"mewtual/workspace/wiki/v1";
// Includes the sealed document, the cursor, and the encryption framing. The
// same bound is checked before writing. A full replica stays readable.
const MAX_RECORD: usize = 1024 * 1024;

/// UI input carries neither an identity nor permissions. Every read and write
/// must be performed through the selected native member runtime.
#[derive(Clone, Copy)]
pub enum NativeWikiAction<'a> {
    Profiles,
    Profile([u8; 32]),
    SetProfile(&'a catcoms_replication::member_profile::ProfileContent),
    /// Vault-local restart hints, reachable only from the native discovery worker.
    PeerRoutes(&'a catcoms_net::MemberDiscovery),
    /// Background sender only. No renderer command accepts this action.
    ReceiveDocument(WorkspaceDocument, &'a NativeWorkspaceJournal, &'a [u8]),
    ExportFounderDocument(WorkspaceDocument, &'a NativeWorkspaceJournal, usize),
    Studio(&'a NativeStudioRequest),
    Files,
    File(&'a NativeFileRequest),
    Announcements,
    Announcement(
        catcoms_replication::announcements::AnnouncementEdit<'a>,
        [u8; 16],
    ),
    Events,
    CreateEvent(catcoms_replication::calendar::EventDraft<'a>, [u8; 16]),
    DeleteEvent(&'a str, [u8; 32]),
    Read {
        history: Option<&'a str>,
    },
    Manage(
        &'a catcoms_replication::wiki::management::WikiCommand,
        [u8; 16],
        bool, // New renderers request the exact destination Text when following a rename.
    ),
    Save {
        page: &'a str,
        target: Option<&'a str>,
        body: &'a str,
        token: [u8; 16],
    },
}

/// Captured and paid by the original selected membership. Keep the source
/// owner through the asynchronous subscribe and for the life of the inbox.
pub struct NativeWorkspaceSubscription {
    pub(in crate::store) discovery: Option<(Zeroizing<[u8; 32]>, catcoms_sync::RouteContactRoster)>,
    pub(in crate::store) publisher: Option<catcoms_rt::PeerId>,
    pub(in crate::store) issuer: catcoms_rt::NativeChatSourceObservation,
    pub(in crate::store) contacts: catcoms_net::WorkspaceContactLookup,
    pub(in crate::store) ingress: catcoms_net::NativeWorkspaceIngress,
    pub(in crate::store) topic: catcoms_rt::Topic,
    pub(in crate::store) scope: catcoms_rt::RequestCancellation,
    pub(in crate::store) owner: tokio::sync::watch::Sender<bool>,
}
/// A busy signer must never hold up document subscription or replay. The
/// original row can fill this one slot when its current contact cut is ready.
pub struct NativeDiscoveryRegistration {
    slot: std::sync::Arc<std::sync::OnceLock<catcoms_net::MemberDiscovery>>,
    key: Zeroizing<[u8; 32]>,
    budget: catcoms_discovery::EndpointDialScheduler,
    roster: std::sync::Arc<catcoms_sync::RouteContactRoster>,
}
catcoms_rt::redacted_debug! {NativeDiscoveryRegistration;}
impl NativeDiscoveryRegistration {
    pub fn active(&self) -> Option<catcoms_net::MemberDiscovery> {
        self.slot.get().cloned()
    }
    pub fn install(&self, card: &[u8]) -> bool {
        let Ok(parsed) = catcoms_sync::V2MemberContactData::decode(card) else {
            return false;
        };
        let peer = catcoms_rt::PeerId::new(*blake3::hash(parsed.address_data().0).as_bytes());
        if self.roster.listener(card, peer).is_none() {
            return false;
        }
        let roster = self.roster.clone();
        let Some(config) = catcoms_net::MemberDiscovery::new(
            self.budget.clone(),
            self.key.clone(),
            card,
            std::sync::Arc::new(move |raw, peer| roster.listener(raw, peer)),
        ) else {
            return false;
        };
        self.slot.set(config).is_ok()
    }
}

pub struct NativeWorkspaceSession {
    pub discovery: Option<NativeDiscoveryRegistration>,
    issuer: catcoms_rt::NativeChatSourceObservation,
    ingress: catcoms_net::NativeWorkspaceIngress,
    receiver: catcoms_net::NativeWorkspaceGossip,
    pub scope: catcoms_rt::RequestCancellation,
    _owner: tokio::sync::watch::Sender<bool>,
}
catcoms_rt::redacted_debug! { NativeWorkspaceSubscription; NativeWorkspaceSession; }
impl NativeWorkspaceSubscription {
    pub async fn open(
        self,
    ) -> Result<NativeWorkspaceSession, catcoms_net::NativeChatMemberGossipError> {
        self.open_with_discovery(None).await
    }

    /// Only the desktop's private background worker supplies a shared dial
    /// scheduler. Mounted source, selection and MLS epoch still gate its use.
    pub async fn open_with_discovery(
        self,
        budget: Option<catcoms_discovery::EndpointDialScheduler>,
    ) -> Result<NativeWorkspaceSession, catcoms_net::NativeChatMemberGossipError> {
        let discovery =
            budget
                .zip(self.discovery)
                .map(|(budget, (key, roster))| NativeDiscoveryRegistration {
                    slot: Default::default(),
                    key,
                    budget,
                    roster: std::sync::Arc::new(roster),
                });
        let lane = self.ingress.clone();
        let receiver = lane
            .open_member_mesh(
                self.topic,
                catcoms_rt::MAX_PUBLISH_ONCE_BYTES,
                self.scope.clone(),
                self.publisher,
                self.contacts,
                discovery.as_ref().map(|r| r.slot.clone()),
            )
            .await?;
        Ok(NativeWorkspaceSession {
            discovery,
            issuer: self.issuer,
            ingress: self.ingress,
            receiver,
            scope: self.scope,
            _owner: self.owner,
        })
    }
}
impl NativeWorkspaceSession {
    pub fn sender(&self) -> NativeWorkspaceSender {
        NativeWorkspaceSender {
            issuer: self.issuer.clone(),
            emitter: self.receiver.emitter(),
        }
    }
    pub async fn next(&mut self) -> Option<catcoms_net::NativeWorkspaceEvent> {
        self.receiver.next().await
    }
    pub fn owns_frame(&self, frame: &catcoms_net::NativeWorkspaceFrame) -> bool {
        self.ingress.owns_frame(frame)
    }
}

pub struct NativeWorkspaceSender {
    issuer: catcoms_rt::NativeChatSourceObservation,
    emitter: catcoms_net::NativeWorkspaceEmitter,
}
catcoms_rt::redacted_debug! {NativeWorkspaceSender;}
impl NativeWorkspaceSender {
    pub fn has_subscriber(&self) -> bool {
        self.emitter.has_subscriber()
    }
    pub async fn submit(
        &self,
        reply: &NativeWikiReply,
    ) -> Result<catcoms_rt::PublishSubmission, catcoms_rt::PublishOnceError> {
        let frame = reply
            .founder_packet()
            .filter(|frame| frame.from_issuer(&self.issuer))
            .and_then(|frame| frame.packet.as_ref())
            .ok_or(catcoms_rt::PublishOnceError::Closed)?;
        self.emitter.submit(frame.clone().into()).await
    }
}

/// Host-owned request parameters captured once before taking the founder's loan.
pub(in crate::store) struct WikiRequest<'a> {
    pub action: NativeWikiAction<'a>,
    pub now: u64,
    pub caller: &'a catcoms_rt::RequestCancellation,
}

/// Keep the returned projection and its JSON buffer charged until the bridge
/// resolves the original window. A mounted-store close or a retired membership
/// invalidates even an already rendered reply waiting on its window.
pub struct NativeWikiReply {
    profile_slot: Option<u8>,
    received_change: bool,
    network: Option<catcoms_sync::workspace_wiki::FounderWikiPacket>,
    json: String,
    read: Option<WikiRead>,
    membership: Option<catcoms_sync::owner_v2::V2MemberPublicationObservation>,
    caller: catcoms_rt::RequestCancellation,
    mount: catcoms_rt::RequestCancellation,
    _payment: crate::store::critical_namespaces::read_pool::CatalogReadReservation,
}
catcoms_rt::redacted_debug! { NativeWikiReply; }

/// A committed receive's local effects, still bound to the exact original
/// carrier, mount and membership. Holds no frame, JSON or read reservation.
pub struct NativeWorkspaceChange {
    profile_slot: Option<u8>,
    membership: Option<catcoms_sync::owner_v2::V2MemberPublicationObservation>,
    caller: catcoms_rt::RequestCancellation,
    mount: catcoms_rt::RequestCancellation,
}
catcoms_rt::redacted_debug! { NativeWorkspaceChange; }

impl NativeWorkspaceChange {
    /// Deliver the invalidation and optional physical-slot wake through the
    /// original publication fence. Busy leaves this exact change retryable.
    pub fn with_publication<T>(
        &self,
        publish: impl FnOnce(Option<u8>) -> T,
    ) -> Result<T, crate::store::V2MemberSaveRefusal> {
        with_workspace_publication(self.membership.as_ref(), &self.caller, &self.mount, || {
            Ok(publish(self.profile_slot))
        })
    }
}

impl std::fmt::Debug for NativeWikiAction<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWikiAction").finish_non_exhaustive()
    }
}

/// A checked point-in-time view of the exact original file. No vault key,
/// runtime lock, or document signing capability escapes to the read worker.
pub(in crate::store) type WorkspaceBlobs =
    std::sync::Arc<std::sync::Mutex<Box<dyn catcoms_storage::BlobStore + Send>>>;

struct WikiRead {
    files: Option<WorkspaceBlobs>,
    log: Option<Zeroizing<Vec<u8>>>,
    binding: WikiBinding,
    history: Option<String>,
    now: u64,
}
impl WikiRead {
    fn render(self) -> Result<String, AppError> {
        use catcoms_replication::wiki::*;
        let mut replica = match self.log {
            Some(log) => WikiReplica::decode(&log, &self.binding)?,
            None => WikiReplica {
                doc: EncryptedDoc::new(self.binding.kind.doc_type(), 0, &self.binding.device),
                submitted: 0,
            },
        };
        if self.binding.kind == WorkspaceDocument::Wiki {
            replica
                .doc
                .select_wiki_view(&self.binding.authority)
                .map_err(|_| refused())?;
        }
        let doc = replica.doc.doc();
        if self.binding.kind == WorkspaceDocument::Files {
            let owner = self.files.as_ref().ok_or_else(refused)?;
            let blobs = owner.lock().map_err(|_| refused())?;
            #[derive(serde::Serialize)]
            struct ListedFile {
                #[serde(flatten)]
                file: crate::UiFile,
                // V2 Properties returns this opaque version when changing the selected listing.
                // The legacy UiFile keeps its storage-health join key private.
                manifest_version: [u8; 32],
                listing_id: [u8; 32],
            }
            let positions = catcoms_replication::file_index::file_index_positions(doc)
                .map_err(|_| refused())?;
            let files = crate::read_file_rows(doc, &self.binding.group)
                .map_err(|_| refused())?
                .into_iter()
                .map(|(position, entry)| {
                    let row = positions
                        .get(position)
                        .and_then(|(_, _, row)| row.as_ref())
                        .ok_or_else(refused)?;
                    let (held_chunks, total_chunks) =
                        crate::listing_presence(&entry, |cid| blobs.has(cid));
                    let manifest_version = crate::file_manifest_version(&entry.file_ref);
                    let file = crate::ui_file(crate::FileListing {
                        entry,
                        held_chunks,
                        total_chunks,
                        manifest_version,
                    });
                    Ok(ListedFile {
                        file,
                        manifest_version,
                        listing_id: catcoms_replication::file_index::file_listing_id(row),
                    })
                })
                .collect::<Result<Vec<_>, AppError>>()?;
            // Connecting a chat peer does not prove it will serve encrypted file chunks.
            return Ok(serde_json::json!({ "files": files, "has_peers": false }).to_string());
        }
        if self.binding.kind == WorkspaceDocument::Announcements {
            use catcoms_replication::announcements::{posting_grant, AnnouncementRow};
            let grant = posting_grant(doc);
            let projection = replica
                .doc
                .announcement_rows(
                    &self.binding.authority,
                    &self.binding.device,
                    &self.binding.admission,
                )
                .map_err(|_| refused())?;
            let rows = projection.into_iter().rev().map(|row| {
                let AnnouncementRow { post, target, private_draft, withdrawn, mine } = row;
                let reactions = post.reactions.into_iter()
                    .map(|reaction| serde_json::json!({ "emoji": reaction.emoji, "by": reaction.by }))
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "id": post.id, "author": post.author, "text": post.text, "ts": post.ts,
                    "edited": post.edited, "reply_to": post.reply_to, "pinned": post.pinned,
                    "reactions": reactions, "mine": mine, "target": target.map(hex::encode),
                    "privateDraft": private_draft, "withdrawn": withdrawn,
                })
            }).collect::<Vec<_>>();
            return Ok(serde_json::json!({
                "rows": rows, "membersMayPost": grant.is_some(), "postingGrant": grant.map(hex::encode),
                "moderator": self.binding.founder, "identity": hex::encode(self.binding.device.as_bytes()),
            }).to_string());
        }
        if self.binding.kind == WorkspaceDocument::Calendar {
            let rows = catcoms_replication::calendar::read_events(doc)
                .into_iter()
                .map(|event| {
                    let mine = catcoms_replication::MemberCalendarEdit::can_delete(
                        doc,
                        &event.id,
                        &self.binding.group,
                        &self.binding.profile,
                        &self.binding.admission,
                        &self.binding.device,
                    );
                    let version=catcoms_replication::calendar::event_version(doc,&event.id).map(hex::encode);
                    serde_json::json!({"id":event.id,"version":version,"title":event.title,"body":event.body,
                    "start_ts":event.start_ts,"end_ts":event.end_ts,"author":event.author,
                    "image":event.image,"mine":mine})
                })
                .collect::<Vec<_>>();
            return Ok(serde_json::Value::Array(rows).to_string());
        }
        let history = self.history.as_deref();
        let now = self.now;
        let history = history
            .map(WikiPageName::parse)
            .transpose()
            .map_err(AppError::Invalid)?
            .map(|page| effective_wiki_history(doc, page.as_str(), now))
            .unwrap_or_default()
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r.id, "author": r.author, "ts": r.ts, "body": r.body,
                    "kind": r.kind, "actor": r.actor, "note": r.note,
                })
            })
            .collect::<Vec<_>>();
        let pending = read_wiki_pending_all(doc)
            .into_iter()
            .filter(|p| p.expires_ts > now)
            .map(|p| {
                serde_json::json!({"id":p.id,"page":p.page,"author":p.author,
                        "ts":p.ts,"expires_ts":p.expires_ts,"body":p.body})
            })
            .collect::<Vec<_>>();
        Ok(serde_json::json!({"pages":effective_wiki_map(doc,now),
                    "moderator":self.binding.founder, "targets":management::page_targets(doc,now), "meta":read_wiki_meta(doc), "reviewDays":read_wiki_review_days(doc),
                    "pending":pending,"history":history})
        .to_string())
    }
}
impl NativeWikiReply {
    /// A local scheduling hint for a settled profile save or accepted update. Export rechecks
    /// the current occupant and membership; the slot itself grants no access.
    pub fn profile_publication_slot(&self) -> Option<u8> {
        self.profile_slot
    }
    /// Borrow ciphertext under its original ledger payment. The network lane
    /// must independently recheck its governing scope at physical submission.
    pub fn founder_packet(&self) -> Option<&catcoms_sync::workspace_wiki::FounderWikiPacket> {
        if self.mount.is_cancelled() || self.caller.is_cancelled() {
            None
        } else {
            self.network.as_ref()
        }
    }

    /// Replay and serialize after returning the original group's runtime loan.
    /// The captured group cannot service another peer while that loan is held.
    pub fn materialize(mut self) -> Result<Self, AppError> {
        if self.caller.is_cancelled() || self.mount.is_cancelled() {
            return Err(refused());
        }
        if let Some(read) = self.read.take() {
            self.json = read.render()?;
        }
        Ok(self)
    }

    pub(in crate::store) fn bind_member(
        &mut self,
        gate: catcoms_sync::owner_v2::V2MemberPublicationObservation,
    ) {
        self.membership = Some(gate);
    }

    /// Negative-only observation for queued chunk writes. Only with_publication
    /// synchronizes the actual file link or renderer reply with membership loss.
    pub fn is_current(&self) -> bool {
        !self.mount.is_cancelled()
            && !self.caller.is_cancelled()
            && self
                .membership
                .as_ref()
                .is_none_or(|gate| gate.is_current_cached())
    }

    /// Stop a paid remote file attempt when its original caller, mount, or
    /// membership retires. Membership exposes bounded, negative observations.
    pub async fn retired(&self, clock: &impl catcoms_rt::Clock) {
        let mut caller = self.caller.clone();
        let mut mount = self.mount.clone();
        while self.is_current() {
            tokio::select! {
                _ = caller.cancelled() => return,
                _ = mount.cancelled() => return,
                _ = clock.sleep(std::time::Duration::from_millis(100)), if self.membership.is_some() => {}
            }
        }
    }

    /// Deliver inside the original membership and desktop publication guards.
    /// Keep the encrypted read and reply charges until the resolver returns.
    pub fn with_publication<T>(
        mut self,
        publish: impl FnOnce(String) -> T,
    ) -> Result<T, crate::store::V2MemberSaveRefusal> {
        let json = std::mem::take(&mut self.json);
        self.with_current(|| publish(json))
    }

    /// Take the effects of a successful `ReceiveDocument` reply and release
    /// its working-set payment. An ordinary equal replay has no pending effects.
    pub fn into_received_change(self) -> Option<NativeWorkspaceChange> {
        if !self.received_change || self.network.is_some() || self.read.is_some() {
            return None;
        }
        Some(NativeWorkspaceChange {
            profile_slot: self.profile_slot,
            membership: self.membership,
            caller: self.caller,
            mount: self.mount,
        })
    }

    /// Use the same membership fence through the final OS reveal or other local
    /// publication while the caller holds the window generation's commit guard.
    pub fn with_current<T>(
        &self,
        publish: impl FnOnce() -> T,
    ) -> Result<T, crate::store::V2MemberSaveRefusal> {
        use crate::store::V2MemberSaveRefusal as Refusal;
        with_workspace_publication(self.membership.as_ref(), &self.caller, &self.mount, || {
            if self.network.is_some() || self.read.is_some() {
                Err(Refusal::Stale)
            } else {
                Ok(publish())
            }
        })
    }
}

fn with_workspace_publication<T>(
    gate: Option<&catcoms_sync::owner_v2::V2MemberPublicationObservation>,
    caller: &catcoms_rt::RequestCancellation,
    mount: &catcoms_rt::RequestCancellation,
    publish: impl FnOnce() -> Result<T, crate::store::V2MemberSaveRefusal>,
) -> Result<T, crate::store::V2MemberSaveRefusal> {
    use crate::store::V2MemberSaveRefusal as Refusal;
    let send = || {
        if caller.is_cancelled() || mount.is_cancelled() {
            return Err(Refusal::Stale);
        }
        publish()
    };
    match gate {
        // A transient reader or fence conflict can follow a successful commit.
        // A retry can use the original scope only while it remains current.
        Some(gate) => gate.with_workspace_publication(send).map_err(|_| {
            if gate.is_current_cached() && !caller.is_cancelled() && !mount.is_cancelled() {
                Refusal::Busy
            } else {
                Refusal::Stale
            }
        })?,
        None => send(),
    }
}

impl<'a> NativeWikiAction<'a> {
    pub(in crate::store) fn kind(self) -> WorkspaceDocument {
        match self {
            Self::ExportFounderDocument(kind, ..) | Self::ReceiveDocument(kind, ..) => kind,
            Self::PeerRoutes(_)
            | Self::Studio(_)
            | Self::Read { .. }
            | Self::Manage(..)
            | Self::Save { .. } => WorkspaceDocument::Wiki,
            Self::Profiles | Self::Profile(_) | Self::SetProfile(_) => WorkspaceDocument::Profiles,
            Self::Files | Self::File(_) => WorkspaceDocument::Files,
            Self::Announcements | Self::Announcement(..) => WorkspaceDocument::Announcements,
            _ => WorkspaceDocument::Calendar,
        }
    }
    /// Both document views can be rendered after giving back the member runtime loan.
    pub(in crate::store) fn read(self) -> Option<Option<&'a str>> {
        match self {
            Self::Read { history } => Some(history),
            Self::Files | Self::Events | Self::Announcements => Some(None),
            _ => None,
        }
    }
    pub(in crate::store) fn run(
        self,
        store: &ServerStore,
        binding: &WikiBinding,
        replica: &mut WikiReplica,
        now: u64,
        caller: &catcoms_rt::RequestCancellation,
        save: impl FnOnce(
            &mut EncryptedDoc,
            catcoms_sync::workspace_wiki::WorkspaceEdit<'_>,
        ) -> Result<catcoms_sync::workspace_wiki::WikiSaveResult, AppError>,
    ) -> Result<(NativeWikiReply, bool), AppError> {
        use catcoms_replication::wiki::*;
        use catcoms_sync::workspace_wiki::{WorkspaceWikiSave, MAX_PAGE_BYTES};
        let pool = &store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?
            .current
            .archive
            .pending
            .pool;
        use catcoms_sync::workspace_wiki::WorkspaceEdit;
        let bytes = match self {
            Self::File(job) => {
                job.validate_input_payment(pool)?;
                job.work_bytes()
            }
            _ => 1024,
        };
        let payment = pool.try_reserve_classified(bytes, || AppError::ChatV2RegistryBusy)?;
        let bound;
        let edit = match self {
            Self::File(request) => {
                let saved = request.reads_transfers().then(|| {
                    // The complete member binding authenticates the list contents. A
                    // rejoin or UI row reuse cannot inherit a previous member's paths.
                    let number = u64::from_be_bytes(binding.id[..8].try_into().unwrap());
                    store.load_saved_files(number, &binding.id)
                });
                bound = files::BoundFileJob {
                    caller,
                    request,
                    binding,
                    store,
                    blobs: store.workspace_file_store(binding)?,
                    now,
                    saved,
                };
                WorkspaceEdit::FileOperation(&bound)
            }
            Self::Save {
                page,
                target,
                body,
                token,
            } if body.len() <= MAX_PAGE_BYTES => WorkspaceEdit::Wiki(WorkspaceWikiSave {
                target,
                page: WikiPageName::parse(page).map_err(AppError::Invalid)?,
                body,
                request: token,
                now,
            }),
            Self::Manage(command, token, _) => WorkspaceEdit::ManageWiki(command, token, now),
            Self::Announcement(edit, token) => WorkspaceEdit::Announcement(edit, token, now),
            Self::CreateEvent(draft, token) => WorkspaceEdit::CreateEvent(draft, token, now),
            Self::DeleteEvent(id, version) => WorkspaceEdit::DeleteEvent(id, version),
            _ => return Err(refused()),
        };
        let target_receipt = matches!(self, Self::Save { .. } | Self::Manage(_, _, true));
        let saved = save(&mut replica.doc, edit)?;
        Ok((
            NativeWikiReply {
                profile_slot: None,
                received_change: false,
                network: saved.network,
                json: if target_receipt {
                    serde_json::json!({"proposed":saved.proposed,"target":saved.body_target})
                        .to_string()
                } else {
                    saved.proposed.to_string()
                },
                read: None,
                membership: None,
                caller: caller.clone(),
                mount: store.chat_mount.observer(),
                _payment: payment,
            },
            saved.changed,
        ))
    }
}

/// Derived only from the original selected group, profile, member Admission and
/// complete signer. Governing head and epoch change on legitimate Adds, so
/// neither belongs in the filename. A same-key rejoin has a different Admission.
#[derive(Clone)]
pub(in crate::store) struct WikiBinding {
    members: Vec<([u8; 32], [u8; 32])>,
    founder: bool,
    admission: [u8; 32],
    authority: [u8; 32],
    id: [u8; 32],
    group: Vec<u8>,
    profile: [u8; 32],
    device: DeviceId,
    kind: WorkspaceDocument,
}

impl WikiBinding {
    pub(in crate::store) fn group(&self) -> &[u8] {
        &self.group
    }
    /// The selected profile pins the policy writer even on an ordinary member.
    /// This is projection authority only; the local vault binding stays stable.
    pub(in crate::store) fn with_authority(mut self, founder: [u8; 32]) -> Self {
        self.authority = founder;
        self
    }
    pub(in crate::store) fn for_founder(mut self) -> Self {
        self.founder = true;
        self
    }

    pub(in crate::store) fn for_document(mut self, kind: WorkspaceDocument) -> Self {
        self.kind = kind;
        if kind == WorkspaceDocument::Profiles {
            self.id = blake3::derive_key("mewtual/workspace/profiles/member/v1", &self.id);
        } else if kind == WorkspaceDocument::Files {
            self.id = blake3::derive_key("mewtual/workspace/file-index/member/v1", &self.id);
        } else if kind == WorkspaceDocument::Announcements {
            self.id = blake3::derive_key("mewtual/workspace/announcements/member/v1", &self.id);
        } else if kind == WorkspaceDocument::Calendar {
            self.id = blake3::derive_key("mewtual/workspace/calendar/member/v1", &self.id);
        }
        self
    }
    fn format(&self) -> &'static [u8] {
        match self.kind {
            WorkspaceDocument::Profiles => b"mewtual/workspace/profiles/v1",
            WorkspaceDocument::Files => b"mewtual/workspace/file-index/v1",
            WorkspaceDocument::Wiki => FORMAT,
            WorkspaceDocument::Announcements => b"mewtual/workspace/announcements/v1",
            WorkspaceDocument::Calendar => b"mewtual/workspace/calendar/v1",
        }
    }
    pub(in crate::store) fn new(
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        signer: &[u8; 32],
    ) -> Result<Self, AppError> {
        if group.is_empty() || group.len() > catcoms_replication::chat::MAX_GROUP_ID_BYTES {
            return Err(refused());
        }
        let mut hash = blake3::Hasher::new_derive_key("mewtual/workspace/wiki/member/v1");
        hash.update(profile)
            .update(admission)
            .update(signer)
            .update(group);
        Ok(Self {
            members: vec![(*admission, *signer)],
            founder: false,
            admission: *admission,
            authority: *signer,
            id: *hash.finalize().as_bytes(),
            group: group.to_vec(),
            profile: *profile,
            device: DeviceId::from_public_key_bytes(signer),
            kind: WorkspaceDocument::Wiki,
        })
    }
}

/// This value never crosses IPC. A mutation operates on a detached candidate.
/// An error after editing or signing therefore cannot alter the selected copy.
pub(in crate::store) struct WikiReplica {
    pub(in crate::store) doc: EncryptedDoc,
    submitted: usize,
}

impl WikiReplica {
    /// Founder and ordinary receivers enforce the selected index's same upload
    /// limit. Historical founder receipts remain verifiable after policy changes.
    pub(in crate::store) fn receive_original(
        &mut self,
        original: catcoms_sync::workspace_wiki::WorkspaceOriginal,
    ) -> Result<(bool, bool), AppError> {
        if original
            .file_size()
            .is_some_and(|size| size > crate::read_file_size_limit(self.doc.doc()))
        {
            return Err(refused());
        }
        let changed = original.apply(&mut self.doc).map_err(|_| refused())?;
        Ok((changed, changed))
    }
    fn encode(&mut self, binding: &WikiBinding) -> Result<Zeroizing<Vec<u8>>, AppError> {
        if self.doc.doc_type() != binding.kind.doc_type()
            || self.doc.doc_id() != 0
            || self.submitted > self.doc.op_count()
        {
            return Err(refused());
        }
        let snapshot = self
            .doc
            .workspace_document_log_scoped(binding.kind, Some(&binding.authority))
            .map_err(|_| refused())?;
        // frame() contributes the 24-byte nonce plus the 16-byte AEAD tag.
        if snapshot.len() > MAX_RECORD - (40 + 4 + binding.format().len() + 4 + 32 + 4 + 4) {
            return Err(AppError::Invalid("The local Wiki replica is full.".into()));
        }
        let mut out = Encoder::new();
        out.put_bytes(binding.format()).map_err(|_| refused())?;
        out.put_bytes(&binding.id).map_err(|_| refused())?;
        out.put_u32(u32::try_from(self.submitted).map_err(|_| refused())?);
        out.put_bytes(&snapshot).map_err(|_| refused())?;
        Ok(Zeroizing::new(out.finish()))
    }

    fn record<'a>(plain: &'a [u8], binding: &WikiBinding) -> Result<(&'a [u8], usize), AppError> {
        let mut input = Decoder::new(plain);
        if input.get_bytes().map_err(|_| refused())? != binding.format()
            || input.get_bytes().map_err(|_| refused())? != binding.id
        {
            return Err(refused());
        }
        let submitted = input.get_u32().map_err(|_| refused())? as usize;
        let snapshot = input.get_bytes().map_err(|_| refused())?;
        input.finish().map_err(|_| refused())?;
        Ok((snapshot, submitted))
    }
    fn decode(plain: &[u8], binding: &WikiBinding) -> Result<Self, AppError> {
        let (snapshot, submitted) = Self::record(plain, binding)?;
        let doc = EncryptedDoc::restore_workspace_document_log(
            binding.kind,
            snapshot,
            &binding.device,
            &binding.group,
            &binding.profile,
        )
        .map_err(|_| refused())?;
        if doc.doc_type() != binding.kind.doc_type()
            || doc.doc_id() != 0
            || submitted > doc.op_count()
        {
            return Err(refused());
        }
        Ok(Self { doc, submitted })
    }
}

/// A single membership worker retains one paid, authenticated, immutable vault
/// journal. Its offset table never holds an Automerge projection or signing key.
#[derive(Default)]
pub struct NativeWorkspaceJournal {
    index: std::sync::Mutex<Option<JournalIndex>>,
    notices: NativeWorkspaceNotices,
}
/// Row-scoped pending invalidations survive an epoch change without retaining originals.
#[derive(Clone, Default)]
pub struct NativeWorkspaceNotices(std::sync::Arc<WorkspaceNotices>);
#[derive(Default)]
struct WorkspaceNotices {
    journal: std::sync::Mutex<std::collections::BTreeSet<[u8; 32]>>,
    profiles: std::sync::Mutex<profiles::PendingReceives>,
}
catcoms_rt::redacted_debug! {NativeWorkspaceNotices;}
impl NativeWorkspaceJournal {
    pub fn with_notices(notices: NativeWorkspaceNotices) -> Self {
        Self {
            index: Default::default(),
            notices,
        }
    }
    /// A visible rename can precede a failed directory flush. Notify the open
    /// pane once when that original is later found in the settled journal.
    pub(in crate::store) fn finish_receive(
        &self,
        hash: [u8; 32],
        result: Result<bool, AppError>,
    ) -> Result<bool, AppError> {
        let mut pending = self
            .notices
            .0
            .journal
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match result {
            Err(error @ AppError::CommittedButNotDurable(_)) => {
                if pending.len() < 2048 {
                    pending.insert(hash);
                }
                Err(error)
            }
            Ok(changed) => Ok(pending.remove(&hash) || changed),
            Err(error) => Err(error),
        }
    }
}
catcoms_rt::redacted_debug! { NativeWorkspaceJournal; }

struct JournalIndex {
    binding: [u8; 32],
    named: Option<JournalFile>,
    plain: Zeroizing<Vec<u8>>,
    entries: Vec<std::ops::Range<usize>>,
    hashes: std::collections::BTreeSet<[u8; 32]>,
    _payment: crate::store::critical_namespaces::read_pool::CatalogReadReservation,
    _lease: catcoms_storage::vault::VaultPhysicalWorkLease,
}
struct JournalFile {
    file: std::fs::File,
    id: catcoms_storage::kept::SessionId,
    #[cfg(unix)]
    change: (i64, i64),
}
impl JournalFile {
    fn pin(path: &std::path::Path) -> Result<Self, AppError> {
        #[cfg(windows)]
        let file = {
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true);
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
            };
            // Keep the original contents immutable while permitting our ordinary
            // atomic replacement. An existing writable handle prevents this pin.
            opts.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
            opts.open(path).map_err(|e| AppError::Io(e.to_string()))?
        };
        #[cfg(unix)]
        let file = std::fs::File::from(
            rustix::fs::open(
                path,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NONBLOCK
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )
            .map_err(|e| AppError::Io(e.to_string()))?,
        );
        #[cfg(not(any(windows, unix)))]
        let file = std::fs::File::open(path).map_err(|e| AppError::Io(e.to_string()))?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(refused());
        }
        let id =
            catcoms_storage::kept::session_id(&file).map_err(|e| AppError::Io(e.to_string()))?;
        #[cfg(unix)]
        let change = Self::stamp(&file).ok_or_else(refused)?;
        let this = Self {
            file,
            id,
            #[cfg(unix)]
            change,
        };
        this.current(path).then_some(this).ok_or_else(refused)
    }
    #[cfg(unix)]
    fn stamp(file: &std::fs::File) -> Option<(i64, i64)> {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata().ok()?;
        Some((m.ctime(), m.ctime_nsec()))
    }
    fn current(&self, path: &std::path::Path) -> bool {
        if super::v2_member_outbox::fs::require_same_name(path, &self.file, self.id).is_err() {
            return false;
        }
        #[cfg(unix)]
        {
            return Self::stamp(&self.file) == Some(self.change);
        }
        #[cfg(windows)]
        {
            true
        }
        #[cfg(not(any(windows, unix)))]
        {
            false
        }
    }
}
impl JournalIndex {
    fn current(&self, path: &std::path::Path) -> bool {
        match &self.named {
            None => matches!(observe(path), Ok(Presence::Absent)),
            Some(file) => file.current(path),
        }
    }
}

impl ServerStore {
    fn with_workspace_journal<T>(
        &self,
        binding: &WikiBinding,
        cache: &NativeWorkspaceJournal,
        mut require: impl FnMut() -> Result<(), AppError>,
        issue: impl FnOnce(&JournalIndex) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        require()?;
        let mut locked = cache
            .index
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        let _writer = self
            .workspace_wiki_writer
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        let (path, key) = self.wiki_record(binding)?;
        if !locked
            .as_ref()
            .is_some_and(|index| index.binding == binding.id && index.current(&path))
        {
            *locked = None;
            let pool = self
                .governance_layout_policy
                .as_ref()
                .map(|p| &p.current.archive.pending.pool)
                .or(self.catalog_read_pool.as_ref())
                .ok_or_else(refused)?;
            let payment =
                pool.try_reserve_classified(2 * MAX_RECORD, || AppError::ChatV2RegistryBusy)?;
            let _transient =
                pool.try_reserve_classified(3 * MAX_RECORD, || AppError::ChatV2RegistryBusy)?;
            let lease = self._session.retain_for_physical_work();
            let mut index = JournalIndex {
                binding: binding.id,
                named: None,
                plain: Zeroizing::new(Vec::new()),
                entries: Vec::new(),
                hashes: Default::default(),
                _payment: payment,
                _lease: lease,
            };
            if observe(&path)? == Presence::Present {
                let pin = JournalFile::pin(&path)?;
                // Read the handle already opened without following special files.
                // Reopening the pathname could block on a substituted Unix FIFO.
                use std::io::Read;
                let file = pin
                    .file
                    .try_clone()
                    .map_err(|e| AppError::Io(e.to_string()))?;
                let id = pin.id;
                let mut raw = Zeroizing::new(Vec::new());
                (&file)
                    .take((MAX_RECORD + 1) as u64)
                    .read_to_end(&mut raw)
                    .map_err(|e| AppError::Io(e.to_string()))?;
                if raw.is_empty() || raw.len() > MAX_RECORD {
                    return Err(refused());
                }
                index.plain = Zeroizing::new(unseal(&key, &unframe(&raw)?)?);
                let (snapshot, submitted) = WikiReplica::record(&index.plain, binding)?;
                let mut input = Decoder::new(snapshot);
                let count = input.get_u32().map_err(|_| refused())? as usize;
                if count > 2048 || submitted > count {
                    return Err(refused());
                }
                index.entries.reserve_exact(count);
                let base = index.plain.as_ptr() as usize;
                for _ in 0..count {
                    let part = input.get_bytes().map_err(|_| refused())?;
                    let start = part.as_ptr() as usize - base;
                    index.entries.push(start..start + part.len());
                    index.hashes.insert(*blake3::hash(part).as_bytes());
                }
                input.finish().map_err(|_| refused())?;
                let mut held = (file, id);
                if id != pin.id || !pin.current(&path) {
                    return Err(refused());
                }
                require_exact_held(&path, &mut held, &raw)?;
                // A previous replacement may have returned a durability error.
                // Settle this exact file once before issuing it to a peer.
                sync_directory(&self.dir)
                    .map_err(|e| AppError::CommittedButNotDurable(e.to_string()))?;
                index.named = Some(pin);
            }
            *locked = Some(index);
        }
        require()?;
        let index = locked.as_ref().ok_or_else(refused)?;
        let out = issue(index)?;
        if !index.current(&path) {
            *locked = None;
            return Err(AppError::ChatV2RegistryBusy);
        }
        require()?;
        Ok(out)
    }

    pub(in crate::store) fn has_workspace_original(
        &self,
        binding: &WikiBinding,
        journal: &NativeWorkspaceJournal,
        require: &mut dyn FnMut() -> Result<(), AppError>,
        hash: &[u8; 32],
    ) -> Result<bool, AppError> {
        self.with_workspace_journal(binding, journal, require, |index| {
            Ok(index.hashes.contains(hash))
        })
    }

    /// Foreground edits need a materialized CRDT candidate. Historical publication
    /// needs just one verified original at its stable offset in the captured log.
    pub(in crate::store) fn run_selected_workspace<R: CryptoRngCore>(
        &self,
        binding: &WikiBinding,
        mut require: impl FnMut() -> Result<(), AppError>,
        request: WikiRequest<'_>,
        rng: &mut R,
        issue: impl FnOnce(
            Option<&mut EncryptedDoc>,
            catcoms_sync::workspace_wiki::WorkspaceEdit<'_>,
            &mut R,
        ) -> Result<catcoms_sync::workspace_wiki::WikiSaveResult, AppError>,
    ) -> Result<NativeWikiReply, AppError> {
        let WikiRequest {
            action,
            caller,
            now,
        } = request;
        if binding.kind == WorkspaceDocument::Profiles {
            return self.run_profile(binding, require, request, rng, issue);
        }
        if let NativeWikiAction::PeerRoutes(config) = action {
            let pool = &self
                .governance_layout_policy
                .as_ref()
                .ok_or_else(refused)?
                .current
                .archive
                .pending
                .pool;
            let payment = pool.try_reserve_classified(
                6 * catcoms_net::MemberDiscovery::MAX_CACHE_BYTES + 4096,
                || AppError::ChatV2RegistryBusy,
            )?;
            self.sync_peer_routes(binding, config, now, rng, &mut require)?;
            return Ok(NativeWikiReply {
                profile_slot: None,
                received_change: false,
                network: None,
                json: String::new(),
                read: None,
                membership: None,
                caller: caller.clone(),
                mount: self.chat_mount.observer(),
                _payment: payment,
            });
        }
        if let Some(history) = action.read() {
            return self.capture_wiki_read(binding, require, history, now, caller);
        }
        if let NativeWikiAction::ReceiveDocument(kind, journal, wire) = action {
            if binding.kind != kind {
                return Err(refused());
            }
            require()?;
            let pool = &self
                .governance_layout_policy
                .as_ref()
                .ok_or_else(refused)?
                .current
                .archive
                .pending
                .pool;
            let payment =
                pool.try_reserve_classified(4 * 1024 * 1024, || AppError::ChatV2RegistryBusy)?;
            let mut opened = std::sync::OnceLock::new();
            issue(
                None,
                catcoms_sync::workspace_wiki::WorkspaceEdit::OpenDocument(kind, wire, now, &opened),
                rng,
            )?;
            let original = opened.take().ok_or_else(refused)?;
            let hash = original.hash();
            let changed = if self.has_workspace_original(binding, journal, &mut require, &hash)? {
                journal.finish_receive(hash, Ok(false))?
            } else {
                let saved = self.with_workspace_wiki(binding, &mut require, rng, |replica, _| {
                    replica.receive_original(original)
                });
                journal.finish_receive(hash, saved)?
            };
            require()?;
            return Ok(NativeWikiReply {
                profile_slot: None,
                received_change: changed,
                network: None,
                json: changed.to_string(),
                read: None,
                membership: None,
                caller: caller.clone(),
                mount: self.chat_mount.observer(),
                _payment: payment,
            });
        }
        if let NativeWikiAction::ExportFounderDocument(kind, cache, position) = action {
            if binding.kind != kind {
                return Err(refused());
            }
            let pool = &self
                .governance_layout_policy
                .as_ref()
                .ok_or_else(refused)?
                .current
                .archive
                .pending
                .pool;
            let payment = pool
                .try_reserve_classified(2 * catcoms_rt::MAX_PUBLISH_ONCE_BYTES + 4096, || {
                    AppError::ChatV2RegistryBusy
                })?;
            return self.with_workspace_journal(binding, cache, require, |index| {
                let bytes = index
                    .entries
                    .get(position)
                    .map(|range| &index.plain[range.clone()]);
                let saved = issue(
                    None,
                    catcoms_sync::workspace_wiki::WorkspaceEdit::ExportFounderDocument(
                        kind,
                        bytes,
                        index.entries.len(),
                    ),
                    rng,
                )?;
                Ok(NativeWikiReply {
                    profile_slot: None,
                    received_change: false,
                    network: saved.network,
                    json: String::new(),
                    read: None,
                    membership: None,
                    caller: caller.clone(),
                    mount: self.chat_mount.observer(),
                    _payment: payment,
                })
            });
        }
        self.run_workspace_edit(
            binding,
            require,
            WikiRequest {
                action,
                now,
                caller,
            },
            rng,
            issue,
        )
    }

    pub(in crate::store) fn run_workspace_edit<R: CryptoRngCore>(
        &self,
        binding: &WikiBinding,
        mut require: impl FnMut() -> Result<(), AppError>,
        request: WikiRequest<'_>,
        rng: &mut R,
        issue: impl FnOnce(
            Option<&mut EncryptedDoc>,
            catcoms_sync::workspace_wiki::WorkspaceEdit<'_>,
            &mut R,
        ) -> Result<catcoms_sync::workspace_wiki::WikiSaveResult, AppError>,
    ) -> Result<NativeWikiReply, AppError> {
        let WikiRequest {
            action,
            now,
            caller,
        } = request;
        if let NativeWikiAction::Studio(request) = action {
            require()?;
            let pool = &self
                .governance_layout_policy
                .as_ref()
                .ok_or_else(refused)?
                .current
                .archive
                .pending
                .pool;
            let payment =
                pool.try_reserve_classified(32 * 1024 * 1024, || AppError::ChatV2RegistryBusy)?;
            let job = studio::StudioJob {
                before_use: Default::default(),
                request,
                store: self,
                binding,
                caller,
                now,
            };
            issue(
                None,
                catcoms_sync::workspace_wiki::WorkspaceEdit::StudioOperation(&job),
                rng,
            )?;
            require()?;
            if job.before_use.deferred() {
                return Err(AppError::ChatV2RegistryBusy);
            }
            return Ok(NativeWikiReply {
                profile_slot: None,
                received_change: false,
                network: None,
                json: String::new(),
                read: None,
                membership: None,
                caller: caller.clone(),
                mount: self.chat_mount.observer(),
                _payment: payment,
            });
        }
        if matches!(&action,NativeWikiAction::File(job) if job.independent_of_index()) {
            require()?;
            let mut blank = WikiReplica {
                doc: EncryptedDoc::new(binding.kind.doc_type(), 0, &binding.device),
                submitted: 0,
            };
            let (reply, changed) =
                action.run(self, binding, &mut blank, now, caller, |doc, edit| {
                    issue(Some(doc), edit, rng)
                })?;
            if changed {
                return Err(refused());
            }
            require()?;
            return Ok(reply);
        }
        self.with_workspace_wiki(binding, require, rng, |replica, rng| {
            if binding.kind == WorkspaceDocument::Wiki {
                replica
                    .doc
                    .select_wiki_view(&binding.authority)
                    .map_err(|_| refused())?;
            }
            action.run(self, binding, replica, now, caller, |doc, edit| {
                issue(Some(doc), edit, rng)
            })
        })
    }
}

impl ServerStore {
    /// Open the canonical full-group namespace only after the member source has
    /// supplied its original group and signer. Concurrent transfers share its quota.
    pub(in crate::store) fn workspace_file_store(
        &self,
        binding: &WikiBinding,
    ) -> Result<WorkspaceBlobs, AppError> {
        if binding.kind != WorkspaceDocument::Files {
            return Err(refused());
        }
        let mut slots = self.workspace_files.lock().map_err(|_| refused())?;
        slots.retain(|_, (_, owner)| owner.strong_count() != 0);
        if let Some((device, blobs)) = slots.get(&binding.group) {
            if let Some(mounted) = blobs.upgrade() {
                if *device != binding.device {
                    return Err(AppError::ChatV2RegistryBusy);
                }
                return Ok(mounted);
            }
        }
        let mut blobs = self.blob_store(&hex::encode(&binding.group))?;
        blobs.configure_keep_scope(catcoms_storage::kept::KeepScope {
            group: binding.group.clone(),
            device: binding.device,
        })?;
        // Nothing from a previous process can claim one of its unpublished upload tokens.
        blobs.clear_staging()?;
        let blobs = std::sync::Arc::new(std::sync::Mutex::new(blobs));
        slots.insert(
            binding.group.clone(),
            (binding.device, std::sync::Arc::downgrade(&blobs)),
        );
        Ok(blobs)
    }

    /// Store only the bounded opaque restart cache on this original member's
    /// vault. A stale or unreadable cache does not obstruct live discovery.
    fn sync_peer_routes(
        &self,
        binding: &WikiBinding,
        config: &catcoms_net::MemberDiscovery,
        now: u64,
        rng: &mut impl CryptoRngCore,
        require: &mut impl FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let _lease = self._session.retain_for_physical_work();
        let _writer = self
            .workspace_wiki_writer
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        require()?;
        let (_, member_key) = self.wiki_record(binding)?;
        let key = Zeroizing::new(blake3::derive_key(
            "mewtual/chat-v2/verified-peer-routes/v1",
            &*member_key,
        ));
        let path = self
            .dir
            .join(format!("member-routes-{}.bin", hex::encode(binding.id)));
        if config.needs_restore() {
            let bytes = match observe(&path)? {
                Presence::Absent => Vec::new(),
                Presence::Present => {
                    let maximum = catcoms_net::MemberDiscovery::MAX_CACHE_BYTES + 128;
                    let length = std::fs::symlink_metadata(&path)
                        .map_err(|e| AppError::Io(e.to_string()))?
                        .len();
                    if length == 0 || length > maximum as u64 {
                        Vec::new()
                    } else {
                        // A sharing violation or replacement in progress must leave
                        // restore pending. Only a conclusively malformed local hint
                        // can be discarded before this process has another route.
                        let (file, id, raw) = read_bounded_held(&path, maximum, false)?;
                        require_exact_held(&path, &mut (file, id), &raw)?;
                        unframe(&raw)
                            .ok()
                            .and_then(|blob| unseal(&key, &blob).ok())
                            .unwrap_or_default()
                    }
                }
            };
            require()?;
            config.restore_cache(&bytes, now);
        }
        if let Some((revision, bytes)) = config.cache_snapshot() {
            let sealed = frame(&seal(&key, &bytes, rng)?);
            atomic_write_checked(
                &path,
                &sealed,
                |_, _| {},
                |_| {
                    observe(&path)?;
                    require()
                },
                sync_directory,
            )?;
            config.saved_cache(revision);
        }
        require()
    }

    fn wiki_record(
        &self,
        binding: &WikiBinding,
    ) -> Result<(std::path::PathBuf, Zeroizing<[u8; 32]>), AppError> {
        let vault = Zeroizing::new(self.keys.db_key()?);
        let domain = Zeroizing::new(blake3::derive_key(
            "mewtual/workspace/wiki/storage-key/v1",
            &vault[..],
        ));
        let key = Zeroizing::new(*blake3::keyed_hash(&domain, &binding.id).as_bytes());
        let path = self.dir.join(format!(
            "workspace-{}-{}.bin",
            match binding.kind {
                WorkspaceDocument::Profiles => "profiles",
                WorkspaceDocument::Files => "files",
                WorkspaceDocument::Wiki => "wiki",
                WorkspaceDocument::Announcements => "announcements",
                WorkspaceDocument::Calendar => "calendar",
            },
            hex::encode(binding.id)
        ));
        Ok((path, key))
    }

    /// Briefly hold the physical writer to authenticate one bounded record.
    /// The detached work holds its own capacity through the final UI reply.
    pub(in crate::store) fn capture_wiki_read(
        &self,
        binding: &WikiBinding,
        mut require: impl FnMut() -> Result<(), AppError>,
        history: Option<&str>,
        now: u64,
        caller: &catcoms_rt::RequestCancellation,
    ) -> Result<NativeWikiReply, AppError> {
        let _lease = self._session.retain_for_physical_work();
        let pool = &self
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?
            .current
            .archive
            .pending
            .pool;
        let payment =
            pool.try_reserve_classified(24 * MAX_RECORD, || AppError::ChatV2RegistryBusy)?;
        let _writer = self
            .workspace_wiki_writer
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        require()?;
        let (path, key) = self.wiki_record(binding)?;
        let log = match observe(&path)? {
            Presence::Absent => None,
            Presence::Present => {
                let (file, id, raw) = read_bounded_held(&path, MAX_RECORD, false)?;
                let plain = Zeroizing::new(unseal(&key, &unframe(&raw)?)?);
                require_exact_held(&path, &mut (file, id), &raw)?;
                Some(plain)
            }
        };
        require()?;
        Ok(NativeWikiReply {
            profile_slot: None,
            received_change: false,
            network: None,
            json: String::new(),
            read: Some(WikiRead {
                files: (binding.kind == WorkspaceDocument::Files)
                    .then(|| self.workspace_file_store(binding))
                    .transpose()?,
                log,
                binding: binding.clone(),
                history: history.map(str::to_owned),
                now,
            }),
            membership: None,
            caller: caller.clone(),
            mount: self.chat_mount.observer(),
            _payment: payment,
        })
    }

    /// The host holds its checked native row and passes its original retirement
    /// check. Serialize local read-modify-write even across background and UI
    /// callers. The physical vault session keeps a second process from racing it.
    /// A duplicate operation returns its projection without replacing the file.
    pub(in crate::store) fn with_workspace_wiki<T, R: CryptoRngCore>(
        &self,
        binding: &WikiBinding,
        mut require_selected: impl FnMut() -> Result<(), AppError>,
        rng: &mut R,
        apply: impl FnOnce(&mut WikiReplica, &mut R) -> Result<(T, bool), AppError>,
    ) -> Result<T, AppError> {
        // The elected host pays before reading or replaying a sealed replica.
        // Unit-only standalone stores lack governance policy; use their ordinary
        // catalog pool so test and production operations share the same debit.
        let pool = self
            .governance_layout_policy
            .as_ref()
            .map(|policy| &policy.current.archive.pending.pool)
            .or(self.catalog_read_pool.as_ref())
            .ok_or_else(refused)?;
        let _work = pool.try_reserve_classified(8 * MAX_RECORD, || AppError::ChatV2RegistryBusy)?;
        let _lease = self._session.retain_for_physical_work();
        let _writer = self
            .workspace_wiki_writer
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        require_selected()?;
        let (path, key) = self.wiki_record(binding)?;
        let mut previous = None;
        let mut replica = match observe(&path)? {
            Presence::Absent => WikiReplica {
                doc: EncryptedDoc::new(binding.kind.doc_type(), 0, &binding.device),
                submitted: 0,
            },
            Presence::Present => {
                let (file, identity, raw) = read_bounded_held(&path, MAX_RECORD, false)?;
                let plain = Zeroizing::new(unseal(&key, &unframe(&raw)?)?);
                let result = WikiReplica::decode(&plain, binding)?;
                let mut held = (file, identity);
                require_exact_held(&path, &mut held, &raw)?;
                // A prior replacement can be visible after its directory flush
                // failed. A duplicate retry may acknowledge only a settled name.
                sync_directory(&self.dir)
                    .map_err(|e| AppError::CommittedButNotDurable(e.to_string()))?;
                previous = Some((held, raw));
                result
            }
        };
        require_selected()?;
        let (result, changed) = apply(&mut replica, rng)?;
        if changed {
            if binding.kind == WorkspaceDocument::Files {
                // Retire already-paid peer reads before a listing can be replaced or removed.
                self.workspace_file_generation
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            let plain = replica.encode(binding)?;
            let bytes = frame(&seal(&key, &plain, rng)?);
            require_selected()?;
            atomic_write_checked(
                &path,
                &bytes,
                |_, _| {},
                |_| {
                    match &mut previous {
                        Some((held, original)) => require_exact_held(&path, held, original)?,
                        None if observe(&path)? != Presence::Absent => return Err(refused()),
                        None => {}
                    }
                    require_selected()
                },
                sync_directory,
            )?;
        }
        require_selected()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_mls::{MlsDevice, ServerGroup};
    use catcoms_replication::wiki::{read_wiki_map, write_wiki_page, WikiPageName};
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[cfg(windows)]
    #[test]
    fn peer_cache_retries_a_transient_read_on_the_same_mounted_registration() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(185);
        let pool = crate::store::CriticalCatalogReadPool::new(8 * MAX_RECORD).unwrap();
        let store =
            ServerStore::open_with_catalog_read_pool(dir.path(), b"peer-cache", &mut rng, pool)
                .unwrap();
        let binding = WikiBinding::new(&[1; 16], &[2; 32], &[3; 32], &[4; 32]).unwrap();
        let cfg = catcoms_net::MemberDiscovery::new(
            Default::default(),
            Zeroizing::new([5; 32]),
            b"local",
            std::sync::Arc::new(|_, _| None),
        )
        .unwrap();
        let (_, member_key) = store.wiki_record(&binding).unwrap();
        let key = blake3::derive_key("mewtual/chat-v2/verified-peer-routes/v1", &*member_key);
        let path = dir
            .path()
            .join(format!("member-routes-{}.bin", hex::encode(binding.id)));
        std::fs::write(&path, frame(&seal(&key, &[], &mut rng).unwrap())).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(store
            .sync_peer_routes(&binding, &cfg, 100, &mut rng, &mut || Ok(()))
            .is_err());
        assert!(cfg.needs_restore());
        drop(held);
        store
            .sync_peer_routes(&binding, &cfg, 101, &mut rng, &mut || Ok(()))
            .unwrap();
        assert!(!cfg.needs_restore());
    }

    #[test]
    fn wiki_reopens_with_exact_signed_history_and_refuses_foreign_or_damaged_records() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(17);
        let mut edit_rng = ChaCha20Rng::seed_from_u64(19);
        let device = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        let signer: [u8; 32] = device.public_key_bytes().try_into().unwrap();
        let binding = WikiBinding::new(group.group_id_ref(), &[1; 32], &[2; 32], &signer).unwrap();
        let file = dir
            .path()
            .join(format!("workspace-wiki-{}.bin", hex::encode(binding.id)));
        let store = ServerStore::open_with_catalog_read_pool(
            dir.path(),
            b"wiki storage test",
            &mut rng,
            crate::store::CriticalCatalogReadPool::new(16 * MAX_RECORD).unwrap(),
        )
        .unwrap();
        let first = store
            .with_workspace_wiki(
                &binding,
                || Ok(()),
                &mut rng,
                |r, _| {
                    assert_eq!(r.submitted, 0);
                    let (op, change) = r
                        .doc
                        .edit_tracked(&device, &group, &mut edit_rng, |doc| {
                            write_wiki_page(
                                doc,
                                WikiPageName::parse("Home").unwrap(),
                                "Plans for the weekend",
                            )
                        })
                        .unwrap();
                    Ok(((op, change), true))
                },
            )
            .unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(b"weekend".len()).any(|w| w == b"weekend"));
        drop(store);
        let reopened = ServerStore::open_with_catalog_read_pool(
            dir.path(),
            b"wiki storage test",
            &mut rng,
            crate::store::CriticalCatalogReadPool::new(16 * MAX_RECORD).unwrap(),
        )
        .unwrap();
        reopened
            .with_workspace_wiki(
                &binding,
                || Ok(()),
                &mut rng,
                |r, _| {
                    assert_eq!(r.submitted, 0);
                    assert_eq!(r.doc.op_count(), 1);
                    assert!(r.doc.knows_changes(&[first.1 .0]));
                    assert!(!r.doc.ingest(&first.0, &group, &device).unwrap());
                    assert_eq!(read_wiki_map(r.doc.doc())["Home"], "Plans for the weekend");
                    Ok(((), false))
                },
            )
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        // A full pass can publish while other reads have occupied every byte
        // except the index's original payment. A second decrypt would refuse.
        let journal = NativeWorkspaceJournal::default();
        let first_hash = reopened
            .with_workspace_journal(
                &binding,
                &journal,
                || Ok(()),
                |index| {
                    assert_eq!(index.entries.len(), 1);
                    Ok(*blake3::hash(&index.plain[index.entries[0].clone()]).as_bytes())
                },
            )
            .unwrap();
        let pool = reopened.catalog_read_pool.as_ref().unwrap();
        let used = pool.charged_for_test();
        let held = pool
            .try_reserve_classified(pool.capacity() - used, refused)
            .unwrap();
        for _ in 0..32 {
            assert!(reopened
                .has_workspace_original(&binding, &journal, &mut || Ok(()), &first_hash)
                .unwrap());
        }
        drop(held);
        let moved = dir.path().join("saved-wiki-test.bin");
        let replaced = reopened.with_workspace_journal(
            &binding,
            &journal,
            || Ok(()),
            |_| {
                std::fs::rename(&file, &moved).unwrap();
                std::fs::write(&file, &bytes).unwrap();
                Ok(())
            },
        );
        assert!(matches!(replaced, Err(AppError::ChatV2RegistryBusy)));
        assert!(reopened
            .has_workspace_original(&binding, &journal, &mut || Ok(()), &first_hash)
            .unwrap());
        drop(journal);
        let new_admission =
            WikiBinding::new(group.group_id_ref(), &[1; 32], &[3; 32], &signer).unwrap();
        let foreign = dir.path().join(format!(
            "workspace-wiki-{}.bin",
            hex::encode(new_admission.id)
        ));
        std::fs::write(&foreign, &bytes).unwrap();
        assert!(reopened
            .with_workspace_wiki(
                &new_admission,
                || Ok(()),
                &mut rng,
                |_, _| -> Result<((), bool), _> {
                    panic!("a copied record must never become a new admission's replica")
                }
            )
            .is_err());
        std::fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
        assert!(reopened
            .with_workspace_wiki(
                &binding,
                || Ok(()),
                &mut rng,
                |_, _| -> Result<((), bool), _> {
                    panic!("a damaged replica must never become an empty Wiki")
                }
            )
            .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_workspace_journal_pin_refuses_a_fifo_without_waiting_for_a_writer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &path,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR,
            0,
        )
        .unwrap();
        assert!(JournalFile::pin(&path).is_err());
    }
    #[test]
    fn an_uncertain_directory_flush_notifies_once_on_durable_receive_reconciliation() {
        let journal = NativeWorkspaceJournal::default();
        assert!(journal
            .finish_receive(
                [2; 32],
                Err(AppError::CommittedButNotDurable("interrupted".into()))
            )
            .is_err());
        assert!(!journal.finish_receive([3; 32], Ok(false)).unwrap());
        assert!(journal
            .finish_receive([2; 32], Err(AppError::ChatV2RegistryBusy))
            .is_err());
        assert!(journal.finish_receive([2; 32], Ok(false)).unwrap());
        assert!(!journal.finish_receive([2; 32], Ok(false)).unwrap());
    }

    #[test]
    fn received_change_releases_the_read_payment_and_keeps_the_original_negatives() {
        for retire_mount in [false, true] {
            let pool = crate::store::CriticalCatalogReadPool::new(128).unwrap();
            let (caller_stop, caller) = tokio::sync::watch::channel(false);
            let (mount_stop, mount) = tokio::sync::watch::channel(false);
            let reply = |received_change| NativeWikiReply {
                profile_slot: Some(3),
                received_change,
                network: None,
                json: "true".into(),
                read: None,
                membership: None,
                caller: catcoms_rt::RequestCancellation::new(caller.clone(), None),
                mount: catcoms_rt::RequestCancellation::new(mount.clone(), None),
                _payment: pool.try_reserve(128).unwrap(),
            };
            // The JSON alone, such as a boolean mutation reply, grants no effects.
            assert!(reply(false).into_received_change().is_none());
            let change = reply(true).into_received_change().unwrap();
            assert_eq!(pool.charged_for_test(), 0);
            assert_eq!(change.with_publication(std::convert::identity), Ok(Some(3)));
            if retire_mount {
                mount_stop.send_replace(true);
            } else {
                caller_stop.send_replace(true);
            }
            assert_eq!(
                change
                    .with_publication::<()>(|_| panic!("a retired completion reached publication")),
                Err(crate::store::V2MemberSaveRefusal::Stale)
            );
        }
    }
    #[test]
    fn wiki_refuses_an_unpaid_working_set_before_reading_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(57);
        let pool = crate::store::CriticalCatalogReadPool::new(8 * MAX_RECORD).unwrap();
        let _other_reader = pool.try_reserve_classified(MAX_RECORD, refused).unwrap();
        let store =
            ServerStore::open_with_catalog_read_pool(dir.path(), b"pool test", &mut rng, pool)
                .unwrap();
        let binding = WikiBinding::new(b"group", &[1; 32], &[2; 32], &[3; 32]).unwrap();
        let path = dir
            .path()
            .join(format!("workspace-wiki-{}.bin", hex::encode(binding.id)));
        std::fs::write(path, b"unreadable record").unwrap();
        let result = store.with_workspace_wiki(
            &binding,
            || Ok(()),
            &mut rng,
            |_, _| -> Result<((), bool), AppError> {
                panic!("memory must be admitted before replay");
            },
        );
        assert!(matches!(result, Err(AppError::ChatV2RegistryBusy)));
    }

    #[test]
    fn wiki_cancellation_or_edit_failure_preserves_the_previous_disk_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(23);
        let store = ServerStore::open_with_catalog_read_pool(
            dir.path(),
            b"wiki cancellation",
            &mut rng,
            crate::store::CriticalCatalogReadPool::new(16 * MAX_RECORD).unwrap(),
        )
        .unwrap();
        let binding = WikiBinding::new(b"group", &[1; 32], &[2; 32], &[3; 32]).unwrap();
        let file = dir
            .path()
            .join(format!("workspace-wiki-{}.bin", hex::encode(binding.id)));
        let live = std::cell::Cell::new(true);
        let require = || live.get().then_some(()).ok_or_else(refused);
        assert!(store
            .with_workspace_wiki(&binding, require, &mut rng, |_, _| {
                live.set(false);
                Ok(((), true))
            })
            .is_err());
        assert!(!file.exists());
        assert!(store
            .with_workspace_wiki(
                &binding,
                || Ok(()),
                &mut rng,
                |_, _| -> Result<((), bool), _> { Err(refused()) }
            )
            .is_err());
        assert!(!file.exists());
    }
}
