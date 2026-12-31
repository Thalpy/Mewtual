//! Real approved TCP traffic from B to the indexed C holder. These fixture
//! callbacks only recapture the existing original native rows; they do not
//! supply a signer, synthetic Admission, Store or mutable SDK reference.
use super::*;
use crate::store::persistence::governance_layout::joined::shared_history::observe_relay_scans_for_test;
use crate::store::{
    MemberSaveJobReport, MemberSaveNativeAdmission, NativeTextJoinedDependencyProvider,
    NativeTextJoinedHistoryExchange, NativeTextJoinedHistoryPage, NativeTextJoinedMemberLedger,
    NativeTextJoinedMemberReceiver, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation,
};
use catcoms_net::NativeChatMemberGossipEvent;
use catcoms_rt::PeerId;

type Preparation = NativeTextJoinedSelectionPreparation<rand_chacha::ChaCha20Rng>;

pub(super) struct Context<'a, Provider, Requester> {
    pub(super) provider: Provider,
    pub(super) requester: Requester,
    pub(super) provider_row: &'a NativeTextJoinedRowSelection,
    pub(super) requester_row: &'a NativeTextJoinedRowSelection,
    pub(super) channel: u128,
    pub(super) peer: PeerId,
    pub(super) expected: &'a [(ActionId, blake3::Hash)],
    pub(super) fetch: (ActionId, blake3::Hash),
    pub(super) caller: &'a RequestCancellation,
    pub(super) provider_rng: &'a mut rand_chacha::ChaCha20Rng,
    pub(super) requester_rng: &'a mut catcoms_rt::OsCryptoRng,
    pub(super) live_receive: &'a mut (NativeTextJoinedMemberReceiver, NativeTextJoinedMemberLedger),
}

fn ids(page: &NativeTextJoinedHistoryPage) -> Vec<ActionId> {
    assert!(
        page.data().is_none(),
        "a relayed archive is not the holder's authored outbox"
    );
    assert!(page.action_at(8).is_none());
    (0..8).filter_map(|index| page.action_at(index)).collect()
}

impl<Provider, Requester> Context<'_, Provider, Requester>
where
    Provider: Fn() -> Preparation,
    Requester: Fn() -> Preparation,
{
    async fn receive_page(
        &mut self,
        service: &mut NativeTextJoinedDependencyProvider,
        exchange: NativeTextJoinedHistoryExchange,
    ) -> NativeTextJoinedHistoryPage {
        let serving = async {
            let request = service
                .next()
                .await
                .expect("the exact approved indexed page request");
            (self.provider)().serve_dependency_request(
                self.provider_row,
                self.channel,
                request,
                self.caller.clone(),
                self.provider_rng,
            )
        };
        let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(exchange.receive(), serving)
        })
        .await
        .expect("bounded indexed page exchange on the actual existing TCP route");
        served.unwrap();
        (self.requester)()
            .open_history_response(self.requester_row, response.unwrap(), self.caller)
            .unwrap()
    }

    fn continuation(
        &mut self,
        page: &NativeTextJoinedHistoryPage,
    ) -> NativeTextJoinedHistoryExchange {
        (self.requester)()
            .prepare_history_continuation(
                self.requester_row,
                page,
                self.caller.clone(),
                self.requester_rng,
            )
            .unwrap()
            .expect("another exact selected-root page exists")
    }

    /// Run the real send and archive selection with a continuation in hand.
    async fn append_live_original(&mut self) -> (ActionId, blake3::Hash) {
        let body = Body::Create {
            text: "Ordinary live arrival during indexed catch-up".into(),
            reply_to: None,
        };
        let draft = V2MemberSignRequest {
            token: [0xe5; 32],
            channel: self.channel,
            body: &body,
            parents: &[],
            dependencies: &[],
        };
        let sender = &self.requester;
        let receiver = &self.provider;
        let sender_row = self.requester_row;
        let caller = self.caller;
        let sender_rng = &mut *self.requester_rng;
        let receiver_rng = &mut *self.provider_rng;
        let (ingress, ledger) = &mut *self.live_receive;
        assert_eq!(
            sender().prepare_member_save(
                sender_row,
                V2MemberSignRequest { ..draft },
                caller,
                sender_rng,
            ),
            Ok(V2MemberSaveOutcome::Ready),
        );
        let mut admission = Some(
            sender()
                .finish_member_admission(sender_row.clone(), draft.token, caller)
                .unwrap(),
        );
        let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut admission,
            caller,
            MemberSaveNativeAdmission::new((), caller.clone()),
        )
        .unwrap();
        assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
        let (action, ordinal) = sender()
            .lookup_saved_member(sender_row, &draft, caller, sender_rng)
            .unwrap()
            .unwrap();
        let digest = blake3::hash(
            sender()
                .read_member_dependency(sender_row, self.channel, action, caller, sender_rng)
                .unwrap()
                .unwrap()
                .original_bytes(),
        );
        let send = async {
            let publication = sender()
                .prepare_member_publication(sender_row, caller.clone(), sender_rng)
                .unwrap()
                .expect("the new exact original owes publication");
            let receipt = publication.submit().await.unwrap().unwrap();
            assert_eq!(
                sender()
                    .checkpoint_member_publication(&mut Some(receipt), caller, sender_rng)
                    .unwrap(),
                ordinal + 1,
            );
        };
        let receive = async {
            while let Some(event) = ingress.next().await {
                let NativeChatMemberGossipEvent::Frame(frame) = event else {
                    continue;
                };
                let (original, _) = receiver()
                    .receive_member_frame(ledger, &frame, caller)
                    .unwrap();
                if original.action_id_data() == action {
                    assert_eq!(original.original_digest_for_test(), digest);
                    assert!(receiver()
                        .archive_received_member(ledger, &original, caller, receiver_rng)
                        .unwrap()
                        .is_some());
                    return;
                }
            }
            panic!("the indexed holder must receive the live original");
        };
        tokio::time::timeout(Duration::from_secs(15), async {
            tokio::join!(send, receive)
        })
        .await
        .expect("ordinary publication and archive selection on the original TCP connection");
        (action, digest)
    }
}

