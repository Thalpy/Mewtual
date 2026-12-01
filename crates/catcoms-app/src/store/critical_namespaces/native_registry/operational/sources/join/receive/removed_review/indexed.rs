//! RangesV2-only removed-review offers. This strict Admission snapshot never
//! uses ordinary relay recertification or retains an archive-wide catalogue.
use super::*;
use crate::store::persistence::governance_layout::joined::shared_history::SelectedRemovedReviewPage;
use crate::store::persistence::v2_shared_history::{
    SharedHistoryRelayPageError, SharedHistoryScope,
};

// The page owns its independent archive work/retention invoice. This pays the
// offer Arc, filtered IDs and raw-entry copies, retry and retired-owner overlap.
const OFFER_FEE: usize = 3 * size_of::<IndexedOffer>()
    + 4 * PAGE_SIZE * size_of::<ActionId>()
    + 4 * PAGE_SIZE * size_of::<ArchiveRelayEntry>()
    + 2048;

struct IndexedOffer {
    requested: Option<V2ArchiveHistoryCursor>,
    offer: V2ArchiveHistoryCursor,
    next: Option<V2ArchiveHistoryCursor>,
    page: SelectedRemovedReviewPage,
    actions: Vec<ActionId>,
    _fee: CatalogReadReservation,
}

// At most the old sweep and a newly begun, subsequently refused sweep can
// retire in one call. Keep both outside the cache guard without allocation.
struct RetiredSweeps([Option<IndexedReviewSweep>; 2]);
struct BuildingOffer {
    page: Option<SelectedRemovedReviewPage>,
    fee: Option<CatalogReadReservation>,
}

/// Constant-space exact offers. Returning the displaced owner is mandatory:
/// the caller retires it after releasing the cache guard.
struct OfferWindow<T> {
    current: Option<T>,
    previous: Option<T>,
}
impl<T> Default for OfferWindow<T> {
    fn default() -> Self {
        Self {
            current: None,
            previous: None,
        }
    }
}
impl<T> OfferWindow<T> {
    fn find(&self, predicate: impl Fn(&T) -> bool) -> Option<&T> {
        self.current
            .iter()
            .chain(self.previous.iter())
            .find(|offer| predicate(offer))
    }
    fn permits_new_start(&self, request: impl Fn(&T) -> Option<V2ArchiveHistoryCursor>) -> bool {
        // A terminal second page does not invalidate a retained first reply.
        // Start has no extra bit distinguishing a delayed retry from refresh.
        self.find(|offer| request(offer).is_none()).is_none()
    }
    #[must_use]
    fn push(&mut self, value: T) -> Option<T> {
        let retired = self.previous.take();
        self.previous = self.current.take();
        self.current = Some(value);
        retired
    }
}
impl RetiredSweeps {
    fn keep(&mut self, value: Option<IndexedReviewSweep>) {
        if let Some(value) = value {
            let slot = self
                .0
                .iter_mut()
                .find(|slot| slot.is_none())
                .expect("one call retires at most an old and a new sweep");
            *slot = Some(value);
        }
    }
}

pub(super) struct IndexedReviewSweep {
    target: V2RemovedReviewTarget,
    founder: OwnerFactId,
    connection: ConnectionLease,
    scope: RelayScope,
    seed: Zeroizing<[u8; 32]>,
    sequence: u64,
    offers: OfferWindow<Arc<IndexedOffer>>,
    due: u64,
}
impl IndexedReviewSweep {
    pub(super) fn expired(&self, scope: RelayScope, now: u64) -> bool {
        self.scope != scope || self.due <= now || !self.connection.is_live()
    }
    fn same(&self, request: &ReviewRequest) -> bool {
        self.target == request.target
            && self.founder == request.founder
            && self.scope == request.scope
            && self.connection.is_same(&request.connection)
    }
    fn token(&self, offer: bool, sequence: u64) -> V2ArchiveHistoryCursor {
        let mut input = [0u8; 9];
        input[0] = u8::from(offer);
        input[1..].copy_from_slice(&sequence.to_be_bytes());
        V2ArchiveHistoryCursor::from_bytes(*blake3::keyed_hash(&self.seed, &input).as_bytes())
    }
    fn request(&self, cursor: Option<V2ArchiveHistoryCursor>) -> Option<&Arc<IndexedOffer>> {
        self.offers.find(|offer| offer.requested == cursor)
    }
    fn offered(
        &self,
        token: V2ArchiveHistoryCursor,
        action: ActionId,
    ) -> Option<&Arc<IndexedOffer>> {
        self.offers
            .find(|offer| offer.offer == token && offer.actions.binary_search(&action).is_ok())
    }
    fn holds(&self, offer: &Arc<IndexedOffer>) -> bool {
        self.offers
            .find(|actual| Arc::ptr_eq(actual, offer))
            .is_some()
    }
}

