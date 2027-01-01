//! Ordinary indexed relay reads the actual mounted selector, never a full
//! catalogue. Only local maintenance may install/settle the archive owner.
use super::*;
use crate::store::persistence::v2_shared_history::{
    disk::indexed::INDEXED_ACTION_PAGE_WORK_FEE, SelectedSharedHistoryRelayPage,
    SharedHistoryRelayPageError,
};

impl ServerStore {
    /// Local maintenance only. This keeps the old recovery policy and returns
    /// the constructor-selected mode; no file presence or remote request can
    /// upgrade an ID8 mount. Ordinary indexed paging needs no relay catalogue.
    pub(in crate::store) fn prepare_shared_history_relay(
        &self,
        scope: SharedHistoryScope,
    ) -> Result<bool, AppError> {
        let indexed = {
            let slot = self.shared_history_mount.try_lock().map_err(|_| denied())?;
            let mounted = slot.as_ref().ok_or_else(denied)?;
            mounted.require(self)?;
            mounted.indexed.is_some()
        };
        if indexed {
            self.with_shared_history(scope, |_, _, _, _, _, _| Ok(()))?;
        }
        Ok(indexed)
    }

    /// One independent work debit scans at most eight raw rows. Supplying the
    /// whole prior paid page preserves its original upper and last raw
    /// locators. No WAL recovery or signing occurs on this remote read path.
    pub(in crate::store) fn selected_shared_history_relay_page(
        &self,
        scope: SharedHistoryScope,
        previous: Option<&SelectedSharedHistoryRelayPage>,
    ) -> Result<SelectedSharedHistoryRelayPage, SharedHistoryRelayPageError> {
        let cursor = match previous {
            Some(page) => Some(
                page.next_cursor()
                    .ok_or(SharedHistoryRelayPageError::Stale)?,
            ),
            None => None,
        };
        let strict = SelectedRead::Strict;
        let result = self.with_selected_shared_history(scope, strict, |disk, _, key, pool| {
            let work = pool.try_reserve_classified(INDEXED_ACTION_PAGE_WORK_FEE, || {
                AppError::ChatV2ArchiveBusy
            })?;
            // Nest the typed result so the outer mounted-file final check
            // still runs, including when the inner cursor reports Stale.
            Ok(disk.indexed_relay_action_page(key, cursor, None, &self._session, work))
        })?;
        #[cfg(all(test, any(windows, target_os = "linux")))]
        if let Ok(page) = &result {
            // Fixed DATA instrumentation at the actual successful mounted
            // locator-read boundary. Cached wire retries never enter here.
            RELAY_SCANS.with(|slot| {
                if let Some((pages, rows, maximum)) = slot.get() {
                    let scanned = page.scanned_rows_data();
                    slot.set(Some((pages + 1, rows + scanned, maximum.max(scanned))));
                }
            });
        }
        result
    }

    /// Re-open the exact bounded earlier offer against the current same-owner
    /// Head. Never rescan its interval or change its rows or continuation.
    pub(in crate::store) fn recertify_selected_shared_history_relay_page(
        &self,
        scope: SharedHistoryScope,
        page: &SelectedSharedHistoryRelayPage,
    ) -> Result<SelectedSharedHistoryRelayPage, SharedHistoryRelayPageError> {
        self.with_selected_shared_history(scope, SelectedRead::Strict, |disk, _, key, pool| {
            let work = pool.try_reserve_classified(INDEXED_ACTION_PAGE_WORK_FEE, || {
                AppError::ChatV2ArchiveBusy
            })?;
            Ok(disk.recertify_indexed_relay_page(key, page, &self._session, work))
        })?
    }

    /// Final negative on the SAME physical mount and retained Head. It grants
    /// no source or author permission and performs no adoption or repair.
    pub(in crate::store) fn require_selected_shared_history_relay_page(
        &self,
        scope: SharedHistoryScope,
        page: &SelectedSharedHistoryRelayPage,
    ) -> Result<(), SharedHistoryRelayPageError> {
        self.with_selected_shared_history(scope, SelectedRead::Strict, |disk, _, key, _| {
            Ok(disk.require_indexed_relay_page(key, page, &self._session))
        })?
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
thread_local! {
    static RELAY_SCANS: std::cell::Cell<Option<(usize, usize, usize)>> = const { std::cell::Cell::new(None) };
}

/// Same-thread, fixed scalar observation only: no callback, account, File,
/// Source, key or ability to change the selected result. It is deliberately
/// !Send so a test cannot mistake another worker's TLS for its own evidence.
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) struct RelayScanObservation(std::marker::PhantomData<*mut ()>);
#[cfg(all(test, any(windows, target_os = "linux")))]
catcoms_rt::redacted_debug! { RelayScanObservation; }
#[cfg(all(test, any(windows, target_os = "linux")))]
impl RelayScanObservation {
    pub(in crate::store) fn counts(&self) -> (usize, usize, usize) {
        RELAY_SCANS.with(|slot| {
            slot.get()
                .expect("active same-thread relay scan observation")
        })
    }
}
#[cfg(all(test, any(windows, target_os = "linux")))]
impl Drop for RelayScanObservation {
    fn drop(&mut self) {
        RELAY_SCANS.with(|slot| slot.set(None));
    }
}
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::store) fn observe_relay_scans_for_test() -> RelayScanObservation {
    RELAY_SCANS.with(|slot| assert!(slot.replace(Some((0, 0, 0))).is_none()));
    RelayScanObservation(std::marker::PhantomData)
}
