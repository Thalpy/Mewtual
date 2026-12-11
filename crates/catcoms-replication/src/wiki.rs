//! The existing server Wiki page format. Both workspace implementations must
//! read and write the same Automerge text objects. The application owns page
//! entry points and the selected member supplies the author and role.

use crate::document_fields::{int_field, reserved_map_obj, reserved_map_objs, str_field};
use std::collections::HashMap;

pub mod management;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, AutomergeError, ObjId, ObjType, ReadDoc, Value, ROOT};

/// The reserved root key holding the wiki's **per-page metadata** map (`page name -> format`).
///
/// NUL-prefixed on purpose: a NUL is untypeable as a page name, so it can never collide with a
/// real page, and; because it holds an automerge **`Map`**, not a `Text`; [`read_wiki_map`]
/// (which only materializes `Text` values) is blind to it. That is the backward-compatibility
/// mechanism: an older peer that has never heard of formats merges this key through the CRDT
/// without ever showing it as a page.
pub const WIKI_META_KEY: &str = "\u{0}meta";

/// The render formats a page may declare. A page **absent** from the metadata map has no
/// declared format and renders as markdown; the default is "missing", never a written value,
/// so a doc written before formats existed reads correctly.
pub const WIKI_FORMATS: [&str; 2] = ["md", "wiki"];

/// Every metadata map currently living at the reserved key, in automerge's conflict order;
/// the **last** is the winner `doc.get` would return.
///
/// There is normally exactly one. But the map is created lazily by whoever first sets a format,
/// so two members who do that concurrently each `put_object` a *fresh* `Map` at the same root
/// key; on merge automerge keeps both objects and picks one winner. Reads therefore union all
/// of them (winner last, so it takes precedence) and deletes hit all of them; otherwise a
/// format set on the losing side would silently vanish, or a deleted page's entry resurface.
fn wiki_meta_objs(doc: &AutoCommit) -> Vec<ObjId> {
    reserved_map_objs(doc, WIKI_META_KEY)
}

/// Get (or create) the wiki's metadata map; the conflict winner if several exist.
fn wiki_meta_obj(doc: &mut AutoCommit) -> Result<ObjId, AutomergeError> {
    reserved_map_obj(doc, WIKI_META_KEY)
}

/// Record a page's render `format` (`"md"` or `"wiki"`). A plain last-writer-wins scalar put:
/// a format is a toggle, so a concurrent flip resolving to one of the two values is correct;
/// unlike the body, which merges character-by-character.
pub fn set_wiki_format(
    doc: &mut AutoCommit,
    name: &str,
    format: &str,
) -> Result<(), AutomergeError> {
    let meta = wiki_meta_obj(doc)?;
    doc.put(&meta, name, format)?;
    Ok(())
}

/// Materialize the wiki's `page name -> format` metadata (empty if the doc has none). A page
/// absent from this map has no declared format and renders as markdown.
pub fn read_wiki_meta(doc: &AutoCommit) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for meta in wiki_meta_objs(doc) {
        for key in doc.keys(&meta) {
            let format = str_field(doc, &meta, &key);
            if WIKI_FORMATS.contains(&format.as_str()) {
                out.insert(key, format);
            }
        }
    }
    out
}

/// Delete a wiki page; its body and its metadata entry. The body delete is guarded: a page
/// can exist only as an accepted pending edit (review mode), with no stored body yet.
pub fn delete_wiki_page_op(doc: &mut AutoCommit, name: &str) -> Result<(), AutomergeError> {
    if doc.get(ROOT, name)?.is_some() {
        doc.delete(ROOT, name)?;
    }
    for meta in wiki_meta_objs(doc) {
        if doc.get(&meta, name)?.is_some() {
            doc.delete(&meta, name)?;
        }
    }
    Ok(())
}

