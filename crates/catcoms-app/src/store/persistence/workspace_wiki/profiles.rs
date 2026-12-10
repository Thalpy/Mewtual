//! A small sealed directory maps current admissions to at most 64 physical
//! slots. Each slot contains only its latest independently signed profile.
//! Write to the inactive bank, then atomically switch the directory entry. A
//! crash leaves either the previous complete revision or the new complete one.
use super::*;
use catcoms_replication::{
    member_profile::{ProfileRevision, MAX_RECORD},
    SignedOp,
};
use catcoms_storage::kept::SessionId;
use catcoms_sync::workspace_wiki::{profiles::ProfileTurn, WorkspaceEdit};
use std::{fs::File, path::PathBuf, sync::OnceLock};

const SLOTS: usize = catcoms_replication::chat::owner_profile::MAX_CURRENT_MEMBERS as usize;
const _: () = assert!(SLOTS <= u64::BITS as usize); // desktop change notification uses a slot bitset
const INDEX_BYTES: usize = 32 * 1024;
#[derive(serde::Serialize, serde::Deserialize)]
struct Entry {
    admission: [u8; 32],
    digest: [u8; 32],
    // The authenticated index can still order a repair if its media bank is lost.
    #[serde(default)]
    sequence: u64,
    bank: bool,
}
type Directory = Vec<Option<Entry>>;

impl Entry {
    fn accepts_repair(&self, incoming: (u64, [u8; 32])) -> bool {
        // A preview index without a sequence can only recover its exact signed revision.
        self.digest == incoming.1 || (self.sequence != 0 && (self.sequence, self.digest) < incoming)
    }
}

/// A single unreadable media bank must not park the publisher ahead of
/// healthy members. All errors here concern only reading one selected slot.
/// Membership, the directory and the live export cut are checked outside it.
fn export_slot<T>(
    directory: &Directory,
    cursor: usize,
    read: impl FnOnce(&[u8; 32]) -> Result<Option<T>, AppError>,
) -> Option<T> {
    let entry = directory.get(cursor)?.as_ref()?;
    read(&entry.admission).unwrap_or_else(|_| {
        tracing::debug!(cursor, "profile slot unavailable during catch-up");
        None
    })
}

impl WikiBinding {
    pub(in crate::store) fn with_profile_members(
        mut self,
        members: impl Iterator<Item = ([u8; 32], [u8; 32])>,
    ) -> Self {
        if self.kind == WorkspaceDocument::Profiles {
            self.members = members.collect();
        }
        self
    }
    fn profile_subject(&self, id: &[u8; 32]) -> Option<&[u8; 32]> {
        self.members.iter().find(|m| &m.0 == id).map(|m| &m.1)
    }
}
struct Record {
    path: PathBuf,
    previous: Option<(File, SessionId, Zeroizing<Vec<u8>>)>,
}
impl Record {
    fn open(path: PathBuf, max: usize, allow_empty: bool) -> Result<Self, AppError> {
        let previous = match observe(&path)? {
            Presence::Absent => None,
            Presence::Present => Some(read_bounded_held(&path, max, allow_empty)?),
        };
        Ok(Self { path, previous })
    }
    fn exact(&mut self) -> Result<(), AppError> {
        if let Some((file, id, raw)) = &mut self.previous {
            let mut held = (
                file.try_clone().map_err(|e| AppError::Io(e.to_string()))?,
                *id,
            );
            require_exact_held(&self.path, &mut held, raw)
        } else if observe(&self.path)? == Presence::Absent {
            Ok(())
        } else {
            Err(refused())
        }
    }
    fn plain(&mut self, key: &[u8; 32]) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        self.exact()?;
        self.previous
            .as_ref()
            .map(|(_, _, raw)| Ok(Zeroizing::new(unseal(key, &unframe(raw)?)?)))
            .transpose()
    }
    /// Only a stable missing or unauthentic media bank can be treated as lost.
    /// Capacity, path-identity and I/O errors still propagate to the caller.
    fn bank_plain(&mut self, key: &[u8; 32]) -> Result<Option<Zeroizing<Vec<u8>>>, AppError> {
        self.exact()?;
        Ok(self.previous.as_ref().and_then(|(_, _, raw)| {
            let sealed = unframe(raw).ok()?;
            unseal(key, &sealed).ok().map(Zeroizing::new)
        }))
    }
    fn write(
        &mut self,
        key: &[u8; 32],
        bytes: &[u8],
        rng: &mut impl CryptoRngCore,
        require: &mut impl FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let raw = frame(&seal(key, bytes, rng)?);
        let path = self.path.clone();
        require()?;
        atomic_write_checked(
            &path,
            &raw,
            |_, _| {},
            |_| {
                self.exact()?;
                require()
            },
            sync_directory,
        )?;
        Ok(())
    }
}