pub(super) struct IndexedReviewPagePlan {
    offer: Arc<IndexedOffer>,
}
pub(super) struct IndexedReviewOriginalPlan {
    offer: Arc<IndexedOffer>,
    action: ActionId,
}
impl IndexedReviewPagePlan {
    pub(super) fn require_current(
        &self,
        store: &ServerStore,
        scope: SharedHistoryScope,
        admission: OwnerFactId,
    ) -> Result<(), Refusal> {
        store
            .require_selected_removed_review_admission_page(scope, admission, &self.offer.page)
            .map_err(page_error)
    }
    pub(super) fn wire_page(&self) -> Result<V2RemovedReviewPage, Refusal> {
        V2ArchiveHistoryPage::new(self.offer.actions.clone(), self.offer.next)
            .and_then(|page| V2RemovedReviewPage::new(self.offer.offer, page))
            .map_err(|_| Refusal::Failed)
    }
}
impl IndexedReviewOriginalPlan {
    pub(super) fn action(&self) -> ActionId {
        self.action
    }
    pub(super) fn require_current(
        &self,
        store: &ServerStore,
        scope: SharedHistoryScope,
        admission: OwnerFactId,
    ) -> Result<(), Refusal> {
        store
            .require_selected_removed_review_admission_page(scope, admission, &self.offer.page)
            .map_err(page_error)
    }
}
fn page_error(error: SharedHistoryRelayPageError) -> Refusal {
    match error {
        SharedHistoryRelayPageError::Stale => Refusal::Stale,
        SharedHistoryRelayPageError::Unavailable(AppError::ChatV2ArchiveBusy) => Refusal::Busy,
        SharedHistoryRelayPageError::Unavailable(_) => Refusal::Failed,
    }
}

impl ReviewRelayState {
    fn finish_indexed(
        &mut self,
        request: &ReviewRequest,
        offer: &Arc<IndexedOffer>,
        now: u64,
    ) -> Result<(), Refusal> {
        let sweep = self.indexed.as_mut().ok_or(Refusal::Stale)?;
        if !sweep.same(request) || !sweep.holds(offer) || !request.connection.is_live() {
            return Err(Refusal::Stale);
        }
        sweep.due = now.saturating_add(CURSOR_IDLE_MS);
        Ok(())
    }
    pub(super) fn finish_indexed_page(
        &mut self,
        request: &ReviewRequest,
        plan: &IndexedReviewPagePlan,
        now: u64,
    ) -> Result<(), Refusal> {
        self.finish_indexed(request, &plan.offer, now)
    }
    pub(super) fn finish_indexed_original(
        &mut self,
        request: &ReviewRequest,
        plan: &IndexedReviewOriginalPlan,
        now: u64,
    ) -> Result<(), Refusal> {
        self.finish_indexed(request, &plan.offer, now)
    }
}

