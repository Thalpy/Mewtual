//! Exclusive founder Remove on the original selected Core and MLS parent.
catcoms_rt::redacted_debug! {
    V2FounderRemoveOutcomeData<'_>;
    V2FounderRemoveSigning<'_>;
    PreparedV2FounderRemoveInstall<'_>;
    RetiredV2FounderRemoveInstall;
}

use super::*;
use catcoms_mls::group::text_current_add::{
    CompletedTextCurrentRemoveData, PreparedTextCurrentRemove,
    PreparedTextCurrentRemoveInstallation, RetiredTextCurrentRemove,
};
use catcoms_replication::chat::{
    owner_header::{OwnerBodyId, MAX_HEADER_SEMANTIC_BYTES},
    owner_state::transition::{ReplayBody, UnsignedRemovalStepData},
    V2AdmissionCloseCompletion, V2FrozenAdmission, V2GeneralCandidate, V2GeneralPrefixVerifier,
    V2GeneralRetiredData, V2HostSelectionExpectation, V2LiveMemberObservation,
};

pub(super) struct PendingRemoval {
    parent: V2InstalledFounderAddData,
    admission: OwnerBodyId,
    subject: [u8; 32],
    original: NativeChatSourceObservation,
    sdk_entry: NativeStageAdmission,
    header_entry: NativeStageAdmission,
    cell: Option<PreparedTextCurrentRemove>,
    unsigned: Option<UnsignedRemovalStepData>,
    raw: Option<[u8; 64]>,
    header: Option<SignedOwnerHeader>,
    retired: Option<(V2GeneralRetiredData, RetiredTextCurrentRemove)>,
}

pub struct V2FounderRemoveOutcomeData<'a> {
    pub result: CompletedTextCurrentRemoveData<'a>,
    pub unsigned: &'a UnsignedRemovalStepData,
}

pub struct V2FounderRemoveSigning<'a> {
    device: &'a MlsDevice,
    signer: [u8; 32],
    negative: RemovalLiveParent<'a>,
    pending: &'a mut PendingRemoval,
}

pub struct PreparedV2FounderRemoveInstall<'a> {
    mls: PreparedTextCurrentRemoveInstallation<'a>,
    negative: RemovalLiveParent<'a>,
    parent: V2InstalledFounderAddData,
    after: V2InstalledFounderAddData,
    installed: RemoveDestination<'a>,
    member: &'a V2AuthenticatedAdmission,
    retired: &'a mut Option<(V2GeneralRetiredData, RetiredTextCurrentRemove)>,
}

pub(super) enum RemovalLiveParent<'a> {
    Warm(V2FounderGovernanceNegative<'a>),
    Recovered(V2LiveMemberObservation),
}

impl RemovalLiveParent<'_> {
    fn require_live(&self) -> Result<(), SyncError> {
        match self {
            Self::Warm(parent) => parent.require_live_data(),
            Self::Recovered(parent) if parent.is_live_cached() => Ok(()),
            Self::Recovered(_) => Err(unavailable()),
        }
    }
}

