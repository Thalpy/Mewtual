//! Production owners of the member outboxes of ONE physical Store mount.
//!
//! [`MemberOutboxMount`] is installed at most once per physical Store mount, lazily, from the
//! namespace5 layout that this Store's concrete configured handler declared and mounted
//! (`critical_namespaces::member_outbox_layout`). It owns:
//!
//! * the mount's [`MemberOutboxRegistry`] (exclusive per-context owner claims);
//! * the production [`MemberOutboxParentDirectory`], held by the mount's original identity;
//! * a bounded table of per-context [`MemberContextCell`]s, each paid from the independent
//!   member-outbox pool.
//!
//! A cell lives with the Store, not with an operational host. A host dropped or replaced while
//! a save job runs therefore never loses that job's outcome or the exact signed original it was
//! saving: the original sits in the cell for the whole run (recovered-DATA custody), and the job
//! deposits its outcome there before it releases anything.
//!
//! What a cell may hold, and what it must never hold:
//! * the idle exclusive [`MemberOutbox`] owner, or nothing while a running job owns it;
//! * at most ONE request's custody DATA ([`MemberOriginalCustody`]);
//! * NEVER a save-source end, a physical lease or a native commit guard. Those move with the
//!   job and are released by it; parking one here would let dormant DATA hold a close open.
//!
//! Lock order: the Store's mount slot, then a mount's cell table, then one cell. No cell lock
//! is held across another cell's lock, and a job's completion takes only its own cell lock.
//! The final save edge only ever `try_lock`s (Busy instead of waiting).
//!
//! Authority boundary: nothing here grants membership, signing, save or publication rights.
//! Holding a cell or an owner is custody; a save still needs the host's final edge.
use super::data::{
    canonical_member_parents, MemberOutboxContextData, MemberOutboxContextId, MemberReceiptData,
    MemberRequestData, MemberRequestToken, MemberSignedOriginal,
};
use super::engine::history::{MemberHistoryPage, MEMBER_OUTBOX_HISTORY_FEE};
use super::engine::{
    MemberDebtBatch, MemberLookup, MemberOutbox, MemberOutboxError, MemberOutboxOpen,
    MemberOutboxParentDirectory, MemberOutboxQuota, MemberOutboxRefusal, MemberOutboxRegistry,
    MemberSavedOriginal, MEMBER_OUTBOX_CHECKPOINT_FEE, MEMBER_OUTBOX_DEBT_FEE,
    MEMBER_OUTBOX_LOOKUP_FEE, MEMBER_OUTBOX_OWNER_FEE, MEMBER_OUTBOX_RECOVERY_FEE,
};
use super::transaction::{MemberCheckpointSaved, PreparedMemberAppend};
use crate::store::critical_namespaces::member_outbox_layout::{
    MAX_BASE_PATH, MAX_MEMBER_OUTBOX_CONTEXTS, MEMBER_OUTBOX_SLOT_FEE,
};
use crate::store::critical_namespaces::member_outbox_namespace_codec::MemberOutboxCapabilityData;
use crate::store::critical_namespaces::read_pool::{
    CatalogReadReservation, CriticalCatalogReadPool,
};
use crate::store::critical_namespaces::refused;
use crate::store::ServerStore;
use crate::AppError;
use catcoms_replication::chat::owner_facts::OwnerFactId;
use catcoms_replication::chat::{ActionId, MAX_GROUP_ID_BYTES, MAX_PARENTS};
use catcoms_rt::{CryptoRngCore, RequestCancellation};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use zeroize::Zeroizing;

/// The key the member-outbox engine is given: this vault's database key, exactly as the
/// documented format specifies (`CHAT-V2-MEMBER-OUTBOX.md`, Formats). Control files derive
/// their own member-outbox keys from it inside the engine; immutable objects use the shared
/// private chat page crypto, separated from other page families by their role tag and context
/// ID. PERSISTENCE FORMAT: passing any other key makes existing outboxes unreadable (refused
/// as `Incomplete`, never treated as empty).
pub(in crate::store) fn member_outbox_key(
    store: &ServerStore,
) -> Result<Zeroizing<[u8; 32]>, AppError> {
    Ok(Zeroizing::new(store.keys.db_key()?))
}

