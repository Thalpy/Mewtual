//! Existing message and announcement document fields, shared by both desktop backends.
//! Keep one canonical read of legacy lists, keyed posts, reactions, pins and policy.
use automerge::transaction::Transactable;
use automerge::{AutoCommit, AutomergeError, ObjId, ObjType, ReadDoc, ScalarValue, Value, ROOT};
use std::collections::HashMap;

/// One chat message as the UI sees it. The `author` is the sender's **device
/// fingerprint** (the key its profile is stored under); the UI resolves it to a
/// display name + styling at render time, so a profile change updates all of that
/// member's messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    /// A stable per-message id (random hex), for addressing edits/deletes under concurrent merges.
    /// Empty for legacy messages sent before ids existed (those can't be edited/deleted).
    pub id: String,
    /// The author's device fingerprint (resolve to a name/style via the server profiles).
    pub author: String,
    /// The message text.
    pub text: String,
    /// Send time in epoch-millis (the sender's injected clock; `0` if absent).
    pub ts: u64,
    /// Wall-clock of the last edit (epoch-millis), or `0` if never edited.
    pub edited: u64,
    /// Emoji reactions on this message (empty if none).
    pub reactions: Vec<Reaction>,
    /// The id of the message this one replies to, or empty if it isn't a reply.
    pub reply_to: String,
    /// Whether this message is pinned in its channel.
    pub pinned: bool,
}

/// One emoji reaction on a message: the emoji plus the fingerprints of the members who reacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    /// The emoji (a short string; a unicode emoji, or `:name:` for a custom one).
    pub emoji: String,
    /// Fingerprints of the members who added this reaction (deduped; order not significant).
    pub by: Vec<String>,
}

pub const MESSAGES: &str = "messages";
pub const AUTHOR: &str = "author";
pub const TEXT: &str = "text";
pub const TS: &str = "ts";
pub const MSG_ID: &str = "id";
pub const EDITED: &str = "edited";
pub const REPLY_TO: &str = "reply_to";
pub const PINNED: &str = "pinned";
/// Decode one message map. Both the legacy channel/status list and the conflict-free status
/// layout below use exactly this inner schema; keeping one decoder prevents compatibility fixes
/// from making the two representations render differently.
///
/// One pass over the map's keys serves every field and the flat reaction keys alike (the same
/// cursor-not-lookup reasoning as the channel list reader). Field semantics are exactly those of
/// string fields / integer fields: a string field that is not a string reads as empty, an integer
/// field that is not an `Int`/`Uint` reads as `0`, and `pinned` is "the key is present".
pub fn read_message(doc: &AutoCommit, msg: &ObjId) -> ChatMessage {
    read_message_fields(doc, msg, false)
}

const MEMBER_REACTION_STATE: &str = "\0v2-member-reaction/";

fn read_message_fields(doc: &AutoCommit, msg: &ObjId, status: bool) -> ChatMessage {
    use automerge::{ReadDoc as _, ScalarValueRef, ValueRef};
    fn str_of(value: &ValueRef<'_>) -> String {
        match value {
            ValueRef::Scalar(ScalarValueRef::Str(s)) => s.to_string(),
            _ => String::new(),
        }
    }
    fn int_of(value: &ValueRef<'_>) -> u64 {
        match value {
            ValueRef::Scalar(ScalarValueRef::Int(i)) => *i as u64,
            ValueRef::Scalar(ScalarValueRef::Uint(u)) => *u,
            _ => 0,
        }
    }
    let mut m = ChatMessage {
        id: String::new(),
        author: String::new(),
        text: String::new(),
        ts: 0,
        edited: 0,
        reactions: Vec::new(),
        reply_to: String::new(),
        pinned: false,
    };
    // Reactions are flat scalar keys *directly on the message map*, `"<emoji>\x1f<fingerprint>" =
    // true` (see `toggle_reaction_in_doc`), beside the regular field keys (none of which contain
    // the separator). A `BTreeMap` gives a stable emoji order, so the UI and the change-detector
    // signature are deterministic. No reaction keys, no reactions.
    let mut grouped =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut member_states = Vec::new();
    for item in doc.map_range(msg, ..) {
        match item.key.as_ref() {
            MSG_ID => m.id = str_of(&item.value),
            AUTHOR => m.author = str_of(&item.value),
            TEXT => m.text = str_of(&item.value),
            REPLY_TO => m.reply_to = str_of(&item.value),
            TS => m.ts = int_of(&item.value),
            EDITED => m.edited = int_of(&item.value),
            PINNED => m.pinned = true,
            key => {
                if let Some((emoji, fp)) = key.split_once(REACTION_SEP) {
                    grouped
                        .entry(emoji.to_string())
                        .or_default()
                        .insert(fp.to_string());
                } else if status {
                    if let Some((fp, emoji)) = key
                        .strip_prefix(MEMBER_REACTION_STATE)
                        .and_then(|s| s.split_once('/'))
                    {
                        if fp.len() == 64
                            && fp
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                            && valid_reaction_emoji(emoji)
                        {
                            if let ValueRef::Scalar(ScalarValueRef::Boolean(on)) = item.value {
                                member_states.push((emoji.to_owned(), fp.to_owned(), on));
                            }
                        }
                    }
                }
            }
        }
    }
    // A signed OFF can have a private legacy ON on a concurrent branch of this device's
    // vault. The portable desired state wins for this exact post, owner and emoji only.
    for (emoji, fp, on) in member_states {
        if on {
            grouped.entry(emoji).or_default().insert(fp);
        } else if let Some(owners) = grouped.get_mut(&emoji) {
            owners.remove(&fp);
        }
    }
    m.reactions = grouped
        .into_iter()
        .filter(|(_, by)| !by.is_empty())
        .map(|(emoji, by)| Reaction {
            emoji,
            by: by.into_iter().collect(),
        })
        .collect();
    m
}

