//! First Add on the original recovered genesis graph. The prepared
//! epoch-zero role stays distinct from a selected governing archive.
use super::*;

impl PreparedV2FounderRecoveredGenesis {
    fn require_first_parent(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
    ) -> Result<(), SyncError> {
        self.require_original_source(source)?;
        self.selected_member_admission(verifier)
            .map_err(|_| unavailable())?;
        if self.first_installed.is_some()
            || !self
                .seed
                .body
                .group
                .is_designated_committer(&self.seed.body.device)
        {
            return Err(unavailable());
        }
        Ok(())
    }

    /// The host separately proves the original covered invitation. This
    /// verifies the live package without starting the Add or entering a key.
    pub fn preflight_first_add_package(
        &self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        request: V2FounderAddRequestData<'_>,
        clock: &dyn Clock,
        limits: TextCurrentAddLimits,
    ) -> Result<(), SyncError> {
        self.require_first_parent(verifier, source)?;
        if self.first_add.is_some() {
            return Err(unavailable());
        }
        let seed = &self.seed.body;
        drop(request.verify_seed(seed)?);
        request.check_live_package((&seed.device, &seed.group), clock.now_ms(), limits)?;
        self.require_first_parent(verifier, source)
    }

    pub fn has_first_add_pending(&self) -> bool {
        self.first_add.is_some()
    }

    /// Retain the paid candidate from the exact first reservation. Each
    /// of the three purpose-specific cuts must be original and unentered.
    pub fn prepare_first_add_data(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        request: V2FounderAddRequestData<'_>,
        (original, admission, [sdk, header, welcome]): (
            NativeChatSourceObservation,
            TextCurrentAddAdmission,
            [NativeChatPreparedKeyCut; 3],
        ),
    ) -> Result<(), V2FounderAddPreparationRefusal> {
        let freeze = || {
            self.require_first_parent(verifier, source)?;
            if self.first_add.is_some()
                || !self.original.same_original(&original)
                || !admission.supports_routing_data()
            {
                return Err(unavailable());
            }
            for (cut, purpose) in [
                (&sdk, NativeChatKeyPurpose::AddSdk),
                (&header, NativeChatKeyPurpose::GoverningHeader),
                (&welcome, NativeChatKeyPurpose::JoinWelcome),
            ] {
                cut.require_never_entered_data(&original, purpose)
                    .map_err(|_| unavailable())?;
                cut.preflight(&original, purpose)
                    .map_err(|_| unavailable())?;
            }
            FrozenAddRequest::prepare(&self.seed.body, None, request)
        };
        let Ok(request) = freeze() else {
            return Err(Box::new((original, admission, sdk, header, welcome)));
        };
        self.first_add = Some(Box::new(PendingAdd::new(
            request,
            (original, admission, [sdk, header, welcome]),
        )));
        Ok(())
    }

    pub fn prepare_first_add_native_stage(
        &mut self,
        stage: V2FounderAddNativeStage,
        cut: NativeChatPreparedKeyCut,
    ) -> Result<(), NativeChatPreparedKeyCut> {
        let Some(pending) = self.first_add.as_mut() else {
            return Err(cut);
        };
        pending.prepare_native_stage(stage, cut)
    }

    pub fn execute_first_add_native(
        &mut self,
        (verifier, source): (&V2GeneralPrefixVerifier, &OpenedBootstrapSourceData),
        request: V2FounderAddRequestData<'_>,
        runtime: (&dyn Clock, &mut impl CryptoRngCore),
    ) -> Result<(), SyncError> {
        self.require_first_parent(verifier, source)?;
        let seed = &self.seed.body;
        self.first_add
            .as_mut()
            .ok_or_else(unavailable)?
            .execute_sdk(request, (&seed.device, &seed.group), runtime)?;
        self.require_first_parent(verifier, source)
    }

