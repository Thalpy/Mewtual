//! The continuing or terminal transcript proved by an already replayed
//! joined member. This reading cannot admit a new governance write.
use super::*;
use crate::store::critical_namespaces::review_receive_namespace::bootstrap::linked::ChainCut;
use std::io::{Read, Seek, SeekFrom};

// The retained census keeps fixed file handles, paths and bounded digests.
// Only a single record is read into an authenticated scratch buffer.
const CENSUS_FEE: usize = MAX_EPOCH as usize
    * (4 * (governance::MAX_BASE_PATH + 256)
        + 3 * std::mem::size_of::<HeldLinkedRole>()
        + 4 * std::mem::size_of::<PathBuf>())
    + 16 * 1024;

#[derive(Clone, Copy)]
pub(in crate::store::persistence::governance_layout::joined) enum LinkedMemberCut {
    Terminal(catcoms_sync::SelectedRejoinRemoval),
    Continuing(u64),
}

impl MemberAdds {
    /// Commit only to the exact selected path. Older replay tolerates some
    /// outcomes without selectors and a first header with no outcome.
    /// Neither incomplete path can authorize this migration.
    pub(in crate::store::persistence::governance_layout::joined) fn linked_review_cut(
        &self,
        store: &ServerStore,
        context: V2PendingJoinContextData,
        birth_epoch: u64,
        kind: LinkedMemberCut,
    ) -> Result<ChainCut, AppError> {
        let selected_epoch = match kind {
            LinkedMemberCut::Terminal(removed) => {
                self.require_recovered_removal(store, context, removed)?;
                removed.2
            }
            LinkedMemberCut::Continuing(epoch) => {
                self.require_current()?;
                epoch
            }
        };
        if self.pending.is_some()
            || self.first.is_some()
            || self.fork.is_some()
            || birth_epoch == 0
            || selected_epoch > MAX_EPOCH
            || selected_epoch.checked_sub(birth_epoch) != Some(self.covered.len() as u64)
        {
            return Err(denied());
        }
        let mut transcript =
            Transcript::new(&context.original_pending, birth_epoch, selected_epoch);
        for epoch in birth_epoch + 1..=MAX_EPOCH {
            let body = path(store, context, epoch)?;
            let selector = selection_path(store, context, epoch)?;
            if epoch <= selected_epoch {
                let index = usize::try_from(epoch - birth_epoch - 1).map_err(|_| denied())?;
                let entry = self.covered.get(index).ok_or_else(denied)?;
                let selection = entry.selection.as_ref().ok_or_else(denied)?;
                if entry.parent.1.checked_add(1) != Some(epoch)
                    || entry.path != body
                    || selection.path != selector
                {
                    return Err(denied());
                }
                let (file, raw) = &entry.file;
                exact_held(&body, file, session_id(file).map_err(io)?, raw)?;
                selection.require_current()?;
                header_witness::require_covered_names(
                    store,
                    context,
                    epoch,
                    entry.witness.as_ref(),
                )?;
                let header = entry
                    .witness
                    .as_ref()
                    .map(HeaderWitness::retained_frame_data)
                    .transpose()?;
                transcript.epoch(
                    epoch,
                    [
                        Some(raw.as_slice()),
                        Some(selection.frame.as_slice()),
                        header,
                    ]
                    .map(|frame| frame.map(RoleDigest::of)),
                );
            } else {
                absent(&body)?;
                absent(&selector)?;
                header_witness::require_covered_names(store, context, epoch, None)?;
                transcript.epoch(epoch, [None; 3]);
            }
        }
        Ok(ChainCut {
            original_pending: context.original_pending,
            birth_epoch,
            selected_epoch,
            transcript: transcript.finish(),
        })
    }
}

struct Transcript(blake3::Hasher);

impl Transcript {
    fn new(original_pending: &[u8; 32], birth_epoch: u64, selected_epoch: u64) -> Self {
        let mut hash =
            blake3::Hasher::new_derive_key("catcoms/chat-v2/linked-review-governing-cut/v1");
        hash.update(original_pending);
        hash.update(&birth_epoch.to_le_bytes());
        hash.update(&selected_epoch.to_le_bytes());
        Self(hash)
    }

    fn epoch(&mut self, epoch: u64, roles: [Option<RoleDigest>; 3]) {
        self.0.update(&epoch.to_le_bytes());
        for leaf in roles {
            self.0.update(&[u8::from(leaf.is_some())]);
            if let Some(frame) = leaf {
                self.0.update(&(frame.len as u64).to_le_bytes());
                self.0.update(&frame.digest);
            }
        }
        // A conflict witness is never allowed at the captured cut.
        self.0.update(&[0]);
    }

    fn finish(self) -> [u8; 32] {
        *self.0.finalize().as_bytes()
    }
}

#[derive(Clone, Copy)]
struct RoleDigest {
    len: usize,
    digest: [u8; 32],
}