/// The separator between the emoji and the reactor fingerprint in a flat reaction key. ASCII Unit
/// Separator (0x1F); a control char that appears in neither emoji nor hex fingerprints.
pub const REACTION_SEP: char = '\u{1f}';

/// Whether `emoji` is one this server will store as a reaction key. An emoji carrying the key
/// separator would forge a second field on the message map, so the flat-key layout only holds if
/// every document that uses it applies the same rule; hence one predicate rather than a copy per
/// feed. The length bound is a gossip budget: honest clients send a small fixed set.
pub fn valid_reaction_emoji(emoji: &str) -> bool {
    !emoji.is_empty() && !emoji.contains(REACTION_SEP) && emoji.len() <= 64
}

// --- the status feed's conflict-free post layout ----------------------------
//
// Early status feeds reused the channel `messages` list. If two peers made the first post before
// either had received the other's list-creation op, Automerge retained both conflicting lists but
// `get(ROOT, MESSAGES)` could expose only one of them. One peer's posts then appeared to vanish.
// New status posts are child maps at distinct ROOT keys derived from their random ids. Concurrent
// authors therefore edit disjoint keys and all posts survive. Readers and mutators retain the old
// list path so existing documents remain fully usable; this is an additive persistence change.

pub const STATUS_POST_PREFIX: &str = "status_post/";
const STATUS_POST_ID_HEX_CHARS: usize = 32;

pub(crate) fn status_post_key(id: &str) -> String {
    format!("{STATUS_POST_PREFIX}{id}")
}

pub fn valid_status_post_id(id: &str) -> bool {
    id.len() == STATUS_POST_ID_HEX_CHARS
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Clone)]
enum StatusPostLocation {
    Keyed { key: String },
    Legacy { list: ObjId, index: usize },
}

#[derive(Clone)]
pub struct StatusPostCandidate {
    pub post: ChatMessage,
    pub(crate) obj: ObjId,
    location: StatusPostLocation,
}

/// Append a status post without requiring peers to agree on a shared container first.
pub fn append_status_message(
    doc: &mut AutoCommit,
    id: &str,
    author: &str,
    text: &str,
    ts: u64,
) -> Result<(), AutomergeError> {
    let msg = doc.put_object(ROOT, status_post_key(id), ObjType::Map)?;
    doc.put(&msg, MSG_ID, id)?;
    doc.put(&msg, AUTHOR, author)?;
    doc.put(&msg, TEXT, text)?;
    doc.put(&msg, TS, ts as i64)?;
    Ok(())
}

