//! One native registry, with explicit actor-backed and native-text rows.
//! Numeric IDs and display metadata never coerce a native row into an actor.
//! Owning insertion/removal uses outer slots so refusal/destruction stays out
//! of native guard scopes. Native founding must supply a real Root selection.
use super::*;
use catcoms_app::store::{
    CriticalCatalogReadPool, NativeTextJoinedMemberLedger, NativeTextJoinedRowSelection,
    NativeTextRuntimeSelection, NativeTextVaultAuthenticationCheck, NativeUiInvocationBudget,
    NativeUiInvocationMetadata,
};
use catcoms_replication::chat::ActionId;
use catcoms_rt::RequestAuthority;
use tokio::sync::OwnedMutexGuard;

pub(super) const NATIVE_ROWS: usize = 2;
type FounderSelection = NativeTextRuntimeSelection<catcoms_net::MeshService, OsCryptoRng>;

#[derive(Clone)]
pub(super) enum NativeSelection {
    Founder(FounderSelection),
    Joined(NativeTextJoinedRowSelection),
}

impl NativeSelection {
    pub(super) fn founder(&self) -> Option<&FounderSelection> {
        match self {
            Self::Founder(original) => Some(original),
            Self::Joined(_) => None,
        }
    }

    pub(super) fn id_data(&self) -> u64 {
        match self {
            Self::Founder(original) => original.id_data(),
            Self::Joined(original) => original.id_data(),
        }
    }

    pub(super) fn same_original(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Founder(a), Self::Founder(b)) => a.same_original(b),
            (Self::Joined(a), Self::Joined(b)) => a.same_original(b),
            _ => false,
        }
    }

    fn close_original_cached(&self) {
        match self {
            Self::Founder(original) => original.close_original_cached(),
            Self::Joined(original) => original.close_original_cached(),
        }
    }
}

enum Row {
    Legacy(Box<ServerEntry>),
    TextV2(NativeRow),
}

/// Unpublished candidate. Its Drop cancels only its own unpublished observer;
/// it MUST NOT close the Root source, which can already back an installed row
/// during an identical founding retry. Only NativeRow owns that close duty.
pub(super) struct PreparedNativeRow {
    data: Box<NativeRowData>,
}
pub(super) struct NativeRow {
    data: Box<NativeRowData>,
}
/// Bounded frozen creation DATA; lifecycle owners/payment are built internally.
pub(super) struct NativeRowSpec<'a> {
    pub(super) selection: NativeSelection,
    pub(super) instance: u64,
    pub(super) target: Arc<NativeTextVaultAuthenticationCheck>,
    pub(super) request: [u8; 32],
    pub(super) name: &'a str,
    pub(super) display_name: &'a str,
    pub(super) is_dm: bool,
    pub(super) channel: u128,
}
pub(super) struct NativeRowData {
    pub(super) selection: NativeSelection,
    files: keep_session::EntryOwner,
    pub(super) instance: u64,
    pub(super) target: Arc<NativeTextVaultAuthenticationCheck>,
    pub(super) request: [u8; 32],
    pub(super) name: String,
    pub(super) display_name: String,
    pub(super) is_dm: bool,
    pub(super) channel: u128,
    pub(super) member_work: Arc<NativeMemberWork>,
    retiring: bool,
    // LAST: actual dedicated native row payment follows all retained DATA.
    _credit: NativeUiInvocationMetadata,
}

