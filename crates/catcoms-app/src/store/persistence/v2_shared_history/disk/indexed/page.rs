//! One paid bounded page from the exact selected action root. This is a
//! locator query, not serving or authoring authority. Every original still
//! needs its own exact bundle/signature and current-member checks.
use super::*;

pub(in crate::store::persistence) const INDEXED_ACTION_PAGE_SCAN: usize = 8;
// The existing point helper permits at most this many native node reads
// while finding one successor, including any right-boundary descents.
const READS_PER_SUCCESSOR: usize = 4 * MAX_PATH;
// A continuation proves up to two anchor paths. A retry proves both
// anchors and at most eight previously offered rows, with no successor walk.
const PAGE_NODE_READS: usize = INDEXED_ACTION_PAGE_SCAN * READS_PER_SUCCESSOR + 2 * MAX_PATH;
// Include growth while appending a fixed leaf to the bounded base path.
const PAGE_NAMED_PATH_BYTES: usize =
    crate::store::critical_namespaces::current_layout::MAX_OPEN_BASE_PATH + 256;
const PAGE_PATH_BYTES: usize = 2 * PAGE_NAMED_PATH_BYTES;

/// Scratch is independent of archive count. Keep every exact node File
/// until the final root check, and pay the overlapping raw/copy/AEAD/path
/// buffers before entering the archive gate. This charge ends on return.
pub(in crate::store::persistence) const INDEXED_ACTION_PAGE_WORK_FEE: usize = 4 * INDEXED_HEAD_CAP
    + 4 * PAGE_PATH_BYTES
    + PAGE_NODE_READS
        * (MAX_INDEX_FRAME_BYTES + PAGE_PATH_BYTES + std::mem::size_of::<HeldIndexFile>())
    + 4 * MAX_PATH * (MAX_INDEX_FRAME_BYTES + MAX_INDEX_NODE_BYTES + 1024);

/// Only a small fixed page/cursor charge survives between calls. It also
/// pays the weak-allocation tails and a later exact Head negative check.
pub(in crate::store::persistence) const INDEXED_ACTION_PAGE_RETAINED_FEE: usize = 2
    * std::mem::size_of::<IndexedActionPage>()
    + 2 * std::mem::size_of::<IndexedActionCursor>()
    + INDEXED_ACTION_PAGE_SCAN * std::mem::size_of::<SharedArchiveIndexValueData>()
    + std::mem::size_of::<Mutex<HeldIndexFile>>()
    + std::mem::size_of::<Mutex<u64>>()
    + std::mem::size_of::<Mutex<Option<IndexedRetirement>>>()
    + std::mem::size_of::<HeldDirectory>()
    + 4 * INDEXED_HEAD_CAP
    + 2 * PAGE_PATH_BYTES
    + 256;

/// A narrowing query only. An Admission label is never an eligibility or
/// removal witness; the real provider must retain its independent verifier.
pub(in crate::store::persistence) type IndexedActionPageFilter = Option<OwnerFactId>;

#[derive(Debug)]
pub(in crate::store) enum IndexedActionPageError {
    Stale,
    /// Carries typed Busy only for a classified healthy-account pressure or
    /// contended guard. Other errors are structural; neither may be laundered
    /// into an empty page or a fresh authoritative cursor.
    Unavailable(AppError),
}
impl From<AppError> for IndexedActionPageError {
    fn from(error: AppError) -> Self {
        Self::Unavailable(error)
    }
}
type PageResult<T> = Result<T, IndexedActionPageError>;

struct PageRoot {
    gate: Weak<Mutex<u64>>,
    head: Weak<Mutex<HeldIndexFile>>,
    directory: Weak<HeldDirectory>,
    retiring: Weak<Mutex<Option<IndexedRetirement>>>,
    revision: u64,
    generation: u64,
    native: SessionId,
    digest: [u8; 32],
    root: Option<NodeRefData>,
    count: u64,
    scope: [u8; 32],
    layout: IndexedHistoryLayout,
}

#[derive(Clone, Copy)]
struct RelayBounds {
    /// Exact largest locator at Start. Later inserts can never move the end.
    upper: SharedArchiveIndexValueData,
    /// Last raw scanned locator, including a row excluded by the filter.
    last: SharedArchiveIndexValueData,
}

#[derive(Clone, Copy)]
struct SnapshotPosition {
    after: Option<ActionId>,
    scanned: u64,
}

