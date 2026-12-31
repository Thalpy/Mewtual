//! The exact founder row, bootstrap source and reserved actor before SDK restore.
catcoms_rt::redacted_debug! {
    NativeTextColdFounderSource;
}

use super::super::upgrade_source::owning::{SourceWork, Store};
use super::*;
use crate::store::critical_namespaces::native_registry::lifecycle::network::ColdFounderSelection;
use crate::store::persistence::v2_text::{HeldColdFounderAdd, HeldColdFounderGenesis};
use crate::store::{NativeCreationStatusData, RetainedBootstrapSourceData};
use catcoms_replication::chat::owner_header::OwnerHeaderId;
use catcoms_rt::PeerId;
use catcoms_sync::owner_v2::PreparedV2FounderRecoveredAdd;
use tokio::sync::watch;

mod add;
mod authoring;
mod history;
mod invite;
mod publication;
mod receiving;
mod removal;
mod replies;
pub(in crate::store) mod review;
mod review_decision;
mod review_delivery;
#[cfg(test)]
mod tests;
pub use publication::{NativeTextColdFounderPublication, NativeTextColdFounderPublicationReceipt};
pub use receiving::{NativeTextColdFounderMemberIngress, NativeTextColdFounderMemberReceiver};
pub use replies::{NativeTextColdFounderGoverningRequest, NativeTextColdFounderGoverningRequests};
pub use replies::{NativeTextColdFounderJoinRequest, NativeTextColdFounderJoinRequests};
pub use review::{
    NativeTextFounderReviewExchange, NativeTextFounderReviewPage, NativeTextFounderReviewReply,
    NativeTextFounderReviewResult, NativeTextFounderReviewSweep,
};

#[derive(Debug)]
struct IngressScope {
    lifetime: watch::Receiver<()>,
    mount: RequestCancellation,
    caller: RequestCancellation,
}

#[async_trait::async_trait]
impl RequestAuthority for IngressScope {
    fn authorized(&self) -> bool {
        self.lifetime.has_changed().is_ok()
            && !self.mount.is_cancelled()
            && !self.caller.is_cancelled()
    }

    async fn revoked(&self) {
        if !self.authorized() {
            return;
        }
        let (mut lifetime, mut mount, mut caller) = (
            self.lifetime.clone(),
            self.mount.clone(),
            self.caller.clone(),
        );
        tokio::select! {
            _ = lifetime.changed() => {}
            _ = mount.cancelled() => {}
            _ = caller.cancelled() => {}
        }
    }
}

/// The cold opener's original founder custody. A bound TCP actor still
/// supplies no room runtime, authoring key admission or native UI row.
pub struct NativeTextColdFounderSource {
    ingress: Option<replies::Owner>,
    governing_ingress: Option<replies::Owner>,
    received: Option<crate::store::persistence::v2_member_transport::FounderReceiveLedger>,
    member: Option<Box<crate::store::persistence::RecoveredMemberLane>>,
    invite: crate::store::persistence::RecoveredFounderInvite,
    actor: Option<super::super::join_tcp::Loan>,
    tcp: Option<Arc<super::super::join_tcp::Transport>>,
    sdk: Option<PreparedV2FounderRecoveredAdd>,
    // The cold writer pays for the Sync pending scaffold until it drains.
    add: Option<Box<crate::store::persistence::v2_text::PreparedColdGovernedAdd>>,
    removal: Option<Box<removal::PendingRecoveredRemoval>>,
    governed: Option<Box<HeldColdFounderAdd>>,
    genesis_sdk: Option<Box<crate::store::persistence::RetainedPromotedGenesisSdk>>,
    genesis: Option<Box<HeldColdFounderGenesis>>,
    source: RetainedBootstrapSourceData,
    selection: ColdFounderSelection,
    local: (PeerId, u16),
    // All recovered operations recheck the same original physical mount.
    // The affine index stays here to close admission when this owner retires.
    work: SourceWork,
    index: Option<Store>,
}

type RecoveredFounderNativeSources<R> = (
    crate::store::NativeTextVault,
    crate::store::NativeTextSources<catcoms_net::MeshService, R>,
    crate::store::NativeTextRuntimeSelection<catcoms_net::MeshService, R>,
    crate::store::NativeTextVaultAuthenticationCheck,
);

