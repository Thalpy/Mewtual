//! Exact saved founder debt and its real acknowledgement across a restart.
catcoms_rt::redacted_debug! {
    NativeTextColdFounderPublication;
    NativeTextColdFounderPublicationReceipt;
}

use super::receiving::receive_refusal;
use super::*;
use crate::store::persistence::native_registry::network::NetworkDependency;
use crate::store::persistence::v2_member_outbox::{
    member_outbox_key, MemberDebtBatch, MemberDebtClass, MemberOutboxError, MemberOutboxRefusal,
};
use crate::store::persistence::v2_member_transport::{FounderDebtOperation, FounderDebtOutcome};
use crate::store::V2MemberSaveRefusal;
use catcoms_rt::{PublishOnceError, PublishSubmission};
use catcoms_sync::owner_v2::{PreparedV2MemberSubmission, MAX_V2_MEMBER_TRANSPORT_BYTES};

const SEND_FEE: usize = 5 * MAX_V2_MEMBER_TRANSPORT_BYTES + 4096;

#[must_use = "the exact saved action is owed until the driver accepts it"]
pub struct NativeTextColdFounderPublication {
    submission: PreparedV2MemberSubmission,
    batch: MemberDebtBatch,
    original: Arc<NetworkDependency>,
    signal: RequestCancellation,
}

#[must_use = "checkpoint the original outbox with the driver acknowledgement"]
pub struct NativeTextColdFounderPublicationReceipt {
    batch: MemberDebtBatch,
    original: Arc<NetworkDependency>,
    signal: RequestCancellation,
}

#[cfg(all(test, any(windows, target_os = "linux")))]
impl NativeTextColdFounderPublicationReceipt {
    /// Let a test cancel one receipt and then restore it.
    pub(in crate::store::critical_namespaces::native_registry) fn replace_signal_for_test(
        &mut self,
        signal: RequestCancellation,
    ) -> RequestCancellation {
        std::mem::replace(&mut self.signal, signal)
    }
}

impl NativeTextColdFounderPublication {
    pub async fn submit(
        mut self,
    ) -> Result<Option<NativeTextColdFounderPublicationReceipt>, catcoms_sync::SyncError> {
        let submitted = self.submission.submit(self.signal.clone()).await?;
        if self.signal.is_cancelled() {
            return Err(PublishOnceError::Revoked.into());
        }
        if submitted == PublishSubmission::Duplicate {
            return Ok(None);
        }
        self.batch
            .record_submitted(0)
            .map_err(|_| catcoms_sync::SyncError::JoinRejected)?;
        Ok(Some(NativeTextColdFounderPublicationReceipt {
            batch: self.batch,
            original: self.original,
            signal: self.signal,
        }))
    }
}

impl NativeTextColdFounderSource {
    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn opened_action_for_test(
        &self,
        channel: u128,
        topic: &catcoms_rt::Topic,
        bytes: &[u8],
    ) -> Result<catcoms_replication::chat::ActionId, AppError> {
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let (mount, _fee) = self.work.recovered_founder_resources(SEND_FEE)?;
        let opened = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .open_member_envelope(verifier, channel, topic, bytes, mount)?;
        Ok(opened.action_data().id())
    }