/// Serialize the original native row's local reads and writes. A waiter holds
/// no UI guard or Core loan, and network effects never retain this permit.
pub(super) struct StudioPixelVisit {
    pub(super) row: std::sync::Weak<NativeMemberWork>,
    pub(super) server: u64,
    pub(super) context: [u8; 32],
    pub(super) token: [u8; 16],
    pub(super) target: catcoms_replication::studio::StudioTarget,
    pub(super) ended: tokio::sync::watch::Sender<bool>,
}
pub(super) struct NativeMemberWork {
    pub(super) copies: crate::native_text::copy_receipts::Copies,
    // Monotonic for this registration. A newly admitted membership gets a fresh owner.
    pub(super) files_retired: AtomicBool,
    /// A fresh IPC file selection and the original background receiver share the
    /// same paid Discovery observer. It cannot outlive this installed row.
    pub(super) founder_workspace_contacts:
        Arc<std::sync::Mutex<Option<catcoms_app::store::NativeTextFounderArchivePeers>>>,
    pub(super) workspace_wake: tokio::sync::Notify,
    /// One bit per durable profile slot. Every edit to the same slot coalesces.
    pub(super) profile_changes: std::sync::atomic::AtomicU64,
    /// Coalesced first mutual confirmations on this row. A local save only
    /// wakes its journal tail. A new reader can also need earlier revisions.
    pub(super) workspace_peer_replay: AtomicBool,
    /// Share one wake permit while keeping local edits and peer arrivals
    /// independently pending. An empty room needs no second wait queue.
    pub(super) workspace_mutation: AtomicBool,
    /// Watching starts with a real Studio visit. An automatic Index refresh
    /// keeps the selected object so two readers continue to pull its edits.
    pub(super) studio_watch: std::sync::Mutex<Option<catcoms_replication::studio::StudioTarget>>,
    pub(super) studio_wake: tokio::sync::Notify,
    pub(super) publication_wake: tokio::sync::Notify,
    pub(super) worker_generation: AtomicU64,
    #[cfg(test)]
    pub(super) last_governing_selection: tokio::sync::watch::Sender<Option<GoverningSelection>>,
    #[cfg(test)]
    pub(super) governing_readback: StdMutex<Option<GoverningReadback>>,
    #[cfg(test)]
    archive_observations: StdMutex<Box<ArchiveSelectionObservations>>,
    pub(super) received: StdMutex<Option<Box<NativeTextJoinedMemberLedger>>>,
    archive_changes: StdMutex<ArchiveChanges>,
    /// Zero until the received archive refuses a new record because it is
    /// full. Afterwards the low bit is one owed notice and the other bits are
    /// the monotonic time of the next attempt. One word keeps this row inside
    /// the fixed metadata budget checked near the end of this file. It lasts
    /// only while this row stays mounted. After a restart the next refused save
    /// sets it again.
    archive_full: AtomicU64,
    #[cfg(test)]
    pub(super) stage_history: StdMutex<Option<tokio::sync::watch::Receiver<()>>>,
    local: Arc<tokio::sync::Mutex<()>>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(super) struct GoverningSelection {
    pub(super) generation: u64,
    pub(super) position: (catcoms_replication::chat::owner_header::OwnerHeaderId, u64),
    pub(super) selected_at: u64,
}

#[cfg(test)]
pub(super) struct GoverningReadback {
    pub(super) generation: u64,
    pub(super) epoch: u64,
    pub(super) answer: tokio::sync::oneshot::Sender<GoverningReadbackProof>,
}

#[cfg(test)]
pub(super) struct GoverningReadbackProof {
    pub(super) generation: u64,
    pub(super) position: (catcoms_replication::chat::owner_header::OwnerHeaderId, u64),
    pub(super) checked_at: u64,
}

#[cfg(test)]
#[derive(Default)]
struct ArchiveSelectionObservations {
    times: std::collections::VecDeque<(ActionId, u64)>,
    overlap: Option<ArchiveOverlapProbe>,
}

#[cfg(test)]
struct ArchiveOverlapProbe {
    action: ActionId,
    held: Arc<dyn RequestAuthority>,
    selected: tokio::sync::oneshot::Sender<bool>,
}

const MAX_UNSETTLED_ARCHIVE_CHANGES: usize = 8;
// Fetching an original that a full archive cannot save wastes a round trip
// for both sides. Records are never evicted, so space only comes back when
// something outside this worker changes. One attempt per interval notices it.
const ARCHIVE_FULL_RECHECK_MS: u64 = 5 * 60_000;
const MAX_NATIVE_NAME_BYTES: usize = 256;

#[derive(Default)]
struct ArchiveChanges {
    unsettled: [Option<ArchiveChange>; MAX_UNSETTLED_ARCHIVE_CHANGES],
}

#[derive(Clone, Copy)]
pub(super) struct ArchiveChange {
    pub(super) action: ActionId,
    pub(super) target: ActionId,
    invalidated: bool,
}

impl NativeMemberWork {
    pub(super) fn request_workspace_replay(&self) {
        self.workspace_peer_replay
            .store(true, std::sync::atomic::Ordering::Release);
        self.workspace_wake.notify_one();
    }

    pub(super) fn wake_profile(&self, slot: u8) {
        if let Some(bit) = 1u64.checked_shl(u32::from(slot)) {
            self.profile_changes
                .fetch_or(bit, std::sync::atomic::Ordering::Release);
            self.workspace_wake.notify_one();
        }
    }
    pub(super) fn wake_workspace_tail(&self) {
        self.workspace_mutation
            .store(true, std::sync::atomic::Ordering::Release);
        self.workspace_wake.notify_one();
    }