#[derive(Clone, Copy)]
struct PagePosition {
    snapshot: Option<SnapshotPosition>,
    bounds: Option<RelayBounds>,
}

impl PagePosition {
    fn snapshot(after: Option<ActionId>, scanned: u64) -> Self {
        Self {
            snapshot: Some(SnapshotPosition { after, scanned }),
            bounds: None,
        }
    }

    fn relay(bounds: Option<RelayBounds>) -> Self {
        Self {
            snapshot: None,
            bounds,
        }
    }
}

enum PageQuery<'a> {
    Snapshot(Option<&'a IndexedActionCursor>),
    Relay(Option<&'a IndexedActionCursor>),
    Retry(&'a IndexedActionPage),
}

impl<'a> PageQuery<'a> {
    fn prior(&self) -> Option<&'a IndexedActionCursor> {
        match self {
            Self::Snapshot(cursor) | Self::Relay(cursor) => *cursor,
            Self::Retry(page) => Some(&page.cursor),
        }
    }
}

/// No public constructor, Clone, decoder or owning extraction. Borrowing
/// the next cursor retains the whole paid page. A fresh invocation supplies
/// another independent work debit before advancing this historical query.
pub(in crate::store::persistence) struct IndexedActionCursor {
    selected: PageRoot,
    position: PagePosition,
    filter: IndexedActionPageFilter,
}
catcoms_rt::redacted_debug! { IndexedActionCursor; }

/// Metadata from one proven root. `rows_data` does not prove present-time
/// source authorization. The cursor and weak tails drain before its fee.
pub(in crate::store) struct IndexedActionPage {
    rows: Vec<SharedArchiveIndexValueData>,
    cursor: IndexedActionCursor,
    scanned: usize,
    more: bool,
    _payment: CatalogReadReservation,
}
catcoms_rt::redacted_debug! { IndexedActionPage; }
impl IndexedActionPage {
    /// Selected locator DATA only. The mounted relay still opens each exact
    /// signed original and checks the current author's delegation before offer.
    pub(in crate::store) fn relay_entries_data(
        &self,
    ) -> impl ExactSizeIterator<Item = ArchiveRelayEntry> + '_ {
        self.rows.iter().map(|row| ArchiveRelayEntry {
            action: row.action,
            admission: row.admission,
        })
    }

    pub(in crate::store) fn has_more_data(&self) -> bool {
        self.more
    }

    pub(in crate::store::persistence) fn rows_data(&self) -> &[SharedArchiveIndexValueData] {
        &self.rows
    }
    pub(in crate::store::persistence) fn scanned_rows_data(&self) -> usize {
        self.scanned
    }
    pub(in crate::store::persistence) fn next_cursor(&self) -> Option<&IndexedActionCursor> {
        self.more.then_some(&self.cursor)
    }
    /// Negative observation only, with no raw SDK or caller callback under
    /// the archive gate. Native publication keeps its separate Source proof.
    pub(in crate::store::persistence) fn require_current_data(
        &self,
        session: &VaultSessionGuard,
    ) -> PageResult<()> {
        // The caller supplies the SAME checked Store session; cursor
        // custody itself never keeps a physical job alive between turns.
        let _lease = session.retain_for_physical_work();
        let gate = self
            .cursor
            .selected
            .gate
            .upgrade()
            .ok_or(IndexedActionPageError::Stale)?;
        let revision = gate.try_lock().map_err(lock_error)?;
        self.cursor.selected.require_current(*revision)
    }
}

impl PageRoot {
    fn has_owner(&self, disk: &SharedHistoryDisk, owner: &IndexedHeadOwner) -> bool {
        self.scope == disk.scope.id()
            && self.layout == owner.layout
            && self.gate.ptr_eq(&Arc::downgrade(&disk.gate))
            && self.head.ptr_eq(&Arc::downgrade(&owner.head))
            && self.directory.ptr_eq(&Arc::downgrade(&owner.directory))
            && self.retiring.ptr_eq(&Arc::downgrade(&owner.retiring))
    }

    fn same_head(&self, selected: &Self) -> bool {
        self.native == selected.native
            && self.digest == selected.digest
            && self.generation == selected.generation
            && self.root == selected.root
            && self.count == selected.count
    }

    fn require_forward_head(&self, selected: &Self) -> PageResult<()> {
        // A no-op save can advance the gate revision. A different Head at
        // the same generation (even with equal bytes) cannot advance a cursor.
        if self.revision > selected.revision
            || (!self.same_head(selected)
                && (self.generation >= selected.generation || self.revision == selected.revision))
        {
            return Err(IndexedActionPageError::Stale);
        }
        Ok(())
    }

