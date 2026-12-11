//! Whole original Source cleanup, distinct from UI-lock key drainage.
//!
//! Native must retain the canonical Sources until this finite worker proves
//! completion, then dispose Sources/facade outside all guards. Dropping a worker
//! relinquishes its single capture slot, never the original bodies or evidence.
use super::*;
use catcoms_rt::NativeChatKeyDrain;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Weak;
const PREPARATIONS_CLOSED: usize = 1 << (usize::BITS - 1);
// Local admission and a single paid joined-chat publication have different
// lifetimes. They share this word with closure so the retiree sees one
// atomic accounting boundary across the handoff to the transport.
const PUBLICATION: usize = PREPARATIONS_CLOSED >> 1;
const PREPARATION_COUNT: usize = PUBLICATION - 1;
const MAX_PREPARATIONS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PreparationRefusal {
    Busy,
    Closed,
}

/// Fee-only collection control. Neither capture acknowledgements nor a future
/// negative observer may retain the collection, an issuer or Physical here.
pub(super) struct Control {
    captured: AtomicBool,
    ui_add_pass: AtomicBool,
    preparations: AtomicUsize,
    _payment: CatalogReadReservation,
}
impl Control {
    pub(super) fn new(payment: CatalogReadReservation) -> Self {
        Self {
            captured: AtomicBool::new(false),
            ui_add_pass: AtomicBool::new(false),
            preparations: AtomicUsize::new(0),
            _payment: payment,
        }
    }
    pub(super) fn try_begin_ui_add_pass(&self) -> Option<UiAddPass<'_>> {
        self.ui_add_pass
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| UiAddPass(&self.ui_add_pass))
    }
    pub(super) fn enter_preparation(
        self: &Arc<Self>,
    ) -> Result<PreparationEnd, PreparationRefusal> {
        self.preparations
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                (value & PREPARATIONS_CLOSED == 0 && (value & PREPARATION_COUNT) < MAX_PREPARATIONS)
                    .then_some(value + 1)
            })
            .map_err(|observed| {
                // Classify the exact refused admission. A later load could
                // see a slot released or a different retirement state.
                if observed & PREPARATIONS_CLOSED != 0 {
                    PreparationRefusal::Closed
                } else {
                    PreparationRefusal::Busy
                }
            })?;
        Ok(PreparationEnd(self.clone()))
    }
    pub(super) fn close_preparations(&self) {
        self.preparations
            .fetch_or(PREPARATIONS_CLOSED, Ordering::SeqCst);
    }
    fn preparations_drained(&self) -> bool {
        self.preparations.load(Ordering::SeqCst) == PREPARATIONS_CLOSED
    }
}

pub(super) struct UiAddPass<'a>(&'a AtomicBool);
impl Drop for UiAddPass<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Admission and closure share one packed atomic: no delayed increment can
/// arrive behind CLOSED+zero. LAST after actual preparation custody leaves.
pub(super) struct PreparationEnd(Arc<Control>);
impl PreparationEnd {
    /// Only an admitted preparation can reserve the one publication. Keep both
    /// guards during signing and setup. On success the mesh retains publication
    /// custody while returning the local preparation to contacts and catch-up.
    pub(super) fn reserve_publication(&self) -> Result<PublicationEnd, PreparationRefusal> {
        self.0
            .preparations
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |state| {
                (state & (PREPARATIONS_CLOSED | PUBLICATION) == 0).then_some(state | PUBLICATION)
            })
            .map_err(|state| {
                if state & PREPARATIONS_CLOSED != 0 {
                    PreparationRefusal::Closed
                } else {
                    PreparationRefusal::Busy
                }
            })?;
        Ok(PublicationEnd(self.0.clone()))
    }
}

/// Kept alongside the frame reservation and original physical SourceWork through
/// the actual publish. A retired collection cannot drain with this bit set.
pub(super) struct PublicationEnd(Arc<Control>);
#[cfg(test)]
impl std::fmt::Debug for PublicationEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PublicationEnd")
    }
}
impl Drop for PublicationEnd {
    fn drop(&mut self) {
        let previous = self
            .0
            .preparations
            .fetch_and(!PUBLICATION, Ordering::SeqCst);
        debug_assert_ne!(previous & PUBLICATION, 0);
    }
}