/// Retained per-mount metadata on the member pool: the mount itself, its bounded cell table
/// and the held parent path. Each context's cell additionally pays
/// [`MEMBER_OUTBOX_SLOT_FEE`]. A logical inventory, not an allocator/RSS figure.
pub(in crate::store) const MEMBER_OUTBOX_MOUNT_FEE: usize =
    2 * std::mem::size_of::<MemberOutboxMount>()
        + MAX_MEMBER_OUTBOX_CONTEXTS * std::mem::size_of::<Arc<MemberContextCell>>()
        + MAX_BASE_PATH
        + 4 * 1024;

/// One serialized phase-1 call's owned context/group and canonical-parent scratch. The
/// initial lookup invoice funds it before cell creation/locking; after locking, this named
/// slot allowance funds it independently of any engine lookup/recovery/preseal payment.
/// Its values must drop BEFORE releasing the cell mutex, so a successor cannot overlap a
/// second scratch allocation on the same slot allowance.
const MEMBER_REQUEST_SCRATCH_BYTES: usize = std::mem::size_of::<MemberOutboxContextData>()
    + MAX_GROUP_ID_BYTES
    + MAX_PARENTS * std::mem::size_of::<ActionId>()
    + std::mem::size_of::<Vec<ActionId>>()
    + 4 * std::mem::size_of::<usize>();

// Keep the existing slot fee unchanged. Account for the actual cell, current lock/Arc
// control, one bounded table/control allowance and serialized scratch separately from the
// 2*MAX_ACTION_BYTES allowance that follows its one retained original after Host Drop.
const MEMBER_CELL_CONTROL_BYTES: usize = std::mem::size_of::<MemberContextCell>()
    + std::mem::size_of::<MutexGuard<'static, MemberContextState>>()
    + 4 * std::mem::size_of::<Arc<MemberContextCell>>()
    + 12 * std::mem::size_of::<usize>()
    + 1024;
const _: () = assert!(
    MEMBER_CELL_CONTROL_BYTES + MEMBER_REQUEST_SCRATCH_BYTES
        <= MEMBER_OUTBOX_SLOT_FEE - 2 * catcoms_replication::chat::MAX_ACTION_BYTES
);

/// The one request whose signed original this Store holds for a context.
pub(in crate::store) enum MemberOriginalCustody {
    /// Presealed and NOT admitted. Admission needs a fresh final edge; dropping it writes
    /// nothing. Its exact original is inside.
    Prepared(Box<PreparedMemberAppend>),
    /// A job owns the exclusive owner and runs (or is about to run) the commit. The exact
    /// original stays HERE so an unwind or an unrun drop cannot lose it.
    Running {
        token: MemberRequestToken,
        original: MemberSignedOriginal,
    },
    /// The outcome is not known: an uncertain run, a lost (unwound) job, or a de-admission
    /// whose original did not match its commit. Recover the owner, then look the token up with
    /// the original's OWN signed request: Hit settles it; Absent re-saves THIS original. Never
    /// sign again for it. `lost` records that the job unwound (diagnostic DATA only).
    Unresolved {
        token: MemberRequestToken,
        original: MemberSignedOriginal,
        lost: bool,
    },
    /// SavedLocal, cached by the job before it released anything. The member lane is told on
    /// the next phase-1 call; the durable entry is authoritative either way.
    Saved(MemberReceiptData),
}
impl std::fmt::Debug for MemberOriginalCustody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The kind only: originals, receipts and tokens are private correlation DATA.
        match self {
            Self::Prepared(_) => f.write_str("Prepared"),
            Self::Running { .. } => f.write_str("Running"),
            Self::Unresolved { lost, .. } => write!(f, "Unresolved {{ lost: {lost} }}"),
            Self::Saved(_) => f.write_str("Saved"),
        }
    }
}
impl MemberOriginalCustody {
    pub(in crate::store) fn token(&self) -> MemberRequestToken {
        match self {
            Self::Prepared(prepared) => prepared.admission_facts().token,
            Self::Running { token, .. } | Self::Unresolved { token, .. } => *token,
            Self::Saved(receipt) => receipt.token,
        }
    }
}