    pub fn completed_first_add_data(&self) -> Result<CompletedTextCurrentAddData<'_>, SyncError> {
        self.first_add
            .as_ref()
            .and_then(|pending| pending.cell.as_ref())
            .ok_or_else(unavailable)?
            .completed_result_data()
            .map_err(|_| unavailable())
    }

    pub fn prepare_first_admission_data(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
    ) -> Result<(), SyncError> {
        self.require_first_parent(verifier, source)?;
        let seed = &self.seed.body;
        self.first_add
            .as_mut()
            .ok_or_else(unavailable)?
            .prepare_admission(
                verifier.replay_data(),
                &seed.context,
                &seed.genesis.profile,
                seed.genesis.header.id(),
            )?;
        self.require_first_parent(verifier, source)
    }

    pub fn first_add_outcome_data(&self) -> Result<V2FounderAddOutcomeData<'_>, SyncError> {
        self.first_add.as_ref().ok_or_else(unavailable)?.outcome()
    }

    pub fn first_add_signing_parts(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
    ) -> Result<V2RecoveredFounderAddSigning<'_>, SyncError> {
        self.require_first_parent(verifier, source)?;
        let seed = &self.seed.body;
        let selected = verifier
            .observe_live_member(seed.genesis.admission.admission_id())
            .map_err(|_| unavailable())?;
        Ok(V2RecoveredFounderAddSigning {
            pending: self.first_add.as_mut().ok_or_else(unavailable)?,
            device: &seed.device,
            signer: seed.context.spec_data().signer,
            selected,
        })
    }

    pub fn raw_first_add_header_data(&self) -> Result<&[u8; 64], SyncError> {
        self.first_add
            .as_ref()
            .and_then(|pending| pending.raw.as_ref())
            .ok_or_else(unavailable)
    }

    pub fn first_add_header_data(&self) -> Result<&SignedOwnerHeader, SyncError> {
        self.first_add
            .as_ref()
            .and_then(|pending| pending.header.as_ref())
            .ok_or_else(unavailable)
    }

    pub fn prepare_first_welcome_data(&mut self) -> Result<(), SyncError> {
        let pending = self.first_add.as_mut().ok_or_else(unavailable)?;
        pending.materialize_header()?;
        pending.prepare_welcome()
    }

    pub fn first_welcome_intent_data(&self) -> Result<(&WelcomeBindingSpecData, &[u8]), SyncError> {
        self.first_add
            .as_ref()
            .ok_or_else(unavailable)?
            .unsigned_welcome()
    }

    pub fn raw_first_welcome_data(&self) -> Result<&[u8; 64], SyncError> {
        self.first_add
            .as_ref()
            .ok_or_else(unavailable)?
            .raw_welcome()
    }

    pub fn materialize_first_welcome_data(&mut self) -> Result<(), SyncError> {
        self.first_add
            .as_mut()
            .ok_or_else(unavailable)?
            .materialize_welcome()
    }

    pub fn first_join_response_data(
        &self,
    ) -> Result<(&SignedOwnerHeader, crate::V2JoinResponseData<'_>), SyncError> {
        Ok((
            self.first_add_header_data()?,
            self.first_add
                .as_ref()
                .ok_or_else(unavailable)?
                .join_response()?,
        ))
    }

    pub fn derive_first_add_selection(
        &self,
        verifier: &mut V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
    ) -> Result<V2GeneralCandidate, SyncError> {
        self.require_first_parent(verifier, source)?;
        let outcome = self.first_add_outcome_data()?;
        verifier
            .derive_successor(
                self.first_add_header_data()?,
                ReplayBody::Admission(outcome.admission_data()),
                outcome.unsigned_data().image_data(),
            )
            .map_err(|_| unavailable())
    }

    /// Lend the same SDK and original Core Admission to the physical
    /// writer. Only that writer can confirm the exact epoch-one selection.
    pub fn prepare_first_add_install(
        &mut self,
        verifier: &V2GeneralPrefixVerifier,
        source: &OpenedBootstrapSourceData,
    ) -> Result<PreparedV2RecoveredAddInstall<'_>, SyncError> {
        self.require_first_parent(verifier, source)?;
        let seed = &mut self.seed.body;
        let founder = seed.genesis.admission.admission_id();
        let live_parent = verifier
            .observe_live_member(founder)
            .map_err(|_| unavailable())?;
        let pending = self.first_add.as_deref_mut().ok_or_else(unavailable)?;
        if pending.phase != Phase::Materialized
            || pending.retired_sdk.is_some()
            || pending.retired_core.is_some()
        {
            return Err(unavailable());
        }
        pending.join_response()?;
        let outcome = pending.outcome()?;
        let header = pending.header.as_ref().ok_or_else(unavailable)?;
        let after = V2InstalledFounderAddData {
            epoch: outcome.result_data().after_epoch_data(),
            authenticator: *outcome.result_data().after_authenticator_data(),
            header: header.id(),
            state: header.spec().state,
        };
        if after.epoch != 1 {
            return Err(unavailable());
        }
        let mls = PreparedTextCurrentAdd::prepare_install_into(
            &mut pending.cell,
            &mut seed.device,
            &mut seed.group,
        )
        .map_err(|_| unavailable())?;
        Ok(PreparedV2RecoveredAddInstall {
            mls,
            live_parent,
            founder,
            member: &self.member,
            installed: InstallDestination::First(&mut self.first_installed),
            after,
            core_retired: &mut pending.retired_core,
            sdk_retired: &mut pending.retired_sdk,
        })
    }

    pub fn first_installed_data(&self) -> Option<V2InstalledFounderAddData> {
        self.first_installed
    }

    pub fn take_retired_first_add(&mut self) -> Result<RetiredV2FounderAddInstall, SyncError> {
        installation::take_retired_add(&mut self.first_add)
    }

    pub fn retire_first_add_for_closed_ui(
        &mut self,
        closed: &[Option<&catcoms_rt::NativeChatKeyDrain>],
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<RetiredV2FounderAddNativeCustody>, SyncError> {
        match self.first_add.as_mut() {
            Some(pending) => pending.retire_for_closed_ui(closed, rng),
            None => Ok(None),
        }
    }

    pub fn discard_first_add_for_closed_source(
        &mut self,
        closed: &catcoms_rt::NativeChatKeyDrain,
    ) -> Result<(), SyncError> {
        if let Some(pending) = self.first_add.as_ref() {
            closed
                .require_closed_source(&pending.original)
                .map_err(|_| unavailable())?;
            drop(self.first_add.take());
        }
        Ok(())
    }

    /// After the host reopens the named, installed epoch-one archive,
    /// move this exact device, group and origin into the governed role.
    /// A still-pending or unselected first Add cannot supply that role.
    pub fn into_selected_first_add(self) -> Result<PreparedV2FounderRecoveredAdd, Box<Self>> {
        let Some(expected) = self.first_installed.filter(|data| data.epoch == 1) else {
            return Err(Box::new(self));
        };
        if self.first_add.is_some() || self.seed.body.group.epoch() != 1 {
            return Err(Box::new(self));
        }
        let SeedBody {
            source,
            context,
            genesis,
            device,
            group,
            identity,
            ..
        } = *self.seed.body;
        Ok(PreparedV2FounderRecoveredAdd {
            pending: None,
            removal: None,
            device,
            group,
            expected,
            source,
            founder: genesis.admission.admission_id(),
            signer: context.spec_data().signer,
            member: Some(self.member),
            native_origin: Some(self.original),
            lifetime: identity,
        })
    }
}
