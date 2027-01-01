//! The founder recovers a member's Edit and its missed Create from that
//! member's own outbox, over the real approved TCP connection.
use super::*;
use crate::store::{
    MemberSaveJobReport, MemberSaveNativeAdmission, NativeTextFounderDependencyProvider,
    NativeTextFounderDependencyResponse, NativeTextFounderFrameOutcome,
    NativeTextFounderMemberReceiver, NativeTextJoinedDependencyProvider,
    NativeTextJoinedMemberFinalPreparation, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, NativeTextMemberPreparation,
};
use catcoms_net::NativeChatMemberGossipError;
use catcoms_replication::chat::owner_facts::OwnerFactId;
use catcoms_rt::{PeerId, TransportError};
use std::future::Future;

type FounderPreparation = NativeTextMemberPreparation<MeshService, ChaCha20Rng>;
type MemberPreparation = NativeTextJoinedSelectionPreparation<ChaCha20Rng>;

pub(super) struct Context<'a, Founder, Member> {
    pub(super) founder: Founder,
    pub(super) member: Member,
    pub(super) row: &'a NativeTextJoinedRowSelection,
    pub(super) channel: u128,
    pub(super) founder_contact: (PeerId, OwnerFactId),
    /// It has already answered this member's signed Discovery probe.
    pub(super) provider: &'a NativeTextFounderDependencyProvider<ChaCha20Rng>,
    pub(super) caller: &'a RequestCancellation,
    pub(super) rng: &'a mut catcoms_rt::OsCryptoRng,
}

impl<Founder, Member> Context<'_, Founder, Member>
where
    Founder: Fn() -> FounderPreparation,
    Member: Fn() -> MemberPreparation,
{
    /// Save in the member's outbox only. Nothing is published.
    fn save(&mut self, draft: V2MemberSignRequest<'_>) -> ActionId {
        assert_eq!(
            (self.member)().prepare_member_save(
                self.row,
                V2MemberSignRequest { ..draft },
                self.caller,
                self.rng,
            ),
            Ok(V2MemberSaveOutcome::Ready),
        );
        let mut admission = Some(
            (self.member)()
                .finish_member_admission(self.row.clone(), draft.token, self.caller)
                .unwrap(),
        );
        let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut admission,
            self.caller,
            MemberSaveNativeAdmission::new((), self.caller.clone()),
        )
        .unwrap();
        assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
        let (action, _) = (self.member)()
            .lookup_saved_member(self.row, &draft, self.caller, self.rng)
            .unwrap()
            .unwrap();
        action
    }

    /// Send one founder request and let the member serve exactly that one.
    async fn exchange<T>(
        &mut self,
        service: &mut NativeTextJoinedDependencyProvider,
        request: impl Future<Output = Result<T, TransportError>>,
    ) -> T {
        let serve = async {
            let incoming = service.next().await.expect("the founder's request");
            (self.member)()
                .serve_dependency_request(
                    self.row,
                    self.channel,
                    incoming,
                    self.caller.clone(),
                    self.rng,
                )
                .unwrap();
        };
        let (reply, ()) = tokio::time::timeout(Duration::from_secs(12), async {
            tokio::join!(request, serve)
        })
        .await
        .expect("bounded exchange with the connected author");
        reply.unwrap()
    }

    fn recover(
        &self,
        receiver: &NativeTextFounderMemberReceiver<ChaCha20Rng>,
        response: &NativeTextFounderDependencyResponse,
    ) -> NativeTextFounderFrameOutcome {
        (self.founder)()
            .recover_founder_dependency_with_followup(
                receiver,
                response,
                true,
                &TestArchiveAdmission,
            )
            .unwrap()
    }
}

/// Fetch the Edit first. Its Create is only in the author's own outbox, so an
/// archive request for it would be a miss and would leave both unrecovered.
pub(super) async fn recover_edit_before_its_create<Founder, Member>(
    mut context: Context<'_, Founder, Member>,
) where
    Founder: Fn() -> FounderPreparation,
    Member: Fn() -> MemberPreparation,
{
    let channel = context.channel;
    let body = Body::Create {
        text: "Written while the founder was away".into(),
        reply_to: None,
    };
    let create = context.save(V2MemberSignRequest {
        token: [0xb1; 32],
        channel,
        body: &body,
        parents: &[],
        dependencies: &[],
    });
    let body = Body::Edit {
        create,
        text: "Edited while the founder was away".into(),
    };
    let edit = context.save(V2MemberSignRequest {
        token: [0xb2; 32],
        channel,
        body: &body,
        parents: &[create],
        dependencies: &[],
    });
    let (peer, admission) = context.founder_contact;
    context
        .row
        .replace_history_contact_for_test(peer, admission);

    let receiver = loop {
        let prepared = (context.founder)()
            .prepare_founder_member_ingress(channel, context.caller.clone())
            .unwrap();
        match prepared.open().await {
            Ok(receiver) => break receiver,
            Err(NativeChatMemberGossipError::Busy) => tokio::task::yield_now().await,
            Err(error) => panic!("the founder's receiver could not open: {error}"),
        }
    };
    let mut service = (context.member)()
        .attach_dependency_provider(context.row, context.caller.clone())
        .unwrap();
    let holder = context
        .provider
        .archive_peers()
        .unwrap()
        .candidates()
        .unwrap()
        .pop()
        .expect("the answered probe made this member a holder");

    let mut inventory = (context.founder)()
        .prepare_founder_own_outbox_inventory(&receiver, &holder)
        .unwrap();
    let page = loop {
        let reply = context.exchange(&mut service, inventory.receive()).await;
        let page = (context.founder)()
            .open_founder_archive_inventory(&receiver, &reply)
            .unwrap();
        drop(reply);
        if page.actions().contains(&edit) {
            break page;
        }
        let next = page
            .into_continuation()
            .expect("the outbox still has the new Edit");
        inventory = (context.founder)()
            .continue_founder_archive_inventory(&receiver, &next)
            .unwrap();
    };
    let request = (context.founder)()
        .prepare_founder_archive_original(&receiver, &page, edit)
        .unwrap()
        .expect("the founder lacks the Edit");
    drop(page);
    let edited = context.exchange(&mut service, request.receive()).await;
    let NativeTextFounderFrameOutcome::NeedsDependency(request) =
        context.recover(&receiver, &edited)
    else {
        panic!("an Edit cannot stand without its Create");
    };
    let created = context.exchange(&mut service, request.receive()).await;

    // Each original is a new record once. The same reply again is a saved
    // retry, which still counts as archived.
    for (response, action, new_record) in [
        (&created, create, true),
        (&edited, edit, true),
        (&edited, edit, false),
    ] {
        let NativeTextFounderFrameOutcome::Retained(saved) = context.recover(&receiver, response)
        else {
            panic!("the author's own outbox supplies both originals");
        };
        assert_eq!(
            (saved.action, saved.archived, saved.archive_new_record),
            (action, Some(true), new_record),
        );
    }
}
