//! Local V2 Wiki storage retains the original signed changes. Reconstruct
//! from those bounded, uncompressed changes instead of trusting a compressed
//! whole-document image with an independently supplied operation log.
use super::*;
use crate::bounded_change::WikiBudget;
#[cfg(test)]
use crate::wiki::WIKI_DOC;

const MAX_CHANGES: usize = 2048;
const MAX_LOG_BYTES: usize = 1024 * 1024;

/// One slot for a generic founder/legacy removal and two for each portable
/// creation. Each variant might be removed and witnessed independently.
pub(super) fn calendar_retirement_slots(doc: &AutoCommit) -> usize {
    let mut slots = 0;
    for row in crate::calendar::read_events(doc) {
        let mut portable = 0;
        let mut legacy = false;
        if let Some(hashes) = crate::calendar::event_creates(doc, &row.id) {
            for hash in hashes {
                if ReadDoc::get_change_by_hash(doc, &hash).is_some_and(|c| {
                    c.message()
                        .is_some_and(|t| t.starts_with(member_calendar::PREFIX))
                }) {
                    portable += 1;
                } else {
                    legacy = true;
                }
            }
        }
        slots += 2 * portable + usize::from(legacy || portable == 0);
    }
    slots
}
/// Count, byte and expanded-column limits must all fund the remaining work.
pub(super) fn calendar_can_retire_all(
    count: usize,
    bytes: usize,
    live: usize,
    budget: &WikiBudget,
) -> bool {
    count.saturating_add(live) <= MAX_CHANGES
        && bytes
            .saturating_add(live.saturating_mul(2 * 1024))
            .saturating_add(256)
            <= MAX_LOG_BYTES
        && budget.funds_calendar_deletes(live as u64)
}

/// An original workspace revision whose namespace, signer, actor, signed group and
/// profile were checked independently of any local Automerge replica.
pub struct VerifiedFounderWorkspace(SignedOp, crate::WorkspaceDocument);
catcoms_rt::redacted_debug! {VerifiedFounderWorkspace;}

impl VerifiedFounderWorkspace {
    pub fn verify(
        kind: crate::WorkspaceDocument,
        op: SignedOp,
        group: &[u8],
        signer: &[u8; 32],
        profile: &[u8; 32],
    ) -> Result<Self, ReplError> {
        if op.doc_type != kind.doc_type() || op.doc_id != 0 || op.domain_op.is_some() {
            return Err(ReplError::Malformed);
        }
        if op.author_pubkey.as_slice() != signer || !op.verify() {
            return Err(ReplError::BadSignature);
        }
        WikiBudget::new().charge(&op.delta)?;
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if change.message().map(String::as_str) != Some(kind.origin(group, profile).as_str())
            || change.actor_id().to_bytes() != op.author_device.as_bytes()
        {
            return Err(ReplError::EpochScope);
        }
        Ok(Self(op, kind))
    }

    /// Called by the original selected SDK only after entering its key-use cut.
    pub fn seal(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl catcoms_rt::CryptoRngCore,
    ) -> Result<Vec<u8>, ReplError> {
        Ok(SealedOp::seal(&self.0, group, device, rng)?.encode())
    }

    /// Check the selected epoch before deriving any decryption key.
    pub fn open(
        sealed: &SealedOp,
        group: &ServerGroup,
        device: &MlsDevice,
        signer: &[u8; 32],
        profile: &[u8; 32],
    ) -> Result<Self, ReplError> {
        let kind =
            crate::WorkspaceDocument::from_doc_type(sealed.doc_type).ok_or(ReplError::Malformed)?;
        if sealed.doc_id != 0 {
            return Err(ReplError::Malformed);
        }
        if sealed.epoch != group.epoch() {
            return Err(ReplError::EpochUnavailable(sealed.epoch));
        }
        let key = zeroize::Zeroizing::new(group.channel_secret(device, kind.doc_type(), 0)?);
        Self::verify(
            kind,
            sealed.open(&key)?,
            group.group_id_ref(),
            signer,
            profile,
        )
    }

