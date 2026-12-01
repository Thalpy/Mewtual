//! Prove the 20-active-Admission boundary of the real durable Add and
//! late Welcome path. The multi-desktop test owns connected convergence.
use super::*;
use catcoms_replication::chat::owner_header::{OwnerBodyId, OwnerHeaderId};
use catcoms_sync::{
    DirectJoinLimits, PreparedV2JoinRequest, V2GoverningJoinDeliveryData, V2JoinResponsePacketData,
    MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES,
};
use std::collections::BTreeMap;

#[test]
fn mounted_founder_retains_twenty_active_admissions_and_the_exact_late_welcome() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(dense_governance_fixture());
        })
        .unwrap()
        .join()
        .unwrap();
}

async fn dense_governance_fixture() {
    use crate::store::critical_namespaces::native_registry::operational::sources::tests::selected_joined;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use crate::store::{NativeTextJoinedStorage, NativeTextRoster};

    fn active_admissions(roster: &NativeTextRoster) -> BTreeMap<OwnerBodyId, [u8; 32]> {
        roster
            .members()
            .iter()
            .map(|member| (member.admission, member.signer))
            .collect()
    }

    const MEMBERS: u8 = 20;
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_joined(directory.path());
    let (owner, row) = activate(
        prepared_mesh_founder_with_clock(&vault, &budget, 0xe8d0, Box::new(SystemClock)),
        &vault,
        &budget,
    );
    let (_live, signal) = tokio::sync::watch::channel(false);
    let caller = RequestCancellation::new(signal, None);
    let capture = || {
        owner.capture_member(
            &row,
            command(&vault, &budget),
            owner.policy.prepare_member().unwrap(),
        )
    };
    let founder = capture().governed_roster(&caller).unwrap();
    assert_eq!(founder.members().len(), 1);
    assert!(founder.members()[0].founder && founder.members()[0].you);
    let mut expected = active_admissions(&founder);
    drop(founder);

    let mut last = None;
    for index in 1..MEMBERS {
        // Use the production Welcome sizes. Every KeyPackage comes from a
        // distinct freshly generated MLS device, and no Admission is removed.
        let invite = capture()
            .finish()
            .unwrap()
            .save_invite([index; 32], 60_000, &caller)
            .unwrap();
        let packet =
            crate::store::NativeTextInvitePacketData::decode(invite.packet_bytes_data()).unwrap();
        let device = catcoms_mls::MlsDevice::generate().unwrap();
        let signer: [u8; 32] = device.public_key_bytes().try_into().unwrap();
        let mut request = PreparedV2JoinRequest::prepare(
            device,
            &packet.binding().spec_data().anchor,
            packet.binding(),
            [index + MEMBERS; 32],
            invite.expires_at_ms() - 1,
            DirectJoinLimits::new(
                512 * 1024,
                2 * 1024 * 1024,
                MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES,
            )
            .unwrap(),
        )
        .unwrap();
        let result = capture()
            .accept_join_request(request.request_bytes_data(), &caller)
            .unwrap_or_else(|error| {
                panic!("Add for active member {} failed: {error:?}", index + 1)
            });
        let response = V2JoinResponsePacketData::decode(result.packet_bytes_data()).unwrap();
        let binding = response.response_data().binding.spec_data();
        let admission = OwnerBodyId::from_bytes(binding.admission);
        assert!(expected.insert(admission, signer).is_none());
        assert_eq!(
            active_admissions(&capture().governed_roster(&caller).unwrap()),
            expected
        );
        if index == MEMBERS - 1 {
            let wire = result.encode_delivery_data().unwrap();
            let delivery = V2GoverningJoinDeliveryData::decode(&wire).unwrap();
            let signed_request = request.request_bytes_data().to_vec();
            let joined = request.finish_governing_join_delivery(&delivery).unwrap();
            joined.validate_initial_state_data().unwrap();
            assert_eq!(joined.facts_data().join_epoch_data(), u64::from(index));
            assert_eq!(joined.facts_data().signer_data(), &signer);
            last = Some((
                OwnerHeaderId::from_bytes(binding.add_header),
                signed_request,
                wire,
            ));
        }
    }
    assert_eq!(expected.len(), usize::from(MEMBERS));
    let (head, request, wire) = last.unwrap();
    let selected = only_named(directory.path(), "text.add.response.v2").with_file_name("head.bin");
    let exact_head = std::fs::read(&selected).unwrap();
    let mut retirement = owner.prepare_retirement().unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while retirement.try_retire().unwrap()
            == crate::store::NativeTextSourceRetirementStatus::Pending
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the original founder runtime and listener close");
    drop((retirement, row, owner, vault));

    let storage = NativeTextJoinedStorage::open_for_native_startup(
        directory.path(),
        SECRET,
        &mut catcoms_rt::OsCryptoRng,
        current_policy(),
    )
    .unwrap();
    let mut recovered = storage
        .prepare_recovered_founder()
        .map_err(|(_, error)| error)
        .unwrap();
    assert_eq!(
        recovered.restore_first_add(&caller).unwrap(),
        (head, u64::from(MEMBERS - 1))
    );
    assert_eq!(
        active_admissions(&recovered.governed_roster(&caller).unwrap()),
        expected
    );
    assert_eq!(
        recovered
            .encode_recovered_join_delivery(&request, &caller)
            .unwrap(),
        wire
    );
    assert_eq!(std::fs::read(selected).unwrap(), exact_head);
}