impl NativeTextJoinedStorage {
    #[expect(
        clippy::result_large_err,
        reason = "The original storage owner returns intact on refusal."
    )]
    pub fn prepare_recovered_founder(
        self,
    ) -> Result<NativeTextColdFounderSource, (Self, AppError)> {
        if self.pending.is_some() || self.recovered_tcp.is_some() {
            return Err((self, refused()));
        }
        match self.index.recovered_founder_input() {
            Ok(Some((selection, source, local))) => {
                let Some(work) = self.index.capture_source_work() else {
                    return Err((self, refused()));
                };
                Ok(NativeTextColdFounderSource {
                    ingress: None,
                    governing_ingress: None,
                    received: None,
                    member: None,
                    invite: Default::default(),
                    add: None,
                    removal: None,
                    actor: None,
                    tcp: None,
                    sdk: None,
                    governed: None,
                    genesis_sdk: None,
                    genesis: None,
                    source,
                    selection,
                    local,
                    work,
                    index: Some(self.index),
                })
            }
            // No activated founder exists. Name an interrupted creation, but
            // return the same intact owner and leave every file untouched.
            Ok(None) => match self.index.has_interrupted_founder() {
                Ok(true) => Err((self, AppError::ChatV2FounderCreationInterrupted)),
                Ok(false) => Err((self, refused())),
                Err(error) => Err((self, error)),
            },
            Err(error) => Err((self, error)),
        }
    }
}

impl NativeTextColdFounderSource {
    pub(in crate::store::critical_namespaces::native_registry) fn retire_add_for_closed_ui(
        &mut self,
        closed: &[Option<&catcoms_rt::NativeChatKeyDrain>],
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), AppError> {
        if let Some(sdk) = self.sdk.as_mut() {
            // The caller owns the actual RuntimeLoan and no Root or native
            // writer. End retirement can safely wake the waiting UI lock.
            drop(sdk.retire_recovered_add_for_closed_ui(closed, rng)?);
        }
        if let Some(sdk) = self
            .genesis_sdk
            .as_mut()
            .and_then(|role| role.member_bound_mut())
        {
            drop(sdk.retire_first_add_for_closed_ui(closed, rng)?);
        }
        Ok(())
    }

    pub(in crate::store::critical_namespaces::native_registry) fn discard_add_for_closed_source(
        &mut self,
        closed: &catcoms_rt::NativeChatKeyDrain,
    ) -> Result<(), AppError> {
        if let Some(sdk) = self.sdk.as_mut() {
            sdk.discard_recovered_add_for_closed_source(closed)?;
        }
        if let Some(sdk) = self
            .genesis_sdk
            .as_mut()
            .and_then(|role| role.member_bound_mut())
        {
            sdk.discard_first_add_for_closed_source(closed)?;
        }
        Ok(())
    }

    pub fn registration_data(&self) -> (NativeCreationStatusData, &str) {
        (self.selection.status, &self.selection.name)
    }

    pub fn transport_data(&self) -> (PeerId, u16) {
        self.local
    }

