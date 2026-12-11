//! Original v0.20 calendar schema shared by desktop workspaces.
use crate::document_fields::{int_field, reserved_map_objs, str_field};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, AutomergeError, ObjId, ObjType, ReadDoc, Value, ROOT};

/// The reserved document id for the per-server calendar document.
pub const CALENDAR_DOC: u128 = 0;
/// Schema version written into every calendar doc, so a later shape can be told apart.
const CALENDAR_VERSION: i64 = 1;
const C_V: &str = "v";
/// The map of `event id -> { … }` inside the calendar document. Kept under its own key (like the
/// badge map) so the schema version can live beside it without ever colliding with an event id.
const C_EVENTS: &str = "events";
const C_TITLE: &str = "title";
const C_BODY: &str = "body";
const C_START: &str = "start";
const C_END: &str = "end";
const C_AUTHOR: &str = "author";
const C_CREATED: &str = "created";
/// The event's optional poster image, stored as the file's lowercase hex content address (the
/// same address a `![alt](cid:HEX)` embed names), never as inline bytes: the calendar document
/// is replicated to every member, so it carries the pointer and the blob travels the file path.
const C_IMAGE: &str = "image";

/// Maximum length of a server-event title, in UTF-8 bytes. Events live in a document every
/// member replicates, so; like the channel topic and the livery values; they are size-bounded.
pub const MAX_EVENT_TITLE_BYTES: usize = 120;
/// Maximum length of a server-event body (its longer description), in UTF-8 bytes.
pub const MAX_EVENT_BODY_BYTES: usize = 1024;
/// Maximum length of a server-event image reference: one 32-byte content address in hex.
pub const MAX_EVENT_IMAGE_HEX: usize = 64;

/// One scheduled server event as the UI sees it. The `author` is the creator's **device
/// fingerprint** (the key its profile is stored under), resolved to a display name at
/// render time exactly like a message author.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerEvent {
    /// A stable per-event id (random hex), minted like a message id; so a delete addresses
    /// exactly one event under concurrent merges.
    pub id: String,
    /// The event title (never empty in a stored entry).
    pub title: String,
    /// A longer description; empty if none.
    pub body: String,
    /// When the event starts, epoch-millis.
    pub start_ts: u64,
    /// When the event ends, epoch-millis; `0` = no end time.
    pub end_ts: u64,
    /// The creator's device fingerprint.
    pub author: String,
    /// When the event was created, epoch-millis (the creator's injected clock).
    pub created_ts: u64,
    /// The lowercase hex content address of the event's poster image, or empty for none. The
    /// blob is fetched over the file path like any other embed, so an event whose image has not
    /// arrived yet still reads fine; it just shows without a picture.
    pub image: String,
}

/// Input accepted by both the original actor and the native V2 calendar.
#[derive(Clone, Copy)]
pub struct EventDraft<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub start_ts: u64,
    pub end_ts: u64,
    pub image: &'a str,
}
impl std::fmt::Debug for EventDraft<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventDraft").finish_non_exhaustive()
    }
}
impl EventDraft<'_> {
    pub fn validated(self) -> Result<ServerEvent, String> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("an event needs a title".into());
        }
        if title.len() > MAX_EVENT_TITLE_BYTES {
            return Err(format!(
                "event title too long: {} bytes (max {MAX_EVENT_TITLE_BYTES})",
                title.len()
            ));
        }
        if self.body.len() > MAX_EVENT_BODY_BYTES {
            return Err(format!(
                "event body too long: {} bytes (max {MAX_EVENT_BODY_BYTES})",
                self.body.len()
            ));
        }
        if self.end_ts != 0 && self.end_ts < self.start_ts {
            return Err("an event cannot end before it starts".into());
        }
        let image = self.image.trim();
        if image.len() > MAX_EVENT_IMAGE_HEX || !image.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("an event image must be a hex content address".into());
        }
        Ok(ServerEvent {
            title: title.into(),
            body: self.body.into(),
            start_ts: self.start_ts,
            end_ts: self.end_ts,
            image: image.to_ascii_lowercase(),
            ..Default::default()
        })
    }
}

/// Original V2 retry identity. Keeping the request separate from the content
/// also lets a replay recognize the original creation after it was deleted.
pub fn event_id(profile: &[u8; 32], device: &catcoms_crypto::DeviceId, token: &[u8; 16]) -> String {
    let mut identity = blake3::Hasher::new_derive_key("mewtual/workspace/calendar/create/v1");
    identity
        .update(profile)
        .update(device.as_bytes())
        .update(token);
    identity.finalize().to_hex().to_string()
}

