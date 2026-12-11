//! Portable member events have an independent, deterministic creation and an
//! observed-remove operation restricted to the creator's exact admission.
//! Receivers reconstruct both operations before touching a live replica.
use super::*;
use crate::calendar::{self, EventDraft, ServerEvent};
use automerge::transaction::CommitOptions;

pub(super) const PREFIX: &str = "mewtual/member-event/1/";
const MAX_PARENTS: usize = 2048;
const MAX_WIRE: usize = 128 * 1024;

pub struct MemberCalendarEdit {
    pub(super) op: SignedOp,
    verified_creation: Option<[u8; 32]>,
    group: Vec<u8>,
    profile: [u8; 32],
    admission: [u8; 32],
}
catcoms_rt::redacted_debug! {MemberCalendarEdit;}

fn invalid(_: automerge::AutomergeError) -> ReplError {
    ReplError::Malformed
}

fn domain(group: &[u8], profile: &[u8; 32]) -> String {
    format!(
        "{PREFIX}{}/",
        crate::WorkspaceDocument::Calendar.origin(group, profile)
    )
}
fn scope(group: &[u8], profile: &[u8; 32], admission: &[u8; 32]) -> String {
    format!(
        "{}{}/",
        domain(group, profile),
        blake3::Hash::from(*admission).to_hex()
    )
}
fn seed(group: &[u8], profile: &[u8; 32]) -> Result<(AutoCommit, Change), ReplError> {
    let mut actor = blake3::Hasher::new_derive_key("mewtual/member-event/schema-actor/v1");
    actor.update(profile).update(group);
    let mut doc =
        AutoCommit::new().with_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
    calendar::initialize_member_schema(&mut doc).map_err(invalid)?;
    doc.commit_with(CommitOptions::default().with_message("mewtual/member-event/schema/v1"));
    let change = doc.get_last_local_change().ok_or(ReplError::Malformed)?;
    Ok((doc, change))
}
/// Every possible distinct operation gets a distinct actor, even when one
/// device reuses a request token offline with different content or parents.
fn commit(
    mut doc: AutoCommit,
    tag: &str,
    author: &DeviceId,
    edit: impl FnOnce(&mut AutoCommit) -> Result<(), automerge::AutomergeError>,
) -> Result<Change, ReplError> {
    let mut actor = blake3::Hasher::new_derive_key("mewtual/member-event/actor/v1");
    actor
        .update(author.as_bytes())
        .update(&(tag.len() as u64).to_be_bytes())
        .update(tag.as_bytes());
    let mut heads = doc.get_heads();
    heads.sort();
    for head in heads {
        actor.update(&head.0);
    }
    doc.set_actor(ActorId::from(actor.finalize().as_bytes().as_slice()));
    edit(&mut doc).map_err(invalid)?;
    doc.commit_with(CommitOptions::default().with_message(tag));
    doc.get_last_local_change().ok_or(ReplError::Malformed)
}
fn add_tag(scope: &str, event: &ServerEvent, token: &[u8; 16]) -> Result<String, ReplError> {
    let data = serde_json::to_string(&(
        token,
        event.created_ts,
        &event.title,
        &event.body,
        event.start_ts,
        event.end_ts,
        &event.image,
    ))
    .map_err(|_| ReplError::Malformed)?;
    Ok(format!("{scope}add/{data}"))
}
fn check_create(
    doc: AutoCommit,
    change: &Change,
    scope: &str,
    profile: &[u8; 32],
    author: &DeviceId,
) -> Result<String, ReplError> {
    let tag = change.message().ok_or(ReplError::Malformed)?;
    if tag.len() > 8192 {
        return Err(ReplError::EpochBound);
    }
    let payload = tag
        .strip_prefix(scope)
        .and_then(|t| t.strip_prefix("add/"))
        .ok_or(ReplError::EpochScope)?;
    let (token, created, title, body, start_ts, end_ts, image): (
        [u8; 16],
        u64,
        String,
        String,
        u64,
        u64,
        String,
    ) = serde_json::from_str(payload).map_err(|_| ReplError::Malformed)?;
    if created.max(start_ts).max(end_ts) > i64::MAX as u64 {
        return Err(ReplError::Malformed);
    }
    let mut event = EventDraft {
        title: &title,
        body: &body,
        start_ts,
        end_ts,
        image: &image,
    }
    .validated()
    .map_err(|_| ReplError::Malformed)?;
    event.id = calendar::event_id(profile, author, &token);
    event.author = device_fingerprint(author);
    event.created_ts = created;
    if add_tag(scope, &event, &token)? != *tag {
        return Err(ReplError::Malformed);
    }
    let expected = commit(doc, tag, author, |doc| {
        calendar::write_event_request(doc, &event, &event.request_digest(), author.as_bytes())
    })?;
    if expected.raw_bytes() != change.raw_bytes() {
        return Err(ReplError::EpochScope);
    }
    Ok(event.id)
}
fn delete_id<'a>(tag: &'a str, scope: &str) -> Result<&'a str, ReplError> {
    let id = tag
        .strip_prefix(scope)
        .and_then(|t| t.strip_prefix("remove/"))
        .ok_or(ReplError::EpochScope)?;
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ReplError::Malformed);
    }
    Ok(id)
}
fn parents(doc: &AutoCommit, hashes: &[ChangeHash]) -> Result<Vec<Change>, ReplError> {
    if hashes.is_empty() || hashes.len() > MAX_PARENTS {
        return Err(ReplError::EpochBound);
    }
    hashes
        .iter()
        .map(|h| ReadDoc::get_change_by_hash(doc, h).ok_or(ReplError::EpochScope))
        .collect()
}
// Fixed-length signer and event ID bind the hash to one creator and one
// event. The scope includes the group, profile and exact signed admission.
fn creation_key(scope: &str, author: &DeviceId, id: &str) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key("mewtual/member-event/verified-origin/v1");
    h.update(author.as_bytes())
        .update(id.as_bytes())
        .update(scope.as_bytes());
    *h.finalize().as_bytes()
}
/// A removal only observes original ADD changes of the very same signer,
/// group, admission, and id. An unseen concurrent creation therefore survives.
fn remove(
    mut base: AutoCommit,
    replica: &EncryptedDoc,
    hashes: &[ChangeHash],
    scope: &str,
    author: &DeviceId,
    id: &str,
) -> Result<Change, ReplError> {
    let key = creation_key(scope, author, id);
    if hashes.is_empty()
        || hashes.len() > MAX_PARENTS
        || hashes
            .iter()
            .any(|hash| replica.calendar_creations.get(hash) != Some(&key))
    {
        return Err(ReplError::EpochScope);
    }
    let observed = parents(replica.doc(), hashes)?;
    base.apply_changes(observed).map_err(invalid)?;
    commit(base, &format!("{scope}remove/{id}"), author, |doc| {
        calendar::delete_event_in_doc(doc, id).map(drop)
    })
}
impl MemberCalendarEdit {
    fn signed(
        change: Change,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Self, ReplError> {
        let op = SignedOp::sign(device, DocType::Calendar, 0, change.raw_bytes().to_vec())?;
        let edit = Self::inspect(op, group, profile)?;
        if edit.admission != *admission {
            return Err(ReplError::EpochScope);
        }
        Ok(edit)
    }
    pub fn create(
        event: &ServerEvent,
        token: &[u8; 16],
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Self, ReplError> {
        let (doc, _) = seed(group, profile)?;
        let author = device.device_id();
        let tag = add_tag(&scope(group, profile, admission), event, token)?;
        let change = commit(doc, &tag, &author, |doc| {
            calendar::write_event_request(doc, event, &event.request_digest(), author.as_bytes())
        })?;
        Self::signed(change, group, profile, admission, device)
    }
    /// Portable events belong to one admission. Existing local-only events
    /// retain their earlier full-device ownership rule and local delete path.
    pub fn can_delete(
        doc: &AutoCommit,
        id: &str,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &DeviceId,
    ) -> bool {
        if !calendar::owned_event(doc, id, device) {
            return false;
        }
        let Some(hashes) = calendar::event_creates(doc, id) else {
            return false;
        };
        let Ok(observed) = parents(doc, &hashes) else {
            return false;
        };
        let own = format!("{}add/", scope(group, profile, admission));
        observed
            .iter()
            .all(|c| c.message().is_some_and(|tag| tag.starts_with(&own)))
            || observed
                .iter()
                .all(|c| c.message().is_none_or(|tag| !tag.starts_with(PREFIX)))
    }
    /// Even after deletion, the durable create receipt belongs to the exact
    /// admission which issued it. An old preview receipt has no portable tag.
    pub fn can_retry(
        doc: &AutoCommit,
        id: &str,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
    ) -> bool {
        let Some(hashes) = calendar::receipt_creates(doc, id) else {
            return false;
        };
        let Ok(receipts) = parents(doc, &hashes) else {
            return false;
        };
        let own = format!("{}add/", scope(group, profile, admission));
        receipts
            .iter()
            .all(|c| c.message().is_some_and(|tag| tag.starts_with(&own)))
            || receipts
                .iter()
                .all(|c| c.message().is_none_or(|tag| !tag.starts_with(PREFIX)))
    }

    pub fn delete(
        replica: &EncryptedDoc,
        id: &str,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Option<Self>, ReplError> {
        if !Self::can_delete(
            replica.doc(),
            id,
            group,
            profile,
            admission,
            &device.device_id(),
        ) {
            return Err(ReplError::EpochScope);
        }
        let hashes = calendar::event_creates(replica.doc(), id).ok_or(ReplError::Malformed)?;
        let observed = parents(replica.doc(), &hashes)?;
        if observed
            .iter()
            .all(|c| c.message().is_none_or(|tag| !tag.starts_with(PREFIX)))
        {
            return Ok(None);
        }
        let (base, _) = seed(group, profile)?;
        let change = remove(
            base,
            replica,
            &hashes,
            &scope(group, profile, admission),
            &device.device_id(),
            id,
        )?;
        Self::signed(change, group, profile, admission, device).map(Some)
    }
    pub fn inspect(op: SignedOp, group: &[u8], profile: &[u8; 32]) -> Result<Self, ReplError> {
        if op.doc_id != 0
            || op.doc_type != DocType::Calendar
            || op.domain_op.is_some()
            || op.delta.len() > MAX_WIRE
        {
            return Err(ReplError::Malformed);
        }
        crate::bounded_change::check_projection(&op.delta, 16)?;
        if !op.verify() {
            return Err(ReplError::BadSignature);
        }
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let tag = change.message().ok_or(ReplError::Malformed)?;
        let tail = tag
            .strip_prefix(&domain(group, profile))
            .ok_or(ReplError::EpochScope)?;
        let (admission, action) = tail.split_once('/').ok_or(ReplError::Malformed)?;
        let admission = *blake3::Hash::from_hex(admission)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        let scope = scope(group, profile, &admission);
        let verified_creation = if action.starts_with("add/") {
            let id = check_create(
                seed(group, profile)?.0,
                &change,
                &scope,
                profile,
                &op.author_device,
            )?;
            Some(creation_key(&scope, &op.author_device, &id))
        } else {
            delete_id(tag, &scope)?;
            if change.seq() != 1 || change.deps().is_empty() || change.deps().len() > MAX_PARENTS {
                return Err(ReplError::Malformed);
            }
            None
        };
        Ok(Self {
            op,
            verified_creation,
            group: group.to_vec(),
            profile: *profile,
            admission,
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
    pub fn apply(self, replica: &mut EncryptedDoc) -> Result<bool, ReplError> {
        replica.check_doc(DocType::Calendar, 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        replica
            .workspace_budget(crate::WorkspaceDocument::Calendar)?
            .charge(&self.op.delta)?;
        self.apply_verified(replica)?;
        Ok(true)
    }
    pub(super) fn apply_verified(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        let (doc, base) = seed(&self.group, &self.profile)?;
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let scope = scope(&self.group, &self.profile, &self.admission);
        let tag = change.message().ok_or(ReplError::Malformed)?;
        if self.verified_creation.is_none() {
            let id = delete_id(tag, &scope)?;
            let expected = remove(
                doc,
                replica,
                change.deps(),
                &scope,
                &self.op.author_device,
                id,
            )?;
            if expected.raw_bytes() != change.raw_bytes() {
                return Err(ReplError::EpochScope);
            }
        }
        let original_hash = change.hash();
        if replica.doc.get_change_by_hash(&base.hash()).is_none() {
            replica.doc.apply_changes([base]).map_err(invalid)?;
        }
        replica.doc.apply_changes([change]).map_err(invalid)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        if let Some(key) = self.verified_creation {
            replica.calendar_creations.insert(original_hash, key);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GROUP: &[u8] = b"calendar group";
    const PROFILE: [u8; 32] = [21; 32];
    const ADMISSION: [u8; 32] = [19; 32];
    const TOKEN: [u8; 16] = [3; 16];
    fn event(device: &MlsDevice, title: &str) -> ServerEvent {
        ServerEvent {
            id: calendar::event_id(&PROFILE, &device.device_id(), &TOKEN),
            title: title.into(),
            start_ts: 150,
            created_ts: 100,
            author: device_fingerprint(&device.device_id()),
            ..Default::default()
        }
    }
    fn create(device: &MlsDevice, title: &str) -> SignedOp {
        MemberCalendarEdit::create(
            &event(device, title),
            &TOKEN,
            GROUP,
            &PROFILE,
            &ADMISSION,
            device,
        )
        .unwrap()
        .op
    }
    fn checked(op: &SignedOp) -> MemberCalendarEdit {
        MemberCalendarEdit::inspect(op.clone(), GROUP, &PROFILE).unwrap()
    }
    #[test]
    fn conflicting_creations_and_observed_removals_converge_in_both_orders() {
        let signer = MlsDevice::generate().unwrap();
        let other = MlsDevice::generate().unwrap();
        let a = create(&signer, "Original");
        let b = create(&signer, "Concurrent");
        let id = event(&signer, "").id;
        let empty = || EncryptedDoc::new(DocType::Calendar, 0, &signer.device_id());
        let mut first = empty();
        checked(&a).apply(&mut first).unwrap();
        let remove_a =
            MemberCalendarEdit::delete(&first, &id, GROUP, &PROFILE, &ADMISSION, &signer)
                .unwrap()
                .unwrap()
                .op;
        assert!(
            MemberCalendarEdit::delete(&first, &id, GROUP, &PROFILE, &[7; 32], &signer).is_err()
        );
        assert!(
            MemberCalendarEdit::delete(&first, &id, GROUP, &PROFILE, &ADMISSION, &other).is_err()
        );
        let mut second = empty();
        checked(&b).apply(&mut second).unwrap();
        assert!(checked(&remove_a).apply(&mut second).is_err());
        assert_eq!(second.op_count(), 1);
        checked(&a).apply(&mut second).unwrap();
        checked(&b).apply(&mut first).unwrap();
        assert_eq!(first.heads(), second.heads());
        let slots = workspace_wiki::calendar_retirement_slots(second.doc());
        assert_eq!(
            slots, 4,
            "each of two conflicting originals can have its own removal and witness"
        );
        let budget = crate::bounded_change::WikiBudget::new();
        assert!(workspace_wiki::calendar_can_retire_all(
            2048 - 4,
            0,
            slots,
            &budget
        ));
        assert!(!workspace_wiki::calendar_can_retire_all(
            2048 - 3,
            0,
            slots,
            &budget
        ));
        let remove_all =
            MemberCalendarEdit::delete(&second, &id, GROUP, &PROFILE, &ADMISSION, &signer)
                .unwrap()
                .unwrap()
                .op;
        for doc in [&mut first, &mut second] {
            checked(&remove_a).apply(doc).unwrap();
            assert_eq!(calendar::read_events(doc.doc())[0].title, "Concurrent");
            assert!(!checked(&remove_a).apply(doc).unwrap());
            checked(&remove_all).apply(doc).unwrap();
            assert!(calendar::read_events(doc.doc()).is_empty());
        }
        let bytes = first
            .workspace_document_log(crate::WorkspaceDocument::Calendar)
            .unwrap();
        let mut cold = EncryptedDoc::restore_workspace_document_log(
            crate::WorkspaceDocument::Calendar,
            &bytes,
            &other.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        assert_eq!(cold.heads(), second.heads());
        assert!(calendar::matches_create(
            cold.doc(),
            &id,
            &event(&signer, "Original").request_digest()
        )
        .is_some());
    }
    #[test]
    fn event_witness_replays_only_the_exact_historically_admitted_changes() {
        let founder = MlsDevice::generate().unwrap();
        let signer = MlsDevice::generate().unwrap();
        let author = founder.public_key_bytes().try_into().unwrap();
        let add = create(&signer, "Signed");
        let id = event(&signer, "").id;
        assert!(MemberCalendarEdit::inspect(add.clone(), b"other group", &PROFILE).is_err());
        assert!(MemberCalendarEdit::inspect(add.clone(), GROUP, &[13; 32]).is_err());
        let mut original = EncryptedDoc::new(DocType::Calendar, 0, &signer.device_id());
        checked(&add).apply(&mut original).unwrap();
        let delete =
            MemberCalendarEdit::delete(&original, &id, GROUP, &PROFILE, &ADMISSION, &signer)
                .unwrap()
                .unwrap()
                .op;
        let witness = |op| {
            WitnessedWorkspaceEdit::certify(AuthenticatedEdit::Event(checked(op)), &founder)
                .unwrap()
                .certificate()
                .clone()
        };
        let checked_witness =
            |op| WitnessedWorkspaceEdit::verify(op, GROUP, &PROFILE, &author).unwrap();
        let mut fresh = EncryptedDoc::new(DocType::Calendar, 0, &founder.device_id());
        assert!(checked_witness(witness(&delete))
            .apply(&mut fresh, false)
            .is_err());
        assert_eq!(fresh.op_count(), 0);
        checked_witness(witness(&add))
            .apply(&mut fresh, false)
            .unwrap();
        checked_witness(witness(&delete))
            .apply(&mut fresh, false)
            .unwrap();
        let kind = crate::WorkspaceDocument::Calendar;
        let bytes = fresh.workspace_document_log(kind).unwrap();
        let restored = EncryptedDoc::restore_workspace_document_log(
            kind,
            &bytes,
            &founder.device_id(),
            GROUP,
            &PROFILE,
        )
        .unwrap();
        assert!(MemberCalendarEdit::can_retry(
            restored.doc(),
            &id,
            GROUP,
            &PROFILE,
            &ADMISSION
        ));
        assert!(!MemberCalendarEdit::can_retry(
            restored.doc(),
            &id,
            GROUP,
            &PROFILE,
            &[99; 32]
        ));
        assert_eq!(restored.op_count(), 4);
        assert!(calendar::read_events(restored.doc()).is_empty());
    }
    #[test]
    fn signed_extra_state_and_another_authors_removal_are_refused() {
        let signer = MlsDevice::generate().unwrap();
        let attacker = MlsDevice::generate().unwrap();
        let add = create(&signer, "Signed");
        let mut original = EncryptedDoc::new(DocType::Calendar, 0, &signer.device_id());
        checked(&add).apply(&mut original).unwrap();
        let del = MemberCalendarEdit::delete(
            &original,
            &event(&signer, "").id,
            GROUP,
            &PROFILE,
            &ADMISSION,
            &signer,
        )
        .unwrap()
        .unwrap()
        .op;
        let stolen = SignedOp::sign(&attacker, DocType::Calendar, 0, del.delta).unwrap();
        assert!(checked(&stolen).apply(&mut original).is_err());
        let change = Change::from_bytes(add.delta).unwrap();
        let mut forged = seed(GROUP, &PROFILE).unwrap().0;
        forged.set_actor(change.actor_id().clone());
        forged.put(ROOT, "hidden", "another action").unwrap();
        forged.commit_with(CommitOptions::default().with_message(change.message().unwrap()));
        let extra = SignedOp::sign(
            &signer,
            DocType::Calendar,
            0,
            forged.get_last_local_change().unwrap().raw_bytes().to_vec(),
        )
        .unwrap();
        assert!(MemberCalendarEdit::inspect(extra, GROUP, &PROFILE).is_err());
        assert_eq!(original.op_count(), 1);
    }
}
