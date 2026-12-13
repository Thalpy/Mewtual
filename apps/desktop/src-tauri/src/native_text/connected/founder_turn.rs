//! A bounded scheduling preference between two already admitted requests.

use crate::server_table::NativeMemberWork;
use catcoms_rt::{RequestAuthority, RequestCancellation};
use std::future::{poll_fn, Future};
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::OwnedMutexGuard;

type Waiting = Mutex<Option<Weak<dyn RequestAuthority>>>;

#[derive(Default)]
pub(super) struct FounderJoinWaiter(Waiting);

struct QueuedJoin<'a>(&'a Waiting);

impl Drop for QueuedJoin<'_> {
    fn drop(&mut self) {
        if let Ok(mut waiting) = self.0.lock() {
            *waiting = None;
        }
    }
}

impl FounderJoinWaiter {
    pub(super) async fn take_join_turn(
        &self,
        work: &NativeMemberWork,
        scope: RequestCancellation,
        original: Arc<dyn RequestAuthority>,
    ) -> Option<OwnedMutexGuard<()>> {
        let mut acquire = std::pin::pin!(work.foreground_for_request(scope, original.as_ref()));
        let mut registered = None;
        poll_fn(|context| {
            let turn = acquire.as_mut().poll(context);
            // Observe only a pending FIFO poll. It can be a cooperative
            // yield, so this hint never guarantees when Join will enter.
            if turn.is_pending() && registered.is_none() {
                let Ok(mut slot) = self.0.try_lock() else {
                    return turn;
                };
                if slot.is_none() {
                    *slot = Some(Arc::downgrade(&original));
                    registered = Some(QueuedJoin(&self.0));
                }
            }
            turn
        })
        .await
    }

    pub(super) async fn take_dependency_turn(
        &self,
        work: &NativeMemberWork,
        scope: RequestCancellation,
        original: &dyn RequestAuthority,
        may_yield: bool,
        owes_turn: &mut bool,
    ) -> Option<OwnedMutexGuard<()>> {
        let permit = work.foreground_for_request(scope.clone(), original).await?;
        if !may_yield || *owes_turn || !self.has_waiting_join() {
            return Some(permit);
        }
        // Yield before App capture. Keep exactly this response and its
        // original lower cancellation while rejoining the regular FIFO.
        *owes_turn = true;
        #[cfg(test)]
        eprintln!("native founder row {work:p} yielded one dependency turn to a waiting Join");
        drop(permit);
        work.foreground_for_request(scope, original).await
    }

    /// Requeue a background scan at most once, before capturing any
    /// metadata. A stream of Joins cannot displace the same scan twice.
    pub(super) async fn before_scan(
        &self,
        work: &NativeMemberWork,
        scope: RequestCancellation,
        permit: OwnedMutexGuard<()>,
    ) -> Option<OwnedMutexGuard<()>> {
        if !self.has_waiting_join() {
            return Some(permit);
        }
        drop(permit);
        work.foreground(scope).await
    }

