//! Paid selected Admission pages for the separate removed-review provider.
//! The label only narrows storage. The native caller must independently prove
//! the original founder, selected Remove and exact old frozen Admission.
use super::*;
use crate::store::persistence::v2_shared_history::{
    disk::indexed::{IndexedRangePage, IndexedRangeQuery, INDEXED_ACTION_PAGE_WORK_FEE},
    SharedHistoryRelayPageError,
};
use catcoms_replication::chat::owner_facts::OwnerFactId;

/// Not interchangeable with an ordinary relay page. In particular, ordinary
/// additive-Head recertification cannot renew this strict one-root range.
pub(in crate::store) struct SelectedRemovedReviewPage {
    page: IndexedRangePage,
    scope: SharedHistoryScope,
    admission: OwnerFactId,
}
impl SelectedRemovedReviewPage {
    pub(in crate::store) fn entries_data(&self) -> impl Iterator<Item = ArchiveRelayEntry> + '_ {
        self.page.relay_entries_data()
    }
    pub(in crate::store) fn has_more_data(&self) -> bool {
        self.page.has_more_data()
    }
    #[cfg(test)]
    pub(in crate::store) fn scanned_rows_data(&self) -> usize {
        self.page.scanned_rows_data()
    }
}

impl ServerStore {
    /// One charge scans at most eight actual rows in this Admission's bucket,
    /// including filtered non-Create rows. Missing selected pages refuse;
    /// authenticated bucket absence produces a healthy empty first page.
    pub(in crate::store) fn selected_removed_review_admission_page(
        &self,
        scope: SharedHistoryScope,
        admission: OwnerFactId,
        previous: Option<&SelectedRemovedReviewPage>,
    ) -> Result<SelectedRemovedReviewPage, SharedHistoryRelayPageError> {
        if previous.is_some_and(|page| page.scope != scope || page.admission != admission) {
            return Err(SharedHistoryRelayPageError::Stale);
        }
        let strict = SelectedRead::Strict;
        let result = self.with_selected_shared_history(scope, strict, |disk, _, key, pool| {
            let work = pool.try_reserve_classified(INDEXED_ACTION_PAGE_WORK_FEE, || {
                AppError::ChatV2ArchiveBusy
            })?;
            Ok(disk
                .indexed_range_page(
                    key,
                    previous.map(|page| &page.page),
                    IndexedRangeQuery::Admission(admission),
                    &self._session,
                    work,
                )
                .map(|page| SelectedRemovedReviewPage {
                    page,
                    scope,
                    admission,
                }))
        })?;
        #[cfg(all(test, any(windows, target_os = "linux")))]
        if let Ok(page) = &result {
            REMOVED_SCANS.with(|slot| {
                if let Some((pages, raw, maximum, census)) = slot.get() {
                    let scanned = page.page.scanned_rows_data();
                    slot.set(Some((
                        pages + 1,
                        raw + scanned,
                        maximum.max(scanned),
                        census,
                    )));
                }
            });
        }
        result
    }

    /// Final negative on the same scope, query, mount and exact retained Head.
    /// No WAL settlement, current-membership grant or fresh cursor is issued.
    pub(in crate::store) fn require_selected_removed_review_admission_page(
        &self,
        scope: SharedHistoryScope,
        admission: OwnerFactId,
        page: &SelectedRemovedReviewPage,
    ) -> Result<(), SharedHistoryRelayPageError> {
        if page.scope != scope || page.admission != admission {
            return Err(SharedHistoryRelayPageError::Stale);
        }
        self.with_selected_shared_history(scope, SelectedRead::Strict, |disk, _, key, _| {
            Ok(disk.require_indexed_range_page(
                key,
                &page.page,
                IndexedRangeQuery::Admission(admission),
                &self._session,
            ))
        })?
    }
}

// Fixed same-thread DATA only at actual successful Store range reads and the
// old compatibility entry. This cannot synthesize a page, permission or fee.
#[cfg(all(test, any(windows, target_os = "linux")))]
thread_local! {
    static REMOVED_SCANS: std::cell::Cell<Option<(usize, usize, usize, usize)>> = const { std::cell::Cell::new(None) };
}
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) struct RemovedReviewScanObservation(std::marker::PhantomData<*mut ()>);
#[cfg(all(test, any(windows, target_os = "linux")))]
catcoms_rt::redacted_debug! { RemovedReviewScanObservation; }
#[cfg(all(test, any(windows, target_os = "linux")))]
impl RemovedReviewScanObservation {
    pub(in crate::store) fn counts(&self) -> (usize, usize, usize, usize) {
        REMOVED_SCANS.with(|slot| slot.get().expect("same-thread active observation"))
    }
}
#[cfg(all(test, any(windows, target_os = "linux")))]
impl Drop for RemovedReviewScanObservation {
    fn drop(&mut self) {
        REMOVED_SCANS.with(|slot| slot.set(None));
    }
}
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) fn observe_removed_review_scans_for_test() -> RemovedReviewScanObservation {
    REMOVED_SCANS.with(|slot| assert!(slot.replace(Some((0, 0, 0, 0))).is_none()));
    RemovedReviewScanObservation(std::marker::PhantomData)
}
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(super) fn observe_compatibility_advance_for_test() {
    REMOVED_SCANS.with(|slot| {
        if let Some((pages, raw, maximum, census)) = slot.get() {
            slot.set(Some((pages, raw, maximum, census + 1)));
        }
    });
}