impl ServerStore {
    pub(super) fn run_profile<R: CryptoRngCore>(
        &self,
        b: &WikiBinding,
        mut require: impl FnMut() -> Result<(), AppError>,
        request: WikiRequest<'_>,
        rng: &mut R,
        issue: impl FnOnce(
            Option<&mut EncryptedDoc>,
            WorkspaceEdit<'_>,
            &mut R,
        ) -> Result<catcoms_sync::workspace_wiki::WikiSaveResult, AppError>,
    ) -> Result<NativeWikiReply, AppError> {
        let pool = &self
            .governance_layout_policy
            .as_ref()
            .ok_or_else(refused)?
            .current
            .archive
            .pending
            .pool;
        let payment =
            pool.try_reserve_classified(8 * 1024 * 1024, || AppError::ChatV2RegistryBusy)?;
        let _lease = self._session.retain_for_physical_work();
        let _write = self
            .workspace_wiki_writer
            .try_lock()
            .map_err(|_| AppError::ChatV2RegistryBusy)?;
        require()?;
        if b.members.is_empty()
            || b.members.len() > SLOTS
            || b.profile_subject(&b.admission).is_none()
        {
            return Err(refused());
        }
        let (path, key) = self.wiki_record(b)?;
        let mut index = Record::open(path.clone(), INDEX_BYTES, false)?;
        let mut directory: Directory = match index.plain(&key)? {
            Some(data) => serde_json::from_slice(&data).map_err(|_| refused())?,
            None => Vec::new(),
        };
        if directory.len() > SLOTS
            || directory
                .iter()
                .flatten()
                .map(|e| &e.admission)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != directory.iter().flatten().count()
        {
            return Err(refused());
        }
        // A later admission of the same device starts with its own slot.
        for slot in &mut directory {
            if slot
                .as_ref()
                .is_some_and(|e| b.profile_subject(&e.admission).is_none())
            {
                *slot = None;
            }
        }
        let slot_for = |slot: usize,
                        bank: bool|
         -> Result<(Record, Zeroizing<[u8; 32]>), AppError> {
            let slot_key =
                Zeroizing::new(*blake3::keyed_hash(&key, &[slot as u8, u8::from(bank)]).as_bytes());
            let record = Record::open(
                path.with_extension(format!("slot-{slot}-{}", u8::from(bank))),
                MAX_RECORD + 256,
                true,
            )?;
            Ok((record, slot_key))
        };
        let read = |id: &[u8; 32]| -> Result<Option<(usize, ProfileRevision)>, AppError> {
            let Some((slot, entry)) = directory
                .iter()
                .enumerate()
                .find_map(|(i, s)| s.as_ref().filter(|e| &e.admission == id).map(|e| (i, e)))
            else {
                return Ok(None);
            };
            let (mut file, k) = slot_for(slot, entry.bank)?;
            let Some(plain) = file.bank_plain(&k)? else {
                tracing::debug!(slot, "profile media bank is unavailable");
                return Ok(None);
            };
            let rev = ProfileRevision::verify(
                &b.group,
                &b.profile,
                SignedOp::decode(&plain).map_err(|_| refused())?,
            )
            .map_err(|_| refused())?;
            if rev.order().1 != entry.digest
                || (entry.sequence != 0 && rev.sequence != entry.sequence)
                || rev.admission != *id
                || b.profile_subject(id).map(|x| x.as_slice())
                    != Some(&rev.original().author_pubkey)
            {
                return Err(refused());
            }
            Ok(Some((slot, rev)))
        };
        let mut json = String::from("null");
        let mut network = None;
        let mut persist = None;
        let mut profile_slot = None;
        let mut received_change = false;
        let reply_json = |r: &ProfileRevision| {
            serde_json::json!({
            "admission":hex::encode(r.admission), "signer":hex::encode(&r.original().author_pubkey),
            "identity":hex::encode(r.original().author_device.as_bytes()), "version":hex::encode(r.order().1), "profile":r.content
        }).to_string()
        };
        match request.action {
            NativeWikiAction::Profiles => {
                json = serde_json::to_string(
                    &directory
                        .iter()
                        .flatten()
                        .map(|e| (hex::encode(e.admission), hex::encode(e.digest)))
                        .collect::<std::collections::BTreeMap<_, _>>(),
                )
                .map_err(|_| refused())?;
            }
            NativeWikiAction::Profile(id) => {
                if b.profile_subject(&id).is_none() {
                    return Err(refused());
                }
                if let Some((_, rev)) = read(&id)? {
                    json = reply_json(&rev);
                }
            }
            NativeWikiAction::SetProfile(content) => {
                let old = read(&b.admission)?;
                if let Some((slot, rev)) = old.as_ref().filter(|(_, r)| &r.content == content) {
                    sync_directory(&self.dir)
                        .map_err(|e| AppError::CommittedButNotDurable(e.to_string()))?;
                    // The index rename may have succeeded before the previous call failed.
                    // Wake the original physical slot after settlement without re-signing it.
                    profile_slot = Some(*slot as u8);
                    json = reply_json(rev);
                } else {
                    // A solo author can save again after losing their one media bank.
                    // Never reset a known admission's revision or trust a renderer counter.
                    let last = match old {
                        Some((_, rev)) => rev.sequence,
                        None => match directory
                            .iter()
                            .flatten()
                            .find(|e| e.admission == b.admission)
                        {
                            None => 0,
                            Some(entry) if entry.sequence != 0 => entry.sequence,
                            Some(_) => return Err(refused()),
                        },
                    };
                    let seq = last.checked_add(1).ok_or_else(refused)?;
                    let mut out = OnceLock::new();
                    issue(
                        None,
                        WorkspaceEdit::Profile(ProfileTurn::Sign(b.admission, seq, content, &out)),
                        rng,
                    )?;
                    let rev = out.take().ok_or_else(refused)?;
                    json = reply_json(&rev);
                    persist = Some(rev);
                }
            }
            NativeWikiAction::ReceiveDocument(WorkspaceDocument::Profiles, _, wire) => {
                let mut out = OnceLock::new();
                issue(
                    None,
                    WorkspaceEdit::Profile(ProfileTurn::Open(wire, &out)),
                    rng,
                )?;
                let rev = out.take().ok_or_else(refused)?;
                if b.profile_subject(&rev.admission).map(|x| x.as_slice())
                    != Some(&rev.original().author_pubkey)
                {
                    return Err(refused());
                }
                let changed = match read(&rev.admission) {
                    Ok(Some((_, old))) => old.order() < rev.order(),
                    Ok(None) => directory
                        .iter()
                        .flatten()
                        .find(|e| e.admission == rev.admission)
                        .is_none_or(|e| e.accepts_repair(rev.order())),
                    Err(error) => return Err(error),
                };
                if changed {
                    persist = Some(rev);
                    received_change = true;
                }
                json = changed.to_string();
            }
            NativeWikiAction::ExportFounderDocument(WorkspaceDocument::Profiles, _, cursor) => {
                // Stable physical slots let a sender publish one replaced profile.
                // Holes are skipped on full catch-up and never expose a departed record.
                let record = export_slot(&directory, cursor, read).map(|(_, rev)| rev);
                network = issue(
                    None,
                    WorkspaceEdit::Profile(ProfileTurn::Export(record.as_ref(), directory.len())),
                    rng,
                )?
                .network;
            }
            _ => return Err(refused()),
        }
        if let Some(rev) = persist {
            let existing = directory
                .iter()
                .position(|s| s.as_ref().is_some_and(|e| e.admission == rev.admission));
            let slot = existing
                .or_else(|| directory.iter().position(Option::is_none))
                .unwrap_or(directory.len());
            if slot >= SLOTS {
                return Err(refused());
            }
            profile_slot = Some(slot as u8);
            let bank = !directory
                .get(slot)
                .and_then(Option::as_ref)
                .is_some_and(|e| e.bank);
            let (mut record, k) = slot_for(slot, bank)?;
            record.write(&k, &rev.original().encode(), rng, &mut require)?;
            let entry = Some(Entry {
                admission: rev.admission,
                digest: rev.order().1,
                sequence: rev.sequence,
                bank,
            });
            if slot == directory.len() {
                directory.push(entry)
            } else {
                directory[slot] = entry
            }
            index.write(
                &key,
                &serde_json::to_vec(&directory).map_err(|_| refused())?,
                rng,
                &mut require,
            )?;
        }
        require()?;
        Ok(NativeWikiReply {
            profile_slot,
            received_change,
            network,
            json,
            read: None,
            membership: None,
            caller: request.caller.clone(),
            mount: self.chat_mount.observer(),
            _payment: payment,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_bank_does_not_hide_the_next_profile_or_allow_rollback() {
        let entry = |n| Entry {
            admission: [n; 32],
            digest: [n; 32],
            sequence: 5,
            bank: true,
        };
        let directory = vec![Some(entry(1)), Some(entry(2))];
        let read = |id: &[u8; 32]| {
            if id[0] == 1 {
                Err(refused())
            } else {
                Ok(Some(id[0]))
            }
        };
        assert_eq!(export_slot(&directory, 0, read), None);
        assert_eq!(export_slot(&directory, 1, read), Some(2));
        let current = entry(1);
        assert!(!current.accepts_repair((4, [9; 32])));
        assert!(!current.accepts_repair((5, [0; 32])));
        assert!(current.accepts_repair((5, [1; 32])));
        assert!(current.accepts_repair((6, [0; 32])));
        let legacy = Entry {
            sequence: 0,
            ..current
        };
        assert!(legacy.accepts_repair((5, [1; 32])));
        assert!(!legacy.accepts_repair((6, [2; 32])));
    }
}
