//! Native founder publication of the original durable ordinary outbox debt.
catcoms_rt::redacted_debug! {
    [T: MeshTransport, R: CryptoRngCore] NativeTextFounderMemberPublication<T, R>;
    [T: MeshTransport, R: CryptoRngCore] NativeTextFounderMemberPublicationReceipt<T, R>;
}

use super::*;
use crate::store::persistence::v2_member_outbox::{MemberDebtBatch, MemberOutboxError};
use crate::store::persistence::v2_member_transport::{FounderDebtOperation, FounderDebtOutcome};
use catcoms_rt::{PublishOnceError, PublishSubmission, RequestAuthority};
use catcoms_sync::owner_v2::PreparedV2MemberSubmission;

struct Custody {
    _work: SourceWork,
    _end: retirement::PreparationEnd,
    _fee: CatalogReadReservation,
}

impl std::fmt::Debug for Custody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FounderPublicationCustody")
            .finish_non_exhaustive()
    }
}

#[must_use = "the saved message remains pending until the original mesh submits it"]
pub struct NativeTextFounderMemberPublication<T: MeshTransport, R: CryptoRngCore> {
    submission: PreparedV2MemberSubmission,
    receipt: NativeTextFounderMemberPublicationReceipt<T, R>,
    signal: RequestCancellation,
}

#[must_use = "the acknowledgement must checkpoint the original outbox"]
pub struct NativeTextFounderMemberPublicationReceipt<T: MeshTransport, R: CryptoRngCore> {
    batch: MemberDebtBatch,
    row: NativeTextRuntimeSelection<T, R>,
    original: RequestCancellation,
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextFounderMemberPublicationReceipt<T, R> {
    /// The chat row whose shown state this checkpoint can change. An edit or a
    /// deletion settles on the message it changed, not under its own ID.
    pub fn projection_target_data(&self) -> Option<catcoms_replication::chat::ActionId> {
        let action = self.batch.items().first()?.action();
        Some(action.spec().body.create().unwrap_or_else(|| action.id()))
    }
}

#[derive(Debug)]
struct CheckpointScope {
    original: RequestCancellation,
    caller: RequestCancellation,
}

#[async_trait::async_trait]
impl RequestAuthority for CheckpointScope {
    fn authorized(&self) -> bool {
        !self.original.is_cancelled() && !self.caller.is_cancelled()
    }