/// Enumerate every status candidate, including every Automerge conflict at the legacy reserved
/// list key and at keyed post properties. This is deliberately status-specific: channel messages
/// retain their canonical list behavior, while the upgrade path must recover already-conflicted
/// status lists rather than merely preventing the next conflict.
pub fn status_post_candidates(
    doc: &AutoCommit,
) -> Result<Vec<StatusPostCandidate>, AutomergeError> {
    let mut out = Vec::new();
    for (value, list) in doc.get_all(ROOT, MESSAGES)? {
        if !matches!(value, Value::Object(ObjType::List)) {
            continue;
        }
        for index in 0..doc.length(&list) {
            for (value, msg) in doc.get_all(&list, index)? {
                if matches!(value, Value::Object(ObjType::Map)) {
                    out.push(StatusPostCandidate {
                        post: read_message_fields(doc, &msg, true),
                        obj: msg,
                        location: StatusPostLocation::Legacy {
                            list: list.clone(),
                            index,
                        },
                    });
                }
            }
        }
    }
    for key in doc.keys(ROOT) {
        if !key.starts_with(STATUS_POST_PREFIX) {
            continue;
        }
        for (value, msg) in doc.get_all(ROOT, &key)? {
            if !matches!(value, Value::Object(ObjType::Map)) {
                continue;
            }
            let post = read_message_fields(doc, &msg, true);
            // Empty, non-canonical, or key-mismatched ids are inert. In particular,
            // `status_post/` + `id=""` must not create a visible row no product command can address.
            if valid_status_post_id(&post.id) && status_post_key(&post.id) == key {
                out.push(StatusPostCandidate {
                    post,
                    obj: msg,
                    location: StatusPostLocation::Keyed { key: key.clone() },
                });
            }
        }
    }
    Ok(out)
}

/// Read legacy list posts plus conflict-free keyed posts in one deterministic oldest-first feed.
/// A canonical non-empty id is rendered only when it addresses exactly one object across every
/// representation/conflict. Ambiguous rows are hidden and all mutations fail closed, preventing
/// authorization against one author followed by mutation of another object with the same id.
/// Truly old id-less legacy posts remain readable but intentionally non-actionable.
pub fn read_status_messages(doc: &AutoCommit) -> Vec<ChatMessage> {
    visible_status_posts(doc)
        .into_iter()
        .map(|row| row.post)
        .collect()
}

/// A row visible to this reader, with its object identity and any private draft status.
pub struct AnnouncementRow {
    pub post: ChatMessage,
    pub target: Option<[u8; 32]>,
    pub private_draft: bool,
    /// The original was shared while the feed was open. Its peers may still retain the bytes.
    pub withdrawn: bool,
    pub mine: bool,
}
catcoms_rt::redacted_debug! {AnnouncementRow;}

/// Include the immutable incarnation rendered by the desktop. ID-less legacy posts are read-only.
pub fn read_status_messages_with_targets(doc: &AutoCommit) -> Vec<(ChatMessage, Option<[u8; 32]>)> {
    visible_status_posts(doc)
        .into_iter()
        .map(|row| {
            let target = (!row.post.id.is_empty()).then(|| post_object_target(&row.obj));
            (row.post, target)
        })
        .collect()
}

pub(crate) fn visible_status_posts(doc: &AutoCommit) -> Vec<StatusPostCandidate> {
    let candidates = status_post_candidates(doc).unwrap_or_default();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for candidate in &candidates {
        if valid_status_post_id(&candidate.post.id) {
            *counts.entry(candidate.post.id.clone()).or_default() += 1;
        }
    }
    let mut out: Vec<_> = candidates
        .into_iter()
        .filter(|candidate| {
            (candidate.post.id.is_empty()
                && matches!(candidate.location, StatusPostLocation::Legacy { .. }))
                || (valid_status_post_id(&candidate.post.id)
                    && counts.get(&candidate.post.id) == Some(&1))
        })
        .collect();
    out.sort_by(|a, b| {
        a.post
            .ts
            .cmp(&b.post.ts)
            .then_with(|| a.post.id.cmp(&b.post.id))
    });
    out
}

/// Resolve exactly one canonical post across keyed and every legacy-conflict representation.
/// `None` covers missing, malformed, and ambiguous ids; all three must be non-actionable.
fn resolve_status_message(
    doc: &AutoCommit,
    id: &str,
) -> Result<Option<StatusPostCandidate>, AutomergeError> {
    if !valid_status_post_id(id) {
        return Ok(None);
    }
    let mut matches = status_post_candidates(doc)?
        .into_iter()
        .filter(|candidate| candidate.post.id == id);
    let first = matches.next();
    if first.is_none() || matches.next().is_some() {
        return Ok(None);
    }
    Ok(first)
}

/// Hash the unique post object so an offline reaction cannot follow a reused display ID.
pub(crate) fn reaction_target(
    doc: &AutoCommit,
    id: &str,
) -> Result<Option<[u8; 32]>, AutomergeError> {
    Ok(resolve_status_message(doc, id)?.map(|post| post_object_target(&post.obj)))
}

pub(crate) fn post_object_target(obj: &ObjId) -> [u8; 32] {
    // The binary form also encodes a replica-local actor index. Display contains only actor and counter.
    *blake3::hash(obj.to_string().as_bytes()).as_bytes()
}

