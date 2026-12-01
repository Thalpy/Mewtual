//! Original source attachment for a one-row local departure.
use super::*;
use crate::store::critical_namespaces::local_departure_namespace::{DepartureTarget, Role};
use crate::store::persistence::governance_layout::joined::local_departure::PreparedLocalDeparture;
use crate::store::NativeUiInvocationMetadata;

/// Short capture from the real selection and separately paid physical owner.
/// It performs no IO and grants no permission to write a claim.
pub struct NativeTextLocalDepartureCapture {
    target: DepartureTarget,
    original: Arc<retirement::Control>,
    work: SourceWork,
    command: NativeTextSourceCommand,
    row: OriginalRowFence,
    _credit: NativeUiInvocationMetadata,
}

enum OriginalRowFence {
    Founder(catcoms_rt::NativeChatSourceClose),
    Joined(NativeTextJoinedRowSelection),
}

impl OriginalRowFence {
    fn is_live(&self) -> bool {
        match self {
            Self::Founder(close) => close.is_open(),
            Self::Joined(selection) => selection.is_current_cached(),
        }
    }
}

impl std::fmt::Debug for NativeTextLocalDepartureCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextLocalDepartureCapture")
            .finish_non_exhaustive()
    }
}

/// One exact sealed claim. The capture retains physical custody but holds no
/// metadata slot and cannot keep the source-drain counter busy.
pub struct NativeTextPreparedLocalDeparture {
    plan: PreparedLocalDeparture,
    capture: NativeTextLocalDepartureCapture,
}

impl std::fmt::Debug for NativeTextPreparedLocalDeparture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextPreparedLocalDeparture")
            .finish_non_exhaustive()
    }
}

/// Owns the one plan that passed final admission and its original retirement.
/// General vault shutdown cannot enter this cut or supply a different plan.
pub struct NativeTextAdmittedLocalDeparture<T: MeshTransport, R: CryptoRngCore> {
    prepared: Option<NativeTextPreparedLocalDeparture>,
    retirement: DepartureRetirement<T, R>,
}

impl<T: MeshTransport, R: CryptoRngCore> std::fmt::Debug
    for NativeTextAdmittedLocalDeparture<T, R>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeTextAdmittedLocalDeparture")
            .finish_non_exhaustive()
    }
}

enum DepartureRetirement<T: MeshTransport, R: CryptoRngCore> {
    Captured(NativeTextSourceRetirementPreparation<T, R>),
    Draining(Box<NativeTextSourceRetirement<T, R>>),
}

/// The original source drain completed and storage verified its durable
/// terminal catalog. Native must still check its original table incarnation.
#[derive(Debug)]
pub struct NativeTextLocalDepartureReceipt {
    row: u64,
}

impl NativeTextLocalDepartureReceipt {
    pub(super) fn new(row: u64) -> Self {
        Self { row }
    }

    pub fn row_data(&self) -> u64 {
        self.row
    }
}

impl NativeTextLocalDepartureCapture {
    /// Outside native guards, preflight the exact supported disk selection.
    /// No name changes until the admitted worker proves its original drain.
    pub fn finish(
        self,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextPreparedLocalDeparture, AppError> {
        let work = self.work.metadata().ok_or_else(|| {
            // A live physical owner can be waiting on another short
            // registry read. No claim has been selected at this point.
            if self.work.is_live_cached() {
                AppError::ChatV2RegistryBusy
            } else {
                refused()
            }
        })?;
        let plan = work.local_departure(|store| store.prepare_local_departure(self.target, rng))?;
        Ok(NativeTextPreparedLocalDeparture {
            plan,
            capture: self,
        })
    }
}

impl NativeTextPreparedLocalDeparture {
    pub(super) fn is_for(&self, original: &Arc<retirement::Control>) -> bool {
        Arc::ptr_eq(original, &self.capture.original)
    }

    pub(super) fn row_data(&self) -> u64 {
        self.capture.target.row
    }

    pub(super) fn work(&self) -> &SourceWork {
        &self.capture.work
    }

