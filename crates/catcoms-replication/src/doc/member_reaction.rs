//! A portable announcement reaction can change only the signer's emoji on one
//! authenticated post object. Reconstruct the exact permitted change before merge.
use super::*;
use crate::announcements::{
    reaction_target, set_portable_reaction, valid_reaction_emoji, valid_status_post_id,
};
use crate::WorkspaceDocument;
use automerge::transaction::CommitOptions;

pub(super) const PREFIX: &str = "mewtual/member-reaction/1/";
pub(super) const WITNESS: &str = "mewtual/member-reaction/witness/1/";
const MAX_DEPS: usize = 2048;
const MAX_TAG: usize = 2048;

struct Intent {
    post: String,
    emoji: String,
    on: bool,
    token: [u8; 16],
    target: [u8; 32],
}

/// Inputs from the original user operation. A retry retains the original token.
pub struct ReactionFields<'a> {
    pub post: &'a str,
    pub emoji: &'a str,
    pub on: bool,
    pub token: [u8; 16],
}

pub struct MemberReaction {
    pub(super) op: SignedOp,
    admission: [u8; 32],
    intent: Intent,
    receipt: String,
}
catcoms_rt::redacted_debug! {MemberReaction; ReactionFields<'_>;}

fn invalid(_: automerge::AutomergeError) -> ReplError {
    ReplError::Malformed
}

fn scope(group: &[u8], profile: &[u8; 32], admission: &[u8; 32]) -> String {
    format!(
        "{PREFIX}{}/{}/",
        WorkspaceDocument::Announcements.origin(group, profile),
        blake3::Hash::from(*admission).to_hex()
    )
}

fn receipt_key(scope: &str, author: &DeviceId, token: &[u8; 16]) -> String {
    let mut hash = blake3::Hasher::new_derive_key("mewtual/member-reaction/receipt/v1");
    hash.update(scope.as_bytes())
        .update(author.as_bytes())
        .update(token);
    format!("\0v2-reaction/{}", hash.finalize().to_hex())
}

impl Intent {
    fn tag(&self, scope: &str) -> Result<String, ReplError> {
        if !valid_status_post_id(&self.post) || !valid_reaction_emoji(&self.emoji) {
            return Err(ReplError::Malformed);
        }
        let data =
            serde_json::to_string(&(&self.post, &self.emoji, self.on, self.token, self.target))
                .map_err(|_| ReplError::Malformed)?;
        Ok(format!("{scope}{data}"))
    }

    fn receipt_value(&self, tag: &str) -> String {
        format!(
            "{}/{}",
            blake3::Hash::from(self.target).to_hex(),
            blake3::hash(tag.as_bytes()).to_hex()
        )
    }

    fn change(
        &self,
        mut base: AutoCommit,
        author: &DeviceId,
        tag: &str,
        receipt: &str,
    ) -> Result<Change, ReplError> {
        if reaction_target(&base, &self.post).map_err(invalid)? != Some(self.target) {
            return Err(ReplError::EpochScope);
        }
        if !base.get_all(ROOT, receipt).map_err(invalid)?.is_empty() {
            return Err(ReplError::EpochScope);
        }
        let mut actor = blake3::Hasher::new_derive_key("mewtual/member-reaction/actor/v1");
        actor
            .update(author.as_bytes())
            .update(&(tag.len() as u64).to_be_bytes())
            .update(tag.as_bytes());
        let mut heads = base.get_heads();
        heads.sort_unstable();
        for head in heads {
            actor.update(&head.0);
        }
        base.set_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
        if !set_portable_reaction(
            &mut base,
            &self.post,
            &self.emoji,
            author.as_bytes(),
            self.on,
        )
        .map_err(invalid)?
        {
            return Err(ReplError::EpochScope);
        }
        base.put(ROOT, receipt, self.receipt_value(tag))
            .map_err(invalid)?;
        base.commit_with(CommitOptions::default().with_message(tag));
        base.get_last_local_change().ok_or(ReplError::Malformed)
    }
}

/// Origins allowed in the shared graph. The caller also checks that every parent
/// is in that graph. The storage reservation uses the same rule as the writer.
pub(super) fn shareable(op: &SignedOp, tag: &str, founder: &[u8; 32]) -> bool {
    (op.author_pubkey.as_slice() == founder && !tag.starts_with(WITNESS))
        || tag.starts_with(PREFIX)
        || tag.starts_with(member_post::PREFIX)
}

/// Build only the releasable causal graph. A pre-upgrade member's local edits
/// remain in their vault. They cannot become prerequisites for a shared reaction.
/// The enclosing journal bounds the walk to 2048 records and one MiB.
pub(super) fn portable_base(
    replica: &EncryptedDoc,
    founder: &[u8; 32],
    heads: Option<&[ChangeHash]>,
) -> Result<AutoCommit, ReplError> {
    let mut allowed = HashMap::new();
    for op in &replica.log {
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let tag = change.message().map(String::as_str).unwrap_or_default();
        if shareable(op, tag, founder) && change.deps().iter().all(|h| allowed.contains_key(h)) {
            allowed.insert(change.hash(), change);
        }
    }
    let changes = if let Some(heads) = heads {
        let mut seen = HashSet::new();
        let mut pending = heads.to_vec();
        let mut changes = Vec::new();
        while let Some(head) = pending.pop() {
            if !seen.insert(head) {
                continue;
            }
            let change = allowed.remove(&head).ok_or(ReplError::EpochScope)?;
            pending.extend_from_slice(change.deps());
            changes.push(change);
        }
        changes
    } else {
        allowed.into_values().collect()
    };
    let mut base = AutoCommit::new();
    base.apply_changes(changes).map_err(invalid)?;
    Ok(base)
}

impl MemberReaction {
    /// Returns None only for an older, local-only post. The caller preserves
    /// its original local behavior; a shared post always gets a portable edit.
    pub fn create(
        replica: &mut EncryptedDoc,
        fields: ReactionFields<'_>,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        founder: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Option<bool>, ReplError> {
        replica.check_doc(DocType::Status, 0)?;
        let scope = scope(group, profile, admission);
        let key = receipt_key(&scope, &device.device_id(), &fields.token);
        let visible = reaction_target(replica.doc(), fields.post).map_err(invalid)?;
        let for_target = |target| Intent {
            post: fields.post.into(),
            emoji: fields.emoji.into(),
            on: fields.on,
            token: fields.token,
            target,
        };
        let existing = replica.doc().get_all(ROOT, key.as_str()).map_err(invalid)?;
        if !existing.is_empty() {
            // An acknowledged operation remains idempotent after deletion.
            // Reuse against a different visible incarnation or intent is refused.
            for (value, _) in existing {
                let saved = value.to_str().ok_or(ReplError::EpochScope)?;
                let target = saved
                    .split_once('/')
                    .and_then(|(t, _)| blake3::Hash::from_hex(t).ok())
                    .ok_or(ReplError::EpochScope)?;
                let intent = for_target(*target.as_bytes());
                if visible.is_some_and(|current| current != intent.target)
                    || intent.receipt_value(&intent.tag(&scope)?) != saved
                {
                    return Err(ReplError::EpochScope);
                }
            }
            return Ok(Some(false));
        }
        // Honor an old preview's local receipt before promoting a fresh
        // operation. Reusing a token never rewrites a previous local decision.
        let device_id = device.device_id();
        let fingerprint = device_fingerprint(&device_id);
        let author = crate::announcements::AnnouncementAuthor {
            profile,
            actor: device_id.as_bytes(),
            fingerprint: &fingerprint,
            member: true,
            admission: None,
        };
        use crate::announcements::AnnouncementEdit;
        let edit = match visible {
            Some(target) => {
                AnnouncementEdit::ReactionOn(fields.post, fields.emoji, fields.on, target)
            }
            None => AnnouncementEdit::Reaction(fields.post, fields.emoji, fields.on),
        };
        if edit
            .select(replica.doc(), author, &fields.token, 0)?
            .is_none()
        {
            return Ok(Some(false));
        }
        // A withdrawn post remains in the causal graph. A fresh click must not publish
        // another reaction against bytes that the current feed no longer shows.
        if visible.is_some()
            && !replica
                .announcement_rows(founder, &device_id, admission)?
                .iter()
                .any(|row| row.post.id == fields.post && !row.private_draft && !row.withdrawn)
        {
            return Ok(Some(false));
        }
        let base = portable_base(replica, founder, None)?;
        let Some(target) = reaction_target(&base, fields.post).map_err(invalid)? else {
            return Ok(None);
        };
        if visible != Some(target) {
            return Err(ReplError::EpochScope);
        }
        let intent = for_target(target);
        let tag = intent.tag(&scope)?;
        let change = intent.change(base, &device.device_id(), &tag, &key)?;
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
            || change.deps().len() > MAX_DEPS
            || tag.len() > MAX_TAG
        {
            return Err(ReplError::EpochBound);
        }
        let prefix = format!(
            "{PREFIX}{}/",
            WorkspaceDocument::Announcements.origin(group, profile)
        );
        let (admission, json) = tag
            .strip_prefix(&prefix)
            .and_then(|s| s.split_once('/'))
            .ok_or(ReplError::EpochScope)?;
        let admission = *blake3::Hash::from_hex(admission)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        let (post, emoji, on, token, target) =
            serde_json::from_str(json).map_err(|_| ReplError::Malformed)?;
        let intent = Intent {
            post,
            emoji,
            on,
            token,
            target,
        };
        let scope = scope(group, profile, &admission);
        if intent.tag(&scope)? != *tag {
            return Err(ReplError::Malformed);
        }
        let receipt = receipt_key(&scope, &op.author_device, &intent.token);
        Ok(Self {
            op,
            admission,
            intent,
            receipt,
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
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let base = portable_base(replica, founder, Some(change.deps()))?;
        let checked = self.intent.change(
            base,
            &self.op.author_device,
            change.message().ok_or(ReplError::Malformed)?,
            &self.receipt,
        )?;
        if checked.raw_bytes() != self.op.delta {
            return Err(ReplError::EpochScope);
        }
        self.install(replica, checked)
    }
    /// Only the locally authenticated journal can skip an already accepted
    /// semantic proof. Network ingress always calls apply_verified.
    pub(super) fn restore_admitted(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if change
            .deps()
            .iter()
            .any(|h| replica.doc.get_change_by_hash(h).is_none())
        {
            return Err(ReplError::EpochScope);
        }
        self.install(replica, change)
    }
    fn install(self, replica: &mut EncryptedDoc, change: Change) -> Result<(), ReplError> {
        replica.doc.apply_changes([change]).map_err(invalid)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::announcements::{
        append_status_message, delete_status_message_in_doc, read_status_messages,
        write_status_may_post,
    };

    const KIND: WorkspaceDocument = WorkspaceDocument::Announcements;
    const GROUP: &[u8] = b"reaction-test";
    const PROFILE: [u8; 32] = [17; 32];
    const ADMISSION: [u8; 32] = [42; 32];
    const POST: &str = "aabbccddaabbccddaabbccddaabbccdd";

    // Reproduce the exact generic founder and older member-local journal format.
    fn generic(
        doc: &mut EncryptedDoc,
        author: &MlsDevice,
        edit: impl FnOnce(&mut AutoCommit),
    ) -> SignedOp {
        doc.doc
            .set_actor(ActorId::from(author.device_id().as_bytes().as_slice()));
        edit(&mut doc.doc);
        doc.doc
            .commit_with(CommitOptions::default().with_message(KIND.origin(GROUP, &PROFILE)));
        let change = doc.doc.get_last_local_change().unwrap();
        let op = SignedOp::sign(author, DocType::Status, 0, change.raw_bytes().to_vec()).unwrap();
        assert!(doc.record(op.clone()));
        op
    }
    fn fields(on: bool, n: u8) -> ReactionFields<'static> {
        ReactionFields {
            post: POST,
            emoji: "tea",
            on,
            token: [n; 16],
        }
    }
    fn checked(op: SignedOp) -> MemberReaction {
        MemberReaction::inspect(op, GROUP, &PROFILE).unwrap()
    }
    fn reader(post: &SignedOp, author: &MlsDevice, founder: &[u8; 32]) -> EncryptedDoc {
        let mut d = EncryptedDoc::new(DocType::Status, 0, &author.device_id());
        VerifiedFounderWorkspace::verify(KIND, post.clone(), GROUP, founder, &PROFILE)
            .unwrap()
            .apply(&mut d)
            .unwrap();
        d
    }
    #[test]
    fn member_reaction_retries_and_reopens_without_exporting_a_private_predecessor() {
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let founder = owner.public_key_bytes().try_into().unwrap();
        let mut origin = EncryptedDoc::new(DocType::Status, 0, &owner.device_id());
        let post = generic(&mut origin, &owner, |doc| {
            append_status_message(doc, POST, "founder", "shared", 5).unwrap()
        });
        let mut local = reader(&post, &writer, &founder);
        let private_id = "ee".repeat(16);
        generic(&mut local, &writer, |d| {
            append_status_message(d, &private_id, "old", "private", 6).unwrap()
        });
        let mut remote = reader(&post, &owner, &founder);

        for (on, token) in [(true, 7), (false, 8)] {
            let apply = |d: &mut EncryptedDoc| {
                MemberReaction::create(
                    d,
                    fields(on, token),
                    GROUP,
                    &PROFILE,
                    &ADMISSION,
                    &founder,
                    &writer,
                )
                .unwrap()
            };
            assert_eq!(apply(&mut local), Some(true));
            let op = local.log.last().unwrap().clone();
            assert_eq!(apply(&mut local), Some(false));
            let accepted = checked(op.clone());
            assert_eq!(accepted.admission(), ADMISSION);
            assert!(accepted.apply(&mut remote, &founder).unwrap());
            assert!(!checked(op.clone()).apply(&mut remote, &founder).unwrap());
            assert_eq!(read_status_messages(remote.doc()).len(), 1);
            assert_eq!(
                read_status_messages(remote.doc())[0].reactions.len(),
                usize::from(on)
            );

            let receipt =
                WitnessedWorkspaceEdit::certify(AuthenticatedEdit::Reaction(checked(op)), &owner)
                    .unwrap();
            assert!(receipt.apply(&mut remote, true).unwrap());
            let bytes = remote.workspace_document_log(KIND).unwrap();
            remote = EncryptedDoc::restore_workspace_document_log(
                KIND,
                &bytes,
                &owner.device_id(),
                GROUP,
                &PROFILE,
            )
            .unwrap();
        }
        assert_eq!(read_status_messages(local.doc()).len(), 2);
        let private = ReactionFields {
            post: &private_id,
            ..fields(true, 9)
        };
        assert_eq!(
            MemberReaction::create(
                &mut local, private, GROUP, &PROFILE, &ADMISSION, &founder, &writer
            )
            .unwrap(),
            None
        );
        let bytes = local.workspace_document_log(KIND).unwrap();
        let cold = EncryptedDoc::restore_workspace_document_log(
            KIND,
            &bytes,
            &writer.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        assert_eq!(
            read_status_messages(cold.doc()),
            read_status_messages(local.doc())
        );
    }

    #[test]
    fn portable_desired_state_supersedes_an_older_local_reaction_on_the_same_post() {
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let founder = owner.public_key_bytes().try_into().unwrap();
        let mut origin = EncryptedDoc::new(DocType::Status, 0, &owner.device_id());
        let post = generic(&mut origin, &owner, |d| {
            append_status_message(d, POST, "founder", "shared", 5).unwrap()
        });
        for steps in [&[false][..], &[true, false][..]] {
            let mut local = reader(&post, &writer, &founder);
            let mut peer = reader(&post, &owner, &founder);
            generic(&mut local, &writer, |d| {
                assert!(crate::announcements::set_device_reaction(
                    d,
                    POST,
                    "tea",
                    writer.device_id().as_bytes(),
                    true
                )
                .unwrap());
                assert!(crate::announcements::set_device_reaction(
                    d,
                    POST,
                    "old",
                    writer.device_id().as_bytes(),
                    true
                )
                .unwrap());
            });
            for (index, &on) in steps.iter().enumerate() {
                MemberReaction::create(
                    &mut local,
                    fields(on, index as u8),
                    GROUP,
                    &PROFILE,
                    &ADMISSION,
                    &founder,
                    &writer,
                )
                .unwrap();
                checked(local.log.last().unwrap().clone())
                    .apply(&mut peer, &founder)
                    .unwrap();
                for (replica, device, private) in
                    [(&mut local, &writer, true), (&mut peer, &owner, false)]
                {
                    let bytes = replica.workspace_document_log(KIND).unwrap();
                    *replica = EncryptedDoc::restore_workspace_document_log(
                        KIND,
                        &bytes,
                        &device.device_id(),
                        GROUP,
                        &PROFILE,
                    )
                    .unwrap();
                    let rows = read_status_messages(replica.doc());
                    let owned = |emoji| {
                        rows[0].reactions.iter().any(|r| {
                            r.emoji == emoji
                                && r.by
                                    == [blake3::Hash::from(*writer.device_id().as_bytes())
                                        .to_hex()
                                        .to_string()]
                        })
                    };
                    assert_eq!(owned("tea"), on);
                    assert_eq!(owned("old"), private);
                    if private {
                        let device_id = writer.device_id();
                        let author = crate::announcements::AnnouncementAuthor {
                            profile: &PROFILE,
                            actor: device_id.as_bytes(),
                            fingerprint: "old",
                            member: true,
                            admission: None,
                        };
                        assert!(
                            crate::announcements::AnnouncementEdit::Reaction(POST, "tea", !on)
                                .select(replica.doc(), author, &[77; 16], 0)
                                .is_err()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_full_announcement_feed_still_funds_the_reaction_witness_policy_close_and_delete() {
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let founder = owner.public_key_bytes().try_into().unwrap();
        let mut origin = EncryptedDoc::new(DocType::Status, 0, &owner.device_id());
        let post = generic(&mut origin, &owner, |doc| {
            write_status_may_post(doc, true).unwrap();
            append_status_message(doc, POST, "founder", "shared", 5).unwrap();
        });
        let mut sender = reader(&post, &writer, &founder);
        MemberReaction::create(
            &mut sender,
            fields(true, 17),
            GROUP,
            &PROFILE,
            &ADMISSION,
            &founder,
            &writer,
        )
        .unwrap();
        let op = sender.log.last().unwrap().clone();
        checked(op.clone()).apply(&mut origin, &founder).unwrap();
        let mut last = origin.workspace_document_log(KIND).unwrap();
        let mut reached_bound = false;
        for n in 0..96 {
            let body = format!("{n:05}{}", "x".repeat(30_000));
            generic(&mut origin, &owner, |d| {
                crate::announcements::edit_status_message_in_doc(d, POST, &body, n + 6).unwrap();
            });
            match origin.workspace_document_log(KIND) {
                Ok(log) => last = log,
                Err(ReplError::EpochBound) => {
                    reached_bound = true;
                    break;
                }
                Err(other) => panic!("unexpected limit: {other:?}"),
            }
        }
        assert!(reached_bound);
        let mut held = EncryptedDoc::restore_workspace_document_log(
            KIND,
            &last,
            &owner.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        let witness =
            WitnessedWorkspaceEdit::certify(AuthenticatedEdit::Reaction(checked(op)), &owner)
                .unwrap();
        assert!(witness.apply(&mut held, true).unwrap());
        held.workspace_document_log(KIND).unwrap();
        generic(&mut held, &owner, |doc| {
            write_status_may_post(doc, false).unwrap()
        });
        held.workspace_document_log(KIND).unwrap();
        generic(&mut held, &owner, |doc| {
            assert!(delete_status_message_in_doc(doc, POST).unwrap());
        });
        let last = held.workspace_document_log(KIND).unwrap();
        let cold = EncryptedDoc::restore_workspace_document_log(
            KIND,
            &last,
            &owner.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        assert!(!crate::announcements::read_status_may_post(cold.doc()));
        assert!(read_status_messages(cold.doc()).is_empty());
    }

    #[test]
    fn reaction_cannot_write_policy_or_follow_a_replaced_post_or_reuse_another_admissions_receipt()
    {
        let owner = MlsDevice::generate().unwrap();
        let writer = MlsDevice::generate().unwrap();
        let founder = owner.public_key_bytes().try_into().unwrap();
        let mut origin = EncryptedDoc::new(DocType::Status, 0, &owner.device_id());
        let post = generic(&mut origin, &owner, |doc| {
            append_status_message(doc, POST, "founder", "old", 5).unwrap()
        });
        let mut local = reader(&post, &writer, &founder);
        let mut target = reader(&post, &owner, &founder);
        MemberReaction::create(
            &mut local,
            fields(true, 3),
            GROUP,
            &PROFILE,
            &ADMISSION,
            &founder,
            &writer,
        )
        .unwrap();
        let raw = local.log.last().unwrap().clone();
        assert!(MemberReaction::inspect(raw.clone(), b"another group", &PROFILE).is_err());
        let valid = Change::from_bytes(raw.delta.clone()).unwrap();
        let mut forged = portable_base(&target, &founder, Some(valid.deps())).unwrap();
        forged.set_actor(valid.actor_id().clone());
        write_status_may_post(&mut forged, true).unwrap();
        forged.commit_with(CommitOptions::default().with_message(valid.message().unwrap()));
        let malicious = SignedOp::sign(
            &writer,
            DocType::Status,
            0,
            forged.get_last_local_change().unwrap().raw_bytes().to_vec(),
        )
        .unwrap();
        assert!(checked(malicious).apply(&mut target, &founder).is_err());
        assert!(!crate::announcements::read_status_may_post(target.doc()));

        let shown = reaction_target(local.doc(), POST).unwrap().unwrap();
        // The replacement is concurrent with the original reaction.
        let replacement = generic(&mut origin, &owner, |doc| {
            delete_status_message_in_doc(doc, POST).unwrap();
            append_status_message(doc, POST, "founder", "new", 6).unwrap();
        });
        for d in [&mut local, &mut target] {
            VerifiedFounderWorkspace::verify(KIND, replacement.clone(), GROUP, &founder, &PROFILE)
                .unwrap()
                .apply(d)
                .unwrap();
        }
        let pending = crate::announcements::AnnouncementEdit::ReactionOn(POST, "tea", true, shown);
        assert!(!pending.target_current(local.doc()).unwrap());
        assert!(checked(raw).apply(&mut target, &founder).unwrap());
        assert!(read_status_messages(target.doc())[0].reactions.is_empty());
        assert!(MemberReaction::create(
            &mut local,
            fields(true, 3),
            GROUP,
            &PROFILE,
            &ADMISSION,
            &founder,
            &writer
        )
        .is_err());
        assert_eq!(
            MemberReaction::create(
                &mut local,
                fields(true, 3),
                GROUP,
                &PROFILE,
                &[99; 32],
                &founder,
                &writer
            )
            .unwrap(),
            Some(true)
        );
        assert_eq!(
            checked(local.log.last().unwrap().clone()).admission(),
            [99; 32]
        );
    }
}