impl RoleDigest {
    fn of(raw: &[u8]) -> Self {
        Self {
            len: raw.len(),
            digest: *blake3::hash(raw).as_bytes(),
        }
    }
}

pub(in crate::store::persistence::governance_layout::joined) struct HeldLinkedRole {
    path: PathBuf,
    file: File,
    id: SessionId,
    data: RoleDigest,
}

impl HeldLinkedRole {
    pub(in crate::store::persistence::governance_layout::joined) fn capture(
        path: PathBuf,
        maximum: usize,
    ) -> Result<Option<Self>, AppError> {
        let Some((file, raw)) = read(&path, maximum)? else {
            return Ok(None);
        };
        let id = session_id(&file).map_err(io)?;
        let data = RoleDigest::of(&raw);
        exact_held(&path, &file, id, &raw)?;
        Ok(Some(Self {
            path,
            file,
            id,
            data,
        }))
    }

    pub(in crate::store::persistence::governance_layout::joined) fn fingerprint(
        &self,
    ) -> (usize, [u8; 32]) {
        (self.data.len, self.data.digest)
    }

    pub(in crate::store::persistence::governance_layout::joined) fn require(
        &self,
    ) -> Result<(), AppError> {
        held(&self.path, &self.file, self.id)?;
        let mut file = &self.file;
        file.seek(SeekFrom::Start(0)).map_err(io)?;
        let mut buffer = [0; 8192];
        let mut digest = blake3::Hasher::new();
        let mut bytes = self.data.len;
        while bytes != 0 {
            let page = bytes.min(buffer.len());
            file.read_exact(&mut buffer[..page]).map_err(io)?;
            digest.update(&buffer[..page]);
            bytes -= page;
        }
        if file.read(&mut buffer[..1]).map_err(io)? != 0
            || digest.finalize().as_bytes() != &self.data.digest
        {
            return Err(denied());
        }
        held(&self.path, &self.file, self.id)
    }
}

/// Reprove a previously admitted exact chain while the shared catalog
/// claim exists. This file-only census gives no MLS or membership authority.
pub(in crate::store::persistence::governance_layout::joined) struct LinkedMembershipInventory {
    present: Vec<HeldLinkedRole>,
    absent: Vec<PathBuf>,
    _fee: CatalogReadReservation,
}

impl LinkedMembershipInventory {
    pub(in crate::store::persistence::governance_layout::joined) fn capture(
        store: &ServerStore,
        cut: ChainCut,
    ) -> Result<Self, AppError> {
        if cut.birth_epoch == 0
            || cut.birth_epoch > cut.selected_epoch
            || cut.selected_epoch > MAX_EPOCH
        {
            return Err(denied());
        }
        let pool = &store
            .governance_layout_policy
            .as_ref()
            .ok_or_else(denied)?
            .current
            .archive
            .pending
            .pool;
        let fee = pool.try_reserve(CENSUS_FEE)?;
        let _scratch = reserve(store)?;
        let role_count = (MAX_EPOCH - cut.birth_epoch) as usize;
        let mut claim = Self {
            present: Vec::with_capacity(3 * role_count),
            absent: Vec::with_capacity(4 * role_count),
            _fee: fee,
        };
        let mut transcript =
            Transcript::new(&cut.original_pending, cut.birth_epoch, cut.selected_epoch);
        for epoch in cut.birth_epoch + 1..=MAX_EPOCH {
            claim.require_absence(header_witness::record_path_for(
                store,
                &cut.original_pending,
                epoch,
                true,
            )?)?;
            let paths = [
                (
                    path_for(store, &cut.original_pending, epoch)?,
                    codec::MEMBER_ADD_FRAME,
                ),
                (
                    selection_path_for(store, &cut.original_pending, epoch)?,
                    codec::MEMBER_SELECTION_FRAME,
                ),
                (
                    header_witness::record_path_for(store, &cut.original_pending, epoch, false)?,
                    codec::MEMBER_HEADER_FRAME,
                ),
            ];
            let mut roles = [None; 3];
            for (ordinal, (path, maximum)) in paths.into_iter().enumerate() {
                if epoch <= cut.selected_epoch {
                    if let Some(role) = HeldLinkedRole::capture(path.clone(), maximum)? {
                        roles[ordinal] = Some(role.data);
                        claim.present.push(role);
                        continue;
                    }
                    if ordinal < 2 {
                        return Err(denied());
                    }
                }
                claim.require_absence(path)?;
            }
            transcript.epoch(epoch, roles);
        }
        if transcript.finish() != cut.transcript {
            return Err(denied());
        }
        claim.require()?;
        Ok(claim)
    }

    fn require_absence(&mut self, path: PathBuf) -> Result<(), AppError> {
        absent(&path)?;
        self.absent.push(path);
        Ok(())
    }

    pub(in crate::store::persistence::governance_layout::joined) fn require(
        &self,
    ) -> Result<(), AppError> {
        for original in &self.present {
            original.require()?;
        }
        for path in &self.absent {
            absent(path)?;
        }
        Ok(())
    }
}
