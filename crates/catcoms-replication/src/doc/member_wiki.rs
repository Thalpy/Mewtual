//! A signed member Wiki save names the exact causal history, page incarnation,
//! and body. Recompute the one permitted change before it enters a live document.
//! Receiving arbitrary Automerge instructions from an ordinary editor would
//! also let that editor change review settings and approve their own proposals.
use super::*;
use crate::wiki::{self, management, WikiPageName, WikiRevision};
use automerge::transaction::CommitOptions;
pub(super) const PREFIX: &str = "mewtual/member-wiki/body/1/";
pub const MAX_WORKSPACE_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy)]
pub struct WikiBodyFields<'a> {
    pub page: WikiPageName<'a>,
    pub target: Option<&'a str>,
    pub body: &'a str,
    pub request: [u8; 16],
    pub now: u64,
}
catcoms_rt::redacted_debug! {WikiBodyFields<'_>; MemberWikiSave;}
impl WikiBodyFields<'_> {
    /// These two keys also identify body saves from the previous preview.
    pub fn identity(&self, group: &[u8], actor: &DeviceId) -> (String, String) {
        let mut id = blake3::Hasher::new_derive_key("mewtual/workspace/wiki/revision/v1");
        id.update(group)
            .update(actor.as_bytes())
            .update(&self.request);
        let mut digest = blake3::Hasher::new_derive_key("mewtual/workspace/wiki/body-intent/v1");
        for field in [self.page.as_str(), self.target.unwrap_or(""), self.body] {
            digest
                .update(&(field.len() as u64).to_le_bytes())
                .update(field.as_bytes());
        }
        (
            id.finalize().to_hex().to_string(),
            digest.finalize().to_hex().to_string(),
        )
    }
    pub fn write(
        &self,
        doc: &mut AutoCommit,
        group: &[u8],
        actor: &DeviceId,
        member: bool,
    ) -> Result<(bool, Option<String>), automerge::AutomergeError> {
        let (id, digest) = self.identity(group, actor);
        let receipt = format!("\0wiki/body/{id}");
        let author = actor.as_bytes()[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let revision = WikiRevision {
            id,
            author,
            ts: self.now,
            body: self.body.to_owned(),
            kind: "edit".into(),
            ..Default::default()
        };
        let proposed = management::materialize(doc, self.page.as_str(), self.now, |doc| {
            wiki::save_wiki_revision(doc, self.page, revision, member)
        })?;
        let target = management::page_targets(doc, self.now).remove(self.page.as_str());
        doc.put(
            ROOT,
            receipt,
            format!(
                "{digest}/{}/{}",
                if proposed { "review" } else { "direct" },
                target.as_deref().unwrap_or("")
            ),
        )?;
        Ok((proposed, target))
    }
    fn tag(
        &self,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        policy: &str,
        days: u32,
    ) -> Result<String, ReplError> {
        if self.body.len() > MAX_WORKSPACE_BODY_BYTES
            || self.now > i64::MAX as u64
            || self
                .target
                .is_some_and(|t| blake3::Hash::from_hex(t).is_err())
        {
            return Err(ReplError::Malformed);
        }
        let header = serde_json::to_string(&(
            self.page.as_str(),
            self.target,
            self.request,
            self.now,
            policy,
            days,
        ))
        .map_err(|_| ReplError::Malformed)?;
        Ok(format!(
            "{PREFIX}{}/{}/{header}\n{}",
            crate::WorkspaceDocument::Wiki.origin(group, profile),
            blake3::Hash::from(*admission).to_hex(),
            self.body
        ))
    }
}

/// A bounded, authenticated body intent. Applying a peer intent still requires
/// exact replay over known dependencies and the selected Wiki's current policy.
pub struct MemberWikiSave {
    pub(super) op: SignedOp,
    admission: [u8; 32],
    group: Vec<u8>,
    profile: [u8; 32],
}
impl MemberWikiSave {
    fn canonical(
        mut doc: AutoCommit,
        tag: &str,
        fields: WikiBodyFields<'_>,
        group: &[u8],
        author: &DeviceId,
    ) -> Result<(Change, Option<String>), ReplError> {
        let mut heads = doc.get_heads();
        heads.sort();
        let mut digest = blake3::Hasher::new_derive_key("mewtual/member-wiki/body-actor/v1");
        digest
            .update(author.as_bytes())
            .update(&(tag.len() as u64).to_le_bytes())
            .update(tag.as_bytes());
        for head in heads {
            digest.update(&head.0);
        }
        doc.set_actor(ActorId::from(digest.finalize().as_bytes().as_slice()));
        let (id, _) = fields.identity(group, author);
        let days = wiki::read_wiki_review_days(&doc);
        if doc
            .get(ROOT, format!("\0wiki/body/{id}"))
            .map_err(|_| ReplError::Malformed)?
            .is_some()
            || wiki::wiki_revision_on_other_page(&doc, fields.page.as_str(), &id)
            || wiki::read_wiki_history(&doc, fields.page.as_str())
                .iter()
                .any(|rev| rev.id == id)
            || management::page_targets(&doc, fields.now)
                .get(fields.page.as_str())
                .map(String::as_str)
                != fields.target
        {
            return Err(ReplError::EpochScope);
        }
        let target = if days == 0 {
            // A member's asserted time cannot authorize folding a pending edit
            // early. A direct save writes only its own body and revision.
            let (id, digest) = fields.identity(group, author);
            let who = author.as_bytes()[..4]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let revision = WikiRevision {
                id: id.clone(),
                author: who,
                ts: fields.now,
                body: fields.body.into(),
                kind: "edit".into(),
                ..Default::default()
            };
            wiki::write_wiki_page(&mut doc, fields.page, fields.body)
                .map_err(|_| ReplError::Malformed)?;
            wiki::append_wiki_rev(&mut doc, fields.page.as_str(), &revision)
                .map_err(|_| ReplError::Malformed)?;
            let target = management::page_targets(&doc, 0).remove(fields.page.as_str());
            doc.put(
                ROOT,
                format!("\0wiki/body/{id}"),
                format!("{digest}/direct/{}", target.as_deref().unwrap_or("")),
            )
            .map_err(|_| ReplError::Malformed)?;
            target
        } else {
            let (id, digest) = fields.identity(group, author);
            let author = author.as_bytes()[..4]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let key = doc.get_actor().to_hex_string();
            wiki::write_wiki_pending(
                &mut doc,
                &wiki::WikiPendingEdit {
                    id: id.clone(),
                    page: fields.page.as_str().to_owned(),
                    author,
                    ts: fields.now,
                    expires_ts: wiki::AWAITING_REVIEW_CLOCK,
                    body: fields.body.to_owned(),
                },
            )
            .map_err(|_| ReplError::Malformed)?;
            doc.put(
                ROOT,
                format!("\0wiki/review-target/{key}"),
                fields.target.unwrap_or(""),
            )
            .map_err(|_| ReplError::Malformed)?;
            doc.put(ROOT, format!("\0wiki/review-key/{id}"), key)
                .map_err(|_| ReplError::Malformed)?;
            doc.put(
                ROOT,
                format!("\0wiki/body/{id}"),
                format!("{digest}/review/{}", fields.target.unwrap_or("")),
            )
            .map_err(|_| ReplError::Malformed)?;
            fields.target.map(str::to_owned)
        };
        doc.commit_with(CommitOptions::default().with_message(tag));
        Ok((
            doc.get_last_local_change().ok_or(ReplError::Malformed)?,
            target,
        ))
    }
    pub fn create(
        replica: &mut EncryptedDoc,
        fields: WikiBodyFields<'_>,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Option<String>, ReplError> {
        replica.check_doc(DocType::Wiki, 0)?;
        let policy = wiki::review_incarnation(replica.doc())?;
        let tag = fields.tag(
            group,
            profile,
            admission,
            &policy,
            wiki::read_wiki_review_days(replica.doc()),
        )?;
        let (change, target) = Self::canonical(
            replica.doc.clone(),
            &tag,
            fields,
            group,
            &device.device_id(),
        )?;
        replica
            .workspace_budget(crate::WorkspaceDocument::Wiki)?
            .charge(change.raw_bytes())?;
        let op = SignedOp::sign(device, DocType::Wiki, 0, change.raw_bytes().to_vec())?;
        replica
            .doc
            .apply_changes([change])
            .map_err(|_| ReplError::Malformed)?;
        if !replica.record(op) {
            return Err(ReplError::Malformed);
        }
        Ok(target)
    }
    pub fn inspect(op: SignedOp, group: &[u8], profile: &[u8; 32]) -> Result<Self, ReplError> {
        if op.doc_type != DocType::Wiki || op.doc_id != 0 || op.domain_op.is_some() || !op.verify()
        {
            return Err(ReplError::BadSignature);
        }
        crate::bounded_change::WikiBudget::new().charge(&op.delta)?;
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let prefix = format!(
            "{PREFIX}{}/",
            crate::WorkspaceDocument::Wiki.origin(group, profile)
        );
        let (hex, _) = change
            .message()
            .and_then(|s| s.strip_prefix(&prefix))
            .and_then(|s| s.split_once('/'))
            .ok_or(ReplError::EpochScope)?;
        let admission = *blake3::Hash::from_hex(hex)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        if change.seq() != 1 || change.deps().len() > 2048 {
            return Err(ReplError::Malformed);
        }
        Ok(Self {
            op,
            group: group.to_vec(),
            profile: *profile,
            admission,
        })
    }
    /// Bind a review timer to this exact signed proposal, including its causal
    /// history, group, policy generation, page incarnation and admission.
    pub(super) fn review_identity(&self) -> Result<Option<(String, u32)>, ReplError> {
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let days = header_days(&change)?;
        Ok((days != 0).then(|| (change.actor_id().to_hex_string(), days)))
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
        replica.check_doc(DocType::Wiki, 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        replica
            .workspace_budget(crate::WorkspaceDocument::Wiki)?
            .charge(&self.op.delta)?;
        self.replay(replica)?;
        Ok(true)
    }
    /// The vault MAC binds this local journal, which was admitted by exact
    /// semantic replay before commit. Check the signature, document scope and
    /// causality once; replaying the entire ancestry per saved entry is quadratic.
    pub(super) fn restore_admitted(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        if change
            .deps()
            .iter()
            .any(|h| replica.doc.get_change_by_hash(h).is_none())
        {
            return Err(ReplError::EpochScope);
        }
        replica
            .doc
            .apply_changes([change])
            .map_err(|_| ReplError::Malformed)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
    pub(super) fn replay(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        let change = Change::from_bytes(self.op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let tag = change.message().ok_or(ReplError::Malformed)?;
        let prefix = format!(
            "{PREFIX}{}/{}/",
            crate::WorkspaceDocument::Wiki.origin(&self.group, &self.profile),
            blake3::Hash::from(self.admission).to_hex()
        );
        let (header, body) = tag
            .strip_prefix(&prefix)
            .and_then(|s| s.split_once('\n'))
            .ok_or(ReplError::Malformed)?;
        if header.len() > 2048 || body.len() > MAX_WORKSPACE_BODY_BYTES {
            return Err(ReplError::EpochBound);
        }
        let (name, target, request, now, policy, days): BodyHeader =
            serde_json::from_str(header).map_err(|_| ReplError::Malformed)?;
        let fields = WikiBodyFields {
            page: WikiPageName::parse(&name).map_err(|_| ReplError::Malformed)?,
            target: target.as_deref(),
            request,
            now,
            body,
        };
        if fields.tag(&self.group, &self.profile, &self.admission, &policy, days)? != *tag {
            return Err(ReplError::Malformed);
        }
        // Walk the authenticated dependency closure rather than applying peer
        // instructions to discover what they claim to do. A missing ancestor
        // is retried by the regular journal replay.
        let base = if replica.doc.get_heads() == change.deps() {
            replica.doc.clone()
        } else {
            let mut seen = HashSet::new();
            let mut pending = change.deps().to_vec();
            let mut originals = Vec::new();
            while let Some(hash) = pending.pop() {
                if !seen.insert(hash) {
                    continue;
                }
                let c = replica
                    .doc
                    .get_change_by_hash(&hash)
                    .ok_or(ReplError::EpochScope)?;
                pending.extend_from_slice(c.deps());
                originals.push(c);
            }
            let mut base = AutoCommit::new()
                .with_actor(ActorId::from(self.op.author_device.as_bytes().as_slice()));
            base.apply_changes(originals)
                .map_err(|_| ReplError::Malformed)?;
            base
        };
        if wiki::read_wiki_review_days(&base) != days || wiki::review_incarnation(&base)? != policy
        {
            return Err(ReplError::EpochAuthority);
        }
        let (checked, _) = Self::canonical(base, tag, fields, &self.group, &self.op.author_device)?;
        if checked.raw_bytes() != self.op.delta {
            return Err(ReplError::EpochScope);
        }
        replica
            .doc
            .apply_changes([checked])
            .map_err(|_| ReplError::Malformed)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
}

type BodyHeader = (String, Option<String>, [u8; 16], u64, String, u32);

pub(super) fn header_days(change: &Change) -> Result<u32, ReplError> {
    let tag = change
        .message()
        .and_then(|tag| tag.strip_prefix(PREFIX))
        .ok_or(ReplError::Malformed)?;
    let header = tag
        .splitn(3, '/')
        .nth(2)
        .and_then(|tag| tag.split_once('\n'))
        .ok_or(ReplError::Malformed)?
        .0;
    let (_, _, _, _, _, days): BodyHeader =
        serde_json::from_str(header).map_err(|_| ReplError::Malformed)?;
    if days > wiki::MAX_WIKI_REVIEW_DAYS {
        return Err(ReplError::Malformed);
    }
    Ok(days)
}

pub(super) fn local_wiki_scope(group: &[u8], profile: &[u8; 32]) -> String {
    format!(
        "mewtual/wiki/local/1/{}/",
        crate::WorkspaceDocument::Wiki.origin(group, profile)
    )
}

fn local_wiki_actor(tag: &str, owner: &DeviceId, heads: &[ChangeHash]) -> ActorId {
    let mut id = blake3::Hasher::new_derive_key("mewtual/wiki/local-actor/v1");
    id.update(owner.as_bytes()).update(tag.as_bytes());
    let mut heads = heads.to_vec();
    heads.sort_unstable();
    for head in heads {
        id.update(&head.0);
    }
    ActorId::from(id.finalize().as_bytes().as_slice())
}

impl EncryptedDoc {
    /// A legacy local page can outlive an edit hidden by a later review policy.
    /// Give each local mutation a single-use actor so filtering the view can
    /// never rewind the device actor and overwrite its earlier sequence.
    /// Only this device's authenticated vault can reopen these local changes.
    pub fn edit_local_wiki<F>(
        &mut self,
        device: &MlsDevice,
        group: &[u8],
        profile: &[u8; 32],
        request: &[u8; 16],
        edit: F,
    ) -> Result<(), ReplError>
    where
        F: FnOnce(&mut AutoCommit) -> Result<(), automerge::AutomergeError>,
    {
        self.check_doc(DocType::Wiki, 0)?;
        let actor = device.device_id();
        let scope = local_wiki_scope(group, profile);
        let tag = format!("{scope}{:032x}", u128::from_be_bytes(*request));
        let mut candidate = self.doc.clone();
        let id = local_wiki_actor(&tag, &actor, &candidate.get_heads());
        candidate.set_actor(id);
        edit(&mut candidate).map_err(|_| ReplError::Malformed)?;
        candidate.commit_with(CommitOptions::default().with_message(&tag));
        let change = candidate
            .get_last_local_change()
            .ok_or(ReplError::NoChange)?;
        // A filtered view may hide a previous use of this same request. Check
        // the durable log before accepting two different changes for its actor.
        for previous in &self.log {
            if previous.author_device != actor {
                continue;
            }
            let prior =
                Change::from_bytes(previous.delta.clone()).map_err(|_| ReplError::Malformed)?;
            if prior.actor_id() == change.actor_id() {
                return Err(ReplError::EpochScope);
            }
        }
        self.workspace_budget(crate::WorkspaceDocument::Wiki)?
            .charge(change.raw_bytes())?;
        let op = SignedOp::sign(device, DocType::Wiki, 0, change.raw_bytes().to_vec())?;
        self.restore_local_wiki(op, change, &actor, &scope)
    }

    pub(super) fn restore_local_wiki(
        &mut self,
        op: SignedOp,
        change: Change,
        owner: &DeviceId,
        scope: &str,
    ) -> Result<(), ReplError> {
        let tag = change.message().ok_or(ReplError::Malformed)?;
        let token = tag.strip_prefix(scope).ok_or(ReplError::EpochScope)?;
        if token.len() != 32
            || !token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || &op.author_device != owner
            || !op.verify()
            || change.seq() != 1
            || change.actor_id() != &local_wiki_actor(tag, owner, change.deps())
            || change
                .deps()
                .iter()
                .any(|p| self.doc.get_change_by_hash(p).is_none())
        {
            return Err(ReplError::EpochScope);
        }
        let hash = change.hash();
        self.doc
            .apply_changes([change])
            .map_err(|_| ReplError::Malformed)?;
        if self.doc.get_change_by_hash(&hash).is_none() || !self.record(op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }

    /// Select the view from the complete authenticated journal. A policy change
    /// and an offline edit can arrive in either order. Preserve edits observed
    /// by the policy writer (its causal ancestors), and expose concurrent
    /// member edits only within the exact generation in which they were made.
    /// Hidden originals stay in the journal for subsequent causal verification.
    pub fn select_wiki_view(&mut self, founder: &[u8; 32]) -> Result<(), ReplError> {
        self.select_wiki_frontier(founder, false).map(drop)
    }
    /// Older local management changes have no verified wire form. Author a
    /// collaborative body only over changes the recipient can reconstruct.
    pub fn select_portable_wiki_view(&mut self, founder: &[u8; 32]) -> Result<(), ReplError> {
        self.select_wiki_frontier(founder, true).map(drop)
    }
    /// Return true only for a pre-protocol page that the editor selected by its
    /// exact local Text incarnation. Preserve its local save behavior. Creating
    /// pages and editing shared pages always use the reconstructible frontier.
    pub fn select_wiki_save_view(
        &mut self,
        founder: &[u8; 32],
        page: &str,
        target: Option<&str>,
        now: u64,
    ) -> Result<bool, ReplError> {
        let Some(full) = self.select_wiki_frontier(founder, true)? else {
            return Ok(false);
        };
        let visible = management::page_targets(&full, now);
        if visible.get(page).map(String::as_str) != target {
            return Err(ReplError::EpochScope);
        }
        // A shared Text with the same name can exist underneath the exact
        // local winner. Never redirect that editor to a different Text.
        let portable = management::page_targets(&self.doc, now);
        if target.is_some() && portable.get(page).map(String::as_str) != target {
            self.doc = full;
            return Ok(true);
        }
        Ok(false)
    }
    fn select_wiki_frontier(
        &mut self,
        founder: &[u8; 32],
        portable: bool,
    ) -> Result<Option<AutoCommit>, ReplError> {
        self.check_doc(DocType::Wiki, 0)?;
        // Each admitted v1 digest was verified on its signed parents. It contains a local
        // actor-table index, so it may change after a concurrent, unrelated actor appears.
        // Cache equivalence per digest; multiple saves under the same setting share the lookup.
        let heads = self.doc.get_heads();
        let policy = wiki::review_writes_at(&self.doc, &heads)?;
        let mut same_policy = HashMap::from([(wiki::review_incarnation(&self.doc)?, true)]);
        let mut rows = Vec::new();
        let mut pinned = HashSet::new();
        let mut ancestors = Vec::new();
        let mut excluded = Vec::new();
        let mut receipts = HashMap::<(DeviceId, [u8; 16]), usize>::new();
        for op in &self.log {
            if WitnessedWorkspaceEdit::recognize(op) {
                continue;
            }
            let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
            let meta = match change.message().and_then(|tag| tag.strip_prefix(PREFIX)) {
                Some(tag) => {
                    let header = tag
                        .splitn(3, '/')
                        .nth(2)
                        .and_then(|tag| tag.split_once('\n'))
                        .ok_or(ReplError::Malformed)?
                        .0;
                    let (_, _, request, _, generation, _): BodyHeader =
                        serde_json::from_str(header).map_err(|_| ReplError::Malformed)?;
                    let key = (op.author_device, request);
                    *receipts.entry(key).or_default() += 1;
                    let current = if let Some(current) = same_policy.get(&generation) {
                        *current
                    } else if change
                        .deps()
                        .iter()
                        .all(|h| self.doc.get_change_by_hash(h).is_some())
                    {
                        let equal = wiki::review_writes_at(&self.doc, change.deps())? == policy;
                        same_policy.insert(generation, equal);
                        equal
                    } else {
                        // A second projection may already have removed a parent. Its child
                        // cannot re-enter this selected view through a cached policy result.
                        false
                    };
                    Some((key, current))
                }
                None => {
                    if op.author_pubkey.as_slice() == founder {
                        ancestors.extend_from_slice(change.deps());
                    } else if portable {
                        excluded.push(change.hash());
                    }
                    None
                }
            };
            rows.push((change, meta));
        }
        if excluded.is_empty()
            && !rows.iter().any(|(_, meta)| {
                meta.as_ref()
                    .is_some_and(|(k, current)| !current || receipts[k] > 1)
            })
        {
            return Ok(None);
        }
        while let Some(head) = ancestors.pop() {
            if !pinned.insert(head) {
                continue;
            }
            let change = self
                .doc
                .get_change_by_hash(&head)
                .ok_or(ReplError::EpochScope)?;
            ancestors.extend_from_slice(change.deps());
        }
        // A descendant may depend on an excluded equivocation or superseded
        // write. Never buffer it in the materialized view. This journal is
        // dependency-ordered for all member writes; cover older arrival orders
        // by visiting the blocked graph through its reverse dependency edges.
        let mut blocked = HashSet::new();
        let mut children = HashMap::<ChangeHash, Vec<ChangeHash>>::new();
        let mut removed = excluded;
        for (change, meta) in &rows {
            for parent in change.deps() {
                children.entry(*parent).or_default().push(change.hash());
            }
            if !pinned.contains(&change.hash())
                && meta
                    .as_ref()
                    .is_some_and(|(k, current)| !current || receipts[k] > 1)
            {
                removed.push(change.hash());
            }
        }
        while let Some(head) = removed.pop() {
            if blocked.insert(head) {
                if let Some(next) = children.get(&head) {
                    removed.extend_from_slice(next);
                }
            }
        }
        let mut selected = AutoCommit::new().with_actor(self.doc.get_actor().clone());
        selected
            .apply_changes(
                rows.into_iter()
                    .filter(|(c, _)| !blocked.contains(&c.hash()))
                    .map(|(c, _)| c),
            )
            .map_err(|_| ReplError::Malformed)?;
        Ok(Some(std::mem::replace(&mut self.doc, selected)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WikiReviewClock, WorkspaceDocument};
    use rand_core::SeedableRng;

    fn edit(
        author: &MlsDevice,
        base: &mut EncryptedDoc,
        group: &[u8],
        page: &str,
        body: &str,
        request: u8,
        now: u64,
    ) -> SignedOp {
        let fields = WikiBodyFields {
            page: WikiPageName::parse(page).unwrap(),
            target: None,
            body,
            request: [request; 16],
            now,
        };
        MemberWikiSave::create(base, fields, group, &[31; 32], &[91; 32], author).unwrap();
        base.log.last().unwrap().clone()
    }
    fn checked(op: &SignedOp, scope: &[u8]) -> MemberWikiSave {
        MemberWikiSave::inspect(op.clone(), scope, &[31; 32]).unwrap()
    }
    #[test]
    fn direct_member_edit_cannot_change_policy_and_equivocated_receipts_converge_after_reopen() {
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let scope = b"scope";
        let local = || EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        let left = edit(&member, &mut local(), scope, "One", "first", 1, 30);
        let right = edit(&member, &mut local(), scope, "Two", "other", 1, 30);
        let signer = founder.public_key_bytes().try_into().unwrap();
        let kind = WorkspaceDocument::Wiki;
        for originals in [[&left, &right], [&right, &left]] {
            let mut replica = local();
            checked(originals[0], scope).apply(&mut replica).unwrap();
            assert_eq!(wiki::read_wiki_map(replica.doc()).len(), 1);
            checked(originals[1], scope).apply(&mut replica).unwrap();
            let log = replica.workspace_document_log(kind).unwrap();
            let mut cold = EncryptedDoc::restore_workspace_document_log(
                kind,
                &log,
                &member.device_id(),
                scope,
                &[31; 32],
            )
            .unwrap();
            for selected in [&mut replica, &mut cold] {
                selected.select_wiki_view(&signer).unwrap();
                assert!(wiki::read_wiki_map(selected.doc()).is_empty());
                assert_eq!(selected.op_count(), 2);
            }
        }
        let canonical = Change::from_bytes(left.delta.clone()).unwrap();
        let mut other = AutoCommit::new().with_actor(canonical.actor_id().clone());
        wiki::write_wiki_review_days(&mut other, 0).unwrap();
        other.commit_with(CommitOptions::default().with_message(canonical.message().unwrap()));
        let signed = SignedOp::sign(
            &member,
            DocType::Wiki,
            0,
            other.get_last_local_change().unwrap().raw_bytes().to_vec(),
        )
        .unwrap();
        let mut receiver = local();
        assert!(checked(&signed, scope).apply(&mut receiver).is_err());
        assert_eq!(receiver.op_count(), 0);
    }
    #[test]
    fn signed_wiki_proposal_survives_a_new_actor_and_cold_reopen_but_not_a_superseded_policy() {
        let a = MlsDevice::generate().unwrap();
        let b = MlsDevice::generate().unwrap();
        // The member's old generic change guarantees insertion before the founder in the actor table.
        let (member, founder) = if a.device_id().as_bytes() < b.device_id().as_bytes() {
            (&a, &b)
        } else {
            (&b, &a)
        };
        let group = ServerGroup::create(founder).unwrap();
        let authority = founder.public_key_bytes().try_into().unwrap();
        let profile = [31; 32];
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(346);
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let opened = owner
            .edit_workspace_wiki(founder, &group, &profile, &mut rng, |d| {
                wiki::write_wiki_review_days(d, 5)
            })
            .unwrap();
        let receive = |doc: &mut EncryptedDoc, wire: &SealedOp| {
            VerifiedFounderWorkspace::open(wire, &group, founder, &authority, &profile)
                .unwrap()
                .apply(doc)
                .unwrap();
        };
        let mut writer = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        let mut reader = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        receive(&mut writer, &opened);
        receive(&mut reader, &opened);
        let proposed = edit(
            member,
            &mut writer,
            group.group_id_ref(),
            "Notes",
            "Member proposal",
            37,
            40,
        );
        reader
            .edit_workspace_wiki(member, &group, &profile, &mut rng, |d| {
                wiki::set_wiki_format(d, "Private", "plain")
            })
            .unwrap();
        checked(&proposed, group.group_id_ref())
            .apply(&mut reader)
            .unwrap();
        let visible = |d: &mut EncryptedDoc| {
            d.select_wiki_view(&authority).unwrap();
            wiki::read_wiki_pending_all(d.doc())
                .iter()
                .any(|row| row.body == "Member proposal")
        };
        assert!(visible(&mut writer));
        assert!(visible(&mut reader));
        let log = reader
            .workspace_document_log(WorkspaceDocument::Wiki)
            .unwrap();
        let mut cold = EncryptedDoc::restore_workspace_document_log(
            WorkspaceDocument::Wiki,
            &log,
            &member.device_id(),
            group.group_id_ref(),
            &profile,
        )
        .unwrap();
        assert!(visible(&mut cold));
        // This founder has not received the proposal. Restoring the same number of days
        // after closure does not bring a proposal from the old review policy back to life.
        for days in [0, 5] {
            let wire = owner
                .edit_workspace_wiki(founder, &group, &profile, &mut rng, |d| {
                    wiki::write_wiki_review_days(d, days)
                })
                .unwrap();
            receive(&mut cold, &wire);
        }
        assert!(!visible(&mut cold));
        assert!(!visible(&mut cold));
    }

    #[test]
    fn body_after_reopening_an_old_local_format_has_a_portable_causal_frontier() {
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let signer = founder.public_key_bytes().try_into().unwrap();
        let profile = [31; 32];
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(155);
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let name = WikiPageName::parse("Home").unwrap();
        let wire = owner
            .edit_workspace_wiki(&founder, &group, &profile, &mut rng, |doc| {
                wiki::write_wiki_page(doc, name, "Original")
            })
            .unwrap();
        let mut member_doc = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        VerifiedFounderWorkspace::open(&wire, &group, &founder, &signer, &profile)
            .unwrap()
            .apply(&mut member_doc)
            .unwrap();
        member_doc
            .edit_workspace_wiki(&member, &group, &profile, &mut rng, |doc| {
                wiki::set_wiki_format(doc, "Home", "plain")
            })
            .unwrap();
        let log = member_doc
            .workspace_document_log(WorkspaceDocument::Wiki)
            .unwrap();
        let mut cold = EncryptedDoc::restore_workspace_document_log(
            WorkspaceDocument::Wiki,
            &log,
            &member.device_id(),
            group.group_id_ref(),
            &profile,
        )
        .unwrap();
        let target = management::page_targets(cold.doc(), 25)["Home"].clone();
        cold.select_portable_wiki_view(&signer).unwrap();
        MemberWikiSave::create(
            &mut cold,
            WikiBodyFields {
                page: name,
                target: Some(&target),
                body: "New text",
                request: [88; 16],
                now: 25,
            },
            group.group_id_ref(),
            &profile,
            &[91; 32],
            &member,
        )
        .unwrap();
        checked(cold.log.last().unwrap(), group.group_id_ref())
            .apply(&mut owner)
            .unwrap();
        assert_eq!(wiki::read_wiki_map(owner.doc())["Home"], "New text");
    }
    #[test]
    fn local_save_after_a_hidden_device_sequence_survives_cold_replay() {
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let other = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let authority = founder.public_key_bytes().try_into().unwrap();
        let profile = [31; 32];
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(721);
        let name = WikiPageName::parse("Local").unwrap();
        let mut local = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        local
            .edit_workspace_wiki(&member, &group, &profile, &mut rng, |doc| {
                wiki::write_wiki_page(doc, name, "Original")
            })
            .unwrap();
        let mut disconnected = EncryptedDoc::new(DocType::Wiki, 0, &other.device_id());
        let ordinary = edit(
            &other,
            &mut disconnected,
            group.group_id_ref(),
            "Away",
            "Offline",
            2,
            40,
        );
        checked(&ordinary, group.group_id_ref())
            .apply(&mut local)
            .unwrap();
        // This is a real old preview operation at the local device's second sequence.
        local
            .edit_workspace_wiki(&member, &group, &profile, &mut rng, |doc| {
                wiki::set_wiki_format(doc, "Local", "plain")
            })
            .unwrap();
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let policy = owner
            .edit_workspace_wiki(&founder, &group, &profile, &mut rng, |doc| {
                wiki::write_wiki_review_days(doc, 1)
            })
            .unwrap();
        VerifiedFounderWorkspace::open(&policy, &group, &founder, &authority, &profile)
            .unwrap()
            .apply(&mut local)
            .unwrap();
        local.select_wiki_view(&authority).unwrap();
        assert!(!wiki::read_wiki_map(local.doc()).contains_key("Away"));
        let target = management::page_targets(local.doc(), 50)["Local"].clone();
        assert!(local
            .select_wiki_save_view(&authority, "Local", Some(&target), 50)
            .unwrap());
        let fields = WikiBodyFields {
            page: name,
            target: Some(&target),
            body: "Local proposal",
            request: [91; 16],
            now: 50,
        };
        local
            .edit_local_wiki(
                &member,
                group.group_id_ref(),
                &profile,
                &fields.request,
                |d| {
                    fields
                        .write(d, group.group_id_ref(), &member.device_id(), true)
                        .map(drop)
                },
            )
            .unwrap();
        let reopen = |doc: &mut EncryptedDoc| {
            EncryptedDoc::restore_workspace_document_log(
                WorkspaceDocument::Wiki,
                &doc.workspace_document_log(WorkspaceDocument::Wiki).unwrap(),
                &member.device_id(),
                group.group_id_ref(),
                &profile,
            )
            .unwrap()
        };
        let mut cold = reopen(&mut local);
        cold.select_wiki_view(&authority).unwrap();
        assert!(wiki::read_wiki_pending_all(cold.doc())
            .iter()
            .any(|r| r.body == "Local proposal"));
        assert!(!cold
            .select_wiki_save_view(&authority, "Shared", None, 60)
            .unwrap());
        let shared = edit(
            &member,
            &mut cold,
            group.group_id_ref(),
            "Shared",
            "Portable",
            3,
            60,
        );
        checked(&shared, group.group_id_ref())
            .apply(&mut owner)
            .unwrap();
        let mut again = reopen(&mut cold);
        again.select_wiki_view(&authority).unwrap();
        assert!(wiki::read_wiki_pending_all(again.doc())
            .iter()
            .any(|r| r.body == "Local proposal"));
    }

    #[test]
    fn legacy_page_name_collision_preserves_the_exact_winner_on_reopen() {
        let first = MlsDevice::generate().unwrap();
        let second = MlsDevice::generate().unwrap();
        let profile = [31; 32];
        let name = WikiPageName::parse("Home").unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(172);
        let mut local_wins = Vec::new();
        for (founder, member) in [(&first, &second), (&second, &first)] {
            let group = ServerGroup::create(founder).unwrap();
            let authority = founder.public_key_bytes().try_into().unwrap();
            let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
            let wire = owner
                .edit_workspace_wiki(founder, &group, &profile, &mut rng, |doc| {
                    wiki::write_wiki_page(doc, name, "Shared")
                })
                .unwrap();
            let shared_target = management::page_targets(owner.doc(), 35)["Home"].clone();
            let mut old = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
            old.edit_workspace_wiki(member, &group, &profile, &mut rng, |doc| {
                wiki::write_wiki_page(doc, name, "Local")
            })
            .unwrap();
            let local_target = management::page_targets(old.doc(), 35)["Home"].clone();
            VerifiedFounderWorkspace::open(&wire, &group, founder, &authority, &profile)
                .unwrap()
                .apply(&mut old)
                .unwrap();
            let bytes = old.workspace_document_log(WorkspaceDocument::Wiki).unwrap();
            let reopen = || {
                EncryptedDoc::restore_workspace_document_log(
                    WorkspaceDocument::Wiki,
                    &bytes,
                    &member.device_id(),
                    group.group_id_ref(),
                    &profile,
                )
                .unwrap()
            };
            let mut doc = reopen();
            let target = management::page_targets(doc.doc(), 35)["Home"].clone();
            let winner_is_local = target == local_target;
            let stale = if winner_is_local {
                &shared_target
            } else {
                &local_target
            };
            assert!(reopen()
                .select_wiki_save_view(&authority, "Home", Some(stale), 35)
                .is_err());
            let local = doc
                .select_wiki_save_view(&authority, "Home", Some(&target), 35)
                .unwrap();
            assert_eq!(local, winner_is_local);
            assert_eq!(management::page_targets(doc.doc(), 35)["Home"], target);
            if local {
                doc.edit_local_wiki(member, group.group_id_ref(), &profile, &[72; 16], |doc| {
                    wiki::write_wiki_page(doc, name, "Still local")
                })
                .unwrap();
                let raw = doc.log.last().unwrap().clone();
                assert!(
                    MemberWikiSave::inspect(raw.clone(), group.group_id_ref(), &profile).is_err()
                );
                assert!(VerifiedFounderWorkspace::verify(
                    WorkspaceDocument::Wiki,
                    raw,
                    group.group_id_ref(),
                    &authority,
                    &profile
                )
                .is_err());
                let bytes = doc.workspace_document_log(WorkspaceDocument::Wiki).unwrap();
                assert!(EncryptedDoc::restore_workspace_document_log(
                    WorkspaceDocument::Wiki,
                    &bytes,
                    &founder.device_id(),
                    group.group_id_ref(),
                    &profile
                )
                .is_err());
                doc = EncryptedDoc::restore_workspace_document_log(
                    WorkspaceDocument::Wiki,
                    &bytes,
                    &member.device_id(),
                    group.group_id_ref(),
                    &profile,
                )
                .unwrap();
                assert_eq!(wiki::read_wiki_map(doc.doc())["Home"], "Still local");
            } else {
                MemberWikiSave::create(
                    &mut doc,
                    WikiBodyFields {
                        page: name,
                        target: Some(&target),
                        body: "Shared edit",
                        request: [72; 16],
                        now: 35,
                    },
                    group.group_id_ref(),
                    &profile,
                    &[91; 32],
                    member,
                )
                .unwrap();
            }
            doc.select_portable_wiki_view(&authority).unwrap();
            assert_eq!(
                wiki::read_wiki_map(doc.doc())["Home"],
                if local { "Shared" } else { "Shared edit" }
            );
            local_wins.push(local);
        }
        local_wins.sort();
        assert_eq!(local_wins, [false, true]);
    }

    #[test]
    fn policy_change_concurrent_with_direct_save_projects_the_same_in_either_order() {
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let signer = founder.public_key_bytes().try_into().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let scope = group.group_id_ref();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(138);
        let empty = || EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let wire = owner
            .edit_workspace_wiki(&founder, &group, &[31; 32], &mut rng, |doc| {
                wiki::write_wiki_review_days(doc, 1)
            })
            .unwrap();
        let direct = edit(&member, &mut empty(), scope, "Home", "concurrent", 2, 40);
        for owner_first in [true, false] {
            let mut receiver = empty();
            let apply_policy = |d: &mut EncryptedDoc| {
                VerifiedFounderWorkspace::open(&wire, &group, &founder, &signer, &[31; 32])
                    .unwrap()
                    .apply(d)
                    .unwrap()
            };
            if owner_first {
                apply_policy(&mut receiver);
            }
            checked(&direct, scope).apply(&mut receiver).unwrap();
            if !owner_first {
                apply_policy(&mut receiver);
            }
            let log = receiver
                .workspace_document_log(WorkspaceDocument::Wiki)
                .unwrap();
            let mut restored = EncryptedDoc::restore_workspace_document_log(
                WorkspaceDocument::Wiki,
                &log,
                &member.device_id(),
                scope,
                &[31; 32],
            )
            .unwrap();
            for copy in [&mut receiver, &mut restored] {
                copy.select_wiki_view(&signer).unwrap();
                assert_eq!(wiki::read_wiki_review_days(copy.doc()), 1);
                assert!(wiki::read_wiki_map(copy.doc()).is_empty());
            }
        }
    }
    #[test]
    fn reviewed_edits_follow_the_selected_virtual_page_but_cannot_modify_a_replacement() {
        use crate::wiki::{
            effective_wiki_map, read_wiki_pending_all, write_wiki_page, write_wiki_review_days,
        };
        use serde_json::json;
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let scope = group.group_id_ref();
        let profile = [31; 32];
        let signer = founder.public_key_bytes().try_into().unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(892);
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let policy = owner
            .edit_workspace_wiki(&founder, &group, &profile, &mut rng, |doc| {
                write_wiki_review_days(doc, 1)
            })
            .unwrap();
        let mut writer = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
        VerifiedFounderWorkspace::open(&policy, &group, &founder, &signer, &profile)
            .unwrap()
            .apply(&mut writer)
            .unwrap();
        let first = edit(&member, &mut writer, scope, "Home", "first", 7, 1);
        WikiReviewClock::issue(&checked(&first, scope), scope, &profile, &founder, 5)
            .unwrap()
            .unwrap()
            .apply(&mut writer)
            .unwrap();
        let later = wiki::DAY_MS + 5;
        let target = management::page_targets(writer.doc(), later)["Home"].clone();
        let home = WikiPageName::parse("Home").unwrap();
        let fields = WikiBodyFields {
            page: home,
            target: Some(&target),
            body: "next",
            request: [8; 16],
            now: later,
        };
        MemberWikiSave::create(&mut writer, fields, scope, &profile, &[91; 32], &member).unwrap();
        let (id, _) = fields.identity(scope, &member.device_id());
        assert!(read_wiki_pending_all(writer.doc())
            .iter()
            .any(|p| p.id == id));
        let second = writer.log.last().unwrap().clone();
        WikiReviewClock::issue(&checked(&second, scope), scope, &profile, &founder, later)
            .unwrap()
            .unwrap()
            .apply(&mut writer)
            .unwrap();
        assert_eq!(
            effective_wiki_map(writer.doc(), later + wiki::DAY_MS)["Home"],
            "next"
        );
        let replacement = owner
            .edit_workspace_wiki(&founder, &group, &profile, &mut rng, |doc| {
                write_wiki_page(doc, home, "replacement")
            })
            .unwrap();
        VerifiedFounderWorkspace::open(&replacement, &group, &founder, &signer, &profile)
            .unwrap()
            .apply(&mut writer)
            .unwrap();
        let saved = writer
            .workspace_document_log(WorkspaceDocument::Wiki)
            .unwrap();
        let cold = EncryptedDoc::restore_workspace_document_log(
            WorkspaceDocument::Wiki,
            &saved,
            &member.device_id(),
            scope,
            &profile,
        )
        .unwrap();
        for doc in [writer.doc(), cold.doc()] {
            assert!(read_wiki_pending_all(doc).is_empty());
            assert_eq!(
                effective_wiki_map(doc, later + wiki::DAY_MS)["Home"],
                "replacement"
            );
            let decide =
                management::WikiCommand::parse(&json!({"kind":"approve","id":id})).unwrap();
            let actor = founder.device_id();
            let author = management::WikiAuthor {
                actor: actor.as_bytes(),
                group: scope,
                fingerprint: "owner",
                member: false,
            };
            assert!(decide.select(doc, author, &[1; 16], later).is_err());
        }
    }
    #[test]
    fn member_proposal_is_visible_offline_and_only_a_bound_founder_clock_can_start_review() {
        let founder = MlsDevice::generate().unwrap();
        let member = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let scope = group.group_id_ref();
        let signer = founder.public_key_bytes().try_into().unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(422);
        let mut owner = EncryptedDoc::new(DocType::Wiki, 0, &founder.device_id());
        let wire = owner
            .edit_workspace_wiki(&founder, &group, &[31; 32], &mut rng, |doc| {
                wiki::write_wiki_review_days(doc, 2)
            })
            .unwrap();
        let peer = || {
            let mut replica = EncryptedDoc::new(DocType::Wiki, 0, &member.device_id());
            VerifiedFounderWorkspace::open(&wire, &group, &founder, &signer, &[31; 32])
                .unwrap()
                .apply(&mut replica)
                .unwrap();
            replica
        };
        let mut writer = peer();
        let save = edit(
            &member,
            &mut writer,
            scope,
            "Notes",
            "Awaiting review",
            5,
            1,
        );
        let mut receiver = peer();
        checked(&save, scope).apply(&mut receiver).unwrap();
        let now = wiki::DAY_MS * 20;
        assert_eq!(
            wiki::read_wiki_pending_all(receiver.doc())[0].expires_ts,
            wiki::AWAITING_REVIEW_CLOCK
        );
        assert!(wiki::effective_wiki_map(receiver.doc(), now).is_empty());
        let clock = || {
            WikiReviewClock::issue(&checked(&save, scope), scope, &[31; 32], &founder, now)
                .unwrap()
                .unwrap()
        };
        assert!(clock().apply(&mut peer()).is_err());
        let clock_wire =
            SealedOp::decode(&clock().seal(&group, &founder, &mut rng).unwrap()).unwrap();
        let key = group.channel_secret(&founder, DocType::Wiki, 0).unwrap();
        let signed_clock = clock_wire.open(&key).unwrap();
        assert!(WikiReviewClock::verify(signed_clock.clone(), scope, &[31; 32], &[0; 32]).is_err());
        assert!(
            WikiReviewClock::verify(signed_clock.clone(), b"other", &[31; 32], &signer).is_err()
        );
        let receipt = WitnessedWorkspaceEdit::certify(
            AuthenticatedEdit::Wiki(checked(&save, scope)),
            &founder,
        )
        .unwrap();
        receipt.apply(&mut receiver, true).unwrap();
        WikiReviewClock::verify(signed_clock, scope, &[31; 32], &signer)
            .unwrap()
            .apply(&mut receiver)
            .unwrap();
        let log = receiver
            .workspace_document_log(WorkspaceDocument::Wiki)
            .unwrap();
        let cold = EncryptedDoc::restore_workspace_document_log(
            WorkspaceDocument::Wiki,
            &log,
            &member.device_id(),
            scope,
            &[31; 32],
        )
        .unwrap();
        for replica in [&receiver, &cold] {
            let deadline = now + 2 * wiki::DAY_MS;
            assert_eq!(
                wiki::read_wiki_pending_all(replica.doc())[0].expires_ts,
                deadline
            );
            assert!(wiki::effective_wiki_map(replica.doc(), deadline - 1).is_empty());
            assert_eq!(
                wiki::effective_wiki_map(replica.doc(), deadline)["Notes"],
                "Awaiting review"
            );
        }
    }
}