/// Rename a wiki page: copy its body to `to`, carry its format, delete `from`.
///
/// automerge has no "move", so this is a **copy + delete**, and the new `Text` object is a fresh
/// CRDT identity. Consequence, accepted deliberately: an edit made concurrently on the *old* key
/// is lost by the rename (it merges into a page that no longer exists), where an edit made
/// concurrently on the *new* key merges character-by-character as usual. Renames are rare and
/// deliberate; the alternative (keeping a tombstone alias) buys little for the complexity.
pub fn rename_wiki_page_op(
    doc: &mut AutoCommit,
    from: &str,
    to: WikiPageName<'_>,
) -> Result<(), AutomergeError> {
    let body = match doc.get(ROOT, from)? {
        Some((Value::Object(ObjType::Text), id)) => doc.text(&id)?,
        _ => String::new(),
    };
    write_wiki_page(doc, to, &body)?;
    let format = read_wiki_meta(doc).get(from).cloned();
    if let Some(format) = format {
        set_wiki_format(doc, to.as_str(), &format)?;
    }
    delete_wiki_page_op(doc, from)
}

/// Maximum length of a wiki page name, in characters; the cap the frontend's `[[link]]` grammar
/// enforces, mirrored here so an over-long name can never be *written* either.
pub const MAX_WIKI_NAME_CHARS: usize = 120;

/// A user-visible page key. Reserved CRDT maps cannot be targeted by a page save.
#[derive(Clone, Copy, Debug)]
pub struct WikiPageName<'a>(&'a str);

impl<'a> WikiPageName<'a> {
    pub fn parse(name: &'a str) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("empty wiki page name".into());
        }
        if name.starts_with('\0') {
            return Err("reserved wiki page name".into());
        }
        if name.chars().count() > MAX_WIKI_NAME_CHARS {
            return Err(format!(
                "wiki page name longer than {MAX_WIKI_NAME_CHARS} characters"
            ));
        }
        Ok(Self(name))
    }

    pub fn as_str(self) -> &'a str {
        self.0
    }
}

/// The single Wiki document in each MLS group.
pub const WIKI_DOC: u128 = 0;

/// Automerge commit metadata is covered by the original v1 SignedOp signature.
/// A relay can re-encrypt an operation, but cannot change its originating Wiki.
/// Existing v0.20 readers ignore this metadata and materialize the same page.
pub fn workspace_origin(group: &[u8], profile: &[u8; 32]) -> String {
    let mut hash = blake3::Hasher::new_derive_key("mewtual/workspace/wiki/origin/v1");
    hash.update(profile).update(group);
    hash.finalize().to_hex().to_string()
}

/// Write a validated page name as a Text object. Updating its existing text
/// preserves concurrent edits from other devices at character granularity.
pub fn write_wiki_page(
    doc: &mut AutoCommit,
    name: WikiPageName<'_>,
    body: &str,
) -> Result<(), AutomergeError> {
    let name = name.as_str();
    let text = match doc.get(ROOT, name)? {
        Some((Value::Object(ObjType::Text), id)) => id,
        _ => doc.put_object(ROOT, name, ObjType::Text)?,
    };
    doc.update_text(&text, body)?;
    Ok(())
}

/// Read page bodies. The NUL-prefixed namespace belongs to Wiki metadata,
/// revision history and review. Its entries must never appear as pages.
pub fn read_wiki_map(doc: &AutoCommit) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for key in doc.keys(ROOT) {
        if key.starts_with('\0') {
            continue;
        }
        if let Ok(Some((Value::Object(ObjType::Text), id))) = doc.get(ROOT, &key) {
            if let Ok(body) = doc.text(&id) {
                out.insert(key, body);
            }
        }
    }
    out
}