impl<R: CryptoRngCore> ReceiverSource<'_, R> {
    pub(super) fn prepare_indexed_removed_review(
        &self,
        selection: &NativeTextJoinedRowSelection,
        request: &ReviewRequest,
        rng: &mut impl CryptoRngCore,
        authorized: &impl Fn() -> Result<(), AppError>,
    ) -> Result<Plan, Refusal> {
        authorized().map_err(|_| Refusal::Cancelled)?;
        // Declare retired owners BEFORE the guard, so every early return also
        // releases the relay mutex before dropping paid pages/metadata.
        let mut retired_sweeps = RetiredSweeps([None, None]);
        let retired_offer;
        let mut building = BuildingOffer {
            page: None,
            fee: None,
        };
        let mut relay = selection
            .original
            .archive_relay
            .try_lock()
            .map_err(|_| Refusal::Busy)?;
        let review = &mut relay.review;
        if review.indexed_scope != Some(request.scope) {
            return Err(Refusal::Unavailable);
        }
        if review
            .indexed
            .as_ref()
            .is_some_and(|sweep| sweep.expired(request.scope, request.now))
        {
            retired_sweeps.keep(review.indexed.take());
        }
        let same = review
            .indexed
            .as_ref()
            .is_some_and(|sweep| sweep.same(request));
        if request.query == V2RemovedReviewQuery::Page(None) {
            let restart = !same
                || review
                    .indexed
                    .as_ref()
                    .is_some_and(|sweep| sweep.offers.permits_new_start(|offer| offer.requested));
            if restart {
                let mut seed = Zeroizing::new([0; 32]);
                rng.fill_bytes(seed.as_mut());
                retired_sweeps.keep(review.indexed.replace(IndexedReviewSweep {
                    target: request.target,
                    founder: request.founder,
                    connection: request.connection.clone(),
                    scope: request.scope,
                    seed,
                    sequence: 0,
                    offers: OfferWindow::default(),
                    due: request.now.saturating_add(CURSOR_IDLE_MS),
                }));
            }
        } else if !same {
            return Err(Refusal::Stale);
        }
        let archive = self.history_scope(request.scope.channel);
        let sweep = review.indexed.as_mut().ok_or(Refusal::Stale)?;
        if !sweep.same(request) {
            return Err(Refusal::Stale);
        }
        if let V2RemovedReviewQuery::Original { offer, action } = request.query {
            let offer = sweep.offered(offer, action).ok_or(Refusal::Stale)?.clone();
            match self.store.require_selected_removed_review_admission_page(
                archive,
                request.target.admission,
                &offer.page,
            ) {
                Ok(()) => {}
                Err(SharedHistoryRelayPageError::Stale) => {
                    retired_sweeps.keep(review.indexed.take());
                    return Err(Refusal::Stale);
                }
                Err(error) => return Err(page_error(error)),
            }
            return Ok(Plan::IndexedOriginal(IndexedReviewOriginalPlan {
                offer,
                action,
            }));
        }
        let V2RemovedReviewQuery::Page(cursor) = request.query else {
            return Err(Refusal::Stale);
        };
        if let Some(cached) = sweep.request(cursor).cloned() {
            let actions = match self.removed_range_actions(request, &cached.page, authorized) {
                Ok(actions) => actions,
                Err(Refusal::Stale) => {
                    retired_sweeps.keep(review.indexed.take());
                    return Err(Refusal::Stale);
                }
                Err(error) => return Err(error),
            };
            if actions != cached.actions {
                retired_sweeps.keep(review.indexed.take());
                return Err(Refusal::Stale);
            }
            return Ok(Plan::IndexedPage(IndexedReviewPagePlan { offer: cached }));
        }
        // Only the current issued continuation may scan. Unknown/expired
        // tokens cannot trigger a range walk, redraw or clear another sweep.
        let previous = match cursor {
            None => None,
            Some(cursor) => Some(
                &sweep
                    .offers
                    .current
                    .as_ref()
                    .filter(|offer| offer.next == Some(cursor))
                    .ok_or(Refusal::Stale)?
                    .page,
            ),
        };
        building.fee = Some(
            self.metadata
                .reserve_join_node(OFFER_FEE)
                .map_err(|_| Refusal::Busy)?,
        );
        building.page = Some(
            match self.store.selected_removed_review_admission_page(
                archive,
                request.target.admission,
                previous,
            ) {
                Ok(page) => page,
                Err(SharedHistoryRelayPageError::Stale) => {
                    retired_sweeps.keep(review.indexed.take());
                    return Err(Refusal::Stale);
                }
                Err(error) => return Err(page_error(error)),
            },
        );
        let page = building.page.as_ref().ok_or(Refusal::Failed)?;
        let actions = self.removed_range_actions(request, page, authorized)?;
        let sequence = sweep.sequence.checked_add(1).ok_or(Refusal::Failed)?;
        let offer = Arc::new(IndexedOffer {
            requested: cursor,
            offer: sweep.token(true, sequence),
            next: page.has_more_data().then(|| sweep.token(false, sequence)),
            page: building.page.take().ok_or(Refusal::Failed)?,
            actions,
            _fee: building.fee.take().ok_or(Refusal::Failed)?,
        });
        sweep.sequence = sequence;
        retired_offer = sweep.offers.push(offer.clone());
        let result = Plan::IndexedPage(IndexedReviewPagePlan { offer });
        drop(relay);
        drop((retired_sweeps, retired_offer, building));
        Ok(result)
    }

    fn removed_range_actions(
        &self,
        request: &ReviewRequest,
        page: &SelectedRemovedReviewPage,
        authorized: &impl Fn() -> Result<(), AppError>,
    ) -> Result<Vec<ActionId>, Refusal> {
        let archive = self.history_scope(request.scope.channel);
        self.store
            .require_selected_removed_review_admission_page(archive, request.target.admission, page)
            .map_err(page_error)?;
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Stale)?;
        let author = self
            .prefix
            .retired_history_data()
            .iter()
            .find(|author| author.admission_id_data() == request.target.admission)
            .ok_or(Refusal::Stale)?;
        if verifier
            .removed_review_coordinates(author)
            .map_err(|_| Refusal::Stale)?
            != (request.target.removal, request.target.epoch)
        {
            return Err(Refusal::Stale);
        }
        let entries = page.entries_data().collect::<Vec<_>>();
        let mut actions = Vec::with_capacity(PAGE_SIZE);
        self.store
            .visit_selected_shared_history_relay_page(
                archive,
                &entries,
                authorized,
                |entry, action| {
                    authorized()?;
                    if entry.admission != request.target.admission {
                        return Err(refused());
                    }
                    if verifier
                        .require_removed_review_create(author, action)
                        .is_ok()
                    {
                        actions.push(entry.action);
                    }
                    Ok(())
                },
            )
            .map_err(|_| Refusal::Failed)?;
        authorized().map_err(|_| Refusal::Cancelled)?;
        self.store
            .require_selected_removed_review_admission_page(archive, request.target.admission, page)
            .map_err(page_error)?;
        Ok(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_replication::chat::owner_header::OwnerHeaderId;

    #[test]
    fn removed_admission_ranges_offer_window_keeps_two_exact_requests_and_returns_retired_owner() {
        let mut offers = OfferWindow::default();
        assert!(offers.push((None, 1)).is_none());
        assert!(offers.push((Some(2), 3)).is_none());
        assert_eq!(
            offers.find(|(request, _)| request.is_none()),
            Some(&(None, 1))
        );
        assert_eq!(
            offers.find(|(request, _)| *request == Some(2)),
            Some(&(Some(2), 3))
        );
        assert_eq!(offers.push((Some(4), 5)), Some((None, 1)));
        assert!(offers.find(|(request, _)| request.is_none()).is_none());
        assert!(offers.find(|(request, _)| *request == Some(99)).is_none());
        assert_eq!(
            offers.find(|(request, _)| *request == Some(2)),
            Some(&(Some(2), 3))
        );
    }

    #[test]
    fn removed_admission_ranges_terminal_second_page_preserves_the_retained_start_retry() {
        let next = V2ArchiveHistoryCursor::from_bytes([1; 32]);
        let later = V2ArchiveHistoryCursor::from_bytes([2; 32]);
        // Exactly the metadata read by the production Start decision. No
        // fabricated selected page or native permission is constructed here.
        let mut offers = OfferWindow::default();
        assert!(offers.push((None, Some(next))).is_none());
        assert!(offers.push((Some(next), None)).is_none());
        assert!(!offers.permits_new_start(|offer| offer.0));
        assert_eq!(
            offers.find(|offer| offer.0.is_none()),
            Some(&(None, Some(next)))
        );
        assert_eq!(
            offers.find(|offer| offer.0 == Some(next)),
            Some(&(Some(next), None))
        );
        // Once the first reply falls outside the window a tokenless Start
        // can mean a new sweep; expiry/revision also clears the old window.
        assert_eq!(offers.push((Some(later), None)), Some((None, Some(next))));
        assert!(offers.permits_new_start(|offer| offer.0));
    }

    #[test]
    fn removed_admission_ranges_sweep_tokens_and_origin_bind_the_entire_removed_context() {
        let scope = RelayScope {
            head: OwnerHeaderId::from_bytes([1; 32]),
            epoch: 3,
            channel: 7,
        };
        let connection = ConnectionLease::default();
        let mut request = ReviewRequest {
            scope,
            target: V2RemovedReviewTarget {
                admission: OwnerFactId::from_bytes([2; 32]),
                removal: scope.head,
                epoch: 2,
            },
            founder: OwnerFactId::from_bytes([3; 32]),
            query: V2RemovedReviewQuery::Page(None),
            connection: connection.clone(),
            now: 10,
        };
        // These are DATA-policy tests, not fake native founder grants. Actual
        // pages and frozen authority are exercised through the mounted fixture.
        let sweep = IndexedReviewSweep {
            target: request.target,
            founder: request.founder,
            connection,
            scope,
            seed: Zeroizing::new([4; 32]),
            sequence: 0,
            offers: OfferWindow::default(),
            due: 20,
        };
        assert!(sweep.same(&request));
        assert!(!sweep.expired(scope, 19));
        assert!(sweep.expired(scope, 20));
        assert!(sweep.token(true, 1) != sweep.token(false, 1));
        assert!(sweep.token(true, 1) != sweep.token(true, 2));
        let original = request.target;
        request.target.epoch += 1;
        assert!(!sweep.same(&request));
        request.target = original;
        request.target.removal = OwnerHeaderId::from_bytes([5; 32]);
        assert!(!sweep.same(&request));
        request.target = original;
        request.target.admission = OwnerFactId::from_bytes([6; 32]);
        assert!(!sweep.same(&request));
        request.target = original;
        request.founder = OwnerFactId::from_bytes([7; 32]);
        assert!(!sweep.same(&request));
        request.founder = sweep.founder;
        request.connection = ConnectionLease::default();
        assert!(!sweep.same(&request));
        request.connection = sweep.connection.clone();
        request.scope.channel += 1;
        assert!(!sweep.same(&request));
        request.scope = scope;
        request.scope.epoch += 1;
        assert!(!sweep.same(&request));
        request.scope = scope;
        request.scope.head = OwnerHeaderId::from_bytes([8; 32]);
        assert!(!sweep.same(&request));
    }
}