pub(super) enum RemoveDestination<'a> {
    Warm(&'a mut Option<V2InstalledFounderAddData>),
    Recovered(&'a mut V2InstalledFounderAddData),
}

#[must_use = "retire the displaced Remove custody after leaving the host writers"]
pub struct RetiredV2FounderRemoveInstall {
    original: Box<PendingRemoval>,
}

pub(super) const METADATA_BYTES: usize = UNSIGNED_ADMISSION_DATA_INVOICE
    + 4 * (std::mem::size_of::<PendingRemoval>()
        + std::mem::size_of::<V2FounderRemoveOutcomeData<'static>>()
        + std::mem::size_of::<V2FounderRemoveSigning<'static>>()
        + std::mem::size_of::<PreparedV2FounderRemoveInstall<'static>>()
        + std::mem::size_of::<RetiredV2FounderRemoveInstall>());

impl<T: MeshTransport, R: CryptoRngCore> PreparedV2FounderGovernanceNode<T, R> {
    /// Freeze the target in the original selected slot before any private SDK
    /// work. The host owns the separately covered Remove intent and signer.
    pub fn prepare_removal_data(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        admission: OwnerBodyId,
        original: NativeChatSourceObservation,
    ) -> Result<(), SyncError> {
        self.observe_member(verifier, 0)?;
        let parent = self.installed.ok_or_else(unavailable)?;
        if self.pending.is_some() {
            return Err(unavailable());
        }
        if let Some(pending) = &self.removal {
            return pending.require_original(parent, admission, &original);
        }
        self.removal = Some(PendingRemoval::new(verifier, parent, admission, original)?);
        Ok(())
    }

    /// The native owner calls after covering the exact intent and private SDK
    /// Entry. The caller keeps the real key End batch outside host writers.
    pub fn execute_removal_native(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        admission: OwnerBodyId,
        original: &NativeChatSourceObservation,
        payment: &mut Option<TextCurrentAddAdmission>,
        cut: &mut NativeChatPreparedKeyCut,
        ends: &mut NativeChatKeyEnds,
    ) -> Result<(), SyncError> {
        self.observe_member(verifier, 0)?;
        let parent = self.installed.ok_or_else(unavailable)?;
        let pending = self.removal.as_deref_mut().ok_or_else(unavailable)?;
        pending.require_original(parent, admission, original)?;
        let seed = &self.node.seed.body;
        pending.execute(
            verifier,
            (&seed.device, &seed.group),
            (original, cut, ends),
            payment,
        )
    }

    pub fn removal_outcome_data(&self) -> Result<V2FounderRemoveOutcomeData<'_>, SyncError> {
        self.removal.as_deref().ok_or_else(unavailable)?.outcome()
    }

    /// Borrow the exact completed plan alongside the same source fields for
    /// the host to check during its durable Header-attempt admission.
    pub fn removal_signing_parts_data(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
    ) -> Result<(V2GenesisSourceFields<'_>, V2FounderRemoveSigning<'_>), SyncError> {
        self.observe_member(verifier, 0)?;
        let seed = &self.node.seed;
        let negative = V2FounderGovernanceNegative {
            source: seed.body.source,
            context: &seed.body.context,
            scope: &seed.body.metadata.scope,
            parts: StableParts {
                warm: self.node._parts.body.warm.as_ref(),
                fresh: self.node._parts.body.fresh.as_ref(),
            },
        };
        let pending = self.removal.as_deref_mut().ok_or_else(unavailable)?;
        Ok((
            seed.source_fields(),
            pending.signing(
                &seed.body.device,
                seed.body.context.spec_data().signer,
                RemovalLiveParent::Warm(negative),
            ),
        ))
    }

    pub fn raw_removal_signature_data(&self) -> Option<&[u8; 64]> {
        self.removal.as_deref()?.raw.as_ref()
    }

    pub fn materialize_signed_removal_data(&mut self) -> Result<&SignedOwnerHeader, SyncError> {
        self.removal
            .as_deref_mut()
            .ok_or_else(unavailable)?
            .materialize_header()
    }

    pub fn derive_removal_selection_data(
        &self,
        verifier: &mut V2GeneralPrefixVerifier,
    ) -> Result<V2GeneralCandidate, SyncError> {
        self.observe_member(verifier, 0)?;
        self.removal
            .as_deref()
            .ok_or_else(unavailable)?
            .derive_selection(verifier)
    }

    pub fn prepare_removal_install_data(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
    ) -> Result<
        (
            V2GenesisSourceFields<'_>,
            PreparedV2FounderRemoveInstall<'_>,
        ),
        SyncError,
    > {
        self.observe_member(verifier, 0)?;
        let pending = self.removal.as_deref_mut().ok_or_else(unavailable)?;
        if Some(pending.parent) != self.installed || pending.retired.is_some() {
            return Err(unavailable());
        }
        let SeedBody {
            source,
            context,
            genesis,
            metadata,
            device,
            group,
            identity,
            ..
        } = &mut *self.node.seed.body;
        let fields = V2GenesisSourceFields {
            source: *source,
            context,
            genesis,
            metadata,
            identity,
        };
        let negative = V2FounderGovernanceNegative {
            source: *source,
            context,
            scope: &metadata.scope,
            parts: StableParts {
                warm: self.node._parts.body.warm.as_ref(),
                fresh: self.node._parts.body.fresh.as_ref(),
            },
        };
        Ok((
            fields,
            pending.prepare_install(
                (device, group),
                RemovalLiveParent::Warm(negative),
                RemoveDestination::Warm(&mut self.installed),
                self.member.as_ref().ok_or_else(unavailable)?,
            )?,
        ))
    }

    pub fn take_retired_removal_data(
        &mut self,
    ) -> Result<RetiredV2FounderRemoveInstall, SyncError> {
        PendingRemoval::take_retired(&mut self.removal)
    }
}

impl PendingRemoval {
    pub(super) fn new(
        verifier: &V2GeneralPrefixVerifier,
        parent: V2InstalledFounderAddData,
        admission: OwnerBodyId,
        original: NativeChatSourceObservation,
    ) -> Result<Box<Self>, SyncError> {
        let replay = verifier.replay_data();
        let subject = replay
            .slot(admission)
            .ok_or_else(unavailable)?
            .image
            .subject;
        if subject == replay.profile().spec().founder {
            return Err(unavailable());
        }
        Ok(Box::new(Self {
            parent,
            admission,
            subject,
            original,
            sdk_entry: NativeStageAdmission::new(),
            header_entry: NativeStageAdmission::new(),
            cell: None,
            unsigned: None,
            raw: None,
            header: None,
            retired: None,
        }))
    }