impl Drop for PreparationEnd {
    fn drop(&mut self) {
        let previous = self.0.preparations.fetch_sub(1, Ordering::SeqCst);
        debug_assert!(previous & PREPARATION_COUNT != 0);
    }
}

#[cfg(test)]
#[test]
fn parked_publication_leaves_two_local_turns_and_still_blocks_source_retirement() {
    let pool = crate::store::CriticalCatalogReadPool::new(4096).unwrap();
    let control = Arc::new(Control::new(pool.try_reserve(4096).unwrap()));
    let preparing = control.enter_preparation().unwrap();
    let poll = control.enter_preparation().unwrap();
    let wire = preparing.reserve_publication().unwrap();
    assert!(matches!(
        poll.reserve_publication(),
        Err(PreparationRefusal::Busy)
    ));
    assert!(matches!(
        control.enter_preparation(),
        Err(PreparationRefusal::Busy)
    ));
    drop(preparing);
    // The governing response still owns its turn. A fresh checked operation
    // can apply it or prepare a member contact without waiting for this send.
    let contact = control.enter_preparation().unwrap();
    assert!(matches!(
        control.enter_preparation(),
        Err(PreparationRefusal::Busy)
    ));
    control.close_preparations();
    assert!(matches!(
        contact.reserve_publication(),
        Err(PreparationRefusal::Closed)
    ));
    drop((poll, contact));
    let (_owner, signal) = tokio::sync::watch::channel(false);
    let submitted =
        catcoms_rt::RequestCancellation::new(signal, None).retain_custody(Arc::new(wire));
    // The transport can serialize the frame and retain just its keepalive.
    // Cancelling or dropping the submitter cannot return this reservation.
    let driver = submitted.keepalive().unwrap();
    drop(submitted);
    assert!(!control.preparations_drained());
    drop(driver);
    assert!(control.preparations_drained());
}

#[cfg(test)]
#[test]
fn preparation_admission_distinguishes_full_from_closed() {
    let pool = crate::store::CriticalCatalogReadPool::new(4096).unwrap();
    let control = Arc::new(Control::new(pool.try_reserve(4096).unwrap()));
    let first = control.enter_preparation().unwrap();
    let second = control.enter_preparation().unwrap();
    assert!(matches!(
        control.enter_preparation(),
        Err(PreparationRefusal::Busy)
    ));
    drop(first);
    let replacement = control.enter_preparation().unwrap();
    control.close_preparations();
    assert!(matches!(
        control.enter_preparation(),
        Err(PreparationRefusal::Closed)
    ));
    assert!(!control.preparations_drained());
    drop((replacement, second));
    assert!(control.preparations_drained());
    assert!(matches!(
        control.enter_preparation(),
        Err(PreparationRefusal::Closed)
    ));
}

pub(super) fn invoice<T: MeshTransport, R: CryptoRngCore>() -> usize {
    2 * std::mem::size_of::<NativeTextSourceRetirement<T, R>>()
        + 2 * std::mem::size_of::<NativeTextSourceRetirementPreparation<T, R>>()
        + std::mem::size_of::<Control>()
        + ui_add_retirement::invoice::<T, R>()
        + join::invoice::<R>()
        // The Weak book can outlive Sources. Its real allocation header and
        // Mutex/Vec metadata stay covered by the capture's Control fee tail.
        + std::mem::size_of::<SourceBook<T, R>>() + 2 * std::mem::size_of::<usize>()
        + 4096 // fixed capture/ack and Arc allocation overlap
}

