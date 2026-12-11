//! Original Wiki management actions, bound to the page selected in the pane.
//! A signed receipt makes retries harmless after a rename, deletion or policy change.
use super::*;
use crate::ReplError;
use serde_json::Value as Json;

pub struct WikiCommand {
    action: Action,
    digest: String,
}
catcoms_rt::redacted_debug! { WikiCommand; WikiAuthor<'_>; WikiSelection<'_>; Selected<'_>; }
enum Action {
    ReviewDays(u32),
    Decide {
        id: String,
        approve: bool,
    },
    Page {
        name: String,
        target: String,
        edit: PageEdit,
    },
}
enum PageEdit {
    Format(String),
    Delete,
    Rename(String),
    Restore(String),
}

/// The Text object's stable Automerge ID survives content edits and changes
/// on re-creation. An auto-accepted new page can still exist only as a proposal.
pub fn page_targets(doc: &AutoCommit, now: u64) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for key in doc.keys(ROOT).filter(|k| !k.starts_with('\0')) {
        if let Some(target) = stored_page_target(doc, &key) {
            out.insert(key, target);
        }
    }
    let mut pending = read_wiki_pending_all(doc);
    pending.sort_by(|a, b| (a.expires_ts, &a.id).cmp(&(b.expires_ts, &b.id)));
    for p in pending
        .into_iter()
        .filter(|p| p.expires_ts != AWAITING_REVIEW_CLOCK && p.expires_ts <= now)
    {
        out.entry(p.page)
            .or_insert_with(|| blake3::hash(p.id.as_bytes()).to_hex().to_string());
    }
    out
}

/// Read only the actual Text incarnation. Used during pending selection, so this
/// must never call the effective page or pending projections recursively.
pub(super) fn stored_page_target(doc: &AutoCommit, page: &str) -> Option<String> {
    let (Value::Object(ObjType::Text), id) = doc.get(ROOT, page).ok()?? else {
        return None;
    };
    let object = blake3::hash(id.to_string().as_bytes()).to_hex().to_string();
    let inherited = doc
        .get(ROOT, format!("\0wiki/incarnation/{object}"))
        .ok()
        .flatten()
        .and_then(|(value, _)| value.to_str().filter(|v| hex_id(v)).map(str::to_owned));
    Some(inherited.unwrap_or(object))
}

/// A published proposal can already be a visible page before a body write
/// creates its Text. Bind that proposal identity to the *new object*, so a
/// subsequent delete and re-creation never inherits a previous page handle.
pub fn materialize<T>(
    doc: &mut AutoCommit,
    page: &str,
    now: u64,
    write: impl FnOnce(&mut AutoCommit) -> Result<T, AutomergeError>,
) -> Result<T, AutomergeError> {
    let initial = if doc.get(ROOT, page)?.is_none() {
        read_wiki_pending_all(doc)
            .into_iter()
            .filter(|p| {
                p.page == page && p.expires_ts != AWAITING_REVIEW_CLOCK && p.expires_ts <= now
            })
            .min_by(|a, b| (a.expires_ts, &a.id).cmp(&(b.expires_ts, &b.id)))
            .map(|p| p.id)
    } else {
        None
    };
    let result = write(doc)?;
    if let Some(id) = initial {
        if let Some((Value::Object(ObjType::Text), obj)) = doc.get(ROOT, page)? {
            let object = blake3::hash(obj.to_string().as_bytes()).to_hex();
            doc.put(
                ROOT,
                format!("\0wiki/incarnation/{object}"),
                blake3::hash(id.as_bytes()).to_hex().to_string(),
            )?;
        }
    }
    Ok(result)
}

