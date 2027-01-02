//! Real MLS Add/Welcome plus the authenticated Core prefix for its two
//! members. This fixture checks the exchange codec; the App still owns
//! passive policy, real transport leases, and response admission.
use super::*;
use crate::{
    owner_v2::{
        DiscoveredV2Member, DiscoveryEndpoint, OpenedV2MemberDependencyRequest,
        OpenedV2MemberDiscovery, V2ArchiveHistoryPage, V2JoinedMemberHistoryAccess,
        V2MemberDependencyRoute, V2MemberEnvelopeScopeData, V2MemberHistoryCursor,
        V2MemberHistoryEntry, V2MemberHistoryPage,
    },
    V2MemberContactData, V2_MEMBER_CONTACT_BYTES,
};
use catcoms_replication::chat::{
    owner_facts::OwnerFactId, ActionDraft, ActionId, ActionSpec, Body, Realm,
    V2GeneralPrefixVerifier, MAX_ACTION_BYTES,
};
use catcoms_rt::PeerId;
use rand_core::SeedableRng;

fn signed_contact(
    verifier: &V2GeneralPrefixVerifier,
    admission: OwnerFactId,
    device: &MlsDevice,
    transport_key: u8,
) -> (PeerId, [u8; V2_MEMBER_CONTACT_BYTES]) {
    let mut peer = [transport_key; 38];
    peer[..6].copy_from_slice(&[0, 36, 8, 1, 18, 32]);
    let replay = verifier.replay_data();
    let mut raw = [0; V2_MEMBER_CONTACT_BYTES];
    let (preimage, signature) = raw.split_at_mut(V2_MEMBER_CONTACT_BYTES - 64);
    let mut fields = &mut preimage[..];
    for part in [
        b"mewtual/chat/v2/member-contact/v1\0".as_slice(),
        replay.profile().id().as_bytes(),
        replay.header().id().as_bytes(),
        admission.as_bytes(),
        &replay.mls_epoch_data().to_be_bytes(),
        &peer,
        &7012u16.to_be_bytes(),
    ] {
        let (target, rest) = fields.split_at_mut(part.len());
        target.copy_from_slice(part);
        fields = rest;
    }
    assert!(fields.is_empty());
    signature.copy_from_slice(&device.sign(preimage).unwrap());
    (PeerId::new(*blake3::hash(&peer).as_bytes()), raw)
}