    async fn revoked(&self) {
        let (mut original, mut caller) = (self.original.clone(), self.caller.clone());
        tokio::select! {
            _ = original.cancelled() => {},
            _ = caller.cancelled() => {},
        }
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextFounderMemberPublication<T, R> {
    pub async fn submit(
        self,
    ) -> Result<Option<NativeTextFounderMemberPublicationReceipt<T, R>>, catcoms_sync::SyncError>
    {
        let Self {
            submission,
            mut receipt,
            signal,
        } = self;
        let submitted = submission.submit(signal).await?;
        if receipt.original.is_cancelled() {
            return Err(PublishOnceError::Revoked.into());
        }
        match submitted {
            PublishSubmission::Duplicate => Ok(None),
            PublishSubmission::Submitted => {
                receipt
                    .batch
                    .record_submitted(0)
                    .map_err(|_| catcoms_sync::SyncError::JoinRejected)?;
                Ok(Some(receipt))
            }
        }
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextMemberPreparation<T, R> {
    pub fn prepare_founder_member_publication(
        mut self,
        caller: RequestCancellation,
    ) -> Result<Option<NativeTextFounderMemberPublication<T, R>>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.require_current()?;
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        if self.row.founder_publication_is_idle() {
            // Before the Add installs, wait for the next publication turn.
            // An installed warm host with an unbound lane has no saved debt.
            return Ok(None);
        }
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let signal =
            connected::constrain_founder_transport(self.scope.clone(), source, caller, None);
        if signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let row = self.row.clone();
        let work = self.work.take().ok_or(Refusal::Unavailable)?;
        let end = self._end.take().ok_or(Refusal::Unavailable)?;
        let result = self
            .finish_prepared((cell, keys))?
            .run_founder_member_debt(FounderDebtOperation::Prepare, &signal)?;
        match result {
            FounderDebtOutcome::Prepared {
                submission,
                batch,
                fee,
            } => {
                let original = signal.clone();
                let signal = signal.retain_custody(Arc::new(Custody {
                    _work: work,
                    _end: end,
                    _fee: fee,
                }));
                Ok(Some(NativeTextFounderMemberPublication {
                    submission,
                    receipt: NativeTextFounderMemberPublicationReceipt {
                        batch,
                        row,
                        original,
                    },
                    signal,
                }))
            }
            FounderDebtOutcome::Idle => Ok(None),
            FounderDebtOutcome::Checkpointed(_) | FounderDebtOutcome::Returned { .. } => {
                Err(Refusal::Failed)
            }
        }
    }

    /// Record that a submitted message was sent, under a fresh capture of the
    /// same original row. This serves a fresh and a recovered founder.
    ///
    /// Another reader can briefly occupy the metadata slot, the runtime or the
    /// outbox, or use up the payment pool. `Busy` means exactly that nothing
    /// was recorded and the receipt is still with the caller, who can capture
    /// the row again and retry. Losing it would leave the sent message in the
    /// outbox, to be sent a second time.
    ///
    /// The receipt is moved out for the attempt itself, and only the same batch
    /// can restore it. One receipt can therefore never drive two checkpoints.
    pub fn checkpoint_founder_member_publication(
        self,
        receipt: &mut Option<NativeTextFounderMemberPublicationReceipt<T, R>>,
        caller: &RequestCancellation,
    ) -> Result<u64, V2MemberSaveRefusal> {
        let retained = receipt.as_ref().ok_or(V2MemberSaveRefusal::Stale)?;
        if !self.row.same_original(&retained.row) {
            return Err(V2MemberSaveRefusal::Stale);
        }
        let scope = caller.clone().with_authority(Arc::new(CheckpointScope {
            original: retained.original.clone(),
            caller: caller.clone(),
        }));
        if scope.is_cancelled() {
            return Err(V2MemberSaveRefusal::Cancelled);
        }
        let job = self.finish()?;
        let NativeTextFounderMemberPublicationReceipt {
            batch,
            row,
            original,
        } = receipt.take().ok_or(V2MemberSaveRefusal::Stale)?;
        match job.run_founder_member_debt(FounderDebtOperation::Checkpoint(batch), &scope) {
            Ok(FounderDebtOutcome::Checkpointed(front)) => Ok(front),
            Ok(FounderDebtOutcome::Returned { batch, refusal }) => {
                *receipt = Some(NativeTextFounderMemberPublicationReceipt {
                    batch,
                    row,
                    original,
                });
                Err(V2MemberSaveRefusal::from(&MemberOutboxError::from(refusal)))
            }
            Ok(FounderDebtOutcome::Idle | FounderDebtOutcome::Prepared { .. }) => {
                Err(V2MemberSaveRefusal::Failed)
            }
            // The receipt is spent. `Busy` would promise that it is not.
            Err(V2MemberSaveRefusal::Busy) => Err(V2MemberSaveRefusal::Failed),
            Err(refusal) => Err(refusal),
        }
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextMemberJob<T, R> {
    fn run_founder_member_debt(
        mut self,
        operation: FounderDebtOperation,
        caller: &RequestCancellation,
    ) -> Result<FounderDebtOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.inner
            .require_current()
            .map_err(|_| Refusal::Unavailable)?;
        let inner = &mut self.inner;
        let body = inner.loan.body.as_mut().ok_or(Refusal::Unavailable)?;
        let rng = body.rng.as_mut().ok_or(Refusal::Unavailable)?;
        let result = if let Some(founder) = body.recovered_founder.as_mut() {
            founder
                .run_member_debt(operation, caller, rng)
                .map_err(|error| Refusal::from_store(&error, Refusal::Failed))
        } else {
            body.work.run_founder_member_debt(
                body.driver.as_mut().ok_or(Refusal::Unavailable)?,
                operation,
                caller,
                rng,
                &mut inner.keys,
            )
        };
        inner.loan.recorded = true;
        self.inner
            .require_current()
            .map_err(|_| Refusal::Cancelled)?;
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        result
    }
}