// --- wiki history + reviewed (pending) edits (11x) ---------------------------
//
// Three more reserved NUL-prefixed root keys beside `\u{0}meta`, invisible to the page reader
// (`read_wiki_map` skips NUL keys and non-`Text` values) and merged straight through by older
// peers, so none of this disturbs a client that predates the feature:
//
// * `\u{0}hist`    - `page name -> { revision id -> { author, ts, body, kind, actor, note } }`.
//   Every materialized change appends a revision holding the **full body snapshot** (pages are
//   small text; a snapshot makes diff/rollback trivial and survives merges losslessly).
// * `\u{0}pending` - `pending id -> { page, author, ts, expires, body }`: member edits awaiting
//   review while the server's review mode is on.
// * `\u{0}cfg`     - wiki-wide settings; today `review_days` (0 = off), an owner/admin LWW put.
//
// **Auto-acceptance is read-time, not write-time.** A pending edit whose deadline has passed is
// treated as the page's live body by every reader deterministically (`doc + now -> state`);
// nobody races to "apply" it, which matters in a CRDT where two peers splicing the same text
// concurrently would duplicate it. The expired entry is folded into `\u{0}hist` lazily, by the
// next *direct* write to that page, under a **deterministic revision id (= the pending id)** so
// two peers folding concurrently converge on one history entry.
//
// Like the meta map, each container is created lazily, so two peers can concurrently `put_object`
// it and automerge keeps both with one winner: reads union **all** conflicting containers
// (winner last) and deletes hit all of them.

/// The reserved root key holding the wiki's revision history (`page -> rev id -> revision`).
const WIKI_HIST_KEY: &str = "\u{0}hist";
/// The reserved root key holding pending (review-mode) edits (`pending id -> pending edit`).
const WIKI_PENDING_KEY: &str = "\u{0}pending";
/// The reserved root key holding wiki-wide settings (`review_days`).
const WIKI_CFG_KEY: &str = "\u{0}cfg";
/// The `\u{0}cfg` field: days a member edit waits for review before auto-accepting; 0 = off.
const WCFG_REVIEW_DAYS: &str = "review_days";
/// The most a review window may be: an unreviewed edit auto-accepts after at most this long.
pub const MAX_WIKI_REVIEW_DAYS: u32 = 30;
/// Length of a whole Wiki review day, in milliseconds.
pub const DAY_MS: u64 = 86_400_000;
/// Largest exactly representable JS integer. A proposal awaiting its first
/// founder-signed review deadline cannot be accepted by advancing its author clock.
pub const AWAITING_REVIEW_CLOCK: u64 = 9_007_199_254_740_991;

const WH_AUTHOR: &str = "author";
const WH_TS: &str = "ts";
const WH_BODY: &str = "body";
const WH_KIND: &str = "kind";
const WH_ACTOR: &str = "actor";
const WH_NOTE: &str = "note";

const WP_PAGE: &str = "page";
const WP_AUTHOR: &str = "author";
const WP_TS: &str = "ts";
const WP_EXPIRES: &str = "expires";
const WP_BODY: &str = "body";

/// One entry in a page's revision history, newest-last as [`read_wiki_history`] returns them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WikiRevision {
    /// Stable revision id. For a revision born from a pending edit (approved / auto-accepted /
    /// rejected) this **is** the pending id, so concurrent folding converges on one entry.
    pub id: String,
    /// The **proposer's** device fingerprint (who wrote the words), resolved to a display name
    /// at render time like a message author.
    pub author: String,
    /// When the revision took effect, epoch-millis (for an auto-accepted edit, its deadline).
    pub ts: u64,
    /// The full page body as of this revision.
    pub body: String,
    /// What happened: `"edit"`, `"approve"`, `"auto"`, `"reject"`, `"rollback"`, `"delete"`,
    /// or `"rename"`. A `"reject"` revision records the *proposed* body that was declined; it
    /// was never live.
    pub kind: String,
    /// The reviewer's fingerprint for `"approve"`/`"reject"`; empty otherwise.
    pub actor: String,
    /// Context: the old name for `"rename"`, the restored revision id for `"rollback"`.
    pub note: String,
}