pub(crate) fn set_device_reaction(
    doc: &mut AutoCommit,
    id: &str,
    emoji: &str,
    actor: &[u8; 32],
    on: bool,
) -> Result<bool, AutomergeError> {
    let Some(post) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    let key = format!(
        "{emoji}{REACTION_SEP}{}",
        blake3::Hash::from(*actor).to_hex()
    );
    if on {
        doc.put(&post.obj, key, true)?;
    } else if doc.get(&post.obj, &key)?.is_some() {
        doc.delete(post.obj, key)?;
    }
    Ok(true)
}

/// Durable desired state for a portable member edit. Private predecessors never enter the shared graph.
pub(crate) fn set_portable_reaction(
    doc: &mut AutoCommit,
    id: &str,
    emoji: &str,
    actor: &[u8; 32],
    on: bool,
) -> Result<bool, AutomergeError> {
    let Some(post) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    doc.put(post.obj, member_state_key(actor, emoji), on)?;
    Ok(true)
}

fn member_state_key(actor: &[u8; 32], emoji: &str) -> String {
    format!(
        "{MEMBER_REACTION_STATE}{}/{emoji}",
        blake3::Hash::from(*actor).to_hex()
    )
}

pub fn edit_status_message_in_doc(
    doc: &mut AutoCommit,
    id: &str,
    new_text: &str,
    edited_ts: u64,
) -> Result<bool, AutomergeError> {
    let Some(candidate) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    doc.put(&candidate.obj, TEXT, new_text)?;
    doc.put(&candidate.obj, EDITED, edited_ts as i64)?;
    Ok(true)
}

pub fn delete_status_message_in_doc(
    doc: &mut AutoCommit,
    id: &str,
) -> Result<bool, AutomergeError> {
    let Some(candidate) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    match candidate.location {
        StatusPostLocation::Keyed { key } => doc.delete(ROOT, key)?,
        StatusPostLocation::Legacy { list, index } => doc.delete(&list, index)?,
    }
    Ok(true)
}

pub fn toggle_status_reaction_in_doc(
    doc: &mut AutoCommit,
    id: &str,
    emoji: &str,
    fp: &str,
) -> Result<bool, AutomergeError> {
    let Some(candidate) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    let key = format!("{emoji}{REACTION_SEP}{fp}");
    if doc.get(&candidate.obj, &key)?.is_some() {
        doc.delete(&candidate.obj, &key)?;
    } else {
        doc.put(&candidate.obj, &key, true)?;
    }
    Ok(true)
}

pub fn set_status_pin_in_doc(
    doc: &mut AutoCommit,
    id: &str,
    pinned: bool,
) -> Result<bool, AutomergeError> {
    let Some(candidate) = resolve_status_message(doc, id)? else {
        return Ok(false);
    };
    if pinned {
        doc.put(&candidate.obj, PINNED, true)?;
    } else {
        doc.delete(&candidate.obj, PINNED)?;
    }
    Ok(true)
}

// --- the status feed's posting policy ---------------------------------------
//
// The status feed is the schema above on its own per-server document, so every message helper
// already reaches it. What it does not inherit from a chat channel is *who may write*: a channel
// is conversation, the feed is the server announcing itself. That decision is one boolean at the
// feed document's ROOT, replicated with the feed, so there is no second document that could drift
// out of step with the posts it governs.

/// The status feed's root key holding its posting policy.
const STATUS_MAY_POST: &str = "members_may_post";

/// Whether plain members may post to this status feed. Absent (every feed written before the
/// policy existed) and anything stored under the key that is not a boolean both read as `false`:
/// a document from a peer that has never heard of the policy, or one carrying junk, closes the
/// feed rather than opening it.
pub fn read_status_may_post(doc: &AutoCommit) -> bool {
    match doc.get(ROOT, STATUS_MAY_POST) {
        Ok(Some((Value::Scalar(s), _))) => matches!(s.as_ref(), ScalarValue::Boolean(true)),
        _ => false,
    }
}

/// The exact open permission presented by a V2 noticeboard. An unrelated edit or
/// a replica-local actor index change preserves it. Closing and reopening the
/// board gives a fresh grant even when the final boolean is again true.
pub fn posting_grant(doc: &AutoCommit) -> Option<[u8; 32]> {
    unique_grant(&doc.get_all(ROOT, STATUS_MAY_POST).ok()?)
}

pub(crate) fn posting_grant_at(
    doc: &AutoCommit,
    heads: &[automerge::ChangeHash],
) -> Result<Option<[u8; 32]>, crate::ReplError> {
    let fields = doc
        .get_all_at(ROOT, STATUS_MAY_POST, heads)
        .map_err(|_| crate::ReplError::Malformed)?;
    Ok(unique_grant(&fields))
}