    fn require_current(&self, revision: u64) -> PageResult<()> {
        if revision != self.revision {
            return Err(IndexedActionPageError::Stale);
        }
        let directory = self
            .directory
            .upgrade()
            .ok_or(IndexedActionPageError::Stale)?;
        let owner = self.head.upgrade().ok_or(IndexedActionPageError::Stale)?;
        let retirement = self
            .retiring
            .upgrade()
            .ok_or(IndexedActionPageError::Stale)?;
        let retiring = retirement.try_lock().map_err(lock_error)?;
        if retiring.is_some() {
            return Err(refused().into());
        }
        let mut head = owner.try_lock().map_err(lock_error)?;
        if head.file.1 != self.native || *blake3::hash(&head.bytes).as_bytes() != self.digest {
            return Err(IndexedActionPageError::Stale);
        }
        directory.require()?;
        if observe(&directory.child(WAL))? != Presence::Absent
            || observe(&directory.child(STAGE))? != Presence::Absent
        {
            return Err(refused().into());
        }
        head.require()?;
        directory.require()?;
        Ok(())
    }
}

/// Keep each exact file used by the projected paths until the final clean
/// Head proof. Every path has its own read cap, including retry point proofs.
struct PageReads<'a> {
    disk: &'a SharedHistoryDisk,
    indexes: index::ActionIndex,
    root: Option<NodeRefData>,
    files: Vec<HeldIndexFile>,
}

impl PageReads<'_> {
    fn next(&mut self, after: Option<ActionId>) -> Result<SharedArchiveIndexValueData, AppError> {
        let mut read = 0;
        self.indexes
            .next(self.root, after, |id| {
                Self::read(
                    self.disk,
                    &mut self.files,
                    &mut read,
                    READS_PER_SUCCESSOR,
                    id,
                )
            })?
            .ok_or_else(refused)
    }

    fn point(&mut self, action: ActionId) -> Result<Option<SharedArchiveIndexValueData>, AppError> {
        let mut read = 0;
        self.indexes.lookup(self.root, action, |id| {
            Self::read(self.disk, &mut self.files, &mut read, MAX_PATH, id)
        })
    }

    fn require_locator(&mut self, row: SharedArchiveIndexValueData) -> PageResult<()> {
        if self.point(row.action)? != Some(row) {
            return Err(IndexedActionPageError::Stale);
        }
        Ok(())
    }

    fn read(
        disk: &SharedHistoryDisk,
        files: &mut Vec<HeldIndexFile>,
        count: &mut usize,
        limit: usize,
        id: PrivateChatPageId,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        if *count >= limit || files.len() >= PAGE_NODE_READS {
            return Err(refused());
        }
        *count += 1;
        let file =
            HeldIndexFile::read(disk.directory.child(&index_name(id)), MAX_INDEX_FRAME_BYTES)?;
        let bytes = file.bytes.clone();
        files.push(file);
        Ok(bytes)
    }
}

impl SharedHistoryDisk {
    pub(in crate::store::persistence) fn require_indexed_relay_page(
        &self,
        key: &[u8; 32],
        page: &IndexedActionPage,
        session: &VaultSessionGuard,
    ) -> PageResult<()> {
        self.require_key(key)?;
        let owner = self.indexed.as_ref().ok_or_else(refused)?;
        if !page.cursor.selected.has_owner(self, owner) {
            return Err(IndexedActionPageError::Stale);
        }
        page.require_current_data(session)
    }

    /// Scan at most eight raw selected locator rows, including excluded
    /// rows. An empty filtered result can still have a progressing cursor.
    /// This never inventories the directory, settles a WAL or reads a body.
    pub(in crate::store::persistence) fn indexed_action_page(
        &self,
        key: &[u8; 32],
        cursor: Option<&IndexedActionCursor>,
        filter: IndexedActionPageFilter,
        session: &VaultSessionGuard,
        work: CatalogReadReservation,
    ) -> PageResult<IndexedActionPage> {
        self.indexed_page_query(key, PageQuery::Snapshot(cursor), filter, session, work)
    }