/// A member edit sitting in the review queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WikiPendingEdit {
    /// Stable id (random hex, minted like a message id).
    pub id: String,
    /// The page this edit targets (which may not exist yet: page creation queues too).
    pub page: String,
    /// The proposer's device fingerprint.
    pub author: String,
    /// When it was submitted, epoch-millis.
    pub ts: u64,
    /// When it auto-accepts if nobody reviews it, epoch-millis.
    pub expires_ts: u64,
    /// The proposed full page body.
    pub body: String,
}

/// Append one revision to `page`'s history. Writing the same revision id twice (concurrent
/// folding of the same expired pending) converges: both writers store identical fields, and
/// the id keys one entry.
pub fn append_wiki_rev(
    doc: &mut AutoCommit,
    page: &str,
    rev: &WikiRevision,
) -> Result<(), AutomergeError> {
    let hist = reserved_map_obj(doc, WIKI_HIST_KEY)?;
    let pmap = match doc.get(&hist, page)? {
        Some((Value::Object(ObjType::Map), id)) => id,
        _ => doc.put_object(&hist, page, ObjType::Map)?,
    };
    let entry = match doc.get(&pmap, rev.id.as_str())? {
        Some((Value::Object(ObjType::Map), id)) => id,
        _ => doc.put_object(&pmap, rev.id.as_str(), ObjType::Map)?,
    };
    doc.put(&entry, WH_AUTHOR, rev.author.as_str())?;
    doc.put(&entry, WH_TS, rev.ts as i64)?;
    doc.put(&entry, WH_BODY, rev.body.as_str())?;
    doc.put(&entry, WH_KIND, rev.kind.as_str())?;
    doc.put(&entry, WH_ACTOR, rev.actor.as_str())?;
    doc.put(&entry, WH_NOTE, rev.note.as_str())?;
    Ok(())
}

/// Materialize `page`'s stored revision history, oldest first (ties broken by id, so every
/// member reads the same order). Unions all conflicting containers at both levels; a revision
/// id seen twice keeps the winner's copy.
pub fn read_wiki_history(doc: &AutoCommit, page: &str) -> Vec<WikiRevision> {
    ordered_revisions(stored_revisions(doc, page))
}

/// Check all original and conflicting history containers, including deleted
/// pages. A token already committed for another page cannot sign a second edit.
pub fn wiki_revision_on_other_page(doc: &AutoCommit, page: &str, revision: &str) -> bool {
    for hist in reserved_map_objs(doc, WIKI_HIST_KEY) {
        for other in doc.keys(&hist).filter(|name| name != page) {
            for (value, id) in doc.get_all(&hist, &other).into_iter().flatten() {
                if matches!(value, Value::Object(ObjType::Map))
                    && doc.get(&id, revision).ok().flatten().is_some()
                {
                    return true;
                }
            }
        }
    }
    false
}

fn ordered_revisions(by_id: HashMap<String, WikiRevision>) -> Vec<WikiRevision> {
    let mut revisions: Vec<_> = by_id.into_values().collect();
    revisions.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    revisions
}

fn stored_revisions(doc: &AutoCommit, page: &str) -> HashMap<String, WikiRevision> {
    let mut by_id: HashMap<String, WikiRevision> = HashMap::new();
    for hist in reserved_map_objs(doc, WIKI_HIST_KEY) {
        let pmaps: Vec<ObjId> = doc
            .get_all(&hist, page)
            .into_iter()
            .flatten()
            .filter_map(|(v, id)| matches!(v, Value::Object(ObjType::Map)).then_some(id))
            .collect();
        for pmap in pmaps {
            for id in doc.keys(&pmap) {
                if let Ok(Some((Value::Object(ObjType::Map), entry))) = doc.get(&pmap, &id) {
                    by_id.insert(
                        id.clone(),
                        WikiRevision {
                            id,
                            author: str_field(doc, &entry, WH_AUTHOR),
                            ts: int_field(doc, &entry, WH_TS),
                            body: str_field(doc, &entry, WH_BODY),
                            kind: str_field(doc, &entry, WH_KIND),
                            actor: str_field(doc, &entry, WH_ACTOR),
                            note: str_field(doc, &entry, WH_NOTE),
                        },
                    );
                }
            }
        }
    }
    by_id
}