    pub(super) fn new() -> Self {
        Self {
            copies: Default::default(),
            files_retired: AtomicBool::new(false),
            founder_workspace_contacts: Default::default(),
            workspace_wake: tokio::sync::Notify::new(),
            workspace_peer_replay: AtomicBool::new(false),
            profile_changes: std::sync::atomic::AtomicU64::new(0),
            workspace_mutation: AtomicBool::new(false),
            studio_watch: Default::default(),
            studio_wake: tokio::sync::Notify::new(),
            publication_wake: tokio::sync::Notify::new(),
            worker_generation: AtomicU64::new(0),
            #[cfg(test)]
            last_governing_selection: tokio::sync::watch::Sender::new(None),
            #[cfg(test)]
            governing_readback: StdMutex::new(None),
            #[cfg(test)]
            archive_observations: Default::default(),
            received: StdMutex::new(None),
            archive_changes: StdMutex::new(ArchiveChanges::default()),
            archive_full: AtomicU64::new(0),
            #[cfg(test)]
            stage_history: StdMutex::new(None),
            local: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// Record a successful archive write or checked durable reconciliation.
    /// A staged projection or an attempted reservation cannot prove it.
    #[cfg(test)]
    pub(super) fn record_archive_selection(&self, action: ActionId, selected_at: u64) {
        const RETAINED_OBSERVATIONS: usize = 64;
        let mut observations = self.archive_observations.lock().unwrap();
        let times = &mut observations.times;
        if times.iter().any(|(original, _)| *original == action) {
            return;
        }
        if times.len() == RETAINED_OBSERVATIONS {
            times.pop_front();
        }
        times.push_back((action, selected_at));
        // Capture the original request's status at durable selection. A test
        // waiting for the signal may resume after the request lifetime ends.
        if observations
            .overlap
            .as_ref()
            .is_some_and(|probe| probe.action == action)
        {
            let probe = observations.overlap.take().unwrap();
            let _ = probe.selected.send(probe.held.authorized());
        }
    }

    #[cfg(test)]
    pub(super) fn observe_archive_overlap(
        &self,
        action: ActionId,
        held: Arc<dyn RequestAuthority>,
    ) -> tokio::sync::oneshot::Receiver<bool> {
        let (selected, observation) = tokio::sync::oneshot::channel();
        let mut observations = self.archive_observations.lock().unwrap();
        assert!(observations.overlap.is_none());
        observations.overlap = Some(ArchiveOverlapProbe {
            action,
            held,
            selected,
        });
        observation
    }

    #[cfg(test)]
    pub(super) fn archive_selection_time(&self, action: ActionId) -> Option<u64> {
        self.archive_observations
            .lock()
            .unwrap()
            .times
            .iter()
            .find_map(|(original, time)| (*original == action).then_some(*time))
    }

    pub(super) async fn foreground(
        &self,
        mut scope: RequestCancellation,
    ) -> Option<OwnedMutexGuard<()>> {
        // The linked review fixture can stage a single history predecessor
        // while already queued work drains. Never park a current owner or
        // lose cancellation while waiting for the fixture to drop its sender.
        #[cfg(test)]
        {
            let staging = self.stage_history.lock().unwrap().clone();
            if let Some(mut release) = staging {
                tokio::select! {
                    _ = scope.cancelled() => return None,
                    _ = release.changed() => {}
                }
            }
        }
        tokio::select! {
            biased;
            _ = scope.cancelled() => None,
            guard = self.local.clone().lock_owned() => Some(guard),
        }
    }

    /// An already admitted request may keep its place while the row is
    /// busy. Either original retirement wins before it can borrow the row.
    pub(super) async fn foreground_for_request(
        &self,
        row: RequestCancellation,
        request: &dyn RequestAuthority,
    ) -> Option<OwnedMutexGuard<()>> {
        tokio::select! {
            biased;
            _ = request.revoked() => None,
            permit = self.foreground(row) => permit,
        }
    }

    pub(super) fn try_background(&self) -> Option<OwnedMutexGuard<()>> {
        self.local.clone().try_lock_owned().ok()
    }

    /// Admit an exact archive write before refreshing any affected message.
    /// The caller holds the original row's local work permit.
    pub(super) fn reserve_archive_change(
        &self,
        action: ActionId,
        target: ActionId,
    ) -> Option<bool> {
        let mut changes = self.archive_changes.lock().ok()?;
        if let Some(change) = changes
            .unsettled
            .iter()
            .flatten()
            .find(|change| change.action == action)
        {
            return (change.target == target).then_some(false);
        }
        let slot = changes.unsettled.iter_mut().find(|item| item.is_none())?;
        *slot = Some(ArchiveChange {
            action,
            target,
            invalidated: false,
        });
        Some(true)
    }

    pub(super) fn pending_archive_changes(
        &self,
    ) -> [Option<ArchiveChange>; MAX_UNSETTLED_ARCHIVE_CHANGES] {
        self.archive_changes
            .lock()
            .map_or([None; MAX_UNSETTLED_ARCHIVE_CHANGES], |changes| {
                changes.unsettled
            })
    }

    /// Called under the original row permit after a queued read. A slot
    /// may have been reused since the timer sampled it. The action and
    /// target together identify the debt, irrespective of UI invalidation.
    pub(super) fn archive_change_pending(&self, attempted: ArchiveChange) -> bool {
        self.pending_archive_changes()
            .into_iter()
            .flatten()
            .any(|entry| entry.action == attempted.action && entry.target == attempted.target)
    }

    /// Retire only the exact outstanding entry. A confirmed absence is safe
    /// because a mounted row stages actions without a live effect.
    pub(super) fn reconcile_archive_change(
        &self,
        attempted: ArchiveChange,
        selected_target: Option<ActionId>,
    ) -> Option<ActionId> {
        let mut changes = self.archive_changes.lock().ok()?;
        let slot = changes.unsettled.iter_mut().find(|item| {
            item.as_ref().is_some_and(|entry| {
                entry.action == attempted.action && entry.target == attempted.target
            })
        })?;
        let current = slot.as_ref()?;
        if selected_target.is_none_or(|target| target == current.target) {
            let target = current.target;
            *slot = None;
            return Some(target);
        }
        None
    }

    /// Mark one outstanding target dirty even if its original carrier
    /// retired before dispatching a notice. The row permit serializes this
    /// with admission and settlement. A later settlement still refreshes.
    pub(super) fn take_archive_invalidation(&self, attempted: ArchiveChange) -> Option<ActionId> {
        let mut changes = self.archive_changes.lock().ok()?;
        let entry =
            changes.unsettled.iter_mut().flatten().find(|entry| {
                entry.action == attempted.action && entry.target == attempted.target
            })?;
        if std::mem::replace(&mut entry.invalidated, true) {
            return None;
        }
        Some(entry.target)
    }

    pub(super) fn settle_archive_change(&self, action: ActionId, target: ActionId) {
        let _ = self.reconcile_archive_change(
            ArchiveChange {
                action,
                target,
                invalidated: false,
            },
            Some(target),
        );
    }

    /// The archive refused this action at its limit, after finding no saved
    /// copy and before any write. Its debt can go, and later fetches wait.
    /// An entry whose view was already marked dirty by an earlier uncertain
    /// save stays, because the reconciler still owes that view a refresh.
    pub(super) fn refuse_full_archive_change(&self, action: ActionId, target: ActionId, now: u64) {
        if let Ok(mut changes) = self.archive_changes.lock() {
            for slot in &mut changes.unsettled {
                if slot.is_some_and(|entry| {
                    entry.action == action && entry.target == target && !entry.invalidated
                }) {
                    *slot = None;
                }
            }
        }
        let _ = self.archive_full.fetch_update(
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
            |state| {
                // Live messages can meet the same limit during the pause.
                // They must not keep pushing the next attempt away.
                if now < state >> 1 {
                    return None;
                }
                let owed = state == 0 || state & 1 == 1;
                Some((now.saturating_add(ARCHIVE_FULL_RECHECK_MS) << 1) | u64::from(owed))
            },
        );
    }

    /// Time left before another exact original may be fetched for the
    /// archive. `None` means that fetching is allowed.
    pub(super) fn archive_full_wait(&self, now: u64) -> Option<u64> {
        let until = self.archive_full.load(std::sync::atomic::Ordering::Acquire) >> 1;
        until.checked_sub(now).filter(|left| *left > 0)
    }

    /// Whether the last attempt to save a new record met the archive limit.
    /// This stays true while the next attempt is due, so the notice does not
    /// blink. Near the byte limit a smaller record can still fit.
    pub(super) fn archive_full(&self) -> bool {
        self.archive_full.load(std::sync::atomic::Ordering::Acquire) != 0
    }

    /// Take the single notice owed since the archive became full.
    pub(super) fn take_archive_full_notice(&self) -> bool {
        self.archive_full
            .fetch_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |state| (state & 1 == 1).then_some(state & !1),
            )
            .is_ok()
    }

    /// A new record was written, so there is room and fetching may resume at
    /// once. A retry of a saved record proves no room, because the archive
    /// answers it before it checks the limit.
    pub(super) fn clear_archive_full(&self) {
        self.archive_full
            .store(0, std::sync::atomic::Ordering::Release);
    }

    /// The archive holds this action, so its debt can go either way.
    /// `new_record` is false when it was already saved.
    pub(super) fn settle_saved_archive_change(
        &self,
        action: ActionId,
        target: ActionId,
        new_record: bool,
    ) {
        self.settle_archive_change(action, target);
        if new_record {
            self.clear_archive_full();
        }
    }

    pub(super) fn unsettled_archive_changes(
        &self,
        target: ActionId,
    ) -> Option<[Option<ActionId>; MAX_UNSETTLED_ARCHIVE_CHANGES]> {
        let changes = self.archive_changes.lock().ok()?;
        Some(changes.unsettled.map(|entry| {
            entry
                .filter(|change| change.target == target)
                .map(|change| change.action)
        }))
    }
}

impl catcoms_app::store::FounderArchiveAdmission for NativeMemberWork {
    fn reserve(&self, action: ActionId, target: ActionId) -> Option<bool> {
        self.reserve_archive_change(action, target)
    }