pub(super) async fn exercise<Provider, Requester>(
    mut context: Context<'_, Provider, Requester>,
) -> (NativeTextJoinedHistoryPage, (ActionId, blake3::Hash))
where
    Provider: Fn() -> Preparation,
    Requester: Fn() -> Preparation,
{
    assert_eq!(context.expected.len(), 17);
    assert!(context
        .expected
        .windows(2)
        .all(|pair| pair[0].0 < pair[1].0));
    assert!(context
        .requester_row
        .history_peer_candidates()
        .unwrap()
        .contains(&context.peer));
    assert!((context.provider)()
        .maintain_archive_relay_catalogue(context.provider_row, context.channel, context.caller,)
        .unwrap());
    // This TLS probe records fixed scalar counts at the successful mounted
    // Store locator-read boundary. Both halves below execute on the existing
    // current-thread fixture runtime, with no spawning/SDK loan across await.
    let scanned = observe_relay_scans_for_test();
    let mut service = (context.provider)()
        .attach_dependency_provider(context.provider_row, context.caller.clone())
        .unwrap();
    let start = (context.requester)()
        .prepare_archive_history_exchange(
            context.requester_row,
            context.channel,
            context.peer,
            context.caller.clone(),
            context.requester_rng,
        )
        .unwrap();
    let first = context.receive_page(&mut service, start).await;
    assert_eq!(
        ids(&first),
        context.expected[..8]
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>()
    );
    let exchange = context.continuation(&first);
    let second = context.receive_page(&mut service, exchange).await;
    assert_eq!(
        ids(&second),
        context.expected[8..16]
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>()
    );
    let late = context.append_live_original().await;
    let mut late_expected = vec![context.expected[16].0];
    if context.expected[15].0 < late.0 && late.0 < context.expected[16].0 {
        late_expected.insert(0, late.0);
    }
    let exchange = context.continuation(&second);
    let third = context.receive_page(&mut service, exchange).await;
    assert_eq!(ids(&third), late_expected);
    assert!((context.requester)()
        .prepare_history_continuation(
            context.requester_row,
            &third,
            context.caller.clone(),
            context.requester_rng,
        )
        .unwrap()
        .is_none());
    let union = ids(&first)
        .into_iter()
        .chain(ids(&second))
        .chain(ids(&third))
        .collect::<Vec<_>>();
    let mut swept = context.expected[..16]
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>();
    swept.extend(late_expected);
    assert_eq!(union, swept);
    assert_eq!(scanned.counts(), (3, swept.len(), 8));

    // The only retained provider windows are current and previous. A fresh
    // authenticated request using either issued cursor gets the identical
    // IDs; intentional body rechecks occur without another locator scan.
    let retry = context.continuation(&first);
    let previous = context.receive_page(&mut service, retry).await;
    assert_eq!(ids(&previous), ids(&second));
    let retry = context.continuation(&second);
    let current = context.receive_page(&mut service, retry).await;
    assert_eq!(ids(&current), ids(&third));
    assert_eq!(scanned.counts(), (3, swept.len(), 8));

    assert!(
        matches!(
            (context.requester)().prepare_discovered_original(
                context.requester_row,
                &first,
                context.expected[16].0,
                context.caller.clone(),
                context.requester_rng,
            ),
            Err(V2MemberSaveRefusal::Stale)
        ),
        "an action from a different offer cannot borrow this App page proof"
    );
    // Start is a real fresh sweep now that the oldest Start window has been
    // evicted. Reusing a prior issued continuation cannot adopt the new seed.
    let start = (context.requester)()
        .prepare_archive_history_exchange(
            context.requester_row,
            context.channel,
            context.peer,
            context.caller.clone(),
            context.requester_rng,
        )
        .unwrap();
    let restarted = context.receive_page(&mut service, start).await;
    let mut current = context
        .expected
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>();
    current.push(late.0);
    current.sort_unstable();
    assert_eq!(ids(&restarted), current[..8]);
    assert_eq!(scanned.counts(), (4, swept.len() + 8, 8));
    let old = context.continuation(&first);
    let serving = async {
        let request = service
            .next()
            .await
            .expect("the old issued cursor reached its original holder");
        (context.provider)().serve_dependency_request(
            context.provider_row,
            context.channel,
            request,
            context.caller.clone(),
            context.provider_rng,
        )
    };
    let (refused_reply, refused) = tokio::time::timeout(
        catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
        async { tokio::join!(old.receive(), serving) },
    )
    .await
    .expect("the original bounded refusal, without a new route or larger deadline");
    assert_eq!(refused, Err(V2MemberSaveRefusal::Stale));
    assert!(refused_reply.is_err());
    assert_eq!(
        scanned.counts(),
        (4, swept.len() + 8, 8),
        "an unknown token produced no new successful locator page"
    );

    // Exact fetch remains independently authorized by the current selected
    // signed original. The wire has no offer token. B already owns this
    // original in ID5; this proves C's actual selected body/provenance over
    // TCP, not first discovery of a previously unknown B operation.
    let offered = [&first, &second, &third]
        .into_iter()
        .find(|page| ids(page).contains(&context.fetch.0))
        .unwrap();
    let fetch = (context.requester)()
        .prepare_discovered_original(
            context.requester_row,
            offered,
            context.fetch.0,
            context.caller.clone(),
            context.requester_rng,
        )
        .unwrap();
    let serving = async {
        let request = service
            .next()
            .await
            .expect("the exact offered original request on the same TCP lease");
        (context.provider)().serve_dependency_request(
            context.provider_row,
            context.channel,
            request,
            context.caller.clone(),
            context.provider_rng,
        )
    };
    let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(fetch.receive(), serving)
    })
    .await
    .expect("bounded exact indexed original exchange");
    served.unwrap();
    let mut stage = (context.requester)()
        .prepare_discovered_archive(
            context.requester_row,
            reply.unwrap(),
            context.caller.clone(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(stage.original_digest_for_test(), context.fetch.1);
    assert!((context.requester)()
        .advance_discovered_archive(&mut stage, context.caller, context.requester_rng)
        .unwrap());
    assert!((context.requester)()
        .select_discovered_archive(&stage, context.caller, context.requester_rng)
        .unwrap()
        .is_some());
    assert_eq!(
        (context.requester)()
            .selected_discovered_target(
                context.requester_row,
                offered,
                context.fetch.0,
                context.caller,
            )
            .unwrap(),
        Some(context.fetch.0)
    );
    assert_eq!(scanned.counts(), (4, swept.len() + 8, 8));
    // All service/active wire/staging custody drains here. The returned page
    // is only paid parked DATA and can witness original row/route retirement.
    assert!(restarted.original_connection_live_for_test());
    (restarted, late)
}