    pub(super) fn require_original(
        &self,
        parent: V2InstalledFounderAddData,
        admission: OwnerBodyId,
        original: &NativeChatSourceObservation,
    ) -> Result<(), SyncError> {
        if self.parent != parent
            || self.admission != admission
            || !self.original.same_original(original)
        {
            return Err(unavailable());
        }
        Ok(())
    }

    pub(super) fn has_no_key_attempt(&self) -> bool {
        self.sdk_entry.may_enter() && self.header_entry.may_enter() && self.cell.is_none()
    }

    pub(super) fn execute(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        (device, group): (&MlsDevice, &ServerGroup),
        (original, cut, ends): (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
        payment: &mut Option<TextCurrentAddAdmission>,
    ) -> Result<(), SyncError> {
        if self.unsigned.is_some() {
            return Ok(());
        }
        if self.cell.is_none() {
            if payment.is_none() {
                return Err(unavailable());
            }
            let purpose = NativeChatKeyPurpose::RemoveSdk;
            cut.require_never_entered_data(original, purpose)
                .map_err(|_| unavailable())?;
            self.sdk_entry.retry_local_refusal(cut, original, purpose)?;
            self.sdk_entry.enter(cut, original, purpose, ends)?;
            self.cell = Some(
                PreparedTextCurrentRemove::prepare(
                    device,
                    group,
                    self.subject,
                    payment.take().expect("checked removal payment"),
                )
                .map_err(|_| unavailable())?,
            );
        }
        let cell = self.cell.as_mut().ok_or_else(unavailable)?;
        cell.execute_private(device, group)
            .map_err(|_| unavailable())?;
        let result = cell.completed_data().ok_or_else(unavailable)?;
        let digest = *blake3::hash(result.commit_data()).as_bytes();
        let unsigned = verifier
            .replay_data()
            .prepare_removal_data(self.admission, digest)
            .map_err(|_| unavailable())?;
        if unsigned.body_data().spec().subject != *result.target_data()
            || unsigned.body_data().spec().after_epoch != result.selected_epoch_data().0
        {
            return Err(unavailable());
        }
        self.unsigned = Some(unsigned);
        Ok(())
    }

    pub(super) fn outcome(&self) -> Result<V2FounderRemoveOutcomeData<'_>, SyncError> {
        Ok(V2FounderRemoveOutcomeData {
            result: self
                .cell
                .as_ref()
                .and_then(PreparedTextCurrentRemove::completed_data)
                .ok_or_else(unavailable)?,
            unsigned: self.unsigned.as_ref().ok_or_else(unavailable)?,
        })
    }

    pub(super) fn signing<'a>(
        &'a mut self,
        device: &'a MlsDevice,
        signer: [u8; 32],
        negative: RemovalLiveParent<'a>,
    ) -> V2FounderRemoveSigning<'a> {
        V2FounderRemoveSigning {
            device,
            signer,
            negative,
            pending: self,
        }
    }

    pub(super) fn materialize_header(&mut self) -> Result<&SignedOwnerHeader, SyncError> {
        if self.header.is_none() {
            let unsigned = self.unsigned.as_ref().ok_or_else(unavailable)?;
            let raw = self.raw.ok_or_else(unavailable)?;
            self.header = Some(
                SignedOwnerHeader::sign_using(unsigned.header_spec_data().clone(), |bytes| {
                    if bytes != unsigned.signing_bytes_data() {
                        return Err(catcoms_replication::chat::ChatError::Dependency);
                    }
                    Ok(raw)
                })
                .map_err(|_| unavailable())?,
            );
        }
        self.header.as_ref().ok_or_else(unavailable)
    }

    pub(super) fn signed_header(&self) -> Option<&SignedOwnerHeader> {
        self.header.as_ref()
    }

    pub(super) fn derive_selection(
        &self,
        verifier: &mut V2GeneralPrefixVerifier,
    ) -> Result<V2GeneralCandidate, SyncError> {
        let plan = self.outcome()?;
        verifier
            .derive_successor(
                self.header.as_ref().ok_or_else(unavailable)?,
                ReplayBody::Removal(plan.unsigned.body_data()),
                plan.unsigned.image_data(),
            )
            .map_err(|_| unavailable())
    }

    pub(super) fn prepare_install<'a>(
        &'a mut self,
        (device, group): (&'a mut MlsDevice, &'a mut ServerGroup),
        negative: RemovalLiveParent<'a>,
        installed: RemoveDestination<'a>,
        member: &'a V2AuthenticatedAdmission,
    ) -> Result<PreparedV2FounderRemoveInstall<'a>, SyncError> {
        negative.require_live()?;
        if self.retired.is_some() {
            return Err(unavailable());
        }
        let header = self.header.as_ref().ok_or_else(unavailable)?;
        let (epoch, authenticator) = self.outcome()?.result.selected_epoch_data();
        let after = V2InstalledFounderAddData {
            epoch,
            authenticator,
            header: header.id(),
            state: header.spec().state,
        };
        let mls = PreparedTextCurrentRemove::prepare_install_into(&mut self.cell, device, group)
            .map_err(|_| unavailable())?;
        Ok(PreparedV2FounderRemoveInstall {
            mls,
            negative,
            parent: self.parent,
            after,
            installed,
            member,
            retired: &mut self.retired,
        })
    }

    pub(super) fn take_retired(
        slot: &mut Option<Box<Self>>,
    ) -> Result<RetiredV2FounderRemoveInstall, SyncError> {
        if slot
            .as_ref()
            .is_none_or(|pending| pending.retired.is_none())
        {
            return Err(unavailable());
        }
        Ok(RetiredV2FounderRemoveInstall {
            original: slot.take().expect("installed original Remove"),
        })
    }
}

