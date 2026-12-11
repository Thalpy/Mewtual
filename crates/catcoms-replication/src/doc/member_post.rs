//! A member authors an announcement against the noticeboard they actually saw.
//! Receivers reconstruct its permitted operations on the same public causal parents.
use super::*;
use crate::announcements::{self, AnnouncementAuthor, AnnouncementEdit};
use crate::WorkspaceDocument;
use automerge::transaction::CommitOptions;

pub(super) const PREFIX: &str = "mewtual/member-post/1/";
const MAX_PARENTS: usize = 2048;

#[derive(Clone, Copy)]
enum Action {
    Post,
    Edit,
    Delete,
}

struct Intent {
    action: Action,
    id: String,
    selection: [u8; 32],
    token: [u8; 16],
    time: u64,
    text: String,
}

/// A decoded contribution still requires its author's admission, a current
/// membership or a historical witness, and exact reconstruction before merge.
pub struct MemberPost {
    pub(super) op: SignedOp,
    admission: [u8; 32],
    profile: [u8; 32],
    intent: Intent,
}
catcoms_rt::redacted_debug! {MemberPost;}

fn invalid(_: automerge::AutomergeError) -> ReplError {
    ReplError::Malformed
}

impl Intent {
    fn new(edit: AnnouncementEdit<'_>, token: [u8; 16], time: u64) -> Result<Self, ReplError> {
        let (action, id, selection, text) = match edit {
            AnnouncementEdit::PostUnder(text, grant) => (Action::Post, "", grant, text),
            AnnouncementEdit::EditOn(id, text, target) => (Action::Edit, id, target, text),
            AnnouncementEdit::DeleteOn(id, target) => (Action::Delete, id, target, ""),
            _ => return Err(ReplError::EpochScope),
        };
        if time > i64::MAX as u64
            || (!matches!(action, Action::Post) && !announcements::valid_status_post_id(id))
            || (!matches!(action, Action::Delete)
                && (text.trim().is_empty() || text.len() > announcements::MAX_ANNOUNCEMENT_BYTES))
        {
            return Err(ReplError::Malformed);
        }
        Ok(Self {
            action,
            id: id.into(),
            selection,
            token,
            time,
            text: text.into(),
        })
    }
    fn edit(&self) -> AnnouncementEdit<'_> {
        match self.action {
            Action::Post => AnnouncementEdit::PostUnder(&self.text, self.selection),
            Action::Edit => AnnouncementEdit::EditOn(&self.id, &self.text, self.selection),
            Action::Delete => AnnouncementEdit::DeleteOn(&self.id, self.selection),
        }
    }
    fn tag(&self, group: &[u8], profile: &[u8; 32], admission: &[u8; 32]) -> String {
        let scope = WorkspaceDocument::Announcements.origin(group, profile);
        let kind = match self.action {
            Action::Post => "post",
            Action::Edit => "edit",
            Action::Delete => "delete",
        };
        // Body is the last field and can contain arbitrary UTF-8 or separators.
        format!(
            "{PREFIX}{scope}/{}/{kind}/{}/{}/{}/{}/{}",
            blake3::Hash::from(*admission).to_hex(),
            format_args!("{:032x}", u128::from_be_bytes(self.token)),
            self.time,
            blake3::Hash::from(self.selection).to_hex(),
            self.id,
            self.text
        )
    }
    fn change(
        &self,
        mut base: AutoCommit,
        tag: &str,
        profile: &[u8; 32],
        admission: &[u8; 32],
        author: &DeviceId,
    ) -> Result<Change, ReplError> {
        let edit = self.edit();
        if !edit.target_current(&base)? {
            return Err(ReplError::EpochScope);
        }
        if !matches!(self.action, Action::Post)
            && creating_admission(&base, &self.id)? != Some(*admission)
        {
            return Err(ReplError::EpochScope);
        }
        let fp = device_fingerprint(author);
        let selected = edit
            .select(
                &base,
                AnnouncementAuthor {
                    profile,
                    actor: author.as_bytes(),
                    fingerprint: &fp,
                    member: true,
                    admission: Some(admission),
                },
                &self.token,
                self.time,
            )?
            .ok_or(ReplError::EpochScope)?;
        let mut actor = blake3::Hasher::new_derive_key("mewtual/member-post/actor/v1");
        actor
            .update(author.as_bytes())
            .update(&(tag.len() as u64).to_be_bytes())
            .update(tag.as_bytes());
        let mut heads = base.get_heads();
        heads.sort_unstable();
        for h in heads {
            actor.update(&h.0);
        }
        base.set_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
        let key = announcements::status_post_key(&selected.id);
        if matches!(self.action, Action::Post)
            && !base.get_all(ROOT, &key).map_err(invalid)?.is_empty()
        {
            return Err(ReplError::EpochScope);
        }
        selected.apply(&mut base).map_err(invalid)?;
        if matches!(self.action, Action::Post) {
            let (_, obj) = base
                .get(ROOT, &key)
                .map_err(invalid)?
                .ok_or(ReplError::Malformed)?;
            base.put(&obj, announcements::MEMBER_ADMISSION, admission.to_vec())
                .map_err(invalid)?;
            base.put(&obj, announcements::POST_GRANT, self.selection.to_vec())
                .map_err(invalid)?;
        }
        base.commit_with(CommitOptions::default().with_message(tag));
        base.get_last_local_change().ok_or(ReplError::Malformed)
    }
}

