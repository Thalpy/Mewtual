//! A small sealed directory maps current admissions to at most 64 physical
//! slots. Each slot contains only its latest independently signed profile.
//! Write to the inactive bank, then atomically switch the directory entry. A
//! crash leaves either the previous complete revision or the new complete one.
use super::*;
use crate::store::critical_namespaces::read_pool::CatalogReadReservation;
use catcoms_replication::{
    member_profile::{ProfileRevision, MAX_RECORD},
    SignedOp,
};
use catcoms_storage::kept::SessionId;
use catcoms_sync::workspace_wiki::{profiles::ProfileTurn, WorkspaceEdit};
use std::{
    collections::BTreeMap,
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, Weak},
};

const SLOTS: usize = catcoms_replication::chat::owner_profile::MAX_CURRENT_MEMBERS as usize;
const _: () = assert!(SLOTS <= u64::BITS as usize); // desktop change notification uses a slot bitset
const INDEX_BYTES: usize = 32 * 1024;
const PROFILE_READ_BYTES: usize = 8 * 1024 * 1024;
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
type RevisionOrder = (u64, [u8; 32]);

/// One unsettled receive per current admission. The weak mount identity
/// scopes the evidence without keeping the vault or an old carrier alive.
#[derive(Default)]
pub(super) struct PendingReceives {
    scope: Option<(Weak<()>, [u8; 32])>,
    orders: BTreeMap<[u8; 32], RevisionOrder>,
}

impl PendingReceives {
    fn retain_current(&mut self, mount: &Arc<()>, id: [u8; 32], directory: &Directory) {
        let mount = Arc::downgrade(mount);
        if !self
            .scope
            .as_ref()
            .is_some_and(|(original, binding)| original.ptr_eq(&mount) && *binding == id)
        {
            self.orders.clear();
            self.scope = Some((mount, id));
        }
        // Only the authenticated index after roster pruning counts. A slot
        // reused by another admission cannot inherit the previous notice.
        self.orders.retain(|admission, order| {
            directory.iter().flatten().any(|entry| {
                entry.admission == *admission && (entry.sequence, entry.digest) == *order
            })
        });
    }
}

impl Entry {
    fn accepts_repair(&self, incoming: RevisionOrder) -> bool {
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
        sync_parent: impl FnOnce(&Path) -> io::Result<()>,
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
            sync_parent,
        )?;
        Ok(())
    }
}

impl ServerStore {
    pub(super) fn run_profile<R: CryptoRngCore>(
        &self,
        b: &WikiBinding,
        require: impl FnMut() -> Result<(), AppError>,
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
            pool.try_reserve_classified(PROFILE_READ_BYTES, || AppError::ChatV2RegistryBusy)?;
        self.run_profile_with_sync(b, require, request, rng, issue, (payment, sync_directory))
    }