    fn release_unstarted(&self, action: ActionId, target: ActionId) {
        self.settle_archive_change(action, target);
    }
}

impl PreparedNativeRow {
    pub(super) fn is_for_recovered_vault(
        &self,
        vault: &catcoms_app::store::NativeTextVault,
    ) -> bool {
        let original = match &self.data.selection {
            NativeSelection::Founder(original) => {
                original.is_recovered_from_original_vault_cached(vault)
            }
            NativeSelection::Joined(original) => {
                original.is_current_cached() && original.is_from_original_vault_cached(vault)
            }
        };
        original && self.data.target.is_for_original_vault(vault)
    }

    /// Called with already paid/frozen fields outside guards. No renderer DATA
    /// can construct selection or target; native must still authenticate their
    /// exact original relationship at final installation.
    pub(super) fn new(
        spec: NativeRowSpec<'_>,
        credit: NativeUiInvocationMetadata,
    ) -> Result<Self, String> {
        if spec.request == [0; 32] {
            return Err("Invalid native server details.".into());
        }
        let (name, display_name) = bounded_native_names(spec.name, spec.display_name)?;
        let member_work = Arc::new(NativeMemberWork::new());
        let data = NativeRowData {
            selection: spec.selection,
            files: keep_session::EntryOwner::new(),
            instance: spec.instance,
            target: spec.target,
            request: spec.request,
            name,
            display_name,
            is_dm: spec.is_dm,
            channel: spec.channel,
            member_work,
            retiring: false,
            _credit: credit,
        };
        Ok(Self {
            data: Box::new(data),
        })
    }
}

/// Copy only bounded borrowed DATA, never a caller's unbounded String capacity.
/// This constructor work occurs after payment and outside all native guards.
fn bounded_native_names(name: &str, display: &str) -> Result<(String, String), String> {
    if name.is_empty()
        || name.len() > MAX_NATIVE_NAME_BYTES
        || display.is_empty()
        || display.len() > MAX_NATIVE_NAME_BYTES
    {
        return Err("Invalid native server details.".into());
    }
    Ok((name.to_owned(), display.to_owned()))
}

impl NativeRow {
    pub(super) fn data(&self) -> &NativeRowData {
        &self.data
    }
    pub(super) fn scope(&self, account: RequestCancellation) -> Option<RequestCancellation> {
        (!self.data.retiring).then(|| self.data.files.scope(account))
    }
    pub(super) fn matches(
        &self,
        selection: &NativeSelection,
        instance: u64,
        target: &NativeTextVaultAuthenticationCheck,
    ) -> bool {
        !self.data.retiring
            && self.data.instance == instance
            && self.data.selection.same_original(selection)
            && self.data.target.same_original(target)
    }
    /// Only SC closure belongs under a row guard; never notify watch waiters
    /// or destroy the row there. Actual Leave/Retired remains a separate write.
    fn fence(&mut self) {
        self.data.selection.close_original_cached();
        self.data.retiring = true;
    }
}
impl Drop for NativeRow {
    fn drop(&mut self) {
        // Outside-guard backstop for the ONE installed row owner. Passive
        // PreparedNativeRow deliberately has no equivalent source close.
        self.data.selection.close_original_cached();
    }
}

/// Removed whole rows. Dispose outside UI/table/Store/Root guards. No SDK or
/// actual physical-drain proof follows from extracting these metadata owners.
pub(super) struct RemovedRows {
    _rows: HashMap<u64, Row>,
    // LAST, including empty/legacy-only maps: the actual original table payer
    // follows its bucket/control allocation, not an unrelated row's payment.
    _metadata: Arc<TableMetadata>,
}
struct TableMetadata {
    _credit: NativeUiInvocationMetadata,
}

pub(super) struct ServerTable {
    rows: HashMap<u64, Row>,
    row_budget: NativeUiInvocationBudget,
    // LAST: pays table controls and native bucket overlap, not Legacy actors.
    metadata: Arc<TableMetadata>,
}

/// A publication slot checked before the voice-registration CAS. Holding the
/// map entry keeps the checked incarnation/vacancy unchanged until publication;
/// publication itself cannot fail or destroy the previous whole owner.
pub(super) struct LegacyPublication<'table, 'removed> {
    slot: std::collections::hash_map::Entry<'table, u64, Row>,
    removed: &'removed mut Option<Box<ServerEntry>>,
}
impl LegacyPublication<'_, '_> {
    pub(super) fn publish(self, candidate: Box<ServerEntry>) {
        match self.slot {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(Row::Legacy(candidate));
            }
            std::collections::hash_map::Entry::Occupied(mut slot) => {
                // Preserve the existing reload cancellation boundary. Retiring
                // the old file scope precedes publication, while disposing the
                // old actor/voice/mesh owner follows release of native guards.
                let Row::Legacy(previous) = slot.get() else {
                    unreachable!("checked legacy publication slot")
                };
                previous.files.retire();
                let Row::Legacy(previous) = slot.insert(Row::Legacy(candidate)) else {
                    unreachable!("checked legacy publication slot")
                };
                *self.removed = Some(previous);
            }
        }
    }
}
impl Default for ServerTable {
    fn default() -> Self {
        // Independent of authentication/generation credits: retained rows
        // cannot consume the pool required to lock or close their own vault.
        let row_budget = NativeUiInvocationBudget::new(
            CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity())
                .expect("fixed native row pool"),
        )
        .expect("fixed native row policy");
        let credit = row_budget.prepare().expect("fixed native table payment");
        Self {
            rows: HashMap::with_capacity(NATIVE_ROWS),
            row_budget,
            metadata: Arc::new(TableMetadata { _credit: credit }),
        }
    }
}
impl ServerTable {
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub(super) fn contains_key(&self, id: &u64) -> bool {
        self.rows.contains_key(id)
    }
    pub(super) fn legacy(&self, id: &u64) -> Option<&ServerEntry> {
        match self.rows.get(id) {
            Some(Row::Legacy(row)) => Some(row.as_ref()),
            _ => None,
        }
    }
    pub(super) fn legacy_mut(&mut self, id: &u64) -> Option<&mut ServerEntry> {
        match self.rows.get_mut(id) {
            Some(Row::Legacy(row)) => Some(row.as_mut()),
            _ => None,
        }
    }
    pub(super) fn legacy_iter(&self) -> impl Iterator<Item = (&u64, &ServerEntry)> {
        self.rows.iter().filter_map(|(id, row)| match row {
            Row::Legacy(row) => Some((id, row.as_ref())),
            _ => None,
        })
    }
    pub(super) fn legacy_values(&self) -> impl Iterator<Item = &ServerEntry> {
        self.legacy_iter().map(|(_, row)| row)
    }
    pub(super) fn native(&self, id: &u64) -> Option<&NativeRow> {
        match self.rows.get(id) {
            Some(Row::TextV2(row)) => Some(row),
            _ => None,
        }
    }