fn unique_grant(fields: &[(Value<'_>, ObjId)]) -> Option<[u8; 32]> {
    let [(value, write)] = fields else {
        return None;
    };
    (value.to_bool() == Some(true)).then(|| {
        blake3::derive_key(
            "mewtual/announcements/posting-grant/v1",
            write.to_string().as_bytes(),
        )
    })
}

/// Set the posting policy: one scalar key at the ROOT (which always exists), so; like `pinned` on
/// a message map; there is no container two admins could concurrently create and lose one of, and
/// a concurrent change is a clean last-writer-wins.
pub fn write_status_may_post(doc: &mut AutoCommit, allow: bool) -> Result<(), AutomergeError> {
    doc.put(ROOT, STATUS_MAY_POST, allow)
}

/// An explicit desired state lets retries of a pin or reaction retain their meaning.
#[derive(Clone, Copy)]
pub enum AnnouncementEdit<'a> {
    Post(&'a str),
    /// Member submission bound to the policy that displayed the composer.
    PostUnder(&'a str, [u8; 32]),
    Edit(&'a str, &'a str),
    EditOn(&'a str, &'a str, [u8; 32]),
    Delete(&'a str),
    DeleteOn(&'a str, [u8; 32]),
    Reaction(&'a str, &'a str, bool),
    /// Bind a queued click to the exact object displayed by the V2 feed.
    ReactionOn(&'a str, &'a str, bool, [u8; 32]),
    Pin(&'a str, bool),
    Policy(bool),
}
impl std::fmt::Debug for AnnouncementEdit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnnouncementEdit").finish_non_exhaustive()
    }
}
pub(crate) const MEMBER_ADMISSION: &str = "\0v2-announcement-creator-admission";
pub(crate) const PRIVATE_DRAFT: &str = "\0v2-announcement-private-draft";
pub(crate) const POST_GRANT: &str = "\0v2-announcement-grant";
const CREATOR: &str = "\0v2-announcement-creator";
const REQUESTS: &str = "\0v2-announcement-requests";
pub const MAX_ANNOUNCEMENT_BYTES: usize = 32 * 1024;

/// Full verified creator of the unique displayed post. A shortened fingerprint
/// remains its display key. Conflicting or foreign-shaped records fail closed.
pub fn owned_status(doc: &AutoCommit, id: &str, signer: &[u8]) -> bool {
    if !valid_status_post_id(id) {
        return false;
    }
    let Ok(candidates) = doc.get_all(ROOT, status_post_key(id)) else {
        return false;
    };
    let [(Value::Object(ObjType::Map), post)] = candidates.as_slice() else {
        return false;
    };
    doc.get_all(post, CREATOR).is_ok_and(|authors| {
        !authors.is_empty()
            && authors
                .iter()
                .all(|(author, _)| author.to_bytes() == Some(signer))
    })
}

#[derive(Clone, Copy)]
pub struct AnnouncementAuthor<'a> {
    pub profile: &'a [u8; 32],
    pub actor: &'a [u8; 32],
    pub fingerprint: &'a str,
    pub member: bool,
    /// The live member admission scopes receipts for portable post creation, edit and deletion.
    pub admission: Option<&'a [u8; 32]>,
}
pub struct SelectedAnnouncement<'a> {
    edit: AnnouncementEdit<'a>,
    receipt: String,
    digest: String,
    pub(crate) id: String,
    actor: &'a [u8; 32],
    fingerprint: &'a str,
    now: u64,
    private_draft: bool,
}
impl<'a> AnnouncementEdit<'a> {
    /// A replaced or deleted row makes the original click obsolete. The normal refresh shows its successor.
    pub fn target_current(&self, doc: &AutoCommit) -> Result<bool, crate::ReplError> {
        match self {
            Self::PostUnder(_, grant) => Ok(posting_grant(doc) == Some(*grant)),
            Self::EditOn(id, _, target)
            | Self::DeleteOn(id, target)
            | Self::ReactionOn(id, _, _, target) => Ok(reaction_target(doc, id)
                .map_err(|_| crate::ReplError::Malformed)?
                == Some(*target)),
            _ => Ok(true),
        }
    }
    /// Prepare under the original group's exclusive document transaction, before
    /// borrowing its signer. Receipts stay even when the post has been deleted.
    pub fn select(
        self,
        doc: &AutoCommit,
        author: AnnouncementAuthor<'a>,
        token: &[u8; 16],
        now: u64,
    ) -> Result<Option<SelectedAnnouncement<'a>>, crate::ReplError> {
        self.select_inner(doc, author, token, now, false)
    }

    /// A queued composer may outlive the displayed grant. Preserve the text and
    /// its original request receipt in the member's local-only journal.
    pub fn select_private_draft(
        self,
        doc: &AutoCommit,
        author: AnnouncementAuthor<'a>,
        token: &[u8; 16],
        now: u64,
    ) -> Result<Option<SelectedAnnouncement<'a>>, crate::ReplError> {
        if !author.member
            || !matches!(self, Self::PostUnder(..) | Self::EditOn(..))
            || self.target_current(doc)?
        {
            return Err(crate::ReplError::EpochScope);
        }
        self.select_inner(doc, author, token, now, true)
    }

    fn select_inner(
        self,
        doc: &AutoCommit,
        author: AnnouncementAuthor<'a>,
        token: &[u8; 16],
        now: u64,
        private_draft: bool,
    ) -> Result<Option<SelectedAnnouncement<'a>>, crate::ReplError> {
        use crate::ReplError;
        let AnnouncementAuthor {
            profile,
            actor,
            fingerprint,
            member,
            admission,
        } = author;
        let (tag, id, text, flag) = match self {
            Self::Post(text) | Self::PostUnder(text, _) => (0, "", text, false),
            Self::Edit(id, text) | Self::EditOn(id, text, _) => (1, id, text, false),
            Self::Delete(id) | Self::DeleteOn(id, _) => (2, id, "", false),
            Self::Reaction(id, emoji, on) | Self::ReactionOn(id, emoji, on, _) => {
                (3, id, emoji, on)
            }
            Self::Pin(id, on) => (4, id, "", on),
            Self::Policy(on) => (5, "", "", on),
        };
        if matches!(tag, 0 | 1) && (text.trim().is_empty() || text.len() > MAX_ANNOUNCEMENT_BYTES)
            || (!matches!(tag, 0 | 5) && !valid_status_post_id(id))
            || (tag == 3 && !valid_reaction_emoji(text))
        {
            return Err(ReplError::Malformed);
        }
        let mut key = blake3::Hasher::new_derive_key("mewtual/workspace/announcements/request/v1");
        let receipt = key
            .update(profile)
            .update(actor)
            .update(token)
            .finalize()
            .to_hex()
            .to_string();
        let mut hash = blake3::Hasher::new_derive_key("mewtual/workspace/announcements/content/v1");
        // An old request token cannot be moved to a new grant or recreated post.
        if let Self::PostUnder(_, key) | Self::EditOn(_, _, key) | Self::DeleteOn(_, key) = self {
            hash.update(b"selection/v1").update(&key);
            if let Some(admission) = admission {
                hash.update(b"admission/v1").update(admission);
            }
        }
        let digest = hash
            .update(&[tag, u8::from(flag)])
            .update(&(id.len() as u64).to_le_bytes())
            .update(id.as_bytes())
            .update(text.as_bytes())
            .finalize()
            .to_hex()
            .to_string();
        let mut seen = false;
        for map in crate::document_fields::reserved_map_objs(doc, REQUESTS) {
            for (value, _) in doc
                .get_all(map, receipt.as_str())
                .map_err(|_| ReplError::Malformed)?
            {
                if value.to_str() != Some(&digest) {
                    return Err(ReplError::Malformed);
                }
                seen = true;
            }
        }
        if seen || (!private_draft && !self.target_current(doc)?) {
            return Ok(None);
        }
        // A stale edit saves the author's own words as a separate local row. It must
        // never look up or mutate a new object that happens to have the original id.
        if !private_draft && !id.is_empty() {
            let post = resolve_status_message(doc, id)
                .map_err(|_| ReplError::Malformed)?
                .ok_or(ReplError::Malformed)?;
            if let Self::Reaction(_, emoji, on) = self {
                // A four-field client can change the legacy field only. Once this owner has
                // published a contrary state, only an object-bound click can supersede it.
                let saved = doc
                    .get(post.obj, member_state_key(actor, emoji))
                    .map_err(|_| ReplError::Malformed)?;
                if saved
                    .and_then(|(v, _)| v.to_bool())
                    .is_some_and(|visible| visible != on)
                {
                    return Err(ReplError::EpochScope);
                }
            }
        }
        let allowed = match self {
            Self::Post(_) | Self::PostUnder(..) => {
                private_draft || !member || read_status_may_post(doc)
            }
            Self::Edit(id, _) | Self::EditOn(id, _, _) => {
                private_draft || owned_status(doc, id, actor)
            }
            Self::Delete(id) | Self::DeleteOn(id, _) => !member || owned_status(doc, id, actor),
            Self::Reaction(..) | Self::ReactionOn(..) => true,
            Self::Pin(..) | Self::Policy(_) => !member,
        };
        if !allowed {
            return Err(ReplError::Malformed);
        }
        let id = if tag == 0 || private_draft {
            receipt[..32].into()
        } else {
            id.to_owned()
        };
        Ok(Some(SelectedAnnouncement {
            edit: self,
            receipt,
            digest,
            id,
            actor,
            fingerprint,
            now,
            private_draft,
        }))
    }
}
impl SelectedAnnouncement<'_> {
    pub fn apply(self, doc: &mut AutoCommit) -> Result<(), AutomergeError> {
        let edit = match self.edit {
            // The receipt still describes the original edit, including its target.
            AnnouncementEdit::EditOn(_, text, _) if self.private_draft => {
                AnnouncementEdit::Post(text)
            }
            edit => edit,
        };
        match edit {
            AnnouncementEdit::Post(text) | AnnouncementEdit::PostUnder(text, _) => {
                append_status_message(doc, &self.id, self.fingerprint, text, self.now)?;
                if let Some((_, post)) = doc.get(ROOT, status_post_key(&self.id))? {
                    doc.put(&post, CREATOR, self.actor.to_vec())?;
                    if self.private_draft {
                        doc.put(&post, PRIVATE_DRAFT, true)?;
                    }
                }
            }
            AnnouncementEdit::Edit(id, text) | AnnouncementEdit::EditOn(id, text, _) => {
                edit_status_message_in_doc(doc, id, text, self.now)?;
            }
            AnnouncementEdit::Delete(id) | AnnouncementEdit::DeleteOn(id, _) => {
                delete_status_message_in_doc(doc, id)?;
            }
            AnnouncementEdit::Pin(id, on) => {
                set_status_pin_in_doc(doc, id, on)?;
            }
            AnnouncementEdit::Policy(on) => {
                write_status_may_post(doc, on)?;
            }
            AnnouncementEdit::Reaction(id, emoji, on)
            | AnnouncementEdit::ReactionOn(id, emoji, on, _) => {
                set_device_reaction(doc, id, emoji, self.actor, on)?;
            }
        }
        let receipts = crate::document_fields::reserved_map_obj(doc, REQUESTS)?;
        doc.put(receipts, self.receipt, self.digest)
    }
}

