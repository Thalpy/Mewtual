//! A founder timestamps its first durable observation of a submitted review.
//! This single additive field never approves a page. It starts the same review
//! interval on every replica, independently of the submitting member's clock.
use super::*;
use crate::wiki::{AWAITING_REVIEW_CLOCK, DAY_MS, MAX_WIKI_REVIEW_DAYS};
use automerge::transaction::CommitOptions;

const PREFIX: &str = "mewtual/member-wiki/review-clock/1/";
pub struct WikiReviewClock {
    op: SignedOp,
    original: [u8; 32],
    key: String,
    days: u32,
}
catcoms_rt::redacted_debug! { WikiReviewClock; }
impl WikiReviewClock {
    #[allow(clippy::too_many_arguments)]
    fn change(
        group: &[u8],
        profile: &[u8; 32],
        founder: &[u8],
        original: [u8; 32],
        key: &str,
        days: u32,
        started: u64,
    ) -> Result<Change, ReplError> {
        if key.len() != 64
            || blake3::Hash::from_hex(key).is_err()
            || days == 0
            || days > MAX_WIKI_REVIEW_DAYS
        {
            return Err(ReplError::Malformed);
        }
        let expires = started
            .checked_add(u64::from(days) * DAY_MS)
            .filter(|n| *n < AWAITING_REVIEW_CLOCK)
            .ok_or(ReplError::Malformed)?;
        let scope = crate::WorkspaceDocument::Wiki.origin(group, profile);
        let tag = format!(
            "{PREFIX}{scope}/{}/{key}/{days}/{started}",
            blake3::Hash::from(original).to_hex()
        );
        let mut actor = blake3::Hasher::new_derive_key("mewtual/member-wiki/review-clock-actor/v1");
        actor.update(founder).update(tag.as_bytes());
        let mut doc =
            AutoCommit::new().with_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
        doc.put(ROOT, format!("\0wiki/review-start/{key}"), expires as i64)
            .map_err(|_| ReplError::Malformed)?;
        doc.commit_with(CommitOptions::default().with_message(tag));
        doc.get_last_local_change().ok_or(ReplError::Malformed)
    }
    pub fn issue(
        save: &MemberWikiSave,
        group: &[u8],
        profile: &[u8; 32],
        device: &MlsDevice,
        now: u64,
    ) -> Result<Option<Self>, ReplError> {
        let Some((key, days)) = save.review_identity()? else {
            return Ok(None);
        };
        let original = save.hash();
        let change = Self::change(
            group,
            profile,
            &device.public_key_bytes(),
            original,
            &key,
            days,
            now,
        )?;
        let op = SignedOp::sign(device, DocType::Wiki, 0, change.raw_bytes().to_vec())?;
        Ok(Some(Self {
            op,
            original,
            key,
            days,
        }))
    }
    pub(super) fn tagged(change: &Change) -> Option<&str> {
        change.message()?.strip_prefix(PREFIX)
    }
    pub fn recognize(op: &SignedOp) -> bool {
        op.doc_type == DocType::Wiki
            && op.delta.len() <= 1024
            && crate::bounded_change::check_projection(&op.delta, 1).is_ok()
            && Change::from_bytes(op.delta.clone()).is_ok_and(|c| Self::tagged(&c).is_some())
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
        let scope = format!("{}/", crate::WorkspaceDocument::Wiki.origin(group, profile));
        let mut fields = Self::tagged(&c)
            .and_then(|t| t.strip_prefix(&scope))
            .ok_or(ReplError::EpochScope)?
            .split('/');
        let mut field = || fields.next().ok_or(ReplError::Malformed);
        let original = *blake3::Hash::from_hex(field()?)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        let key = field()?.to_owned();
        let days = field()?.parse().map_err(|_| ReplError::Malformed)?;
        let started = field()?.parse().map_err(|_| ReplError::Malformed)?;
        if Self::change(group, profile, founder, original, &key, days, started)?.raw_bytes()
            != op.delta
        {
            return Err(ReplError::EpochScope);
        }
        Ok(Self {
            op,
            original,
            key,
            days,
        })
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
    pub fn apply(self, replica: &mut EncryptedDoc) -> Result<bool, ReplError> {
        replica.check_doc(DocType::Wiki, 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        // A receipt may arrive before its original. The periodic catch-up pass
        // retries it after admission. Look up the signed op, not a visible label.
        let raw = replica
            .log
            .iter()
            .find(|op| op.hash() == self.original)
            .ok_or(ReplError::EpochScope)?;
        let raw_change = Change::from_bytes(raw.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if !raw_change
            .message()
            .is_some_and(|t| t.starts_with(member_wiki::PREFIX))
            || raw_change.actor_id().to_hex_string() != self.key
            || member_wiki::header_days(&raw_change)? != self.days
        {
            return Err(ReplError::EpochScope);
        }
        self.restore_admitted(replica)
    }
    /// Original matching was checked on ingress. The local authenticated log
    /// still proves predecessor order without re-hashing every previous entry.
    pub(super) fn restore_admitted(self, replica: &mut EncryptedDoc) -> Result<bool, ReplError> {
        if !replica.applied.contains(&self.original) {
            return Err(ReplError::EpochScope);
        }
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        replica
            .doc
            .apply_changes([change])
            .map_err(|_| ReplError::Malformed)?;
        Ok(replica.record(self.op))
    }
}
