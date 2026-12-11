//! Authenticate the original author independently of the peer that supplied
//! the packet. A member can relay a verified original after its author closes.
use super::*;
use catcoms_replication::{
    chat::{owner_header::OwnerBodyId, owner_state::transition::ReplayMath},
    SealedOp, SignedOp, VerifiedFounderWorkspace, VerifiedMemberFile, WorkspaceDocument,
};
pub enum WorkspaceOriginal {
    Founder(VerifiedFounderWorkspace),
    File(VerifiedMemberFile),
    Wiki(catcoms_replication::MemberWikiSave),
    Event(catcoms_replication::MemberCalendarEdit),
    Reaction(catcoms_replication::MemberReaction, [u8; 32]),
    Post(catcoms_replication::MemberPost, [u8; 32]),
    Witness(catcoms_replication::WitnessedWorkspaceEdit),
    NewWitness(
        catcoms_replication::WitnessedWorkspaceEdit,
        Option<Box<catcoms_replication::WikiReviewClock>>,
    ),
    Clock(catcoms_replication::WikiReviewClock),
}
catcoms_rt::redacted_debug! {WorkspaceOriginal;}
impl WorkspaceOriginal {
    pub fn kind(&self) -> WorkspaceDocument {
        match self {
            Self::Founder(v) => v.kind(),
            Self::Wiki(_) | Self::Clock(_) => WorkspaceDocument::Wiki,
            Self::File(_) => WorkspaceDocument::Files,
            Self::Event(_) => WorkspaceDocument::Calendar,
            Self::Reaction(..) | Self::Post(..) => WorkspaceDocument::Announcements,
            Self::Witness(w) | Self::NewWitness(w, _) => w.kind(),
        }
    }
    pub fn hash(&self) -> [u8; 32] {
        match self {
            Self::Founder(v) => v.hash(),
            Self::Wiki(v) => v.hash(),
            Self::File(v) => v.hash(),
            Self::Event(v) => v.hash(),
            Self::Reaction(v, _) => v.hash(),
            Self::Post(v, _) => v.hash(),
            Self::Witness(v) | Self::NewWitness(v, _) => v.hash(),
            Self::Clock(c) => c.hash(),
        }
    }
    pub fn file_size(&self) -> Option<u64> {
        match self {
            Self::File(v) => Some(v.total_size()),
            Self::NewWitness(v, _) => v.file_size(),
            _ => None,
        }
    }
    pub fn apply(self, replica: &mut EncryptedDoc) -> Result<bool, catcoms_replication::ReplError> {
        match self {
            Self::Founder(v) => v.apply(replica),
            Self::Wiki(v) => v.apply(replica),
            Self::File(v) => v.apply(replica),
            Self::Event(v) => v.apply(replica),
            Self::Reaction(v, founder) => v.apply(replica, &founder),
            Self::Post(v, founder) => v.apply(replica, &founder),
            Self::Witness(v) => v.apply(replica, false),
            Self::NewWitness(v, clock) => {
                let changed = v.apply(replica, true)?;
                if let Some(clock) = clock {
                    if changed {
                        clock.apply(replica)?;
                    }
                }
                Ok(changed)
            }
            Self::Clock(clock) => clock.apply(replica),
        }
    }
    pub(super) fn verify(
        kind: WorkspaceDocument,
        op: SignedOp,
        device: &MlsDevice,
        group: &ServerGroup,
        profile: &[u8; 32],
        replay: Option<&ReplayMath>,
    ) -> Result<Option<Self>, SyncError> {
        if op.doc_type != kind.doc_type() || op.doc_id != 0 {
            return Err(SyncError::Malformed);
        }
        let local = device.public_key_bytes();
        let founder = if let Some(current) = replay {
            if current.profile().id().as_bytes() != profile
                || current.profile().spec().group != group.group_id_ref()
                || current.mls_epoch_data() != group.epoch()
            {
                return Err(SyncError::JoinRejected);
            }
            &current.profile().spec().founder
        } else {
            local
                .as_slice()
                .try_into()
                .map_err(|_| SyncError::Malformed)?
        };
        if op.author_pubkey.as_slice() == founder {
            if catcoms_replication::WikiReviewClock::recognize(&op) {
                return Ok(Some(Self::Clock(
                    catcoms_replication::WikiReviewClock::verify(
                        op,
                        group.group_id_ref(),
                        profile,
                        founder,
                    )?,
                )));
            }
            if catcoms_replication::WitnessedWorkspaceEdit::recognize(&op) {
                return Ok(Some(Self::Witness(
                    catcoms_replication::WitnessedWorkspaceEdit::verify(
                        op,
                        group.group_id_ref(),
                        profile,
                        founder,
                    )?,
                )));
            }
            return Ok(Some(Self::Founder(VerifiedFounderWorkspace::verify(
                kind,
                op,
                group.group_id_ref(),
                founder,
                profile,
            )?)));
        }
        // Older preview builds stored local member operations without semantic
        // proofs. They remain local and never borrow another member's authority.
        let Some(current) = replay else {
            return Ok(None);
        };
        let author = op.author_device;
        if group.member_signature_key(&author).as_deref() != Some(op.author_pubkey.as_slice()) {
            return Ok(None);
        }
        let (contribution, admission, signer) = match kind {
            WorkspaceDocument::Files => {
                let Ok(add) = VerifiedMemberFile::verify(op, group.group_id_ref(), profile) else {
                    return Ok(None);
                };
                let admission = add.admission();
                let signer = add.signer().to_vec();
                (Self::File(add), admission, signer)
            }
            WorkspaceDocument::Wiki => {
                let Ok(save) =
                    catcoms_replication::MemberWikiSave::inspect(op, group.group_id_ref(), profile)
                else {
                    return Ok(None);
                };
                let admission = save.admission();
                let signer = save.signer().to_vec();
                (Self::Wiki(save), admission, signer)
            }
            WorkspaceDocument::Profiles => return Err(SyncError::Malformed),
            WorkspaceDocument::Calendar => {
                let Ok(edit) = catcoms_replication::MemberCalendarEdit::inspect(
                    op,
                    group.group_id_ref(),
                    profile,
                ) else {
                    return Ok(None);
                };
                let admission = edit.admission();
                let signer = edit.signer().to_vec();
                (Self::Event(edit), admission, signer)
            }
            WorkspaceDocument::Announcements
                if catcoms_replication::MemberPost::recognizes(&op) =>
            {
                let post =
                    catcoms_replication::MemberPost::inspect(op, group.group_id_ref(), profile)?;
                let admission = post.admission();
                let signer = post.signer().to_vec();
                (Self::Post(post, *founder), admission, signer)
            }
            WorkspaceDocument::Announcements => {
                let Ok(reaction) =
                    catcoms_replication::MemberReaction::inspect(op, group.group_id_ref(), profile)
                else {
                    return Ok(None);
                };
                let admission = reaction.admission();
                let signer = reaction.signer().to_vec();
                (Self::Reaction(reaction, *founder), admission, signer)
            }
        };
        if current
            .slot(OwnerBodyId::from_bytes(admission))
            .is_none_or(|slot| slot.image.subject.as_slice() != signer)
        {
            return Ok(None);
        }
        Ok(Some(contribution))
    }
    pub(super) fn seal(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        Ok(match self {
            Self::Founder(v) => v.seal(group, device, rng)?,
            Self::File(v) => v.seal(group, device, rng)?,
            Self::Event(v) => v.seal(group, device, rng)?,
            Self::Reaction(v, _) => v.seal(group, device, rng)?,
            Self::Post(v, _) => v.seal(group, device, rng)?,
            Self::Wiki(v) => v.seal(group, device, rng)?,
            Self::Witness(v) | Self::NewWitness(v, _) => v.seal(group, device, rng)?,
            Self::Clock(clock) => clock.seal(group, device, rng)?,
        })
    }
    pub(super) fn open(
        wire: &[u8],
        now: u64,
        kind: WorkspaceDocument,
        device: &MlsDevice,
        group: &ServerGroup,
        profile: &[u8; 32],
        replay: &ReplayMath,
    ) -> Result<Self, SyncError> {
        if wire.len() > catcoms_storage::pad::OP_PAD_CEILING + 1024 {
            return Err(SyncError::Malformed);
        }
        let sealed = SealedOp::decode(wire)?;
        if sealed.epoch != group.epoch() || sealed.doc_id != 0 || sealed.doc_type != kind.doc_type()
        {
            return Err(SyncError::JoinRejected);
        }
        let key = zeroize::Zeroizing::new(group.channel_secret(device, sealed.doc_type, 0)?);
        let verified = Self::verify(
            kind,
            sealed.open(&key)?,
            device,
            group,
            profile,
            Some(replay),
        )?
        .ok_or(SyncError::JoinRejected)?;
        if let Self::File(add) = &verified {
            // Expiry is listing metadata. A new ordinary upload
            // cannot force indefinite circulation by lying about its deadline.
            if add.expires_ms() > now.saturating_add(MEMBER_FILE_LIFETIME_MS + 5 * 60 * 1000) {
                return Err(SyncError::JoinRejected);
            }
        }
        match verified {
            Self::File(add)
                if device.public_key_bytes().as_slice() == replay.profile().spec().founder =>
            {
                Ok(Self::NewWitness(
                    catcoms_replication::WitnessedWorkspaceEdit::certify(
                        catcoms_replication::AuthenticatedEdit::File(add),
                        device,
                    )?,
                    None,
                ))
            }
            Self::Wiki(save)
                if device.public_key_bytes().as_slice() == replay.profile().spec().founder =>
            {
                let clock = catcoms_replication::WikiReviewClock::issue(
                    &save,
                    group.group_id_ref(),
                    profile,
                    device,
                    now,
                )?;
                Ok(Self::NewWitness(
                    catcoms_replication::WitnessedWorkspaceEdit::certify(
                        catcoms_replication::AuthenticatedEdit::Wiki(save),
                        device,
                    )?,
                    clock.map(Box::new),
                ))
            }
            Self::Event(edit)
                if device.public_key_bytes().as_slice() == replay.profile().spec().founder =>
            {
                Ok(Self::NewWitness(
                    catcoms_replication::WitnessedWorkspaceEdit::certify(
                        catcoms_replication::AuthenticatedEdit::Event(edit),
                        device,
                    )?,
                    None,
                ))
            }
            Self::Post(post, founder) if device.public_key_bytes().as_slice() == founder => {
                Ok(Self::NewWitness(
                    catcoms_replication::WitnessedWorkspaceEdit::certify(
                        catcoms_replication::AuthenticatedEdit::Post(post),
                        device,
                    )?,
                    None,
                ))
            }
            Self::Reaction(reaction, founder)
                if device.public_key_bytes().as_slice() == founder =>
            {
                Ok(Self::NewWitness(
                    catcoms_replication::WitnessedWorkspaceEdit::certify(
                        catcoms_replication::AuthenticatedEdit::Reaction(reaction),
                        device,
                    )?,
                    None,
                ))
            }
            another => Ok(another),
        }
    }
}
pub const MEMBER_FILE_LIFETIME_MS: u64 = 30 * 24 * 60 * 60 * 1000;