/// Store one pending edit in the review queue.
pub fn write_wiki_pending(doc: &mut AutoCommit, p: &WikiPendingEdit) -> Result<(), AutomergeError> {
    let pend = reserved_map_obj(doc, WIKI_PENDING_KEY)?;
    let entry = match doc.get(&pend, p.id.as_str())? {
        Some((Value::Object(ObjType::Map), id)) => id,
        _ => doc.put_object(&pend, p.id.as_str(), ObjType::Map)?,
    };
    doc.put(&entry, WP_PAGE, p.page.as_str())?;
    doc.put(&entry, WP_AUTHOR, p.author.as_str())?;
    doc.put(&entry, WP_TS, p.ts as i64)?;
    doc.put(&entry, WP_EXPIRES, p.expires_ts as i64)?;
    doc.put(&entry, WP_BODY, p.body.as_str())?;
    Ok(())
}

/// Every pending edit in the doc (expired ones included; callers split on `expires_ts`),
/// oldest first, ties broken by id.
pub fn read_wiki_pending_all(doc: &AutoCommit) -> Vec<WikiPendingEdit> {
    let mut out: Vec<_> = stored_proposals(doc).into_values().collect();
    out.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    out
}

fn stored_proposals(doc: &AutoCommit) -> HashMap<String, WikiPendingEdit> {
    let mut by_id: HashMap<String, WikiPendingEdit> = HashMap::new();
    let mut targets = HashMap::<String, String>::new();
    for pend in reserved_map_objs(doc, WIKI_PENDING_KEY) {
        for id in doc.keys(&pend) {
            if let Ok(Some((Value::Object(ObjType::Map), entry))) = doc.get(&pend, &id) {
                let page = str_field(doc, &entry, WP_PAGE);
                // Replicated fields can predate this reader or be malformed. A later
                // local review decision may write this key, so it must be a page the
                // original composer could have authored, in its canonical spelling.
                if !WikiPageName::parse(&page).is_ok_and(|name| name.as_str() == page) {
                    continue;
                }
                let mut expires_ts = int_field(doc, &entry, WP_EXPIRES);
                if expires_ts == AWAITING_REVIEW_CLOCK {
                    if let Some(key) = doc
                        .get(ROOT, format!("\0wiki/review-key/{id}"))
                        .ok()
                        .flatten()
                    {
                        if let Some(key) = key.0.to_str() {
                            let Some((value, _)) = doc
                                .get(ROOT, format!("\0wiki/review-target/{key}"))
                                .ok()
                                .flatten()
                            else {
                                continue;
                            };
                            let Some(expected) = value.to_str() else {
                                continue;
                            };
                            targets.insert(id.clone(), expected.to_owned());
                            if let Some(deadline) = doc
                                .get(ROOT, format!("\0wiki/review-start/{key}"))
                                .ok()
                                .flatten()
                                .and_then(|(v, _)| v.to_u64())
                            {
                                expires_ts = deadline;
                            }
                        }
                    }
                }
                by_id.insert(
                    id.clone(),
                    WikiPendingEdit {
                        id,
                        page,
                        author: str_field(doc, &entry, WP_AUTHOR),
                        ts: int_field(doc, &entry, WP_TS),
                        expires_ts,
                        body: str_field(doc, &entry, WP_BODY),
                    },
                );
            }
        }
    }
    // An expired creation has a stable incarnation before its Text is folded.
    // Compute the virtual roots first so follow-up proposals survive cold restore.
    // Until a Text exists two independent proposals to create it may both queue.
    let mut roots = HashMap::<String, (u64, String)>::new();
    for (id, p) in &by_id {
        if targets.get(id).is_none_or(|t| t.is_empty()) && p.expires_ts != AWAITING_REVIEW_CLOCK {
            let candidate = (p.expires_ts, id.clone());
            let root = roots
                .entry(p.page.clone())
                .or_insert_with(|| candidate.clone());
            if candidate < *root {
                *root = candidate;
            }
        }
    }
    by_id.retain(|id, p| {
        let Some(expected) = targets.get(id) else {
            return true;
        };
        if let Some(actual) = management::stored_page_target(doc, &p.page) {
            return *expected == actual;
        }
        if expected.is_empty() {
            return true;
        }
        if let Some((first, parent)) = roots.get(&p.page) {
            if blake3::hash(parent.as_bytes()).to_hex().as_str() == expected {
                p.expires_ts = p.expires_ts.max(*first);
                return true;
            }
        }
        false
    });
    by_id
}