    pub(super) fn commit(&self, store: &crate::store::ServerStore) -> Result<(), AppError> {
        self.plan.commit(store)
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextAdmittedLocalDeparture<T, R> {
    /// Run outside all native guards. A pending source or metadata slot
    /// keeps this same owned job. After the storage cut starts, reconcile
    /// any refusal through the original cold opening path.
    pub fn try_finish(&mut self) -> Result<Option<NativeTextLocalDepartureReceipt>, AppError> {
        if let DepartureRetirement::Captured(capture) = &mut self.retirement {
            match capture.finish_retained() {
                Ok(draining) => {
                    // This is outside native guards. The original capture
                    // control pays for the same bounded collection and rows.
                    self.retirement = DepartureRetirement::Draining(Box::new(draining));
                }
                Err(NativeTextSourceRetirementRefusal::Busy) => return Ok(None),
                Err(NativeTextSourceRetirementRefusal::Unknown) => return Err(refused()),
            }
        }
        let DepartureRetirement::Draining(draining) = &mut self.retirement else {
            unreachable!("the checked capture advances above");
        };
        draining.try_commit_local_departure(&mut self.prepared)
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextSources<T, R> {
    /// Keep the independently paid credit outside the native guard on refusal.
    pub fn capture_founder_local_departure(
        &self,
        command: &mut Option<NativeTextSourceCommand>,
        selection: &NativeTextRuntimeSelection<T, R>,
        credit: &mut Option<NativeUiInvocationMetadata>,
    ) -> Result<NativeTextLocalDepartureCapture, AppError> {
        let selection = &selection.original;
        if !Arc::ptr_eq(&selection.scope, &self.scope)
            || selection.runtime.strong_count() == 0
            || !selection.source_close.is_open()
        {
            return Err(refused());
        }
        self.capture_local_departure(
            command,
            DepartureTarget {
                role: Role::Founder,
                row: selection.status.id,
                identity: selection.status.identity,
                context: selection.invocation,
            },
            OriginalRowFence::Founder(selection.source_close.clone()),
            credit,
        )
    }

    /// The storage preflight also proves there is no installed rejoin or
    /// alternative archive profile. A joined selection alone cannot tell.
    pub fn capture_joined_local_departure(
        &self,
        command: &mut Option<NativeTextSourceCommand>,
        selection: &NativeTextJoinedRowSelection,
        credit: &mut Option<NativeUiInvocationMetadata>,
    ) -> Result<NativeTextLocalDepartureCapture, AppError> {
        let target = selection
            .local_departure_target(&self.scope)
            .ok_or_else(refused)?;
        self.capture_local_departure(
            command,
            target,
            OriginalRowFence::Joined(selection.clone()),
            credit,
        )
    }

    fn capture_local_departure(
        &self,
        command: &mut Option<NativeTextSourceCommand>,
        target: DepartureTarget,
        row: OriginalRowFence,
        credit: &mut Option<NativeUiInvocationMetadata>,
    ) -> Result<NativeTextLocalDepartureCapture, AppError> {
        self.require_command(command.as_ref().ok_or_else(refused)?)?;
        let work = self
            .work
            .for_local_departure(credit.as_ref().ok_or_else(refused)?)
            .ok_or_else(refused)?;
        Ok(NativeTextLocalDepartureCapture {
            target,
            original: self.retirement.clone(),
            work,
            command: command.take().expect("checked outside native guards"),
            row,
            _credit: credit.take().expect("checked outside native guards"),
        })
    }

    /// Final Root edge. The trusted desktop first registers the owned
    /// departure under its session commit guard and checks the table row.
    /// The returned negative capture closes this source before the first wait.
    pub fn admit_local_departure(
        &self,
        prepared: &mut Option<NativeTextPreparedLocalDeparture>,
    ) -> Result<NativeTextAdmittedLocalDeparture<T, R>, AppError> {
        let original = prepared.as_ref().ok_or_else(refused)?;
        if !original.is_for(&self.retirement) {
            return Err(refused());
        }
        let capture = self.capture_departure_retirement(&original.capture.command, || {
            original.capture.row.is_live()
        })?;
        Ok(NativeTextAdmittedLocalDeparture {
            prepared: prepared.take(),
            retirement: DepartureRetirement::Captured(capture),
        })
    }
}