    pub fn display_name_data(&self) -> Result<String, AppError> {
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                Ok(self
                    .source
                    .saved_expectation_data(store)?
                    .debit_display_name)
            })
    }

    /// Check the exact covered native founder before the first accepted Add.
    /// The returned Header identifies the original public genesis.
    pub fn prove_promoted_genesis(
        &mut self,
        negative: &RequestCancellation,
    ) -> Result<OwnerHeaderId, AppError> {
        if negative.is_cancelled() {
            return Err(refused());
        }
        let proof = &mut self.genesis;
        let result =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if proof.is_none() {
                        *proof = Some(Box::new(HeldColdFounderGenesis::capture(
                            store,
                            &self.source,
                            self.selection.binding.pin,
                        )?));
                    }
                    proof
                        .as_deref_mut()
                        .ok_or_else(refused)?
                        .require_current(store, &self.source)
                })?;
        if negative.is_cancelled() {
            return Err(refused());
        }
        Ok(result)
    }

    /// Reopen the bounded original epoch-zero SDK as a closed graph, under
    /// the exact held promoted genesis. Native activation remains separate.
    pub fn restore_promoted_genesis_sdk(
        &mut self,
        budget: crate::store::GenesisSeedBudget,
        caller: &RequestCancellation,
    ) -> Result<OwnerHeaderId, AppError> {
        let selected = self.prove_promoted_genesis(caller)?;
        let proof = self.genesis.as_deref_mut().ok_or_else(refused)?;
        let sdk = &mut self.genesis_sdk;
        let header =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if sdk.is_none() {
                        if caller.is_cancelled() {
                            return Err(refused());
                        }
                        *sdk = Some(Box::new(store.restore_promoted_genesis_sdk(
                            proof,
                            &self.source,
                            budget,
                        )?));
                    }
                    sdk.as_ref()
                        .ok_or_else(refused)?
                        .require_source(&self.source)
                })?;
        if header != selected || self.prove_promoted_genesis(caller)? != selected {
            return Err(refused());
        }
        Ok(header)
    }

    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn take_native_vault(
        &mut self,
        atoms: (Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicBool>),
        budget: crate::store::NativeUiInvocationBudget,
        caller: &RequestCancellation,
    ) -> Result<crate::store::NativeTextVault, AppError> {
        self.require_recovered_checkpoint(caller)?;
        self.take_original_native_vault(atoms, budget, caller)
    }

    /// Startup must authenticate the actual vault before trying repair.
    /// Moving this original mount grants no row or selected membership.
    fn take_original_native_vault(
        &mut self,
        atoms: (Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicBool>),
        budget: crate::store::NativeUiInvocationBudget,
        caller: &RequestCancellation,
    ) -> Result<crate::store::NativeTextVault, AppError> {
        if caller.is_cancelled() {
            return Err(refused());
        }
        self.work
            .require_recovered_founder_source(&self.selection, &self.source)?;
        crate::store::NativeTextVault::from_recovered_joined_index(
            self.index.take().ok_or_else(refused)?,
            atoms,
            budget,
        )
    }

    /// Authenticate the original vault and install the recovered founder in
    /// its native Source book before handing out a row association.
    pub fn into_recovered_native_sources<R: CryptoRngCore>(
        mut self,
        atoms: (Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicBool>),
        ui_budget: crate::store::NativeUiInvocationBudget,
        policy: &crate::store::NativeTextSourcePolicy,
        secret: &[u8],
        mut inputs: crate::store::NativeTextCreationInputs<R>,
        caller: &RequestCancellation,
    ) -> Result<RecoveredFounderNativeSources<R>, AppError> {
        let vault = self.take_original_native_vault(atoms, ui_budget.clone(), caller)?;
        let authentication = vault
            .prepare_native_authentication(ui_budget.prepare()?)
            .verify(secret)?;
        if let Err(original) = self.require_recovered_checkpoint(caller) {
            // Only fresh authenticated startup can settle a stored
            // successor or retire a reservation from before SDK Entry.
            // Installed runtimes always keep the strict reader.
            if self.governed.is_some() || self.sdk.is_some() || self.genesis.is_some() {
                return Err(original);
            }
            let found =
                self.work
                    .with_recovered_founder_store(&self.selection, &self.source, |store| {
                        if HeldColdFounderAdd::complete_staged_membership(
                            store,
                            &self.source,
                            self.selection.binding.pin,
                            caller,
                            inputs.recovery_control_rng(),
                        )? {
                            return Ok(true);
                        }
                        if HeldColdFounderAdd::retire_later_membership_reservation_startup(
                            store,
                            &self.source,
                            self.selection.binding.pin,
                            caller,
                        )? {
                            return Ok(true);
                        }
                        HeldColdFounderGenesis::retire_first_add_reservation_startup(
                            store,
                            &self.source,
                            self.selection.binding.pin,
                            caller,
                        )
                    })?;
            if !found {
                return Err(original);
            }
            self.require_recovered_checkpoint(caller)?;
        }
        if let Some(governed) = self.governed.as_deref_mut() {
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    governed.cover_selected_membership_startup(store, &self.source, caller)
                })?;
        } else if let Some(genesis) = self.genesis.as_deref_mut() {
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    genesis.cover_promoted_genesis_startup(store, &self.source, caller)
                })?;
        }
        self.bind_original_tcp(caller)?;
        let mut sources = vault
            .capture_native_sources(policy.prepare()?)
            .finish()
            .map_err(|_| refused())?;
        let row =
            sources.install_recovered_founder(&vault, &authentication, self, inputs, caller)?;
        Ok((vault, sources, row, authentication))
    }

    /// Genesis and governed heads are independently authenticated closures.
    /// A mounted genesis exposes saved reads under its original files.
    pub(in crate::store::critical_namespaces::native_registry) fn require_recovered_checkpoint(
        &mut self,
        caller: &RequestCancellation,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        if self.genesis.is_some() {
            return self.prove_promoted_genesis(caller).map(|head| (head, 0));
        }
        if self.governed.is_none() {
            if let Ok(head) = self.prove_promoted_genesis(caller) {
                return Ok((head, 0));
            }
        }
        self.restore_first_add(caller)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn runtime_labels(
        &self,
    ) -> (NativeCreationStatusData, [u8; 32], [u8; 32]) {
        (
            self.selection.status,
            self.selection.invocation,
            self.selection.request,
        )
    }

    pub(in crate::store::critical_namespaces::native_registry) fn runtime_ingress(
        &self,
    ) -> Result<
        (
            catcoms_net::NativeChatJoinIngress,
            catcoms_net::NativeChatMemberIngress,
            catcoms_net::NativeWorkspaceIngress,
        ),
        AppError,
    > {
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        Ok((
            mesh.native_chat_join_ingress().ok_or_else(refused)?,
            mesh.native_chat_member_ingress().ok_or_else(refused)?,
            mesh.native_workspace_ingress().ok_or_else(refused)?,
        ))
    }

    pub(in crate::store::critical_namespaces::native_registry) fn runtime_dependency_lane(
        &self,
    ) -> Result<catcoms_net::NativeChatMemberDependencies, AppError> {
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        mesh.native_chat_member_dependencies().ok_or_else(refused)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn runtime_member_discovery(
        &self,
    ) -> Result<(catcoms_net::NativeChatDiscovery, ([u8; 38], u16)), AppError> {
        let actor = self.actor.as_ref().ok_or_else(refused)?;
        let lane = actor
            .borrow()?
            .native_chat_discovery()
            .ok_or_else(refused)?;
        Ok((lane, actor.listener_data()?))
    }

    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn connections_for_test(
        &self,
    ) -> Result<Vec<catcoms_rt::PeerConnectionSnapshot>, AppError> {
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        Ok(mesh.connection_snapshot())
    }

    pub(in crate::store::critical_namespaces::native_registry) fn runtime_governing_ingress(
        &self,
    ) -> Result<catcoms_net::NativeChatJoinIngress, AppError> {
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        mesh.native_chat_governing_ingress().ok_or_else(refused)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn try_retire(
        &mut self,
    ) -> Result<bool, crate::store::NativeTextSourceRetirementRefusal> {
        if self
            .member
            .as_ref()
            .is_some_and(|member| !member.close_and_drained())
        {
            return Ok(false);
        }
        drop(self.ingress.take());
        drop(self.governing_ingress.take());
        drop(self.received.take());
        drop(self.actor.take());
        let tcp_drained = match self.tcp.as_ref() {
            Some(original) => original.try_retire(),
            None => Ok(true),
        }?;
        // Stop the TCP jobs before probing the admission publication gate.
        // A former reader must drain on the same Core before Source retires.
        if !tcp_drained {
            return Ok(false);
        }
        self.retain_selected_removal_for_close()
            .map_err(|_| crate::store::NativeTextSourceRetirementRefusal::Unknown)?;
        Ok(self
            .governed
            .as_deref_mut()
            .is_none_or(HeldColdFounderAdd::drain_removed_admission))
    }

    /// Check the exact selected first Add, restore its closed MLS graph and
    /// match the Core replay to that graph. Native row activation is separate.
    pub fn restore_first_add(
        &mut self,
        negative: &RequestCancellation,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        if negative.is_cancelled() {
            return Err(refused());
        }
        if self.removal.is_some() {
            // Only its original command may cross the owned Remove writer
            // while disk selection and live Core/SDK are being reconciled.
            return Err(AppError::ChatV2RegistryBusy);
        }
        if self.genesis.is_some() {
            // A live first Join can have selected Head while its original
            // SDK and Core are still in the genesis owner.
            return Err(if self.add.is_some() {
                AppError::ChatV2RegistryBusy
            } else {
                refused()
            });
        }
        let selected = self.work.restore_recovered_founder_add(
            &self.selection,
            &self.source,
            &mut self.governed,
            &mut self.sdk,
        )?;
        if negative.is_cancelled() {
            return Err(refused());
        }
        Ok(selected)
    }

    /// Acquire the exact reserved TCP actor in the authenticated original
    /// vault. Binding never contacts a remote endpoint or admits the MLS SDK.
    pub fn bind_original_tcp(&mut self, negative: &RequestCancellation) -> Result<(), AppError> {
        let work = &self.work;
        let require_original = || {
            if negative.is_cancelled() {
                return Err(refused());
            }
            work.require_recovered_founder_source(&self.selection, &self.source)
        };
        require_original()?;
        if self.actor.is_none() {
            if self.tcp.is_none() {
                let (_, fee) = work.recovered_founder_resources(32 * 1024)?;
                self.tcp = Some(Arc::new(super::super::join_tcp::Transport::paid(fee)));
            }
            self.actor = Some(self.tcp.as_ref().ok_or_else(refused)?.checkout(
                self.local,
                || work.prepare_recovered_native_founder_tcp(&self.selection, &self.source),
                require_original,
            )?);
        }
        if self
            .actor
            .as_ref()
            .ok_or_else(refused)?
            .borrow()?
            .local_peer()
            != self.local.0
        {
            return Err(refused());
        }
        require_original()
    }
}
