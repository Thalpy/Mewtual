//! Native authoring of original-format Wiki revisions. The issuing node owns
//! the selected device and group. A stable request id lets the vault reconcile
//! a lost save reply before entering the signing key again.
use crate::{fingerprint, SyncError};
use automerge::{ReadDoc, ROOT};
use catcoms_mls::{MlsDevice, ServerGroup};
use catcoms_replication::{
    wiki::{read_wiki_history, read_wiki_pending_all, WikiPageName, WIKI_DOC},
    EncryptedDoc,
};
use catcoms_rt::{
    CryptoRngCore, NativeChatKeyEnds, NativeChatKeyPurpose, NativeChatPreparedKeyCut,
    NativeChatSourceObservation,
};
use catcoms_wire::DocType;

pub mod files;
mod member_documents;
pub mod profiles;
pub use member_documents::{WorkspaceOriginal, MEMBER_FILE_LIFETIME_MS};
pub mod studio;

pub const MAX_PAGE_BYTES: usize = catcoms_replication::MAX_WORKSPACE_BODY_BYTES;

/// The caller supplies time from the application clock and retains `request`
/// across retries. The original member identity determines the revision author.
#[derive(Clone, Copy)]
pub struct WorkspaceWikiSave<'a> {
    pub page: WikiPageName<'a>,
    /// Incarnation captured when opening the editor. None requires the selected name to be absent.
    pub target: Option<&'a str>,
    pub body: &'a str,
    pub request: [u8; 16],
    pub now: u64,
}
impl std::fmt::Debug for WorkspaceWikiSave<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceWikiSave").finish_non_exhaustive()
    }
}

pub type WikiKeyEntry<'a> = (
    &'a NativeChatSourceObservation,
    &'a mut NativeChatPreparedKeyCut,
    &'a mut NativeChatKeyEnds,
);

/// Whether the edit entered review and whether the caller must commit a new
/// document. Only the vault transaction may acknowledge that commit to the UI.
#[derive(Debug)]
pub struct WikiSaveResult {
    /// A body save or rename carries its original Text identity through a retry or replacement.
    pub body_target: Option<String>,
    /// A host-owned network projection is never returned to the renderer.
    pub network: Option<FounderWikiPacket>,
    pub proposed: bool,
    pub changed: bool,
}