#[test]
fn passive_discovery_requires_both_current_signed_peers_and_the_exact_reply() {
    let (original, _reservation, _opened, _fee) = prepared_node(0xf101);
    let mut node = original.prepare_governance_data().unwrap();
    let genesis = node.genesis_data();
    let mut selected = governance(
        genesis.profile,
        genesis.admission,
        genesis.header,
        genesis.state,
    );
    let mut identical = governance(
        genesis.profile,
        genesis.admission,
        genesis.header,
        genesis.state,
    );
    let founder = genesis.admission.admission_id();
    let stale = signed_contact(
        &selected.verifier,
        founder,
        &node.node.seed.body.device,
        0x61,
    );

    let native = Native::new();
    let paid = Arc::new(AtomicUsize::new(0));
    let join = Request::new(&node, 74);
    begin(&mut node, &native, &paid, join.data());
    node.execute_add_data_native(join.data()).unwrap();
    node.prepare_admission_data(selected.verifier.replay_data())
        .unwrap();
    node.sign_admission_native().unwrap();
    node.materialize_admission_data().unwrap();
    let welcome = node.completed_add_data().unwrap().welcome_data().to_vec();
    let member = node
        .pending
        .as_ref()
        .unwrap()
        .body
        .as_ref()
        .unwrap()
        .admission_id();
    let pending = node.pending.as_ref().unwrap();
    let header = pending.header.as_ref().unwrap();
    let mut candidate = Some(
        identical
            .verifier
            .derive_successor(
                header,
                ReplayBody::Admission(pending.body.as_ref().unwrap()),
                pending.unsigned.as_ref().unwrap().image_data(),
            )
            .unwrap(),
    );
    let selection = V2HostSelectionExpectation::from_trusted_host(header.id(), header.spec().state);
    let _retired_identical = identical
        .verifier
        .advance_host_selected(&selection, &mut candidate)
        .unwrap();
    let _retired = install_for_test(&mut node, &mut selected.verifier);
    let joined = ServerGroup::join(&join._peer, &welcome).unwrap();
    let a = &node.node.seed.body;
    let (requester, sender) = signed_contact(&selected.verifier, founder, &a.device, 0x61);
    let (provider, receiver) = signed_contact(&selected.verifier, member, &join._peer, 0x62);
    let sender = V2MemberContactData::decode(&sender).unwrap();
    let receiver = V2MemberContactData::decode(&receiver).unwrap();
    let route = V2MemberDependencyRoute {
        requester,
        provider,
    };
    let send = DiscoveryEndpoint {
        group: &a.group,
        device: &a.device,
        verifier: &selected.verifier,
        route,
        local: founder,
    };
    let receive = DiscoveryEndpoint {
        group: &joined,
        device: &join._peer,
        verifier: &selected.verifier,
        route,
        local: member,
    };
    let mut rng = ChaCha20Rng::seed_from_u64(0xf102);

    let request = send.prepare(&sender, &mut rng).unwrap();
    assert!(OpenedV2MemberDiscovery::recognizes(request.wire_data()));
    let opened = receive.open_request(request.wire_data()).unwrap();
    assert_eq!(opened.requester_data().peer_data(), requester);
    assert_eq!(opened.requester_data().admission_data(), founder);
    assert!(opened.requester_data().is_live_cached());
    let reply = receive.seal_reply(&opened, &receiver, &mut rng).unwrap();
    let checked = send.open_reply(&request, &reply).unwrap();
    assert_eq!(checked.peer_data(), provider);
    assert_eq!(checked.admission_data(), member);
    assert!(checked.is_live_cached());

    let next = send.prepare(&sender, &mut rng).unwrap();
    assert!(send.open_reply(&next, &reply).is_err());
    assert!(send.open_reply(&request, request.wire_data()).is_err());
    assert!(receive.open_request(&reply).is_err());
    let mut changed = reply;
    *changed.last_mut().unwrap() ^= 1;
    assert!(send.open_reply(&request, &changed).is_err());
    assert!(receive.seal_reply(&opened, &sender, &mut rng).is_err());
    assert!(send.prepare(&receiver, &mut rng).is_err());
    assert!(send
        .prepare(&V2MemberContactData::decode(&stale.1).unwrap(), &mut rng)
        .is_err());

    let impersonator = DiscoveryEndpoint {
        route: V2MemberDependencyRoute {
            requester: PeerId::from_u64(0xf103),
            provider,
        },
        ..receive
    };
    assert!(impersonator.open_request(request.wire_data()).is_err());
    let other_group = ServerGroup::create(&join._peer).unwrap();
    let wrong_group = DiscoveryEndpoint {
        group: &other_group,
        route,
        ..impersonator
    };
    assert!(wrong_group.open_request(request.wire_data()).is_err());
    node.member = Some(selected.verifier.admission(founder).unwrap());
    node.native_origin = Some(native.source.observe());
    founder_own_inventory_requires_its_discovered_requester(
        &node,
        (&selected.verifier, &identical.verifier),
        &native,
        (&joined, &join._peer, member),
        &mut rng,
    );
    selected.live.0.store(false, SeqCst);
    assert!(!opened.requester_data().is_live_cached());
    assert!(!checked.is_live_cached());
}