/// One context's state on this mount. Field order is Drop order: the owner (and its claim)
/// before the custody DATA.
#[derive(Default)]
pub(in crate::store) struct MemberContextState {
    /// The idle exclusive owner. `None`: not opened yet on this mount, moved into a running
    /// job, or dropped by an unwound job (the next phase-1 call reopens and recovers).
    pub(in crate::store) owner: Option<MemberOutbox>,
    pub(in crate::store) custody: Option<MemberOriginalCustody>,
}

/// A context's Store-scoped cell. Shared (by `Arc`) only with the job that is running for it;
/// no Store, host or SDK backlink is reachable from here.
pub(in crate::store) struct MemberContextCell {
    context: MemberOutboxContextId,
    state: Mutex<MemberContextState>,
    // LAST: the slot payment outlives every value the state above holds.
    _slot: CatalogReadReservation,
}
impl std::fmt::Debug for MemberContextCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberContextCell").finish_non_exhaustive()
    }
}
impl MemberContextCell {
    /// Strict read: a poisoned cell refuses. Diagnostics only.
    pub(in crate::store) fn lock(&self) -> Result<MutexGuard<'_, MemberContextState>, AppError> {
        self.state.lock().map_err(|_| refused())
    }
    /// Phase 1 (which may block): recover a poisoned cell instead of disabling the context for
    /// the Store's life. Every write to the state is a single assignment and phase 1 keeps
    /// custody in place across lane and IO calls, so a panic that poisoned the cell left it
    /// either intact or with one in-hand original gone (crash-equivalent). The lane then still
    /// holds that token Lent with no custody, and the next call retires the token after an
    /// exact Absent lookup instead of signing again.
    pub(in crate::store) fn lock_recovering(&self) -> MutexGuard<'_, MemberContextState> {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.state.clear_poison();
        guard
    }
    /// The final edge never waits: `Ok(None)` means another holder (Busy).
    pub(in crate::store) fn try_lock(
        &self,
    ) -> Result<Option<MutexGuard<'_, MemberContextState>>, AppError> {
        match self.state.try_lock() {
            Ok(guard) => Ok(Some(guard)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Poisoned(_)) => Err(refused()),
        }
    }
    /// Completion and de-admission ONLY: depositing a job's exact DATA is never refused, even
    /// into a poisoned cell. Never used to admit: the final edge's [`Self::try_lock`] refuses a
    /// poisoned cell, and the next phase-1 call ([`Self::lock_recovering`]) reads the outcome.
    pub(in crate::store) fn lock_for_completion(&self) -> MutexGuard<'_, MemberContextState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The member-outbox production owners of one physical Store mount. See the module docs.
pub(in crate::store) struct MemberOutboxMount {
    registry: MemberOutboxRegistry,
    parent: MemberOutboxParentDirectory,
    capability: MemberOutboxCapabilityData,
    pool: CriticalCatalogReadPool,
    quota: MemberOutboxQuota,
    max_contexts: usize,
    // The physical mount this table was installed on, and that mount's liveness negative.
    // Compared by identity; neither is a permission.
    store_mount: Arc<()>,
    negative: RequestCancellation,
    cells: Mutex<Vec<Arc<MemberContextCell>>>,
    // LAST: the table's metadata payment outlives every cell reference above.
    _fee: CatalogReadReservation,
}
impl std::fmt::Debug for MemberOutboxMount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberOutboxMount").finish_non_exhaustive()
    }
}