    fn has_waiting_join(&self) -> bool {
        let original = self
            .0
            .try_lock()
            .ok()
            .and_then(|waiting| waiting.as_ref().and_then(Weak::upgrade));
        original.is_some_and(|authority| authority.authorized())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_rt::Responder;
    use std::task::{Context, Poll, Waker};

    #[tokio::test]
    async fn founder_scan_yields_once_and_keeps_its_new_place() {
        let work = NativeMemberWork::new();
        let scheduling = FounderJoinWaiter::default();
        let (_owner, live) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(live, None);
        let held = work.foreground(scope.clone()).await.unwrap();
        let (join, _reply) = Responder::channel();
        let context = &mut Context::from_waker(Waker::noop());
        let mut join = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            join.cancellation_authority(),
        ));
        assert!(join.as_mut().poll(context).is_pending());
        let mut scan = std::pin::pin!(scheduling.before_scan(&work, scope.clone(), held));
        assert!(scan.as_mut().poll(context).is_pending());
        let Poll::Ready(Some(first)) = join.as_mut().poll(context) else {
            panic!("the waiting Join must precede the scan");
        };
        let (later, _later_reply) = Responder::channel();
        let mut later = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope,
            later.cancellation_authority(),
        ));
        assert!(later.as_mut().poll(context).is_pending());
        drop(first);
        assert!(matches!(scan.as_mut().poll(context), Poll::Ready(Some(_))));
        assert!(matches!(later.as_mut().poll(context), Poll::Ready(Some(_))));
    }

    #[tokio::test]
    async fn queued_founder_join_only_moves_a_discovery_behind_existing_turns() {
        let work = NativeMemberWork::new();
        let scheduling = FounderJoinWaiter::default();
        let (_scope_owner, live) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(live, None);
        let held = work.foreground(scope.clone()).await.unwrap();
        let (discovery, _discovery_reply) = Responder::channel();
        let discovery = discovery.cancellation_authority();
        let (governing, _governing_reply) = Responder::channel();
        let governing = governing.cancellation_authority();
        let (join, _join_reply) = Responder::channel();
        let (later_join, _later_reply) = Responder::channel();
        let mut owes_discovery = false;
        let mut unrelated_debt = false;
        let context = &mut Context::from_waker(Waker::noop());

        let mut discovery = std::pin::pin!(scheduling.take_dependency_turn(
            &work,
            scope.clone(),
            discovery.as_ref(),
            true,
            &mut owes_discovery,
        ));
        assert!(discovery.as_mut().poll(context).is_pending());
        let mut governing = std::pin::pin!(scheduling.take_dependency_turn(
            &work,
            scope.clone(),
            governing.as_ref(),
            false,
            &mut unrelated_debt,
        ));
        assert!(governing.as_mut().poll(context).is_pending());
        let mut join = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            join.cancellation_authority(),
        ));
        assert!(join.as_mut().poll(context).is_pending());
        drop(held);

        assert!(discovery.as_mut().poll(context).is_pending());
        let Poll::Ready(Some(governing)) = governing.as_mut().poll(context) else {
            panic!("the older non-Discovery operation stays in order");
        };
        assert!(join.as_mut().poll(context).is_pending());
        drop(governing);
        let Poll::Ready(Some(join)) = join.as_mut().poll(context) else {
            panic!("one live Join should enter before Discovery");
        };

        let mut later = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            later_join.cancellation_authority(),
        ));
        assert!(later.as_mut().poll(context).is_pending());
        drop(join);
        let Poll::Ready(Some(discovery)) = discovery.as_mut().poll(context) else {
            panic!("the exact Discovery should retain its new FIFO place");
        };
        assert!(later.as_mut().poll(context).is_pending());
        drop(discovery);
        assert!(matches!(later.as_mut().poll(context), Poll::Ready(Some(_))));
    }

    #[tokio::test]
    async fn expired_discovery_preserves_the_next_discovery_turn() {
        let work = NativeMemberWork::new();
        let scheduling = FounderJoinWaiter::default();
        let (_scope_owner, live) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(live, None);
        let held = work.foreground(scope.clone()).await.unwrap();
        let (original, original_reply) = Responder::channel();
        let original = original.cancellation_authority();
        let (join, _join_reply) = Responder::channel();
        let mut owes_discovery = false;
        let context = &mut Context::from_waker(Waker::noop());
        let mut join = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            join.cancellation_authority(),
        ));
        let passed = {
            let mut discovery = std::pin::pin!(scheduling.take_dependency_turn(
                &work,
                scope.clone(),
                original.as_ref(),
                true,
                &mut owes_discovery,
            ));
            assert!(discovery.as_mut().poll(context).is_pending());
            assert!(join.as_mut().poll(context).is_pending());
            drop(held);
            assert!(discovery.as_mut().poll(context).is_pending());
            drop(original_reply);
            discovery.as_mut().poll(context)
        };
        assert!(matches!(passed, Poll::Ready(None)));
        assert!(owes_discovery);

        let Poll::Ready(Some(join)) = join.as_mut().poll(context) else {
            panic!("the first Join keeps its original place");
        };
        let (discovery, _discovery_reply) = Responder::channel();
        let discovery = discovery.cancellation_authority();
        let (later_join, _later_reply) = Responder::channel();
        let mut discovery = std::pin::pin!(scheduling.take_dependency_turn(
            &work,
            scope.clone(),
            discovery.as_ref(),
            true,
            &mut owes_discovery,
        ));
        assert!(discovery.as_mut().poll(context).is_pending());
        let mut later = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            later_join.cancellation_authority(),
        ));
        assert!(later.as_mut().poll(context).is_pending());
        drop(join);
        let Poll::Ready(Some(discovery)) = discovery.as_mut().poll(context) else {
            panic!("an expired Discovery cannot pass its lost turn to a second Join");
        };
        assert!(later.as_mut().poll(context).is_pending());
        drop(discovery);
        assert!(matches!(later.as_mut().poll(context), Poll::Ready(Some(_))));
    }

    #[tokio::test]
    async fn revoked_join_leaves_live_discovery_in_order() {
        let work = NativeMemberWork::new();
        let scheduling = FounderJoinWaiter::default();
        let (_scope_owner, live) = tokio::sync::watch::channel(false);
        let scope = RequestCancellation::new(live, None);
        let held = work.foreground(scope.clone()).await.unwrap();
        let (discovery, _discovery_reply) = Responder::channel();
        let discovery = discovery.cancellation_authority();
        let (join, join_reply) = Responder::channel();
        let mut owes_discovery = false;
        let context = &mut Context::from_waker(Waker::noop());
        let mut join = std::pin::pin!(scheduling.take_join_turn(
            &work,
            scope.clone(),
            join.cancellation_authority(),
        ));
        {
            let mut discovery = std::pin::pin!(scheduling.take_dependency_turn(
                &work,
                scope,
                discovery.as_ref(),
                true,
                &mut owes_discovery,
            ));
            assert!(discovery.as_mut().poll(context).is_pending());
            assert!(join.as_mut().poll(context).is_pending());
            drop(join_reply);
            drop(held);
            assert!(matches!(
                discovery.as_mut().poll(context),
                Poll::Ready(Some(_))
            ));
        }
        assert!(!owes_discovery);
        assert!(matches!(join.as_mut().poll(context), Poll::Ready(None)));
    }
}
