//! Native founder publication of the original durable ordinary outbox debt.
catcoms_rt::redacted_debug! {
    [T: MeshTransport, R: CryptoRngCore] NativeTextFounderMemberPublication<T, R>;
    [T: MeshTransport, R: CryptoRngCore] NativeTextFounderMemberPublicationReceipt<T, R>;
}

use super::*;
use crate::store::persistence::v2_member_outbox::MemberDebtBatch;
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
            FounderDebtOutcome::Checkpointed(_) => Err(Refusal::Failed),
        }
    }

    /// Record that a submitted message was sent, under a fresh capture of the
    /// same original row.
    ///
    /// Another reader can briefly occupy the metadata slot or runtime. Such a
    /// `Busy` leaves the receipt with the caller, who can capture the row again
    /// and retry. Losing it would leave the sent message in the outbox, to be
    /// sent a second time. The receipt is taken only with the runtime loan, so
    /// one receipt can never drive two checkpoints.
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
        let receipt = receipt.take().ok_or(V2MemberSaveRefusal::Stale)?;
        match job
            .run_founder_member_debt(FounderDebtOperation::Checkpoint(receipt.batch), &scope)?
        {
            FounderDebtOutcome::Checkpointed(front) => Ok(front),
            _ => Err(V2MemberSaveRefusal::Failed),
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
                .map_err(|_| Refusal::Failed)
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