pub struct FounderWikiPacket {
    pub packet: Option<Vec<u8>>,
    pub log_len: usize,
    issuer: NativeChatSourceObservation,
}
impl FounderWikiPacket {
    pub fn from_issuer(&self, issuer: &NativeChatSourceObservation) -> bool {
        self.issuer.same_original(issuer)
    }
}
catcoms_rt::redacted_debug! { FounderWikiPacket; }
/// Only these original-schema mutations may borrow the selected member signer.
#[derive(Clone, Copy, Debug)]
pub enum WorkspaceEdit<'a> {
    Profile(profiles::ProfileTurn<'a>),
    StudioOperation(&'a dyn studio::StudioOperation),
    FileOperation(&'a dyn files::FileOperation),
    ManageWiki(
        &'a catcoms_replication::wiki::management::WikiCommand,
        [u8; 16],
        u64,
    ),
    Wiki(WorkspaceWikiSave<'a>),
    OpenDocument(
        catcoms_replication::WorkspaceDocument,
        &'a [u8],
        u64,
        &'a std::sync::OnceLock<WorkspaceOriginal>,
    ),
    ExportFounderDocument(
        catcoms_replication::WorkspaceDocument,
        Option<&'a [u8]>,
        usize,
    ),
    Announcement(
        catcoms_replication::announcements::AnnouncementEdit<'a>,
        [u8; 16],
        u64,
    ),
    CreateEvent(catcoms_replication::calendar::EventDraft<'a>, [u8; 16], u64),
    DeleteEvent(&'a str, [u8; 32]),
}

impl WorkspaceEdit<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply(
        &self,
        replica: Option<&mut EncryptedDoc>,
        original_group: (&MlsDevice, &ServerGroup, &[u8; 32]),
        file_key: Option<&[u8; 32]>,
        member_admission: Option<&[u8; 32]>,
        replay: Option<&catcoms_replication::chat::owner_state::transition::ReplayMath>,
        keys: WikiKeyEntry<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<WikiSaveResult, SyncError> {
        use catcoms_replication::calendar::{
            delete_event_in_doc, matches_create, read_events, write_event_request,
        };
        let (device, group, profile) = original_group;
        let plain_member = member_admission.is_some();
        if let Self::Profile(turn) = self {
            if replica.is_some() {
                return Err(SyncError::Malformed);
            }
            return turn.run(original_group, member_admission, replay, keys, rng);
        }
        if let Self::StudioOperation(job) = self {
            return studio::run(*job, device, group, keys, rng);
        }
        if let Self::FileOperation(job) = self {
            let replica = replica.ok_or(SyncError::Malformed)?;
            return files::run(
                *job,
                replica,
                original_group,
                file_key.ok_or(SyncError::JoinRejected)?,
                member_admission,
                keys,
                rng,
            );
        }
        if let Self::OpenDocument(kind, wire, now, output) = self {
            let (source, cut, ends) = keys;
            if replica.is_some() {
                return Err(SyncError::JoinRejected);
            }
            let replay = replay.ok_or(SyncError::JoinRejected)?;
            cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                .map_err(|_| SyncError::JoinRejected)?;
            let original =
                WorkspaceOriginal::open(wire, *now, *kind, device, group, profile, replay)?;
            if cut.is_cancelled() || output.set(original).is_err() {
                return Err(SyncError::JoinRejected);
            }
            return Ok(WikiSaveResult {
                body_target: None,
                network: None,
                proposed: false,
                changed: false,
            });
        }
        if let Self::ExportFounderDocument(kind, bytes, log_len) = self {
            let (source, cut, ends) = keys;
            cut.preflight(source, NativeChatKeyPurpose::WorkspaceDocument)
                .map_err(|_| SyncError::JoinRejected)?;
            if (plain_member && replay.is_none()) || replica.is_some() {
                return Err(SyncError::JoinRejected);
            }
            let packet = if let Some(bytes) = bytes {
                let original = WorkspaceOriginal::verify(
                    *kind,
                    catcoms_replication::SignedOp::decode(bytes)?,
                    device,
                    group,
                    profile,
                    replay,
                )?;
                if let Some(original) = original {
                    cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                        .map_err(|_| SyncError::JoinRejected)?;
                    let wire = original.seal(group, device, rng)?;
                    if wire.len() > catcoms_rt::MAX_PUBLISH_ONCE_BYTES || cut.is_cancelled() {
                        return Err(SyncError::JoinRejected);
                    }
                    Some(wire)
                } else {
                    None
                }
            } else {
                None
            };
            return Ok(WikiSaveResult {
                body_target: None,
                proposed: false,
                changed: false,
                network: Some(FounderWikiPacket {
                    packet,
                    log_len: *log_len,
                    issuer: source.clone(),
                }),
            });
        }
        let replica = replica.ok_or(SyncError::Malformed)?;
        if let Self::Wiki(wiki) = self {
            let member = member_admission
                .map(|admission| {
                    replay
                        .map(|r| (admission, &r.profile().spec().founder))
                        .ok_or(SyncError::JoinRejected)
                })
                .transpose()?;
            return wiki.apply(replica, original_group, member, keys, rng);
        }
        let (source, cut, ends) = keys;
        cut.preflight(source, NativeChatKeyPurpose::WorkspaceDocument)
            .map_err(|_| SyncError::JoinRejected)?;
        if let Self::ManageWiki(command, token, now) = self {
            use catcoms_replication::wiki::management::WikiSelection;
            if replica.doc_type() != DocType::Wiki
                || replica.doc_id() != WIKI_DOC
                || replica.doc().get_actor().to_bytes() != device.device_id().as_bytes()
            {
                return Err(SyncError::Malformed);
            }
            let actor = device.device_id();
            let author = catcoms_replication::wiki::management::WikiAuthor {
                actor: actor.as_bytes(),
                group: group.group_id_ref(),
                fingerprint: &fingerprint(&actor),
                member: plain_member,
            };
            let renamed_target = |doc: &automerge::AutoCommit| {
                command.renamed_target(doc, actor.as_bytes(), group.group_id_ref(), token)
            };
            let selection = command.select(replica.doc(), author, token, *now)?;
            let mut proposed = false;
            match selection {
                WikiSelection::Replay(proposed) => {
                    return Ok(WikiSaveResult {
                        body_target: renamed_target(replica.doc()),
                        proposed,
                        changed: false,
                        network: None,
                    })
                }
                WikiSelection::Apply(selected) => {
                    cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                        .map_err(|_| SyncError::JoinRejected)?;
                    let apply = |doc: &mut automerge::AutoCommit| {
                        proposed = selected.apply(doc)?;
                        Ok(())
                    };
                    if plain_member {
                        replica.edit_local_wiki(
                            device,
                            group.group_id_ref(),
                            profile,
                            token,
                            apply,
                        )?;
                    } else {
                        replica.edit_workspace_wiki(device, group, profile, rng, apply)?;
                    }
                }
            }
            if cut.is_cancelled() {
                return Err(SyncError::JoinRejected);
            }
            return Ok(WikiSaveResult {
                body_target: renamed_target(replica.doc()),
                proposed,
                changed: true,
                network: None,
            });
        }
        if let Self::Announcement(edit, token, now) = self {
            if replica.doc_type() != DocType::Status
                || replica.doc_id() != 0
                || replica.doc().get_actor().to_bytes() != device.device_id().as_bytes()
            {
                return Err(SyncError::Malformed);
            }
            let actor = device.device_id();
            let fp = fingerprint(&actor);
            use catcoms_replication::announcements::{AnnouncementAuthor, AnnouncementEdit::*};
            let author = AnnouncementAuthor {
                profile,
                actor: actor.as_bytes(),
                fingerprint: &fp,
                member: plain_member,
                admission: member_admission,
            };
            let stale_draft = plain_member
                && matches!(edit, PostUnder(..) | EditOn(..))
                && !edit.target_current(replica.doc())?;
            let selected = if stale_draft {
                edit.select_private_draft(replica.doc(), author, token, *now)?
            } else {
                edit.select(replica.doc(), author, token, *now)?
            };
            let Some(selected) = selected else {
                return Ok(WikiSaveResult {
                    body_target: None,
                    network: None,
                    proposed: false,
                    changed: false,
                });
            };
            cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                .map_err(|_| SyncError::JoinRejected)?;
            if let Some(admission) = member_admission.filter(|_| !stale_draft) {
                let founder = &replay
                    .ok_or(SyncError::JoinRejected)?
                    .profile()
                    .spec()
                    .founder;
                let shared = match *edit {
                    ReactionOn(post, emoji, on, _) => catcoms_replication::MemberReaction::create(
                        replica,
                        catcoms_replication::ReactionFields {
                            post,
                            emoji,
                            on,
                            token: *token,
                        },
                        group.group_id_ref(),
                        profile,
                        admission,
                        founder,
                        device,
                    )?,
                    PostUnder(..) | EditOn(..) | DeleteOn(..) => {
                        catcoms_replication::MemberPost::create(
                            replica,
                            *edit,
                            *token,
                            *now,
                            group.group_id_ref(),
                            profile,
                            admission,
                            founder,
                            device,
                        )?
                    }
                    _ => None,
                };
                if let Some(changed) = shared {
                    if cut.is_cancelled() {
                        return Err(SyncError::JoinRejected);
                    }
                    return Ok(WikiSaveResult {
                        body_target: None,
                        network: None,
                        proposed: false,
                        changed,
                    });
                }
                // Historical local rows, and a draft whose grant closed before
                // submission, stay in this member's private journal.
            }
            replica.edit_workspace_document(
                catcoms_replication::WorkspaceDocument::Announcements,
                device,
                group,
                profile,
                rng,
                |doc| selected.apply(doc),
            )?;
            if cut.is_cancelled() {
                return Err(SyncError::JoinRejected);
            }
            return Ok(WikiSaveResult {
                body_target: None,
                network: None,
                proposed: false,
                changed: true,
            });
        }
        if replica.doc_type() != DocType::Calendar
            || replica.doc_id() != 0
            || replica.doc().get_actor().to_bytes() != device.device_id().as_bytes()
        {
            return Err(SyncError::Malformed);
        }
        let author = fingerprint(&device.device_id());
        let no_change = WikiSaveResult {
            body_target: None,
            network: None,
            proposed: false,
            changed: false,
        };
        let create = match self {
            Self::CreateEvent(draft, token, now) => {
                let mut event = draft.validated().map_err(|_| SyncError::Malformed)?;
                event.id =
                    catcoms_replication::calendar::event_id(profile, &device.device_id(), token);
                let digest = event.request_digest();
                match matches_create(replica.doc(), &event.id, &digest) {
                    Some(true)
                        if member_admission.is_some_and(|admission| {
                            !catcoms_replication::MemberCalendarEdit::can_retry(
                                replica.doc(),
                                &event.id,
                                group.group_id_ref(),
                                profile,
                                admission,
                            )
                        }) =>
                    {
                        return Err(SyncError::JoinRejected)
                    }
                    Some(true) => return Ok(no_change),
                    Some(false) => return Err(SyncError::Malformed),
                    None => {}
                }
                event.author = author;
                event.created_ts = *now;
                Some((event, digest))
            }
            Self::DeleteEvent(id, version) => {
                // The selected version was confirmed in the rendered pane.
                // A lost response may retry after another creation arrives.
                if catcoms_replication::calendar::event_version(replica.doc(), id).as_ref()
                    != Some(version)
                {
                    return Ok(no_change);
                }
                let Some(_event) = read_events(replica.doc()).into_iter().find(|e| e.id == *id)
                else {
                    return Ok(no_change);
                };
                if plain_member
                    && !catcoms_replication::calendar::owned_event(
                        replica.doc(),
                        id,
                        &device.device_id(),
                    )
                {
                    return Err(SyncError::JoinRejected);
                }
                None
            }
            Self::Profile(_)
            | Self::StudioOperation(_)
            | Self::FileOperation(_)
            | Self::ManageWiki(..)
            | Self::Wiki(_)
            | Self::OpenDocument(..)
            | Self::ExportFounderDocument(..)
            | Self::Announcement(..) => unreachable!(),
        };
        cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
            .map_err(|_| SyncError::JoinRejected)?;
        if let Some(admission) = member_admission {
            use catcoms_replication::MemberCalendarEdit;
            let portable = match (self, &create) {
                (Self::CreateEvent(_, token, _), Some((event, _))) => {
                    Some(MemberCalendarEdit::create(
                        event,
                        token,
                        group.group_id_ref(),
                        profile,
                        admission,
                        device,
                    )?)
                }
                (Self::DeleteEvent(id, _), None) => MemberCalendarEdit::delete(
                    replica,
                    id,
                    group.group_id_ref(),
                    profile,
                    admission,
                    device,
                )?,
                _ => return Err(SyncError::Malformed),
            };
            if let Some(edit) = portable {
                let changed = edit.apply(replica)?;
                if cut.is_cancelled() {
                    return Err(SyncError::JoinRejected);
                }
                return Ok(WikiSaveResult {
                    changed,
                    ..no_change
                });
            }
        }
        replica.edit_workspace_document(
            catcoms_replication::WorkspaceDocument::Calendar,
            device,
            group,
            profile,
            rng,
            |doc| match (create, self) {
                (Some((event, digest)), _) => {
                    write_event_request(doc, &event, &digest, device.device_id().as_bytes())
                }
                (None, Self::DeleteEvent(id, _)) => delete_event_in_doc(doc, id).map(drop),
                _ => unreachable!(),
            },
        )?;
        if cut.is_cancelled() {
            return Err(SyncError::JoinRejected);
        }
        Ok(WikiSaveResult {
            body_target: None,
            network: None,
            proposed: false,
            changed: true,
        })
    }
}

impl WorkspaceWikiSave<'_> {
    pub(crate) fn apply(
        &self,
        replica: &mut EncryptedDoc,
        original_group: (&MlsDevice, &ServerGroup, &[u8; 32]),
        member: Option<(&[u8; 32], &[u8; 32])>,
        keys: WikiKeyEntry<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<WikiSaveResult, SyncError> {
        let (device, group, profile) = original_group;
        let (original, cut, ends) = keys;
        cut.preflight(original, NativeChatKeyPurpose::WorkspaceDocument)
            .map_err(|_| SyncError::JoinRejected)?;
        if self.body.len() > MAX_PAGE_BYTES
            || replica.doc_type() != DocType::Wiki
            || replica.doc_id() != WIKI_DOC
            || replica.doc().get_actor().to_bytes() != device.device_id().as_bytes()
        {
            return Err(SyncError::Malformed);
        }
        // Prefix the token with the complete local identity. An operation retry
        // after reopening must compare its original contents before returning.
        let fields = catcoms_replication::WikiBodyFields {
            page: self.page,
            target: self.target,
            body: self.body,
            request: self.request,
            now: self.now,
        };
        let (id, digest) = fields.identity(group.group_id_ref(), &device.device_id());
        let name = self.page.as_str();
        let receipt = format!("\0wiki/body/{id}");
        // A lost response may outlive the page itself. Reconcile the exact signed request
        // before inspecting today's page, including the original proposal disposition.
        if let Some((value, _)) = replica
            .doc()
            .get(ROOT, &receipt)
            .map_err(|_| SyncError::Malformed)?
        {
            let (bound, outcome) = value
                .to_str()
                .and_then(|v| v.split_once('/'))
                .ok_or(SyncError::Malformed)?;
            if bound != digest.as_str() {
                return Err(SyncError::Malformed);
            }
            let (outcome, target) = outcome.split_once('/').unwrap_or((outcome, ""));
            let body_target = if target.is_empty() {
                None
            } else if target.len() == 64
                && target
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                Some(target.to_string())
            } else {
                return Err(SyncError::Malformed);
            };
            let proposed = match outcome {
                "review" => true,
                "direct" => false,
                _ => return Err(SyncError::Malformed),
            };
            return Ok(WikiSaveResult {
                body_target,
                network: None,
                proposed,
                changed: false,
            });
        }
        // Existing preview journals predate body receipts. Recognize a previously completed revision
        // through its original token and contents, without issuing any new mutation.
        if catcoms_replication::wiki::wiki_revision_on_other_page(replica.doc(), name, &id) {
            return Err(SyncError::Malformed);
        }
        let author = fingerprint(&device.device_id());
        if let Some(saved) = read_wiki_history(replica.doc(), name)
            .into_iter()
            .find(|r| r.id == id)
        {
            if saved.author != author || saved.body != self.body {
                return Err(SyncError::Malformed);
            }
            return Ok(WikiSaveResult {
                body_target: None,
                network: None,
                proposed: false,
                changed: false,
            });
        }
        if let Some(saved) = read_wiki_pending_all(replica.doc())
            .into_iter()
            .find(|r| r.id == id)
        {
            if saved.page != name || saved.author != author || saved.body != self.body {
                return Err(SyncError::Malformed);
            }
            return Ok(WikiSaveResult {
                body_target: None,
                network: None,
                proposed: self.now < saved.expires_ts,
                changed: false,
            });
        }
        // A member-local page created by an older preview has no portable
        // creation change. It stays editable under its original target. New
        // pages and shared targets always take the verified member wire path.
        let local_only = match member {
            Some((_, founder)) => {
                replica.select_wiki_save_view(founder, name, self.target, self.now)?
            }
            None => false,
        };
        if catcoms_replication::wiki::management::page_targets(replica.doc(), self.now)
            .get(name)
            .map(String::as_str)
            != self.target
        {
            return Err(SyncError::JoinRejected);
        }
        cut.enter(original, NativeChatKeyPurpose::WorkspaceDocument, ends)
            .map_err(|_| SyncError::JoinRejected)?;
        let mut proposed = false;
        let mut body_target = None;
        if let Some((admission, _)) = member.filter(|_| !local_only) {
            proposed = catcoms_replication::wiki::read_wiki_review_days(replica.doc()) != 0;
            body_target = catcoms_replication::MemberWikiSave::create(
                replica,
                fields,
                group.group_id_ref(),
                profile,
                admission,
                device,
            )?;
        } else {
            let apply = |doc: &mut automerge::AutoCommit| {
                (proposed, body_target) = fields.write(
                    doc,
                    group.group_id_ref(),
                    &device.device_id(),
                    member.is_some(),
                )?;
                Ok(())
            };
            if local_only {
                replica.edit_local_wiki(
                    device,
                    group.group_id_ref(),
                    profile,
                    &self.request,
                    apply,
                )?;
            } else {
                replica.edit_workspace_wiki(device, group, profile, rng, apply)?;
            }
        }
        if cut.is_cancelled() {
            return Err(SyncError::JoinRejected);
        }
        Ok(WikiSaveResult {
            body_target,
            network: None,
            proposed,
            changed: true,
        })
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use catcoms_rt::{NativeChatSourceOwner, NativeChatUiBinding};
    use rand_core::SeedableRng;
    use std::sync::{
        atomic::{AtomicBool, AtomicU64},
        Arc,
    };

    #[test]
    fn member_can_save_a_reopened_local_preview_page_with_its_exact_incarnation() {
        use catcoms_replication::{wiki, WorkspaceDocument};
        let device = MlsDevice::generate().unwrap();
        let founder = MlsDevice::generate().unwrap();
        let authority = founder.public_key_bytes().try_into().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        let profile = [14; 32];
        let page = WikiPageName::parse("Old notebook").unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(183);
        let mut old = EncryptedDoc::new(DocType::Wiki, 0, &device.device_id());
        old.edit_workspace_wiki(&device, &group, &profile, &mut rng, |doc| {
            wiki::write_wiki_page(doc, page, "Local preview")
        })
        .unwrap();
        let reopen = |doc: &mut EncryptedDoc| {
            EncryptedDoc::restore_workspace_document_log(
                WorkspaceDocument::Wiki,
                &doc.workspace_document_log(WorkspaceDocument::Wiki).unwrap(),
                &device.device_id(),
                group.group_id_ref(),
                &profile,
            )
            .unwrap()
        };
        let mut selected = reopen(&mut old);
        let target = wiki::management::page_targets(selected.doc(), 77)["Old notebook"].clone();
        let binding = NativeChatUiBinding::from_trusted_host(
            Arc::new(AtomicU64::new(3)),
            Arc::new(AtomicU64::new(3)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(()),
        );
        let ui = binding.open_session(3, Arc::new(())).unwrap();
        let owner = NativeChatSourceOwner::for_trusted_source(&ui.observe(), Arc::new(())).unwrap();
        let source = owner.observe();
        let mut save = |doc: &mut EncryptedDoc, target: &str| {
            let mut cut = owner
                .prepare_cut(&ui.observe(), NativeChatKeyPurpose::WorkspaceDocument)
                .unwrap();
            WorkspaceWikiSave {
                page,
                target: Some(target),
                body: "Still editable",
                request: [67; 16],
                now: 77,
            }
            .apply(
                doc,
                (&device, &group, &profile),
                Some((&[61; 32], &authority)),
                (&source, &mut cut, &mut NativeChatKeyEnds::new()),
                &mut rng,
            )
        };
        assert!(save(&mut reopen(&mut old), &"ab".repeat(32)).is_err());
        assert!(save(&mut selected, &target).unwrap().changed);
        let mut reopened = reopen(&mut selected);
        assert_eq!(
            wiki::read_wiki_map(reopened.doc())["Old notebook"],
            "Still editable"
        );
        assert!(!save(&mut reopened, &target).unwrap().changed);
        reopened.select_portable_wiki_view(&authority).unwrap();
        assert!(!wiki::read_wiki_map(reopened.doc()).contains_key("Old notebook"));
    }

    #[test]
    fn only_a_real_founder_packet_enters_and_holds_the_original_key_drain() {
        let binding = NativeChatUiBinding::from_trusted_host(
            Arc::new(AtomicU64::new(3)),
            Arc::new(AtomicU64::new(3)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(()),
        );
        let ui = binding.open_session(3, Arc::new(())).unwrap();
        let owner = NativeChatSourceOwner::for_trusted_source(&ui.observe(), Arc::new(())).unwrap();
        let source = owner.observe();
        let mut cut = owner
            .prepare_cut(&ui.observe(), NativeChatKeyPurpose::WorkspaceDocument)
            .unwrap();
        let mut ends = NativeChatKeyEnds::new();
        let device = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        let profile = [4; 32];
        let sdk = (&device, &group, &profile);
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(425);
        let mut doc = EncryptedDoc::new(DocType::Wiki, 0, &device.device_id());
        doc.edit_workspace_wiki(&device, &group, &profile, &mut rng, |doc| {
            catcoms_replication::wiki::write_wiki_page(
                doc,
                WikiPageName::parse("Home").unwrap(),
                "body",
            )
        })
        .unwrap();
        let encoded = doc
            .workspace_document_log(catcoms_replication::WorkspaceDocument::Wiki)
            .unwrap();
        let mut decoder = catcoms_wire::Decoder::new(&encoded);
        assert_eq!(decoder.get_u32().unwrap(), 1);
        let original = decoder.get_bytes().unwrap();
        let mut issue = |bytes, member: bool| {
            WorkspaceEdit::ExportFounderDocument(
                catcoms_replication::WorkspaceDocument::Wiki,
                bytes,
                1,
            )
            .apply(
                None,
                sdk,
                None,
                member.then_some(&[0; 32]),
                None,
                (&source, &mut cut, &mut ends),
                &mut rng,
            )
        };
        assert!(issue(None, false)
            .unwrap()
            .network
            .unwrap()
            .packet
            .is_none());
        assert!(issue(Some(original), true).is_err());
        assert!(issue(Some(b"wrong record"), false).is_err());
        assert!(issue(Some(original), false)
            .unwrap()
            .network
            .unwrap()
            .packet
            .is_some());
        let retirement = owner.observe_retirement();
        owner.close();
        assert!(!retirement.is_drained());
        drop(ends);
        assert!(retirement.is_drained());
    }
}