impl V2FounderRemoveSigning<'_> {
    pub fn sign_header_native(
        &mut self,
        original: &NativeChatSourceObservation,
        cut: &mut NativeChatPreparedKeyCut,
        ends: &mut NativeChatKeyEnds,
    ) -> Result<(), SyncError> {
        self.negative.require_live()?;
        let pending = &mut *self.pending;
        if !pending.original.same_original(original) {
            return Err(unavailable());
        }
        if pending.raw.is_some() {
            return Ok(());
        }
        let unsigned = pending.unsigned.as_ref().ok_or_else(unavailable)?;
        let signer = self.signer;
        let device = self.device;
        if !device.retained_ed25519_key_matches(&signer) {
            return Err(unavailable());
        }
        let purpose = NativeChatKeyPurpose::RemovalHeader;
        cut.require_never_entered_data(original, purpose)
            .map_err(|_| unavailable())?;
        pending
            .header_entry
            .retry_local_refusal(cut, original, purpose)?;
        pending.header_entry.enter(cut, original, purpose, ends)?;
        pending.raw = Some(
            device
                .sign_retained_ed25519_bounded(
                    &signer,
                    unsigned.signing_bytes_data(),
                    MAX_HEADER_SEMANTIC_BYTES,
                )
                .map_err(|_| unavailable())?,
        );
        Ok(())
    }
}

impl PreparedV2FounderRemoveInstall<'_> {
    pub fn expected_data(&self) -> V2InstalledFounderAddData {
        self.after
    }

    pub fn check_host_selection_data(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        candidate: &V2GeneralCandidate,
    ) -> Result<(), SyncError> {
        self.negative.require_live()?;
        let replay = verifier.replay_data();
        let founder = self.member.admission_data().admission_id();
        let selected_founder = verifier.admission(founder).map_err(|_| unavailable())?;
        if replay.header().id() != self.parent.header
            || replay.header().spec().state != self.parent.state
            || replay.mls_epoch_data() != self.parent.epoch
            || !self.member.same_original(&selected_founder)
        {
            return Err(unavailable());
        }
        verifier
            .check_host_selection_data(&self.selection(), candidate)
            .map_err(|_| unavailable())
    }

    /// The owning host supplies the original covered Head before the exact
    /// Core and SDK moves. Return custody later outside the final writer.
    pub fn finish_host_selected(
        self,
        verifier: &mut V2GeneralPrefixVerifier,
        candidate: &mut Option<V2GeneralCandidate>,
    ) -> Result<(), SyncError> {
        self.check_host_selection_data(verifier, candidate.as_ref().ok_or_else(unavailable)?)?;
        let core = verifier
            .advance_host_selected(&self.selection(), candidate)
            .map_err(|_| unavailable())?;
        *self.retired = Some((core, self.mls.install()));
        match self.installed {
            RemoveDestination::Warm(installed) => *installed = Some(self.after),
            RemoveDestination::Recovered(installed) => *installed = self.after,
        }
        Ok(())
    }

    fn selection(&self) -> V2HostSelectionExpectation {
        V2HostSelectionExpectation::from_trusted_host(self.after.header, self.after.state)
    }
}

impl RetiredV2FounderRemoveInstall {
    pub fn take_frozen_data(&mut self) -> Option<V2FrozenAdmission> {
        self.original.retired.as_mut()?.0.take_frozen_data()
    }

    pub fn take_close_completion(&mut self) -> Option<V2AdmissionCloseCompletion> {
        self.original.retired.as_mut()?.0.take_close_completion()
    }
}