impl ServerEvent {
    /// Stable across a retry whose local clock has advanced.
    pub fn request_digest(&self) -> String {
        let mut hash = blake3::Hasher::new_derive_key("mewtual/workspace/calendar/content/v1");
        for value in [&self.title, &self.body, &self.image] {
            hash.update(&(value.len() as u64).to_le_bytes())
                .update(value.as_bytes());
        }
        hash.update(&self.start_ts.to_le_bytes())
            .update(&self.end_ts.to_le_bytes());
        hash.finalize().to_hex().to_string()
    }
}

/// Both the visible Delete action and its command check every creator and the
/// full device identity. The four-byte author label is for display.
pub fn owned_event(doc: &AutoCommit, id: &str, device: &catcoms_crypto::DeviceId) -> bool {
    let label = crate::doc::device_fingerprint(device);
    created_by(doc, id, device.as_bytes()) && all_entries_by(doc, id, &label)
}

/// Persist the original request digest beside the edit, so a late retry after
/// deletion cannot resurrect an event. Old calendar readers ignore this map.
const CREATE_REQUESTS: &str = "\0v2-event-creates";
pub(crate) fn receipt_creates(doc: &AutoCommit, id: &str) -> Option<Vec<automerge::ChangeHash>> {
    let mut hashes = Vec::new();
    for map in reserved_map_objs(doc, CREATE_REQUESTS) {
        for (_, object) in doc.get_all(map, id).ok()? {
            hashes.push(doc.hash_for_opid(&object)?);
        }
    }
    hashes.sort();
    hashes.dedup();
    Some(hashes)
}
pub fn matches_create(doc: &AutoCommit, id: &str, digest: &str) -> Option<bool> {
    let mut found = false;
    for map in reserved_map_objs(doc, CREATE_REQUESTS) {
        let Ok(values) = doc.get_all(&map, id) else {
            return Some(false);
        };
        for (value, _) in values {
            if value.to_str() != Some(digest) {
                return Some(false);
            }
            found = true;
        }
    }
    found.then_some(true)
}
/// Delete authority uses the full verified local device id. Display fingerprints are abbreviated.
pub fn created_by(doc: &AutoCommit, id: &str, device: &[u8]) -> bool {
    let mut found = false;
    for map in reserved_map_objs(doc, "\0v2-event-owners") {
        let Ok(owners) = doc.get_all(map, id) else {
            return false;
        };
        for (value, _) in owners {
            if value.to_bytes() != Some(device) {
                return false;
            }
            found = true;
        }
    }
    found
}
pub fn write_event_request(
    doc: &mut AutoCommit,
    event: &ServerEvent,
    digest: &str,
    device: &[u8],
) -> Result<(), AutomergeError> {
    let map = crate::document_fields::reserved_map_obj(doc, CREATE_REQUESTS)?;
    doc.put(&map, event.id.as_str(), digest)?;
    let owners = crate::document_fields::reserved_map_obj(doc, "\0v2-event-owners")?;
    doc.put(&owners, event.id.as_str(), device.to_vec())?;
    write_event(doc, event)
}

/// One canonical base for concurrently created portable event entries.
pub(crate) fn initialize_member_schema(doc: &mut AutoCommit) -> Result<(), AutomergeError> {
    for key in [C_EVENTS, CREATE_REQUESTS, "\0v2-event-owners"] {
        doc.put_object(ROOT, key, ObjType::Map)?;
    }
    Ok(())
}

/// All surviving event objects, including conflicting objects at a single key.
/// A malformed scalar makes the entire target ineligible for ordinary deletion.
pub(crate) fn event_creates(doc: &AutoCommit, id: &str) -> Option<Vec<automerge::ChangeHash>> {
    let mut hashes = Vec::new();
    for map in reserved_map_objs(doc, C_EVENTS) {
        for (value, object) in doc.get_all(&map, id).ok()? {
            if !matches!(value, Value::Object(ObjType::Map)) {
                return None;
            }
            hashes.push(doc.hash_for_opid(&object)?);
        }
    }
    hashes.sort();
    hashes.dedup();
    Some(hashes)
}