    pub fn kind(&self) -> crate::WorkspaceDocument {
        self.1
    }

    pub fn hash(&self) -> [u8; 32] {
        self.0.hash()
    }

    pub fn apply(self, replica: &mut EncryptedDoc) -> Result<bool, ReplError> {
        replica.check_doc(self.1.doc_type(), 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        replica.workspace_budget(self.1)?.charge(&self.0.delta)?;
        let parsed = Change::from_bytes(self.0.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if parsed
            .deps()
            .iter()
            .any(|hash| replica.doc.get_change_by_hash(hash).is_none())
        {
            // The periodic authenticated journal will retry after the missing
            // predecessor arrives. Never announce a buffered op as visible.
            return Err(ReplError::EpochScope);
        }
        replica
            .apply_signed_tracked_observed(self.0, |_, _| {})
            .map(|applied| applied.is_some())
    }
}
impl EncryptedDoc {
    /// Derive the remaining resource allowance from the actual selected log.
    pub(super) fn workspace_budget(
        &self,
        kind: crate::WorkspaceDocument,
    ) -> Result<WikiBudget, ReplError> {
        self.check_doc(kind.doc_type(), 0)?;
        if self.log.len() >= MAX_CHANGES {
            return Err(ReplError::EpochBound);
        }
        let mut budget = WikiBudget::new();
        for op in &self.log {
            budget.charge(&op.delta)?;
        }
        Ok(budget)
    }

    /// Plaintext for a membership-bound vault record. A caller must seal
    /// the bytes before writing them. Never return this buffer through IPC.
    pub fn workspace_document_log(
        &mut self,
        kind: crate::WorkspaceDocument,
    ) -> Result<zeroize::Zeroizing<Vec<u8>>, ReplError> {
        self.workspace_document_log_scoped(kind, None)
    }

    /// Seal callers supply the authenticated founder so a private local change cannot
    /// hide the independent shared heads needed for a member's future deletion.
    pub fn workspace_document_log_scoped(
        &mut self,
        kind: crate::WorkspaceDocument,
        founder: Option<&[u8; 32]>,
    ) -> Result<zeroize::Zeroizing<Vec<u8>>, ReplError> {
        self.check_doc(kind.doc_type(), 0)?;
        if self.log.len() > MAX_CHANGES {
            return Err(ReplError::EpochBound);
        }
        let mut budget = WikiBudget::new();
        let mut unwitnessed = std::collections::BTreeMap::new();
        let mut member_announcements = false;
        let mut shared_changes = HashSet::new();
        let mut shared_heads = HashSet::new();
        let mut log = Encoder::new();
        log.put_u32(self.log.len() as u32);
        for op in &self.log {
            budget.charge(&op.delta)?;
            let bytes = zeroize::Zeroizing::new(op.encode());
            if log.len() + 4 + bytes.len() > MAX_LOG_BYTES {
                return Err(ReplError::EpochBound);
            }
            let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
            member_announcements |= kind == crate::WorkspaceDocument::Announcements
                && change.message().is_some_and(|t| {
                    t.starts_with(member_reaction::PREFIX) || t.starts_with(member_post::PREFIX)
                });
            if kind == crate::WorkspaceDocument::Announcements
                && founder.is_some_and(|key| {
                    member_reaction::shareable(
                        op,
                        change.message().map(String::as_str).unwrap_or(""),
                        key,
                    )
                })
                && change
                    .deps()
                    .iter()
                    .all(|parent| shared_changes.contains(parent))
            {
                for parent in change.deps() {
                    shared_heads.remove(parent);
                }
                shared_changes.insert(change.hash());
                shared_heads.insert(change.hash());
            }
            workspace_witness::reserve_receipt(kind, &change, op, bytes.len(), &mut unwitnessed)?;
            log.put_bytes(&bytes).map_err(|_| ReplError::Malformed)?;
        }
        if kind == crate::WorkspaceDocument::Wiki && !unwitnessed.is_empty() {
            let count = unwitnessed.len();
            if self.log.len() + count > MAX_CHANGES
                || log.len() + 256 + unwitnessed.values().sum::<usize>() > MAX_LOG_BYTES
                || !budget.funds_calendar_deletes(count as u64)
            {
                return Err(ReplError::EpochBound);
            }
        }
        if kind == crate::WorkspaceDocument::Files {
            use crate::file_index::file_index_lists;
            let lists = file_index_lists(self.doc()).map_err(|_| ReplError::Malformed)?;
            let live = lists
                .iter()
                .map(|list| self.doc().length(list))
                .sum::<usize>();
            // The first deletion collapses all current parallel ADD heads to
            // one. Its causal-frontier allowance is released in the same save.
            let heads_bytes = if live == 0 {
                0
            } else {
                32 * self.doc.get_heads().len()
            };
            let future_receipts = unwitnessed.len();
            let future_bytes = unwitnessed.values().copied().sum::<usize>();
            if self
                .log
                .len()
                .saturating_add(live)
                .saturating_add(future_receipts)
                > MAX_CHANGES
                || log
                    .len()
                    .saturating_add(256)
                    .saturating_add(heads_bytes)
                    .saturating_add(1536usize.saturating_mul(live))
                    .saturating_add(future_bytes)
                    > MAX_LOG_BYTES
                || !budget.funds_calendar_deletes((live + future_receipts) as u64)
            {
                return Err(ReplError::EpochBound);
            }
        }
        if kind == crate::WorkspaceDocument::Calendar {
            let retirement = calendar_retirement_slots(self.doc());
            let receipts = unwitnessed.len();
            let future_bytes = unwitnessed.values().sum::<usize>();
            // A generic founder removal can follow a broad frontier even
            // after every portable ADD was removed by a different peer.
            let frontier = if retirement == 0 {
                0
            } else {
                32 * self.doc.get_heads().len().saturating_sub(1)
            };
            if !calendar_can_retire_all(
                self.log.len() + receipts,
                log.len() + future_bytes + frontier,
                retirement,
                &budget,
            ) || !budget.funds_calendar_deletes((retirement + receipts) as u64)
            {
                return Err(ReplError::EpochBound);
            }
        }
        if kind == crate::WorkspaceDocument::Announcements {
            // Deletes and closing a member-open feed each append a signed receipt
            // plus the semantic change. Leave room for both after every edit.
            // A conflicting display ID can hide several creations. Each still
            // needs headroom for moderation once the conflict is resolved.
            let rows = crate::announcements::status_post_candidates(self.doc())
                .map_err(|_| ReplError::Malformed)?;
            let exits =
                rows.len() + usize::from(crate::announcements::read_status_may_post(self.doc()));
            // Each portable creation may be retired by its member while the founder is away.
            // That delete itself needs a second record holding the founder's historical witness.
            let mut member_exits = 0usize;
            for row in &rows {
                if self
                    .doc()
                    .get(&row.obj, crate::announcements::MEMBER_ADMISSION)
                    .map_err(|_| ReplError::Malformed)?
                    .is_some()
                {
                    member_exits += 1;
                }
            }
            // Each portable reaction may receive a founder's signed historical
            // witness. A wide concurrent frontier is paid once before the next
            // founder change collapses it, including when closing a full feed.
            let witnesses = unwitnessed.len();
            let witness_bytes = unwitnessed.values().copied().sum::<usize>();
            let frontier = if exits > 0 && member_announcements {
                // Private saves can merge many heads locally without reducing the public frontier.
                // The member delete and its witness each encode every selected public parent.
                // Without a known founder, prepay the maximum frontier separately per exit.
                let shared = if member_exits == 0 {
                    0
                } else if founder.is_some() {
                    shared_heads.len() * 2
                } else {
                    member_exits * MAX_CHANGES * 2
                };
                self.doc.get_heads().len().max(shared) * 32
            } else {
                0
            };
            if self
                .log
                .len()
                .saturating_add(exits)
                .saturating_add(member_exits)
                .saturating_add(witnesses)
                > MAX_CHANGES
                || log
                    .len()
                    .saturating_add(witness_bytes)
                    .saturating_add(frontier)
                    .saturating_add((exits + member_exits).saturating_mul(4096))
                    .saturating_add(256)
                    > MAX_LOG_BYTES
                || !budget.funds_calendar_deletes(
                    ((exits + member_exits) as u64)
                        .saturating_mul(4)
                        .saturating_add(witnesses as u64),
                )
            {
                return Err(ReplError::EpochBound);
            }
        }
        Ok(zeroize::Zeroizing::new(log.finish()))
    }

    /// Reopen only a local authenticated record. Group/admission binding is
    /// provided independently by the vault key and the selected native owner.
    pub fn restore_workspace_document_log(
        kind: crate::WorkspaceDocument,
        bytes: &[u8],
        actor: &DeviceId,
        group: &[u8],
        profile: &[u8; 32],
    ) -> Result<Self, ReplError> {
        if bytes.len() > MAX_LOG_BYTES {
            return Err(ReplError::EpochBound);
        }
        let mut input = Decoder::new(bytes);
        let count = input.get_u32().map_err(|_| ReplError::Malformed)? as usize;
        if count > MAX_CHANGES {
            return Err(ReplError::EpochBound);
        }
        let mut budget = WikiBudget::new();
        let mut doc = Self::new(kind.doc_type(), 0, actor);
        for _ in 0..count {
            let op = SignedOp::decode(input.get_bytes().map_err(|_| ReplError::Malformed)?)?;
            doc.check_doc(op.doc_type, op.doc_id)?;
            if op.domain_op.is_some() {
                return Err(ReplError::Malformed);
            }
            budget.charge(&op.delta)?;
            if WikiReviewClock::recognize(&op) {
                let founder = op
                    .author_pubkey
                    .as_slice()
                    .try_into()
                    .map_err(|_| ReplError::Malformed)?;
                if !WikiReviewClock::verify(op, group, profile, &founder)?
                    .restore_admitted(&mut doc)?
                {
                    return Err(ReplError::Malformed);
                }
                continue;
            }
            if WitnessedWorkspaceEdit::recognize(&op) {
                // This record is authenticated by this member's vault. Network
                // ingress independently checks the original selected founder.
                let founder = op
                    .author_pubkey
                    .as_slice()
                    .try_into()
                    .map_err(|_| ReplError::Malformed)?;
                WitnessedWorkspaceEdit::verify(op, group, profile, &founder)?
                    .restore_receipt(&mut doc)?;
                continue;
            }
            if kind == crate::WorkspaceDocument::Wiki {
                let parsed =
                    Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
                let local_scope = member_wiki::local_wiki_scope(group, profile);
                if parsed
                    .message()
                    .is_some_and(|tag| tag.starts_with(&local_scope))
                {
                    doc.restore_local_wiki(op, parsed, actor, &local_scope)?;
                    continue;
                }
                if parsed.actor_id().to_bytes() != op.author_device.as_bytes() {
                    MemberWikiSave::inspect(op, group, profile)?.restore_admitted(&mut doc)?;
                    continue;
                }
            }
            if kind == crate::WorkspaceDocument::Announcements {
                let parsed =
                    Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
                if parsed
                    .message()
                    .is_some_and(|tag| tag.starts_with(member_post::PREFIX))
                {
                    MemberPost::inspect(op, group, profile)?.restore_admitted(&mut doc)?;
                    continue;
                }
                if parsed
                    .message()
                    .is_some_and(|tag| tag.starts_with(member_reaction::PREFIX))
                {
                    MemberReaction::inspect(op, group, profile)?.restore_admitted(&mut doc)?;
                    continue;
                }
            }
            if kind == crate::WorkspaceDocument::Calendar {
                let parsed =
                    Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
                if parsed.actor_id().to_bytes() != op.author_device.as_bytes() {
                    MemberCalendarEdit::inspect(op, group, profile)?.apply_verified(&mut doc)?;
                    continue;
                }
            }
            if kind == crate::WorkspaceDocument::Files {
                let parsed =
                    Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
                if parsed.actor_id().to_bytes() != op.author_device.as_bytes() {
                    VerifiedMemberFile::verify(op, group, profile)?.apply_verified(&mut doc)?;
                    continue;
                }
            }
            if doc.apply_signed_tracked_observed(op, |_, _| {})?.is_none() {
                return Err(ReplError::Malformed);
            }
        }
        input.finish().map_err(|_| ReplError::Malformed)?;
        Ok(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wiki::{write_wiki_page, WikiPageName};
    use rand_core::SeedableRng;

    #[test]
    fn each_founder_original_only_applies_to_its_selected_workspace_document() {
        use automerge::transaction::Transactable;
        let founder = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let signer = founder.public_key_bytes().try_into().unwrap();
        let profile = [3; 32];
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(161);
        for kind in crate::WorkspaceDocument::REPLICATED {
            let mut source = EncryptedDoc::new(kind.doc_type(), 0, &founder.device_id());
            let wire = source
                .edit_workspace_document(kind, &founder, &group, &profile, &mut rng, |doc| {
                    doc.put(automerge::ROOT, "checked", "value")
                })
                .unwrap();
            let check = || {
                VerifiedFounderWorkspace::open(&wire, &group, &founder, &signer, &profile).unwrap()
            };
            assert_eq!(check().kind(), kind);
            let other = crate::WorkspaceDocument::REPLICATED[(kind.index() + 1) % 4];
            let mut wrong = EncryptedDoc::new(other.doc_type(), 0, &founder.device_id());
            assert!(check().apply(&mut wrong).is_err());
            assert_eq!(wrong.op_count(), 0);
            let mut selected = EncryptedDoc::new(kind.doc_type(), 0, &founder.device_id());
            assert!(check().apply(&mut selected).unwrap());
            assert!(!check().apply(&mut selected).unwrap());
        }
    }

    #[test]
    fn calendar_reserves_a_signed_delete_for_every_live_event() {
        let budget = WikiBudget::new();
        assert!(calendar_can_retire_all(
            MAX_CHANGES - 2,
            MAX_LOG_BYTES - 4352,
            2,
            &budget
        ));
        assert!(!calendar_can_retire_all(
            MAX_CHANGES - 1,
            MAX_LOG_BYTES - 4352,
            2,
            &budget
        ));
        assert!(!calendar_can_retire_all(
            MAX_CHANGES - 2,
            MAX_LOG_BYTES - 4351,
            2,
            &budget
        ));
        assert!(calendar_can_retire_all(
            MAX_CHANGES - 1,
            MAX_LOG_BYTES - 2304,
            1,
            &budget
        ));
        assert!(calendar_can_retire_all(
            MAX_CHANGES,
            MAX_LOG_BYTES - 256,
            0,
            &budget
        ));
    }

    #[test]
    fn a_full_announcement_log_still_allows_closing_and_deleting_after_reopen() {
        use crate::announcements::{
            read_status_may_post, read_status_messages, AnnouncementAuthor, AnnouncementEdit,
        };
        let device = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        let actor = device.device_id();
        let profile = [1; 32];
        let kind = crate::WorkspaceDocument::Announcements;
        let mut rng = rand_chacha::ChaCha20Rng::from_seed([0x45; 32]);
        let mut replica = EncryptedDoc::new(kind.doc_type(), 0, &actor);
        let mut apply =
            |replica: &mut EncryptedDoc, edit: AnnouncementEdit<'_>, token: u32, member: bool| {
                let mut key = [0; 16];
                key[..4].copy_from_slice(&token.to_be_bytes());
                let selected = edit
                    .select(
                        replica.doc(),
                        AnnouncementAuthor {
                            profile: &profile,
                            actor: actor.as_bytes(),
                            fingerprint: "founder",
                            member,
                            admission: None,
                        },
                        &key,
                        123,
                    )
                    .unwrap();
                if let Some(selected) = selected {
                    replica
                        .edit_workspace_document(kind, &device, &group, &profile, &mut rng, |doc| {
                            selected.apply(doc)
                        })
                        .unwrap();
                }
            };
        apply(&mut replica, AnnouncementEdit::Policy(true), 1, false);
        apply(&mut replica, AnnouncementEdit::Post("Original"), 2, true);
        let id = read_status_messages(replica.doc())[0].id.clone();
        let mut last = replica.workspace_document_log(kind).unwrap();
        let mut refused = false;
        for i in 3..100 {
            let large = format!("{i:05}{}", "x".repeat(30_000));
            apply(&mut replica, AnnouncementEdit::Edit(&id, &large), i, true);
            match replica.workspace_document_log(kind) {
                Ok(bytes) => last = bytes,
                Err(ReplError::EpochBound) => {
                    refused = true;
                    break;
                }
                Err(other) => panic!("unexpected announcement budget failure {other:?}"),
            }
        }
        assert!(refused, "bounded local log refuses another edit");
        let mut reopened = EncryptedDoc::restore_workspace_document_log(
            kind,
            &last,
            &actor,
            group.group_id_ref(),
            &profile,
        )
        .unwrap();
        apply(&mut reopened, AnnouncementEdit::Policy(false), 101, false);
        apply(&mut reopened, AnnouncementEdit::Delete(&id), 102, false);
        let sealed_log = reopened.workspace_document_log(kind).unwrap();
        let mut reopened = EncryptedDoc::restore_workspace_document_log(
            kind,
            &sealed_log,
            &actor,
            group.group_id_ref(),
            &profile,
        )
        .unwrap();
        apply(&mut reopened, AnnouncementEdit::Post("Original"), 2, true);
        assert!(!read_status_may_post(reopened.doc()));
        assert!(read_status_messages(reopened.doc()).is_empty());
    }

    #[test]
    fn wiki_signature_binds_the_group_and_profile_even_with_the_same_founder() {
        let founder = MlsDevice::generate().unwrap();
        let first = ServerGroup::create(&founder).unwrap();
        let second = ServerGroup::create(&founder).unwrap();
        assert_ne!(first.group_id_ref(), second.group_id_ref());
        let actor = founder.device_id();
        let signer: [u8; 32] = founder.public_key_bytes().try_into().unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::from_seed([0x23; 32]);
        let mut source = EncryptedDoc::new(DocType::Wiki, WIKI_DOC, &actor);
        let sent = source
            .edit_workspace_wiki(&founder, &first, &[1; 32], &mut rng, |doc| {
                write_wiki_page(doc, WikiPageName::parse("Home").unwrap(), "First group")
            })
            .unwrap();
        let key = zeroize::Zeroizing::new(
            first
                .channel_secret(&founder, DocType::Wiki, WIKI_DOC)
                .unwrap(),
        );
        let signed = sent.open(&key).unwrap();
        let rewrapped = SealedOp::seal(&signed, &second, &founder, &mut rng).unwrap();
        let mut dest = EncryptedDoc::new(DocType::Wiki, WIKI_DOC, &actor);
        for (wire, group, profile) in [(&rewrapped, &second, [1; 32]), (&sent, &first, [2; 32])] {
            assert!(matches!(
                dest.ingest_workspace_wiki(wire, group, &founder, &signer, &profile),
                Err(ReplError::EpochScope)
            ));
            assert_eq!(dest.op_count(), 0);
        }
        assert!(dest
            .ingest_workspace_wiki(&sent, &first, &founder, &signer, &[1; 32])
            .unwrap());
        assert!(matches!(
            dest.ingest_workspace_wiki(&rewrapped, &second, &founder, &signer, &[1; 32]),
            Err(ReplError::EpochScope)
        ));
        assert!(!dest
            .ingest_workspace_wiki(&sent, &first, &founder, &signer, &[1; 32])
            .unwrap());
    }
}