/// Remove a pending edit from **all** conflicting queue containers (like the meta delete).
pub fn delete_wiki_pending(doc: &mut AutoCommit, id: &str) -> Result<(), AutomergeError> {
    for pend in reserved_map_objs(doc, WIKI_PENDING_KEY) {
        if doc.get(&pend, id)?.is_some() {
            doc.delete(&pend, id)?;
        }
    }
    Ok(())
}

/// Re-target every pending edit aimed at page `from` to page `to` (a rename keeps the queue
/// meaningful; an orphaned proposal would otherwise resurrect the old name at its deadline).
pub fn repoint_wiki_pending(
    doc: &mut AutoCommit,
    from: &str,
    to: &str,
) -> Result<(), AutomergeError> {
    for pend in reserved_map_objs(doc, WIKI_PENDING_KEY) {
        let ids: Vec<String> = doc.keys(&pend).collect();
        for id in ids {
            if let Ok(Some((Value::Object(ObjType::Map), entry))) = doc.get(&pend, &id) {
                if str_field(doc, &entry, WP_PAGE) == from {
                    doc.put(&entry, WP_PAGE, to)?;
                }
            }
        }
    }
    Ok(())
}

/// The configured review window in days (0 = review off). Unions conflicting config maps,
/// winner last; junk or out-of-range values read as "off" rather than surprising behavior.
pub fn read_wiki_review_days(doc: &AutoCommit) -> u32 {
    let mut days = 0u32;
    for cfg in reserved_map_objs(doc, WIKI_CFG_KEY) {
        let v = int_field(doc, &cfg, WCFG_REVIEW_DAYS);
        if v <= MAX_WIKI_REVIEW_DAYS as u64 {
            days = v as u32;
        }
    }
    days
}

/// V1 wire digest for ordinary edits. Its serialized IDs include the actor-table hint.
/// Verify it on the signed causal parents. Current visibility uses stable operation identities.
pub fn review_incarnation(doc: &AutoCommit) -> Result<String, crate::ReplError> {
    let mut ids = Vec::new();
    for cfg in reserved_map_objs(doc, WIKI_CFG_KEY) {
        for (_, id) in doc
            .get_all(cfg, WCFG_REVIEW_DAYS)
            .map_err(|_| crate::ReplError::Malformed)?
        {
            ids.push(id.to_bytes());
        }
    }
    ids.sort();
    let mut hash = blake3::Hasher::new_derive_key("mewtual/wiki/review-incarnation/v1");
    for id in ids {
        hash.update(&(id.len() as u64).to_le_bytes()).update(&id);
    }
    Ok(hash.finalize().to_hex().to_string())
}

/// Full identities of the policy writes visible at one authenticated frontier.
/// Automerge compares `ObjId` by actor and counter, ignoring its replica-local table hint.
pub(crate) fn review_writes_at(
    doc: &AutoCommit,
    heads: &[automerge::ChangeHash],
) -> Result<Vec<ObjId>, crate::ReplError> {
    let mut writes = Vec::new();
    let maps = doc
        .get_all_at(ROOT, WIKI_CFG_KEY, heads)
        .map_err(|_| crate::ReplError::Malformed)?;
    for (value, map) in maps {
        if matches!(value, Value::Object(ObjType::Map)) {
            let fields = doc
                .get_all_at(map, WCFG_REVIEW_DAYS, heads)
                .map_err(|_| crate::ReplError::Malformed)?;
            writes.extend(fields.into_iter().map(|(_, id)| id));
        }
    }
    writes.sort_unstable();
    Ok(writes)
}