fn hex_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
impl WikiCommand {
    /// Validate bounded renderer arguments before retaining any strings. Roles,
    /// receipt IDs, author identity and timestamps come from the selected member.
    pub fn parse(value: &Json) -> Result<Self, ReplError> {
        let fields = value.as_object().ok_or(ReplError::Malformed)?;
        let string = |k: &str| {
            fields
                .get(k)
                .and_then(Json::as_str)
                .ok_or(ReplError::Malformed)
        };
        let id = |k: &str| {
            string(k).and_then(|s| hex_id(s).then(|| s.to_owned()).ok_or(ReplError::Malformed))
        };
        let name = |k: &str| {
            let raw = string(k)?;
            if raw.len() > 4 * MAX_WIKI_NAME_CHARS || raw.trim() != raw {
                return Err(ReplError::Malformed);
            }
            WikiPageName::parse(raw)
                .map(|s| s.as_str().to_owned())
                .map_err(|_| ReplError::Malformed)
        };
        let kind = string("kind")?;
        let action = match (kind, fields.len()) {
            ("reviewDays", 2) => Action::ReviewDays(
                fields
                    .get("days")
                    .and_then(Json::as_u64)
                    .filter(|&days| days <= u64::from(MAX_WIKI_REVIEW_DAYS))
                    .ok_or(ReplError::Malformed)? as u32,
            ),
            ("approve" | "reject", 2) => Action::Decide {
                id: id("id")?,
                approve: kind == "approve",
            },
            ("format" | "rename" | "restore", 4) | ("delete", 3) => {
                let edit = match kind {
                    "format" => PageEdit::Format(string("format").and_then(|s| {
                        WIKI_FORMATS
                            .contains(&s)
                            .then(|| s.to_owned())
                            .ok_or(ReplError::Malformed)
                    })?),
                    "rename" => PageEdit::Rename(name("to")?),
                    "restore" => PageEdit::Restore(id("rev")?),
                    _ => PageEdit::Delete,
                };
                Action::Page {
                    name: name("page")?,
                    target: id("target")?,
                    edit,
                }
            }
            _ => return Err(ReplError::Malformed),
        };
        // Canonical key order regardless of the serializer's optional preserve_order feature.
        let fields: std::collections::BTreeMap<_, _> = fields.iter().collect();
        let digest = blake3::hash(&serde_json::to_vec(&fields).map_err(|_| ReplError::Malformed)?)
            .to_hex()
            .to_string();
        Ok(Self { action, digest })
    }

    fn receipt(actor: &[u8], group: &[u8], token: &[u8; 16]) -> (String, String) {
        let mut key =
            blake3::Hasher::new_derive_key("mewtual/workspace/wiki/management/request/v1");
        key.update(&(group.len() as u64).to_le_bytes())
            .update(group)
            .update(actor)
            .update(token);
        let id = key.finalize().to_hex().to_string();
        (format!("\0wiki/management/{id}"), id)
    }

    /// A rename creates a fresh Text object in the same signed change as its receipt.
    /// Reading at that change returns the original destination even after a delete,
    /// replacement or cold retry. The current name alone cannot identify that page.
    pub fn renamed_target(
        &self,
        doc: &AutoCommit,
        actor: &[u8],
        group: &[u8],
        token: &[u8; 16],
    ) -> Option<String> {
        let Action::Page {
            edit: PageEdit::Rename(to),
            ..
        } = &self.action
        else {
            return None;
        };
        let (key, _) = Self::receipt(actor, group, token);
        let (value, receipt) = doc.get(ROOT, key).ok()??;
        let (digest, outcome) = value.to_str()?.split_once('/')?;
        if digest != self.digest || outcome != "direct" {
            return None;
        }
        let change = doc.hash_for_opid(&receipt)?;
        let (Value::Object(ObjType::Text), id) =
            doc.get_at(ROOT, to.as_str(), &[change]).ok()??
        else {
            return None;
        };
        // A rename writes the destination Text directly (it never materializes an expired proposal).
        Some(blake3::hash(id.to_string().as_bytes()).to_hex().to_string())
    }

