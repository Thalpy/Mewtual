//! Server profile turns use the selected membership's signing and epoch-key cut.
//! The signed original remains independently verifiable after a different peer relays it.
use super::*;
use catcoms_replication::{
    member_profile::{ProfileContent, ProfileRevision, DOCUMENT},
    SealedOp,
};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum ProfileTurn<'a> {
    Sign(
        [u8; 32],
        u64,
        &'a ProfileContent,
        &'a OnceLock<ProfileRevision>,
    ),
    Open(&'a [u8], &'a OnceLock<ProfileRevision>),
    Export(Option<&'a ProfileRevision>, usize),
}
catcoms_rt::redacted_debug! {ProfileTurn<'_>;}
impl ProfileTurn<'_> {
    pub(super) fn run(
        self,
        (device, group, profile): (&MlsDevice, &ServerGroup, &[u8; 32]),
        member: Option<&[u8; 32]>,
        replay: Option<&catcoms_replication::chat::owner_state::transition::ReplayMath>,
        (source, cut, ends): WikiKeyEntry<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<WikiSaveResult, SyncError> {
        if replay.is_some_and(|r| {
            r.profile().id().as_bytes() != profile
                || r.profile().spec().group != group.group_id_ref()
                || r.mls_epoch_data() != group.epoch()
        }) {
            return Err(SyncError::JoinRejected);
        }
        cut.preflight(source, NativeChatKeyPurpose::WorkspaceDocument)
            .map_err(|_| SyncError::JoinRejected)?;
        let mut network = None;
        let authorized = |record: &ProfileRevision| {
            replay.map_or_else(
                || member.is_none() && record.original().author_pubkey == device.public_key_bytes(),
                |r| {
                    r.slot(
                        catcoms_replication::chat::owner_header::OwnerBodyId::from_bytes(
                            record.admission,
                        ),
                    )
                    .is_some_and(|s| s.image.subject.as_slice() == record.original().author_pubkey)
                },
            )
        };
        match self {
            Self::Sign(admission, seq, content, out) => {
                if member.is_some_and(|id| id != &admission)
                    || replay.is_some_and(|r| {
                        r.slot(
                            catcoms_replication::chat::owner_header::OwnerBodyId::from_bytes(
                                admission,
                            ),
                        )
                        .is_none_or(|s| s.image.subject.as_slice() != device.public_key_bytes())
                    })
                {
                    return Err(SyncError::JoinRejected);
                }
                cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                    .map_err(|_| SyncError::JoinRejected)?;
                let rev = ProfileRevision::sign(
                    group.group_id_ref(),
                    profile,
                    admission,
                    seq,
                    content,
                    device,
                )?;
                out.set(rev).map_err(|_| SyncError::Malformed)?;
            }
            Self::Open(wire, out) => {
                if wire.len() > catcoms_rt::MAX_PUBLISH_ONCE_BYTES {
                    return Err(SyncError::Malformed);
                }
                let sealed = SealedOp::decode(wire)?;
                if sealed.doc_type != DocType::Profile
                    || sealed.doc_id != DOCUMENT
                    || sealed.epoch != group.epoch()
                {
                    return Err(SyncError::JoinRejected);
                }
                cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                    .map_err(|_| SyncError::JoinRejected)?;
                let key = zeroize::Zeroizing::new(group.channel_secret(
                    device,
                    DocType::Profile,
                    DOCUMENT,
                )?);
                let rev =
                    ProfileRevision::verify(group.group_id_ref(), profile, sealed.open(&key)?)?;
                if !authorized(&rev) {
                    return Err(SyncError::JoinRejected);
                }
                out.set(rev).map_err(|_| SyncError::Malformed)?;
            }
            Self::Export(record, log_len) => {
                let mut packet = None;
                if let Some(rev) = record {
                    if !authorized(rev) {
                        return Err(SyncError::JoinRejected);
                    }
                    cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
                        .map_err(|_| SyncError::JoinRejected)?;
                    let wire = SealedOp::seal(rev.original(), group, device, rng)?.encode();
                    if wire.len() > catcoms_rt::MAX_PUBLISH_ONCE_BYTES {
                        return Err(SyncError::Malformed);
                    }
                    packet = Some(wire);
                }
                network = Some(FounderWikiPacket {
                    packet,
                    log_len,
                    issuer: source.clone(),
                });
            }
        }
        if cut.is_cancelled() {
            return Err(SyncError::JoinRejected);
        }
        Ok(WikiSaveResult {
            body_target: None,
            network,
            proposed: false,
            changed: false,
        })
    }
}
