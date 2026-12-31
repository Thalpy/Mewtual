//! Real mounted two-way call control. The only fixtures injected below are
//! a missing local pin and a lease mismatch. All contacts come from signed
//! Discovery on the authenticated socket used by the original Join.
use super::*;
use crate::store::{
    NativeTextFounderDependencyProvider, NativeTextJoinedRowSelection,
    NativeTextJoinedSelectionPreparation, V2MemberSaveRefusal as Refusal,
};

pub(super) async fn exercise(
    founder: impl Fn() -> NativeTextMemberPreparation<MeshService, ChaCha20Rng>,
    joined: impl Fn() -> NativeTextJoinedSelectionPreparation<ChaCha20Rng>,
    selection: &NativeTextJoinedRowSelection,
    channel: u128,
    fresh: &RequestCancellation,
    rng: &mut ChaCha20Rng,
) {
    let (host, member) = {
        let roster = joined().governed_roster(selection, fresh).unwrap();
        assert_eq!(roster.members().len(), 2);
        let host = *roster.members().iter().find(|m| m.founder).unwrap();
        let member = *roster.members().iter().find(|m| m.you).unwrap();
        (host, member)
    };
    let (peer, pin) = joined().detach_founder_pin_for_voice_test();
    let (discovery, _probes) = joined().open_member_discovery(selection, fresh).unwrap();
    joined()
        .refresh_discovery_card(selection, &discovery, fresh)
        .unwrap();
    let mut provider = founder()
        .attach_founder_dependency_provider(channel, fresh.clone())
        .unwrap();
    let (mut host_requests, handler) = provider.take_voice_requests().unwrap();
    let mut member_requests = joined()
        .open_voice_requests(selection, fresh, &discovery)
        .unwrap();
    let peers = provider.archive_peers().unwrap();
    let mut prove = async |provider: &mut NativeTextFounderDependencyProvider<ChaCha20Rng>| {
        let probe = joined()
            .prepare_discovery_probe(selection, &discovery, peer, fresh.clone(), rng)
            .unwrap();
        let serve = async {
            let request = provider.next().await.unwrap();
            founder()
                .serve_founder_dependency_request(provider, request)
                .unwrap();
        };
        let ((), reply) = tokio::join!(biased; serve, probe.receive());
        joined()
            .accept_discovery_reply(
                selection,
                &discovery,
                reply.unwrap(),
                fresh,
                SystemClock.monotonic_ms(),
            )
            .unwrap();
    };
    let to_host = || {
        joined().prepare_joined_voice(selection, host.device_id(), host.admission, fresh.clone())
    };
    let to_member = || {
        let holder = peers.candidates().unwrap().pop().expect("signed member");
        founder().prepare_founder_voice(
            &holder,
            member.device_id(),
            member.admission,
            fresh.clone(),
        )
    };

    // A signed genesis proof without the historical pin is workspace-only.
    // The founder can address this member but the member rejects both uses.
    prove(&mut provider).await;
    assert!(matches!(to_host(), Err(Refusal::Unavailable)));
    let reject = async {
        let request = member_requests.next().await.unwrap();
        assert!(!selection.matches_voice_holder(&request, host.admission));
        assert!(matches!(
            joined().open_joined_voice(selection, request, fresh.clone()),
            Err(Refusal::Stale)
        ));
    };
    let ((), result) =
        tokio::join!(biased; reject, to_member().unwrap().request(b"unpinned", fresh.clone()));
    assert!(result.is_err());

    // Pinning the founder cannot promote an already installed proof.
    pin.set(peer).unwrap();
    assert!(matches!(to_host(), Err(Refusal::Unavailable)));
    prove(&mut provider).await;
    let outbound = to_member().unwrap();
    assert_eq!(outbound.pair(), to_host().unwrap().pair());
    let accept = async {
        let request = member_requests.next().await.unwrap();
        assert!(selection.matches_voice_holder(&request, host.admission));
        assert!(!selection.matches_voice_holder(&request, member.admission));
        let call = joined()
            .open_joined_voice(selection, request, fresh.clone())
            .unwrap();
        assert_eq!(
            call.data().unwrap(),
            (host.device_id(), host.admission, &b"offer"[..])
        );
        call.respond(b"answer".to_vec(), fresh.clone()).unwrap();
    };
    let ((), result) = tokio::join!(biased; accept, outbound.request(b"offer", fresh.clone()));
    assert_eq!(result.unwrap(), b"answer");

    // The transport key and selected admission still match. Only the grant's
    // connection differs. Both public founder paths must refuse that proof.
    let other = peers.replace_voice_lease_for_test().await;
    assert!(matches!(to_member(), Err(Refusal::Stale)));
    let reject = async {
        let request = host_requests.next().await.unwrap();
        assert!(!handler.matches_voice_holder(&request, member.admission));
        assert!(matches!(
            founder().open_founder_voice(&handler, request, fresh.clone()),
            Err(Refusal::Stale)
        ));
    };
    let ((), result) =
        tokio::join!(biased; reject, to_host().unwrap().request(b"replacement", fresh.clone()));
    assert!(result.is_err());
    other.revoke();
    assert!(peers.candidates().unwrap().is_empty());
    prove(&mut provider).await;

    let accept = async {
        let request = host_requests.next().await.unwrap();
        assert!(handler.matches_voice_holder(&request, member.admission));
        assert!(!handler.matches_voice_holder(&request, host.admission));
        let call = founder()
            .open_founder_voice(&handler, request, fresh.clone())
            .unwrap();
        assert_eq!(
            call.data().unwrap(),
            (member.device_id(), member.admission, &b"poll"[..])
        );
        call.respond(b"ready".to_vec(), fresh.clone()).unwrap();
    };
    let ((), result) =
        tokio::join!(biased; accept, to_host().unwrap().request(b"poll", fresh.clone()));
    assert_eq!(result.unwrap(), b"ready");

    // Retire Discovery after validation but before releasing a response.
    // Holding the request object must not keep the grant alive.
    let expire = async {
        let request = host_requests.next().await.unwrap();
        assert!(handler.matches_voice_holder(&request, member.admission));
        assert!(!handler.matches_voice_holder(&request, host.admission));
        let call = founder()
            .open_founder_voice(&handler, request, fresh.clone())
            .unwrap();
        assert!(call.data().is_some());
        let grant = call.grant();
        drop(provider);
        assert!(grant.is_cancelled());
        assert!(call.data().is_none());
        assert!(matches!(
            call.respond(b"late".to_vec(), fresh.clone()),
            Err(Refusal::Cancelled)
        ));
    };
    let ((), result) =
        tokio::join!(biased; expire, to_host().unwrap().request(b"queued", fresh.clone()));
    assert!(result.is_err());
}