fn creating_admission(doc: &AutoCommit, id: &str) -> Result<Option<[u8; 32]>, ReplError> {
    let objects = doc
        .get_all(ROOT, announcements::status_post_key(id))
        .map_err(invalid)?;
    let [(_, obj)] = objects.as_slice() else {
        return Ok(None);
    };
    let fields = doc
        .get_all(obj, announcements::MEMBER_ADMISSION)
        .map_err(invalid)?;
    let [(value, _)] = fields.as_slice() else {
        return Ok(None);
    };
    value
        .to_bytes()
        .and_then(|v| v.try_into().ok())
        .map(Some)
        .ok_or(ReplError::Malformed)
}

impl MemberPost {
    /// Return None only to retain the old local writer for a pre-upgrade, private row.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        replica: &mut EncryptedDoc,
        edit: AnnouncementEdit<'_>,
        token: [u8; 16],
        now: u64,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        founder: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Option<bool>, ReplError> {
        replica.check_doc(DocType::Status, 0)?;
        let intent = Intent::new(edit, token, now)?;
        let author = device.device_id();
        let fp = device_fingerprint(&author);
        // Selection checks the durable request receipt before requiring the row
        // or permission to still exist. A lost delete reply can therefore settle.
        if edit
            .select(
                replica.doc(),
                AnnouncementAuthor {
                    profile,
                    actor: author.as_bytes(),
                    fingerprint: &fp,
                    member: true,
                    admission: Some(admission),
                },
                &token,
                now,
            )?
            .is_none()
        {
            return Ok(Some(false));
        }
        if !matches!(intent.action, Action::Post) {
            let Some(original) = creating_admission(replica.doc(), &intent.id)? else {
                return Ok(None);
            };
            if original != *admission {
                return Err(ReplError::EpochScope);
            }
            // Preserve subsequent edits to a private draft in the local journal
            // even when its original creation was shared before the first close.
            if replica
                .announcement_rows(founder, &author, admission)?
                .iter()
                .any(|row| row.post.id == intent.id && (row.private_draft || row.withdrawn))
            {
                return Ok(None);
            }
        }
        let base = member_reaction::portable_base(replica, founder, None)?;
        let tag = intent.tag(group, profile, admission);
        let change = intent.change(base, &tag, profile, admission, &author)?;
        replica
            .workspace_budget(WorkspaceDocument::Announcements)?
            .charge(change.raw_bytes())?;
        let op = SignedOp::sign(device, DocType::Status, 0, change.raw_bytes().to_vec())?;
        replica.doc.apply_changes([change]).map_err(invalid)?;
        if !replica.record(op) {
            return Err(ReplError::Malformed);
        }
        Ok(Some(true))
    }
    pub fn recognizes(op: &SignedOp) -> bool {
        op.doc_type == DocType::Status
            && crate::bounded_change::WikiBudget::new()
                .charge(&op.delta)
                .is_ok()
            && Change::from_bytes(op.delta.clone())
                .is_ok_and(|c| c.message().is_some_and(|t| t.starts_with(PREFIX)))
    }
    pub fn inspect(op: SignedOp, group: &[u8], profile: &[u8; 32]) -> Result<Self, ReplError> {
        if op.doc_type != DocType::Status
            || op.doc_id != 0
            || op.domain_op.is_some()
            || !op.verify()
        {
            return Err(ReplError::BadSignature);
        }
        crate::bounded_change::WikiBudget::new().charge(&op.delta)?;
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let tag = change.message().ok_or(ReplError::Malformed)?;
        if change.seq() != 1
            || change.deps().is_empty()
            || change.deps().len() > MAX_PARENTS
            || tag.len() > announcements::MAX_ANNOUNCEMENT_BYTES + 512
        {
            return Err(ReplError::EpochBound);
        }
        let prefix = format!(
            "{PREFIX}{}/",
            WorkspaceDocument::Announcements.origin(group, profile)
        );
        let mut parts = tag
            .strip_prefix(&prefix)
            .ok_or(ReplError::EpochScope)?
            .splitn(7, '/');
        let mut next = || parts.next().ok_or(ReplError::Malformed);
        let admission = *blake3::Hash::from_hex(next()?)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        let kind = next()?;
        let token = u128::from_str_radix(next()?, 16)
            .map_err(|_| ReplError::Malformed)?
            .to_be_bytes();
        let time = next()?.parse().map_err(|_| ReplError::Malformed)?;
        let selection = *blake3::Hash::from_hex(next()?)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        let id = next()?;
        let body = next()?;
        let edit = match kind {
            "post" if id.is_empty() => AnnouncementEdit::PostUnder(body, selection),
            "edit" => AnnouncementEdit::EditOn(id, body, selection),
            "delete" if body.is_empty() => AnnouncementEdit::DeleteOn(id, selection),
            _ => return Err(ReplError::Malformed),
        };
        let intent = Intent::new(edit, token, time)?;
        if intent.tag(group, profile, &admission) != *tag {
            return Err(ReplError::Malformed);
        }
        Ok(Self {
            op,
            admission,
            profile: *profile,
            intent,
        })
    }
    pub fn admission(&self) -> [u8; 32] {
        self.admission
    }
    pub fn signer(&self) -> &[u8] {
        &self.op.author_pubkey
    }
    pub fn hash(&self) -> [u8; 32] {
        self.op.hash()
    }
    pub fn seal(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, ReplError> {
        Ok(SealedOp::seal(&self.op, group, device, rng)?.encode())
    }
    pub fn apply(self, replica: &mut EncryptedDoc, founder: &[u8; 32]) -> Result<bool, ReplError> {
        replica.check_doc(DocType::Status, 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        replica
            .workspace_budget(WorkspaceDocument::Announcements)?
            .charge(&self.op.delta)?;
        self.apply_verified(replica, founder)?;
        Ok(true)
    }
    pub(super) fn apply_verified(
        self,
        replica: &mut EncryptedDoc,
        founder: &[u8; 32],
    ) -> Result<(), ReplError> {
        let received =
            Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let base = member_reaction::portable_base(replica, founder, Some(received.deps()))?;
        let checked = self.intent.change(
            base,
            received.message().ok_or(ReplError::Malformed)?,
            &self.profile,
            &self.admission,
            &self.op.author_device,
        )?;
        if checked.raw_bytes() != self.op.delta {
            return Err(ReplError::EpochScope);
        }
        self.install(replica, checked)
    }
    pub(super) fn restore_admitted(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        self.install(replica, change)
    }
    fn install(self, replica: &mut EncryptedDoc, change: Change) -> Result<(), ReplError> {
        if change
            .deps()
            .iter()
            .any(|h| ReadDoc::get_change_by_hash(replica.doc(), h).is_none())
        {
            return Err(ReplError::EpochScope);
        }
        replica.doc.apply_changes([change]).map_err(invalid)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
}

impl EncryptedDoc {
    /// A founder closing a posting grant observes a particular causal cut.
    /// Keep earlier observed posts shared. A post missed at that cut stays a
    /// private draft on its author's device, including after a subsequent reopen.
    /// Keep all accepted changes in the journal for verifying later operations.
    pub fn announcement_rows(
        &self,
        founder: &[u8; 32],
        reader: &DeviceId,
        admission: &[u8; 32],
    ) -> Result<Vec<announcements::AnnouncementRow>, ReplError> {
        self.check_doc(DocType::Status, 0)?;
        let doc = self.doc();
        let candidates = announcements::visible_status_posts(doc);
        // The common founder-only board needs no historical traversal.
        let mut cuts: HashMap<[u8; 32], Vec<ChangeHash>> = HashMap::new();
        let portable = candidates.iter().any(|row| {
            doc.get(&row.obj, announcements::POST_GRANT)
                .ok()
                .flatten()
                .is_some()
        });
        if portable {
            for op in self
                .log
                .iter()
                .filter(|op| op.author_pubkey.as_slice() == founder)
            {
                let change =
                    Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
                if change
                    .message()
                    .is_some_and(|t| t.starts_with(member_reaction::WITNESS))
                {
                    continue;
                }
                if let Some(old) = announcements::posting_grant_at(doc, change.deps())? {
                    if announcements::posting_grant_at(doc, &[change.hash()])? != Some(old) {
                        cuts.entry(old).or_default().push(change.hash());
                    }
                }
            }
        }
        let current = announcements::posting_grant(doc);
        let mut result = Vec::with_capacity(candidates.len());
        for row in candidates {
            // Readmitted devices keep their identity but receive a new admission.
            // Only the creating admission owns a portable post or sees its hidden draft.
            let mine = announcements::owned_status(doc, &row.post.id, reader.as_bytes())
                && creating_admission(doc, &row.post.id)?.is_none_or(|owner| owner == *admission);
            let mut withdrawn = false;
            let draft = doc
                .get(&row.obj, announcements::PRIVATE_DRAFT)
                .map_err(invalid)?
                .is_some_and(|(v, _)| v.to_bool() == Some(true));
            if draft && !mine {
                continue;
            }
            if let Some((value, _)) = doc
                .get(&row.obj, announcements::POST_GRANT)
                .map_err(invalid)?
            {
                let grant: [u8; 32] = value
                    .to_bytes()
                    .and_then(|v| v.try_into().ok())
                    .ok_or(ReplError::Malformed)?;
                let public = if let Some(closes) = cuts.get(&grant) {
                    let key = announcements::status_post_key(&row.post.id);
                    let mut observed = true;
                    for close in closes {
                        let objects = doc.get_all_at(ROOT, &key, &[*close]).map_err(invalid)?;
                        if !objects.iter().any(|(_, obj)| obj == &row.obj) {
                            observed = false;
                            break;
                        }
                    }
                    observed
                } else {
                    current == Some(grant)
                };
                if !public {
                    if !mine {
                        continue;
                    }
                    withdrawn = true;
                }
            }
            let target =
                (!row.post.id.is_empty()).then(|| announcements::post_object_target(&row.obj));
            result.push(announcements::AnnouncementRow {
                post: row.post,
                target,
                private_draft: draft,
                withdrawn,
                mine,
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GROUP: &[u8] = b"noticeboard";
    const PROFILE: [u8; 32] = [7; 32];
    const ADMISSION: [u8; 32] = [8; 32];
    const KIND: WorkspaceDocument = WorkspaceDocument::Announcements;

    fn board(device: &MlsDevice) -> EncryptedDoc {
        EncryptedDoc::new(DocType::Status, 0, &device.device_id())
    }
    fn policy(d: &mut EncryptedDoc, founder: &MlsDevice, on: bool) -> SignedOp {
        announcements::write_status_may_post(&mut d.doc, on).unwrap();
        d.doc
            .commit_with(CommitOptions::default().with_message(KIND.origin(GROUP, &PROFILE)));
        let change = d.doc.get_last_local_change().unwrap();
        let op = SignedOp::sign(founder, DocType::Status, 0, change.raw_bytes().to_vec()).unwrap();
        assert!(d.record(op.clone()));
        op
    }
    fn receive_policy(d: &mut EncryptedDoc, op: &SignedOp, key: &[u8; 32]) {
        VerifiedFounderWorkspace::verify(KIND, op.clone(), GROUP, key, &PROFILE)
            .unwrap()
            .apply(d)
            .unwrap();
    }
    fn receive(d: &mut EncryptedDoc, op: &SignedOp, key: &[u8; 32]) -> Result<bool, ReplError> {
        MemberPost::inspect(op.clone(), GROUP, &PROFILE)?.apply(d, key)
    }
    fn authored(
        d: &mut EncryptedDoc,
        member: &MlsDevice,
        key: &[u8; 32],
        action: AnnouncementEdit<'_>,
        token: u8,
    ) -> SignedOp {
        assert_eq!(
            MemberPost::create(
                d,
                action,
                [token; 16],
                123,
                GROUP,
                &PROFILE,
                &ADMISSION,
                key,
                member
            )
            .unwrap(),
            Some(true)
        );
        d.log.last().unwrap().clone()
    }
    fn rows(d: &EncryptedDoc, key: &[u8; 32], member: &MlsDevice) -> Vec<(String, bool)> {
        d.announcement_rows(key, &member.device_id(), &ADMISSION)
            .unwrap()
            .into_iter()
            .map(|r| (r.post.text, r.private_draft || r.withdrawn))
            .collect()
    }
    #[test]
    fn a_private_draft_merging_parallel_heads_preserves_funds_for_member_delete_and_witness() {
        use announcements::AnnouncementEdit::*;
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let key = owner.public_key_bytes().try_into().unwrap();
        let mut f = board(&owner);
        let mut w = board(&writer);
        let open = policy(&mut f, &owner, true);
        receive_policy(&mut w, &open, &key);
        let grant = announcements::posting_grant(w.doc()).unwrap();
        let post = authored(&mut w, &writer, &key, PostUnder("shared", grant), 1);
        receive(&mut f, &post, &key).unwrap();
        let row = w
            .announcement_rows(&key, &writer.device_id(), &ADMISSION)
            .unwrap()
            .remove(0);
        for n in 0..8 {
            let peer = MlsDevice::generate().unwrap();
            let mut other = board(&peer);
            receive_policy(&mut other, &open, &key);
            receive(&mut other, &post, &key).unwrap();
            MemberReaction::create(
                &mut other,
                crate::ReactionFields {
                    post: &row.post.id,
                    emoji: "tea",
                    on: true,
                    token: [n; 16],
                },
                GROUP,
                &PROFILE,
                &[n; 32],
                &key,
                &peer,
            )
            .unwrap();
            let raw = other.log.last().unwrap();
            for d in [&mut w, &mut f] {
                MemberReaction::inspect(raw.clone(), GROUP, &PROFILE)
                    .unwrap()
                    .apply(d, &key)
                    .unwrap();
            }
        }
        let writer_id = writer.device_id();
        let author = AnnouncementAuthor {
            profile: &PROFILE,
            actor: writer_id.as_bytes(),
            fingerprint: "writer",
            member: true,
            admission: Some(&ADMISSION),
        };
        let mut saved = w.workspace_document_log_scoped(KIND, Some(&key)).unwrap();
        let mut full = false;
        for n in 10..100 {
            let body = format!("{n}:{}", "x".repeat(30_000));
            let selected = PostUnder(&body, [0; 32])
                .select_private_draft(w.doc(), author, &[n; 16], n as u64)
                .unwrap()
                .unwrap();
            w.doc
                .set_actor(ActorId::from(writer_id.as_bytes().as_slice()));
            selected.apply(&mut w.doc).unwrap();
            w.doc
                .commit_with(CommitOptions::default().with_message(KIND.origin(GROUP, &PROFILE)));
            let change = w.doc.get_last_local_change().unwrap();
            let local =
                SignedOp::sign(&writer, DocType::Status, 0, change.raw_bytes().to_vec()).unwrap();
            assert!(w.record(local));
            match w.workspace_document_log_scoped(KIND, Some(&key)) {
                Ok(bytes) => saved = bytes,
                Err(ReplError::EpochBound) => {
                    full = true;
                    break;
                }
                Err(e) => panic!("unexpected journal failure {e:?}"),
            }
        }
        assert!(full);
        let mut cold =
            EncryptedDoc::restore_workspace_document_log(KIND, &saved, &writer_id, GROUP, &PROFILE)
                .unwrap();
        assert_eq!(cold.doc.get_heads().len(), 1);
        assert_eq!(
            member_reaction::portable_base(&cold, &key, None)
                .unwrap()
                .get_heads()
                .len(),
            8
        );
        let delete = authored(
            &mut cold,
            &writer,
            &key,
            DeleteOn(&row.post.id, row.target.unwrap()),
            240,
        );
        cold.workspace_document_log_scoped(KIND, Some(&key))
            .unwrap();
        receive(&mut f, &delete, &key).unwrap();
        let cert = WitnessedWorkspaceEdit::certify(
            AuthenticatedEdit::Post(MemberPost::inspect(delete, GROUP, &PROFILE).unwrap()),
            &owner,
        )
        .unwrap();
        assert!(cert.apply(&mut cold, false).unwrap());
        let close = policy(&mut f, &owner, false);
        receive_policy(&mut cold, &close, &key);
        let last = cold
            .workspace_document_log_scoped(KIND, Some(&key))
            .unwrap();
        let restored =
            EncryptedDoc::restore_workspace_document_log(KIND, &last, &writer_id, GROUP, &PROFILE)
                .unwrap();
        assert!(announcements::posting_grant(restored.doc()).is_none());
        assert!(restored
            .announcement_rows(&key, &writer_id, &ADMISSION)
            .unwrap()
            .iter()
            .all(|r| r.private_draft));
    }

    #[test]
    fn first_close_retains_only_observed_creations_despite_reopen_edits_and_late_witness() {
        use announcements::AnnouncementEdit::*;
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let reader = MlsDevice::generate().unwrap();
        let key = owner.public_key_bytes().try_into().unwrap();
        let mut f = board(&owner);
        let mut w = board(&writer);
        let mut r = board(&reader);
        let open = policy(&mut f, &owner, true);
        for d in [&mut w, &mut r] {
            receive_policy(d, &open, &key);
        }
        let grant = announcements::posting_grant(w.doc()).unwrap();
        let accepted = authored(&mut w, &writer, &key, PostUnder("accepted", grant), 1);
        receive(&mut f, &accepted, &key).unwrap();
        receive(&mut r, &accepted, &key).unwrap();
        let seen = w
            .announcement_rows(&key, &writer.device_id(), &ADMISSION)
            .unwrap()
            .remove(0);
        let late = authored(&mut w, &writer, &key, PostUnder("late", grant), 2);
        receive(&mut r, &late, &key).unwrap();
        let row = w
            .announcement_rows(&key, &writer.device_id(), &ADMISSION)
            .unwrap()
            .into_iter()
            .find(|r| r.post.text == "late")
            .unwrap();
        let late_edit = authored(
            &mut w,
            &writer,
            &key,
            EditOn(&row.post.id, "late edited", row.target.unwrap()),
            3,
        );
        receive(&mut r, &late_edit, &key).unwrap();
        let close = policy(&mut f, &owner, false);
        receive_policy(&mut r, &close, &key);
        receive_policy(&mut w, &close, &key);
        let reopened = policy(&mut f, &owner, true);
        receive_policy(&mut r, &reopened, &key);
        receive_policy(&mut w, &reopened, &key);
        let expected = vec![("accepted".to_owned(), false)];
        let replaced_admission = [91; 32];
        // A same-key readmission gets the public history without the other admission's
        // editor, draft or duplicate-success receipt.
        let replacement_rows = w
            .announcement_rows(&key, &writer.device_id(), &replaced_admission)
            .unwrap();
        assert_eq!(replacement_rows.len(), 1);
        assert!(!replacement_rows[0].mine);
        assert!(MemberPost::create(
            &mut w,
            PostUnder("accepted", grant),
            [1; 16],
            999,
            GROUP,
            &PROFILE,
            &replaced_admission,
            &key,
            &writer
        )
        .is_err());
        let before = w.op_count();
        assert_eq!(
            MemberReaction::create(
                &mut w,
                crate::ReactionFields {
                    post: &row.post.id,
                    emoji: "tea",
                    on: true,
                    token: [77; 16]
                },
                GROUP,
                &PROFILE,
                &ADMISSION,
                &key,
                &writer
            )
            .unwrap(),
            Some(false)
        );
        assert_eq!(w.op_count(), before);
        assert_eq!(
            MemberPost::create(
                &mut w,
                EditOn(&row.post.id, "keep my changes here", row.target.unwrap()),
                [44; 16],
                127,
                GROUP,
                &PROFILE,
                &ADMISSION,
                &key,
                &writer
            )
            .unwrap(),
            None
        );
        // First-time parsing enforces scope and the receiver reconstructs the allowed body.
        assert!(MemberPost::inspect(late.clone(), b"other board", &PROFILE).is_err());
        assert!(MemberPost::inspect(late.clone(), GROUP, &[99; 32]).is_err());
        assert!(Intent::new(
            PostUnder(
                &"x".repeat(announcements::MAX_ANNOUNCEMENT_BYTES + 1),
                grant
            ),
            [11; 16],
            0
        )
        .is_err());
        let signed_change = Change::from_bytes(late.delta.clone()).unwrap();
        let mut altered =
            member_reaction::portable_base(&r, &key, Some(signed_change.deps())).unwrap();
        altered.set_actor(signed_change.actor_id().clone());
        announcements::write_status_may_post(&mut altered, false).unwrap();
        altered
            .commit_with(CommitOptions::default().with_message(signed_change.message().unwrap()));
        let other = altered.get_last_local_change().unwrap();
        let signed =
            SignedOp::sign(&writer, DocType::Status, 0, other.raw_bytes().to_vec()).unwrap();
        assert!(receive(&mut r, &signed, &key).is_err());
        assert_eq!(rows(&r, &key, &reader), expected);
        assert!(rows(&w, &key, &writer).contains(&("late edited".into(), true)));
        // An already committed request retried after closing cannot write another post.
        assert_eq!(
            MemberPost::create(
                &mut w,
                PostUnder("accepted", grant),
                [1; 16],
                999,
                GROUP,
                &PROFILE,
                &ADMISSION,
                &key,
                &writer
            )
            .unwrap(),
            Some(false)
        );
        // Late arrival and a subsequent founder certificate cannot change what the first close knew.
        for op in [&late, &late_edit] {
            let signed = MemberPost::inspect(op.clone(), GROUP, &PROFILE).unwrap();
            let witnessed =
                WitnessedWorkspaceEdit::certify(AuthenticatedEdit::Post(signed), &owner).unwrap();
            assert!(witnessed.apply(&mut f, true).unwrap());
        }
        assert_eq!(rows(&f, &key, &owner), expected);
        let snapshot = f.workspace_document_log(KIND).unwrap();
        let cold = EncryptedDoc::restore_workspace_document_log(
            KIND,
            &snapshot,
            &owner.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        assert_eq!(rows(&cold, &key, &owner), expected);
        // Historical certificates suffice on a fresh device with no live author. Reconstruct
        // each creation and edit at its original parents, including the one missed at close.
        let mut historical = board(&reader);
        receive_policy(&mut historical, &open, &key);
        let issue = |op: &SignedOp| {
            WitnessedWorkspaceEdit::certify(
                AuthenticatedEdit::Post(MemberPost::inspect(op.clone(), GROUP, &PROFILE).unwrap()),
                &owner,
            )
            .unwrap()
            .certificate()
            .clone()
        };
        let apply = |d: &mut EncryptedDoc, cert: SignedOp| {
            WitnessedWorkspaceEdit::verify(cert, GROUP, &PROFILE, &key)
                .unwrap()
                .apply(d, false)
                .unwrap()
        };
        assert!(apply(&mut historical, issue(&accepted)));
        receive_policy(&mut historical, &close, &key);
        receive_policy(&mut historical, &reopened, &key);
        assert!(apply(&mut historical, issue(&late)));
        assert!(apply(&mut historical, issue(&late_edit)));
        let log = historical.workspace_document_log(KIND).unwrap();
        let recovered = EncryptedDoc::restore_workspace_document_log(
            KIND,
            &log,
            &writer.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        let readmitted = recovered
            .announcement_rows(&key, &writer.device_id(), &replaced_admission)
            .unwrap();
        assert_eq!(readmitted.len(), 1);
        assert_eq!(readmitted[0].post.text, "accepted");
        assert!(!readmitted[0].mine);
        let edit = EditOn(&seen.post.id, "still shared", seen.target.unwrap());
        let changed = authored(&mut w, &writer, &key, edit, 4);
        receive(&mut r, &changed, &key).unwrap();
        assert_eq!(rows(&r, &key, &reader), [("still shared".into(), false)]);
        let delete = DeleteOn(&seen.post.id, seen.target.unwrap());
        assert!(MemberPost::create(
            &mut r, delete, [5; 16], 200, GROUP, &PROFILE, &ADMISSION, &key, &reader
        )
        .is_err());
        assert!(MemberPost::create(
            &mut w, delete, [5; 16], 200, GROUP, &PROFILE, &[3; 32], &key, &writer
        )
        .is_err());
        let deleted = authored(&mut w, &writer, &key, delete, 5);
        receive(&mut r, &deleted, &key).unwrap();
        assert!(rows(&r, &key, &reader).is_empty());
    }
}