    /// Continue a finite ordinary relay sweep through authenticated additive
    /// Head changes. The older cursor proves both anchors against the current
    /// same-owner root before any successor can be offered.
    pub(in crate::store::persistence) fn indexed_relay_action_page(
        &self,
        key: &[u8; 32],
        cursor: Option<&IndexedActionCursor>,
        filter: IndexedActionPageFilter,
        session: &VaultSessionGuard,
        work: CatalogReadReservation,
    ) -> PageResult<IndexedActionPage> {
        self.indexed_page_query(key, PageQuery::Relay(cursor), filter, session, work)
    }

    /// Issue a current physical proof for the exact earlier offer. Its rows
    /// and raw frontier stay fixed even if new actions now sort between them.
    pub(in crate::store::persistence) fn recertify_indexed_relay_page(
        &self,
        key: &[u8; 32],
        offered: &IndexedActionPage,
        session: &VaultSessionGuard,
        work: CatalogReadReservation,
    ) -> PageResult<IndexedActionPage> {
        self.indexed_page_query(
            key,
            PageQuery::Retry(offered),
            offered.cursor.filter,
            session,
            work,
        )
    }

    fn indexed_page_query(
        &self,
        key: &[u8; 32],
        query: PageQuery<'_>,
        filter: IndexedActionPageFilter,
        session: &VaultSessionGuard,
        work: CatalogReadReservation,
    ) -> PageResult<IndexedActionPage> {
        work.validate(&self.pool, INDEXED_ACTION_PAGE_WORK_FEE)?;
        // Reserve the independent retained tail before any read/row/Weak
        // allocation; do not keep the large transient class on every peer.
        let retained = self
            .pool
            .try_reserve_classified(INDEXED_ACTION_PAGE_RETAINED_FEE, || {
                AppError::ChatV2ArchiveBusy
            })?;
        self.require_key(key)?;
        let owner = self.indexed.as_ref().ok_or_else(refused)?;
        // These path capacities are part of this explicit read class. A
        // longer existing vault remains usable through its older APIs.
        if owner
            .head
            .try_lock()
            .map_err(lock_error)?
            .name
            .as_os_str()
            .len()
            > PAGE_NAMED_PATH_BYTES
        {
            return Err(refused().into());
        }
        let _lease = session.retain_for_physical_work();
        let revision = self.gate.try_lock().map_err(lock_error)?;
        self.indexed_clean()?;
        if let Some(cursor) = query.prior() {
            if !cursor.selected.has_owner(self, owner)
                || cursor.filter != filter
                || (matches!(query, PageQuery::Snapshot(_))
                    && cursor.selected.revision != *revision)
            {
                return Err(IndexedActionPageError::Stale);
            }
        }
        // Test observation is at the actual paid Head-buffer boundary,
        // after gate/cursor refusal. Production invokes no hook/callback.
        #[cfg(test)]
        work.before_read_buffer();
        let (mut head_file, head) = self.indexed_head(key)?;
        let selected = PageRoot {
            gate: Arc::downgrade(&self.gate),
            head: Arc::downgrade(&owner.head),
            directory: Arc::downgrade(&owner.directory),
            retiring: Arc::downgrade(&owner.retiring),
            revision: *revision,
            generation: head.generation,
            native: head_file.file.1,
            digest: *blake3::hash(&head_file.bytes).as_bytes(),
            root: head.root,
            count: head.count,
            scope: self.scope.id(),
            layout: owner.layout,
        };
        let mut reads = PageReads {
            disk: self,
            indexes: index::ActionIndex::new(key, owner.layout, self.scope),
            root: head.root,
            files: Vec::with_capacity(PAGE_NODE_READS),
        };
        let (rows, position, scanned, more) = match query {
            PageQuery::Snapshot(cursor) => snapshot_rows(&mut reads, &selected, cursor, filter)?,
            PageQuery::Relay(cursor) => relay_rows(&mut reads, &selected, cursor, filter)?,
            PageQuery::Retry(page) => retry_rows(&mut reads, &selected, page)?,
        };
        for file in &mut reads.files {
            file.require()?;
        }
        self.indexed_clean()?;
        head_file.require()?;
        self.directory.require()?;
        Ok(IndexedActionPage {
            rows,
            cursor: IndexedActionCursor {
                selected,
                position,
                filter,
            },
            scanned,
            more,
            _payment: retained,
        })
    }
}

type PageRows = (Vec<SharedArchiveIndexValueData>, PagePosition, usize, bool);