impl std::fmt::Debug for StatusPostCandidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusPostCandidate")
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for AnnouncementAuthor<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnnouncementAuthor").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SelectedAnnouncement<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectedAnnouncement")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod selected_tests {
    use super::*;
    #[test]
    fn a_composer_keeps_its_original_open_permission_across_unrelated_edits_and_restarts() {
        let mut owner = AutoCommit::new().with_actor(automerge::ActorId::from(vec![9]));
        assert_eq!(posting_grant(&owner), None);
        write_status_may_post(&mut owner, true).unwrap();
        let first = posting_grant(&owner).unwrap();
        let post = AnnouncementEdit::PostUnder("offline notice", first);
        let mut member = owner.fork().with_actor(automerge::ActorId::from(vec![1]));
        member.put(ROOT, "unrelated", 1).unwrap();
        owner.merge(&mut member).unwrap();
        assert!(post.target_current(&owner).unwrap());
        let mut reopened = AutoCommit::load(&owner.save()).unwrap();
        assert!(post.target_current(&reopened).unwrap());
        write_status_may_post(&mut reopened, false).unwrap();
        assert!(!post.target_current(&reopened).unwrap());
        write_status_may_post(&mut reopened, true).unwrap();
        assert!(posting_grant(&reopened).is_some());
        assert!(!post.target_current(&reopened).unwrap());

        // Competing settings have no unique grant, even if Automerge's
        // display winner is open. The founder can settle them with a later write.
        let mut alternate = owner.fork().with_actor(automerge::ActorId::from(vec![2]));
        write_status_may_post(&mut alternate, false).unwrap();
        write_status_may_post(&mut owner, false).unwrap();
        write_status_may_post(&mut owner, true).unwrap();
        owner.merge(&mut alternate).unwrap();
        assert_eq!(posting_grant(&owner), None);
    }

    #[test]
    fn an_obsolete_edit_saves_only_its_authors_private_text_and_retries_once() {
        let mut doc = AutoCommit::new();
        let member = AnnouncementAuthor {
            profile: &[7; 32],
            actor: &[2; 32],
            fingerprint: "writer",
            member: true,
            admission: Some(&[7; 32]),
        };
        let owner = AnnouncementAuthor {
            actor: &[1; 32],
            fingerprint: "founder",
            member: false,
            admission: None,
            ..member
        };
        AnnouncementEdit::Post("replacement")
            .select(&doc, owner, &[1; 16], 1)
            .unwrap()
            .unwrap()
            .apply(&mut doc)
            .unwrap();
        let id = read_status_messages(&doc)[0].id.clone();
        let edit = AnnouncementEdit::EditOn(&id, "my unfinished text", [8; 32]);
        assert!(edit.select_private_draft(&doc, owner, &[9; 16], 2).is_err());
        let draft = edit
            .select_private_draft(&doc, member, &[9; 16], 2)
            .unwrap()
            .unwrap();
        let draft_id = draft.id.clone();
        assert_ne!(id, draft_id);
        draft.apply(&mut doc).unwrap();
        let mut restored = AutoCommit::load(&doc.save()).unwrap();
        assert!(edit
            .select_private_draft(&restored, member, &[9; 16], 9)
            .unwrap()
            .is_none());
        assert!(AnnouncementEdit::EditOn(&id, "other text", [8; 32])
            .select_private_draft(&restored, member, &[9; 16], 3)
            .is_err());
        let rows = read_status_messages(&restored);
        assert!(rows.iter().any(|r| r.id == id && r.text == "replacement"));
        assert!(rows
            .iter()
            .any(|r| r.id == draft_id && r.text == "my unfinished text"));
        let draft_obj = resolve_status_message(&restored, &draft_id)
            .unwrap()
            .unwrap()
            .obj;
        assert_eq!(
            restored
                .get(&draft_obj, PRIVATE_DRAFT)
                .unwrap()
                .unwrap()
                .0
                .to_bool(),
            Some(true)
        );
        assert!(owned_status(&restored, &draft_id, member.actor));
        let missing =
            AnnouncementEdit::EditOn("ffffffffffffffffffffffffffffffff", "another draft", [4; 32]);
        missing
            .select_private_draft(&restored, member, &[8; 16], 4)
            .unwrap()
            .unwrap()
            .apply(&mut restored)
            .unwrap();
        assert_eq!(read_status_messages(&restored).len(), 3);
    }

    #[test]
    fn announcement_actions_use_full_identity_and_retry_the_original_outcome() {
        let mut doc = AutoCommit::new().with_actor(automerge::ActorId::from(vec![1]));
        let write = |doc: &mut AutoCommit,
                     edit: AnnouncementEdit<'_>,
                     owner: bool,
                     device: u8,
                     token: u8|
         -> Result<bool, crate::ReplError> {
            let actor = [device; 32];
            let selected = edit.select(
                doc,
                AnnouncementAuthor {
                    profile: &[7; 32],
                    actor: &actor,
                    fingerprint: "same-short-name",
                    member: !owner,
                    admission: None,
                },
                &[token; 16],
                123,
            )?;
            if let Some(selected) = selected {
                selected.apply(doc).unwrap();
                return Ok(true);
            }
            Ok(false)
        };
        assert!(write(&mut doc, AnnouncementEdit::Post("closed"), false, 2, 1).is_err());
        assert!(write(&mut doc, AnnouncementEdit::Policy(true), false, 2, 2).is_err());
        write(&mut doc, AnnouncementEdit::Policy(true), true, 1, 3).unwrap();
        write(&mut doc, AnnouncementEdit::Post("Hello"), false, 2, 4).unwrap();
        let id = read_status_messages(&doc)[0].id.clone();
        assert!(write(&mut doc, AnnouncementEdit::Edit(&id, "forged"), true, 1, 5).is_err());
        assert!(write(&mut doc, AnnouncementEdit::Delete(&id), false, 3, 5).is_err());
        assert!(write(&mut doc, AnnouncementEdit::Pin(&id, true), false, 2, 5).is_err());
        write(&mut doc, AnnouncementEdit::Edit(&id, "Bye"), false, 2, 5).unwrap();
        for device in [2, 3] {
            write(
                &mut doc,
                AnnouncementEdit::Reaction(&id, "tea", true),
                false,
                device,
                7,
            )
            .unwrap();
        }
        assert_eq!(read_status_messages(&doc)[0].reactions[0].by.len(), 2);
        write(
            &mut doc,
            AnnouncementEdit::Reaction(&id, "tea", false),
            false,
            3,
            8,
        )
        .unwrap();
        assert_eq!(
            read_status_messages(&doc)[0].reactions[0].by,
            [blake3::Hash::from_bytes([2; 32]).to_hex().to_string()]
        );
        write(&mut doc, AnnouncementEdit::Delete(&id), true, 1, 6).unwrap();
        assert!(!write(&mut doc, AnnouncementEdit::Post("Hello"), false, 2, 4).unwrap());
        assert!(write(&mut doc, AnnouncementEdit::Post("Other"), false, 2, 4).is_err());
        assert!(read_status_messages(&doc).is_empty());
    }
}