fn founder_own_inventory_requires_its_discovered_requester(
    node: &Node,
    (verifier, identical): (&V2GeneralPrefixVerifier, &V2GeneralPrefixVerifier),
    native: &Native,
    (joined, device, member): (&ServerGroup, &MlsDevice, OwnerFactId),
    rng: &mut ChaCha20Rng,
) {
    let (requester, card) = signed_contact(verifier, member, device, 0x62);
    let mut public_peer = [0x61; 38];
    public_peer[..6].copy_from_slice(&[0, 36, 8, 1, 18, 32]);
    let provider = PeerId::new(*blake3::hash(&public_peer).as_bytes());
    let route = V2MemberDependencyRoute {
        requester,
        provider,
    };
    let send = DiscoveryEndpoint {
        group: joined,
        device,
        verifier,
        route,
        local: member,
    };
    let card = V2MemberContactData::decode(&card).unwrap();
    let probe = send.prepare(&card, rng).unwrap();
    let source = native.source.observe();
    let mut ends = NativeChatKeyEnds::new();
    let mut wrong = native.cut(NativeChatKeyPurpose::MemberAction);
    let mut cut = native.cut(NativeChatKeyPurpose::MemberContact);
    let mut access = node.select_member_dependency_access(verifier, 17).unwrap();
    // This fixture has a MemNetwork test peer. App's TCP test substitutes the
    // canonical linked actor instead of setting a fixture address here.
    access.local = provider;
    let checked = access
        .open_member_discovery_request(verifier, requester, probe.wire_data())
        .unwrap();
    assert!(access
        .open_member_discovery_request(verifier, provider, probe.wire_data())
        .is_err());
    assert!(access
        .sign_member_contact_native(
            verifier,
            (&public_peer, 7012),
            (&source, &mut wrong, &mut ends)
        )
        .is_err());
    let founder_card = access
        .sign_member_contact_native(
            verifier,
            (&public_peer, 7012),
            (&source, &mut cut, &mut ends),
        )
        .unwrap();
    let founder_card = V2MemberContactData::decode(&founder_card).unwrap();
    let answer = access
        .seal_member_discovery_reply(verifier, &checked, &founder_card, rng)
        .unwrap();
    let reflected = send.open_reply(&probe, &answer).unwrap();
    let history = V2JoinedMemberHistoryAccess {
        group: joined,
        device,
        scope: V2MemberEnvelopeScopeData::for_selected_prefix(verifier, 17).unwrap(),
        local: requester,
    };
    let cursor = V2MemberHistoryCursor::first();
    let request = history.prepare_request(provider, cursor, rng).unwrap();
    assert!(access
        .open_member_history_request(verifier, &reflected, request.wire_data())
        .is_err());
    let requester = checked.into_requester();
    assert_eq!(
        verifier.replay_data().header().id(),
        identical.replay_data().header().id()
    );
    assert!(requester
        .require_recipient(identical, (founder_card_admission(&founder_card), provider))
        .is_err());
    let selected = access
        .open_member_history_request(verifier, &requester, request.wire_data())
        .unwrap();
    let action = catcoms_replication::chat::ActionId::from_bytes([61; 32]);
    let page =
        V2MemberHistoryPage::new(cursor, 1, vec![V2MemberHistoryEntry { ordinal: 0, action }])
            .unwrap();
    let reply = access
        .seal_member_history_reply(verifier, &requester, &selected, &page, rng)
        .unwrap();
    let opened = history.open_reply(provider, &request, &reply).unwrap();
    assert_eq!(opened.entries()[0].action, action);

    let request = access
        .prepare_archive_page(verifier, &requester, None, rng)
        .unwrap();
    let held = history
        .open_archive_page_request(provider, request.wire_data())
        .unwrap();
    let page = V2ArchiveHistoryPage::new(vec![action], None).unwrap();
    let reply = history
        .seal_archive_page(provider, &held, &page, rng)
        .unwrap();
    assert_eq!(
        access
            .open_archive_page_reply(verifier, &requester, &request, &reply)
            .unwrap()
            .actions(),
        &[action],
    );
    let repeat = access
        .prepare_archive_page(verifier, &requester, None, rng)
        .unwrap();
    assert!(access
        .open_archive_page_reply(verifier, &requester, &repeat, &reply)
        .is_err());
    assert!(access
        .open_archive_page_reply(identical, &requester, &request, &reply)
        .is_err());
    assert!(access
        .prepare_archive_page(verifier, &reflected, None, rng)
        .is_err());
    let exact = access
        .prepare_archive_original(verifier, &requester, action, rng)
        .unwrap();
    assert!(
        crate::owner_v2::OpenedV2MemberDependencyRequest::recognizes_archive_relay(
            exact.wire_data()
        )
    );
    founder_recovers_only_the_holders_own_outbox(
        node,
        (verifier, identical),
        (joined, device, member),
        (&requester, &reflected),
        provider,
        rng,
    );
}