/// Set the review window (a plain LWW put; a toggle, like a page format).
pub fn write_wiki_review_days(doc: &mut AutoCommit, days: u32) -> Result<(), AutomergeError> {
    let cfg = reserved_map_obj(doc, WIKI_CFG_KEY)?;
    doc.put(&cfg, WCFG_REVIEW_DAYS, days as i64)?;
    Ok(())
}

/// The pending edits that have passed their deadline as of `now`: auto-accepted, in
/// acceptance order (oldest deadline first, ties by id). The **last** one per page is that
/// page's effective body.
fn expired_wiki_pending(doc: &AutoCommit, now: u64) -> Vec<WikiPendingEdit> {
    let mut out: Vec<WikiPendingEdit> = stored_proposals(doc)
        .into_values()
        .filter(|p| p.expires_ts != AWAITING_REVIEW_CLOCK && p.expires_ts <= now)
        .collect();
    out.sort_by(|a, b| {
        a.expires_ts
            .cmp(&b.expires_ts)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Materialize live Wiki bodies including member edits whose review window expired.
pub fn effective_wiki_map(doc: &AutoCommit, now: u64) -> HashMap<String, String> {
    let mut map = read_wiki_map(doc);
    for p in expired_wiki_pending(doc, now) {
        map.insert(p.page, p.body);
    }
    map
}

/// Read the same revision history before and after lazy folding of expired edits.
pub fn effective_wiki_history(doc: &AutoCommit, page: &str, now: u64) -> Vec<WikiRevision> {
    // The stored revision wins if another peer already folded this proposal.
    // Keep its existing id index while merging, then sort the final page once.
    let mut revisions = stored_revisions(doc, page);
    for (id, p) in stored_proposals(doc) {
        if p.page == page && p.expires_ts != AWAITING_REVIEW_CLOCK && p.expires_ts <= now {
            revisions.entry(id).or_insert_with(|| WikiRevision {
                id: p.id,
                author: p.author,
                ts: p.expires_ts,
                body: p.body,
                kind: "auto".into(),
                actor: String::new(),
                note: String::new(),
            });
        }
    }
    ordered_revisions(revisions)
}

/// Fold `page`'s expired pending edits into its history (kind `"auto"`, ts = the deadline,
/// revision id = the pending id, so concurrent folds converge) and drop them from the queue.
/// Called at the head of every direct write to the page; the caller then writes the new body,
/// which supersedes the accepted content the history entry preserves.
pub fn fold_expired_wiki_pending(
    doc: &mut AutoCommit,
    page: &str,
    now: u64,
) -> Result<(), AutomergeError> {
    for p in expired_wiki_pending(doc, now) {
        if p.page != page {
            continue;
        }
        append_wiki_rev(
            doc,
            page,
            &WikiRevision {
                id: p.id.clone(),
                author: p.author,
                ts: p.expires_ts,
                body: p.body,
                kind: "auto".into(),
                actor: String::new(),
                note: String::new(),
            },
        )?;
        delete_wiki_pending(doc, &p.id)?;
    }
    Ok(())
}

/// Apply a local save using the review setting on this document at the point of edit.
/// The workspace owner supplies the validated page, original device identity, role,
/// time and unique revision id. A plain member may publish directly when review is off.
/// A queued edit stays out of the live body until approved or its deadline passes.
pub fn save_wiki_revision(
    doc: &mut AutoCommit,
    page: WikiPageName<'_>,
    revision: WikiRevision,
    plain_member: bool,
) -> Result<bool, AutomergeError> {
    let days = if plain_member {
        read_wiki_review_days(doc)
    } else {
        0
    };
    if days != 0 {
        write_wiki_pending(
            doc,
            &WikiPendingEdit {
                id: revision.id,
                page: page.as_str().to_owned(),
                author: revision.author,
                ts: revision.ts,
                expires_ts: revision.ts.saturating_add(u64::from(days) * DAY_MS),
                body: revision.body,
            },
        )?;
        return Ok(true);
    }
    fold_expired_wiki_pending(doc, page.as_str(), revision.ts)?;
    write_wiki_page(doc, page, &revision.body)?;
    append_wiki_rev(doc, page.as_str(), &revision)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_actor_does_not_change_the_selected_wiki_review_policy() {
        use automerge::ActorId;
        let mut settings = AutoCommit::new().with_actor(ActorId::from(vec![9]));
        write_wiki_review_days(&mut settings, 5).unwrap();
        settings.commit();
        let mut other = AutoCommit::new().with_actor(ActorId::from(vec![1]));
        other.put(ROOT, "unrelated", 1).unwrap();
        other.commit();
        let mut reader = other.fork();
        reader.merge(&mut settings).unwrap();
        assert_eq!(read_wiki_review_days(&reader), 5);
        // The legacy signed bytes really differ even though both refer to the same founder write.
        assert_ne!(
            review_incarnation(&settings).unwrap(),
            review_incarnation(&reader).unwrap()
        );
        let owner_heads = settings.get_heads();
        let reader_heads = reader.get_heads();
        assert_eq!(
            review_writes_at(&settings, &owner_heads).unwrap(),
            review_writes_at(&reader, &reader_heads).unwrap()
        );
    }

    #[test]
    fn merged_history_keeps_stored_revisions_and_orders_expirations_by_time_and_id() {
        let mut doc = AutoCommit::new();
        for n in (0..64).rev() {
            let id = format!("{n:02}");
            write_wiki_pending(
                &mut doc,
                &WikiPendingEdit {
                    page: if n == 63 { "Other" } else { "Home" }.into(),
                    id: id.clone(),
                    expires_ts: if n == 62 { 21 } else { 20 },
                    ..WikiPendingEdit::default()
                },
            )
            .unwrap();
            if n % 2 == 0 && n < 62 {
                append_wiki_rev(
                    &mut doc,
                    "Home",
                    &WikiRevision {
                        id,
                        ts: 19,
                        kind: "approve".into(),
                        ..WikiRevision::default()
                    },
                )
                .unwrap();
            }
        }
        let history = effective_wiki_history(&doc, "Home", 20);
        let expected = (0..62)
            .step_by(2)
            .map(|n| (format!("{n:02}"), "approve"))
            .chain((1..62).step_by(2).map(|n| (format!("{n:02}"), "auto")));
        assert!(history
            .iter()
            .map(|r| (r.id.clone(), r.kind.as_str()))
            .eq(expected));
    }

    #[test]
    fn only_canonical_page_names_can_enter_review_or_become_live_on_expiry() {
        let mut doc = AutoCommit::new();
        let too_long = "x".repeat(MAX_WIKI_NAME_CHARS + 1);
        for (i, page) in ["", "  ", " Home ", "\0meta", &too_long, "Home"]
            .iter()
            .enumerate()
        {
            write_wiki_pending(
                &mut doc,
                &WikiPendingEdit {
                    id: i.to_string(),
                    page: page.to_string(),
                    body: "proposal".into(),
                    expires_ts: 20,
                    ..WikiPendingEdit::default()
                },
            )
            .unwrap();
        }
        let pending = read_wiki_pending_all(&doc);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].page, "Home");
        assert!(effective_wiki_map(&doc, 19).is_empty());
        assert_eq!(
            effective_wiki_map(&doc, 20),
            HashMap::from([("Home".into(), "proposal".into())])
        );
    }
}