fn snapshot_rows(
    reads: &mut PageReads<'_>,
    selected: &PageRoot,
    cursor: Option<&IndexedActionCursor>,
    filter: IndexedActionPageFilter,
) -> PageResult<PageRows> {
    let (mut after, mut total) = if let Some(cursor) = cursor {
        let Some(SnapshotPosition { after, scanned }) = cursor.position.snapshot else {
            return Err(IndexedActionPageError::Stale);
        };
        if !cursor.selected.same_head(selected)
            || scanned == 0
            || scanned >= selected.count
            || after.is_none()
        {
            return Err(IndexedActionPageError::Stale);
        }
        (after, scanned)
    } else {
        (None, 0)
    };
    let count = (selected.count - total).min(INDEXED_ACTION_PAGE_SCAN as u64) as usize;
    let mut rows = Vec::with_capacity(INDEXED_ACTION_PAGE_SCAN);
    for _ in 0..count {
        let row = reads.next(after)?;
        if after.is_some_and(|previous| row.action <= previous) {
            return Err(refused().into());
        }
        after = Some(row.action);
        total += 1;
        if filter.is_none_or(|id| row.admission == id) {
            rows.push(row);
        }
    }
    if total == selected.count
        && total != 0
        && after.map(|id| *id.as_bytes()) != selected.root.map(|root| root.summary.max)
    {
        return Err(refused().into());
    }
    Ok((
        rows,
        PagePosition::snapshot(after, total),
        count,
        total < selected.count,
    ))
}

fn relay_rows(
    reads: &mut PageReads<'_>,
    selected: &PageRoot,
    cursor: Option<&IndexedActionCursor>,
    filter: IndexedActionPageFilter,
) -> PageResult<PageRows> {
    let (upper, mut last) = if let Some(cursor) = cursor {
        let Some(bounds) = cursor.position.bounds else {
            return Err(IndexedActionPageError::Stale);
        };
        if bounds.last.action >= bounds.upper.action {
            return Err(IndexedActionPageError::Stale);
        }
        cursor.selected.require_forward_head(selected)?;
        reads.require_locator(bounds.upper)?;
        reads.require_locator(bounds.last)?;
        (bounds.upper, Some(bounds.last))
    } else {
        let Some(root) = selected.root else {
            return Ok((Vec::new(), PagePosition::relay(None), 0, false));
        };
        let upper = reads
            .point(ActionId::from_bytes(root.summary.max))?
            .ok_or_else(refused)?;
        (upper, None)
    };
    let mut rows = Vec::with_capacity(INDEXED_ACTION_PAGE_SCAN);
    for offset in 0..INDEXED_ACTION_PAGE_SCAN {
        let row = reads.next(last.map(|row| row.action))?;
        if last.is_some_and(|previous| row.action <= previous.action) || row.action > upper.action {
            return Err(refused().into());
        }
        if filter.is_none_or(|id| row.admission == id) {
            rows.push(row);
        }
        last = Some(row);
        if row.action == upper.action {
            if row != upper {
                return Err(refused().into());
            }
            return Ok((
                rows,
                PagePosition::relay(Some(RelayBounds { upper, last: row })),
                offset + 1,
                false,
            ));
        }
    }
    let last = last.ok_or_else(refused)?;
    Ok((
        rows,
        PagePosition::relay(Some(RelayBounds { upper, last })),
        INDEXED_ACTION_PAGE_SCAN,
        true,
    ))
}

fn retry_rows(
    reads: &mut PageReads<'_>,
    selected: &PageRoot,
    page: &IndexedActionPage,
) -> PageResult<PageRows> {
    if page.cursor.position.snapshot.is_some() {
        return Err(IndexedActionPageError::Stale);
    }
    page.cursor.selected.require_forward_head(selected)?;
    if let Some(bounds) = page.cursor.position.bounds {
        reads.require_locator(bounds.upper)?;
        reads.require_locator(bounds.last)?;
        for &row in &page.rows {
            reads.require_locator(row)?;
        }
    }
    // An old empty offer is valid as originally observed. Its terminal
    // response never turns into a different offer after new records arrive.
    Ok((
        page.rows.clone(),
        page.cursor.position,
        page.scanned,
        page.more,
    ))
}

fn lock_error<T>(error: std::sync::TryLockError<T>) -> IndexedActionPageError {
    match error {
        std::sync::TryLockError::WouldBlock => AppError::ChatV2ArchiveBusy.into(),
        std::sync::TryLockError::Poisoned(error) => {
            // The poisoned error owns the actual guard. Release it before
            // constructing a diagnostic or returning structural failure.
            drop(error);
            refused().into()
        }
    }
}