enum TcpDisposition {
    // Recorded only by examining the genuine present Runtime. Missing Runtime
    // or missing retirement metadata is UNKNOWN, never this negative proof.
    NotPrepared,
    Tracked(catcoms_net::NativeTcpDrain),
    RecoveredDrained,
}
impl TcpDisposition {
    fn drained(&self) -> bool {
        match self {
            Self::NotPrepared | Self::RecoveredDrained => true,
            Self::Tracked(original) => original.is_drained(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destruction {
    NotDestroyed,
    Returned,
    Unwound,
}

/// Canonical metadata stays in the SAME cell after a lost worker/reply. Its TCP
/// observation is fee-only; it cannot keep a transport or Physical alive.
pub(super) struct BodyState {
    sdk_closed: bool,
    tcp: Option<TcpDisposition>,
    destroyed: Destruction,
}
impl BodyState {
    pub(super) fn new() -> Self {
        Self {
            sdk_closed: false,
            tcp: None,
            destroyed: Destruction::NotDestroyed,
        }
    }
    fn complete(&self) -> bool {
        self.sdk_closed
            && self.destroyed != Destruction::NotDestroyed
            && self.tcp.as_ref().is_some_and(TcpDisposition::drained)
    }
}

struct Row<T: MeshTransport, R: CryptoRngCore> {
    cell: Arc<RuntimeCell<T, R>>,
    keys: NativeChatKeyDrain,
}
struct CaptureAck(Arc<Control>);
impl Drop for CaptureAck {
    fn drop(&mut self) {
        self.0.captured.store(false, Ordering::SeqCst);
    }
}

/// A bounded WORK capture, not a metadata-only drain: its cells can still own
/// original SDK/physical resources. Native must keep its canonical Sources too.
/// Never capture, run or destroy this value while holding native/Root writers.
pub struct NativeTextSourceRetirement<T: MeshTransport, R: CryptoRngCore> {
    rows: [Option<Row<T, R>>; MAX_SOURCES],
    mounted_join: Arc<join::MountedJoin<R>>,
    joined_tcp: Arc<super::super::join_tcp::Transport>,
    // LAST: another worker cannot enter until all old cell/key pins are gone.
    _ack: CaptureAck,
}
/// Guard-safe negative capture. It has not yet visited/closed individual RT
/// SourceOwners. Native must keep the SAME canonical Sources until finish and
/// whole drainage; a successful capture alone establishes no SDK/key shutdown.
pub struct NativeTextSourceRetirementPreparation<T: MeshTransport, R: CryptoRngCore> {
    book: Weak<SourceBook<T, R>>,
    #[cfg(test)]
    weak_drop_order: Option<WeakDropOrder>,
    mounted_join: Weak<join::MountedJoin<R>>,
    joined_tcp: Weak<super::super::join_tcp::Transport>,
    // Slot acknowledgement follows real Weak/cell work. Busy has no slot but
    // still owns the unconditional fee-only tail below.
    ack: Option<CaptureAck>,
    // LAST for EVERY capture, including Busy/Unknown. The original weak-book
    // allocation must not outlive the actual CONTROL reservation paying it.
    _control: Arc<Control>,
}

// Field immediately AFTER the actual Weak observes the exact debit's Drop
// flag, including partial-move error returns. It is absent in production.
#[cfg(test)]
struct WeakDropOrder {
    refunded: Arc<AtomicBool>,
    observed: Arc<AtomicBool>,
    covered: Arc<AtomicBool>,
}
#[cfg(test)]
impl Drop for WeakDropOrder {
    fn drop(&mut self) {
        self.covered
            .store(!self.refunded.load(Ordering::SeqCst), Ordering::SeqCst);
        self.observed.store(true, Ordering::SeqCst);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTextSourceRetirementStatus {
    /// Retry the SAME canonical collection. Neither a timer nor an idle key
    /// counter proves SDK/body/network destruction.
    Pending,
    /// All admitted preparations retired and original rows passed the complete
    /// conjunction. No-End refusal metadata may remain. The caller
    /// must still destroy the original Sources/facade outside its own guards.
    Drained,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTextSourceRetirementRefusal {
    Busy,
    /// Missing/contradictory original evidence. A fresh collection, mount or
    /// empty body cannot repair this by impersonating an earlier consumer.
    Unknown,
}
impl<T: MeshTransport, R: CryptoRngCore> std::fmt::Debug for NativeTextSourceRetirement<T, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeTextSourceRetirement { .. }")
    }
}
impl<T: MeshTransport, R: CryptoRngCore> std::fmt::Debug
    for NativeTextSourceRetirementPreparation<T, R>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeTextSourceRetirementPreparation { .. }")
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextSources<T, R> {
    /// Close original admission first, then acquire the one prepaid work slot.
    /// This finite capture does not wait or destroy any affine owner. Call only
    /// outside native/Root guards; close_admission takes the short entry mutex.
    pub fn prepare_retirement(
        &self,
    ) -> Result<NativeTextSourceRetirement<T, R>, NativeTextSourceRetirementRefusal> {
        self.capture_retirement().finish()
    }

    /// Atomic/Weak-only, infallible owning capture under a short native guard.
    /// Its caller has already fenced the actual UI generation. No entries lock,
    /// RT owner/issuer lookup, payment release, SDK call or IO occurs here.
    pub fn capture_retirement(&self) -> NativeTextSourceRetirementPreparation<T, R> {
        self.close_for_retirement();
        self.retirement_capture(self.claim_retirement())
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn capture_departure_retirement(
        &self,
        command: &NativeTextSourceCommand,
        row_is_live: impl FnOnce() -> bool,
    ) -> Result<NativeTextSourceRetirementPreparation<T, R>, AppError> {
        let ack = self
            .claim_retirement()
            .ok_or(AppError::ChatV2RegistryBusy)?;
        // A concurrent whole retirement or UI generation change must refuse
        // before this invocation fences a live source. Native separately
        // arbitrates its detached job against whole-vault shutdown.
        self.require_command(command)?;
        if !row_is_live() {
            return Err(refused());
        }
        self.close_for_retirement();
        Ok(self.retirement_capture(Some(ack)))
    }

    fn close_for_retirement(&self) {
        self.scope.close_first();
        self.retirement.close_preparations();
        self.pending_join.close_keys();
    }

    fn claim_retirement(&self) -> Option<CaptureAck> {
        self.retirement
            .captured
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| CaptureAck(self.retirement.clone()))
    }

    #[cfg(feature = "native-chat-test-hooks")]
    #[doc(hidden)]
    pub fn hold_local_departure_claim_for_test(&self) -> Option<impl FnOnce() + 'static> {
        let claim = self.claim_retirement()?;
        Some(move || drop(claim))
    }

    fn retirement_capture(
        &self,
        ack: Option<CaptureAck>,
    ) -> NativeTextSourceRetirementPreparation<T, R> {
        NativeTextSourceRetirementPreparation {
            book: Arc::downgrade(&self.entries),
            #[cfg(test)]
            weak_drop_order: None,
            mounted_join: Arc::downgrade(&self.mounted_join),
            joined_tcp: Arc::downgrade(&self.joined_tcp),
            ack,
            _control: self.retirement.clone(),
        }
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextSourceRetirementPreparation<T, R> {
    /// Visit the SAME original book outside all native/Root guards. Close every
    /// original source counter before returning body work. Slot custody moves
    /// directly to the worker; lost finish/reply cannot briefly admit a second.
    pub fn finish(
        mut self,
    ) -> Result<NativeTextSourceRetirement<T, R>, NativeTextSourceRetirementRefusal> {
        self.finish_retained()
    }

    pub(super) fn finish_retained(
        &mut self,
    ) -> Result<NativeTextSourceRetirement<T, R>, NativeTextSourceRetirementRefusal> {
        use NativeTextSourceRetirementRefusal as Error;
        if self.ack.is_none() {
            return Err(Error::Busy);
        }
        let mut rows = std::array::from_fn(|_| None);
        let book = self.book.upgrade().ok_or(Error::Unknown)?;
        let mounted_join = self.mounted_join.upgrade().ok_or(Error::Unknown)?;
        let joined_tcp = self.joined_tcp.upgrade().ok_or(Error::Unknown)?;
        {
            let entries = book.try_lock().map_err(|_| Error::Busy)?;
            for original in entries.iter() {
                original.owner.close();
            }
            for (target, original) in rows.iter_mut().zip(entries.iter()) {
                *target = Some(Row {
                    cell: original.runtime.clone(),
                    keys: original.owner.observe_retirement(),
                });
            }
        }
        drop(book); // may be the final issuer book, always outside its writer
                    // Only successful, infallible handoff takes the slot from self. On
                    // every earlier error self drops Weak first, then slot/control last.
        let ack = self.ack.take().expect("original retirement capture slot");
        Ok(NativeTextSourceRetirement {
            rows,
            mounted_join,
            joined_tcp,
            _ack: ack,
        })
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextSourceRetirement<T, R> {
    /// Advance the original drain and commit one prepared local departure.
    /// None keeps the same preparation and retirement for a later pass. Once
    /// the commit cut is entered the plan is spent, even on error. Any files
    /// after an ambiguous write are reconciled only by the original cold opener.
    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn try_commit_local_departure(
        &mut self,
        prepared: &mut Option<NativeTextPreparedLocalDeparture>,
    ) -> Result<Option<NativeTextLocalDepartureReceipt>, AppError> {
        let original = prepared.as_ref().ok_or_else(refused)?;
        if !original.is_for(&self._ack.0) {
            return Err(refused());
        }
        if self.try_retire().map_err(|_| refused())? == NativeTextSourceRetirementStatus::Pending {
            return Ok(None);
        }
        let Some(metadata) = original.work().metadata() else {
            return if original.work().is_live_cached() {
                Ok(None)
            } else {
                Err(refused())
            };
        };
        let mut entered = false;
        let result = metadata.local_departure(|store| {
            entered = true;
            original.commit(store)?;
            Ok(NativeTextLocalDepartureReceipt::new(original.row_data()))
        });
        drop(metadata);
        if entered {
            // Drop the independently paid proof and physical handle outside
            // the metadata/cell and catalog writer guards.
            drop(prepared.take());
        } else if matches!(&result, Err(AppError::ChatV2RegistryBusy)) {
            return Ok(None);
        }
        result.map(Some)
    }

    /// Make one bounded pass over original rows. SDK/transport destruction and
    /// any admitted finite SDK close work execute outside every control writer.
    /// Pending preserves the same partial SDK state for another pass; there is
    /// no timeout, replacement constructor, general refund or ambiguous retry.
    pub fn try_retire(
        &mut self,
    ) -> Result<NativeTextSourceRetirementStatus, NativeTextSourceRetirementRefusal> {
        let mut pending = !self._ack.0.preparations_drained();
        for row in self.rows.iter().flatten() {
            if !row.try_retire()? {
                pending = true;
            }
        }
        if !pending {
            use NativeTextSourceRetirementRefusal as Error;
            let closed = match self.mounted_join.try_lock() {
                Ok(mut slot) => slot.take(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    return Ok(NativeTextSourceRetirementStatus::Pending)
                }
                Err(std::sync::TryLockError::Poisoned(_)) => return Err(Error::Unknown),
            };
            drop(closed);
            pending = !self.joined_tcp.try_retire()?;
        }
        Ok(if pending {
            NativeTextSourceRetirementStatus::Pending
        } else {
            NativeTextSourceRetirementStatus::Drained
        })
    }
}

impl<T: MeshTransport, R: CryptoRngCore> Row<T, R> {
    fn try_retire(&self) -> Result<bool, NativeTextSourceRetirementRefusal> {
        use NativeTextSourceRetirementRefusal as Error;
        // This negative remains distinct from worker presence and body Drop.
        // It must be closed even if no key primitive was ever entered.
        let body = {
            let mut state = match self.cell.state.try_lock() {
                Ok(state) => state,
                Err(std::sync::TryLockError::WouldBlock) => return Ok(false),
                Err(std::sync::TryLockError::Poisoned(_)) => return Err(Error::Unknown),
            };
            state.retiring = true;
            if state.poisoned {
                return Err(Error::Unknown);
            }
            if state.running {
                return Ok(false);
            }
            if state.retirement.destroyed != Destruction::NotDestroyed {
                if state.body.is_some()
                    || !state.retirement.sdk_closed
                    || state.retirement.tcp.is_none()
                {
                    return Err(Error::Unknown);
                }
                return Ok(self.keys.is_drained() && state.retirement.complete());
            }
            // A missing body without its actual destruction envelope is never
            // success, even if an old task failed and every counter is idle.
            let body = state.body.take().ok_or(Error::Unknown)?;
            state.running = true;
            body
        };
        let mut loan = RuntimeLoan {
            body: Some(body),
            cell: self.cell.clone(),
            recorded: true,
        };
        if let Some(driver) = loan.body.as_mut().and_then(|body| body.driver.as_mut()) {
            // This exclusive idle body can itself own key Ends. It must dispose
            // of the original pending Add after Source closure, before key wait.
            driver
                .discard_add_for_closed_source(&self.keys)
                .map_err(|_| Error::Unknown)?;
        }
        if let Some(founder) = loan
            .body
            .as_mut()
            .and_then(|body| body.recovered_founder.as_mut())
        {
            founder
                .discard_add_for_closed_source(&self.keys)
                .map_err(|_| Error::Unknown)?;
        }
        if !self.keys.is_drained() {
            return Ok(false);
        }
        if let Some(driver) = loan.body.as_mut().and_then(|body| body.driver.as_mut()) {
            // Whole driver closes owner, projection and member domains. In
            // particular an admitted member save End still keeps this Busy.
            if driver.close_and_drain().is_err() {
                return Ok(false); // exact mutated driver restored by Loan Drop
            }
        }
        let recovered = loan
            .body
            .as_mut()
            .and_then(|body| body.recovered_founder.as_mut());
        let recovered_drained = if let Some(founder) = recovered {
            if !founder.try_retire()? {
                return Ok(false);
            }
            true
        } else {
            false
        };
        let body = loan.body.take().expect("original retirement loan");
        let tcp = if recovered_drained {
            TcpDisposition::RecoveredDrained
        } else {
            body.network
                .as_ref()
                .and_then(|network| network.observe_tcp())
                .map(TcpDisposition::Tracked)
                .unwrap_or(TcpDisposition::NotPrepared)
        };
        // Arm the destruction envelope BEFORE acquiring its metadata writer.
        // Field order proves every actual Runtime field Drop has completed
        // before acknowledgment, including a destructor unwinding that Drop.
        let destruction = DestroyBody {
            _body: body,
            _after: BodyDestroyed(self.cell.clone()),
        };
        {
            let mut state = self.cell.state.lock().unwrap_or_else(|e| e.into_inner());
            state.retirement.sdk_closed = true;
            // This can only be empty: a whole body is borrowed exactly once at
            // a time and destruction is terminal. Never drop an old TCP tail
            // or its final fee under this writer.
            debug_assert!(state.retirement.tcp.is_none());
            state.retirement.tcp = Some(tcp);
        }
        drop(destruction); // also drops an unused prearmed TCP preparation
        drop(loan); // running=false only AFTER actual whole Runtime destruction
        let state = self.cell.state.lock().unwrap_or_else(|e| e.into_inner());
        Ok(!state.poisoned
            && !state.running
            && state.body.is_none()
            && self.keys.is_drained()
            && state.retirement.complete())
    }
}

// Deliberately no custom Drop: Rust field-drop glue runs _body FIRST and _after
// LAST, including unwinding a body field destructor. An outer worker guard or
// RuntimeLoan Drop alone cannot manufacture this evidence.
struct DestroyBody<T: MeshTransport, R: CryptoRngCore> {
    _body: Runtime<T, R>,
    _after: BodyDestroyed<T, R>,
}
struct BodyDestroyed<T: MeshTransport, R: CryptoRngCore>(Arc<RuntimeCell<T, R>>);
impl<T: MeshTransport, R: CryptoRngCore> Drop for BodyDestroyed<T, R> {
    fn drop(&mut self) {
        {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.retirement.destroyed = if std::thread::panicking() {
                Destruction::Unwound
            } else {
                Destruction::Returned
            };
        }
        self.0.returned.notify_waiters();
    }
}

#[cfg(test)]
pub(super) mod tests;