    /// Called in the same short exact-row guard as admitted departure.
    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn fence_native_departure(&mut self, id: u64) {
        match self.rows.get_mut(&id) {
            Some(Row::TextV2(row)) => row.fence(),
            _ => unreachable!("checked original native row"),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn matches_native_departure(
        &self,
        id: u64,
        selection: &NativeSelection,
        instance: u64,
        target: &NativeTextVaultAuthenticationCheck,
    ) -> bool {
        self.native(&id).is_some_and(|row| {
            row.data.retiring
                && row.data.instance == instance
                && row.data.selection.same_original(selection)
                && row.data.target.same_original(target)
        })
    }

    /// Extract the already checked original after a physical durability receipt.
    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn take_native_departure(&mut self, id: u64) -> NativeRow {
        match self.rows.remove(&id) {
            Some(Row::TextV2(row)) => row,
            _ => unreachable!("the same table guard retained the retiring row"),
        }
    }
    pub(super) fn native_iter(&self) -> impl Iterator<Item = (&u64, &NativeRow)> {
        self.rows.iter().filter_map(|(id, row)| match row {
            Row::TextV2(row) => Some((id, row)),
            _ => None,
        })
    }
    /// Resource policy clone only. Reserve actual credits AFTER releasing the
    /// short table borrow, before allocating/copying row data or taking guards.
    pub(super) fn native_budget(&self) -> NativeUiInvocationBudget {
        self.row_budget.clone()
    }
    /// Check vacancy or the exact previous Legacy incarnation before any
    /// registration effect. A TextV2 row always refuses. The empty outer slot
    /// ensures replacing a row never drops its owner under this table guard.
    pub(super) fn prepare_legacy_publication<'table, 'removed>(
        &'table mut self,
        id: u64,
        previous_instance: Option<u64>,
        removed: &'removed mut Option<Box<ServerEntry>>,
    ) -> Result<LegacyPublication<'table, 'removed>, &'static str> {
        if removed.is_some() {
            return Err("Server installation was superseded.");
        }
        let slot = self.rows.entry(id);
        let matches = match &slot {
            std::collections::hash_map::Entry::Vacant(_) => previous_instance.is_none(),
            std::collections::hash_map::Entry::Occupied(slot) => match slot.get() {
                Row::Legacy(row) => Some(row.instance) == previous_instance,
                Row::TextV2(_) => false,
            },
        };
        if !matches {
            return Err("Server installation was superseded.");
        }
        Ok(LegacyPublication { slot, removed })
    }
    pub(super) fn install_native(
        &mut self,
        candidate: &mut Option<PreparedNativeRow>,
    ) -> Result<(), &'static str> {
        let row = candidate
            .as_ref()
            .ok_or("Missing native server candidate.")?;
        let id = row.data.selection.id_data();
        if self.rows.contains_key(&id) {
            return Err("Server installation was superseded.");
        }
        if self.native_iter().count() >= NATIVE_ROWS {
            return Err("The native server limit has been reached.");
        }
        if self.rows.len() >= self.rows.capacity() {
            return Err("The server list has no prepared capacity.");
        }
        let prepared = candidate.take().expect("checked native candidate");
        self.rows.insert(
            id,
            Row::TextV2(NativeRow {
                data: prepared.data,
            }),
        );
        Ok(())
    }
    pub(super) fn extract_stopped_legacy(
        &mut self,
        stopped: leaving::StoppedServer,
        output: &mut Option<Box<ServerEntry>>,
    ) -> Result<(), &'static str> {
        let id = stopped.server_id();
        if output.is_some()
            || self
                .legacy(&id)
                .is_none_or(|row| !stopped.matches_entry(row))
        {
            return Err("The server changed before removal.");
        }
        // Preserve Legacy's existing synchronous file-work revocation before
        // removal (leaving::remove). This can notify watch waiters; unlike the
        // native counter fence it makes no atomic-only/no-notification claim.
        self.legacy(&id).expect("checked legacy row").files.retire();
        let Some(Row::Legacy(row)) = self.rows.remove(&id) else {
            unreachable!("same locked legacy row")
        };
        *output = Some(row);
        Ok(())
    }
    /// Pure-native irreversible close only. It cannot bypass Legacy's actual
    /// save/freeze/stop proof. The caller must preserve this owning output on
    /// retry and dispose outside every guard after actual source shutdown.
    pub(super) fn extract_native_for_shutdown(
        &mut self,
        output: &mut Option<RemovedRows>,
    ) -> Result<(), &'static str> {
        if output.is_some() {
            return Err("Previous server removal is still retained.");
        }
        self.fence_native_for_shutdown()?;
        *output = Some(RemovedRows {
            _rows: std::mem::take(&mut self.rows),
            _metadata: self.metadata.clone(),
        });
        Ok(())
    }
    /// Irreversible whole-vault native close, after its real prelude. Leave the
    /// owners installed while original Sources/SDK/work drain without a table
    /// guard; a failed close retries with these SAME fenced rows still present.
    pub(super) fn fence_native_for_shutdown(&mut self) -> Result<(), &'static str> {
        if self.legacy_iter().next().is_some() {
            return Err("Legacy servers still require their shutdown barrier.");
        }
        for row in self.rows.values_mut() {
            if let Row::TextV2(row) = row {
                row.fence();
            }
        }
        Ok(())
    }
}