    /// The account a checkpoint is paid from, so a test can spend it.
    #[cfg(all(test, windows))]
    pub(in crate::store::critical_namespaces::native_registry) fn member_outbox_pool_for_test(
        &self,
    ) -> crate::store::CriticalCatalogReadPool {
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                Ok(store.member_outbox_mount()?.pool_for_test())
            })
            .unwrap()
    }

    pub fn prepare_member_publication(
        &mut self,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextColdFounderPublication>, AppError> {
        match self.run_member_debt(FounderDebtOperation::Prepare, &caller, rng)? {
            FounderDebtOutcome::Idle => Ok(None),
            FounderDebtOutcome::Prepared {
                submission,
                batch,
                fee,
            } => Ok(Some(NativeTextColdFounderPublication {
                submission,
                batch,
                original: self.selection.network.clone(),
                signal: caller.retain_custody(Arc::new(JoinFramePayment { _fee: fee })),
            })),
            FounderDebtOutcome::Checkpointed(_) | FounderDebtOutcome::Returned { .. } => {
                Err(refused())
            }
        }
    }

    /// Prepare the oldest saved message for transport, or record that it was
    /// sent. A checkpoint that meets a momentary shortage answers `Returned`
    /// with its own batch. Any error is final for that batch.
    pub(in crate::store::critical_namespaces::native_registry) fn run_member_debt(
        &mut self,
        operation: FounderDebtOperation,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderDebtOutcome, AppError> {
        if let FounderDebtOperation::Checkpoint(batch) = operation {
            return match self.restore_first_add(caller) {
                Ok(_) => self.checkpoint_member_debt(batch, caller, rng),
                // An unfinished membership change still owns the live state, or
                // another reader has the archive. The outbox has not been
                // touched yet. `checkpoint_member_debt` names the same two.
                Err(AppError::ChatV2RegistryBusy | AppError::ChatV2ArchiveBusy) => {
                    Ok(FounderDebtOutcome::Returned {
                        batch,
                        refusal: MemberOutboxRefusal::Busy,
                    })
                }
                Err(error) => Err(error),
            };
        }
        self.restore_first_add(caller)?;
        let original = &self.selection;
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        let sdk = self.sdk.as_ref().ok_or_else(refused)?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let founder = self
            .source
            .data()
            .genesis_public_data()
            .admission_data()
            .admission_id();
        let (mount_scope, payment) = self.work.recovered_founder_resources(SEND_FEE)?;
        let result = self
            .work
            .with_recovered_founder_store(original, &self.source, |store| {
                let mount = store.member_outbox_mount()?;
                let key = member_outbox_key(store)?;
                let Some(batch) = mount
                    .read_publication_debt(store, self.outbox_context()?, &key, founder, rng)
                    // Nothing has been sent, so a locked outbox or a short
                    // account may be tried again.
                    .map_err(|error| receive_refusal(V2MemberSaveRefusal::from(&error)))?
                else {
                    return Ok(FounderDebtOutcome::Idle);
                };
                let item = &batch.items()[0];
                if item.class() != MemberDebtClass::Publishable
                    || item.admission() != founder
                    || caller.is_cancelled()
                {
                    return Err(refused());
                }
                let submission = sdk.prepare_member_submission(
                    verifier,
                    mesh,
                    item.action().spec().realm.channel(),
                    item.original_bytes(),
                    mount_scope,
                    rng,
                )?;
                if !submission.is_current_cached() {
                    return Err(refused());
                }
                Ok(FounderDebtOutcome::Prepared {
                    submission,
                    batch,
                    fee: payment,
                })
            })?;
        self.restore_first_add(caller)?;
        Ok(result)
    }

    /// Record that a submitted message was sent. `ChatV2RegistryBusy` leaves
    /// the receipt with the caller for a later try, and means that nothing was
    /// written. A receipt of another mount and a cancelled one are refused and
    /// also stay with the caller, but no later try can use them. So only the
    /// error says whether to try again, never the slot alone. Success and every
    /// other refusal consume the receipt.
    pub fn checkpoint_member_publication(
        &mut self,
        receipt: &mut Option<NativeTextColdFounderPublicationReceipt>,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<u64, AppError> {
        let retained = receipt.as_ref().ok_or_else(refused)?;
        if !Arc::ptr_eq(&retained.original, &self.selection.network)
            || retained.signal.is_cancelled()
        {
            return Err(refused());
        }
        let NativeTextColdFounderPublicationReceipt {
            batch,
            original,
            signal: sent,
        } = receipt.take().ok_or_else(refused)?;
        let (_owner, lifetime) = watch::channel(());
        let signal = caller.clone().with_authority(Arc::new(IngressScope {
            lifetime,
            mount: sent.clone(),
            caller: caller.clone(),
        }));
        // The receipt is used up from here on, and a registry held after the
        // work can hide a checkpoint that was already written. Only the
        // returned batch below may still promise the caller a later try.
        let outcome = self
            .run_member_debt(FounderDebtOperation::Checkpoint(batch), &signal, rng)
            .map_err(|error| match error {
                AppError::ChatV2RegistryBusy => refused(),
                error => error,
            })?;
        match outcome {
            FounderDebtOutcome::Checkpointed(front) => Ok(front),
            FounderDebtOutcome::Returned { batch, refusal: _ } => {
                *receipt = Some(NativeTextColdFounderPublicationReceipt {
                    batch,
                    original,
                    signal: sent,
                });
                Err(AppError::ChatV2RegistryBusy)
            }
            FounderDebtOutcome::Idle | FounderDebtOutcome::Prepared { .. } => Err(refused()),
        }
    }

    fn checkpoint_member_debt(
        &self,
        batch: MemberDebtBatch,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderDebtOutcome, AppError> {
        // The batch stays outside the closure, because the registry can be held
        // before the closure runs. The mount takes the batch before its first
        // write and leaves it only after a momentary refusal. So a batch that is
        // still here always means that nothing was written.
        let mut batch = Some(batch);
        let result =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if caller.is_cancelled() {
                        return Err(refused());
                    }
                    let mount = store.member_outbox_mount()?;
                    let key = member_outbox_key(store)?;
                    let saved = mount.checkpoint_publication_debt(
                        store,
                        self.outbox_context()?,
                        &key,
                        &mut batch,
                        rng,
                        || !caller.is_cancelled(),
                    );
                    match saved {
                        Ok(saved) => Ok(Ok(saved.front)),
                        Err(MemberOutboxError::Refused(refusal)) => Ok(Err(refusal)),
                        Err(_) => Err(refused()),
                    }
                });
        match (result, batch) {
            (Ok(Ok(front)), _) => Ok(FounderDebtOutcome::Checkpointed(front)),
            (Ok(Err(refusal)), Some(batch)) => Ok(FounderDebtOutcome::Returned { batch, refusal }),
            (Err(AppError::ChatV2RegistryBusy | AppError::ChatV2ArchiveBusy), Some(batch)) => {
                Ok(FounderDebtOutcome::Returned {
                    batch,
                    refusal: MemberOutboxRefusal::Busy,
                })
            }
            (Ok(Err(_)), None) => Err(refused()),
            (Err(error), _) => Err(error),
        }
    }
}
