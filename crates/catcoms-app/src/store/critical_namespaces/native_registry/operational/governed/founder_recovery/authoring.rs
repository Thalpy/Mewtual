//! Use the recovered founder in the same two-phase ordinary outbox.
use super::*;
use crate::store::persistence::{RecoveredMemberLane, RecoveredMemberSource};
use crate::store::{
    MemberSaveJob, MemberSaveNativeAdmission, V2MemberSaveOutcome, V2MemberSaveRefusal as Refusal,
    V2MemberSignRequest,
};
use catcoms_rt::{
    Clock, NativeChatKeyEnds, NativeChatKeyPurpose, NativeChatPreparedKeyCut,
    NativeChatSourceObservation,
};
use catcoms_sync::owner_v2::V2RecoveredFounderMember;

#[cfg(test)]
use catcoms_rt::{NativeChatSourceOwner, NativeChatUiCommand};

#[cfg(test)]
pub(in crate::store::critical_namespaces::native_registry) struct FounderSavePreparation {
    original: Arc<crate::store::persistence::native_registry::network::NetworkDependency>,
    token: [u8; 32],
    cut: NativeChatPreparedKeyCut,
    signal: RequestCancellation,
}

impl NativeTextColdFounderSource {
    pub(in crate::store::critical_namespaces::native_registry) fn save_workspace_page(
        &mut self,
        request: crate::store::persistence::workspace_wiki::WikiRequest<'_>,
        keys: &mut crate::store::critical_namespaces::archive_bootstrap::founder::NativeFounderKeys,
        cut: &mut NativeChatPreparedKeyCut,
        ends: &mut NativeChatKeyEnds,
        budget: crate::store::GenesisSeedBudget,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::NativeWikiReply, AppError> {
        use crate::store::persistence::workspace_wiki::{WikiBinding, WikiRequest};
        let WikiRequest {
            action,
            now,
            caller,
        } = request;
        if self.index.is_some()
            || self.removal.is_some()
            || self.add.is_some()
            || caller.is_cancelled()
        {
            return Err(refused());
        }
        let genesis = self.genesis.is_some();
        if !genesis {
            self.restore_first_add(caller)?;
        } else if self.genesis_sdk.is_none() {
            // This mounted workspace already owns its original genesis proof. Restore
            // the graph once, inside one physical registry check. The store checks
            // that proof before and after SDK decode. A separate checked turn below
            // binds the result to the current member before reading or writing data.
            let held = self.genesis.as_deref_mut().ok_or_else(refused)?;
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if caller.is_cancelled() {
                        return Err(refused());
                    }
                    self.genesis_sdk = Some(Box::new(store.restore_promoted_genesis_sdk(
                        held,
                        &self.source,
                        budget,
                    )?));
                    Ok(())
                })?;
            if caller.is_cancelled() {
                return Err(refused());
            }
        }
        let original = self.source.data().genesis_public_data();
        let profile = original.profile_data();
        let binding = WikiBinding::new(
            &profile.spec().group,
            profile.id().as_bytes(),
            original.admission_data().id().as_bytes(),
            &profile.spec().founder,
        )?
        .for_document(action.kind())
        .for_founder();
        let (native, member_cut, _) = keys.member_entry();
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                let save =
                    |verifier: &catcoms_replication::chat::V2GeneralPrefixVerifier,
                     _: &catcoms_replication::chat::ProjectionGroupView,
                     _: &[catcoms_replication::chat::V2FrozenAdmission],
                     require_files: &mut dyn FnMut() -> Result<(), AppError>| {
                        let sdk = if genesis {
                            let sdk = self.genesis_sdk.as_deref_mut().ok_or_else(refused)?;
                            // The enclosing store turn checks the mounted physical source on
                            // entry and exit. Its held member proof verifies the named genesis
                            // before use, including a staged Add or a replaced head. Compare the
                            // SDK against that exact header before lending it the current key.
                            if sdk.require_source(&self.source)?
                                != verifier.replay_data().header().id()
                            {
                                return Err(refused());
                            }
                            V2RecoveredFounderMember::Genesis(
                                sdk.bind_member(verifier, native, member_cut)?,
                            )
                        } else {
                            let sdk = self.sdk.as_mut().ok_or_else(refused)?;
                            sdk.bind_native_member_source(verifier, native, member_cut)
                                .map_err(|_| refused())?;
                            V2RecoveredFounderMember::Governed(sdk)
                        };
                        let current = cut.observe_current();
                        let require = || {
                            require_files()?;
                            if caller.is_cancelled() || !current.is_current() {
                                return Err(refused());
                            }
                            Ok(())
                        };
                        let selected = binding.clone().with_profile_members(
                            verifier
                                .replay_data()
                                .slots()
                                .map(|s| (*s.image.admission.as_bytes(), s.image.subject)),
                        );
                        store.run_selected_workspace(
                            &selected,
                            require,
                            crate::store::persistence::workspace_wiki::WikiRequest {
                                action,
                                now,
                                caller,
                            },
                            rng,
                            |doc, edit, rng| {
                                let entry = (native, &mut *cut, &mut *ends);
                                Ok(match sdk {
                                    V2RecoveredFounderMember::Genesis(sdk) => {
                                        sdk.save_workspace_wiki(verifier, doc, edit, entry, rng)?
                                    }
                                    V2RecoveredFounderMember::Governed(sdk) => sdk
                                        .save_workspace_wiki(
                                            self.source.data(),
                                            verifier,
                                            doc,
                                            edit,
                                            entry,
                                            rng,
                                        )?,
                                })
                            },
                        )
                    };
                if genesis {
                    self.genesis
                        .as_deref_mut()
                        .ok_or_else(refused)?
                        .with_checked_member_parts(store, &self.source, save)
                } else {
                    self.governed
                        .as_deref_mut()
                        .ok_or_else(refused)?
                        .with_checked_member_parts(store, &self.source, save)
                }
            })
    }
    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn prepare_member_save<
        R: CryptoRngCore,
    >(
        &mut self,
        request: V2MemberSignRequest<'_>,
        owner: &NativeChatSourceOwner,
        command: &NativeChatUiCommand,
        caller: &RequestCancellation,
        runtime: (&dyn Clock, &mut R),
        outbox_rng: &mut impl CryptoRngCore,
    ) -> Result<V2MemberSaveOutcome, Refusal> {
        let mut cut = owner
            .prepare_cut(command, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| Refusal::Unavailable)?;
        let mut ends = NativeChatKeyEnds::new();
        self.prepare_member_save_with_keys(
            request,
            (&owner.observe(), &mut cut, &mut ends),
            caller,
            (runtime.0, runtime.1, None),
            outbox_rng,
        )
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_member_save_with_keys<
        R: CryptoRngCore,
    >(
        &mut self,
        request: V2MemberSignRequest<'_>,
        keys: (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
        caller: &RequestCancellation,
        runtime: (&dyn Clock, &mut R, Option<crate::store::GenesisSeedBudget>),
        outbox_rng: &mut impl CryptoRngCore,
    ) -> Result<V2MemberSaveOutcome, Refusal> {
        if self.index.is_some() {
            return Err(Refusal::Unavailable);
        }
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        if self.genesis.is_some() {
            self.discard_unentered_first_add();
            if self.add.is_some() {
                return Err(Refusal::Busy);
            }
        }
        let (native, cut, ends) = keys;
        cut.preflight(native, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| Refusal::Unavailable)?;
        if self.member.is_none() {
            if let Some((action, ordinal)) =
                self.lookup_saved_member(&request, caller, outbox_rng)?
            {
                return Ok(V2MemberSaveOutcome::Saved { action, ordinal });
            }
        }
        // Startup has positively selected one of these two original roles.
        // An unreadable or in-progress Add can never fall back to genesis.
        let genesis = self.genesis.is_some();
        if genesis {
            if let Some(budget) = runtime.2 {
                // A registry listing can hold the metadata slot for a moment,
                // here and at each selected-source check below.
                self.restore_promoted_genesis_sdk(budget, caller)
                    .map_err(|error| Refusal::from_store(&error, Refusal::Stale))?;
            } else if self.genesis_sdk.is_none() {
                return Err(Refusal::Unavailable);
            }
        } else {
            self.restore_first_add(caller)
                .map_err(|error| Refusal::from_store(&error, Refusal::Stale))?;
        }
        let context = self.outbox_context().map_err(|_| Refusal::Stale)?;
        let genesis_files = &mut self.genesis;
        let genesis_sdk = &mut self.genesis_sdk;
        let governed = &mut self.governed;
        let governed_sdk = &mut self.sdk;
        let member = &mut self.member;
        let guarded =
            self.work
                .with_recovered_founder_layout(&self.selection, &self.source, |layout, store| {
                    let prepare = |verifier: &catcoms_replication::chat::V2GeneralPrefixVerifier,
                               view: &catcoms_replication::chat::ProjectionGroupView,
                               retired: &[catcoms_replication::chat::V2FrozenAdmission],
                               require_files: &mut dyn FnMut() -> Result<(), AppError>| {
                        let sdk = if genesis {
                            V2RecoveredFounderMember::Genesis(
                                genesis_sdk
                                    .as_deref_mut()
                                    .ok_or_else(refused)?
                                    .bind_member(verifier, native, cut)?,
                            )
                        } else {
                            let sdk = governed_sdk.as_mut().ok_or_else(refused)?;
                            sdk.bind_native_member_source(verifier, native, cut)
                                .map_err(|_| refused())?;
                            V2RecoveredFounderMember::Governed(sdk)
                        };
                        if member.is_none() {
                            let scope = store.chat_mount.observer();
                            let selected = match sdk {
                                V2RecoveredFounderMember::Genesis(sdk) => sdk
                                    .observe_member_save(verifier, scope)
                                    .map_err(|_| refused())?,
                                V2RecoveredFounderMember::Governed(sdk) => {
                                    sdk.prepare_member_topic(verifier, request.channel, scope)?.1
                                }
                            };
                            *member = Some(Box::new(RecoveredMemberLane::new(
                                store,
                                context.id(),
                                native.clone(),
                                selected,
                            )?));
                        }
                        let lane = member.as_deref_mut().ok_or_else(refused)?;
                        let mut require_current = || {
                            require_files()?;
                            if caller.is_cancelled() {
                                return Err(refused());
                            }
                            Ok(())
                        };
                        let source = RecoveredMemberSource {
                            sdk,
                            verifier,
                            retired,
                            view,
                            cut: &mut *cut,
                            ends: &mut *ends,
                            clock: runtime.0,
                            rng: runtime.1,
                            require_files: &mut require_current,
                        };
                        Ok(lane.prepare_member_save(
                            layout, request, source, context, caller, outbox_rng,
                        ))
                };
                    if genesis {
                        genesis_files
                            .as_deref_mut()
                            .ok_or_else(refused)?
                            .with_checked_member_parts(store, &self.source, prepare)
                    } else {
                        governed
                            .as_deref_mut()
                            .ok_or_else(refused)?
                            .with_checked_member_parts(store, &self.source, prepare)
                    }
                })
                .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?;
        if caller.is_cancelled() || cut.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        self.require_recovered_checkpoint(caller)
            .map_err(|error| Refusal::from_store(&error, Refusal::Stale))?;
        guarded
    }

    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn finish_member_save(
        &mut self,
        token: [u8; 32],
        owner: &NativeChatSourceOwner,
        command: &NativeChatUiCommand,
        caller: RequestCancellation,
    ) -> Result<FounderSavePreparation, Refusal> {
        self.require_recovered_checkpoint(&caller)
            .map_err(|_| Refusal::Stale)?;
        let lane = self.member.as_ref().ok_or(Refusal::Stale)?;
        let cut = owner
            .prepare_cut(command, NativeChatKeyPurpose::MemberAction)
            .map_err(|_| Refusal::Unavailable)?;
        lane.require_cut(&cut).map_err(|_| Refusal::Unavailable)?;
        Ok(FounderSavePreparation {
            original: self.selection.network.clone(),
            token,
            cut,
            signal: caller,
        })
    }

    pub(in crate::store::critical_namespaces::native_registry) fn require_member_save_admission(
        &mut self,
        cut: &NativeChatPreparedKeyCut,
        caller: &RequestCancellation,
    ) -> Result<(), Refusal> {
        self.require_recovered_checkpoint(caller)
            .map_err(|error| Refusal::from_store(&error, Refusal::Stale))?;
        self.member
            .as_ref()
            .ok_or(Refusal::Stale)?
            .require_cut(cut)
            .map_err(|_| Refusal::Unavailable)
    }

    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn admit_member_save<
        R: CryptoRngCore,
    >(
        &self,
        preparation: &FounderSavePreparation,
        native: MemberSaveNativeAdmission,
    ) -> Result<MemberSaveJob, (MemberSaveNativeAdmission, Refusal)> {
        if !Arc::ptr_eq(&preparation.original, &self.selection.network) {
            return Err((native, Refusal::Stale));
        }
        if preparation.signal.is_cancelled() {
            return Err((native, Refusal::Cancelled));
        }
        self.admit_restored_member_save::<R>(preparation.token, &preparation.cut, native)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn admit_restored_member_save<
        R: CryptoRngCore,
    >(
        &self,
        token: [u8; 32],
        cut: &NativeChatPreparedKeyCut,
        native: MemberSaveNativeAdmission,
    ) -> Result<MemberSaveJob, (MemberSaveNativeAdmission, Refusal)> {
        let sdk = if self.genesis.is_some() {
            self.genesis_sdk
                .as_deref()
                .and_then(|sdk| sdk.member_bound())
                .map(V2RecoveredFounderMember::Genesis)
        } else {
            self.sdk.as_ref().map(V2RecoveredFounderMember::Governed)
        };
        let (Some(lane), Some(sdk), Ok(layout)) = (
            self.member.as_ref(),
            sdk,
            self.work.cached_founder_save_layout(),
        ) else {
            return Err((native, Refusal::Unavailable));
        };
        lane.admit_member_save::<R>(layout, token, sdk, cut, native)
    }

    /// Check only the genesis role's physical files under the already won
    /// native write custody. The caller keeps the original runtime loan.
    pub(in crate::store::critical_namespaces::native_registry) fn require_before_genesis_save_write(
        &mut self,
    ) -> Result<(), AppError> {
        if let Some(genesis) = self.genesis.as_deref_mut() {
            let store = self.work.cached_founder_save_layout()?.cached_store()?;
            genesis.require_before_member_write(store, &self.source)?;
        }
        Ok(())
    }
}