// Row strings are bounded, and the candidate box is allocated before guards.
// This invoices actual layout/buckets plus transient metadata overlap; it is
// not a whole-process RSS or IPC/WebView serialization bound.
const _: () = assert!(
    2 * std::mem::size_of::<NativeRowData>()
        + 2 * std::mem::size_of::<Row>()
        + 4 * MAX_NATIVE_NAME_BYTES
        + 1024
        + 2 * (std::mem::size_of::<NativeMemberWork>()
            + std::mem::size_of::<tokio::sync::Mutex<()>>()
            + 64)
        <= NativeUiInvocationBudget::metadata_bytes()
);

// Fixture construction is intentionally unavailable in production. Existing
// actor tests may install/replace rows directly, but cannot coerce TextV2 into
// an actor or provide a production removal/stop proof.
#[cfg(test)]
impl ServerTable {
    pub(super) fn install_legacy_fixture(
        &mut self,
        id: u64,
        candidate: ServerEntry,
    ) -> Option<ServerEntry> {
        let previous = self.legacy(&id).map(|row| row.instance);
        let mut removed = None;
        self.prepare_legacy_publication(id, previous, &mut removed)
            .expect("Legacy fixture cannot overwrite a native row")
            .publish(Box::new(candidate));
        removed.map(|row| *row)
    }
    pub(super) fn remove_legacy_fixture(&mut self, id: &u64) -> Option<ServerEntry> {
        assert!(
            self.native(id).is_none(),
            "Legacy fixture cannot remove native rows"
        );
        match self.rows.remove(id) {
            Some(Row::Legacy(row)) => {
                row.files.retire();
                Some(*row)
            }
            None => None,
            _ => unreachable!("checked Legacy fixture"),
        }
    }
    pub(super) fn clear_legacy_fixture(&mut self) {
        assert!(self.native_iter().next().is_none());
        self.rows.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct AdmittedRequest(RequestCancellation);

    #[async_trait::async_trait]
    impl RequestAuthority for AdmittedRequest {
        fn authorized(&self) -> bool {
            !self.0.is_cancelled()
        }

        async fn revoked(&self) {
            self.0.clone().cancelled().await;
        }
    }

    #[tokio::test]
    async fn joined_governing_request_keeps_its_queue_position_or_retires() {
        let work = NativeMemberWork::new();
        let (row_live, row_signal) = watch::channel(false);
        let row = RequestCancellation::new(row_signal, None);
        let (request_live, request_signal) = watch::channel(false);
        let request = AdmittedRequest(RequestCancellation::new(request_signal, None));

        let held = work.try_background().unwrap();
        let mut admitted = Box::pin(work.foreground_for_request(row.clone(), &request));
        let mut later = Box::pin(work.foreground(row.clone()));
        std::future::poll_fn(|ctx| {
            assert!(std::future::Future::poll(admitted.as_mut(), ctx).is_pending());
            assert!(std::future::Future::poll(later.as_mut(), ctx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(held);
        std::future::poll_fn(|ctx| {
            assert!(std::future::Future::poll(later.as_mut(), ctx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(admitted.await.unwrap());
        drop(later.await.unwrap());

        let held = work.try_background().unwrap();
        let mut admitted = Box::pin(work.foreground_for_request(row.clone(), &request));
        std::future::poll_fn(|ctx| {
            assert!(std::future::Future::poll(admitted.as_mut(), ctx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        request_live.send_replace(true);
        drop(held);
        assert!(
            admitted.await.is_none(),
            "revocation wins over a ready permit"
        );
        assert!(work.try_background().is_some());

        let (_fresh_live, fresh_signal) = watch::channel(false);
        let fresh = AdmittedRequest(RequestCancellation::new(fresh_signal, None));
        row_live.send_replace(true);
        assert!(work.foreground_for_request(row, &fresh).await.is_none());
    }

    #[test]
    fn archive_readback_observes_first_exact_selection_only_on_its_row() {
        let work = NativeMemberWork::new();
        let original = ActionId::from_bytes([1; 32]);
        let target = ActionId::from_bytes([2; 32]);
        assert_eq!(work.reserve_archive_change(original, target), Some(true));
        work.settle_archive_change(original, target);
        assert_eq!(work.archive_selection_time(original), None);
        work.record_archive_selection(original, 7);
        work.record_archive_selection(original, 11);
        assert_eq!(work.archive_selection_time(original), Some(7));
        assert_eq!(work.archive_selection_time(target), None);
        assert_eq!(
            NativeMemberWork::new().archive_selection_time(original),
            None
        );
        for byte in 2..=65 {
            work.record_archive_selection(ActionId::from_bytes([byte; 32]), 15);
        }
        assert_eq!(work.archive_selection_time(original), None);
        assert_eq!(work.archive_selection_time(target), Some(15));
    }

    #[test]
    fn joined_archive_debt_stays_targeted_and_recovers_exactly() {
        let work = NativeMemberWork::new();
        let _permit = work.try_background().unwrap();
        let target = ActionId::from_bytes([100; 32]);
        let other = ActionId::from_bytes([101; 32]);
        // One uncertain Create and enough independent mutations to fill the
        // table. A ninth write must be refused before touching the archive.
        assert_eq!(work.reserve_archive_change(target, target), Some(true));
        for index in 1..MAX_UNSETTLED_ARCHIVE_CHANGES {
            let action = ActionId::from_bytes([index as u8; 32]);
            let affected = ActionId::from_bytes([120 + index as u8; 32]);
            assert_eq!(work.reserve_archive_change(action, affected), Some(true));
        }
        assert_eq!(work.reserve_archive_change(other, other), None);
        assert!(work
            .unsettled_archive_changes(other)
            .unwrap()
            .iter()
            .all(Option::is_none));
        assert_eq!(work.reserve_archive_change(target, target), Some(false));
        assert_eq!(work.reserve_archive_change(target, other), None);

        let [Some(create), Some(mutation), ..] = work.pending_archive_changes() else {
            panic!("the exact pending actions must survive");
        };
        assert_eq!(work.reconcile_archive_change(create, Some(other)), None);
        assert_eq!(work.take_archive_invalidation(create), Some(target));
        assert_eq!(work.take_archive_invalidation(create), None);
        assert!(work
            .unsettled_archive_changes(target)
            .unwrap()
            .contains(&Some(target)));
        // Selection can appear after the original wire lease has ended.
        assert_eq!(
            work.reconcile_archive_change(create, Some(target)),
            Some(target)
        );
        assert_eq!(work.reconcile_archive_change(create, Some(target)), None);
        assert_eq!(work.reserve_archive_change(other, other), Some(true));
        // The queued observation predates both settlement and slot reuse.
        assert!(!work.archive_change_pending(create));
        assert!(work.archive_change_pending(mutation));
        let [Some(unselected), ..] = work.pending_archive_changes() else {
            panic!("the freed slot must accept a new attempt");
        };
        assert!(work.archive_change_pending(unselected));
        assert_eq!(work.reconcile_archive_change(unselected, None), Some(other));
        assert!(!work.archive_change_pending(unselected));
        assert_eq!(
            work.reconcile_archive_change(mutation, None),
            Some(mutation.target)
        );
    }

    #[test]
    fn full_archive_pauses_once_notifies_once_and_clears_on_a_save() {
        let work = NativeMemberWork::new();
        let action = ActionId::from_bytes([1; 32]);
        let target = ActionId::from_bytes([2; 32]);
        assert!(!work.archive_full());
        assert_eq!(work.archive_full_wait(1_000), None);
        assert!(!work.take_archive_full_notice());

        assert_eq!(work.reserve_archive_change(action, target), Some(true));
        work.refuse_full_archive_change(action, target, 1_000);
        // Nothing was written, so the refused action leaves no debt.
        assert!(work.pending_archive_changes().iter().all(Option::is_none));
        assert!(work.archive_full());
        assert_eq!(work.archive_full_wait(1_000), Some(ARCHIVE_FULL_RECHECK_MS));
        assert!(work.take_archive_full_notice());
        assert!(!work.take_archive_full_notice());

        // A second refusal inside the pause neither extends it nor notifies.
        work.refuse_full_archive_change(action, target, 2_000);
        assert_eq!(
            work.archive_full_wait(2_000),
            Some(ARCHIVE_FULL_RECHECK_MS - 1_000)
        );
        assert!(!work.take_archive_full_notice());

        // One attempt is allowed at the deadline, and a refusal pauses again.
        let due = 1_000 + ARCHIVE_FULL_RECHECK_MS;
        assert_eq!(work.archive_full_wait(due - 1), Some(1));
        assert_eq!(work.archive_full_wait(due), None);
        assert!(work.archive_full());
        work.refuse_full_archive_change(action, target, due);
        assert_eq!(work.archive_full_wait(due), Some(ARCHIVE_FULL_RECHECK_MS));
        assert!(!work.take_archive_full_notice());

        work.clear_archive_full();
        assert!(!work.archive_full());
        assert_eq!(work.archive_full_wait(due), None);
        // Becoming full again later is news, even at monotonic time zero.
        work.refuse_full_archive_change(action, target, 0);
        assert!(work.take_archive_full_notice());

        // An earlier uncertain save still owes its view a reconciliation.
        assert_eq!(work.reserve_archive_change(action, target), Some(true));
        let [Some(uncertain), ..] = work.pending_archive_changes() else {
            panic!("the reserved change must be pending");
        };
        assert_eq!(work.take_archive_invalidation(uncertain), Some(target));
        work.refuse_full_archive_change(action, target, 1);
        assert!(work.archive_change_pending(uncertain));
    }

    /// A contact can send a saved message again without limit. That says
    /// nothing about free space, so it must not restart fetches or notices.
    #[test]
    fn a_saved_retry_settles_its_debt_without_ending_the_full_archive_pause() {
        let work = NativeMemberWork::new();
        let refused = ActionId::from_bytes([1; 32]);
        let saved = ActionId::from_bytes([2; 32]);
        work.refuse_full_archive_change(refused, refused, 1_000);
        assert!(work.take_archive_full_notice());

        for now in [2_000, 3_000] {
            assert_eq!(work.reserve_archive_change(saved, saved), Some(true));
            work.settle_saved_archive_change(saved, saved, false);
            assert!(work.pending_archive_changes().iter().all(Option::is_none));
            assert!(work.archive_full());
            assert_eq!(
                work.archive_full_wait(now),
                Some(ARCHIVE_FULL_RECHECK_MS + 1_000 - now)
            );
            // The next refusal is still the same news.
            work.refuse_full_archive_change(refused, refused, now);
            assert!(!work.take_archive_full_notice());
        }

        assert_eq!(work.reserve_archive_change(saved, saved), Some(true));
        work.settle_saved_archive_change(saved, saved, true);
        assert!(work.pending_archive_changes().iter().all(Option::is_none));
        assert!(!work.archive_full());
        assert_eq!(work.archive_full_wait(4_000), None);
    }

    #[test]
    fn native_names_copy_length_without_retaining_unbounded_input_capacity() {
        let mut inflated = String::with_capacity(1024 * 1024);
        inflated.push('x');
        let (name, display) = bounded_native_names(&inflated, &inflated).unwrap();
        assert_eq!((&*name, &*display), ("x", "x"));
        assert!(name.capacity() <= 256 && display.capacity() <= 256);
        assert!(bounded_native_names("", "x").is_err());
        assert!(bounded_native_names(&"x".repeat(257), "x").is_err());
    }

    #[tokio::test]
    async fn legacy_publication_refusals_and_unpublished_slot_preserve_original() {
        let (entry, task, drain) = leaving::tests::running(7);
        let (account, signal) = watch::channel(false);
        let scope = entry.files.scope(RequestCancellation::new(signal, None));
        let mut table = ServerTable::default();
        table.install_legacy_fixture(1, entry);
        let mut removed = None;
        assert!(table
            .prepare_legacy_publication(1, None, &mut removed)
            .is_err());
        assert!(table
            .prepare_legacy_publication(1, Some(6), &mut removed)
            .is_err());
        assert!(table
            .prepare_legacy_publication(2, Some(7), &mut removed)
            .is_err());
        // A failed registration discards its reservation without publication.
        {
            let _unpublished = table
                .prepare_legacy_publication(1, Some(7), &mut removed)
                .unwrap();
        }
        assert_eq!(table.legacy(&1).unwrap().instance, 7);
        assert!(removed.is_none());
        assert!(!scope.is_cancelled());

        let (occupied, other_task, other_drain) = leaving::tests::running(8);
        removed = Some(Box::new(occupied));
        assert!(table
            .prepare_legacy_publication(1, Some(7), &mut removed)
            .is_err());
        assert_eq!(removed.as_ref().unwrap().instance, 8);
        assert!(!scope.is_cancelled());
        drop(table);
        drop(removed);
        drop(account);
        for task in [task, drain, other_task, other_drain] {
            task.abort();
        }
    }

    #[tokio::test]
    async fn legacy_replacement_returns_old_whole_owner_outside_native_guards() {
        let state = AppState::default();
        let (original, task, drain) = leaving::tests::running(10);
        let (replacement, other_task, other_drain) = leaving::tests::running(11);
        let (account, signal) = watch::channel(false);
        let old_scope = original
            .files
            .scope(RequestCancellation::new(signal.clone(), None));
        let new_scope = replacement
            .files
            .scope(RequestCancellation::new(signal, None));
        let replacement = Box::new(replacement);
        state
            .servers
            .lock()
            .await
            .install_legacy_fixture(1, original);

        // The real owning output is declared before both guards. It is still
        // intact after publication, so no old actor/voice/mesh destructor has
        // been run by the insertion under those guards.
        let mut removed = None;
        let commit = state.ui_session_commit.clone().lock_owned().await;
        let mut table = state.servers.lock().await;
        table
            .prepare_legacy_publication(1, Some(10), &mut removed)
            .unwrap()
            .publish(replacement);
        assert_eq!(table.legacy(&1).unwrap().instance, 11);
        assert_eq!(removed.as_ref().unwrap().instance, 10);
        assert!(
            old_scope.is_cancelled(),
            "retire before returning the old owner"
        );
        assert!(!new_scope.is_cancelled());
        drop(table);
        drop(commit);
        assert!(state.ui_session_commit.try_lock().is_ok());
        assert!(state.servers.try_lock().is_ok());
        drop(removed);
        drop(state);
        drop(account);
        for task in [task, drain, other_task, other_drain] {
            task.abort();
        }
    }

    #[tokio::test]
    async fn native_only_shutdown_cannot_bypass_a_legacy_stop_barrier() {
        let (entry, task, drain) = leaving::tests::running(12);
        let (account, signal) = watch::channel(false);
        let scope = entry.files.scope(RequestCancellation::new(signal, None));
        let mut table = ServerTable::default();
        table.install_legacy_fixture(1, entry);
        let mut removed = None;
        assert!(table.fence_native_for_shutdown().is_err());
        assert!(table.extract_native_for_shutdown(&mut removed).is_err());
        assert!(removed.is_none());
        assert_eq!(table.legacy(&1).unwrap().instance, 12);
        assert!(!scope.is_cancelled());
        drop(table);
        drop(account);
        task.abort();
        drain.abort();
    }
}
