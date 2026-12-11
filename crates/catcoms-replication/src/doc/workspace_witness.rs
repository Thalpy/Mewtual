//! A founder witnesses one exact member edit while its admission is current.
//! A fresh reader can then verify the original after the author leaves. The
//! receipt itself never becomes a causal head or lends authority to later edits.
use super::*;
use crate::{file_index::bounded_file_bytes, WorkspaceDocument};
use automerge::transaction::CommitOptions;
pub enum AuthenticatedEdit {
    File(VerifiedMemberFile),
    Wiki(MemberWikiSave),
    Event(MemberCalendarEdit),
    Reaction(MemberReaction),
    Post(MemberPost),
}
catcoms_rt::redacted_debug! {AuthenticatedEdit;WitnessedWorkspaceEdit;}
impl AuthenticatedEdit {
    fn op(&self) -> &SignedOp {
        match self {
            Self::File(f) => &f.op,
            Self::Wiki(w) => &w.op,
            Self::Event(e) => &e.op,
            Self::Reaction(r) => &r.op,
            Self::Post(p) => &p.op,
        }
    }
    fn kind(&self) -> WorkspaceDocument {
        match self {
            Self::File(_) => WorkspaceDocument::Files,
            Self::Wiki(_) => WorkspaceDocument::Wiki,
            Self::Event(_) => WorkspaceDocument::Calendar,
            Self::Reaction(_) | Self::Post(_) => WorkspaceDocument::Announcements,
        }
    }
    fn verify(op: SignedOp, group: &[u8], profile: &[u8; 32]) -> Result<Self, ReplError> {
        match op.doc_type {
            DocType::FileIndex => VerifiedMemberFile::verify(op, group, profile).map(Self::File),
            DocType::Calendar => MemberCalendarEdit::inspect(op, group, profile).map(Self::Event),
            DocType::Status if MemberPost::recognizes(&op) => {
                MemberPost::inspect(op, group, profile).map(Self::Post)
            }
            DocType::Status => MemberReaction::inspect(op, group, profile).map(Self::Reaction),
            DocType::Wiki => MemberWikiSave::inspect(op, group, profile).map(Self::Wiki),
            _ => Err(ReplError::Malformed),
        }
    }
}
pub struct WitnessedWorkspaceEdit {
    original: AuthenticatedEdit,
    certificate: SignedOp,
}
fn tags(kind: WorkspaceDocument) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        WorkspaceDocument::Profiles => return None,
        WorkspaceDocument::Calendar => (member_calendar::PREFIX, "mewtual/member-event/witness/1/"),
        WorkspaceDocument::Announcements => (member_reaction::PREFIX, member_reaction::WITNESS),
        WorkspaceDocument::Files => ("mewtual/file-add/1/", "mewtual/file-add/witness/1/"),
        WorkspaceDocument::Wiki => (
            "mewtual/member-wiki/body/1/",
            "mewtual/member-wiki/witness/1/",
        ),
    })
}
/// Exchange the paid future receipt allowance for the actual record when its
/// signed hash appears. This scans only the verified, bounded vault journal.
pub(super) fn reserve_receipt(
    kind: WorkspaceDocument,
    change: &Change,
    op: &SignedOp,
    encoded_len: usize,
    pending: &mut std::collections::BTreeMap<[u8; 32], usize>,
) -> Result<(), ReplError> {
    let (raw, witness) = tags(kind).ok_or(ReplError::Malformed)?;
    let tag = change.message().map(String::as_str).unwrap_or("");
    // Release the separately funded clock only for the exact review proposal.
    let clock_key = |id: &[u8; 32]| blake3::derive_key("mewtual/wiki/reserved-clock/v1", id);
    if let Some(tag) = WikiReviewClock::tagged(change) {
        let id = tag
            .split('/')
            .nth(1)
            .and_then(|id| blake3::Hash::from_hex(id).ok())
            .ok_or(ReplError::Malformed)?;
        if pending.remove(&clock_key(id.as_bytes())).is_none() {
            return Err(ReplError::Malformed);
        }
        return Ok(());
    }
    if let Some(digest) = tag.strip_prefix(witness) {
        let id = blake3::Hash::from_hex(digest).map_err(|_| ReplError::Malformed)?;
        if pending.remove(id.as_bytes()).is_none() {
            return Err(ReplError::Malformed);
        }
    } else if tag.starts_with(raw)
        || (kind == WorkspaceDocument::Announcements && tag.starts_with(member_post::PREFIX))
    {
        // Signed envelope, fixed scalar, actor, tag and frame lengths.
        pending.insert(op.hash(), encoded_len.saturating_add(512));
        if kind == WorkspaceDocument::Wiki && member_wiki::header_days(change)? != 0 {
            pending.insert(clock_key(&op.hash()), 1536);
        }
    }
    Ok(())
}
impl WitnessedWorkspaceEdit {
    fn change(original: &AuthenticatedEdit, founder: &[u8]) -> Result<Change, ReplError> {
        let kind = original.kind();
        let hash = original.op().hash();
        let domain = match kind {
            WorkspaceDocument::Files => "mewtual/file-add/witness-actor/v1",
            WorkspaceDocument::Profiles => return Err(ReplError::Malformed),
            WorkspaceDocument::Calendar => "mewtual/member-event/witness-actor/v1",
            WorkspaceDocument::Wiki => "mewtual/member-wiki/witness-actor/v1",
            WorkspaceDocument::Announcements => "mewtual/member-reaction/witness-actor/v1",
        };
        let mut actor = blake3::Hasher::new_derive_key(domain);
        actor.update(founder).update(&hash);
        let mut doc =
            AutoCommit::new().with_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
        doc.put(ROOT, "original", ScalarValue::Bytes(original.op().encode()))
            .map_err(|_| ReplError::Malformed)?;
        let (_, prefix) = tags(kind).ok_or(ReplError::Malformed)?;
        doc.commit_with(
            CommitOptions::default()
                .with_message(format!("{prefix}{}", blake3::Hash::from(hash).to_hex())),
        );
        doc.get_last_local_change().ok_or(ReplError::Malformed)
    }
    pub fn certify(original: AuthenticatedEdit, device: &MlsDevice) -> Result<Self, ReplError> {
        let change = Self::change(&original, &device.public_key_bytes())?;
        let certificate = SignedOp::sign(
            device,
            original.kind().doc_type(),
            0,
            change.raw_bytes().to_vec(),
        )?;
        Ok(Self {
            original,
            certificate,
        })
    }
    pub fn recognize(op: &SignedOp) -> bool {
        let Some((_, prefix)) = WorkspaceDocument::from_doc_type(op.doc_type).and_then(tags) else {
            return false;
        };
        op.delta.len() <= 256 * 1024
            && crate::bounded_change::check_projection(&op.delta, 1).is_ok()
            && Change::from_bytes(op.delta.clone())
                .is_ok_and(|c| c.message().is_some_and(|t| t.starts_with(prefix)))
    }
    pub fn verify(
        op: SignedOp,
        group: &[u8],
        profile: &[u8; 32],
        founder: &[u8; 32],
    ) -> Result<Self, ReplError> {
        if !Self::recognize(&op)
            || op.doc_id != 0
            || op.domain_op.is_some()
            || op.author_pubkey.as_slice() != founder
            || !op.verify()
        {
            return Err(ReplError::BadSignature);
        }
        let c = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if c.seq() != 1 || !c.deps().is_empty() {
            return Err(ReplError::EpochScope);
        }
        let mut scratch = AutoCommit::new();
        scratch
            .apply_changes([c])
            .map_err(|_| ReplError::Malformed)?;
        let inner = bounded_file_bytes(&scratch, &ROOT, "original", 256 * 1024)
            .ok_or(ReplError::Malformed)?;
        let inner = SignedOp::decode(&inner)?;
        if inner.doc_type != op.doc_type {
            return Err(ReplError::EpochScope);
        }
        let original = AuthenticatedEdit::verify(inner, group, profile)?;
        if Self::change(&original, founder)?.raw_bytes() != op.delta {
            return Err(ReplError::EpochScope);
        }
        Ok(Self {
            original,
            certificate: op,
        })
    }
    #[cfg(test)]
    pub(super) fn certificate(&self) -> &SignedOp {
        &self.certificate
    }
    pub(super) fn restore_receipt(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        if !replica.applied.contains(&self.original.op().hash())
            || !replica.record(self.certificate)
        {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
    pub fn hash(&self) -> [u8; 32] {
        self.certificate.hash()
    }
    pub fn kind(&self) -> WorkspaceDocument {
        self.original.kind()
    }
    pub fn file_size(&self) -> Option<u64> {
        match &self.original {
            AuthenticatedEdit::File(f) => Some(f.total_size()),
            _ => None,
        }
    }
    pub fn seal(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, ReplError> {
        Ok(SealedOp::seal(&self.certificate, group, device, rng)?.encode())
    }
    /// On initial observation, the founder must enforce today's policy before
    /// its receipt can be committed. Replayed receipts attest that historical
    /// decision; their inner change still undergoes exact causal reconstruction.
    pub fn apply(self, replica: &mut EncryptedDoc, fresh: bool) -> Result<bool, ReplError> {
        replica.check_doc(self.kind().doc_type(), 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        let mut budget = replica.workspace_budget(self.kind())?;
        budget.charge(&self.certificate.delta)?;
        if !replica.applied.contains(&self.original.op().hash()) {
            budget.charge(&self.original.op().delta)?;
            match self.original {
                AuthenticatedEdit::File(f) => f.apply_verified(replica)?,
                AuthenticatedEdit::Event(e) => e.apply_verified(replica)?,
                AuthenticatedEdit::Post(p) => p.apply_verified(
                    replica,
                    self.certificate
                        .author_pubkey
                        .as_slice()
                        .try_into()
                        .map_err(|_| ReplError::Malformed)?,
                )?,
                AuthenticatedEdit::Reaction(r) => r.apply_verified(
                    replica,
                    self.certificate
                        .author_pubkey
                        .as_slice()
                        .try_into()
                        .map_err(|_| ReplError::Malformed)?,
                )?,
                AuthenticatedEdit::Wiki(w) if fresh => {
                    w.apply(replica)?;
                }
                AuthenticatedEdit::Wiki(w) => w.replay(replica)?,
            }
        }
        Ok(replica.record(self.certificate))
    }
}