fn founder_recovers_only_the_holders_own_outbox(
    node: &Node,
    (verifier, identical): (&V2GeneralPrefixVerifier, &V2GeneralPrefixVerifier),
    (joined, device, member): (&ServerGroup, &MlsDevice, OwnerFactId),
    (holder, founder): (&DiscoveredV2Member, &DiscoveredV2Member),
    local: PeerId,
    rng: &mut ChaCha20Rng,
) {
    let scope = V2MemberEnvelopeScopeData::for_selected_prefix(verifier, 17).unwrap();
    let route = V2MemberDependencyRoute {
        requester: local,
        provider: holder.peer_data(),
    };
    let select = || {
        let mut access = node.select_member_dependency_access(verifier, 17).unwrap();
        access.local = local;
        access
    };
    let own = signed_create(verifier, member, device);

    let access = select();
    let history = V2JoinedMemberHistoryAccess {
        group: joined,
        device,
        scope,
        local: holder.peer_data(),
    };
    let cursor = V2MemberHistoryCursor::first();
    let request = access
        .prepare_holder_history_page(verifier, holder, cursor, rng)
        .unwrap();
    let held = history.open_request(local, request.wire_data()).unwrap();
    let entry = V2MemberHistoryEntry {
        ordinal: 0,
        action: own.0,
    };
    let page = V2MemberHistoryPage::new(cursor, 9, vec![entry]).unwrap();
    let reply = history.seal_reply(local, &held, &page, rng).unwrap();
    let opened = access
        .open_holder_history_page_reply(verifier, holder, &request, &reply)
        .unwrap();
    assert_eq!(opened.entries()[0].action, own.0);
    assert_eq!(opened.continuation().unwrap().bounds(), (8, Some(9)));
    let repeat = access
        .prepare_holder_history_page(verifier, holder, cursor, rng)
        .unwrap();
    assert!(access
        .open_holder_history_page_reply(verifier, holder, &repeat, &reply)
        .is_err());
    assert!(access
        .open_holder_history_page_reply(identical, holder, &request, &reply)
        .is_err());
    assert!(access
        .prepare_holder_history_page(verifier, founder, cursor, rng)
        .is_err());

    let founder_end = (access.group, access.device);
    let answer = |(group, device): (&ServerGroup, &MlsDevice),
                  wire: &[u8],
                  saved: (OwnerFactId, &[u8]),
                  rng: &mut ChaCha20Rng| {
        OpenedV2MemberDependencyRequest::open(group, device, scope, route, wire)
            .unwrap()
            .seal_reply(group, device, &scope, route, Some(saved), rng)
            .unwrap()
    };
    let request = access
        .prepare_holder_original(verifier, holder, own.0, rng)
        .unwrap();
    assert!(!OpenedV2MemberDependencyRequest::recognizes_archive_relay(
        request.wire_data()
    ));
    let reply = answer((joined, device), request.wire_data(), (member, &own.1), rng);
    let opened = access
        .open_archive_original(verifier, holder, &request, &reply)
        .unwrap()
        .unwrap();
    assert_eq!(opened.admission_data(), member);
    assert_eq!(opened.original_data(), own.1.as_slice());

    // A changed client can derive the holder's reply key from the shared
    // group. The founder's own live original stands in for another author's.
    let other = founder.admission_data();
    let foreign = signed_create(verifier, other, founder_end.1);
    let access = select();
    let request = access
        .prepare_holder_original(verifier, holder, foreign.0, rng)
        .unwrap();
    let reply = answer(founder_end, request.wire_data(), (other, &foreign.1), rng);
    assert!(access
        .open_archive_original(verifier, holder, &request, &reply)
        .is_err());

    // The same original is valid as an archive relay, so only its use as the
    // holder's own post was refused.
    let access = select();
    let request = access
        .prepare_archive_original(verifier, holder, foreign.0, rng)
        .unwrap();
    let reply = OpenedV2MemberDependencyRequest::open_archive_relay(
        joined,
        device,
        scope,
        route,
        request.wire_data(),
    )
    .unwrap()
    .seal_archive_reply(
        joined,
        device,
        &scope,
        route,
        Some((other, foreign.1.as_slice())),
        rng,
    )
    .unwrap();
    let opened = access
        .open_archive_original(verifier, holder, &request, &reply)
        .unwrap()
        .unwrap();
    assert_eq!(opened.admission_data(), other);
}

fn signed_create(
    verifier: &V2GeneralPrefixVerifier,
    admission: OwnerFactId,
    device: &MlsDevice,
) -> (ActionId, Vec<u8>) {
    let scope = V2MemberEnvelopeScopeData::for_selected_prefix(verifier, 17).unwrap();
    let realm = Realm::new(&scope.group, scope.channel).unwrap();
    let author = verifier.admission(admission).unwrap();
    let labels = author.admission_data().ordinary_labels(&realm).unwrap();
    let signer: [u8; 32] = device.public_key_bytes().try_into().unwrap();
    let draft = ActionDraft::new(
        ActionSpec {
            realm,
            basis: labels.basis,
            grant: labels.grant,
            nonce: [18; 16],
            presented_ms: 1,
            parents: vec![],
            body: Body::Create {
                text: "An author's own post".into(),
                reply_to: None,
            },
        },
        signer,
    )
    .unwrap();
    let raw = device
        .sign_retained_ed25519_bounded(&signer, draft.signing_bytes_data(), MAX_ACTION_BYTES)
        .unwrap();
    let action = draft.complete_raw64(raw).unwrap();
    (action.id(), action.encode())
}

fn founder_card_admission(card: &V2MemberContactData<'_>) -> OwnerFactId {
    OwnerFactId::from_bytes(*card.admission_data().as_bytes())
}