impl MemberOutboxMount {
    /// Actual member account for bounded pressure regressions; never a source/native grant.
    #[cfg(all(test, windows))]
    pub(in crate::store) fn pool_for_test(&self) -> CriticalCatalogReadPool {
        self.pool.clone()
    }

    /// The mounted namespace5 capability (vault, Current3 root, descriptor). DATA only.
    pub(in crate::store) fn capability(&self) -> MemberOutboxCapabilityData {
        self.capability
    }

    /// Reserve and validate one invoice on the independent member-outbox pool.
    pub(in crate::store) fn pay(&self, fee: usize) -> Result<CatalogReadReservation, AppError> {
        let payment = self.pool.try_reserve(fee)?;
        payment.validate(&self.pool, fee)?;
        Ok(payment)
    }

    /// Cached negatives only: no IO, no lock, no wait. The table must belong to THIS physical
    /// mount and that mount must still be live.
    pub(in crate::store) fn require_live(&self, store: &ServerStore) -> Result<(), AppError> {
        if self.negative.is_cancelled() || !Arc::ptr_eq(&self.store_mount, &store.registry_mount())
        {
            return Err(refused());
        }
        Ok(())
    }

    /// The cell of `context`, creating it (bounded by the policy, paid first) if this mount
    /// has none yet. Cells are never removed during the mount's life. A short account is
    /// reported as `Payment`, so a caller can tell it from a lasting refusal.
    pub(in crate::store) fn cell(
        &self,
        context: MemberOutboxContextId,
    ) -> Result<Arc<MemberContextCell>, MemberOutboxError> {
        let mut cells = self.cells.lock().map_err(|_| refused())?;
        if let Some(cell) = cells.iter().find(|cell| cell.context == context) {
            return Ok(cell.clone());
        }
        if cells.len() >= self.max_contexts {
            return Err(refused().into());
        }
        let slot = self
            .pay(MEMBER_OUTBOX_SLOT_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let cell = Arc::new(MemberContextCell {
            context,
            state: Mutex::new(MemberContextState::default()),
            _slot: slot,
        });
        cells.push(cell.clone());
        Ok(cell)
    }

    /// An EXISTING cell only; the final edge never creates one and never waits (`Ok(None)` is
    /// "absent or busy").
    pub(in crate::store) fn existing_cell(
        &self,
        context: MemberOutboxContextId,
    ) -> Result<Option<Arc<MemberContextCell>>, AppError> {
        match self.cells.try_lock() {
            Ok(cells) => Ok(cells.iter().find(|cell| cell.context == context).cloned()),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Poisoned(_)) => Err(refused()),
        }
    }

    /// A read-only warm Add negative. A missing slot is distinct from a busy
    /// table. An unreconciled Saved receipt also keeps the original occupied.
    pub(in crate::store) fn require_context_quiescent(
        &self,
        context: MemberOutboxContextId,
    ) -> Result<(), AppError> {
        let cells = self.cells.try_lock().map_err(|_| refused())?;
        if let Some(cell) = cells.iter().find(|cell| cell.context == context) {
            let state = cell.try_lock()?.ok_or_else(refused)?;
            if state.custody.is_some()
                || state
                    .owner
                    .as_ref()
                    .is_some_and(MemberOutbox::needs_recovery)
            {
                return Err(refused());
            }
        }
        Ok(())
    }