/// The delete confirmation and its automatic retries identify the same set of
/// visible creations, even if a concurrent event arrives under the same ID.
pub fn event_version(doc: &AutoCommit, id: &str) -> Option<[u8; 32]> {
    let hashes = event_creates(doc, id)?;
    if hashes.is_empty() {
        return None;
    }
    let mut h = blake3::Hasher::new_derive_key("mewtual/workspace/calendar/visible-creations/v1");
    for hash in hashes {
        h.update(&hash.0);
    }
    Some(*h.finalize().as_bytes())
}
/// Write one event entry into the calendar document, keyed by its id.
pub fn write_event(doc: &mut AutoCommit, e: &ServerEvent) -> Result<(), AutomergeError> {
    doc.put(ROOT, C_V, CALENDAR_VERSION)?;
    let events = match doc.get(ROOT, C_EVENTS)? {
        Some((Value::Object(ObjType::Map), id)) => id,
        _ => doc.put_object(ROOT, C_EVENTS, ObjType::Map)?,
    };
    let entry = match doc.get(&events, e.id.as_str())? {
        Some((Value::Object(ObjType::Map), id)) => id,
        _ => doc.put_object(&events, e.id.as_str(), ObjType::Map)?,
    };
    doc.put(&entry, C_TITLE, e.title.as_str())?;
    doc.put(&entry, C_BODY, e.body.as_str())?;
    doc.put(&entry, C_START, e.start_ts as i64)?;
    doc.put(&entry, C_END, e.end_ts as i64)?;
    doc.put(&entry, C_AUTHOR, e.author.as_str())?;
    doc.put(&entry, C_CREATED, e.created_ts as i64)?;
    doc.put(&entry, C_IMAGE, e.image.as_str())?;
    Ok(())
}

/// The delete operation removes every surviving map's copy. A member must
/// own every conflicting candidate, including multiple objects under one key.
pub fn all_entries_by(doc: &AutoCommit, id: &str, author: &str) -> bool {
    let mut found = false;
    for map in reserved_map_objs(doc, C_EVENTS) {
        let Ok(entries) = doc.get_all(&map, id) else {
            return false;
        };
        for (value, entry) in entries {
            if !matches!(value, Value::Object(ObjType::Map)) {
                return false;
            }
            let Ok(authors) = doc.get_all(entry, C_AUTHOR) else {
                return false;
            };
            if authors.is_empty()
                || !authors
                    .iter()
                    .all(|(value, _)| value.to_str() == Some(author))
            {
                return false;
            }
            found = true;
        }
    }
    found
}

/// Remove the event with `id` from the calendar document. Ids are unique keys, so this removes
/// (at most) the single matching entry. Returns whether one was there.
pub fn delete_event_in_doc(doc: &mut AutoCommit, id: &str) -> Result<bool, AutomergeError> {
    // Offline creators can each initialize a map. Delete the chosen id from
    // every surviving map so a later merge cannot resurrect a removed event.
    let mut removed = false;
    for events in reserved_map_objs(doc, C_EVENTS) {
        if doc.get(&events, id)?.is_some() {
            doc.delete(&events, id)?;
            removed = true;
        }
    }
    Ok(removed)
}

