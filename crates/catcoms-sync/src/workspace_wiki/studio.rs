//! A finite Studio loan on the original V2 member. Only the original typed epoch
//! implementation can sign. The storage worker never receives a device, signing
//! primitive, exporter key, or a group capable of minting new memberships.
use super::{WikiKeyEntry, WikiSaveResult};
use crate::SyncError;
use catcoms_crypto::DeviceId;
use catcoms_mls::{MlsDevice, ServerGroup};
use catcoms_replication::{
    studio::{StudioEpoch, StudioTarget},
    DomainOp, SealedOp,
};
use catcoms_rt::{CryptoRngCore, NativeChatKeyPurpose, NativeChatPreparedKeyCut};

pub trait StudioOperation: std::fmt::Debug + Sync {
    fn channel(&self) -> [u8; 16];
    fn run(&self, access: &mut StudioAccess<'_>) -> Result<(), SyncError>;
}

/// Public facts for detached verification of an authenticated creative-store record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioMemberContext {
    pub group: Vec<u8>,
    pub actor: DeviceId,
    pub owner: DeviceId,
    pub mls_epoch: u64,
}
pub struct StudioAccess<'a> {
    device: &'a MlsDevice,
    group: &'a ServerGroup,
    channel: [u8; 16],
    cut: &'a NativeChatPreparedKeyCut,
    rng: &'a mut dyn CryptoRngCore,
}
catcoms_rt::redacted_debug! {StudioAccess<'_>;}
impl StudioAccess<'_> {
    /// Storage envelopes consume the same injected RNG as the underlying epoch signer.
    pub fn storage_rng(&mut self) -> &mut dyn CryptoRngCore {
        self.rng
    }
    pub fn group(&self) -> &[u8] {
        self.group.group_id_ref()
    }
    pub fn device_id(&self) -> DeviceId {
        self.device.device_id()
    }
    fn require(&self, target: StudioTarget) -> Result<(), SyncError> {
        if self.cut.is_cancelled() || target.channel() != self.channel {
            Err(SyncError::JoinRejected)
        } else {
            Ok(())
        }
    }
    pub fn member_context(&self) -> Result<StudioMemberContext, SyncError> {
        self.require(StudioTarget::Index {
            channel: self.channel,
        })?;
        Ok(StudioMemberContext {
            group: self.group.group_id(),
            actor: self.device_id(),
            owner: self
                .group
                .designated_committer()
                .ok_or(SyncError::JoinRejected)?,
            mls_epoch: self.group.epoch(),
        })
    }
    /// Refuse a wrong/expired cursor or requester before paid vault graph preparation.
    pub fn preflight_page(
        &self,
        provider: &mut catcoms_replication::studio::catchup::StudioPageProvider,
        original: &crate::owner_v2::OpenedWorkspaceStudioQuery,
    ) -> Result<bool, SyncError> {
        self.require(original.target())?;
        Ok(provider.preflight_request(
            self.group,
            self.device,
            original.target(),
            &original.request(),
        )?)
    }
    /// Page a verified, locally held epoch. P1 verifies requester membership,
    /// frozen prefix, cursor MAC and document incarnation on every call.
    pub fn serve_page(
        &mut self,
        unit: &StudioEpoch,
        provider: &mut catcoms_replication::studio::catchup::StudioPageProvider,
        original: &crate::owner_v2::OpenedWorkspaceStudioQuery,
    ) -> Result<catcoms_replication::studio::catchup::StudioPageOutcome, SyncError> {
        self.require(unit.target())?;
        if unit.target() != original.target() {
            return Err(SyncError::JoinRejected);
        }
        Ok(provider.page(
            unit,
            self.group,
            self.device,
            original.request(),
            &mut self.rng,
        )?)
    }
    /// An authenticated remote page still needs the complete P1 signature,
    /// current-member, document, domain-operation, DAG and epoch gates.
    pub fn ingest_page(
        &self,
        unit: &mut StudioEpoch,
        original: &crate::owner_v2::WorkspaceStudioPage,
    ) -> Result<(usize, Option<[u8; 32]>), SyncError> {
        use catcoms_replication::{studio::catchup::StudioPageOutcome, Admission, EpochPhase};
        self.require(unit.target())?;
        if original.target != unit.target()
            || original.doc_id != unit.doc_id()
            || unit.phase() != EpochPhase::Open
        {
            return Err(SyncError::JoinRejected);
        }
        let StudioPageOutcome::Page(page) = &original.outcome else {
            return Err(SyncError::JoinRejected);
        };
        let mut added = 0;
        for op in &page.operations {
            match unit.ingest(op, self.group, self.device)? {
                Admission::Duplicate => {}
                Admission::Accepted => added += 1,
                _ => return Err(SyncError::JoinRejected),
            }
        }
        // A durable receiver can restart at this authenticated provider-common
        // head even when the rest of its local frontier contains divergent edits.
        let common = page
            .operations
            .last()
            .map(|op| -> Result<_, SyncError> {
                let secret = zeroize::Zeroizing::new(self.group.channel_secret(
                    self.device,
                    op.doc_type,
                    op.doc_id,
                )?);
                let signed = op.open(&secret)?;
                let change = automerge::Change::from_bytes(signed.delta)
                    .map_err(|_| SyncError::Malformed)?;
                Ok(change.hash().0)
            })
            .transpose()?;
        Ok((added, common))
    }
    /// These bytes come only from an authenticated P1 vault wrapper. The original
    /// epoch parser rechecks signatures, actor, document family, channel and owner.
    pub fn restore(
        &self,
        target: StudioTarget,
        snapshot: Option<&[u8]>,
    ) -> Result<StudioEpoch, SyncError> {
        self.require(target)?;
        Ok(match snapshot {
            Some(bytes) => StudioEpoch::restore(bytes, self.group, target, self.device_id())?,
            None => StudioEpoch::new(self.group, target, self.device_id())?,
        })
    }
    pub fn validate(&self, unit: &StudioEpoch, op: &DomainOp, ts: u64) -> Result<(), SyncError> {
        self.require(unit.target())?;
        Ok(unit.validate_local_edit(self.device, self.group, op, ts)?)
    }
    /// The host must first durably prepare the exact operation in its original
    /// intent ledger. Repeating a committed nonce reseals the original signed edit.
    pub fn seal(
        &mut self,
        unit: &mut StudioEpoch,
        op: &DomainOp,
        ts: u64,
    ) -> Result<SealedOp, SyncError> {
        self.require(unit.target())?;
        Ok(unit.edit_or_reseal(self.device, self.group, &mut self.rng, op, ts)?)
    }
}
pub(super) fn run(
    job: &dyn StudioOperation,
    device: &MlsDevice,
    group: &ServerGroup,
    keys: WikiKeyEntry<'_>,
    rng: &mut impl CryptoRngCore,
) -> Result<WikiSaveResult, SyncError> {
    let (original, cut, ends) = keys;
    if group.member_signature_key(&device.device_id()).as_deref()
        != Some(device.public_key_bytes().as_slice())
    {
        return Err(SyncError::JoinRejected);
    }
    cut.enter(original, NativeChatKeyPurpose::WorkspaceDocument, ends)
        .map_err(|_| SyncError::JoinRejected)?;
    let mut access = StudioAccess {
        device,
        group,
        channel: job.channel(),
        cut,
        rng,
    };
    job.run(&mut access)?;
    if cut.is_cancelled() {
        return Err(SyncError::JoinRejected);
    }
    Ok(WikiSaveResult {
        body_target: None,
        changed: false,
        proposed: false,
        network: None,
    })
}