    /// Open (creating it if needed) the namespace of `context`, completing or preserving any
    /// interrupted work, under this mount's registry and production parent. Pays the owner's
    /// retained metadata and the open/recovery work invoice first; holds the Store's physical
    /// lease through every open/recovery write.
    pub(in crate::store) fn open_owner(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<MemberOutbox, MemberOutboxError> {
        self.open_owner_for(store, context, key, rng, true)
    }

    fn open_owner_for(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        rng: &mut dyn CryptoRngCore,
        create: bool,
    ) -> Result<MemberOutbox, MemberOutboxError> {
        // A logical payment shortfall is a retryable Payment refusal, never an IO failure.
        let metadata = self
            .pay(MEMBER_OUTBOX_OWNER_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let work = self
            .pay(MEMBER_OUTBOX_RECOVERY_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let lease = store._session.retain_for_physical_work();
        MemberOutbox::open(
            MemberOutboxOpen {
                registry: &self.registry,
                parent: &self.parent,
                context,
                quota: self.quota,
                create,
                pool: &self.pool,
                metadata,
                work,
                lease,
            },
            key,
            rng,
        )
    }

    /// Historical request lookup in the original context. It uses the same
    /// exclusive cell and recovery as saves, without creating a namespace.
    pub(in crate::store) fn lookup_existing(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        request: &MemberRequestData<'_>,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<MemberReceiptData>, MemberOutboxError> {
        self.require_live(store)?;
        let id = context.id();
        let payment = self
            .pay(MEMBER_OUTBOX_LOOKUP_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let parents = canonical_member_parents(request.body, request.parents)?;
        let request = MemberRequestData {
            token: request.token,
            channel: request.channel,
            parents: &parents,
            body: request.body,
        };
        request.digest(id)?;
        self.with_existing_outbox(store, context, key, rng, |state, _| {
            let has_original = state
                .custody
                .as_ref()
                .is_some_and(|value| value.token() == request.token);
            match state
                .owner
                .as_ref()
                .ok_or(MemberOutboxRefusal::Incomplete)?
                .lookup(key, &request, payment)?
            {
                MemberLookup::Hit(hit) => Ok(Some(*hit.receipt())),
                MemberLookup::Conflict(other) => {
                    Err(MemberOutboxRefusal::TokenConflict(other).into())
                }
                MemberLookup::Absent if !has_original => Ok(None),
                MemberLookup::Absent => Err(MemberOutboxRefusal::Incomplete.into()),
            }
        })
        .map(Option::flatten)
    }

    /// Serve hints only from an already installed clean owner. Remote reads
    /// cannot initialize an outbox, finish an interrupted write, or take over
    /// a local save. The same physical selection is required after the read.
    pub(in crate::store) fn read_selected_history_page(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextId,
        key: &[u8; 32],
        range: (u64, Option<u64>),
        maximum: usize,
    ) -> Result<MemberHistoryPage, MemberOutboxError> {
        self.require_live(store)?;
        let cell = self
            .existing_cell(context)?
            .ok_or(MemberOutboxRefusal::Busy)?;
        let state = cell.try_lock()?.ok_or(MemberOutboxRefusal::Busy)?;
        let owner = state.owner.as_ref().ok_or(MemberOutboxRefusal::Busy)?;
        if owner.context_id() != context {
            return Err(MemberOutboxRefusal::Foreign.into());
        }
        let payment = self
            .pay(MEMBER_OUTBOX_HISTORY_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let page = owner.history_page(key, range.0, range.1, maximum, payment)?;
        self.require_live(store)?;
        Ok(page)
    }

    /// Read a selected action without opening, repairing, or changing an
    /// outbox. An unsettled owner cannot establish local coverage.
    pub(in crate::store) fn read_selected_history_action(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextId,
        key: &[u8; 32],
        action: ActionId,
    ) -> Result<Option<MemberSavedOriginal>, MemberOutboxError> {
        self.require_live(store)?;
        let Some(cell) = self.existing_cell(context)? else {
            return Ok(None);
        };
        let state = cell.try_lock()?.ok_or(MemberOutboxRefusal::Busy)?;
        let owner = state.owner.as_ref().ok_or(MemberOutboxRefusal::Busy)?;
        if owner.context_id() != context {
            return Err(MemberOutboxRefusal::Foreign.into());
        }
        let payment = self
            .pay(MEMBER_OUTBOX_LOOKUP_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let selected = owner.lookup_action_original(key, action, payment)?;
        self.require_live(store)?;
        Ok(selected)
    }

    /// Read a clean selected original without depending on a publication
    /// worker to open the context first. Never repairs, creates, or retains
    /// a cold owner. An exact save or repair keeps its ordinary exclusion.
    pub(in crate::store) fn read_clean_history_action(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        action: ActionId,
    ) -> Result<Option<MemberSavedOriginal>, MemberOutboxError> {
        self.require_live(store)?;
        let id = context.id();
        let cell = self.existing_cell(id)?;
        let state = cell
            .as_ref()
            .map(|cell| {
                cell.try_lock()?
                    .ok_or(MemberOutboxError::from(MemberOutboxRefusal::Busy))
            })
            .transpose()?;
        if state.as_ref().is_some_and(|state| {
            matches!(state.custody, Some(MemberOriginalCustody::Running { .. }))
        }) {
            return Err(MemberOutboxRefusal::Busy.into());
        }
        let lookup = self
            .pay(MEMBER_OUTBOX_LOOKUP_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let _lease = store._session.retain_for_physical_work();
        let result = if let Some(owner) = state.as_ref().and_then(|state| state.owner.as_ref()) {
            if owner.context_id() != id {
                return Err(MemberOutboxRefusal::Foreign.into());
            }
            owner.lookup_clean_selected_action(key, action, lookup)?
        } else {
            if state.as_ref().is_some_and(|state| state.custody.is_some()) {
                return Err(MemberOutboxRefusal::Busy.into());
            }
            let metadata = self
                .pay(MEMBER_OUTBOX_OWNER_FEE)
                .map_err(|_| MemberOutboxRefusal::Payment)?;
            MemberOutbox::lookup_cold_selected_action(
                (&self.registry, &self.parent, context),
                (&self.pool, metadata, lookup),
                (key, action),
            )?
        };
        self.require_live(store)?;
        Ok(result)
    }

    pub(in crate::store) fn read_publication_debt(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        current: OwnerFactId,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<MemberDebtBatch>, MemberOutboxError> {
        let payment = self
            .pay(MEMBER_OUTBOX_DEBT_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        let batch = self.with_existing_outbox(store, context, key, rng, |state, _| {
            state
                .owner
                .as_ref()
                .ok_or(MemberOutboxRefusal::Incomplete)?
                .debt_batch(key, current, 1, payment)
        })?;
        Ok(batch.filter(|batch| !batch.items().is_empty()))
    }

    pub(in crate::store) fn lookup_existing_action(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        action: ActionId,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Option<MemberSavedOriginal>, MemberOutboxError> {
        let payment = self
            .pay(MEMBER_OUTBOX_LOOKUP_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        self.with_existing_outbox(store, context, key, rng, |state, _| {
            state
                .owner
                .as_ref()
                .ok_or(MemberOutboxRefusal::Incomplete)?
                .lookup_action_original(key, action, payment)
        })
        .map(Option::flatten)
    }

    /// Record that the front of the outbox was submitted.
    ///
    /// This deliberately runs while the NEXT message is parked as `Prepared` or `Unresolved`.
    /// A full outbox parks the message it had to refuse, and only a checkpoint can free the
    /// slot that message waits for. Refusing here would leave each waiting on the other, with
    /// the front message sent again and again.
    ///
    /// The parked original is safe because a checkpoint never touches custody, never changes
    /// `next_ordinal`, and never removes a token or action row:
    /// * `Prepared` names the head it was sealed against. Once the head moves,
    ///   `admissible_by` and `admit` refuse it before any IO, and `refresh_prepared` seals the
    ///   SAME original again. The old seal was never written, so it leaves nothing behind.
    /// * `Unresolved` is looked up by its own token before it is sealed again. If its save did
    ///   commit, that entry is found whether or not it has been published since.
    ///
    /// `with_existing_outbox` still refuses a `Running` save and first recovers an owner whose
    /// last write is uncertain. Membership changes need the stricter
    /// [`Self::require_quiescent_for_add`]: they move the governing prefix, not just the head.
    ///
    /// `batch` is the only record that transport accepted the message, so a momentary refusal
    /// must not destroy it. On return the slot still holds it only when nothing was written AND
    /// a later try can pass: an occupied cell, a running save or a missing payment. Success and
    /// every other refusal leave the slot empty. The batch is moved out before the first write,
    /// so it can never reach a second save, not even when that write's outcome is uncertain.
    pub(in crate::store) fn checkpoint_publication_debt(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        batch: &mut Option<MemberDebtBatch>,
        rng: &mut dyn CryptoRngCore,
        is_current: impl Fn() -> bool,
    ) -> Result<MemberCheckpointSaved, MemberOutboxError> {
        let result = (|| -> Result<MemberCheckpointSaved, MemberOutboxError> {
            if batch.is_none() || !is_current() {
                return Err(MemberOutboxRefusal::Stale.into());
            }
            let payment = self
                .pay(MEMBER_OUTBOX_CHECKPOINT_FEE)
                .map_err(|_| MemberOutboxRefusal::Payment)?;
            self.with_existing_outbox(store, context, key, rng, |state, rng| {
                let owner = state
                    .owner
                    .as_ref()
                    .ok_or(MemberOutboxRefusal::Incomplete)?;
                let debt = batch.take().ok_or(MemberOutboxRefusal::Stale)?;
                let prepared = match owner.prepare_checkpoint(key, debt, rng, payment) {
                    Ok(prepared) => prepared,
                    Err(returned) => {
                        // Preparation writes nothing and hands the batch back unchanged.
                        let returned = *returned;
                        *batch = Some(returned.batch);
                        return Err(returned.error);
                    }
                };
                if !is_current() {
                    return Err(MemberOutboxRefusal::Stale.into());
                }
                let owner = state.owner.take().ok_or(MemberOutboxRefusal::Incomplete)?;
                let run = prepared.run(owner, store._session.retain_for_physical_work());
                state.owner = Some(run.owner);
                run.outcome
            })?
            .ok_or_else(|| MemberOutboxRefusal::Incomplete.into())
        })();
        let momentary = matches!(
            &result,
            Err(MemberOutboxError::Refused(
                MemberOutboxRefusal::Busy
                    | MemberOutboxRefusal::NeedsRecovery
                    | MemberOutboxRefusal::Payment
            ))
        );
        if !momentary {
            drop(batch.take());
        }
        result
    }

    /// Use under the original row's exclusive runtime after checking that
    /// no member save End survives. Settle only the exact existing outbox
    /// so an uncertain original cannot silently cross a governing cut.
    pub(in crate::store) fn require_quiescent_for_add(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), MemberOutboxError> {
        self.with_existing_outbox(store, context, key, rng, |state, _| {
            if matches!(
                state.custody,
                Some(MemberOriginalCustody::Prepared(_) | MemberOriginalCustody::Unresolved { .. })
            ) {
                return Err(MemberOutboxRefusal::Busy.into());
            }
            Ok(())
        })?;
        Ok(())
    }

    fn with_existing_outbox<T>(
        &self,
        store: &ServerStore,
        context: MemberOutboxContextData,
        key: &[u8; 32],
        rng: &mut dyn CryptoRngCore,
        run: impl FnOnce(
            &mut MemberContextState,
            &mut dyn CryptoRngCore,
        ) -> Result<T, MemberOutboxError>,
    ) -> Result<Option<T>, MemberOutboxError> {
        self.require_live(store)?;
        let id = context.id();
        let cell = self.cell(id)?;
        let mut state = cell.try_lock()?.ok_or(MemberOutboxRefusal::Busy)?;
        if matches!(state.custody, Some(MemberOriginalCustody::Running { .. })) {
            return Err(MemberOutboxRefusal::Busy.into());
        }
        if state.owner.is_none() {
            match self.open_owner_for(store, context, key, rng, false) {
                Ok(owner) => state.owner = Some(owner),
                Err(error) if matches!(error.refusal(), Some(MemberOutboxRefusal::Absent)) => {
                    if state.custody.is_some() {
                        return Err(MemberOutboxRefusal::Incomplete.into());
                    }
                    self.require_live(store)?;
                    return Ok(None);
                }
                Err(error) => return Err(error),
            }
        }
        let owner = state
            .owner
            .as_mut()
            .filter(|owner| owner.context_id() == id)
            .ok_or(MemberOutboxRefusal::Foreign)?;
        if owner.needs_recovery() {
            self.recover_owner(store, owner, key, rng)?;
        }
        self.require_live(store)?;
        let result = run(&mut state, rng)?;
        self.require_live(store)?;
        Ok(Some(result))
    }

    /// Re-derive an owner's state from its files after an uncertain operation.
    pub(in crate::store) fn recover_owner(
        &self,
        store: &ServerStore,
        owner: &mut MemberOutbox,
        key: &[u8; 32],
        rng: &mut dyn CryptoRngCore,
    ) -> Result<(), MemberOutboxError> {
        let work = self
            .pay(MEMBER_OUTBOX_RECOVERY_FEE)
            .map_err(|_| MemberOutboxRefusal::Payment)?;
        owner.recover(key, rng, store._session.retain_for_physical_work(), work)
    }
}

impl ServerStore {
    /// Install (once per physical mount) or return this Store's member-outbox mount. Requires
    /// the concrete configured namespace5 handler and its validated mounted layout, which the
    /// install re-proves (`MemberOutboxParentDirectory::from_mount`). Later calls check only
    /// cached negatives. Refuses on an opener without the handler.
    pub(in crate::store) fn member_outbox_mount(&self) -> Result<Arc<MemberOutboxMount>, AppError> {
        let policy = self.member_outbox_policy().ok_or_else(refused)?;
        let mut slot = self.member_outbox_mount.lock().map_err(|_| refused())?;
        if let Some(mount) = slot.as_ref() {
            mount.require_live(self)?;
            return Ok(mount.clone());
        }
        policy.require_capacity()?;
        // Nothing is installed yet, so a short account is worth another try. This is not
        // `ChatV2RegistryBusy`: a recovered founder's checkpoint keeps that for a kept receipt.
        let fee = policy
            .pool
            .try_reserve_classified(MEMBER_OUTBOX_MOUNT_FEE, || AppError::ChatV2ArchiveBusy)?;
        fee.validate(&policy.pool, MEMBER_OUTBOX_MOUNT_FEE)?;
        let capability = self
            .member_outbox_layout
            .lock()
            .map_err(|_| refused())?
            .as_ref()
            .ok_or_else(refused)?
            .capability;
        let parent = MemberOutboxParentDirectory::from_mount(self)?;
        let mount = Arc::new(MemberOutboxMount {
            registry: MemberOutboxRegistry::new(),
            parent,
            capability,
            pool: policy.pool.clone(),
            quota: policy.quota,
            max_contexts: policy.max_contexts,
            store_mount: self.registry_mount(),
            negative: self.chat_mount.observer(),
            cells: Mutex::new(Vec::with_capacity(policy.max_contexts)),
            _fee: fee,
        });
        mount.require_live(self)?;
        *slot = Some(mount.clone());
        Ok(mount)
    }

    /// The ALREADY installed mount for the final edge: never installs, never does IO and never
    /// waits (`Ok(None)` is "not installed or busy").
    pub(in crate::store) fn installed_member_outbox_mount(
        &self,
    ) -> Result<Option<Arc<MemberOutboxMount>>, AppError> {
        match self.member_outbox_mount.try_lock() {
            Ok(slot) => match slot.as_ref() {
                Some(mount) => {
                    mount.require_live(self)?;
                    Ok(Some(mount.clone()))
                }
                None => Ok(None),
            },
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Poisoned(_)) => Err(refused()),
        }
    }
}

// The mount is reachable from the Store (shared across threads) and a cell moves with a job
// onto the blocking pool: both must stay thread-safe as their contents evolve.
const _: fn() = || {
    fn shared<T: Send + Sync + 'static>() {}
    shared::<MemberOutboxMount>();
    shared::<MemberContextCell>();
};