    pub fn select<'a>(
        &'a self,
        doc: &AutoCommit,
        author: WikiAuthor<'_>,
        token: &[u8; 16],
        now: u64,
    ) -> Result<WikiSelection<'a>, ReplError> {
        let WikiAuthor {
            actor,
            group,
            fingerprint: who,
            member,
        } = author;
        let (receipt, id) = Self::receipt(actor, group, token);
        if let Some((value, _)) = doc.get(ROOT, &receipt).map_err(|_| ReplError::Malformed)? {
            let (digest, outcome) = value
                .to_str()
                .and_then(|v| v.split_once('/'))
                .ok_or(ReplError::Malformed)?;
            if digest != self.digest {
                return Err(ReplError::Malformed);
            }
            // Report the original disposition even if the proposal has since been
            // declined, published, or expired. An IPC retry cannot change history.
            return match outcome {
                "review" => Ok(WikiSelection::Replay(true)),
                "direct" => Ok(WikiSelection::Replay(false)),
                _ => Err(ReplError::Malformed),
            };
        }
        let mut revision = WikiRevision {
            id,
            author: who.into(),
            ts: now,
            ..Default::default()
        };
        let step = match &self.action {
            Action::ReviewDays(days) if !member => Step::Days(*days),
            Action::Decide { id, approve } if !member => {
                let p = read_wiki_pending_all(doc)
                    .into_iter()
                    .find(|p| &p.id == id && p.expires_ts > now)
                    .ok_or(ReplError::Malformed)?;
                WikiPageName::parse(&p.page).map_err(|_| ReplError::Malformed)?;
                revision.id = p.id;
                revision.author = p.author;
                revision.actor = who.into();
                revision.kind = if *approve { "approve" } else { "reject" }.into();
                revision.body = p.body;
                Step::Decision(p.page, *approve)
            }
            Action::Page { name, target, edit } => {
                if page_targets(doc, now).get(name) != Some(target) {
                    return Err(ReplError::Malformed);
                }
                let page = WikiPageName::parse(name).map_err(|_| ReplError::Malformed)?;
                match edit {
                    PageEdit::Format(fmt) => Step::Format(page, fmt),
                    PageEdit::Restore(rev) => {
                        let saved = effective_wiki_history(doc, name, now)
                            .into_iter()
                            .find(|r| &r.id == rev && r.kind != "reject")
                            .ok_or(ReplError::Malformed)?;
                        revision.body = saved.body;
                        revision.kind = "rollback".into();
                        revision.note = rev.clone();
                        Step::Restore(page, member)
                    }
                    PageEdit::Rename(_) | PageEdit::Delete => {
                        if member && read_wiki_review_days(doc) > 0 {
                            return Err(ReplError::Malformed);
                        }
                        let mut pages = effective_wiki_map(doc, now);
                        revision.body = pages.remove(name).ok_or(ReplError::Malformed)?;
                        if let PageEdit::Rename(to) = edit {
                            if name == to || pages.contains_key(to) {
                                return Err(ReplError::Malformed);
                            }
                            revision.kind = "rename".into();
                            revision.note = name.clone();
                            Step::Rename(
                                page,
                                WikiPageName::parse(to).map_err(|_| ReplError::Malformed)?,
                            )
                        } else {
                            revision.kind = "delete".into();
                            Step::Delete(page)
                        }
                    }
                }
            }
            _ => return Err(ReplError::Malformed),
        };
        Ok(WikiSelection::Apply(Box::new(Selected {
            step,
            revision,
            receipt,
            digest: &self.digest,
        })))
    }
}
/// These fields are derived by the live membership owner before entering its signing key.
pub struct WikiAuthor<'a> {
    pub actor: &'a [u8],
    pub group: &'a [u8],
    pub fingerprint: &'a str,
    pub member: bool,
}
pub enum WikiSelection<'a> {
    Replay(bool),
    Apply(Box<Selected<'a>>),
}
enum Step<'a> {
    Days(u32),
    Decision(String, bool),
    Format(WikiPageName<'a>, &'a str),
    Restore(WikiPageName<'a>, bool),
    Delete(WikiPageName<'a>),
    Rename(WikiPageName<'a>, WikiPageName<'a>),
}
pub struct Selected<'a> {
    step: Step<'a>,
    revision: WikiRevision,
    receipt: String,
    digest: &'a str,
}
impl Selected<'_> {
    /// Apply the checked action and its receipt in the same signed document change.
    pub fn apply(self, doc: &mut AutoCommit) -> Result<bool, AutomergeError> {
        let r = self.revision;
        let mut proposed = false;
        match self.step {
            Step::Days(days) => write_wiki_review_days(doc, days)?,
            Step::Format(page, fmt) => set_wiki_format(doc, page.as_str(), fmt)?,
            Step::Decision(name, approve) => {
                if approve {
                    materialize(doc, &name, r.ts, |doc| {
                        fold_expired_wiki_pending(doc, &name, r.ts)?;
                        write_wiki_page(doc, WikiPageName(&name), &r.body)
                    })?;
                }
                append_wiki_rev(doc, &name, &r)?;
                delete_wiki_pending(doc, &r.id)?;
            }
            Step::Restore(page, member) => {
                proposed = materialize(doc, page.as_str(), r.ts, |doc| {
                    save_wiki_revision(doc, page, r, member)
                })?
            }
            Step::Delete(page) => {
                let name = page.as_str();
                fold_expired_wiki_pending(doc, name, r.ts)?;
                for pending in read_wiki_pending_all(doc)
                    .into_iter()
                    .filter(|p| p.page == name)
                {
                    delete_wiki_pending(doc, &pending.id)?;
                }
                append_wiki_rev(doc, name, &r)?;
                delete_wiki_page_op(doc, name)?;
            }
            Step::Rename(from, to) => {
                fold_expired_wiki_pending(doc, from.as_str(), r.ts)?;
                let inherited = read_wiki_pending_all(doc)
                    .into_iter()
                    .filter(|p| p.page == from.as_str())
                    .map(|p| p.id)
                    .collect::<Vec<_>>();
                rename_wiki_page_op(doc, from.as_str(), to)?;
                write_wiki_page(doc, to, &r.body)?;
                repoint_wiki_pending(doc, from.as_str(), to.as_str())?;
                if let Some(target) = stored_page_target(doc, to.as_str()) {
                    for id in inherited {
                        if let Some((key, _)) = doc.get(ROOT, format!("\0wiki/review-key/{id}"))? {
                            if let Some(key) = key.to_str() {
                                let field = format!("\0wiki/review-target/{key}");
                                doc.put(ROOT, field, target.as_str())?;
                            }
                        }
                    }
                }
                append_wiki_rev(doc, to.as_str(), &r)?;
            }
        }
        doc.put(
            ROOT,
            self.receipt,
            format!(
                "{}/{}",
                self.digest,
                if proposed { "review" } else { "direct" }
            ),
        )?;
        Ok(proposed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(
        doc: &mut AutoCommit,
        edit: Json,
        token: u8,
        member: bool,
        now: u64,
    ) -> Result<bool, ReplError> {
        let command = WikiCommand::parse(&edit)?;
        let author = WikiAuthor {
            actor: if member { b"member" } else { b"founder" },
            group: b"group",
            fingerprint: if member { "m" } else { "f" },
            member,
        };
        match command.select(doc, author, &[token; 16], now)? {
            WikiSelection::Replay(value) => Ok(value),
            WikiSelection::Apply(step) => step.apply(doc).map_err(|_| ReplError::Malformed),
        }
    }
    fn seed(doc: &mut AutoCommit, page: &str, body: &str, id: &str) {
        save_wiki_revision(
            doc,
            WikiPageName::parse(page).unwrap(),
            WikiRevision {
                id: id.into(),
                ts: 1,
                body: body.into(),
                kind: "edit".into(),
                ..Default::default()
            },
            false,
        )
        .unwrap();
    }
    #[test]
    fn renaming_carries_a_bound_review_to_the_new_text_without_reusing_it_after_replacement() {
        let mut doc = AutoCommit::new();
        write_wiki_page(&mut doc, WikiPageName::parse("Book").unwrap(), "draft").unwrap();
        let target = stored_page_target(&doc, "Book").unwrap();
        let proposal = "37".repeat(32);
        let actor = "19".repeat(32);
        write_wiki_pending(
            &mut doc,
            &WikiPendingEdit {
                id: proposal.clone(),
                page: "Book".into(),
                body: "member edit".into(),
                expires_ts: AWAITING_REVIEW_CLOCK,
                ..Default::default()
            },
        )
        .unwrap();
        doc.put(
            ROOT,
            format!("\0wiki/review-key/{proposal}"),
            actor.as_str(),
        )
        .unwrap();
        doc.put(
            ROOT,
            format!("\0wiki/review-target/{actor}"),
            target.as_str(),
        )
        .unwrap();
        run(
            &mut doc,
            json!({"kind":"rename","page":"Book","target":target,"to":"Novel"}),
            42,
            false,
            100,
        )
        .unwrap();
        let pending = read_wiki_pending_all(&doc);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].page, "Novel");
        delete_wiki_page_op(&mut doc, "Novel").unwrap();
        write_wiki_page(
            &mut doc,
            WikiPageName::parse("Novel").unwrap(),
            "replacement",
        )
        .unwrap();
        assert!(read_wiki_pending_all(&doc).is_empty());
        assert!(run(
            &mut doc,
            json!({"kind":"approve","id":proposal}),
            43,
            false,
            120
        )
        .is_err());
    }
    #[test]
    fn rename_receipt_keeps_its_destination_across_a_cold_replacement() {
        let mut doc = AutoCommit::new();
        seed(&mut doc, "Home", "original", "seed");
        let from = stored_page_target(&doc, "Home").unwrap();
        let edit = json!({"kind":"rename","page":"Home","target":from,"to":"Book"});
        run(&mut doc, edit.clone(), 42, false, 100).unwrap();
        doc.commit();
        let target = stored_page_target(&doc, "Book").unwrap();
        let command = WikiCommand::parse(&edit).unwrap();
        let lookup =
            |doc: &AutoCommit| command.renamed_target(doc, b"founder", b"group", &[42; 16]);
        assert_eq!(lookup(&doc).as_ref(), Some(&target));
        assert!(command
            .renamed_target(&doc, b"member", b"group", &[42; 16])
            .is_none());
        delete_wiki_page_op(&mut doc, "Book").unwrap();
        doc.commit();
        assert_eq!(lookup(&doc).as_ref(), Some(&target));
        seed(&mut doc, "Book", "replacement", "recover");
        let mut cold = AutoCommit::load(&doc.save()).unwrap();
        assert_ne!(stored_page_target(&cold, "Book").as_ref(), Some(&target));
        assert!(!run(&mut cold, edit, 42, false, 110).unwrap());
        assert_eq!(lookup(&cold).as_ref(), Some(&target));
    }
    #[test]
    fn materializing_an_auto_accepted_page_preserves_its_displayed_target() {
        let mut doc = AutoCommit::new();
        write_wiki_pending(
            &mut doc,
            &WikiPendingEdit {
                id: "ab".repeat(32),
                page: "Book".into(),
                expires_ts: 4,
                ..Default::default()
            },
        )
        .unwrap();
        let original = page_targets(&doc, 4)["Book"].clone();
        materialize(&mut doc, "Book", 5, |doc| {
            fold_expired_wiki_pending(doc, "Book", 5)?;
            write_wiki_page(doc, WikiPageName("Book"), "Updated")
        })
        .unwrap();
        let mut cold = AutoCommit::load(&doc.save()).unwrap();
        run(
            &mut cold,
            json!({"kind":"format","page":"Book","target":original,"format":"wiki"}),
            7,
            false,
            6,
        )
        .unwrap();
        assert_eq!(read_wiki_meta(&cold)["Book"], "wiki");
    }

    #[test]
    fn management_bounds_raw_names_before_digesting_the_input() {
        for page in ["   Home ".to_string(), format!("{}Home", " ".repeat(65536))] {
            let target = "aa".repeat(32);
            assert!(
                WikiCommand::parse(&json!({"kind":"delete","page":page,"target":target})).is_err()
            );
            assert!(WikiCommand::parse(
                &json!({"kind":"rename","page":"Home","to":page,"target":target})
            )
            .is_err());
        }
    }
    #[test]
    fn management_preserves_page_identity_and_never_reapplies_an_old_receipt() {
        let mut doc = AutoCommit::new();
        seed(&mut doc, "Home", "Original", &"1a".repeat(32));
        let target = page_targets(&doc, 2)["Home"].clone();
        let fmt = json!({"kind":"format","page":"Home","target":target,"format":"wiki"});
        run(&mut doc, fmt.clone(), 1, false, 2).unwrap();
        assert_eq!(read_wiki_meta(&doc)["Home"], "wiki");
        let rename = json!({"kind":"rename","page":"Home","target":target,"to":"Book"});
        run(&mut doc, rename.clone(), 2, false, 3).unwrap();
        assert_eq!(read_wiki_map(&doc)["Book"], "Original");
        assert_eq!(read_wiki_meta(&doc)["Book"], "wiki");
        seed(&mut doc, "Home", "New page", &"2a".repeat(32));
        let mut cold = AutoCommit::load(&doc.save()).unwrap();
        run(&mut cold, rename.clone(), 2, false, 5).unwrap();
        assert!(run(&mut cold, rename, 3, false, 6).is_err());
        assert!(run(&mut cold, fmt, 2, false, 6).is_err());
        assert_eq!(read_wiki_map(&cold)["Home"], "New page");
        let book = page_targets(&cold, 7)["Book"].clone();
        run(
            &mut cold,
            json!({"kind":"delete","page":"Book","target":book}),
            4,
            false,
            7,
        )
        .unwrap();
        assert!(!read_wiki_map(&cold).contains_key("Book"));
        assert_eq!(
            read_wiki_history(&cold, "Book").last().unwrap().kind,
            "delete"
        );
    }
    #[test]
    fn restore_keeps_original_deadlines_and_only_the_founder_can_decide() {
        let mut doc = AutoCommit::new();
        let first = "01".repeat(32);
        seed(&mut doc, "Home", "early", &first);
        seed(&mut doc, "Home", "current", &"02".repeat(32));
        let policy = json!({"kind":"reviewDays","days":1});
        assert!(run(&mut doc, policy.clone(), 3, true, 1).is_err());
        run(&mut doc, policy, 3, false, 2).unwrap();
        let target = page_targets(&doc, 3)["Home"].clone();
        assert!(run(
            &mut doc,
            json!({"kind":"delete","page":"Home","target":target}),
            4,
            true,
            3
        )
        .is_err());
        let restore = json!({"kind":"restore","page":"Home","target":target,"rev":first});
        assert!(run(&mut doc, restore.clone(), 5, true, 4).unwrap());
        let pending = read_wiki_pending_all(&doc).pop().unwrap();
        let reject = json!({"kind":"reject","id":pending.id});
        assert!(run(&mut doc, reject.clone(), 7, true, 6).is_err());
        run(&mut doc, reject, 7, false, 7).unwrap();
        assert!(run(&mut doc, restore.clone(), 5, true, 8).unwrap());
        assert_eq!(read_wiki_map(&doc)["Home"], "current");
        assert!(run(&mut doc, restore.clone(), 9, true, 9).unwrap());
        let later = read_wiki_pending_all(&doc).pop().unwrap();
        assert!(run(
            &mut doc,
            json!({"kind":"approve","id":later.id}),
            10,
            false,
            later.expires_ts
        )
        .is_err());
        assert_eq!(effective_wiki_map(&doc, later.expires_ts)["Home"], "early");
        assert!(run(&mut doc, restore, 9, true, later.expires_ts).unwrap());
    }
}