/// Materialize the calendar document into events sorted by **start time ascending** (ties broken
/// by id, so every member reads the same order). A missing/foreign-shaped or title-less entry is
/// skipped, so a malformed doc degrades to "fewer events" rather than junk rows.
pub fn read_events(doc: &AutoCommit) -> Vec<ServerEvent> {
    let mut by_id = std::collections::HashMap::new();
    for events in reserved_map_objs(doc, C_EVENTS) {
        for id in doc.keys(&events) {
            if let Ok(Some((Value::Object(ObjType::Map), entry))) = doc.get(&events, &id) {
                let title = str_field(doc, &entry, C_TITLE);
                if title.is_empty() {
                    continue; // a cleared/malformed entry is not an event
                }
                by_id.insert(
                    id.clone(),
                    ServerEvent {
                        id,
                        title,
                        body: str_field(doc, &entry, C_BODY),
                        start_ts: int_field(doc, &entry, C_START),
                        end_ts: int_field(doc, &entry, C_END),
                        author: str_field(doc, &entry, C_AUTHOR),
                        created_ts: int_field(doc, &entry, C_CREATED),
                        // A peer that predates the field, or one that wrote junk, reads as "no
                        // image" rather than as a broken address the UI would try to fetch.
                        image: hex_cid_field(doc, &entry, C_IMAGE),
                    },
                );
            }
        }
    }
    let mut out: Vec<_> = by_id.into_values().collect();
    out.sort_by(|a, b| a.start_ts.cmp(&b.start_ts).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Read a content address. A malformed or absent address has no image to fetch.
fn hex_cid_field(doc: &AutoCommit, obj: &ObjId, key: &str) -> String {
    let v = str_field(doc, obj, key);
    if !v.is_empty() && v.len() <= MAX_EVENT_IMAGE_HEX && v.bytes().all(|b| b.is_ascii_hexdigit()) {
        v.to_ascii_lowercase()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicting_receipts_never_confirm_a_retry() {
        let mut first = AutoCommit::new().with_actor(automerge::ActorId::from(vec![1]));
        let receipts =
            crate::document_fields::reserved_map_obj(&mut first, CREATE_REQUESTS).unwrap();
        let mut second = first.fork().with_actor(automerge::ActorId::from(vec![2]));
        first.put(&receipts, "id", "one").unwrap();
        second.put(&receipts, "id", "two").unwrap();
        first.merge(&mut second).unwrap();
        assert_eq!(matches_create(&first, "id", "one"), Some(false));
        assert_eq!(matches_create(&first, "id", "two"), Some(false));
    }

    #[test]
    fn event_ownership_requires_the_device_record_and_every_visible_author() {
        use catcoms_crypto::DeviceId;
        let owner = DeviceId::from_public_key_bytes(b"calendar owner");
        let other = DeviceId::from_public_key_bytes(b"other calendar author");
        let mut local = AutoCommit::new().with_actor(automerge::ActorId::from(vec![1]));
        let mut remote = AutoCommit::new().with_actor(automerge::ActorId::from(vec![2]));
        let event = ServerEvent {
            id: event_id(&[3; 32], &owner, &[1; 16]),
            title: "Meetup".into(),
            author: crate::doc::device_fingerprint(&owner),
            ..Default::default()
        };
        write_event_request(
            &mut local,
            &event,
            &event.request_digest(),
            owner.as_bytes(),
        )
        .unwrap();
        assert!(owned_event(&local, &event.id, &owner));
        assert!(!owned_event(&local, &event.id, &other));
        let mut concurrent = event.clone();
        concurrent.author = crate::doc::device_fingerprint(&other);
        write_event(&mut remote, &concurrent).unwrap();
        local.merge(&mut remote).unwrap();
        assert!(created_by(&local, &event.id, owner.as_bytes()));
        assert!(!owned_event(&local, &event.id, &owner));
    }

    #[test]
    fn conflicting_event_creators_cannot_delete_each_others_copy() {
        let mut first = AutoCommit::new().with_actor(automerge::ActorId::from(vec![1]));
        let mut second = AutoCommit::new().with_actor(automerge::ActorId::from(vec![2]));
        for (doc, author) in [(&mut first, "alice"), (&mut second, "bob")] {
            write_event(
                doc,
                &ServerEvent {
                    id: "shared".into(),
                    title: "Same id".into(),
                    author: author.into(),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        assert!(all_entries_by(&first, "shared", "alice"));
        first.merge(&mut second).unwrap();
        assert!(!all_entries_by(&first, "shared", "alice"));
        assert!(!all_entries_by(&first, "shared", "bob"));
    }
    #[test]
    fn calendars_initialized_offline_merge_both_events_and_delete_from_either_map() {
        let mut first = AutoCommit::new().with_actor(automerge::ActorId::from(vec![1]));
        let mut second = AutoCommit::new().with_actor(automerge::ActorId::from(vec![2]));
        for (doc, id, start) in [(&mut first, "late", 2), (&mut second, "early", 1)] {
            write_event(
                doc,
                &ServerEvent {
                    id: id.into(),
                    title: id.into(),
                    start_ts: start,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        first.merge(&mut second).unwrap();
        let ids: Vec<_> = read_events(&first).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["early", "late"]);
        assert!(delete_event_in_doc(&mut first, "late").unwrap());
        second.merge(&mut first).unwrap();
        assert_eq!(read_events(&second), read_events(&first));
        assert_eq!(read_events(&second)[0].id, "early");
        assert!(!delete_event_in_doc(&mut second, "late").unwrap());
    }
}