    fn run_profile_with_sync<R: CryptoRngCore>(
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
        (payment, mut sync_index_parent): (
            CatalogReadReservation,
            impl FnMut(&Path) -> io::Result<()>,
        ),
    ) -> Result<NativeWikiReply, AppError> {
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
        let mut pending = None;
        let mut settled = None;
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
            NativeWikiAction::ReceiveDocument(WorkspaceDocument::Profiles, journal, wire) => {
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
                let order = rev.order();
                let current = read(&rev.admission)?;
                // The physical writer serializes this map's index observations and
                // replacements. A misplaced shared journal cannot block another store.
                let mut notices = journal
                    .notices
                    .0
                    .profiles
                    .try_lock()
                    .map_err(|_| AppError::ChatV2RegistryBusy)?;
                notices.retain_current(&self.registry_mount(), b.id, &directory);
                let changed = match current {
                    Some((slot, old))
                        if old.order() == order
                            && notices.orders.get(&rev.admission) == Some(&order) =>
                    {
                        // Retry only the index's unsettled directory flush. The
                        // identical signed revision and its media are already selected.
                        require()?;
                        index.exact()?;
                        sync_index_parent(&self.dir)
                            .map_err(|e| AppError::CommittedButNotDurable(e.to_string()))?;
                        index.exact()?;
                        profile_slot = Some(slot as u8);
                        settled = Some(rev.admission);
                        false
                    }
                    Some((_, old)) => old.order() < order,
                    None => directory
                        .iter()
                        .flatten()
                        .find(|e| e.admission == rev.admission)
                        .is_none_or(|e| e.accepts_repair(order)),
                };
                if changed {
                    settled = Some(rev.admission);
                    persist = Some(rev);
                }
                received_change = settled.is_some();
                json = received_change.to_string();
                pending = Some(notices);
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
            record.write(
                &k,
                &rev.original().encode(),
                rng,
                &mut require,
                sync_directory,
            )?;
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
            let written = index.write(
                &key,
                &serde_json::to_vec(&directory).map_err(|_| refused())?,
                rng,
                &mut require,
                sync_index_parent,
            );
            // Only this rename selects the new profile. A bank failure above
            // leaves both the old index and its outstanding notice intact.
            if matches!(written, Err(AppError::CommittedButNotDurable(_))) {
                if let Some(notices) = &mut pending {
                    notices.orders.insert(rev.admission, rev.order());
                }
            }
            written?;
        }
        require()?;
        if let (Some(notices), Some(admission)) = (&mut pending, settled) {
            notices.orders.remove(&admission);
        }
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
    use catcoms_mls::MlsDevice;
    use catcoms_replication::member_profile::ProfileContent;
    use catcoms_rt::RequestCancellation;
    use catcoms_sync::workspace_wiki::WikiSaveResult;
    use rand_chacha::{rand_core::SeedableRng, ChaCha20Rng};

    #[test]
    fn uncertain_received_profile_index_recovers_one_publication_after_flush() {
        let dir = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(38);
        let pool = crate::store::CriticalCatalogReadPool::new(PROFILE_READ_BYTES).unwrap();
        let store = ServerStore::open_with_catalog_read_pool(
            dir.path(),
            b"profile index flush test",
            &mut rng,
            pool.clone(),
        )
        .unwrap();
        let device = MlsDevice::generate().unwrap();
        let signer = device.public_key_bytes().try_into().unwrap();
        let binding = WikiBinding::new(b"profile recovery group", &[1; 32], &[2; 32], &signer)
            .unwrap()
            .for_document(WorkspaceDocument::Profiles);
        let profile = ProfileContent {
            name: "First profile".into(),
            color: "#113355".into(),
            font: "system".into(),
            effect: String::new(),
            description: String::new(),
            bubble: String::new(),
            avatar: String::new(),
            banner: String::new(),
        };
        let sign = |sequence, content| {
            ProfileRevision::sign(
                &binding.group,
                &binding.profile,
                binding.admission,
                sequence,
                &content,
                &device,
            )
            .unwrap()
        };
        let first = sign(1, profile.clone());
        let latest = sign(
            2,
            ProfileContent {
                name: "New profile".into(),
                ..profile
            },
        );
        let first_wire = first.original().encode();
        let latest_wire = latest.original().encode();
        let (index, _) = store.wiki_record(&binding).unwrap();
        let (_stop, caller) = tokio::sync::watch::channel(false);
        let caller = RequestCancellation::new(caller, None);
        let notices = NativeWorkspaceNotices::default();
        let original = NativeWorkspaceJournal::with_notices(notices.clone());
        let replay = NativeWorkspaceJournal::with_notices(notices);
        let mut run = |action, flush: &mut dyn FnMut(&Path) -> io::Result<()>| {
            store.run_profile_with_sync(
                &binding,
                || Ok(()),
                WikiRequest {
                    action,
                    now: 0,
                    caller: &caller,
                },
                &mut rng,
                |_, turn, _| {
                    // Supply a verified signed original at the storage port's MLS boundary.
                    let WorkspaceEdit::Profile(ProfileTurn::Open(wire, output)) = turn else {
                        panic!("unexpected signing or export during receive recovery");
                    };
                    output
                        .set(
                            ProfileRevision::verify(
                                &binding.group,
                                &binding.profile,
                                SignedOp::decode(wire).unwrap(),
                            )
                            .unwrap(),
                        )
                        .unwrap();
                    Ok(WikiSaveResult {
                        body_target: None,
                        network: None,
                        proposed: false,
                        changed: false,
                    })
                },
                (pool.try_reserve(PROFILE_READ_BYTES).unwrap(), flush),
            )
        };
        let receive = |journal, wire| {
            NativeWikiAction::ReceiveDocument(WorkspaceDocument::Profiles, journal, wire)
        };
        let first_change = run(receive(&original, &first_wire), &mut sync_directory)
            .unwrap()
            .into_received_change()
            .unwrap();
        let first_slot = first_change
            .with_publication(std::convert::identity)
            .unwrap();
        let earlier = std::fs::read(&index).unwrap();
        let mut visible = Vec::new();
        assert!(matches!(
            run(receive(&original, &latest_wire), &mut |path| {
                assert_eq!(Some(path), index.parent());
                // The media bank write has already synced. This is the real index
                // replacement's flush callback, and the selected bytes are visible.
                visible = std::fs::read(&index).unwrap();
                assert_ne!(visible, earlier);
                Err(io::Error::other("interrupted after the index rename"))
            }),
            Err(AppError::CommittedButNotDurable(_))
        ));
        let mut no_flush = |_: &Path| panic!("an ordinary duplicate or read must not sync");
        let read = run(NativeWikiAction::Profile(binding.admission), &mut no_flush).unwrap();
        let read = read
            .with_publication(|json| serde_json::from_str::<serde_json::Value>(&json).unwrap())
            .unwrap();
        assert_eq!(read["version"], hex::encode(latest.order().1));
        assert_eq!(read["profile"]["name"], "New profile");
        assert!(run(receive(&replay, &first_wire), &mut no_flush)
            .unwrap()
            .into_received_change()
            .is_none());
        let mut flushes = 0;
        assert!(matches!(
            run(receive(&replay, &latest_wire), &mut |_| {
                flushes += 1;
                assert_eq!(std::fs::read(&index).unwrap(), visible);
                Err(io::Error::other("still unavailable"))
            }),
            Err(AppError::CommittedButNotDurable(_))
        ));
        let recovered = run(receive(&replay, &latest_wire), &mut |path| {
            flushes += 1;
            sync_directory(path)
        })
        .unwrap()
        .into_received_change()
        .unwrap();
        assert_eq!(flushes, 2);
        assert_eq!(first_slot, Some(0));
        assert_eq!(
            recovered.with_publication(std::convert::identity),
            Ok(first_slot)
        );
        assert_eq!(std::fs::read(&index).unwrap(), visible);
        assert!(run(receive(&replay, &latest_wire), &mut no_flush)
            .unwrap()
            .into_received_change()
            .is_none());
    }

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
