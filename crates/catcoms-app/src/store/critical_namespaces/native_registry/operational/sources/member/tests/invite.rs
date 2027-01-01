//! Real whole native runtime, held Current4 and the same member verifier.
//! The harness covers unsigned and signed local storage and exact retry.
use super::super::super::network::tests::prepared_mesh_founder_with_clock;
use super::super::super::tests::selected_governed;
use super::*;
use crate::store::critical_namespaces::{
    current_layout::set_after_original_source_hook_for_test, governance_layout::GOVERNANCE_MARKER,
    ARCHIVE_BOOTSTRAP_ROOT,
};
use crate::store::persistence::governance_layout::joined::{
    shared_history::{
        with_ancestor_fault_for_test, with_display_fault_for_test, with_save_fault_for_test,
        AncestorFault,
    },
    with_history_mount_fault_for_test, HistoryMountFault,
};
use crate::store::persistence::v2_member_outbox::MemberHistoryRead;
use crate::store::persistence::v2_member_transport::with_spent_archive_account_for_test;
use crate::store::NativeTextInviteRecovery;
use catcoms_replication::chat::ActionId;
use catcoms_rt::{Clock, SystemClock};
use std::cell::Cell;
use std::time::Duration;

mod dense_governance;
mod founder_own_outbox;
mod indexed_relay;
mod review_projection;
mod warm_review_authority;
mod warm_review_mutation;

/// What a receiving caller is told about each state of the archive mount.
/// Busy repeats the frame for two seconds, so a broken mount must not say it.
const HISTORY_MOUNT_ANSWERS: [(HistoryMountFault, V2MemberSaveRefusal); 2] = [
    (HistoryMountFault::Held, V2MemberSaveRefusal::Busy),
    (
        HistoryMountFault::Poisoned,
        V2MemberSaveRefusal::Unavailable,
    ),
];

/// What a local read is told when one archive step meets another user of it.
/// Only damage may count as a record that cannot be read.
const ARCHIVE_STEP_ANSWERS: [(AncestorFault, V2MemberSaveRefusal); 4] = [
    (AncestorFault::Mount, V2MemberSaveRefusal::Busy),
    (AncestorFault::Gate, V2MemberSaveRefusal::Busy),
    (AncestorFault::Account, V2MemberSaveRefusal::Busy),
    (AncestorFault::Damaged, V2MemberSaveRefusal::Failed),
];

struct TestArchiveAdmission;

impl crate::store::FounderArchiveAdmission for TestArchiveAdmission {
    fn reserve(&self, _: ActionId, _: ActionId) -> Option<bool> {
        Some(true)
    }

    fn release_unstarted(&self, _: ActionId, _: ActionId) {}
}

#[derive(Debug)]
struct DependencyTestScope(RequestCancellation);

#[async_trait::async_trait]
impl catcoms_rt::RequestAuthority for DependencyTestScope {
    fn authorized(&self) -> bool {
        !self.0.is_cancelled()
    }

    async fn revoked(&self) {
        self.0.clone().cancelled().await;
    }
}

fn find_named(root: &std::path::Path, name: &str) -> Vec<std::path::PathBuf> {
    fn visit(root: &std::path::Path, name: &str, depth: u8, result: &mut Vec<std::path::PathBuf>) {
        assert!(depth < 12, "bounded isolated fixture tree");
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == name {
                result.push(entry.path());
            }
            if entry.file_type().unwrap().is_dir() {
                visit(&entry.path(), name, depth + 1, result);
            }
        }
    }
    let mut result = Vec::new();
    visit(root, name, 0, &mut result);
    result
}
fn only_named(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    let mut paths = find_named(root, name);
    assert_eq!(
        paths.len(),
        1,
        "expected one {name} under {root:?}: {paths:?}"
    );
    paths.pop().unwrap()
}

/// Leave the outbox account one byte short of a checkpoint. That is also too
/// little to read the owed message. Smaller reads can still be paid.
#[cfg(windows)]
fn spend_checkpoint_credit(
    pool: &crate::store::CriticalCatalogReadPool,
) -> crate::store::critical_namespaces::read_pool::CatalogReadReservation {
    let short = crate::store::persistence::v2_member_outbox::MEMBER_OUTBOX_CHECKPOINT_FEE - 1;
    pool.try_reserve(pool.capacity() - pool.charged_for_test() - short)
        .unwrap()
}

#[test]
fn native_runtime_invite_join_request_requires_the_actual_signed_journal() {
    run_native_governed_add_fixture(JoinCase::Staged);
}

#[test]
fn native_runtime_invite_governed_add_resumes_install_after_a_lost_head_save_reply() {
    run_native_governed_add_fixture(JoinCase::InterruptedInstall);
}

#[test]
fn native_runtime_invite_returns_only_the_original_installed_join_response() {
    run_native_governed_add_fixture(JoinCase::NativeResponse);
}

#[test]
fn native_runtime_invite_returns_only_the_original_installed_join_response_into_one_joined_runtime()
{
    run_native_governed_add_fixture(JoinCase::WarmRuntime);
}

#[test]
fn native_runtime_invite_returns_only_the_original_installed_join_response_to_reopened_pending() {
    run_native_governed_add_fixture(JoinCase::ColdPending);
}

fn run_native_governed_add_fixture(case: JoinCase) {
    // Every case builds the same debug future with several live and cold
    // vaults. Construct and run it on the same bounded stack used by the
    // mounted-join fixtures below.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(native_governed_add_fixture(case));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn mounted_join_request_uses_the_original_native_command_and_retains_its_pending() {
    run_mounted_join_fixture(false, None);
}

#[test]
fn mounted_join_request_cold_recovers_the_exact_registry_stage_only_with_its_welcome() {
    run_mounted_join_fixture(true, None);
}

#[test]
fn mounted_join_request_applies_the_next_governing_add_under_its_original_row() {
    run_mounted_successor(MountedSuccessor::OfflineDelivery);
}

#[test]
fn mounted_founder_recovers_an_edit_and_its_create_from_the_authors_outbox() {
    run_mounted_successor(MountedSuccessor::FounderOwnOutbox);
}

#[test]
fn mounted_passive_discovery_grants_only_ordinary_history_on_the_original_tcp() {
    run_mounted_successor(MountedSuccessor::PassiveRelay);
}

#[test]
fn mounted_passive_discovery_can_fetch_an_exact_original_from_the_ranges_holder() {
    run_mounted_successor(MountedSuccessor::PassiveIndexedRelay);
}

#[test]
fn mounted_ranges_review_recovers_the_original_registered_a1_and_archive() {
    run_mounted_successor(MountedSuccessor::RangesReview);
}

#[test]
fn mounted_ranges_review_enrolls_before_publishing_the_original_joined_row() {
    run_mounted_successor(MountedSuccessor::RangesReviewWarm);
}

#[test]
fn mounted_history_discovers_disconnected_originals_and_covers_their_archive() {
    run_mounted_successor(MountedSuccessor::MissedHistory);
}

#[test]
fn mounted_indexed_archive_relays_exact_tcp_pages_and_reopens_the_same_selected_root() {
    run_mounted_successor(MountedSuccessor::IndexedRelay(IndexedRelayFixture::Action));
}

#[test]
fn mounted_ranges_history_relays_exact_tcp_pages_and_preserves_joined_catalog() {
    run_mounted_successor(MountedSuccessor::IndexedRelay(IndexedRelayFixture::Ranges));
}

#[test]
fn mounted_founder_never_projects_an_uncertain_received_create() {
    run_mounted_successor(MountedSuccessor::UnsettledCreate);
}

#[test]
fn mounted_founder_archive_keeps_receiving_past_one_full_ledger() {
    run_mounted_successor(MountedSuccessor::ReceiveCapacity);
}

#[test]
fn mounted_joined_replacement_ledger_restores_both_selected_parents() {
    run_mounted_successor(MountedSuccessor::JoinedLedgerReplay);
}

#[test]
fn mounted_archive_renders_dense_selected_revisions_and_invalidates_on_delete() {
    run_mounted_successor(MountedSuccessor::DenseArchive);
}

#[test]
fn mounted_archive_renders_more_than_sixty_four_selected_revisions() {
    run_mounted_successor(MountedSuccessor::LargeArchive);
}

#[test]
fn mounted_native_remove_retires_the_exact_joined_row_and_preserves_the_survivor() {
    run_mounted_successor(MountedSuccessor::Remove);
}

#[test]
fn mounted_founder_holds_a_removed_create_from_the_original_survivor_over_tcp() {
    run_mounted_successor(MountedSuccessor::RemovedReview);
}

#[test]
fn mounted_removed_admission_ranges_hold_exact_originals_over_tcp() {
    run_mounted_successor(MountedSuccessor::RemovedReviewRanges);
}

#[test]
fn warm_native_founder_holds_and_selects_a_review_decision_across_lock() {
    run_mounted_successor(MountedSuccessor::WarmReviewMutation);
}

#[test]
fn mounted_join_review_selects_before_first_row_publication_after_pending_reopen() {
    run_mounted_successor(MountedSuccessor::WarmReview);
}

#[test]
fn mounted_join_review_selected_cut_reopens_same_original_without_a_live_row() {
    run_mounted_successor(MountedSuccessor::WarmReviewCut);
}

#[test]
fn mounted_join_review_adoption_refuses_equal_replacement_of_welcome() {
    run_mounted_successor(MountedSuccessor::WarmReviewReplacement);
}

#[test]
fn mounted_local_departure_finishes_the_exact_joined_runtime() {
    run_mounted_successor(MountedSuccessor::WarmReviewLeave);
}

fn run_mounted_successor(successor: MountedSuccessor) {
    run_mounted_join_fixture(false, Some(successor));
}

fn run_mounted_join_fixture(recover_stage: bool, successor: Option<MountedSuccessor>) {
    // These debug fixtures exercise three paid vaults and cold restore on one
    // caller thread. Match the removal fixture's stack for both scenarios.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(mounted_join_fixture(recover_stage, successor));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MountedSuccessor {
    PassiveRelay,
    PassiveIndexedRelay,
    RangesReview,
    RangesReviewWarm,
    OfflineDelivery,
    FounderOwnOutbox,
    IndexedRelay(IndexedRelayFixture),
    MissedHistory,
    Remove,
    RemovedReview,
    RemovedReviewRanges,
    WarmReview,
    WarmReviewCut,
    WarmReviewReplacement,
    WarmReviewLeave,
    WarmReviewMutation,
    UnsettledCreate,
    ReceiveCapacity,
    JoinedLedgerReplay,
    DenseArchive,
    LargeArchive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexedRelayFixture {
    Action,
    Ranges,
}

#[test]
fn mounted_founder_reopens_at_the_governing_epoch_limit() {
    run_founder_membership_fixture(FounderMembershipCase::EpochLimit);
}

#[test]
fn mounted_founder_reproves_the_original_seed_after_warm_add_replay() {
    run_founder_membership_fixture(FounderMembershipCase::LateSeedReplacement);
}

enum FounderMembershipCase {
    EpochLimit,
    LateSeedReplacement,
}

fn run_founder_membership_fixture(case: FounderMembershipCase) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(founder_membership_fixture(case));
        })
        .unwrap()
        .join()
        .unwrap();
}

async fn founder_membership_fixture(case: FounderMembershipCase) {
    use super::super::super::tests::selected_joined;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use catcoms_sync::{DirectJoinLimits, PreparedV2JoinRequest, MAX_V2_GOVERNING_JOIN_STEPS};

    let dir = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_joined(dir.path());
    let (owner, row) = activate(
        prepared_mesh_founder_with_clock(
            &vault,
            &budget,
            0xe729,
            Box::new(catcoms_rt::SystemClock),
        ),
        &vault,
        &budget,
    );
    let (_owner, lifetime) = tokio::sync::watch::channel(false);
    let caller = RequestCancellation::new(lifetime, None);
    let capture = || {
        owner.capture_member(
            &row,
            command(&vault, &budget),
            owner.policy.prepare_member().unwrap(),
        )
    };

    let request = |index: u8| {
        let invite = capture()
            .finish()
            .unwrap()
            .save_invite([index; 32], 60_000, &caller)
            .unwrap();
        let packet =
            crate::store::NativeTextInvitePacketData::decode(invite.packet_bytes_data()).unwrap();
        PreparedV2JoinRequest::prepare(
            catcoms_mls::MlsDevice::generate().unwrap(),
            &packet.binding().spec_data().anchor,
            packet.binding(),
            [index + 64; 32],
            invite.expires_at_ms() - 1,
            DirectJoinLimits::new(512 * 1024, 512 * 1024, 64 * 1024).unwrap(),
        )
        .unwrap()
    };
    let add = |index: u8| {
        let before = capture().governed_roster(&caller).unwrap();
        let request = request(index);
        capture()
            .accept_join_request(request.request_bytes_data(), &caller)
            .unwrap_or_else(|error| panic!("native Add {index} failed: {error:?}"));
        let after = capture().governed_roster(&caller).unwrap();
        let mut joined = after.members().iter().filter(|entry| {
            !before
                .members()
                .iter()
                .any(|original| original.admission == entry.admission)
        });
        let admission = joined
            .next()
            .expect("the selected Add introduces an admission")
            .admission;
        assert!(joined.next().is_none());
        admission
    };

    if matches!(case, FounderMembershipCase::LateSeedReplacement) {
        use crate::store::persistence::v2_text::HeldColdFounderAdd;

        add(1);
        add(2);
        let request = request(3);
        let seed = only_named(dir.path(), "text.seed");
        let parked = seed.with_extension("original-warm-parent");
        let head = seed.with_file_name("head.bin");
        let names = || {
            std::fs::read_dir(head.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let before_names = names();
        let before_head = std::fs::read(&head).unwrap();
        HeldColdFounderAdd::after_warm_parent_replay_for_test(Box::new({
            let seed = seed.clone();
            let parked = parked.clone();
            move || {
                std::fs::rename(&seed, &parked).unwrap();
                std::fs::copy(&parked, &seed).unwrap();
            }
        }));
        let refused = capture().accept_join_request(request.request_bytes_data(), &caller);
        assert!(parked.is_file(), "the warm replay reached its final check");
        assert_eq!(
            std::fs::read(&seed).unwrap(),
            std::fs::read(&parked).unwrap()
        );
        std::fs::remove_file(&seed).unwrap();
        std::fs::rename(&parked, &seed).unwrap();
        assert!(
            refused.is_err(),
            "the final proof requires the original file"
        );
        assert_eq!(std::fs::read(&head).unwrap(), before_head);
        assert_eq!(
            names(),
            before_names,
            "no successor transaction was created"
        );
        capture()
            .accept_join_request(request.request_bytes_data(), &caller)
            .expect("the exact Join succeeds after restoring the original seed");
        assert_ne!(std::fs::read(&head).unwrap(), before_head);
        assert_eq!(
            capture().governed_roster(&caller).unwrap().members().len(),
            4
        );
        return;
    }

    let limit = MAX_V2_GOVERNING_JOIN_STEPS as u64;
    for index in 1..=(limit as u8 - 4) / 2 {
        let joined = add(index);
        let (_, epoch) = capture()
            .remove_governed_admission(joined, &caller)
            .unwrap();
        assert_eq!(epoch, 2 * u64::from(index));
    }
    let retained = add(limit as u8 / 2 - 1);
    add(limit as u8 / 2);
    let removed = add(limit as u8 / 2 + 1);
    let at_limit = capture()
        .remove_governed_admission(removed, &caller)
        .unwrap();
    assert_eq!(at_limit.1, limit);
    let selected = only_named(dir.path(), "text.add.response.v2").with_file_name("head.bin");
    let names = || {
        std::fs::read_dir(selected.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before = names();
    let head = std::fs::read(&selected).unwrap();
    assert!(capture()
        .remove_governed_admission(retained, &caller)
        .is_err());
    assert_eq!(
        names(),
        before,
        "refusal leaves every successor stage absent"
    );
    assert_eq!(std::fs::read(&selected).unwrap(), head);
    assert_eq!(
        capture().governed_roster(&caller).unwrap().members().len(),
        3
    );

    let mut retirement = owner.prepare_retirement().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while retirement.try_retire().unwrap()
            == crate::store::NativeTextSourceRetirementStatus::Pending
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop((retirement, row, owner, vault));
    let storage = crate::store::NativeTextJoinedStorage::open_for_native_startup(
        dir.path(),
        SECRET,
        &mut catcoms_rt::OsCryptoRng,
        current_policy(),
    )
    .unwrap();
    let mut recovered = storage
        .prepare_recovered_founder()
        .map_err(|(_, error)| error)
        .unwrap();
    assert_eq!(recovered.restore_first_add(&caller).unwrap(), at_limit);
}

#[tokio::test]
async fn cold_native_founder_reuses_the_covered_source_and_listener() {
    use super::super::super::tests::selected_joined;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use rand_core::SeedableRng;
    let dir = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_joined(dir.path());
    let (founder, row) = active(&vault, &budget, 0xe727);
    let (_alive, signal) = tokio::sync::watch::channel(false);
    let caller = RequestCancellation::new(signal, None);
    let saved = prepare(&founder, &row, &vault, &budget)
        .save_invite([63; 32], 60_000, &caller)
        .unwrap();
    let invite =
        crate::store::NativeTextInvitePacketData::decode(saved.packet_bytes_data()).unwrap();
    let id = row.id_data();
    let mut retirement = founder.prepare_retirement().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while retirement.try_retire().unwrap()
            == crate::store::NativeTextSourceRetirementStatus::Pending
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the original founder actor drained before restart");
    drop((retirement, row, founder, vault));

    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0xe728);
    let storage = crate::store::NativeTextJoinedStorage::open_for_native_startup(
        dir.path(),
        SECRET,
        &mut rng,
        current_policy(),
    )
    .unwrap();
    let network = dir
        .path()
        .join("servers")
        .join(format!("{id}.native-net-v1"));
    let parked = network.with_extension("held-before-founder-recovery");
    std::fs::rename(&network, &parked).unwrap();
    std::fs::copy(&parked, &network).unwrap();
    let storage = match storage.prepare_recovered_founder() {
        Ok(_) => panic!("equal bytes replaced the cold-selected network file"),
        Err((original, _)) => original,
    };
    std::fs::remove_file(&network).unwrap();
    std::fs::rename(parked, &network).unwrap();
    let mut recovered = storage
        .prepare_recovered_founder()
        .unwrap_or_else(|(_, error)| panic!("the original cold founder refused: {error}"));
    assert_eq!(recovered.registration_data().0.id, id);
    assert_eq!(recovered.registration_data().1, "Original");
    let (peer, port) = recovered.transport_data();
    assert_eq!(peer, invite.connected_peer_data());
    let address = invite.direct_address_data(std::net::Ipv4Addr::LOCALHOST.into());
    assert!(address.contains(&format!("/tcp/{port}/")));
    assert!(recovered.restore_first_add(&caller).is_err());
    let genesis = catcoms_replication::chat::owner_header::OwnerHeaderId::from_bytes(
        invite.binding().spec_data().anchor.header,
    );
    assert_eq!(recovered.prove_promoted_genesis(&caller).unwrap(), genesis);
    let genesis_budget = crate::store::GenesisSeedBudget::new(
        8 * 1024 * 1024 + 64 * 1024,
        8 * 1024 * 1024,
        8 * 1024 * 1024,
        1024 * 1024,
        16 * 1024 * 1024,
    )
    .unwrap();
    assert_eq!(
        recovered
            .restore_promoted_genesis_sdk(genesis_budget, &caller)
            .unwrap(),
        genesis
    );
    let head = only_named(dir.path(), "text.seed").with_file_name("head.bin");
    let fence = head.with_file_name("text.wal.stage.v1");
    std::fs::write(&fence, b"interrupted Add fence").unwrap();
    assert!(recovered.prove_promoted_genesis(&caller).is_err());
    assert_eq!(std::fs::read(&fence).unwrap(), b"interrupted Add fence");
    std::fs::remove_file(&fence).unwrap();
    assert_eq!(recovered.prove_promoted_genesis(&caller).unwrap(), genesis);
    let original_head = head.with_extension("held-before-original-genesis-check");
    std::fs::rename(&head, &original_head).unwrap();
    std::fs::copy(&original_head, &head).unwrap();
    assert!(recovered.prove_promoted_genesis(&caller).is_err());
    assert!(recovered
        .restore_promoted_genesis_sdk(genesis_budget, &caller)
        .is_err());
    std::fs::remove_file(&head).unwrap();
    std::fs::rename(original_head, head).unwrap();
    assert_eq!(recovered.prove_promoted_genesis(&caller).unwrap(), genesis);
    assert_eq!(
        recovered
            .restore_promoted_genesis_sdk(genesis_budget, &caller)
            .unwrap(),
        genesis
    );
    let (_closed, signal) = tokio::sync::watch::channel(true);
    assert!(recovered
        .bind_original_tcp(&RequestCancellation::new(signal, None))
        .is_err());

    let source = only_named(dir.path(), "origin");
    let parked = source.with_extension("held-before-founder-transport");
    std::fs::rename(&source, &parked).unwrap();
    std::fs::copy(&parked, &source).unwrap();
    assert!(recovered.bind_original_tcp(&caller).is_err());
    std::fs::remove_file(&source).unwrap();
    std::fs::rename(parked, source).unwrap();
    recovered.bind_original_tcp(&caller).unwrap();
    recovered.bind_original_tcp(&caller).unwrap();
    let (probe, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
    assert_eq!(
        probe.dial_outcome(address.parse().unwrap()).await.unwrap(),
        catcoms_rt::DialSubmission::Submitted
    );
    tokio::time::timeout(
        std::time::Duration::from_secs(8),
        probe.wait_for_peer_connected(peer),
    )
    .await
    .expect("the recovered founder listened at its exact signed address")
    .unwrap();
}

async fn mounted_join_fixture(recover_stage: bool, successor: Option<MountedSuccessor>) {
    use super::super::super::tests::{policy, selected_joined, selected_with_ui};
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use rand_core::{RngCore, SeedableRng};

    // The seeds determine transport identities and reserved listener ports.
    // These cases can run together, so each needs a disjoint seed range.
    let seed = match (recover_stage, successor) {
        (false, None) => 0xe760,
        (true, _) => 0xe770,
        (false, Some(MountedSuccessor::OfflineDelivery)) => 0xe780,
        (false, Some(MountedSuccessor::FounderOwnOutbox)) => 0xe910,
        (false, Some(MountedSuccessor::IndexedRelay(IndexedRelayFixture::Action))) => 0xe880,
        (false, Some(MountedSuccessor::IndexedRelay(IndexedRelayFixture::Ranges))) => 0xe890,
        (false, Some(MountedSuccessor::PassiveRelay)) => 0xe8a0,
        (false, Some(MountedSuccessor::PassiveIndexedRelay)) => 0xe8b0,
        (false, Some(MountedSuccessor::RangesReview)) => 0xe8e0,
        (false, Some(MountedSuccessor::RangesReviewWarm)) => 0xe8f0,
        (false, Some(MountedSuccessor::Remove)) => 0xe790,
        (false, Some(MountedSuccessor::RemovedReview)) => 0xe830,
        (false, Some(MountedSuccessor::RemovedReviewRanges)) => 0xe8c0,
        (false, Some(MountedSuccessor::WarmReview)) => 0xe840,
        (false, Some(MountedSuccessor::WarmReviewCut)) => 0xe850,
        (false, Some(MountedSuccessor::WarmReviewReplacement)) => 0xe900,
        (false, Some(MountedSuccessor::WarmReviewLeave)) => 0xe870,
        (false, Some(MountedSuccessor::WarmReviewMutation)) => 0xe860,
        (false, Some(MountedSuccessor::MissedHistory)) => 0xe7a0,
        (false, Some(MountedSuccessor::UnsettledCreate)) => 0xe7b0,
        (false, Some(MountedSuccessor::ReceiveCapacity)) => 0xe7d0,
        (false, Some(MountedSuccessor::JoinedLedgerReplay)) => 0xe7e0,
        (false, Some(MountedSuccessor::DenseArchive)) => 0xe7c0,
        (false, Some(MountedSuccessor::LargeArchive)) => 0xe7f0,
    };
    let founder_dir = tempfile::tempdir().unwrap();
    let warm_ui = (successor == Some(MountedSuccessor::WarmReviewMutation))
        .then(warm_review_mutation::WarmFounderUi::new);
    let (founder, founder_budget) = match warm_ui.as_ref() {
        Some(ui) => selected_with_ui(founder_dir.path(), true, ui.values()),
        None => selected_joined(founder_dir.path()),
    };
    let founder = Arc::new(founder);
    let owner = prepared_mesh_founder_with_clock(
        &founder,
        &founder_budget,
        seed,
        Box::new(catcoms_rt::SystemClock),
    );
    let (owner, row) = if matches!(
        successor,
        Some(
            MountedSuccessor::WarmReview
                | MountedSuccessor::WarmReviewLeave
                | MountedSuccessor::WarmReviewMutation
                | MountedSuccessor::RangesReviewWarm
        )
    ) {
        let creation = || {
            owner
                .prepare_creation(
                    command(&founder, &founder_budget),
                    request(1, "Original"),
                    inputs(),
                )
                .unwrap()
        };
        creation().cover_founder_activation().unwrap();
        creation().cover_founder_review_storage().unwrap();
        let row = creation().select_stored_review_runtime().unwrap();
        (owner, row)
    } else {
        activate(owner, &founder, &founder_budget)
    };
    let founder_row = &row;
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let negative = RequestCancellation::new(receiver, None);
    let saved = prepare(&owner, &row, &founder, &founder_budget)
        .save_invite([58; 32], 60_000, &negative)
        .unwrap();
    let invite =
        crate::store::NativeTextInvitePacketData::decode(saved.packet_bytes_data()).unwrap();
    let anchor = &invite.binding().spec_data().anchor;
    let dir = tempfile::tempdir().unwrap();
    let range_holder = matches!(
        successor,
        Some(MountedSuccessor::PassiveIndexedRelay | MountedSuccessor::RemovedReviewRanges)
    );
    let ranges_review = successor == Some(MountedSuccessor::RangesReview);
    let ranges_review_warm = successor == Some(MountedSuccessor::RangesReviewWarm);
    let (vault, budget) = if range_holder || ranges_review || ranges_review_warm {
        super::super::super::tests::selected_indexed_joined(dir.path(), true)
    } else {
        selected_joined(dir.path())
    };
    let vault = if ranges_review_warm {
        drop(vault);
        let mut prepare_rng = rand_chacha::ChaCha20Rng::seed_from_u64(seed + 7);
        NativeTextJoinedStorage::open_for_ranges_review_native_startup(
            dir.path(),
            SECRET,
            &mut prepare_rng,
            current_policy(),
        )
        .unwrap()
        .into_native_vault_without_registered_row(
            (
                Arc::new(AtomicU64::new(7)),
                Arc::new(AtomicU64::new(7)),
                Arc::new(AtomicBool::new(false)),
            ),
            budget.clone(),
        )
        .unwrap()
    } else {
        vault
    };
    let original = vault
        .capture_native_sources::<catcoms_net::MeshService, rand_chacha::ChaCha20Rng>(
            policy().prepare().unwrap(),
        )
        .finish()
        .unwrap();
    let capture = || original.capture_join_request(command(&vault, &budget));
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(seed + 2);
    let now = saved.expires_at_ms() - 1;
    let token = [61; 32];
    let path = dir
        .path()
        .join("chat-critical-namespaces.joined-pending.bin");

    assert!(owner
        .capture_join_request(command(&founder, &founder_budget))
        .cover(&invite, anchor, token, now, &negative, &mut rng)
        .is_err());
    assert!(!founder_dir.path().join(path.file_name().unwrap()).exists());
    assert!(original
        .capture_join_request(command(&founder, &founder_budget))
        .cover(&invite, anchor, token, now, &negative, &mut rng)
        .is_err());
    let held = capture();
    assert!(capture()
        .cover(&invite, anchor, token, now, &negative, &mut rng)
        .is_err());
    let mut foreign = anchor.clone();
    foreign.state[0] ^= 1;
    assert!(held
        .cover(&invite, &foreign, token, now, &negative, &mut rng)
        .is_err());
    assert!(!path.exists());

    let current = dir
        .path()
        .join(crate::store::critical_namespaces::Slot::Current.name());
    let parked = dir.path().join("original-before-mounted-join-reply");
    let catalog = std::fs::read(&current).unwrap();
    let (file, saved_file) = (current.clone(), parked.clone());
    crate::store::persistence::governance_layout::joined::AFTER_PIN_INDEX_SELECT.with(|hook| {
        hook.set(Some(Box::new(move || {
            std::fs::rename(&file, saved_file).unwrap();
            std::fs::write(file, catalog).unwrap();
        })));
    });
    assert!(capture()
        .cover(&invite, anchor, token, now, &negative, &mut rng)
        .is_err());
    assert!(parked.is_file());
    assert!(path.is_file());
    let ciphertext = std::fs::read(&path).unwrap();
    std::fs::remove_file(&current).unwrap();
    std::fs::rename(parked, current).unwrap();

    let mut retry_rng = rng.clone();
    let selected = capture()
        .cover(&invite, anchor, token, now, &negative, &mut rng)
        .unwrap();
    let after = saved.expires_at_ms();
    assert!(capture()
        .cover(&invite, anchor, [62; 32], after, &negative, &mut rng)
        .is_err());
    assert!(capture()
        .cover(&invite, anchor, token, after, &negative, &mut rng)
        .is_ok_and(|original| original == selected));
    assert_eq!(rng.next_u64(), retry_rng.next_u64());
    assert_eq!(std::fs::read(&path).unwrap(), ciphertext);

    let waiting = capture()
        .prepare_exchange(&invite, negative.clone())
        .unwrap();
    let local_transport = waiting.local_transport_data();
    assert!(waiting.receive().await.is_err());
    let warm_review = matches!(
        successor,
        Some(
            MountedSuccessor::WarmReview
                | MountedSuccessor::WarmReviewCut
                | MountedSuccessor::WarmReviewReplacement
                | MountedSuccessor::WarmReviewLeave
                | MountedSuccessor::RangesReviewWarm
        )
    );
    let mut warm_review_pool = None;
    let (original, vault) = if recover_stage || warm_review {
        let mut retirement = original.prepare_retirement().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while retirement.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the original pending TCP actor drained before restart");
        drop(retirement);
        drop(original);
        drop(vault);
        let mut current = current_policy();
        if warm_review {
            warm_review_pool = Some(current.archive.pending.pool.clone());
        }
        current.archive = current
            .archive
            .with_checkpoint_join_execution(2, 10_000)
            .unwrap();
        // Pending already belongs to the selected range layout. Reopen with
        // that layout's explicit capability before receiving the Welcome.
        let cold = if ranges_review_warm {
            NativeTextJoinedStorage::open_for_ranges_review_native_startup(
                dir.path(),
                SECRET,
                &mut rng,
                current,
            )
        } else {
            NativeTextJoinedStorage::open_for_native_startup(dir.path(), SECRET, &mut rng, current)
        }
        .unwrap();
        assert_eq!(cold.row_count_data().unwrap(), 0);
        assert!(cold.pending_join_data().unwrap() == Some(selected));
        assert_eq!(
            cold.recovered_join_transport_data().unwrap(),
            Some(local_transport)
        );
        let vault = cold
            .into_native_vault_without_registered_row(
                (
                    Arc::new(std::sync::atomic::AtomicU64::new(7)),
                    Arc::new(std::sync::atomic::AtomicU64::new(7)),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                ),
                budget.clone(),
            )
            .unwrap();
        let original = vault
            .capture_native_sources(policy().prepare().unwrap())
            .finish()
            .unwrap();
        assert!(original
            .prepare_creation(command(&vault, &budget), request(1, "Wrong role"), inputs())
            .is_err());
        let capture = || original.capture_join_request(command(&vault, &budget));
        let mut untouched_rng = rng.clone();
        assert!(capture()
            .cover(&invite, anchor, [62; 32], after, &negative, &mut rng)
            .is_err());
        assert!(capture()
            .cover(&invite, anchor, token, after, &negative, &mut rng)
            .is_ok_and(|original| original == selected));
        assert_eq!(rng.next_u64(), untouched_rng.next_u64());
        assert_eq!(std::fs::read(&path).unwrap(), ciphertext);
        (original, vault)
    } else {
        (original, vault)
    };
    let capture = || original.capture_join_request(command(&vault, &budget));
    let founder_capture = || {
        owner.capture_member(
            &row,
            command(&founder, &founder_budget),
            owner.policy.prepare_member().unwrap(),
        )
    };
    let mut requests = founder_capture()
        .open_connected_join_requests(negative.clone())
        .unwrap();
    let mut covered_request = None;
    let join_phase = Cell::new("waiting for the original request");
    let mut serve = async || -> Result<(), String> {
        let Some(catcoms_rt::TransportEvent::Request {
            from,
            data,
            responder,
            proto,
            ..
        }) = requests.next().await
        else {
            return Err("the founder request stream closed".into());
        };
        assert_eq!(from, local_transport.0);
        assert_eq!(blake3::hash(&data[1..]).as_bytes(), &selected.0);
        covered_request = Some(data.clone());
        join_phase.set("covering the original request");
        let prepared = founder_capture();
        let scope = negative.clone();
        // Match the native worker: durable founder writes must leave both
        // transport actors free to poll and enforce the original deadline.
        tokio::task::spawn_blocking(move || {
            prepared.serve_connected_join_request(proto, &data, responder, scope)
        })
        .await
        .map_err(|error| format!("the founder worker stopped: {error}"))?
        .map_err(|error| format!("the founder refused the request: {error:?}"))?;
        join_phase.set("waiting for the original Welcome");
        Ok(())
    };
    let (revocation, signal) = tokio::sync::watch::channel(false);
    let revoked = capture()
        .prepare_exchange(&invite, RequestCancellation::new(signal, None))
        .unwrap();
    assert_eq!(revoked.local_transport_data(), local_transport);
    assert_ne!(local_transport.0, invite.connected_peer_data());
    assert_ne!(local_transport.1, 0);
    assert!(capture()
        .prepare_exchange(&invite, negative.clone())
        .is_err());
    assert!(capture()
        .cover(&invite, anchor, token, after, &negative, &mut rng)
        .is_ok_and(|original| original == selected));
    let scheduler = catcoms_discovery::EndpointDialScheduler::new(Default::default());
    revoked
        .connect_approved_host(&invite, std::net::Ipv4Addr::LOCALHOST.into(), &scheduler)
        .await
        .unwrap();
    let mut receive = async |original: crate::store::NativeTextJoinedExchange| {
        join_phase.set("waiting for the original request");
        let receive = async {
            original
                .receive()
                .await
                .map_err(|error| format!("the joiner did not receive a Welcome: {error}"))
        };
        // Report the failing leg even when the other leg is still waiting.
        tokio::try_join!(serve(), receive).map(|((), delivery)| delivery)
    };
    let delivery = tokio::time::timeout(Duration::from_secs(10), receive(revoked))
        .await
        .unwrap_or_else(|_| panic!("first mounted Join timed out while {}", join_phase.get()))
        .unwrap_or_else(|error| {
            panic!(
                "first mounted Join failed while {}: {error}",
                join_phase.get()
            )
        });
    revocation.send(true).unwrap();
    assert!(delivery.cover(&mut rng).is_err());
    assert!(find_named(
        dir.path(),
        "chat-critical-namespaces.joined-welcome-entry.bin"
    )
    .is_empty());

    let exact = capture()
        .prepare_exchange(&invite, negative.clone())
        .unwrap();
    assert_eq!(exact.local_transport_data(), local_transport);
    exact
        .connect_approved_host(&invite, std::net::Ipv4Addr::LOCALHOST.into(), &scheduler)
        .await
        .unwrap();
    let delivery = tokio::time::timeout(Duration::from_secs(10), receive(exact))
        .await
        .unwrap_or_else(|_| panic!("exact mounted Join timed out while {}", join_phase.get()))
        .unwrap_or_else(|error| {
            panic!(
                "exact mounted Join failed while {}: {error}",
                join_phase.get()
            )
        });
    let covered_delivery = delivery.wire_for_test().to_vec();

    let mut delivery = Some(delivery);
    let mut inputs = Some((
        rng.clone(),
        Box::new(catcoms_rt::SystemClock) as Box<dyn catcoms_rt::Clock + Send>,
    ));
    assert!(owner
        .capture_join_installation(&mut delivery, &mut inputs)
        .is_err());
    assert!(delivery.is_some() && inputs.is_some());
    let mut installation = original
        .capture_join_installation(&mut delivery, &mut inputs)
        .unwrap();
    assert!(delivery.is_none() && inputs.is_none());
    let current = dir
        .path()
        .join(crate::store::critical_namespaces::Slot::Current.name());
    let parked = current.with_extension("before-original-joined-attachment");
    let catalog = std::fs::read(&current).unwrap();
    std::fs::rename(&current, &parked).unwrap();
    std::fs::write(&current, &catalog).unwrap();
    assert!(installation.install().is_err());
    assert!(find_named(
        dir.path(),
        "chat-critical-namespaces.joined-welcome-entry.bin"
    )
    .is_empty());
    std::fs::remove_file(&current).unwrap();
    std::fs::rename(parked, current).unwrap();
    let (head, own_add, epoch) = installation.install().unwrap();
    assert_eq!(installation.install().unwrap(), (head, own_add, epoch));
    let outcome = (head, epoch);

    sender.send(true).unwrap();
    let inspect = || original.capture_joined_selection(command(&vault, &budget));
    assert!(inspect().inspect(&invite, token, &negative).is_err());
    let (_fresh_sender, fresh) = tokio::sync::watch::channel(false);
    let fresh = RequestCancellation::new(fresh, None);
    assert_eq!(
        inspect().inspect(&invite, token, &fresh).unwrap(),
        Some((head, own_add, epoch))
    );
    let registration = inspect()
        .inspect_registration(&invite, token, &fresh)
        .unwrap()
        .unwrap();
    assert_eq!(registration.transport_data(), local_transport);
    assert!(registration.context == selected.1);
    assert_eq!(registration.request, selected.0);
    assert_eq!(registration.invocation, token);
    assert_eq!(registration.profile, anchor.profile);
    assert!(inspect().inspect(&invite, [62; 32], &fresh).is_err());
    let file = dir
        .path()
        .join("chat-critical-namespaces.joined-welcome-outcome.bin");
    let inspection_parked = file.with_extension("before-parked-join-inspection");
    let contents = std::fs::read(&file).unwrap();
    std::fs::rename(&file, &inspection_parked).unwrap();
    std::fs::write(&file, &contents).unwrap();
    assert!(inspect().inspect(&invite, token, &fresh).is_err());
    std::fs::remove_file(&file).unwrap();
    std::fs::rename(inspection_parked, file).unwrap();
    assert_eq!(
        inspect().inspect(&invite, token, &fresh).unwrap(),
        Some((head, own_add, epoch))
    );

    let index = only_named(dir.path(), "native-registry.bin");
    let stage = index.with_extension("stage");
    let prior_index = std::fs::read(&index).unwrap();
    let outcome_path = dir
        .path()
        .join("chat-critical-namespaces.joined-welcome-outcome.bin");
    let registration_parked = outcome_path.with_extension("held-original-at-index-selection");
    let (file, held) = (outcome_path.clone(), registration_parked.clone());
    let raw = std::fs::read(&outcome_path).unwrap();
    use crate::store::persistence::native_registry::operational::{
        before_target_proof, RenameTarget,
    };
    before_target_proof(
        RenameTarget::Index,
        Box::new(move || {
            std::fs::rename(&file, held).unwrap();
            std::fs::write(file, raw).unwrap();
        }),
    );
    let register = |rng: &mut rand_chacha::ChaCha20Rng| {
        inspect().register(
            &invite,
            token,
            "Original Room".into(),
            "Original Member".into(),
            &fresh,
            rng,
        )
    };
    if recover_stage {
        // The genuine post-Welcome producer loses its optional ciphertext
        // stage before first Register. It must still reach the independent
        // native selection proof (whose real Welcome replacement below
        // intentionally refuses), leaving the exact Native Stage recoverable.
        let (result, reached) =
            crate::store::persistence::v2_founder_route::with_torn_founder_stage_for_test(|| {
                register(&mut rng)
            });
        assert!(reached && result.is_err());
        assert!(dir.path().join("chat-v2-a1-founder-peer.stage").is_file());
        assert!(!dir.path().join("chat-v2-a1-founder-peer.bin").exists());
    } else {
        assert!(register(&mut rng).is_err());
    }
    assert!(registration_parked.is_file());
    let saved_stage = std::fs::read(&stage).unwrap();
    assert_eq!(std::fs::read(&index).unwrap(), prior_index);
    std::fs::remove_file(&outcome_path).unwrap();
    std::fs::rename(&registration_parked, &outcome_path).unwrap();
    if !recover_stage {
        assert!(
            dir.path().join("chat-v2-a1-founder-peer.bin").is_file(),
            "the exact signed founder hint was covered before the Register Stage was retained"
        );
    }
    let original_member_outbox = *registration
        .member_outbox_context_data()
        .unwrap()
        .id()
        .as_bytes();
    let body = catcoms_replication::chat::Body::Create {
        text: "Original joined message".into(),
        reply_to: None,
    };
    let request = || crate::store::V2MemberSignRequest {
        token: [142; 32],
        channel: 42,
        body: &body,
        parents: &[],
        dependencies: &[],
    };
    let outbox_path = dir
        .path()
        .join("chat-owner-v2")
        .join("member-outbox-v1")
        .join(format!("mo-{}", hex::encode(original_member_outbox)));
    let mut saved = None;
    let mut founder_archived = None;
    let mut founder_archive_digest = None;
    let mut review_reply_parent = None;
    let mut founder_archive_edit = None;
    let mut founder_reply = None;
    let mut founder_debt = None;
    if warm_review {
        use crate::store::persistence::governance_layout::joined::review_receive::{
            with_receiver_fault, with_receiver_hook, ReceiverFault,
        };
        // The native adapter drops the installation continuation after
        // success. Return its TCP loan before testing live member work.
        drop(installation);
        let row = register(&mut rng).unwrap();
        let current = dir
            .path()
            .join(crate::store::critical_namespaces::Slot::Current.name());
        let previous = std::fs::read(&current).unwrap();
        let review = dir.path().join("chat-v2-review-received");
        let pins = only_named(dir.path(), "chat-critical-namespaces.joined-pin.index");
        let welcome = only_named(
            dir.path(),
            "chat-critical-namespaces.joined-welcome-entry.bin",
        );
        let originals = [&pins, &path, &welcome, &outcome_path, &index]
            .map(|path| std::fs::read(path).unwrap());
        assert!(!review.exists());

        if ranges_review_warm {
            assert_eq!(register(&mut rng).unwrap(), row);
            let selected = inspect()
                .select_registered_with_review_storage(&fresh, &mut rng)
                .unwrap();
            assert_eq!(selected.id_data(), row.id);
            assert_eq!(selected.request_data(), registration.request);
            assert_eq!(
                selected.member_outbox_context_id_data(),
                original_member_outbox
            );
            assert!(selected.same_original(
                &inspect()
                    .select_registered_with_review_storage(&fresh, &mut rng)
                    .unwrap()
            ));
            warm_review_authority::prove_empty_review_on_original_live_owner(
                (&owner, founder_row, &founder, &founder_budget),
                (&selected, &vault, &budget),
                &original,
                &invite,
                &fresh,
            )
            .await;
        } else if successor == Some(MountedSuccessor::WarmReviewLeave) {
            let view = inspect()
                .select_registered_with_review_storage(&fresh, &mut rng)
                .unwrap();
            let selected = std::fs::read(&current).unwrap();
            let capture = original
                .capture_joined_local_departure(
                    &mut Some(command(&vault, &budget)),
                    &view,
                    &mut Some(budget.prepare().unwrap()),
                )
                .unwrap();
            let mut prepared = Some(capture.finish(&mut rng).unwrap());
            assert_eq!(std::fs::read(&current).unwrap(), selected);
            let mut departing = original.admit_local_departure(&mut prepared).unwrap();
            view.close_original_cached();
            let receipt = tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Some(receipt) = departing.try_finish().unwrap() {
                        break receipt;
                    }
                    catcoms_rt::SystemClock
                        .sleep(Duration::from_millis(10))
                        .await;
                }
            })
            .await
            .unwrap();
            assert_eq!(receipt.row_data(), row.id);
            assert_eq!(
                std::fs::read(dir.path().join("chat-critical-namespaces.leave-parent.v1")).unwrap(),
                selected,
            );
            drop((departing, original, vault));
            assert!(matches!(
                NativeTextJoinedStorage::open_for_native_startup(
                    dir.path(),
                    SECRET,
                    &mut rng,
                    current_policy(),
                ),
                Err(AppError::ChatV2LocalDeparture)
            ));
            assert_eq!(
                [&pins, &path, &welcome, &outcome_path, &index]
                    .map(|path| std::fs::read(path).unwrap()),
                originals,
            );
            let joined_archive = NativeTextJoinedStorage::open_departed_archive(
                dir.path(),
                SECRET,
                current_policy(),
            )
            .unwrap();
            assert!(!joined_archive.can_audit());
            assert!(joined_archive
                .read_founder_history(None, None, 8, &fresh)
                .is_err());
            return;
        } else if matches!(
            successor,
            Some(MountedSuccessor::WarmReviewCut | MountedSuccessor::WarmReviewReplacement)
        ) {
            let (interrupted, reached) = if successor == Some(MountedSuccessor::WarmReviewCut) {
                with_receiver_fault(ReceiverFault::CatalogSelected, || {
                    inspect().select_registered_with_review_storage(&fresh, &mut rng)
                })
            } else {
                // All other warm checks have run. Replace the named object
                // while the candidate still holds its original reader.
                let parked = outcome_path.with_extension("held-before-review-adoption");
                let file = outcome_path.clone();
                let held = parked.clone();
                let raw = std::fs::read(&outcome_path).unwrap();
                let result = with_receiver_hook(
                    ReceiverFault::WarmRegistrationAdoption,
                    move || {
                        std::fs::rename(&file, held).unwrap();
                        std::fs::write(file, raw).unwrap();
                    },
                    || inspect().select_registered_with_review_storage(&fresh, &mut rng),
                );
                assert!(result.1);
                assert_eq!(
                    std::fs::read(&outcome_path).unwrap(),
                    std::fs::read(&parked).unwrap()
                );
                std::fs::remove_file(&outcome_path).unwrap();
                std::fs::rename(parked, &outcome_path).unwrap();
                result
            };
            assert!(reached && matches!(interrupted, Err(AppError::ChatV2JoinReviewReopen)));
            assert!(matches!(
                inspect().select_registered(&fresh),
                Err(AppError::ChatV2JoinReviewReopen)
            ));
            assert!(matches!(
                register(&mut rng),
                Err(AppError::ChatV2JoinReviewReopen)
            ));
        } else {
            use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
            use crate::store::persistence::governance_layout::joined::BEFORE_WARM_REGISTRATION_PROOF;

            // Exact A1 selection must recheck the file after decoding the
            // held row and proving its warm registration. Equal bytes in a
            // replacement must neither publish the row nor provision review.
            let parked_catalog = current.with_extension("held-before-a1-row-recheck");
            let (file, held, raw) = (current.clone(), parked_catalog.clone(), previous.clone());
            let (refused, reached) = MetadataWork::before_a1_joined_row_recheck_for_test(
                Box::new(move || {
                    std::fs::rename(&file, held).unwrap();
                    std::fs::write(file, raw).unwrap();
                }),
                || inspect().select_registered_with_review_storage(&fresh, &mut rng),
            );
            assert!(reached && refused.is_err());
            assert!(!review.exists());
            assert_eq!(std::fs::read(&current).unwrap(), previous);
            std::fs::remove_file(&current).unwrap();
            std::fs::rename(parked_catalog, &current).unwrap();

            let late_original = outcome_path.with_extension("held-original-at-warm-proof");
            let (file, held) = (outcome_path.clone(), late_original.clone());
            let raw = std::fs::read(&outcome_path).unwrap();
            BEFORE_WARM_REGISTRATION_PROOF.with(|slot| {
                slot.set(Some(Box::new(move || {
                    std::fs::rename(&file, held).unwrap();
                    std::fs::write(file, raw).unwrap();
                })));
            });
            assert!(inspect()
                .select_registered_with_review_storage(&fresh, &mut rng)
                .is_err());
            assert!(
                late_original.is_file(),
                "the terminal proof cut was reached"
            );
            assert!(!review.exists());
            assert_eq!(std::fs::read(&current).unwrap(), previous);
            std::fs::remove_file(&outcome_path).unwrap();
            std::fs::rename(late_original, &outcome_path).unwrap();

            // Warm seed preparation has finished using its held inputs.
            // The remaining live proof must refuse an equal-byte replacement
            // of the native Index or the layout marker before any write.
            let current_marker = only_named(
                dir.path(),
                crate::store::critical_namespaces::current_layout::CURRENT_MARKER,
            );
            for original in [&index, &current_marker] {
                let parked = original.with_extension("held-before-review-scratch");
                let raw = std::fs::read(original).unwrap();
                let (file, held) = (original.to_path_buf(), parked.clone());
                let (refused, reached) = with_receiver_hook(
                    ReceiverFault::CatalogPreflight,
                    move || {
                        std::fs::rename(&file, held).unwrap();
                        std::fs::write(file, raw).unwrap();
                    },
                    || inspect().select_registered_with_review_storage(&fresh, &mut rng),
                );
                assert!(reached);
                assert!(
                    refused.is_err_and(|error| !matches!(error, AppError::ChatV2JoinReviewReopen))
                );
                assert_eq!(std::fs::read(&current).unwrap(), previous);
                for name in [
                    "chat-critical-namespaces.review-receiver.claim",
                    "chat-critical-namespaces.governance.seed",
                    crate::store::critical_namespaces::Slot::Stage.name(),
                    "chat-critical-namespaces.review-receiver.marker",
                ] {
                    assert!(!dir.path().join(name).exists(), "unexpected output {name}");
                }
                assert!(!review.exists());
                std::fs::remove_file(original).unwrap();
                std::fs::rename(parked, original).unwrap();
            }

            let pool = warm_review_pool.unwrap();
            let pressure = std::rc::Rc::new(std::cell::RefCell::new(None));
            let exhaust = || {
                let held = pressure.clone();
                let pool = pool.clone();
                move || {
                    let remaining = pool.capacity() - pool.charged_for_test();
                    *held.borrow_mut() = Some(pool.try_reserve(remaining).unwrap());
                    assert_eq!(pool.charged_for_test(), pool.capacity());
                }
            };
            let (unpaid, reached) =
                with_receiver_hook(ReceiverFault::CatalogPreflight, exhaust(), || {
                    inspect().select_registered_with_review_storage(&fresh, &mut rng)
                });
            assert!(reached && matches!(unpaid, Err(AppError::ChatV2ArchiveBusy)));
            assert!(!review.exists());
            assert_eq!(std::fs::read(&current).unwrap(), previous);
            drop(pressure.borrow_mut().take());
            assert_eq!(register(&mut rng).unwrap(), row);

            let (cancel, revoked) = tokio::sync::watch::channel(true);
            assert!(inspect()
                .select_registered_with_review_storage(
                    &RequestCancellation::new(revoked, None),
                    &mut rng,
                )
                .is_err());
            drop(cancel);
            assert!(!review.exists());
            assert_eq!(std::fs::read(&current).unwrap(), previous);

            let (cancel, late) = tokio::sync::watch::channel(false);
            let scope = RequestCancellation::new(late, None);
            let exhaust = exhaust();
            let (result, reached) = with_receiver_hook(
                ReceiverFault::CatalogStage,
                move || {
                    exhaust();
                    cancel.send_replace(true);
                },
                || inspect().select_registered_with_review_storage(&scope, &mut rng),
            );
            // The original admitted local declaration was coherent even
            // though that old UI call could not publish its row.
            assert!(
                reached
                    && result
                        .is_err_and(|error| !matches!(error, AppError::ChatV2JoinReviewReopen))
            );
            drop(pressure.borrow_mut().take());
            assert_eq!(
                inspect()
                    .inspect_registration(&invite, token, &fresh)
                    .unwrap(),
                Some(registration)
            );
            let mut unchanged = rng.clone();
            let view = inspect()
                .select_registered_with_review_storage(&fresh, &mut rng)
                .unwrap();
            assert_eq!(view.id_data(), row.id);
            assert_eq!(view.request_data(), registration.request);
            assert_eq!(view.member_outbox_context_id_data(), original_member_outbox);
            assert!(view.same_original(
                &inspect()
                    .select_registered_with_review_storage(&fresh, &mut rng)
                    .unwrap()
            ));
            assert!(inspect().governed_roster(&view, &fresh).is_ok());
            assert_eq!(register(&mut rng).unwrap(), row);
            assert_eq!(rng.next_u64(), unchanged.next_u64());
            warm_review_authority::prove_empty_review_on_original_live_owner(
                (&owner, founder_row, &founder, &founder_budget),
                (&view, &vault, &budget),
                &original,
                &invite,
                &fresh,
            )
            .await;
        }
        assert_ne!(std::fs::read(&current).unwrap(), previous);
        assert!(review.join("manifest.current").is_file());
        assert_eq!(
            [&pins, &path, &welcome, &outcome_path, &index]
                .map(|path| std::fs::read(path).unwrap()),
            originals
        );

        let mut retirement = original.prepare_retirement().unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while retirement.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        drop((retirement, original, vault));
        let cold = if ranges_review_warm {
            NativeTextJoinedStorage::open_for_ranges_review_native_startup(
                dir.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
        } else {
            NativeTextJoinedStorage::open_for_native_startup(
                dir.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
        }
        .unwrap();
        assert_eq!(cold.row_count_data().unwrap(), 1);
        assert_eq!(
            cold.recovered_join_registration_data().unwrap(),
            Some(registration)
        );
        assert!(cold
            .actual_store_for_test()
            .unwrap()
            .has_mounted_review_receiver()
            .unwrap());
        #[cfg(any(windows, target_os = "linux"))]
        if !ranges_review_warm {
            use crate::store::critical_namespaces::{
                local_departure_namespace::Role,
                native_registry::lifecycle::preparation::local_departure::OriginalDepartureRegistry,
            };
            let store = cold.actual_store_for_test().unwrap();
            let original = OriginalDepartureRegistry::capture(store).unwrap();
            let data = original.departure();
            assert_eq!(data.role, Role::Joined);
            assert_eq!(data.row, 1);
            assert_eq!(data.context, registration.request);
            let (catalog, _) = original.original_catalog();
            assert_eq!(catalog, std::fs::read(&current).unwrap());
            assert_eq!(data.catalog_frame, *blake3::hash(catalog).as_bytes());
            let recovered = OriginalDepartureRegistry::recover(store, catalog).unwrap();
            recovered.require_preserved(store, data).unwrap();
            let mut foreign = data;
            foreign.context[0] ^= 1;
            assert!(recovered.require_preserved(store, foreign).is_err());
            assert_eq!(original.departure(), recovered.departure());
        }
        assert!(!cold
            .select_review_storage_before_joined_startup(&mut rng)
            .unwrap());
        assert_eq!(
            [&pins, &path, &welcome, &outcome_path, &index]
                .map(|path| std::fs::read(path).unwrap()),
            originals
        );
        #[cfg(any(windows, target_os = "linux"))]
        if matches!(successor, Some(MountedSuccessor::WarmReviewCut)) {
            use crate::store::critical_namespaces::{
                governance_layout::GOVERNANCE_SEED, native_registry::OriginalDepartureRegistry,
            };
            let store = cold.actual_store_for_test().unwrap();
            let authority = OriginalDepartureRegistry::capture(store).unwrap();
            let mut foreign = authority.departure();
            foreign.context[0] ^= 1;
            let parent = std::fs::read(&current).unwrap();
            assert!(store
                .claim_retired_local_departure_for_test(&authority, foreign, &mut rng)
                .is_err());
            assert_eq!(std::fs::read(&current).unwrap(), parent);
            let shared = dir.path().join(GOVERNANCE_SEED);
            assert!(!shared.exists());
            store
                .claim_retired_local_departure_for_test(&authority, authority.departure(), &mut rng)
                .unwrap();
            assert_eq!(std::fs::read(&current).unwrap(), parent);
            assert!(shared.is_file());
            drop((authority, cold));
            let shared_original = std::fs::read(&shared).unwrap();
            assert!(NativeTextJoinedStorage::open_for_ranges_native_startup(
                dir.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
            .is_err());
            assert_eq!(std::fs::read(&current).unwrap(), parent);
            assert_eq!(std::fs::read(&shared).unwrap(), shared_original);
            let fixed_stage = dir
                .path()
                .join(crate::store::critical_namespaces::Slot::Stage.name());
            assert!(!fixed_stage.exists());
            let private = dir.path().join("chat-critical-namespaces.leave-claim.tmp");
            let saved = dir.path().join("complete-leave-claim-for-test");
            std::fs::rename(&shared, &saved).unwrap();
            let reopen = |rng: &mut rand_chacha::ChaCha20Rng| {
                NativeTextJoinedStorage::open_for_native_startup(
                    dir.path(),
                    SECRET,
                    rng,
                    current_policy(),
                )
            };
            let torn = &shared_original[..shared_original.len() / 2];
            std::fs::write(&private, torn).unwrap();
            assert!(matches!(reopen(&mut rng), Err(error) if
                !matches!(error, AppError::ChatV2LocalDeparture)));
            assert_eq!(std::fs::read(&current).unwrap(), parent);
            assert_eq!(std::fs::read(&private).unwrap(), torn);
            assert!(!shared.exists());
            assert!(!fixed_stage.exists());
            std::fs::remove_file(&private).unwrap();
            // Recreate the preceding crash cut with the same covered
            // ciphertext present only under the original private name.
            std::fs::rename(saved, &private).unwrap();
            assert!(NativeTextJoinedStorage::open_departed_archive(
                dir.path(),
                SECRET,
                current_policy(),
            )
            .is_err());
            assert_eq!(std::fs::read(&current).unwrap(), parent);
            assert_eq!(std::fs::read(&private).unwrap(), shared_original);
            assert!(!shared.exists());
            assert!(!fixed_stage.exists());
            // Recover the genuine original claim before startup can restore
            // an active source or manufacture governing removal authority.
            assert!(matches!(
                reopen(&mut rng),
                Err(AppError::ChatV2LocalDeparture)
            ));
            let selected = std::fs::read(&current).unwrap();
            assert_ne!(selected, parent);
            assert!(!shared.exists());
            assert_eq!(
                std::fs::read(dir.path().join("chat-critical-namespaces.leave-parent.v1")).unwrap(),
                parent
            );
            assert!(matches!(
                reopen(&mut rng),
                Err(AppError::ChatV2LocalDeparture)
            ));
            assert_eq!(std::fs::read(&current).unwrap(), selected);
            assert_eq!(
                [&pins, &path, &welcome, &outcome_path, &index]
                    .map(|path| std::fs::read(path).unwrap()),
                originals
            );
        }
        return;
    }
    if matches!(
        successor,
        Some(MountedSuccessor::MissedHistory | MountedSuccessor::RangesReview)
    ) {
        assert_eq!(register(&mut rng).unwrap().id, 1);
        assert!(!outbox_path.exists());
    } else if !recover_stage {
        let mut after = rng.clone();
        let row = register(&mut rng).unwrap();
        assert_eq!(row.id, 1);
        let view = inspect().select_registered(&fresh).unwrap();
        assert!(view.is_from_original_vault_cached(&vault));
        assert_eq!(view.id_data(), row.id);
        assert_eq!(view.name_data(), "Original Room");
        assert_eq!(view.display_name_data(), Some("Original Member"));
        assert_eq!(view.member_outbox_context_id_data(), original_member_outbox);
        assert_eq!(
            inspect()
                .lookup_saved_member(&view, &request(), &fresh, &mut rng)
                .unwrap(),
            None
        );
        assert!(!outbox_path.exists());
        assert!(view.same_original(&inspect().select_registered(&fresh).unwrap()));
        assert_eq!(register(&mut rng).unwrap(), row);
        assert_eq!(rng.next_u64(), after.next_u64());
        assert_eq!(std::fs::read(&index).unwrap(), saved_stage);
        assert!(!stage.exists());

        use crate::store::{
            MemberSaveJobReport, MemberSaveNativeAdmission, NativeTextJoinedMemberFinalPreparation,
            V2MemberSaveOutcome,
        };
        use catcoms_net::NativeChatMemberGossipEvent;
        use catcoms_replication::chat::{ActionState, V2OrdinaryReceiveStatus};
        let idle = founder_capture();
        assert!(!idle.row.lacks_installed_governing_head());
        let held_metadata = idle.work.as_ref().unwrap().metadata().unwrap();
        assert!(matches!(
            idle.prepare_founder_member_publication(fresh.clone()),
            Ok(None)
        ));
        drop(held_metadata);

        let founder_text = catcoms_replication::chat::Body::Create {
            text: "Original founder message over TCP".into(),
            reply_to: None,
        };
        let founder_request = || V2MemberSignRequest {
            channel: request().channel,
            token: [141; 32],
            ..sign_request(&founder_text)
        };
        assert_eq!(
            founder_capture()
                .finish()
                .unwrap()
                .prepare_member_save(founder_request(), &fresh)
                .unwrap(),
            V2MemberSaveOutcome::Ready,
        );
        let pending = founder_capture()
            .finish_admission(founder_request().token)
            .unwrap();
        let commit = Arc::new(tokio::sync::Mutex::new(()));
        let (custody, _) = super::admission::custody(&commit, &fresh).await;
        assert_eq!(
            pending.try_admit(custody).unwrap().run(),
            MemberSaveJobReport::SavedLocal
        );
        let publication = founder_capture();
        let held_metadata = publication.work.as_ref().unwrap().metadata().unwrap();
        assert!(matches!(
            publication.prepare_founder_member_publication(fresh.clone()),
            Err(V2MemberSaveRefusal::Busy)
        ));
        drop(held_metadata);
        // Nothing has been sent yet, so a spent outbox account only delays it.
        #[cfg(windows)]
        {
            let pool = founder_capture()
                .work
                .as_ref()
                .unwrap()
                .cached_founder_save_layout()
                .unwrap()
                .checked_store()
                .unwrap()
                .member_outbox_mount()
                .unwrap()
                .pool_for_test();
            let spent = spend_checkpoint_credit(&pool);
            assert!(matches!(
                founder_capture().prepare_founder_member_publication(fresh.clone()),
                Err(V2MemberSaveRefusal::Busy)
            ));
            drop(spent);
        }

        let (cancel, signal) = tokio::sync::watch::channel(false);
        let cancelled = founder_capture()
            .prepare_founder_member_publication(RequestCancellation::new(signal, None))
            .unwrap()
            .unwrap();
        cancel.send_replace(true);
        assert!(matches!(
            cancelled.submit().await,
            Err(catcoms_sync::SyncError::Publication(
                catcoms_rt::PublishOnceError::Revoked
            ))
        ));
        let channel = request().channel;
        let mut receiver = inspect()
            .prepare_member_ingress(&view, channel, fresh.clone())
            .unwrap()
            .open()
            .await
            .unwrap();
        let mut ledger = inspect()
            .prepare_member_ledger(&view, channel, fresh.clone())
            .unwrap();
        let (receipt, original, founder_topic) =
            tokio::time::timeout(std::time::Duration::from_secs(15), async {
                let receipt = loop {
                    let prepared = founder_capture()
                        .prepare_founder_member_publication(fresh.clone())
                        .unwrap()
                        .expect("the cancelled transmission must leave the exact debt");
                    match prepared.submit().await {
                        Ok(Some(receipt)) => break receipt,
                        Err(catcoms_sync::SyncError::Publication(
                            catcoms_rt::PublishOnceError::NoPeers,
                        )) => {
                            SystemClock.sleep(Duration::from_millis(20)).await;
                        }
                        _ => panic!("expected the founder debt to reach the native mesh"),
                    }
                };
                let Some(NativeChatMemberGossipEvent::Frame(frame)) = receiver.next().await else {
                    panic!("expected the founder's original on the joined actor");
                };
                let topic = frame.current_data().unwrap().0.clone();
                let (original, status) = inspect()
                    .receive_member_frame(&mut ledger, &frame, &fresh)
                    .unwrap();
                assert_eq!(
                    status,
                    V2OrdinaryReceiveStatus::Retained(ActionState::Valid)
                );
                (receipt, original, topic)
            })
            .await
            .expect("bounded founder publication through both actual TCP actors");
        // The message is already on the wire. Another metadata reader at this
        // moment must not cost the receipt, or the same message is sent again.
        let mut receipt = Some(receipt);
        let contended = founder_capture();
        let held_metadata = contended.work.as_ref().unwrap().metadata().unwrap();
        assert_eq!(
            contended.checkpoint_founder_member_publication(&mut receipt, &fresh),
            Err(V2MemberSaveRefusal::Busy)
        );
        drop(held_metadata);
        assert!(receipt.is_some());
        assert_eq!(
            founder_capture()
                .checkpoint_founder_member_publication(&mut receipt, &fresh)
                .unwrap(),
            1
        );
        assert!(receipt.is_none(), "one receipt records one publication");
        assert!(founder_capture()
            .prepare_founder_member_publication(fresh.clone())
            .unwrap()
            .is_none());
        if successor.is_none() {
            for (fault, expected) in HISTORY_MOUNT_ANSWERS {
                let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                    inspect().archive_received_member(&ledger, &original, &fresh, &mut rng)
                });
                assert!(reached);
                assert_eq!(refused.err(), Some(expected), "{fault:?}");
                let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                    inspect().archived_action_page(&view, channel, None, 8, &fresh)
                });
                assert!(reached);
                assert_eq!(refused.err(), Some(expected), "reading, {fault:?}");
            }
            // Here only the write itself is refused, after every check passed.
            for (fault, expected) in [
                (AncestorFault::Mount, V2MemberSaveRefusal::Busy),
                (AncestorFault::Damaged, V2MemberSaveRefusal::Failed),
            ] {
                let (refused, reached) = with_save_fault_for_test(fault, || {
                    inspect().archive_received_member(&ledger, &original, &fresh, &mut rng)
                });
                assert!(reached, "{fault:?}");
                assert_eq!(refused, Err(expected), "{fault:?}");
            }
        }
        let archived = inspect()
            .archive_received_member(&ledger, &original, &fresh, &mut rng)
            .unwrap();
        assert!(archived.is_some());
        if successor.is_none() {
            // The disk is open now, so its own gate and account can be busy too.
            for fault in [AncestorFault::Gate, AncestorFault::Account] {
                let (refused, reached) = with_save_fault_for_test(fault, || {
                    inspect().archive_received_member(&ledger, &original, &fresh, &mut rng)
                });
                assert!(reached, "{fault:?}");
                assert_eq!(refused, Err(V2MemberSaveRefusal::Busy), "{fault:?}");
            }
            // The receiver repeats the same original, which adds no second record.
            let saved = archived.as_ref().unwrap();
            assert!(saved.new_record);
            let repeated = inspect()
                .archive_received_member(&ledger, &original, &fresh, &mut rng)
                .unwrap()
                .unwrap();
            assert!(!repeated.new_record);
            assert_eq!(repeated.manifest, saved.manifest);
        }
        founder_archived = Some(original.action_id_data());
        founder_archive_digest = Some(original.original_digest_for_test());
        if matches!(
            successor,
            Some(
                MountedSuccessor::RemovedReview
                    | MountedSuccessor::RemovedReviewRanges
                    | MountedSuccessor::WarmReviewMutation
            )
        ) {
            let parent = original.signing_dependency_for_test();
            review_reply_parent = Some(((*parent.action).clone(), parent.admission));
        }
        if successor == Some(MountedSuccessor::JoinedLedgerReplay) {
            let mut send = async |draft: V2MemberSignRequest<'_>| {
                assert_eq!(
                    founder_capture()
                        .finish()
                        .unwrap()
                        .prepare_member_save(V2MemberSignRequest { ..draft }, &fresh)
                        .unwrap(),
                    V2MemberSaveOutcome::Ready,
                );
                let pending = founder_capture().finish_admission(draft.token).unwrap();
                let (custody, _) = super::admission::custody(&commit, &fresh).await;
                assert_eq!(
                    pending.try_admit(custody).unwrap().run(),
                    MemberSaveJobReport::SavedLocal
                );
                let publication = founder_capture()
                    .prepare_founder_member_publication(fresh.clone())
                    .unwrap()
                    .unwrap();
                let receipt = publication.submit().await.unwrap().unwrap();
                let original = tokio::time::timeout(Duration::from_secs(12), async {
                    while let Some(event) = receiver.next().await {
                        if let NativeChatMemberGossipEvent::Frame(frame) = event {
                            return inspect()
                                .open_member_frame(&view, channel, &frame, &fresh)
                                .unwrap();
                        }
                    }
                    panic!("the founder must deliver this exact original");
                })
                .await
                .unwrap();
                founder_capture()
                    .checkpoint_founder_member_publication(&mut Some(receipt), &fresh)
                    .unwrap();
                original
            };
            let create = original.action_id_data();
            let text = Body::Edit {
                create,
                text: "Earlier selected edit".into(),
            };
            let other = send(V2MemberSignRequest {
                body: &text,
                token: [0xfa; 32],
                parents: &[create],
                dependencies: &[original.signing_dependency_for_test()],
                ..founder_request()
            })
            .await;
            assert_eq!(
                inspect()
                    .stage_received_member(&mut ledger, &other, &fresh)
                    .unwrap(),
                V2OrdinaryReceiveStatus::Retained(ActionState::Valid),
            );
            assert!(inspect()
                .archive_received_member(&ledger, &other, &fresh, &mut rng)
                .unwrap()
                .is_some());
            let mut parents = [create, other.action_id_data()];
            parents.sort_unstable();
            let dependencies = [
                original.signing_dependency_for_test(),
                other.signing_dependency_for_test(),
            ];
            let body = Body::Edit {
                create,
                text: "Edit after replacing the receive cache".into(),
            };
            let child = send(V2MemberSignRequest {
                body: &body,
                token: [0xfb; 32],
                parents: &parents,
                dependencies: &dependencies,
                ..founder_request()
            })
            .await;
            drop(ledger);
            // Retire only the ledger while the authenticated child is waiting.
            // The mounted row and original carrier remain independently live.
            let (retire_ledger, signal) = tokio::sync::watch::channel(false);
            let mut replacement = inspect()
                .prepare_member_ledger(&view, channel, RequestCancellation::new(signal, None))
                .unwrap();
            assert_eq!(
                inspect()
                    .stage_received_member(&mut replacement, &child, &fresh)
                    .unwrap(),
                V2OrdinaryReceiveStatus::WaitingForDependencies(parents.to_vec()),
            );
            retire_ledger.send_replace(true);
            assert!(!replacement.is_current_cached());
            assert!(child.is_for_original_row_cached(&view));
            assert_eq!(
                inspect().stage_received_member_with_history(
                    &mut replacement,
                    &child,
                    &fresh,
                    &mut rng
                ),
                Err(crate::store::V2MemberSaveRefusal::Stale),
            );
            drop(replacement);
            let mut replacement = inspect()
                .prepare_member_ledger(&view, channel, fresh.clone())
                .unwrap();
            assert_eq!(
                inspect()
                    .stage_received_member_with_history(&mut replacement, &child, &fresh, &mut rng)
                    .unwrap(),
                V2OrdinaryReceiveStatus::Retained(ActionState::Valid),
            );
            assert!(inspect()
                .archive_received_member(&replacement, &child, &fresh, &mut rng)
                .unwrap()
                .is_some());
            let projected = inspect()
                .archived_message_projection(&view, channel, create, fresh.clone(), &mut rng)
                .unwrap()
                .unwrap();
            assert!(projected.with_publication(|view| matches!(
                view,
                catcoms_replication::chat::GuardedProjection::Visible { selected, text, .. }
                    if *selected == child.action_id_data() && text == "Edit after replacing the receive cache"
            )).unwrap());
            return;
        }
        if matches!(
            successor,
            Some(
                MountedSuccessor::OfflineDelivery
                    | MountedSuccessor::IndexedRelay(_)
                    | MountedSuccessor::PassiveRelay
                    | MountedSuccessor::PassiveIndexedRelay
            )
        ) {
            let create = original.action_id_data();
            let edit = Body::Edit {
                create,
                text: "The founder edited this before retiring".into(),
            };
            let sign_edit = V2MemberSignRequest {
                body: &edit,
                parents: std::slice::from_ref(&create),
                token: [147; 32],
                ..founder_request()
            };
            assert_eq!(
                founder_capture()
                    .finish()
                    .unwrap()
                    .prepare_member_save(V2MemberSignRequest { ..sign_edit }, &fresh,)
                    .unwrap(),
                V2MemberSaveOutcome::Ready
            );
            let pending = founder_capture().finish_admission(sign_edit.token).unwrap();
            let (custody, _) = super::admission::custody(&commit, &fresh).await;
            assert_eq!(
                pending.try_admit(custody).unwrap().run(),
                MemberSaveJobReport::SavedLocal
            );
            let (receipt, edited) = tokio::time::timeout(Duration::from_secs(15), async {
                let receipt = loop {
                    let edit = founder_capture()
                        .prepare_founder_member_publication(fresh.clone())
                        .unwrap()
                        .expect("the saved founder edit is owed");
                    match edit.submit().await {
                        Ok(Some(receipt)) => break receipt,
                        Err(catcoms_sync::SyncError::Publication(
                            catcoms_rt::PublishOnceError::NoPeers,
                        )) => {
                            SystemClock.sleep(Duration::from_millis(20)).await;
                        }
                        other => panic!("the edit could not reach the joined holder: {other:?}"),
                    }
                };
                let Some(NativeChatMemberGossipEvent::Frame(frame)) = receiver.next().await else {
                    panic!("the joined holder did not receive the founder edit");
                };
                let (edited, status) = inspect()
                    .receive_member_frame(&mut ledger, &frame, &fresh)
                    .unwrap();
                assert_eq!(
                    status,
                    V2OrdinaryReceiveStatus::Retained(ActionState::Valid)
                );
                assert_eq!(edited.projection_target_data(), create);
                (receipt, edited)
            })
            .await
            .expect("the founder edit reached the holder before the next Add");
            assert_eq!(
                founder_capture()
                    .checkpoint_founder_member_publication(&mut Some(receipt), &fresh)
                    .unwrap(),
                2
            );
            assert!(inspect()
                .archive_received_member(&ledger, &edited, &fresh, &mut rng)
                .unwrap()
                .is_some());
            founder_archive_edit =
                Some((edited.action_id_data(), edited.original_digest_for_test()));
        }
        drop((receiver, ledger));
        let parent = original.action_id_data();
        let reply = catcoms_replication::chat::Body::Create {
            text: "Joined reply to the founder's saved original".into(),
            reply_to: Some(parent),
        };
        let reply_request = || V2MemberSignRequest {
            token: [145; 32],
            channel,
            body: &reply,
            parents: std::slice::from_ref(&parent),
            dependencies: &[],
        };
        if successor.is_none() {
            // The parent is a received message. A reader or writer that holds
            // its archive for a moment asks for a retry. Damage does not.
            for (fault, expected) in ARCHIVE_STEP_ANSWERS {
                let (refused, reached) = with_ancestor_fault_for_test(fault, || {
                    inspect().prepare_member_save(&view, reply_request(), &fresh, &mut rng)
                });
                assert!(reached, "{fault:?}");
                assert_eq!(refused, Err(expected), "{fault:?}");
                // The chat reads the same archive for its list and for a body.
                let (refused, reached) = with_display_fault_for_test(fault, || {
                    inspect().archived_action_page(&view, channel, None, 8, &fresh)
                });
                assert!(reached, "list, {fault:?}");
                assert_eq!(refused.err(), Some(expected), "list, {fault:?}");
                let (refused, reached) = with_display_fault_for_test(fault, || {
                    inspect().archived_message_projection(
                        &view,
                        channel,
                        parent,
                        fresh.clone(),
                        &mut rng,
                    )
                });
                assert!(reached, "body, {fault:?}");
                assert_eq!(refused.err(), Some(expected), "body, {fault:?}");
            }
            assert!(inspect()
                .archived_message_projection(&view, channel, parent, fresh.clone(), &mut rng)
                .unwrap()
                .is_some());
            let missing = ActionId::from_bytes([0xb1; 32]);
            let unknown = catcoms_replication::chat::Body::Create {
                text: "Reply to a message this device does not have".into(),
                reply_to: Some(missing),
            };
            assert_eq!(
                inspect().prepare_member_save(
                    &view,
                    V2MemberSignRequest {
                        token: [0xb1; 32],
                        channel,
                        body: &unknown,
                        parents: std::slice::from_ref(&missing),
                        dependencies: &[],
                    },
                    &fresh,
                    &mut rng,
                ),
                Err(V2MemberSaveRefusal::Signing),
                "a missing parent is not worth another try"
            );
        }
        assert_eq!(
            inspect()
                .prepare_member_save(&view, reply_request(), &fresh, &mut rng)
                .unwrap(),
            V2MemberSaveOutcome::Ready
        );
        let mut final_reply = Some(
            inspect()
                .finish_member_admission(view.clone(), reply_request().token, &fresh)
                .unwrap(),
        );
        let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut final_reply,
            &fresh,
            MemberSaveNativeAdmission::new((), fresh.clone()),
        )
        .unwrap();
        assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
        let Some((reply_id, reply_ordinal)) = inspect()
            .lookup_saved_member(&view, &reply_request(), &fresh, &mut rng)
            .unwrap()
        else {
            panic!("the original joined reply must be saved");
        };
        if successor.is_none() {
            assert_eq!(reply_ordinal, 0, "the refused tries saved nothing");
        }
        drop(original);
        let mut founder_receiver = founder_capture()
            .prepare_founder_member_ingress(channel, fresh.clone())
            .unwrap()
            .open()
            .await
            .unwrap();
        // Nothing has been sent yet, so a spent outbox account only delays the
        // reply. The loop below prepares the same one.
        #[cfg(windows)]
        {
            let pool = inspect().member_outbox_pool_for_test(&view);
            let spent = spend_checkpoint_credit(&pool);
            assert!(matches!(
                inspect().prepare_member_publication(&view, fresh.clone(), &mut rng),
                Err(V2MemberSaveRefusal::Busy)
            ));
            drop(spent);
            // A later frame can name this reply as its parent. Reading it from
            // the outbox must ask for another try, not call that frame bad.
            if successor.is_none() {
                let mut waiting = inspect()
                    .prepare_member_ledger(&view, channel, fresh.clone())
                    .unwrap();
                let spent = pool
                    .try_reserve(pool.capacity() - pool.charged_for_test())
                    .unwrap();
                assert_eq!(
                    inspect()
                        .read_member_dependency(&view, channel, reply_id, &fresh, &mut rng)
                        .err(),
                    Some(V2MemberSaveRefusal::Busy)
                );
                assert_eq!(
                    inspect().replay_saved_member_dependency(
                        &mut waiting,
                        reply_id,
                        &fresh,
                        &mut rng
                    ),
                    Err(V2MemberSaveRefusal::Busy)
                );
                drop(spent);
                assert!(inspect()
                    .read_member_dependency(&view, channel, reply_id, &fresh, &mut rng)
                    .unwrap()
                    .is_some());
                assert!(inspect()
                    .replay_saved_member_dependency(&mut waiting, reply_id, &fresh, &mut rng)
                    .unwrap()
                    .is_some());
            }
        }
        let receipt = tokio::time::timeout(std::time::Duration::from_secs(15), async {
            let receipt = loop {
                let prepared = inspect()
                    .prepare_member_publication(&view, fresh.clone(), &mut rng)
                    .unwrap()
                    .expect("the original joined reply is owed");
                match prepared.submit().await {
                    Ok(Some(receipt)) => break receipt,
                    Err(catcoms_sync::SyncError::Publication(
                        catcoms_rt::PublishOnceError::NoPeers,
                    )) => {
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                    _ => panic!("expected the reply to reach the founder mesh"),
                }
            };
            let Some(NativeChatMemberGossipEvent::Frame(frame)) = founder_receiver.next().await
            else {
                panic!("expected the original joined reply at the founder");
            };
            // The first mount check opens the projection and the second reads
            // the saved parent. Each must tell a held mount from a broken one.
            // The steps below then receive this same frame.
            if successor.is_none() {
                for earlier in [0, 1] {
                    for (fault, expected) in HISTORY_MOUNT_ANSWERS {
                        let (refused, reached) =
                            with_history_mount_fault_for_test(fault, earlier, || {
                                founder_capture().receive_founder_member(
                                    &founder_receiver,
                                    &frame,
                                    &TestArchiveAdmission,
                                )
                            });
                        assert!(reached, "{fault:?} after {earlier} checks");
                        assert_eq!(
                            refused.err(),
                            Some(expected),
                            "{fault:?} after {earlier} checks"
                        );
                    }
                }
                for (fault, expected) in HISTORY_MOUNT_ANSWERS {
                    let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                        founder_capture().archived_founder_message_projection(
                            channel, parent, &fresh,
                        )
                    });
                    assert!(reached);
                    assert_eq!(refused.err(), Some(expected), "{fault:?}");
                    let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                        founder_capture().archived_founder_action_page(channel, None, 8, &fresh)
                    });
                    assert!(reached);
                    assert_eq!(refused.err(), Some(expected), "paging, {fault:?}");
                }
            }
            // A short archive account passes in a moment. The answer must say
            // so, and the same frame must then reach the archive write again.
            let (busy, reached) = with_spent_archive_account_for_test(|| {
                founder_capture().receive_founder_member(
                    &founder_receiver,
                    &frame,
                    &TestArchiveAdmission,
                )
            });
            assert!(reached);
            let busy = busy.unwrap().unwrap();
            assert_eq!((busy.action, busy.archived), (reply_id, Some(false)));
            assert!(busy.archive_busy);
            let unsettled = successor == Some(MountedSuccessor::UnsettledCreate);
            if unsettled {
                crate::store::persistence::governance_layout::joined::shared_history::fail_next_history_wal_write_for_test();
            }
            let received = founder_capture()
                .receive_founder_member(&founder_receiver, &frame, &TestArchiveAdmission)
                .unwrap()
                .unwrap();
            assert_eq!(received.action, reply_id);
            assert_eq!(received.projection_target, reply_id);
            assert_eq!(received.archived, Some(!unsettled));
            assert!(
                !received.archive_busy,
                "a write with an unknown result is not a brief refusal"
            );
            receipt
        })
        .await
        .expect("bounded joined reply over the original TCP connection");
        let projected = founder_capture()
            .read_founder_member_projection(channel, reply_id, &fresh)
            .unwrap()
            .expect("the founder staged the exact original and its parent");
        assert!(
            projected
                .with_publication(|view| matches!(
                    view, catcoms_replication::chat::GuardedProjection::Held { create }
                    if *create == reply_id
                ))
                .unwrap(),
            "the mounted live ledger cannot publish an archive body"
        );
        if successor == Some(MountedSuccessor::UnsettledCreate) {
            let wal = only_named(founder_dir.path(), "history.wal");
            let prefix = std::fs::read(&wal).unwrap();
            assert_eq!(prefix.len(), 80);
            let mut conflicting = prefix.clone();
            conflicting[0] ^= 1;
            std::fs::write(&wal, &conflicting).unwrap();
            assert!(founder_capture()
                .read_founder_target_projection(channel, reply_id, &fresh)
                .is_err());
            assert_eq!(std::fs::read(&wal).unwrap(), conflicting);
            std::fs::write(&wal, &prefix).unwrap();
            let selected = founder_capture()
                .read_founder_target_projection(channel, reply_id, &fresh)
                .unwrap()
                .unwrap();
            assert!(selected
                .with_publication(|view| matches!(
                    view, catcoms_replication::chat::GuardedProjection::Visible { text, .. }
                    if text == "Joined reply to the founder's saved original"
                ))
                .unwrap());
            assert!(!wal.exists());
            return;
        }
        let parent_projection = founder_capture()
            .read_founder_member_projection(channel, parent, &fresh)
            .unwrap()
            .expect("the original parent was replayed for its semantics");
        assert!(parent_projection
            .with_publication(|view| matches!(
                view,
                catcoms_replication::chat::GuardedProjection::Held { .. }
            ))
            .unwrap());
        // The reply is already on the wire. Another user of the mounted row,
        // or of the outbox account, must not cost the receipt, or the same
        // reply is sent again.
        let mut receipt = Some(receipt);
        #[cfg(any(windows, target_os = "linux"))]
        {
            assert_eq!(
                inspect().hold_history_runtime_for_test(|row| {
                    row.checkpoint_member_publication(&mut receipt, &fresh, &mut rng)
                }),
                Err(V2MemberSaveRefusal::Busy)
            );
            assert!(receipt.is_some());
        }
        #[cfg(windows)]
        {
            let pool = inspect().member_outbox_pool_for_test(&view);
            let spent = spend_checkpoint_credit(&pool);
            assert_eq!(
                inspect().checkpoint_member_publication(&mut receipt, &fresh, &mut rng),
                Err(V2MemberSaveRefusal::Busy)
            );
            assert!(receipt.is_some());
            drop(spent);
        }
        assert_eq!(
            inspect()
                .checkpoint_member_publication(&mut receipt, &fresh, &mut rng)
                .unwrap(),
            1
        );
        assert!(receipt.is_none(), "one receipt records one publication");
        assert_eq!(
            inspect().checkpoint_member_publication(&mut receipt, &fresh, &mut rng),
            Err(V2MemberSaveRefusal::Stale),
            "a spent receipt cannot drive a second checkpoint"
        );
        if successor == Some(MountedSuccessor::ReceiveCapacity) {
            use catcoms_replication::chat::GuardedProjection;
            let mut rotations = 0;
            for count in 1..=69_u8 {
                let body = if count == 69 {
                    Body::Delete { create: reply_id }
                } else {
                    Body::Create {
                        text: format!("message after long stable traffic {count}"),
                        reply_to: None,
                    }
                };
                let parents = if count == 69 {
                    std::slice::from_ref(&reply_id)
                } else {
                    &[]
                };
                let mut token = [0xe4; 32];
                token[0] = count;
                let draft = V2MemberSignRequest {
                    token,
                    channel,
                    body: &body,
                    parents,
                    dependencies: &[],
                };
                let mut attempts = 0;
                loop {
                    attempts += 1;
                    match inspect().prepare_member_save(
                        &view,
                        V2MemberSignRequest { ..draft },
                        &fresh,
                        &mut rng,
                    ) {
                        Ok(V2MemberSaveOutcome::Ready) => break,
                        // The durable own revision scan yields between paid
                        // pages when checking the old Create for the Delete.
                        Err(V2MemberSaveRefusal::Busy) if attempts < 16 => {
                            tokio::task::yield_now().await
                        }
                        other => panic!("the same original request {count} refused: {other:?}"),
                    }
                }
                let mut prepared = Some(
                    inspect()
                        .finish_member_admission(view.clone(), token, &fresh)
                        .unwrap(),
                );
                let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    &mut prepared,
                    &fresh,
                    MemberSaveNativeAdmission::new((), fresh.clone()),
                )
                .unwrap();
                assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                let (action, ordinal) = inspect()
                    .lookup_saved_member(&view, &draft, &fresh, &mut rng)
                    .unwrap()
                    .unwrap();
                let publication = inspect()
                    .prepare_member_publication(&view, fresh.clone(), &mut rng)
                    .unwrap()
                    .unwrap();
                let completed = publication.submit().await.unwrap().unwrap();
                tokio::time::timeout(Duration::from_secs(12), async {
                    while let Some(event) = founder_receiver.next().await {
                        let NativeChatMemberGossipEvent::Frame(frame) = event else {
                            continue;
                        };
                        let apply = || {
                            founder_capture().receive_founder_member(
                                &founder_receiver,
                                &frame,
                                &TestArchiveAdmission,
                            )
                        };
                        let selected = match apply() {
                            Err(V2MemberSaveRefusal::ReceiveCapacity) => {
                                rotations += 1;
                                apply()
                            }
                            result => result,
                        }
                        .unwrap()
                        .unwrap();
                        if selected.action == action {
                            assert_eq!(selected.archived, Some(true));
                            return;
                        }
                    }
                    panic!("original {count} did not reach the stable founder row");
                })
                .await
                .unwrap();
                assert_eq!(
                    inspect()
                        .checkpoint_member_publication(&mut Some(completed), &fresh, &mut rng)
                        .unwrap(),
                    ordinal + 1,
                );
                if count == 68 {
                    let original = founder_capture()
                        .read_founder_target_projection(channel, action, &fresh)
                        .unwrap()
                        .unwrap();
                    assert!(original.with_publication(|view| matches!(
                        view, GuardedProjection::Visible { create, text, .. }
                            if *create == action && text == "message after long stable traffic 68"
                    )).unwrap());
                }
                if count == 69 {
                    let deleted = founder_capture()
                        .read_founder_target_projection(channel, reply_id, &fresh)
                        .unwrap()
                        .unwrap();
                    assert!(deleted
                        .with_publication(|view| matches!(
                            view, GuardedProjection::Deleted { create, delete, .. }
                                if *create == reply_id && *delete == action
                        ))
                        .unwrap());
                }
            }
            assert_eq!(rotations, 1);
            return;
        }
        if matches!(
            successor,
            Some(MountedSuccessor::DenseArchive | MountedSuccessor::LargeArchive)
        ) {
            use catcoms_replication::chat::GuardedProjection;
            // All revisions are actually signed, sent over TCP and selected.
            // Dense edits name all earlier heads. Siblings retain just the
            // original Create to exercise many revisions independently of
            // the per-action ancestry limit.
            let dense = successor == Some(MountedSuccessor::DenseArchive);
            let (last, label) = if dense {
                (24_u8, "dense")
            } else {
                (66_u8, "sibling")
            };
            let mut edits = Vec::new();
            let mut parents = vec![reply_id];
            let first = inspect()
                .read_member_dependency(&view, channel, reply_id, &fresh, &mut rng)
                .unwrap()
                .unwrap();
            let mut signed = vec![(first.action().clone(), first.receipt().admission)];
            drop(first);
            let mut previous = None;
            for count in 1..=last {
                let body = if count == last {
                    Body::Delete { create: reply_id }
                } else {
                    Body::Edit {
                        create: reply_id,
                        text: format!("{label} revision {count}"),
                    }
                };
                let dependencies: Vec<_> = signed
                    .iter()
                    .map(|(action, admission)| crate::store::V2MemberDependency {
                        action,
                        admission: *admission,
                    })
                    .collect();
                let mut token = [0x80; 32];
                token[0] = count;
                let draft = V2MemberSignRequest {
                    token,
                    channel,
                    body: &body,
                    parents: &parents,
                    dependencies: &dependencies,
                };
                for attempt in 0..32 {
                    match inspect().prepare_member_save(
                        &view,
                        V2MemberSignRequest { ..draft },
                        &fresh,
                        &mut rng,
                    ) {
                        Ok(V2MemberSaveOutcome::Ready) => break,
                        Err(V2MemberSaveRefusal::Busy) if attempt < 31 => continue,
                        other => panic!("signed revision {count} was refused: {other:?}"),
                    }
                }
                let mut prepared = Some(
                    inspect()
                        .finish_member_admission(view.clone(), draft.token, &fresh)
                        .unwrap(),
                );
                let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    &mut prepared,
                    &fresh,
                    MemberSaveNativeAdmission::new((), fresh.clone()),
                )
                .unwrap();
                assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                let (action, ordinal) = inspect()
                    .lookup_saved_member(&view, &draft, &fresh, &mut rng)
                    .unwrap()
                    .unwrap();
                let publication = inspect()
                    .prepare_member_publication(&view, fresh.clone(), &mut rng)
                    .unwrap()
                    .unwrap();
                let completed = publication.submit().await.unwrap().unwrap();
                tokio::time::timeout(Duration::from_secs(12), async {
                    while let Some(event) = founder_receiver.next().await {
                        let NativeChatMemberGossipEvent::Frame(frame) = event else {
                            continue;
                        };
                        let apply = || {
                            founder_capture().receive_founder_member(
                                &founder_receiver,
                                &frame,
                                &TestArchiveAdmission,
                            )
                        };
                        let result = match apply() {
                            Err(V2MemberSaveRefusal::ReceiveCapacity) => apply(),
                            result => result,
                        }
                        .unwrap()
                        .unwrap();
                        if result.action == action {
                            assert_eq!(result.projection_target, reply_id);
                            assert_eq!(result.archived, Some(true));
                            return;
                        }
                    }
                    panic!("the selected revision did not reach the current founder");
                })
                .await
                .unwrap();
                assert_eq!(
                    inspect()
                        .checkpoint_member_publication(&mut Some(completed), &fresh, &mut rng)
                        .unwrap(),
                    ordinal + 1,
                );
                if count != last {
                    edits.push((action, format!("{label} revision {count}")));
                }
                if count >= last - 1 {
                    let next = founder_capture()
                        .archived_founder_message_projection(channel, reply_id, &fresh)
                        .expect("the complete selected archive fits the existing bounds")
                        .unwrap();
                    if count == last - 1 {
                        let (winner, expected_text) =
                            edits.iter().max_by_key(|(id, _)| id).unwrap();
                        assert!(next
                            .with_publication(|view| matches!(
                                view, GuardedProjection::Visible { selected, text, .. }
                                    if (dense && *selected == action && text == "dense revision 23")
                                        || (!dense && selected == winner && text == expected_text)
                            ))
                            .unwrap());
                        previous = Some(next);
                    } else {
                        assert!(previous.take().unwrap().with_publication(|_| ()).is_err());
                        assert!(next
                            .with_publication(|view| matches!(
                                view, GuardedProjection::Deleted { create, delete, .. }
                                    if *create == reply_id && *delete == action
                            ))
                            .unwrap());
                    }
                }
                if dense && count != last {
                    let saved = inspect()
                        .read_member_dependency(&view, channel, action, &fresh, &mut rng)
                        .unwrap()
                        .unwrap();
                    signed.push((saved.action().clone(), saved.receipt().admission));
                    parents.push(action);
                    parents.sort_unstable();
                }
            }
            return;
        }
        drop((founder_receiver, projected, parent_projection));
        assert!(founder_capture()
            .read_founder_member_projection(channel, reply_id, &fresh)
            .unwrap()
            .is_none());
        if successor.is_none() {
            for (fault, expected) in ARCHIVE_STEP_ANSWERS {
                let (refused, reached) = with_display_fault_for_test(fault, || {
                    founder_capture().archived_founder_action_page(channel, None, 8, &fresh)
                });
                assert!(reached, "list, {fault:?}");
                assert_eq!(refused.err(), Some(expected), "list, {fault:?}");
                let (refused, reached) = with_display_fault_for_test(fault, || {
                    founder_capture().archived_founder_message_projection(channel, reply_id, &fresh)
                });
                assert!(reached, "body, {fault:?}");
                assert_eq!(refused.err(), Some(expected), "body, {fault:?}");
            }
        }
        let page = founder_capture()
            .archived_founder_action_page(channel, None, 8, &fresh)
            .unwrap()
            .unwrap();
        assert_eq!(page.actions(), &[reply_id]);
        let (end_read, signal) = tokio::sync::watch::channel(false);
        let read_scope = RequestCancellation::new(signal, None);
        let archived = founder_capture()
            .archived_founder_message_projection(channel, reply_id, &read_scope)
            .unwrap()
            .unwrap();
        assert!(archived
            .with_publication(|view| matches!(
                view, catcoms_replication::chat::GuardedProjection::Visible { text, .. }
                if text == "Joined reply to the founder's saved original"
            ))
            .unwrap());
        assert!(founder_capture()
            .archived_founder_message_projection(channel + 1, reply_id, &fresh)
            .is_err());
        end_read.send_replace(true);
        assert!(archived
            .with_publication(|_| panic!("retired founder archive body escaped"))
            .is_err());
        drop((archived, page));

        let mut provider = founder_capture()
            .attach_founder_dependency_provider(channel, fresh.clone())
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            for (wanted, expected) in [(parent, Some(parent)), (reply_id, None)] {
                let exchange = inspect()
                    .prepare_dependency_exchange(
                        &view,
                        channel,
                        invite.connected_peer_data(),
                        wanted,
                        fresh.clone(),
                        &mut rng,
                    )
                    .unwrap();
                let serve = async {
                    let incoming = provider
                        .next()
                        .await
                        .expect("the exact connected founder request");
                    founder_capture()
                        .serve_founder_dependency_request(&provider, incoming)
                        .unwrap();
                };
                let (answer, ()) = tokio::join!(exchange.receive(), serve);
                // The one request is answered by now. A row that is busy at
                // this moment leaves the answer with its caller, so the next
                // try opens the same one and the peer is not asked again.
                let answer = answer.unwrap();
                let refused = inspect().hold_history_runtime_for_test(|row| {
                    row.open_exact_dependency_reply(&view, &answer, &fresh)
                });
                assert_eq!(refused.err(), Some(V2MemberSaveRefusal::Busy));
                let opened = inspect()
                    .open_exact_dependency_reply(&view, &answer, &fresh)
                    .unwrap();
                assert_eq!(opened.map(|original| original.action_id_data()), expected);
            }
        })
        .await
        .expect("the founder serves its own selected outbox and keeps the archive private");
        drop(provider);

        let nested_text = "Joined reply with a parent missed by the original receiver";
        let (stop_recovery, recovery_scope) = tokio::sync::watch::channel(false);
        let recovery_scope = RequestCancellation::new(recovery_scope, None);
        tokio::time::timeout(std::time::Duration::from_secs(45), async {
            let mut receiver = loop {
                let prepared = founder_capture()
                    .prepare_founder_member_ingress(channel, recovery_scope.clone())
                    .unwrap();
                match prepared.open().await {
                    Ok(receiver) => break receiver,
                    Err(catcoms_net::NativeChatMemberGossipError::Busy) => {
                        tokio::task::yield_now().await
                    }
                    Err(error) => panic!("the original founder listener could not reopen: {error}"),
                }
            };
            let mut provider = inspect()
                .attach_dependency_provider(&view, fresh.clone())
                .unwrap();
            let mut previous = reply_id;
            let mut skipped = None;
            for (token, text) in [
                (147, "Grandparent missed by the founder"),
                (148, "Parent missed by the founder"),
                (149, nested_text),
            ] {
                let draft = catcoms_replication::chat::Body::Create {
                    text: text.into(),
                    reply_to: Some(previous),
                };
                let reply = || V2MemberSignRequest {
                    token: [token; 32],
                    channel,
                    body: &draft,
                    parents: std::slice::from_ref(&previous),
                    dependencies: &[],
                };
                assert_eq!(
                    inspect()
                        .prepare_member_save(&view, reply(), &fresh, &mut rng)
                        .unwrap(),
                    V2MemberSaveOutcome::Ready
                );
                let mut work = Some(
                    inspect()
                        .finish_member_admission(view.clone(), reply().token, &fresh)
                        .unwrap(),
                );
                let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    &mut work,
                    &fresh,
                    MemberSaveNativeAdmission::new((), fresh.clone()),
                )
                .unwrap();
                assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                let (action, ordinal) = inspect()
                    .lookup_saved_member(&view, &reply(), &fresh, &mut rng)
                    .unwrap()
                    .unwrap();
                let receipt = loop {
                    let prepared = inspect()
                        .prepare_member_publication(&view, fresh.clone(), &mut rng)
                        .unwrap()
                        .unwrap();
                    match prepared.submit().await {
                        Ok(Some(receipt)) => break receipt,
                        Err(catcoms_sync::SyncError::Publication(
                            catcoms_rt::PublishOnceError::NoPeers,
                        )) => {
                            SystemClock.sleep(Duration::from_millis(20)).await;
                        }
                        _ => panic!("expected the joined original to reach the founder mesh"),
                    }
                };
                let original =
                    tokio::time::timeout(std::time::Duration::from_secs(12), receiver.next())
                        .await
                        .unwrap_or_else(|_| {
                            panic!("joined gossip original {token} did not arrive")
                        });
                let Some(NativeChatMemberGossipEvent::Frame(frame)) = original else {
                    panic!("the founder original did not arrive");
                };
                assert_eq!(
                    inspect()
                        .checkpoint_member_publication(&mut Some(receipt), &fresh, &mut rng)
                        .unwrap(),
                    ordinal + 1
                );
                if token != 149 {
                    if token == 147 {
                        skipped = Some(action);
                    }
                    previous = action;
                    continue;
                }
                let crate::store::NativeTextFounderFrameOutcome::NeedsDependency(exchange) =
                    founder_capture()
                        .receive_founder_member_with_recovery(
                            &receiver,
                            &frame,
                            &TestArchiveAdmission,
                        )
                        .unwrap()
                else {
                    panic!("the founder should need the intentionally skipped parent");
                };
                assert!(founder_capture()
                    .archived_founder_message_projection(channel, previous, &fresh)
                    .unwrap()
                    .is_none());
                let mut next = Some(exchange);
                let mut responses = Vec::with_capacity(2);
                for round in 0..2 {
                    let exchange = next
                        .take()
                        .expect("both skipped signed originals require the original carrier");
                    let serve = async {
                        let incoming = provider
                            .next()
                            .await
                            .expect("the original joined provider receives the addressed request");
                        inspect()
                            .serve_dependency_request(
                                &view,
                                channel,
                                incoming,
                                fresh.clone(),
                                &mut rng,
                            )
                            .unwrap();
                    };
                    let (response, ()) =
                        tokio::time::timeout(std::time::Duration::from_secs(12), async {
                            tokio::join!(exchange.receive(), serve)
                        })
                        .await
                        .unwrap_or_else(|_| {
                            panic!("addressed founder dependency round {round} did not finish")
                        });
                    let response = response.unwrap();
                    if round == 1 {
                        // The same reply must reach the archive write again
                        // after a short account refused it.
                        let (busy, reached) = with_spent_archive_account_for_test(|| {
                            founder_capture().recover_founder_dependency_with_followup(
                                &receiver,
                                &response,
                                true,
                                &TestArchiveAdmission,
                            )
                        });
                        assert!(reached);
                        let crate::store::NativeTextFounderFrameOutcome::Retained(busy) =
                            busy.unwrap()
                        else {
                            panic!("a short archive account must not undo the live message");
                        };
                        assert_eq!((Some(busy.action), busy.archived), (skipped, Some(false)));
                        assert!(busy.archive_busy && !busy.archive_new_record);
                    }
                    match founder_capture()
                        .recover_founder_dependency_with_followup(
                            &receiver,
                            &response,
                            true,
                            &TestArchiveAdmission,
                        )
                        .unwrap()
                    {
                        crate::store::NativeTextFounderFrameOutcome::NeedsDependency(exchange)
                            if round == 0 =>
                        {
                            next = Some(exchange)
                        }
                        crate::store::NativeTextFounderFrameOutcome::Retained(receipt)
                            if round == 1 =>
                        {
                            assert_eq!(Some(receipt.action), skipped);
                            assert_eq!(receipt.archived, Some(true));
                            assert!(!receipt.archive_busy && receipt.archive_new_record);
                        }
                        _ => panic!("unexpected outcome while restoring the two signed ancestors"),
                    }
                    responses.push(response);
                }
                assert!(founder_capture()
                    .recover_founder_dependency(&receiver, &responses[0], &TestArchiveAdmission)
                    .unwrap());
                let received = founder_capture()
                    .receive_founder_member(&receiver, &frame, &TestArchiveAdmission)
                    .unwrap()
                    .expect("the original child can now use the exact missing parent");
                assert_eq!(received.action, action);
                assert_eq!(received.archived, Some(true));
                let (topic, _, ciphertext) = frame.current_data().unwrap();
                founder_reply = Some((
                    [reply_id, skipped.unwrap(), previous, action],
                    action,
                    nested_text,
                    topic.clone(),
                    bytes::Bytes::copy_from_slice(ciphertext),
                ));
                stop_recovery.send_replace(true);
                assert!(founder_capture()
                    .recover_founder_dependency(&receiver, &responses[0], &TestArchiveAdmission)
                    .is_err());
            }
        })
        .await
        .expect("bounded addressed dependency and original reply over the real TCP connection");

        let deferred = super::body("Founder action saved before the process closed");
        let deferred_request = || V2MemberSignRequest {
            channel,
            token: [146; 32],
            ..sign_request(&deferred)
        };
        assert_eq!(
            founder_capture()
                .finish()
                .unwrap()
                .prepare_member_save(deferred_request(), &fresh)
                .unwrap(),
            V2MemberSaveOutcome::Ready,
        );
        let pending = founder_capture()
            .finish_admission(deferred_request().token)
            .unwrap();
        let commit = Arc::new(tokio::sync::Mutex::new(()));
        let (custody, _) = super::admission::custody(&commit, &fresh).await;
        assert_eq!(
            pending.try_admit(custody).unwrap().run(),
            MemberSaveJobReport::SavedLocal
        );
        let V2MemberSaveOutcome::Saved { action, ordinal } = founder_capture()
            .finish()
            .unwrap()
            .prepare_member_save(deferred_request(), &fresh)
            .unwrap()
        else {
            panic!("the exact founder debt must survive the restart");
        };
        founder_debt = Some((action, ordinal, founder_topic));
        assert_eq!(
            inspect()
                .prepare_member_save(&view, request(), &fresh, &mut rng)
                .unwrap(),
            V2MemberSaveOutcome::Ready
        );
        assert!(inspect()
            .lookup_saved_member(&view, &request(), &fresh, &mut rng)
            .is_err());
        let new_final = || {
            Some(
                inspect()
                    .finish_member_admission(view.clone(), request().token, &fresh)
                    .unwrap(),
            )
        };
        let mut final_work = new_final();
        let (_cancel, signal) = tokio::sync::watch::channel(true);
        assert!(
            NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                &mut final_work,
                &fresh,
                MemberSaveNativeAdmission::new((), RequestCancellation::new(signal, None)),
            )
            .is_err()
        );
        assert!(final_work.is_some());
        let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut final_work,
            &fresh,
            MemberSaveNativeAdmission::new((), fresh.clone()),
        )
        .unwrap();
        assert!(final_work.is_none());
        drop(job);
        let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut new_final(),
            &fresh,
            MemberSaveNativeAdmission::new((), fresh.clone()),
        )
        .unwrap();
        assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
        let receipt = inspect()
            .prepare_member_save(&view, request(), &fresh, &mut rng)
            .unwrap();
        let V2MemberSaveOutcome::Saved { action, ordinal } = receipt else {
            panic!("original joined action was not saved")
        };
        saved = Some((action, ordinal));
        assert_eq!(
            inspect()
                .lookup_saved_member(&view, &request(), &fresh, &mut rng)
                .unwrap(),
            saved
        );
    }
    assert!(capture()
        .cover(&invite, anchor, token, after, &negative, &mut rng)
        .is_err());
    let mut retirement = original.prepare_retirement().unwrap();
    assert_eq!(
        retirement.try_retire().unwrap(),
        crate::store::NativeTextSourceRetirementStatus::Pending
    );
    drop(installation);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while retirement.try_retire().unwrap()
            == crate::store::NativeTextSourceRetirementStatus::Pending
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("original mounted TCP actor drained after the closed runtime");
    drop(retirement);
    drop(original);
    drop(vault);
    if recover_stage {
        std::fs::rename(&outcome_path, &registration_parked).unwrap();
        assert!(
            crate::store::NativeTextJoinedStorage::open_for_native_startup(
                dir.path(),
                SECRET,
                &mut rng,
                current_policy()
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&index).unwrap(), prior_index);
        assert_eq!(std::fs::read(&stage).unwrap(), saved_stage);
        std::fs::rename(&registration_parked, &outcome_path).unwrap();
    }
    use crate::store::NativeTextJoinedStorage;
    fn open_holder(
        path: &std::path::Path,
        rng: &mut impl catcoms_rt::CryptoRngCore,
        indexed: bool,
    ) -> NativeTextJoinedStorage {
        if indexed {
            NativeTextJoinedStorage::open_for_ranges_native_startup(
                path,
                SECRET,
                rng,
                current_policy(),
            )
        } else {
            NativeTextJoinedStorage::open_for_native_startup(path, SECRET, rng, current_policy())
        }
        .unwrap()
    }
    let mut cold = if ranges_review {
        NativeTextJoinedStorage::open_for_ranges_review_native_startup(
            dir.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .unwrap()
    } else {
        open_holder(dir.path(), &mut rng, range_holder)
    };
    if range_holder {
        use crate::store::critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat;
        cold.actual_store_for_test()
            .unwrap()
            .require_mounted_indexed_history_format(IndexedArchiveFormat::RangesV2)
            .unwrap();
    }
    assert_eq!(cold.row_count_data().unwrap(), 1);
    assert_eq!(std::fs::read(&index).unwrap(), saved_stage);
    assert!(!stage.exists());
    assert!(cold.pending_join_data().unwrap() == Some(selected));
    assert_eq!(cold.recovered_join_outcome_data().unwrap(), Some(outcome));
    assert_eq!(
        cold.recovered_join_registration_data().unwrap(),
        Some(registration)
    );
    assert_eq!(
        cold.recovered_join_transport_data().unwrap(),
        Some(local_transport)
    );
    assert_eq!(std::fs::read(&path).unwrap(), ciphertext);
    if ranges_review {
        use crate::store::critical_namespaces::{governance_layout::GOVERNANCE_SEED, Slot};
        use crate::store::persistence::governance_layout::joined::{
            review_receive::{with_receiver_fault, with_receiver_hook, ReceiverFault},
            shared_history::{DIRECTORY_NAME, INDEXED_MARKER_NAME},
        };
        use crate::store::persistence::v2_shared_history::INDEXED_HEAD_NAME;

        let catalog = dir.path().join(Slot::Current.name());
        let stage = dir.path().join(Slot::Stage.name());
        let head = dir.path().join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
        let marker = dir.path().join(INDEXED_MARKER_NAME);
        let claim = dir.path().join(GOVERNANCE_SEED);
        let receiver = dir
            .path()
            .join("chat-critical-namespaces.review-receiver.marker");
        let base = std::fs::read(&catalog).unwrap();
        let role_digest = |path: &std::path::Path| blake3::hash(&std::fs::read(path).unwrap());
        let protected =
            [&head, &marker, &index, &path, &outcome_path].map(|path| role_digest(path));
        let file_id = |path: &std::path::Path| {
            catcoms_storage::kept::session_id(&std::fs::File::open(path).unwrap()).unwrap()
        };

        let scratch = dir
            .path()
            .join("chat-critical-namespaces.review-receiver.claim");
        let competing = scratch.clone();
        let (refused, reached) = with_receiver_hook(
            ReceiverFault::CatalogPreflight,
            move || std::fs::write(competing, b"").unwrap(),
            || cold.select_review_storage_before_joined_startup(&mut rng),
        );
        assert!(refused.is_err() && reached);
        assert_eq!(std::fs::metadata(&scratch).unwrap().len(), 0);
        assert!(std::fs::read(&catalog).unwrap() == base);
        assert!(!claim.exists() && !stage.exists() && !receiver.exists());
        std::fs::remove_file(&scratch).unwrap();

        let (result, reached) = with_receiver_fault(ReceiverFault::CatalogClaim, || {
            cold.select_review_storage_before_joined_startup(&mut rng)
        });
        assert!(result.is_err() && reached);
        drop(cold);
        let claimed = role_digest(&claim);
        assert!(std::fs::read(&catalog).unwrap() == base);
        assert!(!stage.exists() && !receiver.exists());

        let old_open = |rng: &mut rand_chacha::ChaCha20Rng| {
            NativeTextJoinedStorage::open_for_ranges_native_startup(
                dir.path(),
                SECRET,
                rng,
                current_policy(),
            )
        };
        let new_open = |rng: &mut rand_chacha::ChaCha20Rng| {
            NativeTextJoinedStorage::open_for_ranges_review_native_startup(
                dir.path(),
                SECRET,
                rng,
                current_policy(),
            )
        };
        assert!(old_open(&mut rng).is_err());
        assert_eq!(role_digest(&claim), claimed);
        assert!(std::fs::read(&catalog).unwrap() == base);
        let (result, reached) =
            with_receiver_fault(ReceiverFault::CatalogStage, || new_open(&mut rng));
        assert!(result.is_err() && reached);
        let staged = role_digest(&stage);
        let original_stage = file_id(&stage);
        let original_receiver = role_digest(&receiver);
        assert!(old_open(&mut rng).is_err());
        assert_eq!(role_digest(&stage), staged);
        assert_eq!(file_id(&stage), original_stage);
        assert_eq!(role_digest(&claim), claimed);

        let parked = stage.with_extension("original-stage-test");
        let visible_stage = stage.clone();
        let parked_stage = parked.clone();
        let (refused, reached) = with_receiver_hook(
            ReceiverFault::CatalogClaim,
            move || {
                std::fs::rename(&visible_stage, &parked_stage).unwrap();
                std::fs::copy(&parked_stage, &visible_stage).unwrap();
            },
            || new_open(&mut rng),
        );
        assert!(refused.is_err() && reached);
        assert!(std::fs::read(&catalog).unwrap() == base);
        assert_eq!(role_digest(&claim), claimed);
        assert_eq!(role_digest(&stage), staged);
        assert_ne!(file_id(&stage), original_stage);
        std::fs::remove_file(&stage).unwrap();
        std::fs::rename(parked, &stage).unwrap();

        let competing = scratch.clone();
        let (refused, reached) = with_receiver_hook(
            ReceiverFault::CatalogStage,
            move || std::fs::write(competing, b"late competing scratch").unwrap(),
            || new_open(&mut rng),
        );
        assert!(refused.is_err() && reached);
        assert!(std::fs::read(&catalog).unwrap() == base);
        assert_eq!(role_digest(&claim), claimed);
        assert_eq!(file_id(&stage), original_stage);
        assert_eq!(std::fs::read(&scratch).unwrap(), b"late competing scratch");
        std::fs::remove_file(scratch).unwrap();

        let (result, reached) =
            with_receiver_fault(ReceiverFault::CatalogSelected, || new_open(&mut rng));
        assert!(result.is_err() && reached);
        assert!(!stage.exists());
        assert_eq!(role_digest(&catalog), staged);
        assert_eq!(file_id(&catalog), original_stage);
        assert_eq!(role_digest(&claim), claimed);
        assert!(old_open(&mut rng).is_err());

        let settled = new_open(&mut rng).unwrap();
        assert!(!claim.exists());
        assert_eq!(role_digest(&catalog), staged);
        assert_eq!(file_id(&catalog), original_stage);
        assert_eq!(role_digest(&receiver), original_receiver);
        assert_eq!(
            [&head, &marker, &index, &path, &outcome_path].map(|path| role_digest(path)),
            protected
        );
        assert_eq!(
            settled.recovered_join_registration_data().unwrap(),
            Some(registration)
        );
        assert!(settled
            .actual_store_for_test()
            .unwrap()
            .has_mounted_review_receiver()
            .unwrap());
        assert!(!settled
            .select_review_storage_before_joined_startup(&mut rng)
            .unwrap());
        return;
    }
    if successor == Some(MountedSuccessor::RemovedReview) {
        use crate::store::persistence::governance_layout::joined::review_receive::{
            with_receiver_fault, ReceiverFault,
        };
        let (interrupted, reached) = with_receiver_fault(ReceiverFault::CatalogClaim, || {
            cold.select_review_storage_before_joined_startup(&mut rng)
        });
        assert!(interrupted.is_err() && reached);
        drop(cold);
        for point in [ReceiverFault::CatalogStage, ReceiverFault::CatalogSelected] {
            let (interrupted, reached) = with_receiver_fault(point, || {
                crate::store::NativeTextJoinedStorage::open_for_native_startup(
                    dir.path(),
                    SECRET,
                    &mut rng,
                    current_policy(),
                )
            });
            assert!(interrupted.is_err() && reached);
        }
        cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
            dir.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .unwrap();
        assert!(!cold
            .select_review_storage_before_joined_startup(&mut rng)
            .unwrap());
        assert_eq!(
            cold.recovered_join_registration_data().unwrap(),
            Some(registration)
        );
        assert_eq!(std::fs::read(&index).unwrap(), saved_stage);
    }
    let (foreign, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
    let cold = match cold.bind_recovered_join_runtime(
        foreign,
        rng.clone(),
        Box::new(catcoms_rt::SystemClock),
    ) {
        Err((original, _)) => original,
        Ok(_) => panic!("a foreign TCP actor cannot replace the covered joiner identity"),
    };
    let mut reopened = cold
        .bind_recovered_native_runtime(rng, Box::new(catcoms_rt::SystemClock), &fresh)
        .map_err(|(_, error)| error)
        .unwrap();
    assert_eq!(
        reopened.complete_recovery(&fresh).unwrap(),
        (head, own_add, epoch)
    );
    assert_eq!(reopened.local_peer_data(), Some(local_transport.0));
    use std::sync::atomic::{AtomicBool, AtomicU64};
    let (mounted_vault, mounted_sources) = reopened
        .into_recovered_native_sources(
            (
                Arc::new(AtomicU64::new(7)),
                Arc::new(AtomicU64::new(7)),
                Arc::new(AtomicBool::new(false)),
            ),
            budget.clone(),
            &policy(),
            &fresh,
        )
        .unwrap();
    assert!(mounted_sources.is_from_original_vault_cached(&mounted_vault));
    let recovered = mounted_sources
        .capture_joined_selection(command(&mounted_vault, &budget))
        .inspect_registration(&invite, token, &fresh)
        .unwrap();
    assert_eq!(recovered, Some(registration));
    let recovered_row =
        || mounted_sources.capture_joined_selection(command(&mounted_vault, &budget));
    let selection = recovered_row().select_registered(&fresh).unwrap();
    assert_eq!(selection.id_data(), 1);
    assert_eq!(selection.name_data(), "Original Room");
    assert_eq!(selection.display_name_data(), Some("Original Member"));
    assert_eq!(selection.request_data(), registration.request);
    // This is before any invitation-based reconnect can populate the
    // in-memory field. Cold A1 recovered the exact signed reservation from
    // its optional scoped file, without retaining or consuming a host.
    assert_eq!(
        recovered_row()
            .remembered_founder_peer_for_test(&selection, &fresh)
            .unwrap(),
        if recover_stage {
            None
        } else {
            Some(invite.connected_peer_data())
        }
    );
    if recover_stage {
        // Full cold native-row recovery still completed above. Optional
        // ambiguity remains preserved and supplies no inert founder hint.
        assert!(dir.path().join("chat-v2-a1-founder-peer.stage").is_file());
        assert!(!dir.path().join("chat-v2-a1-founder-peer.bin").exists());
    }
    if successor == Some(MountedSuccessor::RemovedReview) {
        // The cold hint alone supplies no connection or poll permission.
        // The same scenario below requires Ready only after the real TCP
        // reconnect and uses prepare_next_review_header without an invite.
        let row = recovered_row();
        let proofs = row.review_poll_proofs_for_test();
        assert_eq!(
            row.review_header_contact_scope(&selection, false, &fresh)
                .unwrap(),
            crate::store::NativeTextReviewHeaderPollStatus::Unavailable
        );
        assert_eq!(row.review_poll_proofs_for_test(), proofs);
        assert_eq!(
            row.review_header_contact_scope(&selection, true, &fresh)
                .unwrap(),
            crate::store::NativeTextReviewHeaderPollStatus::Unavailable
        );
        assert_eq!(row.review_poll_proofs_for_test(), proofs + 1);
    }
    assert_eq!(
        selection.member_outbox_context_id_data(),
        original_member_outbox
    );
    let mut history_rng = catcoms_rt::OsCryptoRng;
    if let Some(successor) = successor {
        use catcoms_rt::TransportEvent;
        let stale_contact = (!matches!(
            successor,
            MountedSuccessor::Remove
                | MountedSuccessor::RemovedReview
                | MountedSuccessor::RemovedReviewRanges
                | MountedSuccessor::WarmReviewMutation
        ))
        .then(|| {
            recovered_row()
                .sign_member_contact(&selection, &fresh)
                .unwrap()
        });
        drop(requests);
        let capture = || {
            owner.capture_member(
                &row,
                command(&founder, &founder_budget),
                owner.policy.prepare_member().unwrap(),
            )
        };
        let issued = capture()
            .finish()
            .unwrap()
            .save_invite([0xa9; 32], 60_000, &fresh)
            .unwrap();
        let invite_two =
            crate::store::NativeTextInvitePacketData::decode(issued.packet_bytes_data()).unwrap();
        let third_dir = tempfile::tempdir().unwrap();
        let (third_vault, third_budget) = if let MountedSuccessor::IndexedRelay(mode) = successor {
            super::super::super::tests::selected_indexed_joined(
                third_dir.path(),
                mode == IndexedRelayFixture::Ranges,
            )
        } else {
            selected_joined(third_dir.path())
        };
        let third = third_vault
            .capture_native_sources::<catcoms_net::MeshService, rand_chacha::ChaCha20Rng>(
                policy().prepare().unwrap(),
            )
            .finish()
            .unwrap();
        let mut third_rng = rand_chacha::ChaCha20Rng::seed_from_u64(seed + 3);
        let third_token = [0xae; 32];
        let capture_third = || third.capture_join_request(command(&third_vault, &third_budget));
        capture_third()
            .cover(
                &invite_two,
                &invite_two.binding().spec_data().anchor,
                third_token,
                issued.expires_at_ms() - 1,
                &fresh,
                &mut third_rng,
            )
            .unwrap();
        let third_exchange = capture_third()
            .prepare_exchange(&invite_two, fresh.clone())
            .unwrap();
        let third_scheduler = catcoms_discovery::EndpointDialScheduler::new(Default::default());
        third_exchange
            .connect_approved_host(
                &invite_two,
                std::net::Ipv4Addr::LOCALHOST.into(),
                &third_scheduler,
            )
            .await
            .unwrap();
        let mut joins = capture()
            .open_connected_join_requests(fresh.clone())
            .unwrap();
        let channel = request().channel;
        let third_exchange = if successor == MountedSuccessor::OfflineDelivery {
            recovered_row()
                .prepare_reconnect(
                    &selection,
                    &invite,
                    token,
                    std::net::Ipv4Addr::LOCALHOST.into(),
                    fresh.clone(),
                )
                .unwrap()
                .connect(&scheduler)
                .await
                .unwrap();
            let (discovery, _requests) = recovered_row()
                .open_member_discovery(&selection, &fresh)
                .unwrap();
            recovered_row()
                .refresh_discovery_card(&selection, &discovery, &fresh)
                .unwrap();
            let probe = recovered_row()
                .prepare_discovery_probe(
                    &selection,
                    &discovery,
                    invite.connected_peer_data(),
                    fresh.clone(),
                    &mut history_rng,
                )
                .unwrap();
            let mut provider = capture()
                .attach_founder_dependency_provider(channel, fresh.clone())
                .unwrap();
            let interrupt_join = async {
                let Some(TransportEvent::Request {
                    data, responder, ..
                }) = joins.next().await
                else {
                    panic!("the third vault's original JoinRequest");
                };
                let (cancel, signal) = tokio::sync::watch::channel(false);
                let interrupted = RequestCancellation::new(signal, None);
                crate::store::PreparedV2TextHost::<MeshService, ChaCha20Rng>::
                    after_governed_head_selection_for_test(Box::new(move || {
                        cancel.send_replace(true);
                    }));
                let packet = data.strip_prefix(&[catcoms_rt::CHAT_V2_JOIN_KIND]).unwrap();
                assert!(capture().accept_join_request(packet, &interrupted).is_err());
                assert!(interrupted.is_cancelled());
                assert!(row.lacks_installed_governing_head());
                drop(responder);
            };
            let (delivery, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                tokio::join!(third_exchange.receive(), interrupt_join)
            })
            .await
            .unwrap();
            assert!(delivery.is_err());
            let omit_discovery = async {
                let incoming = provider.next().await.expect("the original signed probe");
                let preparation = capture();
                // The original founder still owns this probe. Its full
                // proof would be Busy while this metadata permit is held.
                let held = preparation.work.as_ref().unwrap().metadata().unwrap();
                assert_eq!(
                    preparation.serve_founder_dependency_request(&provider, incoming),
                    Err(V2MemberSaveRefusal::Unavailable)
                );
                drop(held);
            };
            let ((), result) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                tokio::join!(biased; omit_discovery, probe.receive())
            })
            .await
            .unwrap();
            assert!(matches!(
                result,
                Err(catcoms_rt::TransportError::NoResponse)
            ));
            capture_third()
                .prepare_exchange(&invite_two, fresh.clone())
                .unwrap()
        } else {
            third_exchange
        };
        let serve = async {
            let Some(TransportEvent::Request {
                proto,
                data,
                responder,
                ..
            }) = joins.next().await
            else {
                panic!("the third vault's original JoinRequest");
            };
            capture()
                .serve_connected_join_request(proto, &data, responder, fresh.clone())
                .unwrap();
        };
        let (delivery, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(third_exchange.receive(), serve)
        })
        .await
        .unwrap();
        drop(joins);
        let delivery = delivery.unwrap();
        let (parent, expected) = catcoms_sync::V2JoinDeliveryData::decode(delivery.wire_for_test())
            .unwrap()
            .proof_data()
            .unwrap()
            .0;
        assert_eq!(parent, head);
        let mut delivery = Some(delivery);
        let mut third_inputs = Some((
            third_rng.clone(),
            Box::new(catcoms_rt::SystemClock) as Box<dyn catcoms_rt::Clock + Send>,
        ));
        let mut third_installation = third
            .capture_join_installation(&mut delivery, &mut third_inputs)
            .unwrap();
        let (third_head, third_own, third_epoch) = third_installation.install().unwrap();
        assert_eq!((third_head, third_epoch), (expected, 2));
        assert_ne!(third_own, own_add);
        drop(third_installation);
        let third_row = || third.capture_joined_selection(command(&third_vault, &third_budget));
        third_row()
            .register(
                &invite_two,
                third_token,
                "Third Room".into(),
                "Third Member".into(),
                &fresh,
                &mut third_rng,
            )
            .unwrap();
        let third_selection = third_row().select_registered(&fresh).unwrap();
        recovered_row()
            .prepare_reconnect(
                &selection,
                &invite,
                token,
                std::net::Ipv4Addr::LOCALHOST.into(),
                fresh.clone(),
            )
            .unwrap()
            .connect(&scheduler)
            .await
            .unwrap();
        let ingress = recovered_row()
            .prepare_member_ingress(&selection, channel, fresh.clone())
            .unwrap();
        let prior_topic = ingress.topic_for_test();
        let mut ingress = ingress.open().await.unwrap();
        let mut lane = capture()
            .open_connected_governing_requests(fresh.clone())
            .unwrap();
        if successor == MountedSuccessor::OfflineDelivery {
            use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
            let current = dir.path().join("chat-critical-namespaces.bin");
            let parked = dir.path().join("original-governing-inventory-for-test");
            let bytes = std::fs::read(&current).unwrap();
            let substitute = {
                let (current, parked) = (current.clone(), parked.clone());
                Box::new(move || {
                    std::fs::rename(&current, &parked).unwrap();
                    std::fs::write(&current, bytes).unwrap();
                })
            };
            let (attempt, reached) =
                MetadataWork::after_joined_inventory_read_for_test(substitute, || {
                    recovered_row().prepare_governing_exchange(&selection, fresh.clone())
                });
            assert!(
                reached,
                "the exact registered row prepared its governing exchange"
            );
            std::fs::remove_file(&current).unwrap();
            std::fs::rename(&parked, &current).unwrap();
            assert!(matches!(
                attempt,
                Err(crate::store::V2MemberSaveRefusal::Unavailable)
            ));
        }
        let exchange = recovered_row()
            .prepare_governing_exchange(&selection, fresh.clone())
            .unwrap();
        let serve = async {
            let Some(TransportEvent::Request {
                proto,
                data,
                responder,
                ..
            }) = lane.next().await
            else {
                panic!("the mounted founder must receive the exact governing request");
            };
            capture()
                .serve_connected_governing_request(proto, &data, responder, fresh.clone())
                .unwrap();
        };
        let (received, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(exchange.receive(), serve)
        })
        .await
        .unwrap();
        let mut received = received.unwrap();
        let (_retired, gone) = tokio::sync::watch::channel(true);
        assert_eq!(
            recovered_row().apply_governing_response(
                &selection,
                &received,
                &RequestCancellation::new(gone, None),
                &mut history_rng,
            ),
            Err(V2MemberSaveRefusal::Cancelled)
        );
        let header_path = || {
            std::fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| {
                    let name = path.file_name().unwrap().to_string_lossy();
                    name.starts_with("chat-critical-namespaces.joined-member-header.")
                        && name.ends_with(".2.first.bin")
                })
        };
        assert!(header_path().is_none());
        received.with_truncated_body_for_test(|damaged| {
            assert!(recovered_row()
                .apply_governing_response(&selection, damaged, &fresh, &mut history_rng)
                .is_err());
        });
        let covered_header =
            header_path().expect("a valid signed header is covered before its body");
        let original_header = std::fs::read(&covered_header).unwrap();
        assert_eq!(
            recovered_row().apply_governing_response(
                &selection,
                &received,
                &fresh,
                &mut history_rng
            ),
            Ok((expected, 2))
        );
        assert_eq!(std::fs::read(covered_header).unwrap(), original_header);
        assert!(recovered_row()
            .apply_governing_response(&selection, &received, &fresh, &mut history_rng)
            .is_err());
        drop(received);
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(4), ingress.next())
                .await
                .unwrap()
                .is_none()
        );
        let current_topic = recovered_row()
            .prepare_member_ingress(&selection, channel, fresh.clone())
            .unwrap()
            .topic_for_test();
        assert_ne!(current_topic, prior_topic);
        assert_eq!(
            current_topic,
            third_row()
                .prepare_member_ingress(&third_selection, channel, fresh.clone())
                .unwrap()
                .topic_for_test()
        );
        if matches!(
            successor,
            MountedSuccessor::OfflineDelivery | MountedSuccessor::FounderOwnOutbox
        ) {
            let (discovery, _requests) = recovered_row()
                .open_member_discovery(&selection, &fresh)
                .unwrap();
            recovered_row()
                .refresh_discovery_card(&selection, &discovery, &fresh)
                .unwrap();
            let probe = recovered_row()
                .prepare_discovery_probe(
                    &selection,
                    &discovery,
                    invite.connected_peer_data(),
                    fresh.clone(),
                    &mut history_rng,
                )
                .unwrap();
            let mut provider = capture()
                .attach_founder_dependency_provider(channel, fresh.clone())
                .unwrap();
            let serve = async {
                let incoming = provider
                    .next()
                    .await
                    .expect("a probe at the installed Head");
                capture()
                    .serve_founder_dependency_request(&provider, incoming)
                    .unwrap();
            };
            let ((), reply) = tokio::time::timeout(Duration::from_secs(8), async {
                tokio::join!(biased; serve, probe.receive())
            })
            .await
            .unwrap();
            recovered_row()
                .accept_discovery_reply(
                    &selection,
                    &discovery,
                    reply.unwrap(),
                    &fresh,
                    SystemClock.monotonic_ms(),
                )
                .unwrap();
            if successor == MountedSuccessor::FounderOwnOutbox {
                use catcoms_replication::chat::owner_facts::OwnerFactId;
                let anchor = &invite.binding().spec_data().anchor;
                Box::pin(founder_own_outbox::recover_edit_before_its_create(
                    founder_own_outbox::Context {
                        founder: &capture,
                        member: &recovered_row,
                        row: &selection,
                        channel,
                        founder_contact: (
                            invite.connected_peer_data(),
                            OwnerFactId::from_bytes(anchor.admission),
                        ),
                        provider: &provider,
                        caller: &fresh,
                        rng: &mut history_rng,
                    },
                ))
                .await;
                return;
            }
        }
        assert!(selection.same_original(&recovered_row().select_registered(&fresh).unwrap()));
        assert_eq!(
            selection.member_outbox_context_id_data(),
            original_member_outbox
        );
        assert_eq!(
            recovered_row()
                .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
                .unwrap(),
            saved
        );
        drop((lane, ingress));
        if matches!(
            successor,
            MountedSuccessor::Remove
                | MountedSuccessor::RemovedReview
                | MountedSuccessor::RemovedReviewRanges
                | MountedSuccessor::WarmReviewMutation
        ) {
            let mut removed_original_digests = Vec::with_capacity(2);
            let removed = Box::pin(async {
                use catcoms_replication::chat::owner_header::OwnerBodyId;
                let contact = recovered_row()
                    .sign_member_contact(&selection, &fresh)
                    .unwrap();
                third_row()
                    .prepare_member_contact(
                        &third_selection,
                        &contact,
                        std::net::Ipv4Addr::LOCALHOST.into(),
                        fresh.clone(),
                    )
                    .unwrap()
                    .connect(&third_scheduler)
                    .await
                    .unwrap();
                let late = if successor != MountedSuccessor::Remove {
                    use crate::store::{MemberSaveJobReport, MemberSaveNativeAdmission};
                    use catcoms_net::NativeChatMemberGossipEvent;
                    use catcoms_replication::chat::{ActionState, V2OrdinaryReceiveStatus};
                    let mut incoming = recovered_row()
                        .prepare_member_ingress(&selection, channel, fresh.clone())
                        .unwrap()
                        .open()
                        .await
                        .unwrap();
                    let mut ledger = recovered_row()
                        .prepare_member_ledger(&selection, channel, fresh.clone())
                        .unwrap();
                    let (parent, parent_admission) = review_reply_parent
                        .as_ref().expect("the survivor already selected the founder's ordinary post");
                    assert_eq!(
                        recovered_row().replay_saved_member_dependency(
                            &mut ledger, parent.id(), &fresh, &mut history_rng,
                        ).unwrap(),
                        Some(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
                    );
                    let dependency = [crate::store::V2MemberDependency {
                        action: parent, admission: *parent_admission,
                    }];
                    let mut selected = Vec::with_capacity(2);
                    for (token, text) in [
                        (0xc0, "Only the surviving member saw this post"),
                        (0xc1, "A separate post from the same removed member"),
                    ] {
                    let reply_to = (token == 0xc0).then_some(parent.id());
                    let message = catcoms_replication::chat::Body::Create { text: text.into(), reply_to };
                    let late_token = [token; 32];
                    let draft = || V2MemberSignRequest {
                        token: late_token, channel, body: &message,
                        parents: reply_to.as_slice(),
                        dependencies: if reply_to.is_some() { &dependency } else { &[] },
                    };
                    assert_eq!(
                        third_row().prepare_member_save(&third_selection, draft(), &fresh, &mut third_rng),
                        Ok(V2MemberSaveOutcome::Ready),
                    );
                    let mut prepared = Some(third_row()
                        .finish_member_admission(third_selection.clone(), late_token, &fresh)
                        .unwrap());
                    let save = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                        &mut prepared, &fresh, MemberSaveNativeAdmission::new((), fresh.clone()),
                    ).unwrap();
                    assert_eq!(save.run(), MemberSaveJobReport::SavedLocal);
                    let V2MemberSaveOutcome::Saved { action, .. } = third_row()
                        .prepare_member_save(&third_selection, draft(), &fresh, &mut third_rng).unwrap()
                    else {
                        panic!("the retiring member saved the original while it was still current");
                    };
                    let original_digest = blake3::hash(third_row().read_member_dependency(
                        &third_selection, channel, action, &fresh, &mut third_rng,
                    ).unwrap().unwrap().original_bytes());
                    removed_original_digests.push((action, original_digest));
                    tokio::time::timeout(std::time::Duration::from_secs(25), async {
                        let receipt = loop {
                            let prepared = third_row()
                                .prepare_member_publication(&third_selection, fresh.clone(), &mut third_rng)
                                .unwrap().unwrap();
                            match prepared.submit().await {
                                Ok(Some(receipt)) => break receipt,
                                Err(catcoms_sync::SyncError::Publication(catcoms_rt::PublishOnceError::NoPeers)) => {
                                    catcoms_rt::SystemClock.sleep(std::time::Duration::from_millis(20)).await;
                                }
                                unexpected => panic!("the exact signed packet must reach the surviving peer: {unexpected:?}"),
                            }
                        };
                        loop {
                            let Some(NativeChatMemberGossipEvent::Frame(frame)) = incoming.next().await else {
                                panic!("the survivor needs the actual signed packet");
                            };
                            let (original, status) = recovered_row().receive_member_frame(&mut ledger, &frame, &fresh)
                                .unwrap();
                            if selected.contains(&original.action_id_data()) {
                                continue;
                            }
                            assert_eq!(original.action_id_data(), action);
                            assert_eq!(original.original_digest_for_test(), original_digest);
                            assert_eq!(status, V2OrdinaryReceiveStatus::Retained(ActionState::Valid));
                            assert!(recovered_row().archive_received_member(&ledger, &original, &fresh, &mut history_rng)
                                .unwrap().is_some());
                            break;
                        }
                        third_row().checkpoint_member_publication(&mut Some(receipt), &fresh, &mut third_rng)
                            .unwrap();
                    }).await.expect("the holder selects a post the founder did not receive");
                    selected.push(action);
                    }
                    Some(<[ActionId; 2]>::try_from(selected).unwrap())
                } else {
                    None
                };
                let target = OwnerBodyId::from_bytes(*third_own.as_bytes());
                let old_founder = OwnerBodyId::from_bytes(anchor.admission);
                let roster = capture().governed_roster(&fresh).unwrap();
                assert!(roster.can_remove());
                assert_eq!(roster.members().len(), 3);
                assert!(roster
                    .members()
                    .iter()
                    .any(|member| member.admission == old_founder && member.founder && member.you));
                assert!(roster
                    .members()
                    .iter()
                    .any(|member| member.admission == target && !member.founder && !member.you));
                // Voice pairs carry the real selected tip and epoch, not merely
                // some value on which both sides happen to agree.
                let survivor = OwnerBodyId::from_bytes(*own_add.as_bytes());
                let device = |admission| {
                    roster
                        .members()
                        .iter()
                        .find(|member| member.admission == admission)
                        .unwrap()
                        .device_id()
                };
                let (target_device, survivor_device) = (device(target), device(survivor));
                let founder_device = device(old_founder);
                for (peer, admission) in [(target_device, target), (survivor_device, survivor)] {
                    let pair = roster.voice_pair(peer, admission).unwrap();
                    let (_, header, epoch) = pair.selection();
                    assert_eq!((header, epoch), (third_head, third_epoch));
                }
                let kept_pair = roster.voice_pair(target_device, target).unwrap();
                drop(roster);
                assert!(capture()
                    .remove_governed_admission(old_founder, &fresh)
                    .is_err());
                let mut pressured_entry = None;
                if successor == MountedSuccessor::Remove {
                    use crate::store::persistence::v2_text::PreparedGovernedRemoveFence;
                    use catcoms_storage::kept::session_id;

                    let head = only_named(founder_dir.path(), "text.add.response.v2")
                        .with_file_name("head.bin");
                    let head_bytes = std::fs::read(&head).unwrap();
                    let head_file = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
                    let (result, reached) =
                        PreparedGovernedRemoveFence::with_exhausted_output_pool_for_test(|| {
                            capture().remove_governed_admission(target, &fresh)
                        });
                    assert!(reached, "the real SDK outcome reached its output quote");
                    assert_eq!(result, Err(V2MemberSaveRefusal::Busy));
                    assert_eq!(std::fs::read(&head).unwrap(), head_bytes);
                    assert_eq!(session_id(&std::fs::File::open(&head).unwrap()).unwrap(), head_file);
                    // The old Head still lists the departing member, so the rows
                    // remain, but no call may form until the Remove finishes.
                    let unfinished = capture().governed_roster(&fresh).unwrap();
                    assert_eq!(unfinished.members().len(), 3);
                    assert!(unfinished.voice_pair(target_device, target).is_none());
                    assert!(unfinished.voice_pair(survivor_device, survivor).is_none());
                    drop(unfinished);
                    // A pair kept from before still names the selected tip and
                    // epoch. Only asking a new roster reveals the Remove.
                    let kept = kept_pair.selection();
                    assert_eq!((kept.1, kept.2), (third_head, third_epoch));
                    let entry = std::fs::read_dir(head.parent().unwrap())
                        .unwrap()
                        .map(|item| item.unwrap().path())
                        .find(|path| {
                            path.file_name()
                                .and_then(|name| name.to_str())
                                .is_some_and(|name| name.starts_with("text.remove.sdk-entry.v1.next."))
                        })
                        .expect("the one original SDK Entry was already covered");
                    let suffix = entry.file_name().unwrap().to_str().unwrap()
                        .strip_prefix("text.remove.sdk-entry.v1.next.").unwrap();
                    for role in ["header-attempt", "output-pair", "head-stage"] {
                        assert!(!entry.with_file_name(format!("text.remove.{role}.v1.next.{suffix}"))
                            .try_exists().unwrap());
                    }
                    pressured_entry = Some((
                        std::fs::read(&entry).unwrap(),
                        session_id(&std::fs::File::open(&entry).unwrap()).unwrap(),
                        entry,
                    ));

                    let replaced = std::rc::Rc::new(std::cell::RefCell::new(None));
                    let observed = replaced.clone();
                    PreparedGovernedRemoveFence::before_selection_for_test(Box::new(move |stage| {
                        let head = stage.with_file_name("head.bin");
                        let original_head = std::fs::read(&head).unwrap();
                        let original_id = session_id(&std::fs::File::open(&head).unwrap()).unwrap();
                        let bytes = std::fs::read(stage).unwrap();
                        let parked = stage.with_extension("held-before-remove-selection");
                        std::fs::rename(stage, &parked).unwrap();
                        std::fs::write(stage, &bytes).unwrap();
                        observed.replace(Some((head, original_head, original_id, stage.to_owned(), parked, bytes)));
                    }));
                    assert!(capture().remove_governed_admission(target, &fresh).is_err());
                    let (head, original_head, original_id, stage, parked, staged) =
                        replaced.take().expect("the real warm Remove reached final selection");
                    assert_eq!(std::fs::read(&head).unwrap(), original_head);
                    assert_eq!(session_id(&std::fs::File::open(&head).unwrap()).unwrap(), original_id);
                    assert_eq!(std::fs::read(&stage).unwrap(), staged);
                    assert_eq!(std::fs::read(&parked).unwrap(), staged);
                    std::fs::remove_file(&stage).unwrap();
                    std::fs::rename(parked, stage).unwrap();
                }
                let (cancel, signal) = tokio::sync::watch::channel(false);
                let interrupted = RequestCancellation::new(signal, None);
                crate::store::PreparedV2TextHost::<
                    catcoms_net::MeshService,
                    rand_chacha::ChaCha20Rng,
                >::after_governed_head_selection_for_test(Box::new(move || {
                    cancel.send_replace(true);
                }));
                assert_eq!(
                    capture().remove_governed_admission(target, &interrupted),
                    Err(V2MemberSaveRefusal::Cancelled)
                );
                assert!(interrupted.is_cancelled());
                let (removed_head, removed_epoch) =
                    capture().remove_governed_admission(target, &fresh).unwrap();
                if let Some((original, identity, entry)) = pressured_entry {
                    assert_eq!(std::fs::read(&entry).unwrap(), original);
                    assert_eq!(
                        catcoms_storage::kept::session_id(&std::fs::File::open(&entry).unwrap()).unwrap(),
                        identity
                    );
                }
                assert_ne!(removed_head, third_head);
                assert_eq!(removed_epoch, 3);
                let roster = capture().governed_roster(&fresh).unwrap();
                assert_eq!(roster.members().len(), 2);
                assert!(roster
                    .members()
                    .iter()
                    .all(|member| member.admission != target));
                assert!(roster.voice_pair(target_device, target).is_none());
                let surviving_pair = roster.voice_pair(survivor_device, survivor).unwrap();
                let selected = surviving_pair.selection();
                assert_eq!((selected.1, selected.2), (removed_head, removed_epoch));
                drop(roster);
                assert_eq!(
                    capture().remove_governed_admission(target, &fresh),
                    Ok((removed_head, removed_epoch))
                );
                let mut lane = capture()
                    .open_connected_governing_requests(fresh.clone())
                    .unwrap();
                {
                    let exchange = recovered_row()
                        .prepare_governing_exchange(&selection, fresh.clone())
                        .unwrap();
                    let retiring_contact = third_row().sign_member_contact(&third_selection, &fresh).unwrap();
                    recovered_row().prepare_member_contact(
                        &selection, &retiring_contact, std::net::Ipv4Addr::LOCALHOST.into(), fresh.clone(),
                    ).unwrap().connect(&scheduler).await.unwrap();
                    let serve = async {
                        let Some(TransportEvent::Request {
                            proto,
                            data,
                            responder,
                            ..
                        }) = lane.next().await
                        else {
                            panic!("the original mounted founder receives each Remove query");
                        };
                        capture()
                            .serve_connected_governing_request(
                                proto,
                                &data,
                                responder,
                                fresh.clone(),
                            )
                            .unwrap();
                    };
                    let (receipt, ()) =
                        tokio::time::timeout(std::time::Duration::from_secs(8), async {
                            tokio::join!(exchange.receive(), serve)
                        })
                        .await
                        .unwrap();
                    let receipt = receipt.unwrap();
                    let result = recovered_row().apply_governing_response(
                        &selection,
                        &receipt,
                        &fresh,
                        &mut history_rng,
                    );
                    assert_eq!(result, Ok((removed_head, removed_epoch)));
                }
                drop(lane);
                if let (Some(ui), Some(actions)) = (warm_ui.as_ref(), late.as_ref()) {
                    let prepare = || owner.capture_member(
                        &row, ui.command(&founder, &founder_budget), owner.policy.prepare_member().unwrap(),
                    );
                    Box::pin(warm_review_mutation::prove_original_warm_hold(
                        &prepare,
                        &recovered_row,
                        (&selection, &invite, token),
                        (channel, third_own, actions),
                        &fresh,
                    ))
                    .await;
                    warm_review_mutation::prove_warm_selection_across_lock(
                        prepare,
                        (ui, &founder, founder_dir.path()),
                        (channel, actions[0], (removed_head, removed_epoch)),
                        &fresh,
                    );
                }
                let mut retirement = owner.prepare_retirement().unwrap();
                tokio::time::timeout(std::time::Duration::from_secs(8), async {
                    while retirement.try_retire().unwrap()
                        == crate::store::NativeTextSourceRetirementStatus::Pending
                    {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("the founder's original governing TCP actor drained before the relay");
                drop(retirement);
                if warm_ui.is_some() {
                    return None;
                }
                tokio::time::timeout(std::time::Duration::from_secs(5), async {
                    loop {
                        if matches!(recovered_row().prepare_governing_exchange(&selection, fresh.clone()),
                            Err(V2MemberSaveRefusal::Unavailable)) {
                            break;
                        }
                        tokio::task::yield_now().await;
                    }
                }).await.expect("the removed admission cannot receive a newer epoch's proof over its still-connected peer route");
                let mut relay = recovered_row()
                    .attach_governing_provider(&selection, fresh.clone())
                    .unwrap();
                let survivor_peer = recovered_row().inspect_registration(&invite, token, &fresh)
                    .unwrap().unwrap().transport_data().0;
                let relay_exchange = || (0..2).find_map(|_| {
                    let attempt = third_row().prepare_governing_exchange(&third_selection, fresh.clone()).unwrap();
                    (attempt.connected_peer_for_test() == survivor_peer).then_some(attempt)
                }).expect("the old-epoch member has the approved original survivor route");
                let wrong = relay_exchange();
                let refuse = async {
                    let request = relay
                        .next()
                        .await
                        .expect("the survivor receives the bounded wrong proof");
                    assert!(recovered_row()
                        .serve_member_governing_request(&selection, request, fresh.clone())
                        .is_err());
                };
                let (nonreply, ()) = tokio::time::timeout(
                    catcoms_rt::REQUEST_TIMEOUT + std::time::Duration::from_secs(2),
                    async { tokio::join!(wrong.send_wrong_proof_for_test(), refuse) },
                )
                .await
                .unwrap();
                assert!(nonreply.is_err());
                let exchange = relay_exchange();
                let serve = async {
                    let request = relay
                        .next()
                        .await
                        .expect("the survivor receives the exact old-epoch query");
                    recovered_row()
                        .serve_member_governing_request(&selection, request, fresh.clone())
                        .unwrap();
                };
                let (relayed, ()) =
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        tokio::join!(exchange.receive(), serve)
                    })
                    .await
                    .unwrap();
                assert_eq!(
                    third_row().apply_governing_response(
                        &third_selection,
                        &relayed.unwrap(),
                        &fresh,
                        &mut third_rng,
                    ),
                    Ok((removed_head, removed_epoch))
                );
                assert!(selection.is_current_cached());
                assert!(!third_selection.is_current_cached());
                let survivor_roster = recovered_row().governed_roster(&selection, &fresh).unwrap();
                assert!(!survivor_roster.can_remove());
                assert_eq!(survivor_roster.members().len(), 2);
                assert!(survivor_roster.members().iter().any(|member| member.you
                    && member.admission.as_bytes() == own_add.as_bytes()
                    && !member.founder));
                // The joined side reaches the same pair from its own new tip.
                assert!(survivor_roster.voice_pair(target_device, target).is_none());
                assert_eq!(
                    survivor_roster.voice_pair(founder_device, old_founder),
                    Some(surviving_pair)
                );
                drop(survivor_roster);
                assert!(third_row()
                    .governed_roster(&third_selection, &fresh)
                    .is_err());
                assert!(third_row()
                    .prepare_member_ingress(&third_selection, channel, fresh.clone())
                    .is_err());
                assert!(third_row().select_registered(&fresh).is_err());
                let installed_topic = recovered_row()
                    .prepare_member_ingress(&selection, channel, fresh.clone())
                    .unwrap()
                    .topic_for_test();
                assert_ne!(installed_topic, current_topic);
                assert_eq!(
                    recovered_row()
                        .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
                        .unwrap(),
                    saved
                );
                let original_eviction = std::fs::read_dir(third_dir.path())
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
                    .find(|path| {
                        let name = path.file_name().unwrap().to_string_lossy();
                        name.starts_with("chat-critical-namespaces.joined-member-add.")
                            && name.ends_with(".3.bin")
                    })
                    .expect("the third original's immutable terminal continuation");
                let covered = std::fs::read(&original_eviction).unwrap();
                Some((removed_head, removed_epoch, original_eviction, covered, late))
            })
            .await;
            let Some((removed_head, removed_epoch, original_eviction, covered, late)) = removed
            else {
                return;
            };
            drop(third_selection);
            Box::pin(async move {
                let recovered_row =
                    || mounted_sources.capture_joined_selection(command(&mounted_vault, &budget));
                let mut retirement = third.prepare_retirement().unwrap();
                tokio::time::timeout(std::time::Duration::from_secs(8), async {
                    while retirement.try_retire().unwrap()
                        == crate::store::NativeTextSourceRetirementStatus::Pending
                    {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("the evicted original's TCP actor drained");
                drop((retirement, third, third_vault));
                let cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                    third_dir.path(),
                    SECRET,
                    &mut third_rng,
                    current_policy(),
                )
                .unwrap();
                assert_eq!(
                    cold.recovered_join_outcome_data().unwrap(),
                    Some((third_head, third_epoch))
                );
                if late.is_some() {
                    // This evicted peer has never mounted the optional review receiver.
                    // A clean, exact ID9 Stage must take precedence when it restarts.
                    let current = third_dir.path().join("chat-critical-namespaces.bin");
                    let stage = third_dir.path().join("chat-critical-namespaces.rejoin.stage");
                    let review_marker =
                        third_dir.path().join("chat-critical-namespaces.review-receiver.marker");
                    let before = std::fs::read(&current).unwrap();
                    assert!(!stage.exists() && !review_marker.exists());
                    let open_retired = |storage: crate::store::NativeTextJoinedStorage| {
                        let recovery = storage.into_native_startup_membership(
                            ((Arc::new(AtomicU64::new(7)), Arc::new(AtomicU64::new(0)),
                              Arc::new(AtomicBool::new(false))), None),
                            budget.clone(), &policy(), &fresh,
                            (third_rng.clone(), Box::new(SystemClock)),
                            (third_rng.clone(), Box::new(SystemClock)),
                        ).unwrap();
                        let crate::store::NativeTextJoinedRecovery::Removed(retired) = recovery else {
                            panic!("the old joined peer must remain retired");
                        };
                        retired
                    };
                    let mut working_rng = third_rng.clone();
                    let mut retired = open_retired(cold);
                    assert!(retired.stage_rejoin_catalog(&mut working_rng).unwrap());
                    let staged = std::fs::read(&stage).unwrap();
                    assert_ne!(staged, before);
                    assert_eq!(std::fs::read(&current).unwrap(), before);
                    drop(retired);
                    let cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        third_dir.path(), SECRET, &mut working_rng, current_policy(),
                    ).unwrap();
                    let mut retry = working_rng.clone();
                    assert!(!cold.select_review_storage_before_joined_startup(&mut retry).unwrap());
                    assert_eq!(std::fs::read(&current).unwrap(), before);
                    assert_eq!(std::fs::read(&stage).unwrap(), staged);
                    assert!(!review_marker.exists());
                    let mut retired = open_retired(cold);
                    assert!(retired.stage_rejoin_catalog(&mut retry).unwrap());
                    assert_eq!(std::fs::read(&stage).unwrap(), staged);
                    assert!(retired.select_rejoin_catalog(&mut retry).unwrap());
                    assert_eq!(std::fs::read(&current).unwrap(), staged);
                    assert!(!stage.exists() && !review_marker.exists());
                    assert_eq!(
                        rand_core::RngCore::next_u64(&mut retry),
                        rand_core::RngCore::next_u64(&mut working_rng),
                        "deferral and exact staged retry draw no randomness"
                    );
                } else {
                    let started = cold.bind_recovered_native_runtime(
                        third_rng,
                        Box::new(catcoms_rt::SystemClock),
                        &fresh,
                    );
                    if let Ok(mut old) = started {
                        assert!(old.complete_recovery(&fresh).is_err());
                    }
                }
                assert_eq!(std::fs::read(original_eviction).unwrap(), covered);
                // Drain the previous listener before trying to reconnect the
                // survivor to another actor with the same transport identity.
                if late.is_some() {
                    let mut retirement = owner.prepare_retirement().unwrap();
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        while retirement.try_retire().unwrap()
                            == crate::store::NativeTextSourceRetirementStatus::Pending
                        {
                            tokio::task::yield_now().await;
                        }
                    })
                    .await
                    .expect("the founder's previous TCP actor drained");
                }
                drop((row, owner, founder));
                let mut cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                    founder_dir.path(),
                    SECRET,
                    &mut history_rng,
                    current_policy(),
                )
                .unwrap();
                if late.is_some() {
                    assert!(cold.select_review_storage_before_founder_startup(&mut history_rng).unwrap());
                    drop(cold);
                    cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap();
                    assert!(cold.select_review_storage_before_founder_startup(&mut history_rng).unwrap());
                    drop(cold);
                    cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap();
                    assert!(!cold.select_review_storage_before_founder_startup(&mut history_rng).unwrap());
                }
                let mut cold = cold
                    .prepare_recovered_founder()
                    .map_err(|(_, error)| error)
                    .unwrap();
                assert_eq!(
                    cold.restore_first_add(&fresh).unwrap(),
                    (removed_head, removed_epoch)
                );
                let roster = cold.governed_roster(&fresh).unwrap();
                assert!(!roster.can_remove());
                assert_eq!(roster.members().len(), 2);
                assert!(roster
                    .members()
                    .iter()
                    .any(|member| member.founder && member.you));
                let (_cancel, signal) = tokio::sync::watch::channel(true);
                let closed = RequestCancellation::new(signal, None);
                assert!(cold.governed_roster(&closed).is_err());
                if let Some([action, other_action]) = late {
                    use catcoms_sync::owner_v2::V2RemovedReviewQuery;
                    use crate::store::NativeTextFounderReviewResult;
                    cold.require_review_anchor_for_test((third_head, third_epoch), &fresh).unwrap();
                    assert!(cold.require_review_anchor_for_test(
                        (third_head, removed_epoch), &fresh,
                    ).is_err());
                    assert!(cold.require_review_anchor_for_test(
                        (catcoms_replication::chat::owner_header::OwnerHeaderId::from_bytes([0xea; 32]), third_epoch),
                        &fresh,
                    ).is_err());
                    cold.bind_original_tcp(&fresh).unwrap();
                    let contact = recovered_row().sign_member_contact(&selection, &fresh).unwrap();
                    let decoded = catcoms_sync::V2MemberContactData::decode(&contact).unwrap();
                    let holder = catcoms_rt::PeerId::new(*blake3::hash(decoded.address_data().0).as_bytes());
                    assert!(cold.start_removed_review(channel, third_own, contact, &fresh).is_err());
                    recovered_row().prepare_reconnect(
                        &selection, &invite, token, std::net::Ipv4Addr::LOCALHOST.into(), fresh.clone(),
                    ).unwrap().connect(&scheduler).await.unwrap();
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        while !cold.connections_for_test().unwrap().iter().any(|route| route.peer == holder) {
                            tokio::task::yield_now().await;
                        }
                    }).await.expect("the reopened founder sees the original survivor's authenticated TCP connection");
                    let range_probe = (successor == MountedSuccessor::RemovedReviewRanges).then(
                        crate::store::persistence::governance_layout::joined::shared_history::observe_removed_review_scans_for_test,
                    );
                    assert!(recovered_row().maintain_archive_relay_catalogue(&selection, channel, &fresh).unwrap());
                    if let Some(probe) = &range_probe { assert_eq!(probe.counts(), (0, 0, 0, 0)); }
                    let mut provider = recovered_row().attach_dependency_provider(&selection, fresh.clone()).unwrap();
                    let sweep = cold.start_removed_review(channel, third_own, contact, &fresh).unwrap();
                    let mut turn = async |query| {
                        let exchange = cold.prepare_removed_review(sweep.clone(), query, &fresh, &mut history_rng)
                            .unwrap();
                        let serve = async {
                            let request = provider.next().await.expect("the actual survivor receives the request");
                            recovered_row().serve_dependency_request(&selection, channel, request, fresh.clone(), &mut rand_chacha::ChaCha20Rng::seed_from_u64(0x8281))
                                .unwrap();
                        };
                        let (reply, ()) = tokio::time::timeout(
                            std::time::Duration::from_secs(15),
                            async { tokio::join!(exchange.request(), serve) },
                        ).await.unwrap();
                        cold.receive_removed_review(&reply.unwrap(), &fresh, &mut history_rng).unwrap()
                    };
                    let NativeTextFounderReviewResult::Page(page) = turn(V2RemovedReviewQuery::Page(None)).await
                    else { panic!("the approved survivor must provide its review page"); };
                    let (actions, offer, next) = page.current_data().unwrap();
                    assert_eq!(actions.len(), 2);
                    assert!(actions.contains(&action) && actions.contains(&other_action));
                    assert!(next.is_none());
                    if let Some(probe) = &range_probe { assert_eq!(probe.counts(), (1, 2, 2, 0)); }
                    let query = V2RemovedReviewQuery::Original { offer, action };
                    assert!(matches!(turn(query).await, NativeTextFounderReviewResult::Held(held) if held == action));
                    assert!(sweep.count_result_once(action).unwrap());
                    assert!(matches!(turn(query).await, NativeTextFounderReviewResult::Held(held) if held == action));
                    assert!(!sweep.count_result_once(action).unwrap());
                    let other = V2RemovedReviewQuery::Original { offer, action: other_action };
                    assert!(matches!(turn(other).await, NativeTextFounderReviewResult::Held(held) if held == other_action));
                    assert!(sweep.count_result_once(other_action).unwrap());
                    if let Some(probe) = &range_probe { assert_eq!(probe.counts(), (1, 2, 2, 0)); }
                    assert!(cold.archived_message_projection(channel, action, &fresh, &mut history_rng).unwrap().is_none());
                    drop((sweep, provider));
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        while !cold.try_retire().unwrap() {
                            tokio::task::yield_now().await;
                        }
                    }).await.expect("the founder retires the original TCP actor before reopening the audit");
                    drop(cold);
                    cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    let audit = cold.selected_held_review_window(channel, None, 3, &fresh).unwrap();
                    assert!(audit.continuation().is_none());
                    let (case, other_case) = audit.with_records(|records, unavailable| {
                        assert_eq!(unavailable, 0);
                        let records = records.unwrap();
                        assert_eq!(records.len(), 2);
                        for record in records.iter() {
                            let expected = removed_original_digests.iter()
                                .find(|(action, _)| *action == record.signed.id()).unwrap().1;
                            assert_eq!(blake3::hash(&record.signed.encode()), expected,
                                "cold held custody preserves the sender's full signed envelope");
                        }
                        assert!(records.iter().all(|record| {
                            record.decision == crate::store::NativeTextHeldReviewDecision::Undecided
                        }));
                        let record = records.iter().find(|record| record.signed.id() == action).unwrap();
                        assert_eq!(record.signed.id(), action);
                        assert_eq!(record.admission, third_own);
                        assert_eq!(record.removal, (removed_head, removed_epoch));
                        let original_parent = review_reply_parent.as_ref().unwrap().0.id();
                        assert!(matches!(
                            &record.signed.spec().body,
                            Body::Create { text, reply_to: Some(parent) }
                                if text == "Only the surviving member saw this post"
                                && *parent == original_parent
                        ));
                        let coordinates = |record: &crate::store::NativeTextHeldCase| crate::store::persistence::v2_review_hold::HeldCase {
                            id: record.case,
                            action: record.signed.id(),
                            original: record.original,
                            removal: record.removal,
                        };
                        let other = records.iter().find(|record| record.signed.id() == other_action).unwrap();
                        (coordinates(record), coordinates(other))
                    }).unwrap();
                    drop(audit);
                    if successor == MountedSuccessor::RemovedReviewRanges {
                        // This case ends at the withheld receipt. RangesV2 is
                        // not composed with the later ID12 approval receiver.
                        // All real Source/TCP workers still drain before the
                        // paid owners and their temporary vaults are dropped.
                        let mut retiring = mounted_sources.prepare_retirement().unwrap();
                        tokio::time::timeout(std::time::Duration::from_secs(8), async {
                            while retiring.try_retire().unwrap()
                                == crate::store::NativeTextSourceRetirementStatus::Pending {
                                tokio::task::yield_now().await;
                            }
                        }).await.expect("the indexed holder's original actor drains after review serving");
                        drop((retiring, selection, mounted_sources, mounted_vault));
                        tokio::time::timeout(std::time::Duration::from_secs(8), async {
                            while !cold.try_retire().unwrap() { tokio::task::yield_now().await; }
                        }).await.expect("the read-only founder audit releases its original runtime");
                        drop(cold);
                        return;
                    }
                    // Replace the exact original ID10 marker after the ID11
                    // read has verified both case statuses. Only the same
                    // guarded hold files may produce the audit's plaintext.
                    let marker = founder_dir.path().join(
                        crate::store::persistence::governance_layout::joined::review_hold::MARKER_NAME,
                    );
                    assert!(warm_review_authority::replace_file_after_review_status(&marker, || {
                        cold.selected_held_review_window(channel, None, 3, &fresh)
                    }).is_err());
                    assert!(cold.selected_held_review_window(channel, None, 3, &fresh).is_ok());
                    let directory = std::fs::read_dir(founder_dir.path().join("chat-v2-removed-holds"))
                        .unwrap().next().unwrap().unwrap().path();
                    let original = std::fs::read_dir(&directory)
                        .unwrap()
                        .map(|entry| entry.unwrap().path())
                        .find(|path| path.extension().is_some_and(|ext| ext == "held"))
                        .unwrap();
                    let filtered = warm_review_authority::replace_file_after_review_status(&original, || {
                        cold.selected_held_review_window(channel, None, 3, &fresh)
                    }).unwrap();
                    filtered.with_records(|records, unavailable| {
                        assert_eq!(unavailable, 1);
                        let records = records.unwrap();
                        assert_eq!(records.len(), 1);
                        assert_eq!(records[0].decision, crate::store::NativeTextHeldReviewDecision::Unavailable);
                    }).unwrap();
                    drop(filtered);
                    let parked = directory.with_extension("parked");
                    std::fs::rename(&directory, &parked).unwrap();
                    std::fs::create_dir(&directory).unwrap();
                    assert!(cold.selected_held_review_window(channel, None, 2, &fresh).is_err());
                    std::fs::remove_dir(&directory).unwrap();
                    std::fs::rename(&parked, &directory).unwrap();
                    use crate::store::NativeTextInitialReviewRequest;
                    use crate::store::persistence::governance_layout::joined::review_decision::{
                        with_review_control_fault, ReviewControlFault,
                    };
                    use catcoms_replication::chat::owner_bodies::{ExactReviewOriginal, ReviewDecision};
                    let survivor = &recovered_row;
                    let mount = |cold: crate::store::NativeTextColdFounderSource| {
                        let authorized = Arc::new(AtomicU64::new(0));
                        // The genuine MLS KeyPackage uses the system
                        // interval. The tiny logical fixture clock would
                        // reject it before the Add reaches the journal.
                        let inputs = NativeTextCreationInputs::new(
                            rand_chacha::ChaCha20Rng::seed_from_u64(seed + 4),
                            rand_chacha::ChaCha20Rng::seed_from_u64(seed + 5),
                            Box::new(SystemClock),
                        );
                        let (vault, sources, recovered_row, authentication) = cold
                            .into_recovered_native_sources(
                                (Arc::new(AtomicU64::new(7)), authorized.clone(), Arc::new(AtomicBool::new(false))),
                                founder_budget.clone(), &policy(), SECRET, inputs, &fresh,
                            ).unwrap();
                        assert!(authentication.is_for_original_vault(&vault));
                        authorized.store(7, std::sync::atomic::Ordering::SeqCst);
                        (vault, sources, recovered_row)
                    };
                    let (vault, sources, recovered_row) = mount(cold);
                    let exact_request = |intent, decision| NativeTextInitialReviewRequest::new(
                        channel,
                        (case.id, action, ExactReviewOriginal {
                            digest: case.original,
                            remove_header: case.removal.0,
                            remove_epoch: case.removal.1,
                        }),
                        intent,
                        decision,
                    );
                    let review_request = |decision| exact_request([0xb1; 16], decision);
                    let prepare = || sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    );
                    let review = |decision| prepare().cover_initial_founder_review(review_request(decision), &fresh);
                    let journal = founder_dir.path().join("chat-v2-review-decisions");
                    let raw_path = journal.join("key.raw");
                    for cut in [ReviewControlFault::BeforeAttempt, ReviewControlFault::BeforeIntentFileSync] {
                        let (stopped, cut_used) = with_review_control_fault(
                            cut, || review(ReviewDecision::Reject),
                        );
                        assert!(stopped.is_err() && cut_used);
                        assert!(journal.join("intent.pending").is_file());
                        assert!(!journal.join("key.attempt").exists());
                        assert!(!raw_path.exists());
                    }
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey, || review(ReviewDecision::Reject),
                    );
                    assert!(stopped.is_err() && cut_used);
                    assert!(journal.join("key.attempt").is_file());
                    assert!(!raw_path.exists());
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::ShortRawWrite, || review(ReviewDecision::Reject),
                    );
                    assert!(stopped.is_err() && cut_used);
                    let partial = std::fs::read(&raw_path).unwrap();
                    let (selected, entered_again) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey, || review(ReviewDecision::Reject),
                    );
                    assert!(!entered_again, "the retained exact Raw must not sign again");
                    let selected = selected.unwrap();
                    assert_eq!(selected.position_data().sequence, 1);
                    assert_eq!(selected.case_step_data().unwrap().choice_data(), ReviewDecision::Reject);
                    assert_eq!(selected.position_data().membership_header, removed_head);
                    assert_eq!(selected.position_data().membership_epoch, removed_epoch);
                    let raw = std::fs::read(&raw_path).unwrap();
                    assert!(raw.starts_with(&partial) && partial.len() < raw.len());
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::BeforeRawFileSync, || review(ReviewDecision::Reject),
                    );
                    assert!(stopped.is_err() && cut_used);
                    assert_eq!(review(ReviewDecision::Reject).unwrap(), selected);
                    assert!(review(ReviewDecision::Approve).is_err());
                    assert_eq!(std::fs::read(&raw_path).unwrap(), raw);

                    // Advance the same private MLS and selected governance
                    // while the covered review still names the old epoch.
                    let invitation = prepare().finish().unwrap().save_invite([0xb2; 32], 60_000, &fresh).unwrap();
                    let packet = crate::store::NativeTextInvitePacketData::decode(invitation.packet_bytes_data()).unwrap();
                    let fourth = Box::pin(review_projection::LaterReceiver::join(
                        prepare,
                        &packet,
                        invitation.expires_at_ms() - 1,
                        &fresh,
                        seed + 6,
                    )).await;
                    let retire = async |vault, sources: Owner, recovered_row| {
                        let mut retiring = sources.prepare_retirement().unwrap();
                        tokio::time::timeout(std::time::Duration::from_secs(8), async {
                            while retiring.try_retire().unwrap()
                                == crate::store::NativeTextSourceRetirementStatus::Pending
                            {
                                tokio::task::yield_now().await;
                            }
                        }).await.expect("the native founder releases the original journal and actor");
                        drop((retiring, recovered_row, sources, vault));
                    };
                    retire(vault, sources, recovered_row).await;
                    let mut later = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    assert_eq!(later.restore_first_add(&fresh).unwrap().1, removed_epoch + 1);
                    let (vault, sources, recovered_row) = mount(later);
                    let (recovered, entered_again) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey,
                        || sources.capture_member(
                            &recovered_row,
                            command(&vault, &founder_budget),
                            sources.policy.prepare_member().unwrap(),
                        ).cover_initial_founder_review(review_request(ReviewDecision::Reject), &fresh),
                    );
                    assert!(!entered_again, "cold historical Raw cannot enter the signer");
                    assert_eq!(recovered.unwrap(), selected);
                    assert_eq!(std::fs::read(&raw_path).unwrap(), raw);
                    let select = || sources.capture_member(
                        &recovered_row,
                        command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).select_initial_founder_review(review_request(ReviewDecision::Reject), &fresh);
                    let head = journal.join("head.current");
                    let empty_head = std::fs::read(&head).unwrap();
                    let pending = journal.join("selection.pending");
                    let scratch = journal.join("selection.scratch");
                    let record = journal.join("records").join("0000000000000001.record");
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::ShortSelectionScratch, select,
                    );
                    assert!(stopped.is_err() && cut_used);
                    assert!(scratch.is_file());
                    assert_eq!(std::fs::read(&head).unwrap(), empty_head);
                    assert!(!pending.exists() && !record.exists());
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::AfterSelectionWal, select,
                    );
                    assert!(stopped.is_err() && cut_used);
                    assert!(!scratch.exists() && pending.is_file());
                    assert_eq!(std::fs::read(&head).unwrap(), empty_head);
                    assert!(!record.exists());
                    let sealed_wal = std::fs::read(&pending).unwrap();
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::AfterSelectionHeadRename, select,
                    );
                    assert!(stopped.is_err() && cut_used);
                    let sealed_head = std::fs::read(&head).unwrap();
                    let sealed_record = std::fs::read(&record).unwrap();
                    let mut pages = std::fs::read_dir(record.parent().unwrap())
                        .unwrap()
                        .map(|entry| entry.unwrap().path())
                        .filter(|path| path.extension().is_some_and(|ext| ext == "page"))
                        .map(|path| (std::fs::read(&path).unwrap(), path))
                        .collect::<Vec<_>>();
                    assert_eq!(pages.len(), 2, "both point roots precede the selected head");
                    assert_eq!(std::fs::read(&pending).unwrap(), sealed_wal);
                    retire(vault, sources, recovered_row).await;
                    let settled = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    let (vault, sources, recovered_row) = mount(settled);
                    let (stopped, cut_used) = with_review_control_fault(
                        ReviewControlFault::AfterRetiringRaw,
                        || sources.capture_member(
                            &recovered_row, command(&vault, &founder_budget),
                            sources.policy.prepare_member().unwrap(),
                        ).select_initial_founder_review(review_request(ReviewDecision::Reject), &fresh),
                    );
                    assert!(stopped.is_err() && cut_used);
                    assert!(!raw_path.exists());
                    assert_eq!(std::fs::read(&pending).unwrap(), sealed_wal);
                    retire(vault, sources, recovered_row).await;
                    let interrupted = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    let (vault, sources, recovered_row) = mount(interrupted);
                    let retry_selection = || sources.capture_member(
                        &recovered_row,
                        command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).select_initial_founder_review(review_request(ReviewDecision::Reject), &fresh);
                    for (cut, retired_file) in [
                        (ReviewControlFault::AfterRetiringAttempt, "key.attempt"),
                        (ReviewControlFault::AfterRetiringIntent, "intent.pending"),
                        (ReviewControlFault::BeforeRetiringWal, "key.raw"),
                    ] {
                        let (stopped, cut_used) = with_review_control_fault(cut, retry_selection);
                        assert!(stopped.is_err() && cut_used);
                        assert!(!journal.join(retired_file).exists());
                        assert_eq!(std::fs::read(&pending).unwrap(), sealed_wal);
                    }
                    let (recovered, entered_again) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey, retry_selection,
                    );
                    assert!(!entered_again, "the selected decision must not sign again");
                    assert_eq!(recovered.unwrap(), selected);
                    assert!(!pending.exists());
                    assert_eq!(std::fs::read(&head).unwrap(), sealed_head);
                    assert_eq!(std::fs::read(&record).unwrap(), sealed_record);
                    for (original, path) in pages.drain(..) {
                        assert_eq!(std::fs::read(&path).unwrap(), original);
                        std::fs::remove_file(&path).unwrap();
                        assert!(retry_selection().is_err());
                        assert!(!path.exists(), "a selected missing index page is held for repair");
                        std::fs::write(path, original).unwrap();
                    }
                    assert_eq!(retry_selection().unwrap(), selected);
                    let parked_holds = std::fs::read_dir(&directory)
                        .unwrap().map(|entry| entry.unwrap().path())
                        .filter(|path| path.extension().is_some_and(|ext| ext == "held"))
                        .map(|path| {
                            let parked = path.with_extension("parked");
                            std::fs::rename(&path, &parked).unwrap();
                            (path, parked)
                        }).collect::<Vec<_>>();
                    assert_eq!(parked_holds.len(), 2);
                    assert_eq!(retry_selection().unwrap(), selected,
                        "the covered outcome is independent of the old holding file");
                    assert!(sources.capture_member(
                        &recovered_row,
                        command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).select_initial_founder_review(review_request(ReviewDecision::Approve), &fresh).is_err());
                    for (path, parked) in parked_holds {
                        std::fs::rename(&parked, &path).unwrap();
                    }
                    let reopen_request = || exact_request([0xb4; 16], ReviewDecision::Reopen)
                        .for_successor(selected.decision_id_data());
                    let advance = |request| sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).select_initial_founder_review(request, &fresh);
                    assert!(advance(exact_request([0xb4; 16], ReviewDecision::Reopen)).is_err());
                    let (superseded, entered) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey,
                        || advance(exact_request([0xbd; 16], ReviewDecision::Approve)),
                    );
                    assert!(!entered, "a checked stale predecessor must never enter the signer");
                    assert!(matches!(superseded, Err(
                        V2MemberSaveRefusal::ReviewSupersededBeforeAdmission
                    )));
                    assert_eq!(std::fs::read(&head).unwrap(), sealed_head);
                    // Read the real selected Case index through the same
                    // recovered founder and keep both audit observations
                    // alive while the next physical decision begins.
                    let decision_audit = sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).audit_founder_held_posts(channel, None, 2, &fresh).unwrap();
                    decision_audit.with_records(|records, unavailable| {
                        assert_eq!(unavailable, 0);
                        let records = records.unwrap();
                        let current = records.iter().find(|record| record.case == case.id).unwrap();
                        assert_eq!(current.decision, crate::store::NativeTextHeldReviewDecision::Selected {
                            choice: ReviewDecision::Reject,
                            decision_body: selected.decision_id_data(),
                            public_entry: selected.id(),
                        });
                        let untouched = records.iter().find(|record| record.case == other_case.id).unwrap();
                        assert_eq!(untouched.decision, crate::store::NativeTextHeldReviewDecision::Undecided);
                    }).unwrap();
                    let (stopped, used) = with_review_control_fault(
                        ReviewControlFault::AfterSelectionWal, || advance(reopen_request()),
                    );
                    assert!(decision_audit.with_publication(|| panic!(
                        "an older decision status must not cross the ID11 write"
                    )).is_err());
                    drop(decision_audit);
                    assert!(stopped.is_err() && used);
                    // A real unselected transaction has signing controls
                    // and WAL. Its presence must block a no-admission reply
                    // for another obsolete renderer request.
                    let blocked = advance(exact_request([0xbd; 16], ReviewDecision::Approve));
                    assert!(blocked.is_err());
                    assert!(!matches!(blocked, Err(
                        V2MemberSaveRefusal::ReviewSupersededBeforeAdmission
                    )));
                    assert!(journal.join("key.attempt").is_file());
                    assert!(pending.is_file());
                    assert_eq!(std::fs::read(&head).unwrap(), sealed_head);
                    let (stopped, used) = with_review_control_fault(
                        ReviewControlFault::AfterSelectionHeadRename, || advance(reopen_request()),
                    );
                    assert!(stopped.is_err() && used);
                    assert!(pending.is_file());
                    assert_ne!(std::fs::read(&head).unwrap(), sealed_head);
                    retire(vault, sources, recovered_row).await;

                    let settled = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    let original_parent = review_reply_parent.as_ref().unwrap().0.id();
                    assert_eq!(
                        settled.review_parent_storage_for_test(channel, original_parent).unwrap(),
                        (false, false),
                        "approval must find the founder's original parent in its cold outbox"
                    );
                    let (vault, sources, recovered_row) = mount(settled);
                    let advance = |request| sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).select_initial_founder_review(request, &fresh);
                    let (stopped, used) = with_review_control_fault(
                        ReviewControlFault::AfterRetiringIndexPage, || advance(reopen_request()),
                    );
                    assert!(stopped.is_err() && used);
                    assert!(pending.is_file());
                    let (reopened, entered) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey, || advance(reopen_request()),
                    );
                    assert!(!entered);
                    let reopened = reopened.unwrap();
                    assert_eq!(reopened.position_data().sequence, 2);
                    assert_eq!(reopened.case_step_data().unwrap().choice_data(), ReviewDecision::Reopen);
                    assert_eq!(reopened.position_data().previous, Some(selected.id()));
                    assert!(!pending.exists());
                    let approved = advance(exact_request([0xb5; 16], ReviewDecision::Approve)
                        .for_successor(reopened.decision_id_data())).unwrap();
                    assert_eq!(approved.position_data().sequence, 3);
                    assert_eq!(approved.case_step_data().unwrap().choice_data(), ReviewDecision::Approve);
                    assert_eq!(approved.position_data().previous, Some(reopened.id()));
                    assert!(!pending.exists());
                    let approved_audit = sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    ).audit_founder_held_posts(channel, None, 2, &fresh).unwrap();
                    approved_audit.with_records(|records, _| {
                        let current = records.unwrap().iter().find(|record| record.case == case.id).unwrap();
                        assert_eq!(current.decision, crate::store::NativeTextHeldReviewDecision::Selected {
                            choice: ReviewDecision::Approve,
                            decision_body: approved.decision_id_data(),
                            public_entry: approved.id(),
                        });
                    }).unwrap();
                    drop(approved_audit);
                    assert_eq!(std::fs::read_dir(record.parent().unwrap()).unwrap()
                        .filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|ext| ext == "page"))
                        .count(), 2);
                    let (old, entered) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey, || advance(review_request(ReviewDecision::Reject)),
                    );
                    assert!(!entered);
                    assert_eq!(old.unwrap(), selected);
                    assert_eq!(std::fs::read(&record).unwrap(), sealed_record);
                    let other = advance(NativeTextInitialReviewRequest::new(
                        channel,
                        (other_case.id, other_action, ExactReviewOriginal {
                            digest: other_case.original,
                            remove_header: other_case.removal.0,
                            remove_epoch: other_case.removal.1,
                        }),
                        [0xb8; 16],
                        ReviewDecision::Approve,
                    )).unwrap();
                    assert_eq!(other.position_data().sequence, 4);
                    assert_eq!(other.position_data().previous, Some(approved.id()));
                    assert!(advance(exact_request([0xb6; 16], ReviewDecision::Reject)
                        .for_successor(approved.decision_id_data())).is_err());
                    let founder = || sources.capture_member(
                        &recovered_row, command(&vault, &founder_budget),
                        sources.policy.prepare_member().unwrap(),
                    );
                    let mut governance = founder().open_connected_governing_requests(fresh.clone()).unwrap();
                    survivor().prepare_reconnect(
                        &selection, &invite, token, std::net::Ipv4Addr::LOCALHOST.into(), fresh.clone(),
                    ).unwrap().connect(&scheduler).await.unwrap();
                    let exchange = survivor().prepare_governing_exchange(&selection, fresh.clone()).unwrap();
                    let serve = async {
                        let Some(TransportEvent::Request { proto, data, responder, .. }) = governance.next().await
                        else { panic!("the restarted founder receives the survivor's next epoch query"); };
                        founder().serve_connected_governing_request(proto, &data, responder, fresh.clone()).unwrap();
                    };
                    let (governing, ()) = tokio::time::timeout(
                        std::time::Duration::from_secs(12),
                        async { tokio::join!(exchange.receive(), serve) },
                    ).await.unwrap();
                    let crate::store::NativeTextJoinedReviewedPage::Current(before_add) = survivor()
                        .reviewed_action_page(&selection, channel, None, &fresh, &mut history_rng)
                        .unwrap()
                    else {
                        panic!("the selected receiver has an empty page before the Add");
                    };
                    before_add.with_publication(&selection, channel, |actions, next| {
                        assert!(actions.is_empty() && next.is_none());
                    }).unwrap();
                    let (current, epoch) = survivor().apply_governing_response(
                        &selection, &governing.unwrap(), &fresh, &mut history_rng,
                    ).unwrap();
                    assert_eq!((current, epoch), (approved.position_data().membership_header, removed_epoch + 1));
                    assert!(before_add.with_publication(&selection, channel, |_, _| {
                        panic!("a page from the previous membership view released after Add");
                    }).is_err());
                    drop(before_add);
                    let crate::store::NativeTextJoinedReviewedPage::Current(after_add) = survivor()
                        .reviewed_action_page(&selection, channel, None, &fresh, &mut history_rng)
                        .unwrap()
                    else {
                        panic!("the live membership can still read the selected receiver");
                    };
                    after_add.with_publication(&selection, channel, |actions, next| {
                        assert!(actions.is_empty() && next.is_none());
                    }).unwrap();
                    drop(after_add);
                    survivor().require_review_anchor_for_test(&selection, (removed_head, removed_epoch), &fresh).unwrap();
                    survivor().require_review_anchor_for_test(&selection, (third_head, third_epoch), &fresh).unwrap();
                    assert!(survivor().require_review_anchor_for_test(&selection, (third_head, removed_epoch), &fresh).is_err());
                    assert!(survivor().require_review_anchor_for_test(&selection, (
                        catcoms_replication::chat::owner_header::OwnerHeaderId::from_bytes([0xea; 32]), removed_epoch,
                    ), &fresh).is_err());
                    drop(governance);

                    use catcoms_replication::chat::owner_bodies::{ReviewStreamQuery, ReviewStreamRecord};
                    use catcoms_replication::chat::owner_facts::OwnerFactId;
                    use catcoms_rt::OsCryptoRng;
                    use catcoms_sync::owner_v2::V2ReviewDeliveryData;
                    assert!(survivor().prepare_review_delivery(
                        &selection, &invite, (&contact, ReviewStreamQuery::Header(1)),
                        fresh.clone(), &mut history_rng,
                    ).is_err(), "the original peer's previous epoch contact must be stale");
                    let contact = survivor().sign_member_contact(&selection, &fresh).unwrap();
                    // The founder's ordinary provider is attached to a
                    // different channel from the retained approval.
                    let other_channel = channel ^ 1;
                    let mut provider = founder().attach_founder_dependency_provider(other_channel, fresh.clone()).unwrap();
                    Box::pin(fourth.check_projection(
                        founder,
                        &mut provider,
                        &packet,
                        (&other, other_action, channel),
                        &fresh,
                    )).await;
                    let anchor = &invite.binding().spec_data().anchor;
                    let pin = catcoms_replication::chat::FounderGenesisAnchorData {
                        group: anchor.group.clone(),
                        founder: anchor.founder,
                        profile: OwnerFactId::from_bytes(anchor.profile),
                        admission: OwnerFactId::from_bytes(anchor.admission),
                        tenure: catcoms_replication::chat::owner_header::OwnerTenureId::from_bytes(anchor.tenure),
                        header: catcoms_replication::chat::owner_header::OwnerHeaderId::from_bytes(anchor.header),
                        state: catcoms_replication::chat::owner_header::OwnerStateCommitment::from_bytes(anchor.state),
                    };
                    type ReviewProvider = crate::store::NativeTextFounderDependencyProvider<rand_chacha::ChaCha20Rng>;
                    let mut provider = Some(provider);
                    let read_exchange = async |phase: (&str, u64), exchange: crate::store::NativeTextJoinedReviewExchange, provider: &mut Option<ReviewProvider>| {
                        let serve = async {
                            let mut listener = provider.take().unwrap();
                            let incoming = listener.next().await.expect("the actual founder receives the public review query");
                            let original = founder();
                            // Native serves this paid disk and signature work off
                            // the transport runtime. Keep the same boundary here
                            // so a slow disk check cannot stall both socket actors.
                            let completed = tokio::task::spawn_blocking(move || {
                                original.serve_founder_dependency_request(&listener, incoming).unwrap();
                                listener
                            }).await.unwrap();
                            *provider = Some(completed);
                        };
                        let (wire, ()) = tokio::time::timeout(
                            std::time::Duration::from_secs(12), async { tokio::join!(exchange.receive(), serve) },
                        ).await.unwrap_or_else(|error| panic!("the founder review phase {phase:?} exceeded its bound: {error}"));
                        wire.unwrap_or_else(|error| panic!("the founder review phase {phase:?} returned {error:?}"))
                    };
                    let read = async |query: ReviewStreamQuery, provider: &mut Option<ReviewProvider>, rng: &mut OsCryptoRng, caller: &RequestCancellation| {
                        let phase = match query {
                            ReviewStreamQuery::Header(sequence) => ("explicit header", sequence),
                            ReviewStreamQuery::Approval { sequence, .. } => ("explicit approval", sequence),
                        };
                        let exchange = survivor().prepare_review_delivery(
                            &selection, &invite, (&contact, query), caller.clone(), rng,
                        ).unwrap();
                        read_exchange(phase, exchange, provider).await
                    };
                    let poll = async |check_tip, provider: &mut Option<ReviewProvider>, rng: &mut OsCryptoRng| {
                        assert!(matches!(
                            survivor().review_header_contact_scope(&selection, check_tip, &fresh),
                            Ok(crate::store::NativeTextReviewHeaderPollStatus::Ready(..))
                        ));
                        let exchange = survivor().prepare_next_review_header(
                            &selection, (&contact, check_tip), fresh.clone(), rng,
                        ).unwrap().expect("the original row supplies a checked cursor and founder route");
                        read_exchange((if check_tip { "automatic tip" } else { "automatic next" }, 0), exchange, provider).await
                    };
                    let initial = poll(false, &mut provider, &mut history_rng).await;
                    survivor().with_review_delivery(&selection, initial, &fresh, |reply| {
                        assert!(matches!(reply, Some(V2ReviewDeliveryData::Header(header)) if header.as_ref() == &selected));
                        Ok(())
                    }).unwrap();
                    for entry in [&selected, &reopened, &approved, &other] {
                        let wire = read(ReviewStreamQuery::Header(entry.position_data().sequence), &mut provider, &mut history_rng, &fresh).await;
                        survivor().with_review_delivery(&selection, wire, &fresh, |reply| {
                            assert!(matches!(reply, Some(V2ReviewDeliveryData::Header(header)) if header.as_ref() == entry));
                            Ok(())
                        }).unwrap();
                    }
                    use crate::store::NativeTextReviewApprovalStatus as ApprovalStatus;
                    let approval_query = ReviewStreamQuery::Approval {
                        sequence: approved.position_data().sequence,
                        entry: approved.id(),
                        channel,
                    };
                    let early = read(approval_query, &mut provider, &mut history_rng, &fresh).await;
                    assert_eq!(
                        survivor().select_review_delivery_approval(&selection, early, &fresh, &mut history_rng).unwrap(),
                        Some(ApprovalStatus::WaitingForHeader(1))
                    );
                    {
                        use crate::store::NativeTextReviewHeaderStatus as Received;
                        use crate::store::persistence::governance_layout::joined::review_receive::{
                            with_receiver_fault, with_receiver_hook, ReceiverFault,
                        };
                        let received = dir.path().join("chat-v2-review-received");
                        let manifest = received.join("manifest.current");
                        let pending = received.join("selection.pending");
                        let foreign = received.join(format!("g-{}.scratch", "ff".repeat(32)));
                        std::fs::write(&foreign, b"CTV2").unwrap();
                        let original = std::fs::read(&manifest).unwrap();
                        let wire = read(ReviewStreamQuery::Header(2), &mut provider, &mut history_rng, &fresh).await;
                        assert_eq!(survivor().select_review_delivery_header(&selection, wire, &fresh, &mut history_rng).unwrap(),
                            Some(Received::WaitingFor(1)));
                        assert_eq!(std::fs::read(&manifest).unwrap(), original);
                        let mut moved_partial = None;
                        for (sequence, point) in [(1, ReceiverFault::AdmittedHeader), (2, ReceiverFault::ManifestSelected)] {
                            let wire = read(ReviewStreamQuery::Header(sequence), &mut provider, &mut history_rng, &fresh).await;
                            let (interrupted, reached) = with_receiver_fault(point, || {
                                survivor().select_review_delivery_header(&selection, wire, &fresh, &mut history_rng)
                            });
                            assert!(interrupted.is_err() && reached);
                            assert!(pending.is_file());
                            let wire = read(ReviewStreamQuery::Header(sequence), &mut provider, &mut history_rng, &fresh).await;
                            assert_eq!(survivor().select_review_delivery_header(&selection, wire, &fresh, &mut history_rng).unwrap(),
                                Some(Received::Duplicate));
                            assert!(!pending.exists());
                            if sequence == 1 {
                                let lane = std::fs::read_dir(&received).unwrap().map(|entry| entry.unwrap().path())
                                    .find(|path| path.is_dir()).unwrap();
                                let partial = lane.with_extension("scratch");
                                std::fs::copy(&foreign, &partial).unwrap();
                                moved_partial = Some(partial);
                            }
                        }
                        let (cancel, cancelled) = tokio::sync::watch::channel(false);
                        let original_scope = RequestCancellation::new(cancelled, None);
                        let stale = read(ReviewStreamQuery::Header(3), &mut provider, &mut history_rng, &original_scope).await;
                        let (refused, reached) = with_receiver_hook(
                            ReceiverFault::ManifestSelected,
                            move || { cancel.send(true).unwrap(); },
                            || survivor().select_review_delivery_header(&selection, stale, &fresh, &mut history_rng),
                        );
                        assert!(refused.is_err() && reached);
                        assert!(!pending.exists());
                        let wire = read(ReviewStreamQuery::Header(3), &mut provider, &mut history_rng, &fresh).await;
                        assert_eq!(survivor().select_review_delivery_header(&selection, wire, &fresh, &mut history_rng).unwrap(),
                            Some(Received::Duplicate));
                        assert_eq!(std::fs::read(foreign).unwrap(), b"CTV2");
                        assert_eq!(std::fs::read(moved_partial.unwrap()).unwrap(), b"CTV2");
                    }
                    for (check_tip, expected) in [(false, &other), (true, &approved)] {
                        let response = poll(check_tip, &mut provider, &mut history_rng).await;
                        survivor().with_review_delivery(&selection, response, &fresh, |reply| {
                            assert!(matches!(reply, Some(V2ReviewDeliveryData::Header(header)) if header.as_ref() == expected));
                            Ok(())
                        }).unwrap();
                    }
                    for (entry, requested_channel) in [(&selected, channel), (&reopened, channel), (&approved, other_channel)] {
                        let wire = read(ReviewStreamQuery::Approval {
                            sequence: entry.position_data().sequence, entry: entry.id(), channel: requested_channel,
                        }, &mut provider, &mut history_rng, &fresh).await;
                        survivor().with_review_delivery(&selection, wire, &fresh, |reply| {
                            assert!(reply.is_none(), "the review service must not disclose that body");
                            Ok(())
                        }).unwrap();
                    }
                    let wire = read(ReviewStreamQuery::Approval {
                        sequence: approved.position_data().sequence, entry: approved.id(), channel,
                    }, &mut provider, &mut history_rng, &fresh).await;
                    survivor().with_review_delivery(&selection, wire, &fresh, |reply| {
                        let Some(V2ReviewDeliveryData::Approval(bytes)) = reply else {
                            panic!("the covered approval must carry the original post");
                        };
                        let record = ReviewStreamRecord::decode_public_approval(&pin, approved.id(), bytes).unwrap();
                        assert_eq!(record.held_data().target_data().spec().action, action);
                        assert_eq!(record.held_data().target_data().spec().context.admission, third_own);
                        assert_eq!(record.decision_data().original_data().remove_header, removed_head);
                        Ok(())
                    }).unwrap();
                    let approval_receipt = {
                        use crate::store::persistence::governance_layout::joined::review_receive::{
                            with_receiver_fault, with_receiver_hook, ReceiverFault,
                        };
                        let ordinary_before = survivor().archived_message_projection(
                            &selection, channel, action, fresh.clone(), &mut history_rng,
                        ).unwrap().is_some();
                        let original = read(approval_query, &mut provider, &mut history_rng, &fresh).await;
                        let (interrupted, reached) = with_receiver_fault(ReceiverFault::AdmittedHeader, || {
                            survivor().select_review_delivery_approval(&selection, original, &fresh, &mut history_rng)
                        });
                        assert!(interrupted.is_err() && reached);
                        let recipient = dir.path().join("chat-v2-review-received");
                        let pending = recipient.join("selection.pending");
                        assert!(pending.is_file());
                        let (cancel, cancelled) = tokio::sync::watch::channel(false);
                        let original_scope = RequestCancellation::new(cancelled, None);
                        let stale = read(approval_query, &mut provider, &mut history_rng, &original_scope).await;
                        let (refused, reached) = with_receiver_hook(
                            ReceiverFault::ManifestSelected,
                            move || { cancel.send(true).unwrap(); },
                            || survivor().select_review_delivery_approval(&selection, stale, &fresh, &mut history_rng),
                        );
                        assert!(refused.is_err() && reached);
                        assert!(!pending.exists(), "only the old reply lost authority");
                        let retry = read(approval_query, &mut provider, &mut history_rng, &fresh).await;
                        assert_eq!(
                            survivor().select_review_delivery_approval(&selection, retry, &fresh, &mut history_rng).unwrap(),
                            Some(ApprovalStatus::Duplicate(action))
                        );
                        assert!(!pending.exists());
                        assert_eq!(survivor().archived_message_projection(
                            &selection, channel, action, fresh.clone(), &mut history_rng,
                        ).unwrap().is_some(), ordinary_before);
                        let lane = std::fs::read_dir(&recipient).unwrap().map(|entry| entry.unwrap().path())
                            .find(|path| path.is_dir()).unwrap();
                        let receipt = std::fs::read_dir(lane).unwrap().map(|entry| entry.unwrap().path())
                            .find(|path| path.extension().is_some_and(|extension| extension == "receipt")).unwrap();
                        let exact = std::fs::read(&receipt).unwrap();
                        (receipt, exact)
                    };
                    let (cancel, revoked) = tokio::sync::watch::channel(false);
                    let review_scope = RequestCancellation::new(revoked, None);
                    let crate::store::NativeTextJoinedReviewedPage::Current(page) = survivor()
                        .reviewed_action_page(&selection, channel, None, &review_scope, &mut history_rng)
                        .unwrap()
                    else {
                        panic!("the durable approval must be discoverable");
                    };
                    assert_eq!(
                        page.with_publication(&selection, channel, |actions, next| {
                            assert!(next.is_none());
                            actions.to_vec()
                        }).unwrap(),
                        [action],
                    );
                    assert!(page.with_publication(&selection, other_channel, |_, _| {
                        panic!("the reviewed page changed channels");
                    }).is_err());
                    let delivered = read(ReviewStreamQuery::Header(1), &mut provider, &mut history_rng, &review_scope).await;
                    cancel.send(true).unwrap();
                    assert!(page.with_publication(&selection, channel, |_, _| {
                        panic!("a cancelled page exposed a reviewed ID");
                    }).is_err());
                    drop(page);
                    assert!(survivor().with_review_delivery::<()>(&selection, delivered, &fresh, |_| {
                        panic!("a response to a cancelled review scope must stay private")
                    }).is_err());
                    {
                        use crate::store::persistence::governance_layout::joined::review_receive::{
                            with_receiver_fault, ReceiverFault,
                        };
                        let wire = read(ReviewStreamQuery::Header(4), &mut provider, &mut history_rng, &fresh).await;
                        let (interrupted, reached) = with_receiver_fault(ReceiverFault::AdmittedHeader, || {
                            survivor().select_review_delivery_header(&selection, wire, &fresh, &mut history_rng)
                        });
                        assert!(interrupted.is_err() && reached);
                    }
                    drop(provider);
                    drop(selection);
                    let mut retirement = mounted_sources.prepare_retirement().unwrap();
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        while retirement.try_retire().unwrap()
                            == crate::store::NativeTextSourceRetirementStatus::Pending
                        {
                            tokio::task::yield_now().await;
                        }
                    }).await.unwrap();
                    drop((retirement, mounted_sources, mounted_vault));
                    let recovered_receiver = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap();
                    assert_eq!(recovered_receiver.recovered_join_registration_data().unwrap(), Some(registration));
                    let recipient = dir.path().join("chat-v2-review-received");
                    let pending = recipient.join("selection.pending");
                    let manifest = recipient.join("manifest.current");
                    assert!(pending.is_file());
                    let before = std::fs::read(&manifest).unwrap();
                    assert!(!recovered_receiver.select_review_storage_before_joined_startup(&mut history_rng).unwrap());
                    assert!(!pending.exists());
                    assert_ne!(std::fs::read(&manifest).unwrap(), before);
                    assert_eq!(std::fs::read(&approval_receipt.0).unwrap(), approval_receipt.1);
                    let store = recovered_receiver.actual_store_for_test().unwrap();
                    let cold_receipt = store.read_received_review_approval(anchor, (channel, action))
                        .unwrap().expect("the original approved receipt is reachable after reopen");
                    let record = ReviewStreamRecord::decode_public_approval(
                        &pin, approved.id(), &cold_receipt.raw,
                    ).unwrap();
                    assert_eq!(record.held_data().target_data().spec().action, action);
                    assert_eq!(record.held_data().target_data().spec().context.admission, third_own);
                    assert_eq!(record.held_data().removal_data(), (removed_head, removed_epoch));
                    drop(cold_receipt);
                    use crate::store::persistence::governance_layout::joined::review_receive::{
                        ReviewActionPage, ReviewActionScope,
                    };
                    for (page_channel, expected) in [(channel, &[action][..]), (other_channel, &[][..])] {
                        let target = ReviewActionScope {
                            row_request: registration.request,
                            channel: page_channel,
                        };
                        let Some(ReviewActionPage::Selected(page)) = store.read_selected_review_actions(
                            anchor, (target, None), &mut history_rng,
                        ).unwrap() else {
                            panic!("the reopened approved index must be readable");
                        };
                        assert_eq!(page.actions.as_slice(), expected);
                        assert!(page.next.is_none());
                    }
                    let parked = approval_receipt.0.with_extension("parked");
                    let selector = std::fs::read(&manifest).unwrap();
                    std::fs::rename(&approval_receipt.0, &parked).unwrap();
                    assert!(store.read_received_review_approval(anchor, (channel, action)).is_err());
                    let target = ReviewActionScope {
                        row_request: registration.request,
                        channel: other_channel,
                    };
                    assert!(store.read_selected_review_actions(
                        anchor, (target, None), &mut history_rng,
                    ).is_err(), "the wrong-channel skip must still prove the receipt");
                    assert!(!approval_receipt.0.exists());
                    assert_eq!(std::fs::read(&manifest).unwrap(), selector);
                    std::fs::rename(&parked, approval_receipt.0).unwrap();
                    drop(recovered_receiver);
                    retire(vault, sources, recovered_row).await;
                    // Lose every child of the original mounted journal,
                    // leaving its actual directory and catalog marker.
                    let parked_head = founder_dir.path().join("fixture-review-head");
                    let records = journal.join("records");
                    let parked_records = founder_dir.path().join("fixture-review-records");
                    std::fs::rename(&head, &parked_head).unwrap();
                    std::fs::rename(&records, &parked_records).unwrap();
                    assert!(std::fs::read_dir(&journal).unwrap().next().is_none());
                    let incomplete = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap().prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    let (vault, sources, recovered_row) = mount(incomplete);
                    let (refusal, entered) = with_review_control_fault(
                        ReviewControlFault::BeforeFreshKey,
                        || sources.capture_member(
                            &recovered_row, command(&vault, &founder_budget),
                            sources.policy.prepare_member().unwrap(),
                        ).select_initial_founder_review(exact_request([0xb7; 16], ReviewDecision::Reject), &fresh),
                    );
                    assert!(refusal.is_err() && !entered);
                    assert!(std::fs::read_dir(&journal).unwrap().next().is_none());
                    retire(vault, sources, recovered_row).await;
                    std::fs::rename(&parked_records, &records).unwrap();
                    std::fs::rename(&parked_head, &head).unwrap();
                    // Reopen without any warm bytes. A short Raw cannot mint
                    // a decision or make the ordinary founder unavailable.
                    std::fs::write(&raw_path, &partial).unwrap();
                    let reopened = crate::store::NativeTextJoinedStorage::open_for_native_startup(
                        founder_dir.path(), SECRET, &mut history_rng, current_policy(),
                    ).unwrap();
                    let store = reopened.actual_store_for_test().unwrap();
                    assert!(store.with_review_decision_control::<()>(|_, _| {
                        panic!("a cold torn Raw cannot enter review")
                    }).is_err());
                    assert_eq!(std::fs::read(raw_path).unwrap(), partial);
                    let mut reopened = reopened.prepare_recovered_founder().map_err(|(_, error)| error).unwrap();
                    assert_eq!(reopened.governed_roster(&fresh).unwrap().members().len(), 3);
                    assert!(reopened.archived_message_projection(
                        channel, action, &fresh, &mut history_rng,
                    ).unwrap().is_none());
                }
            })
            .await;
            return;
        }
        let mut founder_retirement = owner.prepare_retirement().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while founder_retirement.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the original founder and its TCP actor drained");
        drop((founder_retirement, row, owner, founder));

        // Keep the extra restart states off the shared fixture's stack. Cases
        // that stop after the first Welcome never enter this future.
        Box::pin(async move {
            let recovered_row =
                || mounted_sources.capture_joined_selection(command(&mounted_vault, &budget));
            let third_row = || third.capture_joined_selection(command(&third_vault, &third_budget));
            let contact = third_row()
                .sign_member_contact(&third_selection, &fresh)
                .unwrap();
            let host = std::net::Ipv4Addr::LOCALHOST.into();
            let old = stale_contact.unwrap();
            assert!(third_row()
                .prepare_member_contact(&third_selection, &old, host, fresh.clone())
                .is_err());
            assert!(third_row()
                .prepare_member_contact(&third_selection, &contact, host, fresh.clone())
                .is_err());
            let mut damaged = contact;
            *damaged.last_mut().unwrap() ^= 1;
            assert!(recovered_row()
                .prepare_member_contact(&selection, &damaged, host, fresh.clone())
                .is_err());
            let (_cancel, reason) = tokio::sync::watch::channel(true);
            let cancelled = RequestCancellation::new(reason, None);
            assert!(recovered_row()
                .prepare_member_contact(&selection, &contact, host, cancelled)
                .is_err());
            let missed_history = successor == MountedSuccessor::MissedHistory;
            use crate::store::{
                MemberSaveJobReport, MemberSaveNativeAdmission, NativeTextJoinedMemberFinalPreparation,
            };
            use catcoms_net::NativeChatMemberGossipEvent;
            use catcoms_replication::chat::{GuardedProjection, ProjectionCertainty};
            if !missed_history {
                let action = founder_archived.expect("the first joiner selected the founder original");
                let digest = founder_archive_digest.unwrap();
                assert!(third_row()
                    .selected_archive_target_data(&third_selection, channel, action, &fresh)
                    .unwrap().is_none());
                let peer = local_transport.0;
                let holder_contact = recovered_row().sign_member_contact(&selection, &fresh).unwrap();
                let connect = || async {
                    third_row().prepare_member_contact(&third_selection, &holder_contact, host, fresh.clone())
                        .unwrap().connect_for_contact_approval(&scheduler, third_selection.capture_contact_consent().unwrap()).await.unwrap()
                };
                let proof = connect().await;
                let proof = if matches!(
                    successor,
                    MountedSuccessor::PassiveRelay | MountedSuccessor::PassiveIndexedRelay
                ) {
                    // Authorize the actual TCP connection without installing a
                    // manual or persisted history approval on either row.
                    drop(proof);
                    assert!(third_selection.history_peer_candidates().unwrap().is_empty());
                    assert!(selection.history_peer_candidates().unwrap().is_empty());
                    let (discover_c, _requests_c) = third_row().open_member_discovery(&third_selection, &fresh).unwrap();
                    let (discover_b, mut requests_b) = recovered_row().open_member_discovery(&selection, &fresh).unwrap();
                    let confirmed_at = 90;
                    assert!(!discover_c.can_defer_probe(peer, confirmed_at));
                    assert!(third_row().refresh_discovery_card(&third_selection, &discover_b, &fresh).is_err());
                    assert!(third_row().prepare_discovery_probe(&third_selection, &discover_b, peer, fresh.clone(), &mut third_rng).is_err());
                    third_row().refresh_discovery_card(&third_selection, &discover_c, &fresh).unwrap();
                    recovered_row().refresh_discovery_card(&selection, &discover_b, &fresh).unwrap();
                    let probe = third_row().prepare_discovery_probe(&third_selection, &discover_c, peer, fresh.clone(), &mut third_rng).unwrap();
                    let serve_probe = async {
                        let incoming = requests_b.next().await.unwrap();
                        recovered_row().serve_discovery_probe(&selection, &discover_b, incoming, fresh.clone(), &mut history_rng).unwrap();
                    };
                    let (reply, ()) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(probe.receive(), serve_probe) }).await.unwrap();
                    let first = third_row().accept_discovery_reply(&third_selection, &discover_c, reply.unwrap(), &fresh, confirmed_at).unwrap();
                    assert!(first, "the first authenticated outbound reply wakes workspace replay");
                    assert!(!discover_c.can_defer_probe(peer, confirmed_at - 1));
                    assert!(discover_c.can_defer_probe(peer, confirmed_at + 14_999));
                    assert!(!discover_c.can_defer_probe(peer, confirmed_at + 15_000));
                    assert_eq!(third_selection.history_peer_candidates().unwrap(), [peer]);
                    let card = catcoms_sync::V2MemberContactData::decode(&contact).unwrap();
                    let third_peer = catcoms_rt::PeerId::new(*blake3::hash(card.address_data().0).as_bytes());
                    assert_eq!(selection.history_peer_candidates().unwrap(), [third_peer]);
                    assert!(!discover_b.can_defer_probe(third_peer, confirmed_at));
                    assert!(third_row().read_member_contact_approvals(&third_selection, &fresh).unwrap().is_empty());
                    assert!(recovered_row().read_member_contact_approvals(&selection, &fresh).unwrap().is_empty());
                    assert!(third_row().prepare_governing_exchange(&third_selection, fresh.clone()).is_err());

                    assert!((0..=256).any(|_| recovered_row()
                        .maintain_archive_relay_catalogue(&selection, channel, &fresh).unwrap()));
                    let mut holder = recovered_row().attach_dependency_provider(&selection, fresh.clone()).unwrap();
                    if successor == MountedSuccessor::PassiveRelay {
                        use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                        let current = third_dir.path().join("chat-critical-namespaces.bin");
                        let parked = third_dir.path().join("original-history-inventory-for-test");
                        let bytes = std::fs::read(&current).unwrap();
                        let substitute = Box::new({
                            let current = current.clone();
                            let parked = parked.clone();
                            move || {
                                std::fs::rename(&current, &parked).unwrap();
                                std::fs::write(&current, bytes).unwrap();
                            }
                        });
                        let (refused, reached) = MetadataWork::after_joined_inventory_read_for_test(
                            substitute,
                            || third_row().prepare_archive_history_exchange(
                                &third_selection, channel, peer, fresh.clone(), &mut third_rng,
                            ),
                        );
                        assert!(reached, "the original requester reached its final inventory check");
                        std::fs::remove_file(&current).unwrap();
                        std::fs::rename(parked, &current).unwrap();
                        assert!(matches!(refused, Err(V2MemberSaveRefusal::Unavailable)));
                    }
                    let inventory = third_row().prepare_archive_history_exchange(
                        &third_selection, channel, peer, fresh.clone(), &mut third_rng,
                    ).unwrap();
                    let serve_inventory = async {
                        let incoming = holder.next().await.unwrap();
                        recovered_row().serve_dependency_request(&selection, channel, incoming, fresh.clone(), &mut history_rng).unwrap();
                    };
                    let (reply, ()) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(inventory.receive(), serve_inventory) }).await.unwrap();
                    let offer = third_row().open_history_response(&third_selection, reply.unwrap(), &fresh).unwrap();
                    assert!((0..8).any(|index| offer.action_at(index) == Some(action)));
                    let probe = third_row().prepare_discovered_original(
                        &third_selection, &offer, action, fresh.clone(), &mut third_rng,
                    ).unwrap();
                    let serve_original = async {
                        let incoming = holder.next().await.unwrap();
                        recovered_row().serve_dependency_request(&selection, channel, incoming, fresh.clone(), &mut history_rng).unwrap();
                    };
                    let (reply, ()) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(probe.receive(), serve_original) }).await.unwrap();
                    let original = third_row().prepare_discovered_archive(&third_selection, reply.unwrap(), fresh.clone()).unwrap().unwrap();
                    assert_eq!(original.original_digest_for_test(), digest);
                    let parked = third_row().prepare_archive_relay_exchange(
                        &third_selection, channel, peer, action, fresh.clone(), &mut third_rng,
                    ).unwrap();
                    // Model a separately trusted manual identity for the same
                    // live Admission. The old passive grant loses its parked
                    // request before this replacement can be used. The fixture's
                    // following explicit equal contact save clears the test restore.
                    let replacement = catcoms_rt::PeerId::from_u64(0xe893);
                    let current_admission = catcoms_sync::V2MemberContactData::decode(&holder_contact)
                        .unwrap().admission_data();
                    third_selection.restore_history_contact_for_test(replacement, current_admission);
                    assert_eq!(third_selection.history_peer_candidates().unwrap(), [replacement]);
                    assert!(!discover_c.can_defer_probe(peer, confirmed_at + 1));
                    assert!(matches!(parked.receive().await, Err(catcoms_rt::TransportError::Cancelled)));
                    assert!(third_row().prepare_archive_relay_exchange(
                        &third_selection, channel, peer, action, fresh.clone(), &mut third_rng,
                    ).is_err());
                    assert!(third_row().prepare_discovered_original(
                        &third_selection, &offer, action, fresh.clone(), &mut third_rng,
                    ).is_err());
                    drop((discover_b, discover_c, holder, original, offer));
                    assert_eq!(third_selection.history_peer_candidates().unwrap(), [replacement]);
                    assert!(selection.history_peer_candidates().unwrap().is_empty());
                    connect().await
                } else {
                    proof
                };
                third_row().remember_member_contact(
                    &third_selection, holder_contact, proof, &fresh, &mut third_rng,
                ).unwrap();
                let mut provider = recovered_row().attach_dependency_provider(&selection, fresh.clone()).unwrap();
                let serve_relay = async |provider: &mut crate::store::NativeTextJoinedDependencyProvider,
                                         rng: &mut catcoms_rt::OsCryptoRng| {
                    let request = provider.next().await.expect("exact request on the holder connection");
                    recovered_row().serve_dependency_request(&selection, channel, request, fresh.clone(), rng)
                };
                let fetch_relay = |rng: &mut rand_chacha::ChaCha20Rng| {
                    third_row().prepare_archive_relay_exchange(
                        &third_selection, channel, peer, action, fresh.clone(), rng,
                    ).unwrap()
                };
                let denied = fetch_relay(&mut third_rng);
                let (response, served) = tokio::time::timeout(
                    catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
                    async { tokio::join!(denied.receive(), serve_relay(&mut provider, &mut history_rng)) },
                ).await.unwrap();
                assert_eq!(served, Err(V2MemberSaveRefusal::Stale));
                assert!(response.is_err());
                let proof = recovered_row().prepare_member_contact(&selection, &contact, host, fresh.clone())
                    .unwrap().connect_for_contact_approval(&scheduler, selection.capture_contact_consent().unwrap()).await.unwrap();
                recovered_row().remember_member_contact(
                    &selection, contact, proof, &fresh, &mut history_rng,
                ).unwrap();
                let own = third_row().prepare_dependency_exchange(
                    &third_selection, channel, peer, action, fresh.clone(), &mut third_rng,
                ).unwrap();
                let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(own.receive(), serve_relay(&mut provider, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                assert!(third_row().open_dependency_response(
                    &third_selection, response.unwrap(), &fresh,
                ).unwrap().is_none());
                assert!((0..=256).any(|_| recovered_row()
                    .maintain_archive_relay_catalogue(&selection, channel, &fresh)
                    .unwrap()), "the bounded local index became available");
                let inventory = third_row().prepare_archive_history_exchange(
                    &third_selection, channel, peer, fresh.clone(), &mut third_rng,
                ).unwrap();
                let (page, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(inventory.receive(), serve_relay(&mut provider, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let page = third_row().open_history_response(&third_selection, page.unwrap(), &fresh).unwrap();
                assert!(page.data().is_none(), "archive offers must never look like the holder authored them");
                let (edit, edit_digest) = founder_archive_edit.unwrap();
                let discovered = (0..8).filter_map(|index| page.action_at(index))
                    .find(|offered| *offered == edit).expect("the holder advertised the offline author's edit");
                if matches!(successor, MountedSuccessor::IndexedRelay(IndexedRelayFixture::Action)) {
                    use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                    let relay = third_row().prepare_discovered_original(
                        &third_selection, &page, discovered, fresh.clone(), &mut third_rng,
                    ).unwrap();
                    let current = dir.path().join("chat-critical-namespaces.bin");
                    let parked = dir.path().join("original-relay-inventory-for-test");
                    let bytes = std::fs::read(&current).unwrap();
                    let (file, held) = (current.clone(), parked.clone());
                    let refuse_replaced_holder = async {
                        let mut incoming = Some(provider.next().await.unwrap());
                        let (result, reached) = MetadataWork::after_joined_inventory_read_for_test(
                            Box::new(move || {
                                std::fs::rename(&file, held).unwrap();
                                std::fs::write(file, bytes).unwrap();
                            }),
                            || recovered_row().serve_retained_dependency_request(
                                &selection, channel, &mut incoming, fresh.clone(), &mut history_rng,
                            ),
                        );
                        assert!(reached, "the real relay reached its final provider inventory proof");
                        assert_eq!(result, Err(V2MemberSaveRefusal::Unavailable));
                        assert!(incoming.is_none());
                        std::fs::remove_file(&current).unwrap();
                        std::fs::rename(&parked, &current).unwrap();
                    };
                    let (response, ()) = tokio::time::timeout(
                        catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
                        async { tokio::join!(relay.receive(), refuse_replaced_holder) },
                    ).await.unwrap();
                    assert!(response.is_err(), "no reply from the replaced holder may escape");
                }
                let relay = third_row().prepare_discovered_original(
                    &third_selection, &page, discovered, fresh.clone(), &mut third_rng,
                ).unwrap();
                let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(relay.receive(), serve_relay(&mut provider, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let response = response.unwrap();
                if matches!(successor, MountedSuccessor::IndexedRelay(IndexedRelayFixture::Action)) {
                    use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                    let current = third_dir.path().join("chat-critical-namespaces.bin");
                    let parked = third_dir.path().join("original-exact-stage-inventory-for-test");
                    let bytes = std::fs::read(&current).unwrap();
                    let (file, held) = (current.clone(), parked.clone());
                    let (result, reached) = MetadataWork::after_joined_inventory_read_for_test(
                        Box::new(move || {
                            std::fs::rename(&file, held).unwrap();
                            std::fs::write(file, bytes).unwrap();
                        }),
                        || third_row().prepare_parked_discovered_archive(
                            &third_selection, &response, fresh.clone(),
                        ),
                    );
                    assert!(reached, "the paid reply reached its final requester inventory proof");
                    std::fs::remove_file(&current).unwrap();
                    std::fs::rename(&parked, &current).unwrap();
                    assert!(matches!(result, Err(V2MemberSaveRefusal::Unavailable)));
                }
                let mut child = third_row().prepare_parked_discovered_archive(
                    &third_selection, &response, fresh.clone(),
                ).unwrap().unwrap();
                drop(response);
                assert_eq!(child.original_digest_for_test(), edit_digest);
                assert_eq!(
                    third_row().advance_discovered_archive(&mut child, &fresh, &mut third_rng),
                    Err(V2MemberSaveRefusal::Unavailable),
                );
                let missing = child.missing_archive_dependency().expect("the exact edit named an absent parent");
                assert_eq!(missing.parent_data(), action);
                assert!(matches!(
                    third_row().select_discovered_archive(&child, &fresh, &mut third_rng),
                    Err(V2MemberSaveRefusal::Unavailable)
                ), "an already staged Edit remains unwritable while its actual parent is absent");
                assert_eq!(
                    third_row().selected_archive_target_data(&third_selection, channel, edit, &fresh).unwrap(),
                    None
                );
                let another = third_row().prepare_archive_history_exchange(
                    &third_selection, channel, peer, fresh.clone(), &mut third_rng,
                ).unwrap();
                let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(another.receive(), serve_relay(&mut provider, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let another_page = third_row().open_history_response(
                    &third_selection, response.unwrap(), &fresh,
                ).unwrap();
                assert!(matches!(third_row().prepare_archive_parent_request(
                    &third_selection, &another_page, &missing, false, fresh.clone(), &mut third_rng,
                ), Err(V2MemberSaveRefusal::Stale)));
                drop(another_page);
                for (fault, expected) in ARCHIVE_STEP_ANSWERS {
                    let (refused, reached) = with_display_fault_for_test(fault, || {
                        third_row().prepare_archive_parent_request_if_needed(
                            &third_selection, (&page, &missing), (false, true), fresh.clone(), &mut third_rng,
                        )
                    });
                    assert!(reached, "{fault:?}");
                    assert_eq!(refused.err(), Some(expected), "a missing parent, {fault:?}");
                }
                let relay = third_row().prepare_archive_parent_request_if_needed(
                    &third_selection, (&page, &missing), (false, true), fresh.clone(), &mut third_rng,
                ).unwrap().expect("a missing parent needs the exact archive request");
                let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(relay.receive(), serve_relay(&mut provider, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let mut replay = third_row().prepare_discovered_archive(
                    &third_selection, response.unwrap(), fresh.clone(),
                ).unwrap().unwrap();
                assert_eq!(replay.original_digest_for_test(), digest);
                assert!(!missing.matches_child(&replay));
                assert!(third_row().advance_discovered_archive(&mut replay, &fresh, &mut third_rng).unwrap());
                assert!(third_row().select_discovered_archive(&replay, &fresh, &mut third_rng).unwrap().is_some());
                drop(replay);
                assert!(third_row().prepare_archive_parent_request_if_needed(
                    &third_selection, (&page, &missing), (false, true), fresh.clone(), &mut third_rng,
                ).unwrap().is_none());
                assert!(third_row().prepare_archive_parent_request_if_needed(
                    &third_selection, (&page, &missing), (false, false), fresh.clone(), &mut third_rng,
                ).unwrap().is_some(), "a witnessed replay still needs the signed parent bytes");
                assert!(child.is_current_cached());
                assert!(missing.matches_child(&child));
                assert_eq!(child.original_digest_for_test(), edit_digest);
                assert!(third_row().advance_discovered_archive(&mut child, &fresh, &mut third_rng).unwrap());
                assert!(third_row().select_discovered_archive(&child, &fresh, &mut third_rng).unwrap().is_some());
                assert_eq!(
                    third_row().selected_archive_target_data(&third_selection, channel, edit, &fresh).unwrap(),
                    Some(action),
                    "the same paid stage covered the exact signed Edit without a second fetch"
                );
            }
            let text = super::body("The existing member sent this after the founder stopped");
            let offline = V2MemberSignRequest {
                token: [0xc4; 32],
                body: &text,
                ..request()
            };
            let mut live_receive = if missed_history {
                None
            } else {
                recovered_row()
                    .prepare_member_contact(&selection, &contact, host, fresh.clone())
                    .unwrap()
                    .connect(&scheduler)
                    .await
                    .unwrap();
                let receiver = third_row()
                    .prepare_member_ingress(&third_selection, channel, fresh.clone())
                    .unwrap()
                    .open()
                    .await
                    .unwrap();
                let ledger = third_row()
                    .prepare_member_ledger(&third_selection, channel, fresh.clone())
                    .unwrap();
                Some((receiver, ledger))
            };
            let mut edit_waiting_for_archive = None;
            let held_edit_token = [0xc5; 32];
            let legacy_edit_token = [0xc7; 32];
            let mut indexed_originals = Vec::new();
            let mut save_receive = async |draft: V2MemberSignRequest<'_>| {
                let work = || V2MemberSignRequest { ..draft };
                assert_eq!(
                    recovered_row().prepare_member_save(&selection, work(), &fresh, &mut history_rng),
                    Ok(V2MemberSaveOutcome::Ready),
                );
                let mut final_save = Some(
                    recovered_row()
                        .finish_member_admission(selection.clone(), draft.token, &fresh)
                        .unwrap(),
                );
                let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    &mut final_save,
                    &fresh,
                    MemberSaveNativeAdmission::new((), fresh.clone()),
                )
                .unwrap();
                assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                let V2MemberSaveOutcome::Saved { action, ordinal } = recovered_row()
                    .prepare_member_save(&selection, work(), &fresh, &mut history_rng)
                    .unwrap()
                else {
                    panic!("the original founder-offline action was saved");
                };
                let Some((third_receiver, ledger)) = live_receive.as_mut() else {
                    return (action, ordinal);
                };
                // ActionId identifies the semantic action. Compare the complete
                // signed envelope too, including its original signature bytes.
                let original_digest = blake3::hash(
                    recovered_row()
                        .read_member_dependency(&selection, channel, action, &fresh, &mut history_rng)
                        .unwrap()
                        .unwrap()
                        .original_bytes(),
                );
                if matches!(successor, MountedSuccessor::IndexedRelay(_)) {
                    indexed_originals.push((action, original_digest));
                }
                let send = async {
                    loop {
                        let send = recovered_row()
                            .prepare_member_publication(&selection, fresh.clone(), &mut history_rng)
                            .unwrap()
                            .expect("the original founder-offline action is owed");
                        match send.submit().await {
                            Ok(Some(receipt)) => {
                                let next = recovered_row()
                                    .checkpoint_member_publication(&mut Some(receipt), &fresh, &mut history_rng)
                                    .unwrap();
                                if next == ordinal + 1 {
                                    break;
                                }
                            }
                            Err(catcoms_sync::SyncError::Publication(
                                catcoms_rt::PublishOnceError::NoPeers,
                            )) => {
                                SystemClock.sleep(Duration::from_millis(20)).await;
                            }
                            other => panic!("the joined member did not submit the original: {other:?}"),
                        }
                    }
                };
                let receive = async {
                    while let Some(event) = third_receiver.next().await {
                        let NativeChatMemberGossipEvent::Frame(frame) = event else {
                            continue;
                        };
                        let (original, status) = third_row()
                            .receive_member_frame(ledger, &frame, &fresh)
                            .unwrap();
                        if original.action_id_data() == action {
                            assert_eq!(original.original_digest_for_test(), original_digest);
                            assert_eq!(
                                status,
                                catcoms_replication::chat::V2OrdinaryReceiveStatus::Retained(
                                    catcoms_replication::chat::ActionState::Valid
                                )
                            );
                            if draft.token == held_edit_token {
                                // The receiver verified this edit while its
                                // first archive selection was still absent.
                                edit_waiting_for_archive = Some(original);
                                return;
                            }
                            if draft.token == legacy_edit_token {
                                // Seed the exact bytes an earlier writer would
                                // have selected with a memory-only ancestor.
                                third_row()
                                    .select_legacy_archive_for_test(ledger, &original, &fresh, &mut third_rng)
                                    .unwrap();
                                return;
                            }
                            if let Some(edit) = edit_waiting_for_archive.take() {
                                assert!(matches!(draft.body, Body::Delete { .. }));
                                let immediate = draft.parents[0];
                                let target = edit.projection_target_data();
                                assert_eq!(
                                    third_row().selected_archive_target_data(&third_selection, channel, immediate, &fresh),
                                    Ok(Some(target)),
                                    "the immediate parent is already selected in the inherited archive",
                                );
                                assert_eq!(
                                    third_row().archive_received_member(ledger, &original, &fresh, &mut third_rng),
                                    Err(V2MemberSaveRefusal::Unavailable),
                                    "an otherwise valid deletion must wait for its durable edit ancestor",
                                );
                                assert_eq!(
                                    third_row().selected_archive_target_data(&third_selection, channel, action, &fresh),
                                    Ok(None),
                                );
                                assert!(third_row()
                                    .archive_received_member(ledger, &edit, &fresh, &mut third_rng)
                                    .unwrap().is_some());
                                let projection = third_row().archived_message_projection(
                                    &third_selection, channel, target, fresh.clone(), &mut third_rng,
                                ).unwrap().unwrap();
                                assert!(projection.with_publication(|view| matches!(
                                    view,
                                    GuardedProjection::Visible { selected, text, .. }
                                        if *selected == immediate && text == "A later edit with the first edit as its parent"
                                )).unwrap());
                            }
                            assert!(third_row()
                                .archive_received_member(ledger, &original, &fresh, &mut third_rng)
                                .unwrap()
                                .is_some());
                            return;
                        }
                    }
                    panic!("the other joined member must receive the original");
                };
                tokio::time::timeout(Duration::from_secs(15), async {
                    tokio::join!(send, receive)
                })
                .await
                .expect("bounded direct publication while the founder was offline");
                let create = draft.body.create().unwrap_or(action);
                if draft.token == legacy_edit_token {
                    assert!(third_row().archived_message_projection(
                        &third_selection, channel, create, fresh.clone(), &mut third_rng,
                    ).is_err());
                    return (action, ordinal);
                }
                let projection = third_row()
                    .archived_message_projection(
                        &third_selection,
                        channel,
                        create,
                        fresh.clone(),
                        &mut third_rng,
                    )
                    .unwrap()
                    .unwrap();
                if draft.token == held_edit_token {
                    assert!(!projection.archived_includes(action));
                    return (action, ordinal);
                }
                assert!(projection
                    .with_publication(|view| match (draft.body, view) {
                        (
                            Body::Create { text: expected, .. },
                            GuardedProjection::Visible {
                                create: target,
                                selected,
                                text,
                                certainty: ProjectionCertainty::Provisional,
                                ..
                            },
                        ) => *target == create && *selected == action && text == expected,
                        (
                            Body::Delete { .. },
                            GuardedProjection::Deleted {
                                create: target,
                                delete,
                                certainty: ProjectionCertainty::Provisional,
                            },
                        ) => *target == create && *delete == action,
                        _ => false,
                    })
                    .unwrap());
                assert_eq!(
                    recovered_row()
                        .lookup_saved_member(&selection, &draft, &fresh, &mut history_rng)
                        .unwrap(),
                    Some((action, ordinal)),
                );
                (action, ordinal)
            };
            let created = save_receive(V2MemberSignRequest { ..offline }).await;
            let edit_body = Body::Edit {
                create: created.0,
                text: "The sender edited the same message while the founder was offline".into(),
            };
            let edit_parents = [created.0];
            let edit = V2MemberSignRequest {
                token: held_edit_token,
                body: &edit_body,
                parents: &edit_parents,
                ..offline
            };
            let edited = save_receive(V2MemberSignRequest { ..edit }).await;
            let selected_edit = if missed_history {
                edited
            } else {
                let body = Body::Edit {
                    create: created.0,
                    text: "A later edit with the first edit as its parent".into(),
                };
                let parents = [edited.0];
                save_receive(V2MemberSignRequest {
                    token: legacy_edit_token,
                    body: &body,
                    parents: &parents,
                    ..offline
                }).await
            };
            let delete_body = Body::Delete { create: created.0 };
            let delete_parents = [selected_edit.0];
            let delete = V2MemberSignRequest {
                token: [0xc6; 32],
                body: &delete_body,
                parents: &delete_parents,
                ..offline
            };
            let deleted = save_receive(V2MemberSignRequest { ..delete }).await;
            if matches!(successor, MountedSuccessor::IndexedRelay(_)) {
                // Together with the two genuinely relayed founder originals
                // and four B Create/Edit/Delete records this gives exactly17
                // selected C originals: three raw pages, never a fake bundle.
                for nonce in 0..11 {
                    let body = Body::Create { text: format!("Indexed TCP original {nonce}"), reply_to: None };
                    save_receive(V2MemberSignRequest { token: [0xd0 + nonce; 32], body: &body, ..offline }).await;
                }
            }
            let mut chain = Vec::new();
            let mut returned_reply = None;
            if missed_history {
                let mut parent = created.0;
                for depth in 1..=5 {
                    let body = Body::Create {
                        text: format!("Reply at depth {depth}"),
                        reply_to: Some(parent),
                    };
                    let parents = [parent];
                    let original = save_receive(V2MemberSignRequest {
                        token: [0xd0 + depth; 32],
                        body: &body,
                        parents: &parents,
                        ..offline
                    }).await;
                    chain.push(original);
                    parent = original.0;
                }
                let deepest = chain.last().unwrap().0;
                // No subscription or publication ran while the texts were
                // saved. The receiver only learns IDs from the approved peer.
                let provider = local_transport.0;
                let member_contact = recovered_row().sign_member_contact(&selection, &fresh).unwrap();
                let first = |rng: &mut rand_chacha::ChaCha20Rng| {
                    third_row().prepare_history_exchange(
                        &third_selection, channel, provider, fresh.clone(), rng,
                    )
                };
                assert!(matches!(first(&mut third_rng), Err(V2MemberSaveRefusal::Unavailable)));
                third_row()
                    .prepare_member_contact(&third_selection, &member_contact, host, fresh.clone())
                    .unwrap()
                    .connect(&scheduler)
                    .await
                    .unwrap();
                let mut service = recovered_row()
                    .attach_dependency_provider(&selection, fresh.clone())
                    .unwrap();
                let serve = async |service: &mut crate::store::NativeTextJoinedDependencyProvider,
                                   rng: &mut catcoms_rt::OsCryptoRng| {
                    let incoming = service.next().await.expect("original connected history request");
                    recovered_row()
                        .serve_dependency_request(&selection, channel, incoming, fresh.clone(), rng)
                };
                let exchange = first(&mut third_rng).unwrap();
                let (reply, served) = tokio::time::timeout(
                    catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
                    async { tokio::join!(exchange.receive(), serve(&mut service, &mut history_rng)) },
                ).await.unwrap();
                assert_eq!(served, Err(V2MemberSaveRefusal::Stale));
                assert!(reply.is_err());
                recovered_row()
                    .prepare_member_contact(&selection, &contact, host, fresh.clone())
                    .unwrap()
                    .connect(&scheduler)
                    .await
                    .unwrap();
                let available_ui_captures = || {
                    std::iter::from_fn(|| third_budget.prepare().ok())
                        .collect::<Vec<_>>()
                        .len()
                };
                let refuse_replaced_provider = async |service: &mut crate::store::NativeTextJoinedDependencyProvider,
                                                     rng: &mut catcoms_rt::OsCryptoRng| {
                    use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;

                    let current = dir.path().join("chat-critical-namespaces.bin");
                    let parked = dir.path().join("original-outbox-provider-catalog-for-test");
                    let bytes = std::fs::read(&current).unwrap();
                    let (file, held) = (current.clone(), parked.clone());
                    let mut incoming = Some(service.next().await.expect("original own-outbox request"));
                    let (result, reached) = MetadataWork::after_joined_inventory_read_for_test(
                        Box::new(move || {
                            std::fs::rename(&file, held).unwrap();
                            std::fs::write(file, bytes).unwrap();
                        }),
                        || recovered_row().serve_retained_dependency_request(
                            &selection, channel, &mut incoming, fresh.clone(), rng,
                        ),
                    );
                    assert!(reached, "the own-outbox reply reached its final provider inventory proof");
                    std::fs::remove_file(&current).unwrap();
                    std::fs::rename(&parked, &current).unwrap();
                    assert_eq!(result, Err(V2MemberSaveRefusal::Unavailable));
                    assert!(incoming.is_none(), "a later refusal retires the request");
                };
                {
                    let exchange = first(&mut third_rng).unwrap();
                    let (reply, ()) = tokio::time::timeout(
                        catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
                        async { tokio::join!(exchange.receive(), refuse_replaced_provider(&mut service, &mut history_rng)) },
                    ).await.unwrap();
                    assert!(reply.is_err(), "an equal-byte replacement cannot release the original inventory reply");
                }
                let before_page = available_ui_captures();
                assert!(before_page > 0);
                let exchange = first(&mut third_rng).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(exchange.receive(), serve(&mut service, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let refuse_late_history_replacement = |read: &mut dyn FnMut() -> Result<(), V2MemberSaveRefusal>| {
                    use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                    let current = third_dir.path().join("chat-critical-namespaces.bin");
                    let parked = third_dir.path().join("original-history-inventory-for-test");
                    let bytes = std::fs::read(&current).unwrap();
                    let (file, held) = (current.clone(), parked.clone());
                    let (result, reached) = MetadataWork::after_joined_inventory_read_for_test(
                        Box::new(move || {
                            std::fs::rename(&file, held).unwrap();
                            std::fs::write(file, bytes).unwrap();
                        }),
                        read,
                    );
                    assert!(reached, "the checked history read reached its final original-file proof");
                    std::fs::remove_file(&current).unwrap();
                    std::fs::rename(&parked, &current).unwrap();
                    assert!(matches!(result, Err(V2MemberSaveRefusal::Unavailable)));
                };
                let mut paid = Some(reply.unwrap());
                refuse_late_history_replacement(&mut || third_row()
                    .open_retained_history_response(&third_selection, &mut paid, &fresh)
                    .map(|_| ()));
                assert!(paid.as_ref().unwrap().is_current_cached());
                let page = third_row()
                    .open_retained_history_response(&third_selection, &mut paid, &fresh)
                    .unwrap();
                assert!(paid.is_none(), "only the checked page consumes the original reply");
                assert_eq!(available_ui_captures(), before_page, "a parked page retains no native invocation");
                let first_original = page.action_at(0).expect("the own outbox offers a saved original");
                let exchange = third_row().prepare_uncovered_discovered_original(
                    &third_selection, &page, first_original, fresh.clone(), &mut third_rng,
                ).unwrap().expect("the recipient lacks the offered original");
                let (reply, ()) = tokio::time::timeout(
                    catcoms_rt::REQUEST_TIMEOUT + Duration::from_secs(2),
                    async { tokio::join!(exchange.receive(), refuse_replaced_provider(&mut service, &mut history_rng)) },
                ).await.unwrap();
                assert!(
                    matches!(reply, Err(catcoms_rt::TransportError::NoResponse)),
                    "an equal-byte replacement cannot release the exact original"
                );
                assert!(page.is_current_cached(), "the recipient can retry its original offer");
                let refuse_late_request = |rng: &mut rand_chacha::ChaCha20Rng| {
                    refuse_late_history_replacement(&mut || third_row()
                        .prepare_uncovered_discovered_prefix(&third_selection, &page, 0, fresh.clone(), rng)
                        .map(|_| ()));
                };
                // Refuse both a real request and an already-covered answer
                // if the original inventory changes just before handoff.
                refuse_late_request(&mut third_rng);
                let mut discovered = Vec::new();
                let mut last_stage = None;
                let mut prepared_next = None;
                for entry in page.data().unwrap().entries() {
                    let exchange = match prepared_next.take() {
                        Some(exchange) => exchange,
                        None => third_row().prepare_uncovered_discovered_original(
                            &third_selection, &page, entry.action, fresh.clone(), &mut third_rng,
                        ).unwrap().expect("the recipient lacks this offered original"),
                    };
                    let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                        tokio::join!(exchange.receive(), serve(&mut service, &mut history_rng))
                    }).await.unwrap();
                    served.unwrap();
                    let reply = reply.unwrap();
                    let mut stage = if entry.action == deepest {
                        use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                        let deadline_checks = std::cell::Cell::new(0);
                        let expired = || {
                            deadline_checks.set(deadline_checks.get() + 1);
                            false
                        };
                        let mut expired_stage = third_row()
                            .prepare_parked_discovered_archive_with_local_ancestry(
                                &third_selection, &reply, fresh.clone(), &mut third_rng, expired,
                            ).unwrap().unwrap();
                        assert_eq!(deadline_checks.get(), 1);
                        assert!(!expired_stage.take_initial_ancestry_yield());
                        assert_eq!(
                            third_row().advance_discovered_archive(&mut expired_stage, &fresh, &mut third_rng),
                            Err(V2MemberSaveRefusal::Cancelled),
                        );
                        assert_eq!(
                            third_row().select_discovered_archive_with_admission(
                                &expired_stage, &fresh, &mut third_rng,
                                || panic!("expired ancestry must not admit a write"),
                            ),
                            Err(V2MemberSaveRefusal::Unavailable),
                        );
                        drop(expired_stage);
                        refuse_late_history_replacement(&mut || third_row()
                            .prepare_parked_discovered_archive_with_local_ancestry(
                                &third_selection, &reply, fresh.clone(), &mut third_rng, || true,
                            ).map(|_| ()));
                        assert!(third_row().selected_discovered_target(
                            &third_selection, &page, entry.action, &fresh,
                        ).unwrap().is_none());
                        // A refused ordinary slice can still change its
                        // scratch state. Exercise that case on a different
                        // stage so it cannot help the actual fused replay.
                        let mut rejected = third_row().prepare_parked_discovered_archive(
                            &third_selection, &reply, fresh.clone(),
                        ).unwrap().unwrap();
                        assert!(!third_row().advance_discovered_archive(&mut rejected, &fresh, &mut third_rng).unwrap());
                        refuse_late_history_replacement(&mut || third_row()
                            .advance_discovered_archive(&mut rejected, &fresh, &mut third_rng)
                            .map(|_| ()));
                        assert!(rejected.missing_archive_dependency().is_none());
                        assert_eq!(
                            third_row().select_discovered_archive_with_admission(
                                &rejected, &fresh, &mut third_rng,
                                || panic!("an unverified advance must never admit a write"),
                            ),
                            Err(V2MemberSaveRefusal::Unavailable),
                        );
                        drop(rejected);
                        let (retire, signal) = tokio::sync::watch::channel(false);
                        let stage_scope = RequestCancellation::new(signal, None);
                        let mut stale = third_row()
                            .prepare_parked_discovered_archive_with_local_ancestry(
                                &third_selection, &reply, stage_scope, &mut third_rng, || true,
                            ).unwrap().unwrap();
                        retire.send_replace(true);
                        assert!(!stale.take_initial_ancestry_yield());
                        drop(stale);
                        let mut stage = third_row()
                            .prepare_parked_discovered_archive_with_local_ancestry(
                                &third_selection, &reply, fresh.clone(), &mut third_rng, || true,
                            ).unwrap().unwrap();
                        let (yielded, reopened) = MetadataWork::after_joined_inventory_read_for_test(
                            Box::new(|| {}),
                            || stage.take_initial_ancestry_yield(),
                        );
                        assert!(!reopened, "the original scratch slice does not reopen the registry");
                        assert!(yielded, "the first bounded slice yields for the deeper chain");
                        assert!(!stage.take_initial_ancestry_yield(), "a scratch slice yields once");
                        stage
                    } else {
                        third_row().prepare_discovered_archive(
                            &third_selection, reply, fresh.clone(),
                        ).unwrap().unwrap()
                    };
                    let saved = recovered_row()
                        .read_member_dependency(&selection, channel, entry.action, &fresh, &mut history_rng)
                        .unwrap().unwrap();
                    assert_eq!(stage.original_digest_for_test(), blake3::hash(saved.original_bytes()));
                    if entry.action == deepest {
                        assert_eq!(
                            third_row().select_discovered_archive_with_admission(
                                &stage,
                                &fresh,
                                &mut third_rng,
                                || panic!("unresolved ancestry must never enter the archive writer"),
                            ),
                            Err(V2MemberSaveRefusal::Unavailable),
                        );
                        let (_retired, signal) = tokio::sync::watch::channel(true);
                        let cancelled = RequestCancellation::new(signal, None);
                        assert_eq!(
                            third_row().advance_discovered_archive(&mut stage, &cancelled, &mut third_rng),
                            Err(V2MemberSaveRefusal::Stale),
                        );
                        assert!(third_row().advance_discovered_archive(&mut stage, &fresh, &mut third_rng).unwrap(),
                            "the initial held slice and this continuation complete the same paid chain");
                        let mut reached = false;
                        assert_eq!(
                            third_row().select_discovered_archive_with_admission(
                                &stage,
                                &fresh,
                                &mut third_rng,
                                || {
                                    reached = true;
                                    false
                                },
                            ),
                            Err(V2MemberSaveRefusal::Busy),
                        );
                        assert!(reached, "the exact stage reached final local admission");
                        assert_eq!(
                            third_row().selected_discovered_target(
                                &third_selection, &page, entry.action, &fresh,
                            ).unwrap(),
                            None,
                        );
                    } else {
                        assert!(third_row().advance_discovered_archive(&mut stage, &fresh, &mut third_rng).unwrap());
                    }
                    assert!(third_row()
                        .select_discovered_archive(&stage, &fresh, &mut third_rng)
                        .unwrap().is_some());
                    assert_eq!(
                        third_row().selected_discovered_target(&third_selection, &page, entry.action, &fresh)
                            .unwrap(),
                        Some(if chain.iter().any(|(id, _)| *id == entry.action) { entry.action } else { created.0 }),
                    );
                    assert_eq!(third_row().mounted_receive_archive(&third_selection, &fresh), Ok(true));
                    for (fault, expected) in HISTORY_MOUNT_ANSWERS {
                        let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                            third_row().mounted_receive_archive(&third_selection, &fresh)
                        });
                        assert!(reached);
                        assert_eq!(refused, Err(expected), "before a rotation, {fault:?}");
                        let (refused, reached) = with_history_mount_fault_for_test(fault, 0, || {
                            third_row().selected_discovered_target(&third_selection, &page, entry.action, &fresh)
                        });
                        assert!(reached);
                        assert_eq!(refused.err(), Some(expected), "a discovered target, {fault:?}");
                    }
                    // The sweep repeats a lookup that only met a busy archive.
                    // Anything else would end the turn and count against the page.
                    for (fault, expected) in ARCHIVE_STEP_ANSWERS {
                        let (refused, reached) = with_display_fault_for_test(fault, || {
                            third_row().selected_discovered_target(&third_selection, &page, entry.action, &fresh)
                        });
                        assert!(reached, "{fault:?}");
                        assert_eq!(refused.err(), Some(expected), "a discovered record, {fault:?}");
                        let (refused, reached) = with_display_fault_for_test(fault, || {
                            third_row().selected_archive_target_data(&third_selection, channel, entry.action, &fresh)
                        });
                        assert!(reached, "{fault:?}");
                        assert_eq!(refused.err(), Some(expected), "a saved target, {fault:?}");
                    }
                    discovered.push((entry.action, entry.ordinal));
                    if discovered.len() == 2 {
                        refuse_late_request(&mut third_rng);
                        let (covered, request) = third_row().prepare_uncovered_discovered_prefix(
                            &third_selection, &page, 0, fresh.clone(), &mut third_rng,
                        ).unwrap();
                        assert_eq!(covered.map(std::num::NonZeroUsize::get), Some(2));
                        assert!(request.is_none(), "the first unknown waits for its own next turn");
                        let (covered, request) = third_row().prepare_uncovered_discovered_prefix(
                            &third_selection, &page, 2, fresh.clone(), &mut third_rng,
                        ).unwrap();
                        assert!(covered.is_none());
                        prepared_next = Some(request.expect("the first unknown gets an exact request"));
                    }
                    if entry.action == deepest {
                        assert!(third_row().prepare_uncovered_discovered_original(
                            &third_selection, &page, entry.action, fresh.clone(), &mut third_rng,
                        ).unwrap().is_none(), "a selected original satisfies the same live offer");
                        last_stage = Some(stage);
                    }
                }
                assert_eq!(discovered, [created, edited, deleted].into_iter().chain(chain.iter().copied()).collect::<Vec<_>>());
                let (covered, request) = third_row().prepare_uncovered_discovered_prefix(
                    &third_selection, &page, 0, fresh.clone(), &mut third_rng,
                ).unwrap();
                assert_eq!(covered.map(std::num::NonZeroUsize::get), Some(3));
                assert!(request.is_none(), "one turn checks at most three offers from this page");
                assert!(third_row()
                    .prepare_history_continuation(&third_selection, &page, fresh.clone(), &mut third_rng)
                    .unwrap().is_none());

                // Two more posts take the outbox past one page. The old page
                // keeps the end it proved, so only a refresh can reach them.
                let [_, newest] = [0xe8, 0xe9].map(|nonce: u8| {
                    let body = Body::Create { text: format!("Written after the first page {nonce}"), reply_to: None };
                    let draft = V2MemberSignRequest { token: [nonce; 32], body: &body, ..offline };
                    assert_eq!(
                        recovered_row().prepare_member_save(
                            &selection, V2MemberSignRequest { ..draft }, &fresh, &mut history_rng,
                        ),
                        Ok(V2MemberSaveOutcome::Ready),
                    );
                    let mut prepared = Some(recovered_row()
                        .finish_member_admission(selection.clone(), draft.token, &fresh)
                        .unwrap());
                    let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                        &mut prepared, &fresh, MemberSaveNativeAdmission::new((), fresh.clone()),
                    ).unwrap();
                    assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                    recovered_row()
                        .lookup_saved_member(&selection, &draft, &fresh, &mut history_rng)
                        .unwrap().unwrap().0
                });
                let step = |page: &crate::store::NativeTextJoinedHistoryPage,
                            start: Option<u64>,
                            rng: &mut rand_chacha::ChaCha20Rng| {
                    third_row().prepare_own_history_step(&third_selection, page, start, fresh.clone(), rng)
                };
                assert_eq!(page.own_span(), Some((0, 8, 8)));
                for start in [8, 9] {
                    assert!(matches!(
                        step(&page, Some(start), &mut third_rng),
                        Err(V2MemberSaveRefusal::Stale)
                    ), "a window must start before the end this page proved");
                }
                let refresh = step(&page, None, &mut third_rng).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(refresh.receive(), serve(&mut service, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let refreshed = third_row()
                    .open_history_response(&third_selection, reply.unwrap(), &fresh)
                    .unwrap();
                assert_eq!(refreshed.own_span(), Some((0, 8, 10)));
                let window = step(&refreshed, Some(2), &mut third_rng).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(window.receive(), serve(&mut service, &mut history_rng))
                }).await.unwrap();
                served.unwrap();
                let latest = third_row()
                    .open_history_response(&third_selection, reply.unwrap(), &fresh)
                    .unwrap();
                assert_eq!(latest.own_span(), Some((2, 10, 10)));
                let entries = latest.data().unwrap().entries();
                assert_eq!(entries.len(), 8);
                assert_eq!((entries[0].ordinal, entries[0].action), (2, deleted.0));
                assert_eq!((entries[7].ordinal, entries[7].action), (9, newest));
                assert!(matches!(
                    step(&refreshed, Some(10), &mut third_rng),
                    Err(V2MemberSaveRefusal::Stale)
                ), "a refresh moves the end and still cannot be passed");

                third_selection.replace_history_contact_for_test(provider, third_own);
                third_selection.replace_history_contact_for_test(provider, own_add);
                assert!(page.data().is_none(), "reapproval revived an old page");
                for start in [None, Some(2)] {
                    assert!(matches!(
                        step(&refreshed, start, &mut third_rng),
                        Err(V2MemberSaveRefusal::Stale)
                    ), "a withdrawn approval ends every step from its pages");
                }
                assert!(matches!(third_row().prepare_uncovered_discovered_prefix(
                    &third_selection, &page, 0, fresh.clone(), &mut third_rng,
                ), Err(V2MemberSaveRefusal::Stale)), "covered rows cannot advance a retired page");
                assert!(matches!(third_row().prepare_uncovered_discovered_original(
                    &third_selection, &page, deepest, fresh.clone(), &mut third_rng,
                ), Err(V2MemberSaveRefusal::Stale)), "reapproval must not cover an expired offer");
                assert_eq!(
                    third_row().select_discovered_archive(&last_stage.unwrap(), &fresh, &mut third_rng),
                    Err(V2MemberSaveRefusal::Stale),
                    "a fresh native capture cannot reuse the retired original approval",
                );
                drop((page, refreshed, latest, service));

                // Reverse the author and recipient without bringing the
                // founder back. C resolves the parent from its received
                // archive, while B resolves it from its own saved outbox.
                let body = Body::Create { text: "A reply from the other member".into(), reply_to: Some(deepest) };
                let parents = [deepest];
                let returned = || V2MemberSignRequest {
                    token: [0xe2; 32], body: &body, parents: &parents, ..offline
                };
                assert_eq!(
                    third_row().prepare_member_save(&third_selection, returned(), &fresh, &mut third_rng),
                    Ok(V2MemberSaveOutcome::Ready),
                );
                let mut prepared = Some(third_row()
                    .finish_member_admission(third_selection.clone(), returned().token, &fresh)
                    .unwrap());
                let job = NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
                    &mut prepared, &fresh, MemberSaveNativeAdmission::new((), fresh.clone()),
                ).unwrap();
                assert_eq!(job.run(), MemberSaveJobReport::SavedLocal);
                let (action, ordinal) = third_row()
                    .lookup_saved_member(&third_selection, &returned(), &fresh, &mut third_rng)
                    .unwrap().unwrap();
                let contact = catcoms_sync::V2MemberContactData::decode(&contact).unwrap();
                let author = catcoms_rt::PeerId::new(*blake3::hash(contact.address_data().0).as_bytes());
                let mut provider = third_row().attach_dependency_provider(&third_selection, fresh.clone()).unwrap();
                let serve_return = async |provider: &mut crate::store::NativeTextJoinedDependencyProvider,
                                          rng: &mut rand_chacha::ChaCha20Rng| {
                    let request = provider.next().await.expect("reverse history request");
                    third_row().serve_dependency_request(&third_selection, channel, request, fresh.clone(), rng)
                };
                // C can advertise B's exact received originals back to B.
                // A clean own reply covers this sweep entry without treating
                // B as having installed a received copy. Delete still needs
                // the normal archive path in case a Create was retained there.
                third_row()
                    .prepare_member_contact(&third_selection, &member_contact, host, fresh.clone())
                    .unwrap().connect(&scheduler).await.unwrap();
                assert!((0..=256).any(|_| third_row()
                    .maintain_archive_relay_catalogue(&third_selection, channel, &fresh).unwrap()));
                let echo = recovered_row().prepare_archive_history_exchange(
                    &selection, channel, author, fresh.clone(), &mut history_rng,
                ).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(echo.receive(), serve_return(&mut provider, &mut third_rng))
                }).await.unwrap();
                served.unwrap();
                let echo = recovered_row().open_history_response(
                    &selection, reply.unwrap(), &fresh,
                ).unwrap();
                assert_eq!(recovered_row().covers_discovered_own_create(
                    &selection, &echo, deepest, &fresh,
                ), Ok(true));
                assert_eq!(recovered_row().covers_discovered_own_create(
                    &selection, &echo, edited.0, &fresh,
                ), Ok(false));
                assert_eq!(recovered_row().covers_discovered_own_create(
                    &selection, &echo, deleted.0, &fresh,
                ), Ok(false));
                assert_eq!(recovered_row().selected_discovered_target(
                    &selection, &echo, deepest, &fresh,
                ), Ok(None));
                assert!(recovered_row().prepare_uncovered_discovered_original(
                    &selection, &echo, deepest, fresh.clone(), &mut history_rng,
                ).unwrap().is_none(), "an eligible own Create still covers the live offer");
                for mutation in [edited.0, deleted.0] {
                    assert!(recovered_row().prepare_uncovered_discovered_original(
                        &selection, &echo, mutation, fresh.clone(), &mut history_rng,
                    ).unwrap().is_some(), "local edits and deletes do not cover archive custody");
                }
                assert!(echo.is_current_cached());
                for start in [None, Some(0)] {
                    assert!(matches!(recovered_row().prepare_own_history_step(
                        &selection, &echo, start, fresh.clone(), &mut history_rng,
                    ), Err(V2MemberSaveRefusal::Stale)), "an archive page has no own-outbox step");
                }
                drop(echo);
                let exchange = recovered_row().prepare_history_exchange(
                    &selection, channel, author, fresh.clone(), &mut history_rng,
                ).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    let serve = async {
                        let mut incoming = Some(provider.next().await.unwrap());
                        let busy = third_row().hold_history_runtime_for_test(|preparation| {
                            preparation.serve_retained_dependency_request(
                                &third_selection, channel, &mut incoming, fresh.clone(), &mut third_rng,
                            )
                        });
                        assert_eq!(busy, Err(V2MemberSaveRefusal::Busy));
                        assert!(incoming.as_ref().unwrap().current_data().is_some());
                        let served = third_row().serve_retained_dependency_request(
                            &third_selection, channel, &mut incoming, fresh.clone(), &mut third_rng,
                        );
                        assert!(incoming.is_none());
                        served
                    };
                    tokio::join!(exchange.receive(), serve)
                }).await.unwrap();
                served.unwrap();
                let mut paid = Some(reply.unwrap());
                let busy = recovered_row().hold_history_runtime_for_test(|preparation| {
                    preparation.open_retained_history_response(&selection, &mut paid, &fresh)
                });
                assert!(matches!(busy, Err(V2MemberSaveRefusal::Busy)));
                assert!(paid.as_ref().unwrap().is_current_cached());
                let page = recovered_row()
                    .open_retained_history_response(&selection, &mut paid, &fresh)
                    .unwrap();
                assert!(paid.is_none());
                assert_eq!(page.data().unwrap().entries()[0].action, action);
                assert_eq!(page.data().unwrap().entries()[0].ordinal, ordinal);
                let exchange = recovered_row().prepare_discovered_original(
                    &selection, &page, action, fresh.clone(), &mut history_rng,
                ).unwrap();
                let (reply, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(exchange.receive(), serve_return(&mut provider, &mut third_rng))
                }).await.unwrap();
                served.unwrap();
                let mut stage = recovered_row().prepare_discovered_archive(
                    &selection, reply.unwrap(), fresh.clone(),
                ).unwrap().unwrap();
                let signed = third_row()
                    .read_member_dependency(&third_selection, channel, action, &fresh, &mut third_rng)
                    .unwrap().unwrap();
                assert_eq!(stage.original_digest_for_test(), blake3::hash(signed.original_bytes()));
                drop(signed);
                assert!(!recovered_row().advance_discovered_archive(&mut stage, &fresh, &mut history_rng).unwrap());
                assert!(recovered_row().advance_discovered_archive(&mut stage, &fresh, &mut history_rng).unwrap());
                assert!(recovered_row().select_discovered_archive(&stage, &fresh, &mut history_rng).unwrap().is_some());
                returned_reply = Some((action, deepest));
            }
            let indexed_old_page = if matches!(successor, MountedSuccessor::IndexedRelay(_)) {
                let fetch = *indexed_originals.last().unwrap();
                let mut expected = indexed_originals;
                expected.push((founder_archived.unwrap(), founder_archive_digest.unwrap()));
                expected.push(founder_archive_edit.unwrap());
                expected.sort_unstable_by_key(|entry| entry.0);
                assert_eq!(expected.len(), 17);
                assert!(expected.windows(2).all(|pair| pair[0].0 < pair[1].0));
                let contact = catcoms_sync::V2MemberContactData::decode(&contact).unwrap();
                let peer = catcoms_rt::PeerId::new(*blake3::hash(contact.address_data().0).as_bytes());
                let (page, late) = Box::pin(indexed_relay::exercise(indexed_relay::Context {
                    provider: third_row, requester: recovered_row,
                    provider_row: &third_selection, requester_row: &selection,
                    channel, peer, expected: &expected, fetch, caller: &fresh,
                    provider_rng: &mut third_rng, requester_rng: &mut history_rng,
                    live_receive: live_receive.as_mut().unwrap(),
                })).await;
                expected.push(late);
                expected.sort_unstable_by_key(|entry| entry.0);
                let head = std::fs::read(third_dir.path().join(
                    crate::store::persistence::governance_layout::joined::shared_history::DIRECTORY_NAME,
                ).join(crate::store::persistence::v2_shared_history::INDEXED_HEAD_NAME)).unwrap();
                Some((page, expected, head))
            } else { None };
            let recipient = third_row()
                .inspect_registration(&invite_two, third_token, &fresh)
                .unwrap()
                .unwrap();
            drop(live_receive);
            let retire = async |sources: &Owner| {
                let mut retirement = sources.prepare_retirement().unwrap();
                tokio::time::timeout(Duration::from_secs(8), async {
                    while retirement.try_retire().unwrap()
                        == crate::store::NativeTextSourceRetirementStatus::Pending
                    {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("the original joined source and transport drained");
            };
            for sources in [&mounted_sources, &third] {
                retire(sources).await;
            }
            if let Some((page, _, _)) = &indexed_old_page {
                assert!(!page.original_connection_live_for_test(), "the actual old TCP generation drained, independently of the row flag");
                assert!(!page.is_current_cached(), "actual original row/route retirement cancels the parked page");
                // Whole-source retirement intentionally closes the factory
                // before a fresh row preparation can be obtained. The normal
                // command() fixture unwraps that positive factory, so using it
                // here would panic before reaching the continuation check.
                // Reprove the same vault and independently live UI, then pin
                // the actual Source refusal and preserved outer custody.
                assert!(mounted_sources.is_from_original_vault_cached(&mounted_vault));
                assert!(!mounted_sources.scope.is_open());
                let mut candidate = mounted_vault.capture_ui(7, budget.prepare().unwrap()).finish().unwrap();
                let mut ui = Some(mounted_vault.admit_ui(&mut candidate).unwrap());
                mounted_vault.require_ui(ui.as_ref().unwrap()).unwrap();
                assert!(mounted_vault.bind_native_source_command(&mut ui).is_err(),
                    "a live UI cannot mint a command for the permanently closed original Sources");
                assert!(ui.is_some(), "refusal preserves the same paid caller capture for outside-guard disposal");
            }
            drop((mounted_sources, mounted_vault, third, third_vault));
            let storage = open_holder(dir.path(), &mut history_rng, range_holder);
            assert_eq!(
                storage.recovered_join_registration_data().unwrap(),
                Some(registration)
            );
            let mut next = storage
                .bind_recovered_native_runtime(
                    rand_chacha::ChaCha20Rng::seed_from_u64(seed + 4),
                    Box::new(catcoms_rt::SystemClock),
                    &fresh,
                )
                .ok()
                .unwrap();
            assert_eq!(
                next.complete_recovery(&fresh).unwrap(),
                (expected, own_add, 2)
            );
            let (reopened_vault, reopened_sources) = next
                .into_recovered_native_sources(
                    (
                        Arc::new(AtomicU64::new(7)),
                        Arc::new(AtomicU64::new(7)),
                        Arc::new(AtomicBool::new(false)),
                    ),
                    budget.clone(),
                    &policy(),
                    &fresh,
                )
                .unwrap();
            let reopened_row =
                || reopened_sources.capture_joined_selection(command(&reopened_vault, &budget));
            let current = reopened_row().select_registered(&fresh).unwrap();
            assert_eq!(
                current.member_outbox_context_id_data(),
                original_member_outbox
            );
            for (draft, identity) in [(offline, created), (edit, edited), (delete, deleted)] {
                assert_eq!(
                    reopened_row()
                        .lookup_saved_member(&current, &draft, &fresh, &mut history_rng)
                        .unwrap(),
                    Some(identity)
                );
            }
            if let Some((action, parent)) = returned_reply {
                let projection = reopened_row().archived_message_projection(
                    &current, channel, action, fresh.clone(), &mut history_rng,
                ).unwrap().unwrap();
                assert!(projection.with_publication(|view| matches!(
                    view,
                    GuardedProjection::Visible { create, text, reply_to: Some(deepest), .. }
                        if *create == action && *deepest == parent && text == "A reply from the other member"
                )).unwrap());
            }
            drop(current);

            let registered_stage = matches!(
                successor,
                MountedSuccessor::IndexedRelay(IndexedRelayFixture::Ranges)
            ).then(|| {
                use crate::store::critical_namespaces::Slot;
                let current = third_dir.path().join(Slot::Current.name());
                let stage = third_dir.path().join(Slot::Stage.name());
                let current_bytes = std::fs::read(&current).unwrap();
                assert!(!stage.exists());
                // Exercise the registered-A1 cold path with its actual
                // settled Welcome, Index, archive Head and duplicate Stage.
                std::fs::write(&stage, &current_bytes).unwrap();
                (current, stage, current_bytes)
            });
            use crate::store::NativeTextJoinedStorage;
            let open = match successor {
                MountedSuccessor::IndexedRelay(IndexedRelayFixture::Ranges) =>
                    NativeTextJoinedStorage::open_for_ranges_native_startup,
                MountedSuccessor::IndexedRelay(IndexedRelayFixture::Action) =>
                    NativeTextJoinedStorage::open_for_indexed_native_startup,
                _ => NativeTextJoinedStorage::open_for_native_startup,
            };
            let storage = open(third_dir.path(), SECRET, &mut third_rng, current_policy()).unwrap();
            if let Some((current, stage, before)) = registered_stage {
                assert_eq!(std::fs::read(current).unwrap(), before);
                assert!(!stage.exists(), "the original indexed startup must retire its duplicate Stage");
            }
            assert_eq!(
                storage.recovered_join_registration_data().unwrap(),
                Some(recipient)
            );
            let mut next = storage
                .bind_recovered_native_runtime(third_rng.clone(), Box::new(SystemClock), &fresh)
                .ok()
                .unwrap();
            assert_eq!(
                next.complete_recovery(&fresh).unwrap(),
                (third_head, third_own, third_epoch)
            );
            let (vault, sources) = next
                .into_recovered_native_sources(
                    (
                        Arc::new(AtomicU64::new(7)),
                        Arc::new(AtomicU64::new(7)),
                        Arc::new(AtomicBool::new(false)),
                    ),
                    third_budget.clone(),
                    &policy(),
                    &fresh,
                )
                .unwrap();
            let recipient_row = || sources.capture_joined_selection(command(&vault, &third_budget));
            let current = recipient_row().select_registered(&fresh).unwrap();
            if let Some((old, originals, head)) = &indexed_old_page {
                assert!(!old.is_current_cached(), "cold same-label recovery cannot revive the old original route/page");
                assert_eq!(std::fs::read(third_dir.path().join(
                    crate::store::persistence::governance_layout::joined::shared_history::DIRECTORY_NAME,
                ).join(crate::store::persistence::v2_shared_history::INDEXED_HEAD_NAME)).unwrap(), *head);
                for (action, _) in originals {
                    let target = if [edited.0, selected_edit.0, deleted.0].contains(action) { created.0 }
                        else if *action == founder_archive_edit.unwrap().0 { founder_archived.unwrap() }
                        else { *action };
                    assert_eq!(recipient_row().selected_archive_target_data(
                        &current, channel, *action, &fresh,
                    ).unwrap(), Some(target), "every exact selected signed original remains reachable after cold reopen");
                }
            }
            if !missed_history {
                let holder = reopened_row().select_registered(&fresh).unwrap();
                assert!(holder.history_peer_candidates().unwrap().is_empty());
                assert!(current.history_peer_candidates().unwrap().is_empty());
                let inbound = reopened_row().read_member_contact_approvals(&holder, &fresh).unwrap();
                let outbound = recipient_row().read_member_contact_approvals(&current, &fresh).unwrap();
                assert_eq!(inbound.len(), 1);
                assert_eq!(outbound.len(), 1);
                assert!(reopened_row().prepare_saved_member_contact(
                    &holder, &inbound, 0, fresh.clone(),
                ).unwrap().is_none());
                assert!(holder.history_peer_candidates().unwrap().is_empty());
                let scheduler = catcoms_discovery::EndpointDialScheduler::new(Default::default());
                let restored = recipient_row().prepare_saved_member_contact(
                    &current, &outbound, 0, fresh.clone(),
                ).unwrap().expect("the exact outbound route was retained");
                restored.connect(&scheduler).await.unwrap();
                // The outbound actor can finish before the inbound actor
                // publishes its own authenticated connection lease.
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        assert!(reopened_row().prepare_saved_member_contact(
                            &holder, &inbound, 0, fresh.clone(),
                        ).unwrap().is_none());
                        if holder.history_peer_candidates().unwrap().len() == 1 {
                            break;
                        }
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                }).await.expect("passive consent restores once the holder observes the inbound lease");
                assert_eq!(current.history_peer_candidates().unwrap().as_slice(), &[local_transport.0]);
                if let Some((old, _, _)) = &indexed_old_page {
                    assert!(!old.original_connection_live_for_test(), "same-peer cold reconnect never revives the old lease");
                    assert!(matches!(reopened_row().prepare_history_continuation(
                        &holder, old, fresh.clone(), &mut history_rng,
                    ), Err(V2MemberSaveRefusal::Stale)));
                }

                assert!((0..=256).any(|_| reopened_row()
                    .maintain_archive_relay_catalogue(&holder, channel, &fresh).unwrap()));
                let mut provider = reopened_row().attach_dependency_provider(&holder, fresh.clone()).unwrap();
                let request = recipient_row().prepare_archive_history_exchange(
                    &current, channel, local_transport.0, fresh.clone(), &mut third_rng,
                ).unwrap();
                let pending = async {
                    let request = provider.next().await.unwrap();
                    reopened_row().serve_dependency_request(&holder, channel, request, fresh.clone(), &mut history_rng)
                };
                let (response, served) = tokio::time::timeout(Duration::from_secs(10), async {
                    tokio::join!(request.receive(), pending)
                }).await.unwrap();
                served.unwrap();
                let page = recipient_row().open_history_response(&current, response.unwrap(), &fresh).unwrap();
                assert!((0..8).filter_map(|index| page.action_at(index)).any(|id| Some(id) == founder_archived));
                let exact = reopened_row().sign_member_contact(&holder, &fresh).unwrap();
                let late = recipient_row().prepare_member_contact(&current, &exact, host, fresh.clone())
                    .unwrap().connect_for_contact_approval(&scheduler, current.capture_contact_consent().unwrap()).await.unwrap();
                recipient_row().forget_member_contact_approvals(&current, &fresh, &mut third_rng).unwrap();
                assert_eq!(recipient_row().remember_member_contact(
                    &current, exact, late, &fresh, &mut third_rng,
                ), Err(V2MemberSaveRefusal::Stale));
                assert!(current.history_peer_candidates().unwrap().is_empty());
                assert!(!page.is_current_cached());
                assert!(matches!(recipient_row().prepare_saved_member_contact(
                    &current, &outbound, 0, fresh.clone(),
                ), Err(V2MemberSaveRefusal::Stale)));
                assert!(recipient_row().read_member_contact_approvals(&current, &fresh).unwrap().is_empty());
                let file = std::fs::read_dir(third_dir.path()).unwrap()
                    .map(|entry| entry.unwrap().path())
                    .find(|path| path.file_name().unwrap().to_string_lossy()
                        .starts_with("chat-v2-contact-approvals-"))
                    .expect("the exact optional contact record");
                let held = file.with_extension("held-contact");
                std::fs::rename(&file, &held).unwrap();
                std::fs::create_dir(&file).unwrap();
                assert!(recipient_row().forget_member_contact_approvals(
                    &current, &fresh, &mut third_rng,
                ).is_err());
                assert!(file.is_dir());
                std::fs::remove_dir(&file).unwrap();
                std::fs::rename(&held, &file).unwrap();
                let saved = std::fs::read(&file).unwrap();
                std::fs::write(&file, &saved[..25]).unwrap();
                assert!(recipient_row().read_member_contact_approvals(&current, &fresh).is_err());
                std::fs::write(&file, saved).unwrap();
            }
            let projection = recipient_row()
                .archived_message_projection(
                    &current,
                    channel,
                    created.0,
                    fresh.clone(),
                    &mut third_rng,
                )
                .unwrap()
                .unwrap();
            for original in [created.0, edited.0, selected_edit.0, deleted.0] {
                assert!(projection.archived_includes(original));
            }
            assert!(projection.with_publication(|view| matches!(
                view,
                GuardedProjection::Deleted { create, delete, certainty: ProjectionCertainty::Provisional }
                    if *create == created.0 && *delete == deleted.0
            )).unwrap());
            drop((projection, current));
            if !missed_history {
                let action = founder_archived.unwrap();
                let current = recipient_row().select_registered(&fresh).unwrap();
                let projection = recipient_row().archived_message_projection(
                    &current, channel, action, fresh.clone(), &mut third_rng,
                ).unwrap().unwrap();
                assert!(projection.with_publication(|view| matches!(
                    view, GuardedProjection::Visible { create, selected, text, .. }
                        if *create == action && *selected == founder_archive_edit.unwrap().0
                            && text == "The founder edited this before retiring"
                )).unwrap());
            }
            if let Some((deepest, _)) = chain.last() {
                let current = recipient_row().select_registered(&fresh).unwrap();
                let projection = recipient_row().archived_message_projection(
                    &current, channel, *deepest, fresh.clone(), &mut third_rng,
                ).unwrap().unwrap();
                assert!(projection.with_publication(|view| matches!(
                    view, GuardedProjection::Visible { create, text, .. }
                        if create == deepest && text == "Reply at depth 5"
                )).unwrap());
            }
            retire(&sources).await;
            retire(&reopened_sources).await;
            drop((reopened_sources, reopened_vault));
        }).await;
        return;
    }
    let (retire_receiver, signal) = tokio::sync::watch::channel(false);
    let prepare_receiver = recovered_row()
        .prepare_member_ingress(
            &selection,
            request().channel,
            RequestCancellation::new(signal, None),
        )
        .unwrap();
    assert_eq!(
        recovered_row()
            .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
            .unwrap(),
        saved,
        "the pending ingress must release native metadata before any queue or socket work"
    );
    let mut receiver = prepare_receiver.open().await.unwrap();
    retire_receiver.send_replace(true);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), receiver.next())
            .await
            .unwrap()
            .is_none()
    );
    drop(receiver);
    assert_eq!(
        recovered_row()
            .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
            .unwrap(),
        saved
    );
    if let Some((action, ordinal)) = saved {
        let changed_body = super::body("Changed payload on the saved token");
        let changed = V2MemberSignRequest {
            body: &changed_body,
            ..request()
        };
        assert!(matches!(
            recovered_row().prepare_member_save(&selection, changed, &fresh, &mut history_rng),
            Err(V2MemberSaveRefusal::Conflict)
        ));
        assert_eq!(
            recovered_row()
                .prepare_member_save(&selection, request(), &fresh, &mut history_rng)
                .unwrap(),
            crate::store::V2MemberSaveOutcome::Saved { action, ordinal }
        );
        let dependency = recovered_row()
            .read_member_dependency(
                &selection,
                request().channel,
                action,
                &fresh,
                &mut history_rng,
            )
            .unwrap()
            .unwrap();
        let delete_body = catcoms_replication::chat::Body::Delete { create: action };
        let next = crate::store::V2MemberSignRequest {
            token: [143; 32],
            channel: request().channel,
            body: &delete_body,
            parents: &[action],
            dependencies: &[crate::store::V2MemberDependency {
                action: dependency.action(),
                admission: dependency.receipt().admission,
            }],
        };
        let next_token = next.token;
        assert_eq!(
            recovered_row()
                .prepare_member_save(&selection, next, &fresh, &mut history_rng)
                .unwrap(),
            crate::store::V2MemberSaveOutcome::Ready
        );
        drop(dependency);
        let mut final_work = Some(
            recovered_row()
                .finish_member_admission(selection.clone(), next_token, &fresh)
                .unwrap(),
        );
        let job = crate::store::NativeTextJoinedMemberFinalPreparation::try_admit_member_save(
            &mut final_work,
            &fresh,
            crate::store::MemberSaveNativeAdmission::new((), fresh.clone()),
        )
        .unwrap();
        assert_eq!(job.run(), crate::store::MemberSaveJobReport::SavedLocal);
        assert_eq!(
            recovered_row()
                .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
                .unwrap(),
            saved
        );
        let head_path = outbox_path.join("head.bin");
        let head = std::fs::read(&head_path).unwrap();
        let (cancel, signal) = tokio::sync::watch::channel(false);
        let pending = recovered_row()
            .prepare_member_publication(
                &selection,
                RequestCancellation::new(signal, None),
                &mut history_rng,
            )
            .unwrap()
            .expect("the original saved action is still owed");
        assert_eq!(
            recovered_row()
                .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
                .unwrap(),
            saved,
            "the prepared network attempt leaves the physical metadata slot available"
        );
        cancel.send_replace(true);
        assert!(matches!(
            pending.submit().await,
            Err(catcoms_sync::SyncError::Publication(
                catcoms_rt::PublishOnceError::Revoked
            ))
        ));
        let offline = recovered_row()
            .prepare_member_publication(&selection, fresh.clone(), &mut history_rng)
            .unwrap()
            .expect("cancellation preserves debt on the original action");
        assert!(matches!(
            offline.submit().await,
            Err(catcoms_sync::SyncError::Publication(
                catcoms_rt::PublishOnceError::NoPeers
            ))
        ));
        assert_eq!(std::fs::read(&head_path).unwrap(), head);
        assert!(
            recovered_row()
                .prepare_member_publication(&selection, fresh.clone(), &mut history_rng)
                .unwrap()
                .is_some(),
            "the no-peers result preserves debt for a fresh attempt"
        );
        // Relay the exact ciphertext back through a second authenticated TCP
        // mesh. The relay forwards bytes and never acquires the MLS signer.
        use catcoms_net::{NativeChatMemberGossipError, NativeChatMemberGossipEvent};
        use catcoms_replication::chat::{
            ActionState, GuardedProjection, ProjectionCertainty, V2OrdinaryReceiveStatus,
        };
        use catcoms_rt::{MeshTransport as _, PublishOnceError, PublishSubmission, TransportEvent};
        tokio::time::timeout(std::time::Duration::from_secs(25), async {
            let (retire, signal) = tokio::sync::watch::channel(false);
            let live = RequestCancellation::new(signal, None);
            let channel = request().channel;
            let founder_archived = founder_archived.expect("the joined row saved a founder original before close");
            let from_reopened_archive = recovered_row()
                .archived_message_projection(&selection, channel, founder_archived, live.clone(), &mut history_rng)
                .unwrap().unwrap();
            assert!(from_reopened_archive.with_publication(|view| matches!(
                view, GuardedProjection::Visible { text, certainty: ProjectionCertainty::Provisional, .. }
                if text == "Original founder message over TCP"
            )).unwrap());
            drop(from_reopened_archive);
            let (mut receiver, topic) = loop {
                let prepared = recovered_row()
                    .prepare_member_ingress(&selection, channel, live.clone())
                    .unwrap();
                let topic = prepared.topic_for_test();
                match prepared.open().await {
                    Ok(receiver) => break (receiver, topic),
                    Err(NativeChatMemberGossipError::Busy) => tokio::task::yield_now().await,
                    Err(error) => panic!("fresh original receiver attachment: {error}"),
                }
            };
            let mut ledger = recovered_row()
                .prepare_member_ledger(&selection, channel, live.clone())
                .unwrap();
            assert!(ledger.prepare_message_projection(action).is_err());
            let (relay, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
            relay.subscribe(topic.clone()).await.unwrap();
            let peer = recovered_row().mesh_peer_name_for_test().unwrap();
            let address = format!("/ip4/127.0.0.1/tcp/{}/p2p/{peer}", local_transport.1);
            assert_eq!(
                relay.dial_outcome(address.parse().unwrap()).await.unwrap(),
                catcoms_rt::DialSubmission::Submitted
            );
            relay.wait_for_peer_connected(local_transport.0).await.unwrap();
            let receipt = loop {
                let transmission = recovered_row()
                    .prepare_member_publication(&selection, live.clone(), &mut history_rng)
                    .unwrap()
                    .expect("the first original is still pending");
                match transmission.submit().await {
                    Ok(Some(receipt)) => break receipt,
                    Err(catcoms_sync::SyncError::Publication(PublishOnceError::NoPeers)) => {
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                    _ => panic!("expected one acknowledgement for the first original"),
                }
            };
            let encrypted = loop {
                if let TransportEvent::Gossip { topic: arrived, from, data } =
                    relay.next_event().await.expect("the relay remains connected")
                {
                    assert_eq!(arrived, topic);
                    assert_eq!(from, local_transport.0);
                    break data;
                }
            };
            assert_eq!(
                relay.publish_once(topic.clone(), encrypted).await.unwrap(),
                PublishSubmission::Submitted
            );
            let Some(NativeChatMemberGossipEvent::Frame(frame)) = receiver.next().await else {
                panic!("expected the relayed original");
            };
            assert!(recovered_row().open_member_frame(&selection, channel + 1, &frame, &live).is_err());
            #[cfg(any(windows, target_os = "linux"))]
            {
                use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::MetadataWork;
                let index = only_named(dir.path(), "native-registry.bin");
                let parked = dir.path().join("original-gossip-registry-for-test");
                let substitute = || {
                    let (file, held) = (index.clone(), parked.clone());
                    let bytes = std::fs::read(&index).unwrap();
                    Box::new(move || {
                        std::fs::rename(&file, held).unwrap();
                        std::fs::write(&file, bytes).unwrap();
                    }) as Box<dyn FnOnce()>
                };
                let restore = || {
                    std::fs::remove_file(&index).unwrap();
                    std::fs::rename(&parked, &index).unwrap();
                };
                let (attempt, reached) = MetadataWork::after_joined_inventory_read_for_test(
                    substitute(),
                    || recovered_row().open_member_frame(&selection, channel, &frame, &live),
                );
                assert!(reached, "the original TCP frame reached the final registry proof");
                restore();
                assert!(matches!(attempt, Err(crate::store::V2MemberSaveRefusal::Unavailable)));
                let exact = recovered_row().open_member_frame(&selection, channel, &frame, &live).unwrap();
                assert_eq!(exact.action_id_data(), action);

                let mut stage_rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x77af);
                let (staged, reached) = MetadataWork::after_joined_inventory_read_for_test(
                    substitute(),
                    || recovered_row().stage_received_member_with_history(
                        &mut ledger, &exact, &live, &mut stage_rng,
                    ),
                );
                assert!(reached, "private staging checked the held registry before returning");
                restore();
                assert_eq!(staged, Err(crate::store::V2MemberSaveRefusal::Unavailable));
                let private = ledger.prepare_message_projection(action).unwrap();
                assert!(private.with_publication(|entry| {
                    matches!(entry, GuardedProjection::Held { create } if *create == action)
                }).unwrap());
                drop(private);
                assert!(recovered_row().archived_message_projection(
                    &selection, channel, action, live.clone(), &mut history_rng,
                ).unwrap().is_none());
                assert_eq!(
                    recovered_row().stage_received_member_with_history(&mut ledger, &exact, &live, &mut stage_rng).unwrap(),
                    V2OrdinaryReceiveStatus::Retained(ActionState::Valid),
                );
            }
            let (received, status) = recovered_row()
                .receive_member_frame(&mut ledger, &frame, &live)
                .unwrap();
            assert_eq!(received.action_id_data(), action);
            assert!(matches!(
                recovered_row().prepare_received_dependency_exchange(
                    &received, action, live.clone(), &mut history_rng,
                ),
                Err(crate::store::V2MemberSaveRefusal::Failed)
            ));
            assert_eq!(
                status,
                V2OrdinaryReceiveStatus::Retained(ActionState::Valid)
            );
            let prepared_history = recovered_row()
                .prepare_shared_history_record(&ledger, &received, &live, &mut history_rng)
                .unwrap();
            assert_eq!(prepared_history.action, action);
            assert_ne!(*prepared_history.manifest.as_bytes(), [0; 32]);
            assert!(!prepared_history.bundle.is_empty());
            drop(prepared_history);
            assert!(recovered_row()
                .archive_received_member(&ledger, &received, &live, &mut history_rng)
                .unwrap().is_some());
            let page = recovered_row()
                .archived_action_page(&selection, channel, None, 2, &live)
                .unwrap().unwrap();
            let mut expected = [action, founder_archived];
            expected.sort_unstable();
            assert_eq!(page.actions(), &expected);
            assert!(!page.has_more());
            drop(page);
            let archived = recovered_row()
                .archived_message_projection(&selection, channel, action, live.clone(), &mut history_rng)
                .unwrap().expect("independent paid replay over the actual archive");
            assert!(archived.with_publication(|view| matches!(
                view, GuardedProjection::Visible { text, certainty: ProjectionCertainty::Provisional, .. }
                if text == "Original joined message"
            )).unwrap());
            assert!(recovered_row()
                .archived_message_projection(&selection, channel + 1, action, live.clone(), &mut history_rng)
                .is_err());
            let result = ledger.prepare_message_projection(action).unwrap();
            assert!(result.with_publication(|view| matches!(
                view, GuardedProjection::Visible { text, certainty: ProjectionCertainty::Provisional, .. }
                if text == "Original joined message"
            )).unwrap());
            let front = recovered_row()
                .checkpoint_member_publication(&mut Some(receipt), &live, &mut history_rng)
                .unwrap();
            assert_eq!(front, ordinal + 1);
            assert_ne!(std::fs::read(&head_path).unwrap(), head);
            let (retire_publication, publication_scope) = tokio::sync::watch::channel(false);
            let receipt = recovered_row()
                .prepare_member_publication(
                    &selection, RequestCancellation::new(publication_scope, None), &mut history_rng,
                )
                .unwrap().expect("exact archived Delete is owed")
                .submit().await.unwrap().unwrap();
            let deleted_wire = loop {
                if let TransportEvent::Gossip { topic: arrived, from, data } =
                    relay.next_event().await.expect("the relay remains connected")
                {
                    assert_eq!(arrived, topic);
                    assert_eq!(from, local_transport.0);
                    break data;
                }
            };
            assert_eq!(relay.publish_once(topic, deleted_wire).await.unwrap(), PublishSubmission::Submitted);
            let Some(NativeChatMemberGossipEvent::Frame(frame)) = receiver.next().await else {
                panic!("expected the relayed Delete");
            };
            let (deleted, status) = recovered_row()
                .receive_member_frame(&mut ledger, &frame, &live)
                .unwrap();
            let delete_id = deleted.action_id_data();
            assert_eq!(deleted.projection_target_data(), action);
            assert_eq!(status, V2OrdinaryReceiveStatus::Retained(ActionState::Valid));
            assert!(!archived.archived_includes(delete_id));
            crate::store::persistence::governance_layout::joined::shared_history::fail_next_history_wal_write_for_test();
            assert!(recovered_row()
                .archive_received_member(&ledger, &deleted, &live, &mut history_rng)
                .is_err());
            assert!(archived.with_publication(|_| panic!("pre-delete archive projection escaped")).is_err());
            drop(archived);
            let archived = recovered_row()
                .archived_message_projection(&selection, channel, action, live.clone(), &mut history_rng)
                .unwrap().unwrap();
            assert!(archived.archived_includes(delete_id));
            assert!(archived.with_publication(|view| matches!(
                view, GuardedProjection::Deleted { create, certainty: ProjectionCertainty::Provisional, .. }
                if *create == action
            )).unwrap());
            let original_head = std::fs::read(&head_path).unwrap();
            retire_publication.send_replace(true);
            assert_eq!(
                recovered_row().checkpoint_member_publication(&mut Some(receipt), &live, &mut history_rng),
                Err(V2MemberSaveRefusal::Cancelled),
            );
            assert_eq!(std::fs::read(&head_path).unwrap(), original_head);
            let receipt = recovered_row()
                .prepare_member_publication(&selection, live.clone(), &mut history_rng)
                .unwrap().expect("the same Delete remains pending")
                .submit().await.unwrap().unwrap();
            assert_eq!(
                recovered_row().checkpoint_member_publication(&mut Some(receipt), &live, &mut history_rng).unwrap(),
                front + 1,
            );
            drop(deleted);
            let recovered_original = recovered_row()
                .read_member_dependency(&selection, channel, action, &live, &mut history_rng)
                .unwrap().expect("settled parents remain readable by exact ActionId");
            assert_eq!(recovered_original.receipt().action, action);
            drop(recovered_original);
            let mut replay = recovered_row()
                .prepare_member_ledger(&selection, channel, live.clone()).unwrap();
            assert!(replay.prepare_message_projection(action).is_err());
            assert_eq!(
                recovered_row().replay_saved_member_dependency(&mut replay, delete_id, &live, &mut history_rng).unwrap(),
                Some(V2OrdinaryReceiveStatus::Retained(ActionState::Valid))
            );
            assert!(replay.prepare_message_projection(action).unwrap().with_publication(|view| {
                matches!(view, GuardedProjection::Held { .. })
            }).unwrap());
            drop(replay);
            assert!(recovered_row().read_member_dependency(&selection, channel + 1, action, &live, &mut history_rng).is_err());
            let mut provider = recovered_row().attach_dependency_provider(&selection, live.clone()).unwrap();
            let malformed = relay.request_connected(
                local_transport.0,
                crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL,
                bytes::Bytes::from_static(&[catcoms_rt::CHAT_V2_DEPENDENCY_KIND, 1]),
            );
            let serve = async {
                let request = provider.next().await.expect("the mounted exact dependency lane");
                assert!(recovered_row()
                    .serve_dependency_request(&selection, channel, request, live.clone(), &mut history_rng)
                    .is_err());
            };
            let (reply, ()) = tokio::join!(malformed, serve);
            assert!(matches!(reply, Err(catcoms_rt::TransportError::NoResponse)));
            retire.send_replace(true);
            assert!(provider.next().await.is_none());
            assert!(archived.with_publication(|_| panic!("retired archived original escaped")).is_err());
            assert!(result.with_publication(|_| panic!("retired original view escaped")).is_err());
            assert!(!received.is_for_original_row_cached(&selection));
            // A new caller cannot revive an authenticated but retired frame.
            // Only a separate authorized history read can supply it again.
            let mut stage_rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x77b0);
            assert_eq!(
                recovered_row().stage_received_member_with_history(
                    &mut ledger, &received, &fresh, &mut stage_rng,
                ),
                Err(V2MemberSaveRefusal::Stale),
            );
        }).await.expect("bounded joined message and exact acknowledgement over native TCP");
    } else {
        assert!(recovered_row()
            .prepare_member_publication(&selection, fresh.clone(), &mut history_rng)
            .unwrap()
            .is_none());
        assert!(!outbox_path.exists());
        std::fs::create_dir(&outbox_path).unwrap();
        let damaged = outbox_path.join("head.bin");
        std::fs::write(&damaged, b"damaged").unwrap();
        assert!(recovered_row()
            .lookup_saved_member(&selection, &request(), &fresh, &mut history_rng)
            .is_err());
        assert!(recovered_row()
            .prepare_member_publication(&selection, fresh.clone(), &mut history_rng)
            .is_err());
        // A received frame that needs this outbox gets a final answer too.
        assert_eq!(
            recovered_row()
                .read_member_dependency(
                    &selection,
                    request().channel,
                    ActionId::from_bytes([0xb2; 32]),
                    &fresh,
                    &mut history_rng,
                )
                .err(),
            Some(V2MemberSaveRefusal::Failed)
        );
        assert_eq!(std::fs::read(&damaged).unwrap(), b"damaged");
    }
    assert!(selection.is_from_original_vault_cached(&mounted_vault));
    assert!(selection.same_original(&recovered_row().select_registered(&fresh).unwrap()));
    let host = std::net::Ipv4Addr::LOCALHOST.into();
    assert!(recovered_row()
        .prepare_reconnect(&selection, &invite, [62; 32], host, fresh.clone())
        .is_err());
    let (cancel_contact, contact_scope) = tokio::sync::watch::channel(false);
    let reconnect = recovered_row()
        .prepare_reconnect(
            &selection,
            &invite,
            token,
            host,
            RequestCancellation::new(contact_scope, None),
        )
        .unwrap();
    cancel_contact.send_replace(true);
    assert!(reconnect.connect(&scheduler).await.is_err());
    let close_joined = || {
        selection.close_original_cached();
        assert!(!selection.is_current_cached());
        assert!(recovered_row().select_registered(&fresh).is_err());
    };
    {
        drop(requests);
        let mut retirement = owner.prepare_retirement().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while retirement.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the original founder drained before the first Add was reopened");
        drop((retirement, row, owner, founder));
        let mut founder_rng = rand_chacha::ChaCha20Rng::seed_from_u64(0xe729);
        let cold = crate::store::NativeTextJoinedStorage::open_for_native_startup(
            founder_dir.path(),
            SECRET,
            &mut founder_rng,
            current_policy(),
        )
        .unwrap();
        let mut original = cold
            .prepare_recovered_founder()
            .unwrap_or_else(|(_, error)| panic!("the original founder refused: {error}"));
        assert_eq!(original.restore_first_add(&fresh).unwrap(), (head, epoch));
        assert!(original.prove_promoted_genesis(&fresh).is_err());
        let path =
            only_named(founder_dir.path(), "text.add.response.v2").with_file_name("head.bin");
        let parked = path.with_extension("held-after-restore");
        std::fs::rename(&path, &parked).unwrap();
        std::fs::copy(&parked, &path).unwrap();
        assert!(original.restore_first_add(&fresh).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(parked, path).unwrap();
        assert_eq!(original.restore_first_add(&fresh).unwrap(), (head, epoch));
        if let Some((mut expected, reply_id, reply_text, reply_topic, reply_wire)) = founder_reply {
            let channel = request().channel;
            let page = original
                .archived_action_page(channel, None, 8, &fresh)
                .unwrap()
                .unwrap();
            expected.sort_unstable();
            assert_eq!(page.actions(), &expected);
            if successor.is_none() {
                for (fault, expected) in ARCHIVE_STEP_ANSWERS {
                    let busy = expected == V2MemberSaveRefusal::Busy;
                    let (refused, reached) = with_display_fault_for_test(fault, || {
                        original.archived_action_page(channel, None, 8, &fresh)
                    });
                    assert!(reached, "list, {fault:?}");
                    let error = refused.expect_err("the archive step was refused");
                    assert_eq!(
                        matches!(error, AppError::ChatV2ArchiveBusy),
                        busy,
                        "list, {fault:?}"
                    );
                    let (refused, reached) = with_display_fault_for_test(fault, || {
                        original.archived_message_projection(
                            channel,
                            reply_id,
                            &fresh,
                            &mut founder_rng,
                        )
                    });
                    assert!(reached, "body, {fault:?}");
                    let error = refused.expect_err("the archive step was refused");
                    assert_eq!(
                        matches!(error, AppError::ChatV2ArchiveBusy),
                        busy,
                        "body, {fault:?}"
                    );
                }
            }
            let archived = original
                .archived_message_projection(channel, reply_id, &fresh, &mut founder_rng)
                .unwrap()
                .unwrap();
            assert!(archived
                .with_publication(|view| matches!(
                    view, catcoms_replication::chat::GuardedProjection::Visible { text, .. }
                    if text == reply_text
                ))
                .unwrap());
            assert!(original
                .archived_message_projection(channel + 1, reply_id, &fresh, &mut founder_rng)
                .is_err());
            let (action, ordinal, topic) = founder_debt.expect("unsent original founder action");
            let exact_body = super::body("Founder action saved before the process closed");
            let retry = V2MemberSignRequest {
                channel,
                token: [146; 32],
                body: &exact_body,
                parents: &[],
                dependencies: &[],
            };
            if successor.is_none() {
                // The lookup selects its founder twice before it reads the
                // outbox, twice around that read and twice after it. A registry
                // that is held at any of them asks for a retry.
                use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::SourceWork;
                for earlier in 0..6 {
                    let (refused, reached) =
                        SourceWork::with_held_founder_registry_for_test(earlier, || {
                            original.lookup_saved_member(&retry, &fresh, &mut founder_rng)
                        });
                    assert!(reached, "selection {earlier}");
                    assert_eq!(
                        refused,
                        Err(V2MemberSaveRefusal::Busy),
                        "selection {earlier}"
                    );
                }
                // A page of the founder's own messages selects it at the same
                // six points.
                let latest = MemberHistoryRead::Latest { maximum: 8 };
                for earlier in 0..6 {
                    let (refused, reached) =
                        SourceWork::with_held_founder_registry_for_test(earlier, || {
                            original.read_own_history(latest, &fresh, &mut founder_rng)
                        });
                    assert!(reached, "own page, selection {earlier}");
                    assert_eq!(
                        refused.err(),
                        Some(V2MemberSaveRefusal::Busy),
                        "own page, selection {earlier}"
                    );
                }
                let page = original
                    .read_own_history(latest, &fresh, &mut founder_rng)
                    .unwrap();
                assert!(!page.items().is_empty());
            }
            assert_eq!(
                original
                    .lookup_saved_member(&retry, &fresh, &mut founder_rng)
                    .unwrap(),
                Some((action, ordinal))
            );
            let altered_body = super::body("Changed text for the same token");
            let altered = V2MemberSignRequest {
                body: &altered_body,
                ..retry
            };
            assert_eq!(
                original.lookup_saved_member(&altered, &fresh, &mut founder_rng),
                Err(V2MemberSaveRefusal::Conflict)
            );
            let other_token = V2MemberSignRequest {
                token: [247; 32],
                ..retry
            };
            assert_eq!(
                original
                    .lookup_saved_member(&other_token, &fresh, &mut founder_rng)
                    .unwrap(),
                None
            );
            original.bind_original_tcp(&fresh).unwrap();
            recovered_row()
                .prepare_reconnect(&selection, &invite, token, host, fresh.clone())
                .unwrap()
                .connect(&scheduler)
                .await
                .unwrap();
            let lane = original.runtime_dependency_lane().unwrap();
            let mut requests = lane
                .try_attach(Arc::new(DependencyTestScope(fresh.clone())))
                .unwrap();
            let exchange = recovered_row()
                .prepare_dependency_exchange(
                    &selection,
                    channel,
                    invite.connected_peer_data(),
                    action,
                    fresh.clone(),
                    &mut history_rng,
                )
                .unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(8), async {
                let serve = async {
                    let incoming = requests
                        .next()
                        .await
                        .expect("the reopened founder has the original connected request");
                    let reply = original
                        .prepare_dependency_reply(channel, &incoming, &fresh, &mut founder_rng)
                        .unwrap();
                    incoming
                        .respond(
                            reply.wire,
                            Arc::new(DependencyTestScope(
                                reply.observation.constrain(fresh.clone()),
                            )),
                            Arc::new(()),
                        )
                        .unwrap();
                    reply.fee
                };
                let (response, payment) = tokio::join!(exchange.receive(), serve);
                let exact = recovered_row()
                    .open_dependency_response(&selection, response.unwrap(), &fresh)
                    .unwrap()
                    .unwrap();
                assert_eq!(exact.action_id_data(), action);
                drop(payment);
            })
            .await
            .expect("the authentic recovered founder can answer the reopened joined member");
            drop(requests);
            close_joined();
            let (cancelled, signal) = tokio::sync::watch::channel(false);
            let pending = original
                .prepare_member_publication(
                    RequestCancellation::new(signal, None),
                    &mut founder_rng,
                )
                .unwrap()
                .unwrap();
            cancelled.send_replace(true);
            assert!(matches!(
                pending.submit().await,
                Err(catcoms_sync::SyncError::Publication(
                    catcoms_rt::PublishOnceError::Revoked
                )),
            ));
            let (probe, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
            let address = invite.direct_address_data(std::net::Ipv4Addr::LOCALHOST.into());
            let peer = invite.connected_peer_data();
            probe.subscribe(topic.clone()).await.unwrap();
            let (stop, scope) = tokio::sync::watch::channel(false);
            let mut cold_receiver = original
                .prepare_member_ingress(channel, RequestCancellation::new(scope, None))
                .unwrap()
                .open()
                .await
                .unwrap();
            let mut retirement = mounted_sources.prepare_retirement().unwrap();
            let mut phase = "draining the previous joined transport";
            let (receipt, wire) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
                while retirement.try_retire().unwrap()
                    == crate::store::NativeTextSourceRetirementStatus::Pending
                {
                    tokio::task::yield_now().await;
                }
                phase = "connecting the probe";
                assert_eq!(
                    probe.dial_outcome(address.parse().unwrap()).await.unwrap(),
                    catcoms_rt::DialSubmission::Submitted,
                );
                probe.wait_for_peer_connected(peer).await.unwrap();
                // Submitted is local acceptance. Until the old route is gone,
                // it might be the only subscribed recipient of this publish.
                phase = "waiting for the probe to be the founder's only peer";
                loop {
                    let connected = original.connections_for_test().unwrap();
                    if matches!(connected.as_slice(), [only] if only.peer == probe.local_peer()) {
                        break;
                    }
                    SystemClock.sleep(Duration::from_millis(20)).await;
                }
                phase = "waiting for the probe's subscription";
                let receipt = loop {
                    let debt = original
                        .prepare_member_publication(fresh.clone(), &mut founder_rng)
                        .unwrap()
                        .expect("cancellation leaves the same founder debt");
                    match debt.submit().await {
                        Ok(Some(accepted)) => break accepted,
                        Err(catcoms_sync::SyncError::Publication(
                            catcoms_rt::PublishOnceError::NoPeers,
                        )) => SystemClock.sleep(Duration::from_millis(20)).await,
                        other => panic!(
                            "the restarted founder did not submit its original debt: {other:?}"
                        ),
                    }
                };
                phase = "waiting for the probe to receive the submitted action";
                loop {
                    match probe.next_event().await {
                        Some(catcoms_rt::TransportEvent::Gossip {
                            topic: received,
                            from,
                            data,
                        }) => {
                            assert_eq!(received, topic);
                            assert_eq!(from, peer);
                            break (receipt, data);
                        }
                        Some(_) => {}
                        None => {
                            panic!("the probe closed after the founder submitted its original debt")
                        }
                    }
                }
            })
            .await
            .unwrap_or_else(|_| panic!("restarted founder publication timed out while {phase}"));
            assert_eq!(
                original
                    .opened_action_for_test(channel, &topic, &wire)
                    .unwrap(),
                action
            );
            if successor.is_none() {
                use crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::SourceWork;
                let mut receipt = Some(receipt);
                // A receipt that was cancelled is refused for good. It stays
                // in the slot, so the slot alone never promises another try.
                let (end_sent, ended) = tokio::sync::watch::channel(true);
                let live = receipt
                    .as_mut()
                    .unwrap()
                    .replace_signal_for_test(RequestCancellation::new(ended, None));
                let refused =
                    original.checkpoint_member_publication(&mut receipt, &fresh, &mut founder_rng);
                assert!(!matches!(
                    refused,
                    Ok(_) | Err(AppError::ChatV2RegistryBusy)
                ));
                receipt
                    .as_mut()
                    .expect("a cancelled receipt stays with its caller")
                    .replace_signal_for_test(live);
                drop(end_sent);
                // The first three selections come before the checkpoint, so the
                // caller is told to try again and still holds the receipt.
                for earlier in 0..3 {
                    let (refused, reached) =
                        SourceWork::with_held_founder_registry_for_test(earlier, || {
                            original.checkpoint_member_publication(
                                &mut receipt,
                                &fresh,
                                &mut founder_rng,
                            )
                        });
                    assert!(reached, "selection {earlier}");
                    assert!(
                        matches!(refused, Err(AppError::ChatV2RegistryBusy)),
                        "selection {earlier}"
                    );
                    assert!(receipt.is_some(), "selection {earlier}");
                }
                // The last one comes after the checkpoint was written. The
                // receipt is used up, so nothing may promise another try.
                let (refused, reached) = SourceWork::with_held_founder_registry_for_test(3, || {
                    original.checkpoint_member_publication(&mut receipt, &fresh, &mut founder_rng)
                });
                assert!(reached);
                assert!(!matches!(
                    refused,
                    Ok(_) | Err(AppError::ChatV2RegistryBusy)
                ));
                assert!(receipt.is_none());
            } else {
                assert_eq!(
                    original
                        .checkpoint_member_publication(&mut Some(receipt), &fresh, &mut founder_rng)
                        .unwrap(),
                    ordinal + 1
                );
            }
            // Either way the checkpoint is on disk and nothing is owed.
            assert!(original
                .prepare_member_publication(fresh.clone(), &mut founder_rng)
                .unwrap()
                .is_none());
            assert_eq!(
                original
                    .lookup_saved_member(&retry, &fresh, &mut founder_rng)
                    .unwrap(),
                Some((action, ordinal))
            );
            assert_eq!(reply_topic, topic);
            let mut damaged = reply_wire.to_vec();
            *damaged.last_mut().unwrap() ^= 1;
            let (damaged, original_frame) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
                let mut frames = Vec::new();
                for packet in [bytes::Bytes::from(damaged), reply_wire] {
                    loop {
                        match probe.publish_once(reply_topic.clone(), packet.clone()).await {
                            Ok(catcoms_rt::PublishSubmission::Submitted) => break,
                            Err(catcoms_rt::PublishOnceError::NoPeers) => {
                                SystemClock.sleep(Duration::from_millis(20)).await;
                            }
                            _ => panic!("expected the TCP probe to carry the joined ciphertext"),
                        }
                    }
                    let Some(catcoms_net::NativeChatMemberGossipEvent::Frame(frame)) = cold_receiver.next().await
                    else {
                        panic!("expected the recovered founder's original listener to receive the frame");
                    };
                    frames.push(frame);
                }
                (frames.remove(0), frames.remove(0))
            }).await.expect("bounded ordinary subscriber after the founder restarted");
            // A frame that fails authentication must never look worth repeating.
            assert!(!matches!(
                original.receive_member_frame(
                    &cold_receiver,
                    &damaged,
                    &TestArchiveAdmission,
                    &mut founder_rng
                ),
                Ok(_) | Err(AppError::ChatV2ArchiveBusy | AppError::ChatV2RegistryBusy)
            ));
            // This founder's own short account says nothing about the frame.
            let spent = original.spend_frame_credit_for_test();
            assert!(matches!(
                original.receive_member_frame(
                    &cold_receiver,
                    &original_frame,
                    &TestArchiveAdmission,
                    &mut founder_rng
                ),
                Err(AppError::ChatV2ArchiveBusy)
            ));
            drop(spent);
            // An account spent only at the archive write keeps the live message
            // and asks for the same frame again.
            let (busy, reached) = with_spent_archive_account_for_test(|| {
                original.receive_member_frame(
                    &cold_receiver,
                    &original_frame,
                    &TestArchiveAdmission,
                    &mut founder_rng,
                )
            });
            assert!(reached);
            let busy = busy.unwrap().unwrap();
            assert_eq!((busy.action, busy.archived), (reply_id, Some(false)));
            assert!(busy.archive_busy);
            let received = original
                .receive_member_frame(
                    &cold_receiver,
                    &original_frame,
                    &TestArchiveAdmission,
                    &mut founder_rng,
                )
                .unwrap()
                .expect("the recovered founder loaded its original signed reply and saved parent");
            assert_eq!(received.action, reply_id);
            assert_eq!(received.projection_target, reply_id);
            assert_eq!(received.archived, Some(true));
            assert!(!received.archive_busy);
            let live = original
                .read_member_projection(channel, reply_id, &fresh)
                .unwrap()
                .unwrap();
            assert!(live
                .with_publication(|view| matches!(
                    view, catcoms_replication::chat::GuardedProjection::Held { create }
                    if *create == reply_id
                ))
                .unwrap());
            let selected_reply = original
                .archived_message_projection(channel, reply_id, &fresh, &mut founder_rng)
                .unwrap()
                .unwrap();
            assert!(selected_reply
                .with_publication(|view| matches!(
                    view, catcoms_replication::chat::GuardedProjection::Visible { text, .. }
                    if text == reply_text
                ))
                .unwrap());
            drop(selected_reply);
            stop.send_replace(true);
            assert!(original
                .receive_member_frame(
                    &cold_receiver,
                    &original_frame,
                    &TestArchiveAdmission,
                    &mut founder_rng
                )
                .is_err());
            assert!(live
                .with_publication(|_| panic!("a cancelled recovered receiver exposed a body"))
                .is_err());
            let vault = original
                .take_native_vault(
                    (
                        Arc::new(std::sync::atomic::AtomicU64::new(7)),
                        Arc::new(std::sync::atomic::AtomicU64::new(7)),
                        Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    ),
                    founder_budget.clone(),
                    &fresh,
                )
                .unwrap();
            let authentication = vault
                .prepare_native_authentication(founder_budget.prepare().unwrap())
                .verify(SECRET)
                .unwrap();
            assert!(authentication.is_for_original_vault(&vault));
            let command = command(&vault, &founder_budget);
            let pool = policy().pool;
            let key_owner = || {
                let payment = Arc::new(RuntimeMetadata {
                    pool: pool.clone(),
                    _debit: pool.try_reserve(ENTRY_BYTES).unwrap(),
                });
                catcoms_rt::NativeChatSourceOwner::for_trusted_source(&command.ui.command, payment)
                    .unwrap()
            };
            let native_owner = key_owner();
            original.sign_recovered_member_for_test(
                channel,
                &native_owner,
                &key_owner(),
                &command.ui.command,
                &fresh,
                &mut founder_rng,
            );
            let body = super::body("New founder message saved after the physical restart");
            let send = || V2MemberSignRequest {
                channel,
                token: [156; 32],
                body: &body,
                parents: &[],
                dependencies: &[],
            };
            let clock = catcoms_rt::ManualClock::new(10_124);
            let mut draws = rand_chacha::ChaCha20Rng::seed_from_u64(56031);
            let mut prepare_save =
                |original: &mut crate::store::NativeTextColdFounderSource,
                 rng: &mut rand_chacha::ChaCha20Rng| {
                    original.prepare_member_save(
                        send(),
                        &native_owner,
                        &command.ui.command,
                        &fresh,
                        (&clock, &mut draws),
                        rng,
                    )
                };
            assert_eq!(
                prepare_save(&mut original, &mut founder_rng).unwrap(),
                V2MemberSaveOutcome::Ready
            );
            let commit = Arc::new(tokio::sync::Mutex::new(()));
            let (stop_save, stop_signal) = tokio::sync::watch::channel(false);
            let cancelled = RequestCancellation::new(stop_signal, None);
            let first = original
                .finish_member_save(send().token, &native_owner, &command.ui.command, cancelled)
                .unwrap();
            let (custody, _) = super::admission::custody(&commit, &fresh).await;
            stop_save.send_replace(true);
            let result = original.admit_member_save::<rand_chacha::ChaCha20Rng>(&first, custody);
            assert!(matches!(&result, Err((_, V2MemberSaveRefusal::Cancelled))));
            drop(result);
            assert_eq!(
                prepare_save(&mut original, &mut founder_rng).unwrap(),
                V2MemberSaveOutcome::Ready
            );
            let final_save = original
                .finish_member_save(
                    send().token,
                    &native_owner,
                    &command.ui.command,
                    fresh.clone(),
                )
                .unwrap();
            let (custody, _) = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                super::admission::custody(&commit, &fresh),
            )
            .await
            .expect("cancelled admission released the original commit guard");
            let job = original
                .admit_member_save::<rand_chacha::ChaCha20Rng>(&final_save, custody)
                .unwrap_or_else(|(_, error)| {
                    panic!("recovered founder save admission refused: {error:?}")
                });
            assert_eq!(job.run(), crate::store::MemberSaveJobReport::SavedLocal);
            let (action, ordinal) = original
                .lookup_saved_member(&send(), &fresh, &mut founder_rng)
                .unwrap()
                .unwrap();
            assert_eq!(
                prepare_save(&mut original, &mut founder_rng).unwrap(),
                V2MemberSaveOutcome::Saved { action, ordinal }
            );
            native_owner.close();
            assert!(original
                .finish_member_save(
                    send().token,
                    &native_owner,
                    &command.ui.command,
                    fresh.clone()
                )
                .is_err());
            drop((command, vault));
            drop(original);
            assert!(archived
                .with_publication(|_| panic!("the closed restored founder published a body"))
                .is_err());
            return;
        }
        close_joined();
        original.bind_original_tcp(&fresh).unwrap();
        let mut requests = original
            .open_recovered_join_requests(fresh.clone())
            .unwrap();
        let (probe, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        use catcoms_rt::MeshTransport as _;
        let address = invite.direct_address_data(std::net::Ipv4Addr::LOCALHOST.into());
        assert_eq!(
            probe.dial_outcome(address.parse().unwrap()).await.unwrap(),
            catcoms_rt::DialSubmission::Submitted,
        );
        let peer = invite.connected_peer_data();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            probe.wait_for_peer_connected(peer).await.unwrap();
            let request = covered_request.expect("the original request reached the warm founder");
            let mut wrong = request.to_vec();
            *wrong.last_mut().unwrap() ^= 1;
            // A new independently signed request and fresh KeyPackage do
            // not make this already consumed invitation usable again.
            let retry = catcoms_sync::PreparedV2JoinRequest::prepare(
                catcoms_mls::MlsDevice::generate().unwrap(),
                anchor,
                invite.binding(),
                [0xa7; 32],
                now,
                catcoms_sync::DirectJoinLimits::new(
                    2 * 1024 * 1024, 2 * 1024 * 1024, 256 * 1024,
                ).unwrap(),
            ).unwrap();
            let mut conflicting = vec![request[0]];
            conflicting.extend_from_slice(retry.request_bytes_data());
            assert_ne!(conflicting.as_slice(), request.as_ref());
            for (bytes, valid) in [
                (bytes::Bytes::from(wrong), false),
                (bytes::Bytes::from(conflicting), false),
                (request, true),
            ] {
                let send = probe.request_connected(
                    peer,
                    crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL,
                    bytes,
                );
                let serve = async {
                    original.serve_recovered_join_request(requests.next().await.unwrap())
                };
                let (response, served) = tokio::join!(send, serve);
                if valid {
                    served.unwrap();
                    assert_eq!(response.unwrap().as_ref(), covered_delivery.as_slice());
                } else {
                    assert!(served.is_err());
                    assert!(matches!(response, Err(catcoms_rt::TransportError::NoResponse)));
                }
            }
        }).await.expect("the recovered founder served only the original exact delivery");
        drop(requests);
        let (member_topic, _, _topic_payment) =
            original.prepare_member_subscription(42, &fresh).unwrap();
        probe.subscribe(member_topic).await.unwrap();
        let expected = original.registration_data().0;
        let authorized = Arc::new(std::sync::atomic::AtomicU64::new(0));
        #[cfg(windows)]
        let outbox_pool = original.member_outbox_pool_for_test();
        let (vault, sources, recovered_row, authentication) = original
            .into_recovered_native_sources(
                (
                    Arc::new(std::sync::atomic::AtomicU64::new(7)),
                    authorized.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                ),
                founder_budget.clone(),
                &policy(),
                SECRET,
                super::inputs(),
                &fresh,
            )
            .unwrap();
        assert_eq!(recovered_row.id_data(), expected.id);
        assert!(authentication.is_for_original_vault(&vault));
        assert!(recovered_row.is_recovered_from_original_vault_cached(&vault));
        authorized.store(7, std::sync::atomic::Ordering::SeqCst);
        let capture = || {
            sources.capture_member(
                &recovered_row,
                command(&vault, &founder_budget),
                sources.policy.prepare_member().unwrap(),
            )
        };
        let body = super::body("Saved through the reopened native Source");
        let request = || V2MemberSignRequest {
            channel: 42,
            token: [161; 32],
            body: &body,
            parents: &[],
            dependencies: &[],
        };
        assert_eq!(
            capture()
                .finish()
                .unwrap()
                .prepare_member_save(request(), &fresh)
                .unwrap(),
            V2MemberSaveOutcome::Ready
        );
        let admission = capture().finish_admission(request().token).unwrap();
        let commit = Arc::new(tokio::sync::Mutex::new(()));
        let (custody, _) = super::admission::custody(&commit, &fresh).await;
        assert_eq!(
            admission
                .try_admit(custody)
                .unwrap_or_else(|error| panic!("native cold founder save: {:?}", error.refusal()))
                .run(),
            crate::store::MemberSaveJobReport::SavedLocal,
        );
        assert!(matches!(
            capture()
                .finish()
                .unwrap()
                .prepare_member_save(request(), &fresh)
                .unwrap(),
            V2MemberSaveOutcome::Saved { .. },
        ));
        let (stop_publication, publication_signal) = tokio::sync::watch::channel(false);
        let publication_scope = RequestCancellation::new(publication_signal, None);
        let receipt = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let original = capture()
                    .prepare_founder_member_publication(publication_scope.clone())
                    .unwrap()
                    .expect("the new founder message remains in its original outbox");
                match original.submit().await {
                    Ok(Some(receipt)) => break receipt,
                    Err(catcoms_sync::SyncError::Publication(
                        catcoms_rt::PublishOnceError::NoPeers,
                    )) => {
                        SystemClock.sleep(Duration::from_millis(20)).await;
                    }
                    _ => panic!("expected the recovered founder's original driver acknowledgement"),
                }
            }
        })
        .await
        .expect("the original recovered actor submitted to its subscribed peer");
        stop_publication.send_replace(true);
        assert_eq!(
            capture().checkpoint_founder_member_publication(&mut Some(receipt), &fresh),
            Err(V2MemberSaveRefusal::Cancelled),
        );
        // Nothing of the next attempt is sent yet, so a spent outbox account
        // only delays it.
        #[cfg(windows)]
        {
            let spent = spend_checkpoint_credit(&outbox_pool);
            assert!(matches!(
                capture().prepare_founder_member_publication(fresh.clone()),
                Err(V2MemberSaveRefusal::Busy)
            ));
            drop(spent);
        }
        let retry = capture()
            .prepare_founder_member_publication(fresh.clone())
            .unwrap()
            .expect("a cancelled acknowledgement leaves the same debt pending");
        let receipt = tokio::time::timeout(std::time::Duration::from_secs(10), retry.submit())
            .await
            .unwrap()
            .unwrap()
            .expect("the original actor acknowledged a fresh publication");
        // A spent outbox account must leave the receipt for the next try.
        let mut receipt = Some(receipt);
        #[cfg(windows)]
        {
            let spent = spend_checkpoint_credit(&outbox_pool);
            assert_eq!(
                capture().checkpoint_founder_member_publication(&mut receipt, &fresh),
                Err(V2MemberSaveRefusal::Busy)
            );
            assert!(receipt.is_some());
            drop(spent);
        }
        assert!(capture()
            .checkpoint_founder_member_publication(&mut receipt, &fresh)
            .is_ok());
        assert!(receipt.is_none(), "one receipt records one publication");
        assert!(capture()
            .prepare_founder_member_publication(fresh.clone())
            .unwrap()
            .is_none());
        recovered_row.close_original_cached();
        assert!(capture().finish().is_err());
        let mut retirement = sources.prepare_retirement().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while retirement.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the genuine recovered Source and TCP actor drained");
    }
}

#[derive(PartialEq, Eq)]
enum JoinCase {
    Staged,
    InterruptedInstall,
    NativeResponse,
    WarmRuntime,
    ColdPending,
}

async fn native_governed_add_fixture(case: JoinCase) {
    use super::super::super::tests::selected_joined;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use crate::store::{NativeTextGovernedStorage, NativeTextJoinedStorage};
    use catcoms_replication::chat::owner_header::OwnerHeaderId;
    use catcoms_sync::{DirectJoinLimits, PreparedV2JoinRequest};
    use rand_core::SeedableRng;
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = if matches!(case, JoinCase::NativeResponse) {
        selected_joined(directory.path())
    } else {
        selected_governed(directory.path())
    };
    let seed = match case {
        JoinCase::Staged => 0xe710,
        JoinCase::InterruptedInstall => 0xe717,
        JoinCase::NativeResponse => 0xe718,
        JoinCase::WarmRuntime => 0xe719,
        JoinCase::ColdPending => 0xe722,
    };
    let (owner, row) = activate(
        prepared_mesh_founder_with_clock(&vault, &budget, seed, Box::new(catcoms_rt::SystemClock)),
        &vault,
        &budget,
    );
    let named_governed_archives = |current: &std::path::Path| {
        std::fs::read_dir(current)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_str().unwrap();
                name.len() == 70 && name.starts_with("h-") && name.ends_with(".bin")
            })
            .map(|entry| entry.path())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let negative = RequestCancellation::new(receiver, None);
    let saved = prepare(&owner, &row, &vault, &budget)
        .save_invite([58; 32], 60_000, &negative)
        .unwrap();
    let invite =
        crate::store::NativeTextInvitePacketData::decode(saved.packet_bytes_data()).unwrap();
    let native_joiner = matches!(
        case,
        JoinCase::NativeResponse | JoinCase::WarmRuntime | JoinCase::ColdPending
    );
    let request = (!native_joiner).then(|| {
        PreparedV2JoinRequest::prepare(
            catcoms_mls::MlsDevice::generate().unwrap(),
            &invite.binding().spec_data().anchor,
            invite.binding(),
            [59; 32],
            saved.expires_at_ms() - 1,
            DirectJoinLimits::new(512 * 1024, 512 * 1024, 64 * 1024).unwrap(),
        )
        .unwrap()
    });
    let join_directory = native_joiner.then(|| tempfile::tempdir().unwrap());
    let mut join_rng = rand_chacha::ChaCha20Rng::seed_from_u64(0xe715);
    let mut joined_storage = join_directory.as_ref().map(|join_dir| {
        drop(selected_governed(join_dir.path()));
        let mut original = NativeTextGovernedStorage::open(
            join_dir.path(),
            SECRET,
            &mut join_rng,
            current_policy(),
        )
        .unwrap();
        original.stage_joined_pin_layout(&mut join_rng).unwrap();
        drop(original);
        let mut joined =
            NativeTextJoinedStorage::open(join_dir.path(), SECRET, &mut join_rng, current_policy())
                .unwrap();
        let anchor = &invite.binding().spec_data().anchor;
        let mut other = anchor.clone();
        other.state[0] ^= 1;
        let cover = |joined: &mut NativeTextJoinedStorage,
                     accepted,
                     token,
                     now,
                     rng: &mut rand_chacha::ChaCha20Rng| {
            joined.cover_accepted_first_join(&invite, accepted, token, now, &negative, rng)
        };
        let now = saved.expires_at_ms() - 1;
        assert!(cover(&mut joined, &other, [59; 32], now, &mut join_rng).is_err());
        assert!(cover(
            &mut joined,
            anchor,
            [59; 32],
            saved.expires_at_ms(),
            &mut join_rng
        )
        .is_err());
        assert!(joined.pending_join_data().unwrap().is_none());
        cover(&mut joined, anchor, [59; 32], now, &mut join_rng).unwrap();
        let original = joined.first_join_request_data().unwrap().to_vec();
        assert!(cover(&mut joined, anchor, [60; 32], now, &mut join_rng).is_err());
        cover(
            &mut joined,
            anchor,
            [59; 32],
            saved.expires_at_ms(),
            &mut join_rng,
        )
        .unwrap();
        assert_eq!(
            joined.first_join_request_data().unwrap(),
            original.as_slice()
        );
        joined
    });
    let bytes = if let Some(joined) = &joined_storage {
        joined.first_join_request_data().unwrap()
    } else {
        request.as_ref().unwrap().request_bytes_data()
    };
    let raw = only_named(directory.path(), "invite.raw.v1");
    // The original invite's text.pages directory identifies its founder
    // Current. Other stores in this vault can have their own head.bin.
    let invite_pages = raw.parent().unwrap();
    assert_eq!(
        invite_pages.file_name(),
        Some(std::ffi::OsStr::new("text.pages"))
    );
    let founder_directory = invite_pages.parent().unwrap();
    // Governed Add archives share the Current with its selector.
    // The genesis archive stays in text.pages with the invite journal.
    let genesis_archives =
        (case == JoinCase::NativeResponse).then(|| named_governed_archives(founder_directory));
    let parked = raw.with_extension("held");
    let original = std::fs::read(&raw).unwrap();
    let check =
        || prepare(&owner, &row, &vault, &budget).check_received_join_request(bytes, &negative);
    let checked = check().unwrap();
    assert_eq!(
        checked.founder_add_data().invite.id_data(),
        saved.binding_id()
    );
    assert_eq!(
        checked.founder_add_data().request.spec_data().request_token,
        [59; 32]
    );
    std::fs::rename(&raw, &parked).unwrap();
    assert!(check().is_err());
    assert!(!raw.exists());
    std::fs::rename(&parked, &raw).unwrap();
    let mut changed = bytes.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    assert!(prepare(&owner, &row, &vault, &budget)
        .check_received_join_request(&changed, &negative)
        .is_err());
    assert!(check().is_ok());
    assert_eq!(std::fs::read(&raw).unwrap(), original);

    let prior = body("finish this member request before changing the group");
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&prior), &negative),
        Ok(V2MemberSaveOutcome::Ready),
    );
    assert!(
        check().is_err(),
        "presealed work holds the lane before any save End"
    );
    let final_prepared = super::admission::final_preparation(&owner, &row, &vault, &budget);
    let commit = Arc::new(tokio::sync::Mutex::new(()));
    let (native, _) = super::admission::custody(&commit, &negative).await;
    assert_eq!(
        final_prepared.try_admit(native).unwrap().run(),
        crate::store::MemberSaveJobReport::SavedLocal,
    );
    assert!(
        check().is_err(),
        "the lane still owes reconciliation after the End drains"
    );
    assert!(matches!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&prior), &negative),
        Ok(V2MemberSaveOutcome::Saved { .. }),
    ));
    assert!(check().is_ok());

    // Cover the fixed fence on the actual original governed Current. The
    // native fixture has already reconciled its one existing member lane.
    let packet = check().unwrap();
    let replacement_request = PreparedV2JoinRequest::prepare(
        catcoms_mls::MlsDevice::generate().unwrap(),
        &invite.binding().spec_data().anchor,
        invite.binding(),
        [60; 32],
        saved.expires_at_ms() - 1,
        DirectJoinLimits::new(512 * 1024, 512 * 1024, 64 * 1024).unwrap(),
    )
    .unwrap();
    let replacement = prepare(&owner, &row, &vault, &budget)
        .check_received_join_request(replacement_request.request_bytes_data(), &negative)
        .unwrap();
    let accept = |wire: &[u8]| {
        owner
            .capture_member(
                &row,
                command(&vault, &budget),
                owner.policy.prepare_member().unwrap(),
            )
            .accept_join_request(wire, &negative)
    };
    if native_joiner {
        let expected_request = packet.founder_add_data().request.id_data();
        let original_request = bytes.to_vec();
        let joined = joined_storage.as_mut().unwrap();
        let join_dir = join_directory.as_ref().unwrap().path();
        assert!(joined.finish_first_join(&[0], &mut join_rng).is_err());
        let entry_name = "chat-critical-namespaces.joined-welcome-entry.bin";
        let outcome_name = "chat-critical-namespaces.joined-welcome-outcome.bin";
        assert!(find_named(join_dir, entry_name).is_empty());
        assert_eq!(joined.warm_join_outcome_data().unwrap(), None);
        use catcoms_rt::{Responder, TransportEvent};
        let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        assert!(joined
            .exchange_first_join(&invite, &client, negative.clone(), &mut join_rng)
            .await
            .is_err());
        let capture = || {
            owner.capture_member(
                &row,
                command(&vault, &budget),
                owner.policy.prepare_member().unwrap(),
            )
        };
        let mut requests = capture()
            .open_connected_join_requests(negative.clone())
            .unwrap();
        assert!(matches!(
            capture().open_connected_join_requests(negative.clone()),
            Err(V2MemberSaveRefusal::Busy)
        ));
        tokio::task::yield_now().await;
        let scheduler = catcoms_discovery::EndpointDialScheduler::new(Default::default());
        assert!(joined
            .connect_accepted_invite_host(
                &invite,
                std::net::Ipv4Addr::UNSPECIFIED.into(),
                &client,
                &scheduler,
                negative.clone(),
            )
            .await
            .is_err());
        joined
            .connect_accepted_invite_host(
                &invite,
                std::net::Ipv4Addr::LOCALHOST.into(),
                &client,
                &scheduler,
                negative.clone(),
            )
            .await
            .unwrap();
        let serve = async {
            let Some(TransportEvent::Request {
                data,
                responder,
                proto,
                ..
            }) = requests.next().await
            else {
                panic!("connected exact JoinRequest");
            };
            let (abandoned, receiver) = Responder::channel();
            drop(receiver);
            assert!(matches!(
                capture().serve_connected_join_request(proto, &data, abandoned, negative.clone()),
                Err(V2MemberSaveRefusal::Cancelled)
            ));
            assert!(find_named(directory.path(), "text.add.response.v2").is_empty());
            capture()
                .serve_connected_join_request(proto, &data, responder, negative.clone())
                .unwrap();
        };
        if case == JoinCase::ColdPending {
            let identity = *blake3::hash(&original_request).as_bytes();
            let pending = only_named(join_dir, "chat-critical-namespaces.joined-pending.bin");
            let raw = std::fs::read(&pending).unwrap();
            drop(joined_storage.take());
            let cold =
                NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
                    .unwrap();
            assert_eq!(cold.pending_join_data().unwrap().unwrap().0, identity);
            let (client, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
            cold.connect_accepted_invite_host(
                &invite,
                std::net::Ipv4Addr::LOCALHOST.into(),
                &client,
                &scheduler,
                negative.clone(),
            )
            .await
            .unwrap();
            let entry = join_dir.join(entry_name);
            std::fs::write(&entry, [1]).unwrap();
            assert!(tokio::time::timeout(
                std::time::Duration::from_secs(2),
                cold.replay_recovered_first_delivery(&invite, &client, negative.clone())
            )
            .await
            .unwrap()
            .is_err());
            std::fs::remove_file(&entry).unwrap();
            let (received, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                tokio::join!(
                    cold.replay_recovered_first_delivery(&invite, &client, negative.clone()),
                    serve
                )
            })
            .await
            .unwrap();
            let original = accept(&original_request)
                .unwrap()
                .encode_delivery_data()
                .unwrap();
            assert_eq!(received.unwrap().as_ref(), original.as_slice());
            assert_eq!(std::fs::read(&pending).unwrap(), raw);
            assert!(!entry.exists());
            assert!(!join_dir.join(outcome_name).exists());
            assert!(cold.recovered_join_outcome_data().unwrap().is_none());
            return;
        }
        if case == JoinCase::WarmRuntime {
            use crate::store::persistence::governance_layout::joined::BEFORE_WELCOME_SDK;
            let mut runtime = joined_storage
                .take()
                .unwrap()
                .bind_first_join_runtime(client, join_rng, Box::new(catcoms_rt::SystemClock))
                .ok()
                .unwrap();
            let (cancel, pending) = tokio::sync::watch::channel(false);
            BEFORE_WELCOME_SDK.with(|slot| {
                assert!(slot
                    .replace(Some(Box::new(move || {
                        cancel.send_replace(true);
                    })))
                    .is_none());
            });
            let (interrupted, ()) =
                tokio::time::timeout(std::time::Duration::from_secs(8), async {
                    tokio::join!(
                        runtime
                            .complete_first_join(&invite, RequestCancellation::new(pending, None)),
                        serve
                    )
                })
                .await
                .unwrap();
            assert!(interrupted.is_err());
            let entry = only_named(join_dir, entry_name);
            let original_entry = std::fs::read(&entry).unwrap();
            assert!(find_named(join_dir, outcome_name).is_empty());
            let retry_serve = async {
                let Some(TransportEvent::Request {
                    data,
                    responder,
                    proto,
                    ..
                }) = requests.next().await
                else {
                    panic!("exact connected retry");
                };
                capture()
                    .serve_connected_join_request(proto, &data, responder, negative.clone())
                    .unwrap();
            };
            let (completed, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                tokio::join!(
                    runtime.complete_first_join(&invite, negative.clone()),
                    retry_serve
                )
            })
            .await
            .unwrap();
            let (head, own, epoch) = completed.unwrap();
            assert_eq!(std::fs::read(&entry).unwrap(), original_entry);
            assert_eq!(epoch, 1);
            drop(requests);
            let saved = accept(&original_request).unwrap();
            let packet =
                catcoms_sync::V2JoinResponsePacketData::decode(saved.packet_bytes_data()).unwrap();
            let expected_proof = saved.governing_proof_bytes_data();
            let genesis = OwnerHeaderId::from_bytes(invite.binding().spec_data().anchor.header);
            assert_eq!(
                runtime
                    .first_selected_governing_proof(genesis, head, &negative)
                    .unwrap()
                    .as_ref(),
                expected_proof
            );
            assert!(runtime
                .first_selected_governing_proof(head, head, &negative)
                .is_err());
            assert_eq!(
                packet.response_data().binding.spec_data().admission,
                *own.as_bytes()
            );
            assert_eq!(
                packet.response_data().binding.spec_data().add_header,
                *head.as_bytes()
            );
            assert_eq!(
                runtime
                    .complete_first_join(&invite, negative.clone())
                    .await
                    .unwrap(),
                (head, own, epoch)
            );
            drop(runtime);
            let cold = NativeTextJoinedStorage::open(
                join_dir,
                SECRET,
                &mut rand_chacha::ChaCha20Rng::seed_from_u64(0xe720),
                current_policy(),
            )
            .unwrap();
            assert_eq!(
                cold.recovered_join_outcome_data().unwrap(),
                Some((head, epoch))
            );
            let (transport, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
            let mut restored = cold
                .bind_recovered_join_runtime(
                    transport,
                    rand_chacha::ChaCha20Rng::seed_from_u64(0xe721),
                    Box::new(catcoms_rt::SystemClock),
                )
                .ok()
                .unwrap();
            assert_eq!(
                restored.complete_recovery(&negative).unwrap(),
                (head, own, epoch)
            );
            assert_eq!(
                restored
                    .first_selected_governing_proof(genesis, head, &negative)
                    .unwrap()
                    .as_ref(),
                expected_proof
            );
            let outcome = only_named(join_dir, outcome_name);
            let parked = outcome.with_extension("original-cold-outcome");
            let original_outcome = std::fs::read(&outcome).unwrap();
            std::fs::rename(&outcome, &parked).unwrap();
            std::fs::write(&outcome, original_outcome).unwrap();
            assert!(restored.complete_recovery(&negative).is_err());
            std::fs::remove_file(&outcome).unwrap();
            std::fs::rename(&parked, &outcome).unwrap();
            assert_eq!(
                restored.complete_recovery(&negative).unwrap(),
                (head, own, epoch)
            );
            let current = join_dir.join(crate::store::critical_namespaces::Slot::Current.name());
            let held_current = join_dir.join("original-cold-current");
            let original_current = std::fs::read(&current).unwrap();
            std::fs::rename(&current, &held_current).unwrap();
            std::fs::write(&current, original_current).unwrap();
            assert!(restored.complete_recovery(&negative).is_err());
            assert!(restored
                .first_selected_governing_proof(genesis, head, &negative)
                .is_err());
            std::fs::remove_file(&current).unwrap();
            std::fs::rename(&held_current, &current).unwrap();
            assert_eq!(
                restored.complete_recovery(&negative).unwrap(),
                (head, own, epoch)
            );
            return;
        }
        let (joined_result, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(
                joined.exchange_first_join(&invite, &client, negative.clone(), &mut join_rng),
                serve,
            )
        })
        .await
        .unwrap();
        joined_result.unwrap();
        drop(requests);
        let saved = accept(&original_request).unwrap();
        let decoded =
            catcoms_sync::V2JoinResponsePacketData::decode(saved.packet_bytes_data()).unwrap();
        assert_eq!(
            decoded.response_data().binding.spec_data().request_binding,
            expected_request
        );
        assert!(find_named(directory.path(), "text.add.head-stage.v2").is_empty());
        assert!(accept(replacement.packet_bytes_data()).is_err());
        let retry = accept(&original_request).unwrap();
        assert_eq!(
            saved.packet_bytes_data().as_ptr(),
            retry.packet_bytes_data().as_ptr()
        );
        assert_eq!(
            saved.governing_proof_bytes_data().as_ptr(),
            retry.governing_proof_bytes_data().as_ptr()
        );
        let proof_bytes = saved.governing_proof_bytes_data();
        assert!(
            catcoms_sync::V2FirstAddProofData::decode(&proof_bytes[..proof_bytes.len() - 1])
                .is_err()
        );
        catcoms_sync::V2FirstAddProofData::decode(proof_bytes).unwrap();
        let delivery = saved.encode_delivery_data().unwrap();
        let entry = only_named(join_dir, entry_name);
        let outcome = only_named(join_dir, outcome_name);
        let exact_entry = std::fs::read(&entry).unwrap();
        let exact_outcome = std::fs::read(&outcome).unwrap();
        assert!(joined
            .finish_first_join(&delivery[..delivery.len() - 1], &mut join_rng)
            .is_err());
        joined.finish_first_join(&delivery, &mut join_rng).unwrap();
        assert_eq!(std::fs::read(&entry).unwrap(), exact_entry);
        assert_eq!(std::fs::read(&outcome).unwrap(), exact_outcome);
        let add_header =
            OwnerHeaderId::from_bytes(decoded.response_data().binding.spec_data().add_header);
        assert_eq!(
            joined.warm_join_outcome_data().unwrap(),
            Some((add_header, 1))
        );
        let parked_outcome = outcome.with_extension("held-original");
        std::fs::rename(&outcome, &parked_outcome).unwrap();
        std::fs::write(&outcome, &exact_outcome).unwrap();
        assert!(joined.warm_join_outcome_data().is_err());
        std::fs::remove_file(&outcome).unwrap();
        std::fs::rename(&parked_outcome, &outcome).unwrap();
        assert_eq!(
            joined.warm_join_outcome_data().unwrap(),
            Some((add_header, 1))
        );
        drop(joined_storage.take());
        std::fs::remove_file(&outcome).unwrap();
        let ambiguous =
            NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
                .unwrap();
        assert!(ambiguous.recovered_join_outcome_data().unwrap().is_none());
        assert!(ambiguous.first_join_request_data().is_err());
        drop(ambiguous);
        assert!(NativeTextJoinedStorage::open_for_native_startup(
            join_dir,
            SECRET,
            &mut join_rng,
            current_policy()
        )
        .is_err());
        assert_eq!(std::fs::read(&entry).unwrap(), exact_entry);
        let mut corrupt = exact_outcome.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        std::fs::write(&outcome, &corrupt).unwrap();
        assert!(
            NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
                .is_err()
        );
        assert_eq!(std::fs::read(&outcome).unwrap(), corrupt);
        std::fs::write(&outcome, exact_outcome).unwrap();
        let cold = NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
            .unwrap();
        assert_eq!(
            cold.recovered_join_outcome_data().unwrap(),
            Some((add_header, 1))
        );
        let (recovered_mesh, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        let mut recovered_member = cold
            .bind_recovered_join_runtime(
                recovered_mesh,
                rand_chacha::ChaCha20Rng::seed_from_u64(0xe723),
                Box::new(catcoms_rt::SystemClock),
            )
            .ok()
            .unwrap();
        recovered_member.complete_recovery(&negative).unwrap();
        let governing_request = recovered_member
            .recovered_member_add_request_for_test()
            .unwrap();
        assert_eq!(governing_request.parent_data(), (add_header, 1));
        let mut wire = vec![catcoms_rt::CHAT_V2_GOVERNING_KIND];
        wire.extend_from_slice(&governing_request.encode().unwrap());
        let mut forged = wire.clone();
        *forged.last_mut().unwrap() ^= 1;
        let governing_wire = bytes::Bytes::from(wire);
        let message = body("founder message after governed Add");
        let request = || V2MemberSignRequest {
            token: [0xe8; 32],
            ..sign_request(&message)
        };
        let head = only_named(directory.path(), "text.add.response.v2").with_file_name("head.bin");
        assert_eq!(head.parent(), Some(founder_directory));
        let first_archives = named_governed_archives(founder_directory);
        let mut first = first_archives.difference(genesis_archives.as_ref().unwrap());
        let first_archive = first.next().expect("the covered first Add archive");
        assert!(first.next().is_none());
        let next =
            || prepare(&owner, &row, &vault, &budget).save_invite([58; 32], 60_000, &negative);
        let next_saved = next().unwrap();
        let next_invite =
            crate::store::NativeTextInvitePacketData::decode(next_saved.packet_bytes_data())
                .unwrap();
        assert_ne!(
            next_invite.binding().spec_data().nonce,
            invite.binding().spec_data().nonce
        );
        assert_eq!(
            next_invite.binding().spec_data().anchor.header,
            invite.binding().spec_data().anchor.header
        );
        assert_eq!(
            next().unwrap().packet_bytes_data(),
            next_saved.packet_bytes_data()
        );
        assert_eq!(std::fs::read(&raw).unwrap(), original);
        let mut next_request = PreparedV2JoinRequest::prepare(
            catcoms_mls::MlsDevice::generate().unwrap(),
            &next_invite.binding().spec_data().anchor,
            next_invite.binding(),
            [60; 32],
            next_saved.expires_at_ms() - 1,
            DirectJoinLimits::new(512 * 1024, 512 * 1024, 64 * 1024).unwrap(),
        )
        .unwrap();
        assert!(prepare(&owner, &row, &vault, &budget)
            .check_received_join_request(next_request.request_bytes_data(), &negative)
            .is_ok());
        assert!(prepare(&owner, &row, &vault, &budget)
            .check_received_join_request(&original_request, &negative)
            .is_err());
        let parked_head = head.with_extension("test-parked");
        std::fs::rename(&head, &parked_head).unwrap();
        std::fs::copy(&parked_head, &head).unwrap();
        assert!(next().is_err());
        assert!(prepare(&owner, &row, &vault, &budget)
            .prepare_member_save(request(), &negative)
            .is_err());
        std::fs::remove_file(&head).unwrap();
        std::fs::rename(&parked_head, &head).unwrap();
        let next_wire = next_request.request_bytes_data().to_vec();
        assert_eq!(
            prepare(&owner, &row, &vault, &budget).prepare_member_save(request(), &negative),
            Ok(V2MemberSaveOutcome::Ready),
        );
        let pending = owner
            .capture_member(
                &row,
                command(&vault, &budget),
                owner.policy.prepare_member().unwrap(),
            )
            .finish_admission([0xe8; 32])
            .unwrap();
        let commit = Arc::new(tokio::sync::Mutex::new(()));
        let (custody, _) = super::admission::custody(&commit, &negative).await;
        assert_eq!(
            pending.try_admit(custody).unwrap().run(),
            crate::store::MemberSaveJobReport::SavedLocal
        );
        assert!(
            accept(&next_wire).is_err(),
            "the earlier member save still owes reconciliation"
        );
        assert!(matches!(
            prepare(&owner, &row, &vault, &budget).prepare_member_save(request(), &negative),
            Ok(V2MemberSaveOutcome::Saved { .. })
        ));
        let mut later_raws = std::fs::read_dir(invite_pages)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("invite.raw.v2.")
            });
        let later_raw = later_raws.next().expect("the later signed invite").path();
        assert!(later_raws.next().is_none());
        let held_raw = directory.path().join("original-join-invite");
        type WarmHost = crate::store::PreparedV2TextHost<MeshService, ChaCha20Rng>;
        let selected_before = std::fs::read(&head).unwrap();
        let later_stages = || {
            std::fs::read_dir(founder_directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .filter(|name| name.to_string_lossy().contains(".next."))
                .collect::<std::collections::BTreeSet<_>>()
        };
        let stages_before = later_stages();
        for check_only in [true, false] {
            WarmHost::after_invite_read_for_test(Box::new({
                let later_raw = later_raw.clone();
                let held_raw = held_raw.clone();
                move || {
                    std::fs::rename(&later_raw, &held_raw).unwrap();
                    std::fs::copy(&held_raw, &later_raw).unwrap();
                }
            }));
            let refused = if check_only {
                prepare(&owner, &row, &vault, &budget)
                    .check_received_join_request(&next_wire, &negative)
                    .is_err()
            } else {
                accept(&next_wire).is_err()
            };
            assert!(
                held_raw.is_file(),
                "the later invite was actually inspected"
            );
            std::fs::remove_file(&later_raw).unwrap();
            std::fs::rename(&held_raw, &later_raw).unwrap();
            assert!(refused, "an equal-byte replacement is not the held invite");
            assert_eq!(std::fs::read(&head).unwrap(), selected_before);
            assert_eq!(named_governed_archives(founder_directory), first_archives);
            assert_eq!(later_stages(), stages_before);
        }

        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        WarmHost::after_invite_read_for_test(Box::new(move || {
            cancel.send_replace(true);
        }));
        let late = RequestCancellation::new(cancelled, None);
        assert!(capture().accept_join_request(&next_wire, &late).is_err());
        assert!(
            late.is_cancelled(),
            "the same invite read revoked the caller"
        );
        assert_eq!(std::fs::read(&head).unwrap(), selected_before);
        assert_eq!(named_governed_archives(founder_directory), first_archives);
        assert_eq!(later_stages(), stages_before);

        use crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL;
        use catcoms_rt::MeshTransport as _;
        let mut governing = capture()
            .open_connected_governing_requests(negative.clone())
            .unwrap();
        assert!(matches!(
            capture().open_connected_governing_requests(negative.clone()),
            Err(V2MemberSaveRefusal::Busy)
        ));
        let peer = invite.connected_peer_data();
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        WarmHost::after_governed_head_selection_for_test(Box::new(move || {
            cancel.send_replace(true);
        }));
        let late = RequestCancellation::new(cancelled, None);
        assert!(capture().accept_join_request(&next_wire, &late).is_err());
        assert!(late.is_cancelled(), "the later Add reached Head selection");
        assert!(row.lacks_installed_governing_head());

        let publication = capture();
        let held_metadata = publication.work.as_ref().unwrap().metadata().unwrap();
        assert!(matches!(
            publication.prepare_founder_member_publication(negative.clone()),
            Ok(None)
        ));
        drop(held_metadata);

        let no_reply = client.request_connected(peer, JOIN_PROTOCOL, governing_wire.clone());
        let serve_before_install = async {
            let Some(TransportEvent::Request {
                proto,
                data,
                responder,
                ..
            }) = governing.next().await
            else {
                panic!("the original predecessor poll reached the founder");
            };
            let prepared = capture();
            // The normal issuer proof would report Busy if it were entered.
            // A known absent installed Head needs no registry slot.
            let held_metadata = prepared.work.as_ref().unwrap().metadata().unwrap();
            assert!(
                prepared.can_omit_governing_reply(),
                "native can refuse without dispatching the blocking response"
            );
            let result = prepared.serve_connected_governing_request(
                proto,
                &data,
                responder,
                negative.clone(),
            );
            drop(held_metadata);
            result
        };
        let (reply, served) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(no_reply, serve_before_install)
        })
        .await
        .unwrap();
        assert_eq!(served, Err(V2MemberSaveRefusal::Failed));
        assert!(matches!(reply, Err(catcoms_rt::TransportError::NoResponse)));

        let next_join = accept(&next_wire).unwrap_or_else(|error| {
            let stages: Vec<_> = std::fs::read_dir(head.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter_map(|name| name.split_once(".next.").map(|(stage, _)| stage.to_owned()))
                .collect();
            panic!("install and release the later Add: {error:?}, covered stages: {stages:?}");
        });
        let next_delivery = next_join.encode_delivery_data().unwrap();
        assert!(
            !capture().can_omit_governing_reply(),
            "the same runtime must check governing reads after exact installation"
        );
        let publication = capture();
        let held_metadata = publication.work.as_ref().unwrap().metadata().unwrap();
        assert!(matches!(
            publication.prepare_founder_member_publication(negative.clone()),
            Err(V2MemberSaveRefusal::Busy)
        ));
        drop(held_metadata);
        assert!(catcoms_sync::V2FirstJoinDeliveryData::decode(&next_delivery).is_err());
        let later = catcoms_sync::V2JoinDeliveryData::decode(&next_delivery).unwrap();
        let ((parent, later_head), _) = later.proof_data().unwrap();
        assert_eq!(parent, add_header);
        let next_candidate = next_request
            .finish_pinned_join_delivery(&next_delivery, None, None)
            .unwrap();
        assert_eq!(next_candidate.facts_data().join_epoch_data(), 2);
        let marker = directory
            .path()
            .join(ARCHIVE_BOOTSTRAP_ROOT)
            .join(GOVERNANCE_MARKER);
        let held_marker = marker.with_extension("original-governing-marker");
        set_after_original_source_hook_for_test(Box::new({
            let marker = marker.clone();
            let held_marker = held_marker.clone();
            move || {
                std::fs::rename(&marker, &held_marker).unwrap();
                std::fs::copy(&held_marker, &marker).unwrap();
            }
        }));
        let refused = accept(&next_wire);
        assert!(held_marker.is_file(), "reached the final held-source proof");
        std::fs::remove_file(&marker).unwrap();
        std::fs::rename(&held_marker, &marker).unwrap();
        assert!(
            refused.is_err(),
            "an equal-byte marker cannot release the Welcome"
        );
        let exact = accept(&next_wire).unwrap();
        assert_eq!(
            exact.packet_bytes_data().as_ptr(),
            next_join.packet_bytes_data().as_ptr()
        );
        assert_eq!(
            exact.governing_proof_bytes_data().as_ptr(),
            next_join.governing_proof_bytes_data().as_ptr()
        );
        let warm_frame = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            let mut selected = None;
            for (wire, valid, replace_head, replace_marker_late) in [
                (bytes::Bytes::from(forged), false, false, false),
                (governing_wire.clone(), false, true, false),
                (governing_wire.clone(), false, false, true),
                (governing_wire.clone(), true, false, false),
            ] {
                let parked = head.with_extension("original-governing-head");
                if replace_head {
                    std::fs::rename(&head, &parked).unwrap();
                    std::fs::copy(&parked, &head).unwrap();
                }
                let send = client.request_connected(peer, JOIN_PROTOCOL, wire);
                let serve = async {
                    let Some(TransportEvent::Request {
                        proto,
                        data,
                        responder,
                        ..
                    }) = governing.next().await
                    else {
                        panic!("the native founder's governing request");
                    };
                    let prepared = capture();
                    if replace_marker_late {
                        let marker = marker.clone();
                        let held = held_marker.clone();
                        set_after_original_source_hook_for_test(Box::new(move || {
                            std::fs::rename(&marker, &held).unwrap();
                            std::fs::copy(&held, &marker).unwrap();
                        }));
                    }
                    prepared.serve_connected_governing_request(
                        proto,
                        &data,
                        responder,
                        negative.clone(),
                    )
                };
                let (reply, served) = tokio::join!(send, serve);
                if replace_head {
                    std::fs::remove_file(&head).unwrap();
                    std::fs::rename(&parked, &head).unwrap();
                }
                if replace_marker_late {
                    std::fs::remove_file(&marker).unwrap();
                    std::fs::rename(&held_marker, &marker).unwrap();
                }
                if valid {
                    served.unwrap();
                    selected = Some(reply.unwrap());
                } else {
                    assert!(served.is_err());
                    assert!(matches!(reply, Err(catcoms_rt::TransportError::NoResponse)));
                }
            }
            selected.unwrap()
        })
        .await
        .expect("bounded governing exchange with the warm founder");
        assert_eq!(
            catcoms_sync::V2MemberAddFrameData::decode(&warm_frame)
                .unwrap()
                .header_data()
                .id(),
            later_head
        );
        assert_eq!(
            recovered_member
                .check_recovered_member_add_frame_for_test(&warm_frame, &mut join_rng)
                .unwrap(),
            (later_head, 2)
        );
        let (_, own, _) = recovered_member.complete_recovery(&negative).unwrap();
        assert_eq!(
            recovered_member
                .cover_recovered_member_add(&warm_frame, &negative, &mut join_rng)
                .unwrap(),
            (later_head, own, 2)
        );
        let covered_path = std::fs::read_dir(join_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("chat-critical-namespaces.joined-member-add.")
            })
            .expect("the exact covered member Add");
        let parked = covered_path.with_extension("held");
        std::fs::rename(&covered_path, &parked).unwrap();
        std::fs::copy(&parked, &covered_path).unwrap();
        assert!(recovered_member.complete_recovery(&negative).is_err());
        std::fs::remove_file(&covered_path).unwrap();
        std::fs::rename(&parked, &covered_path).unwrap();
        assert_eq!(
            recovered_member.complete_recovery(&negative).unwrap(),
            (later_head, own, 2)
        );
        drop(recovered_member);
        let storage =
            NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
                .unwrap();
        assert_eq!(
            storage.recovered_join_outcome_data().unwrap(),
            Some((add_header, 1))
        );
        let (mesh, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        let mut reopened_member = storage
            .bind_recovered_join_runtime(
                mesh,
                rand_chacha::ChaCha20Rng::seed_from_u64(0xe724),
                Box::new(catcoms_rt::SystemClock),
            )
            .ok()
            .unwrap();
        assert_eq!(
            reopened_member.complete_recovery(&negative).unwrap(),
            (later_head, own, 2)
        );
        drop(reopened_member);
        let name = covered_path.file_name().unwrap().to_str().unwrap();
        let absent_middle =
            covered_path.with_file_name(format!("{}.3.bin", name.strip_suffix(".2.bin").unwrap()));
        let absent_tail = covered_path.with_extension("parked-selection");
        for parked in [absent_middle, absent_tail] {
            std::fs::rename(&covered_path, &parked).unwrap();
            let storage =
                NativeTextJoinedStorage::open(join_dir, SECRET, &mut join_rng, current_policy())
                    .unwrap();
            let (mesh, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
            let mut blocked = storage
                .bind_recovered_join_runtime(
                    mesh,
                    rand_chacha::ChaCha20Rng::seed_from_u64(0xe725),
                    Box::new(catcoms_rt::SystemClock),
                )
                .ok()
                .unwrap();
            assert!(blocked.complete_recovery(&negative).is_err());
            assert!(parked.is_file() && !covered_path.exists());
            drop(blocked);
            std::fs::rename(parked, &covered_path).unwrap();
        }
        drop(governing);
        drop(client);
        let mut close = owner.prepare_retirement().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while close.try_retire().unwrap()
                == crate::store::NativeTextSourceRetirementStatus::Pending
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the original founder drained before reopening the later Add");
        assert_eq!(saved.packet_bytes_data(), retry.packet_bytes_data());
        drop((close, owner, row, vault));
        let mut cold = NativeTextJoinedStorage::open_for_native_startup(
            directory.path(),
            SECRET,
            &mut join_rng,
            current_policy(),
        )
        .unwrap()
        .prepare_recovered_founder()
        .unwrap_or_else(|(_, error)| panic!("cold later founder refused: {error}"));
        assert_eq!(cold.restore_first_add(&negative).unwrap(), (later_head, 2));
        // The lazy Welcome builder must reprove the same first Add even
        // after an original SDK and Core have already been restored.
        let original_first = std::fs::read(first_archive).unwrap();
        let mut damaged = original_first.clone();
        damaged[0] ^= 1;
        use crate::store::persistence::v2_text::BEFORE_PACKED_GOVERNING_REPLY_RECHECK;
        let (file, bytes) = (first_archive.clone(), damaged.clone());
        BEFORE_PACKED_GOVERNING_REPLY_RECHECK.with(|slot| {
            assert!(slot
                .replace(Some(Box::new(move || std::fs::write(file, bytes).unwrap())))
                .is_none());
        });
        assert!(cold
            .encode_recovered_join_delivery(&next_wire, &negative)
            .is_err());
        BEFORE_PACKED_GOVERNING_REPLY_RECHECK.with(|slot| assert!(slot.take().is_none()));
        assert_eq!(std::fs::read(first_archive).unwrap(), damaged);
        std::fs::write(first_archive, original_first).unwrap();
        assert_eq!(
            cold.encode_recovered_join_delivery(&next_wire, &negative)
                .unwrap(),
            next_delivery
        );
        assert_eq!(
            cold.encode_recovered_join_delivery(&original_request, &negative)
                .unwrap(),
            delivery
        );
        assert!(cold
            .encode_recovered_join_delivery(replacement.packet_bytes_data(), &negative)
            .is_err());
        cold.bind_original_tcp(&negative).unwrap();
        let mut governing = cold
            .open_recovered_governing_requests(negative.clone())
            .unwrap();
        let (probe, _) = catcoms_net::MeshService::new_tcp(None, &[]).unwrap();
        let address = invite.direct_address_data(std::net::Ipv4Addr::LOCALHOST.into());
        assert_eq!(
            probe.dial_outcome(address.parse().unwrap()).await.unwrap(),
            catcoms_rt::DialSubmission::Submitted
        );
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            probe.wait_for_peer_connected(peer).await.unwrap();
            let send = probe.request_connected(peer, JOIN_PROTOCOL, governing_wire);
            let serve =
                async { cold.serve_recovered_governing_request(governing.next().await.unwrap()) };
            let (reply, served) = tokio::join!(send, serve);
            served.unwrap();
            assert_eq!(reply.unwrap(), warm_frame);
        })
        .await
        .expect("bounded governing exchange with the original reopened founder");
        return;
    }
    let preparation = owner.capture_member(
        &row,
        command(&vault, &budget),
        owner.policy.prepare_member().unwrap(),
    );
    let (cell, (keys, cuts)) = preparation
        .prepare_using_issuer(|source, command| {
            use catcoms_rt::NativeChatKeyPurpose as Purpose;
            let cut = |purpose| source.prepare_cut(command, purpose).map_err(|_| refused());
            Ok((
                NativeFounderKeys::prepare(source, command)?,
                [
                    cut(Purpose::AddSdk)?,
                    cut(Purpose::GoverningHeader)?,
                    cut(Purpose::JoinWelcome)?,
                ],
            ))
        })
        .unwrap();
    let mut job = preparation.finish_prepared((cell, keys)).unwrap();
    let runtime = job.inner.loan.body.as_mut().unwrap();
    let driver = runtime.driver.as_mut().unwrap();
    let route = runtime
        .network
        .as_ref()
        .unwrap()
        .invite_routing_plan_data(driver.binding_data().unwrap())
        .unwrap();
    if case == JoinCase::Staged {
        let (old_name, parked_name, same_bytes) = (raw.clone(), parked.clone(), original.clone());
        assert!(driver
            .host_for_governed_add_test()
            .reserve_governed_add_after_preflight_for_test(
                runtime.work.current_for_governed_add_test(),
                &packet,
                &route,
                (&job.inner.keys, &negative),
                runtime.rng.as_mut().unwrap(),
                Box::new(move || {
                    std::fs::rename(&old_name, parked_name).unwrap();
                    std::fs::write(old_name, same_bytes).unwrap();
                }),
            )
            .is_err());
        assert!(find_named(directory.path(), "text.wal.stage.v1").is_empty());
        assert!(find_named(directory.path(), "text.add.request.v2").is_empty());
        assert_eq!(std::fs::read(&raw).unwrap(), original);
        assert_eq!(std::fs::read(&parked).unwrap(), original);
        std::fs::remove_file(&raw).unwrap();
        std::fs::rename(&parked, &raw).unwrap();
    }
    driver
        .host_for_governed_add_test()
        .cover_governed_add_fence_for_test(
            runtime.work.current_for_governed_add_test(),
            (&packet, &replacement),
            &route,
            (&job.inner.keys, cuts),
            (runtime.rng.as_mut().unwrap(), &negative),
            |name, present| {
                if name == "invite.raw.v1" {
                    if present {
                        std::fs::rename(&raw, &parked).unwrap();
                    } else {
                        std::fs::rename(&parked, &raw).unwrap();
                        assert_eq!(std::fs::read(&raw).unwrap(), original);
                    }
                    return;
                }
                if name == "text.add.raw-welcome.v2" {
                    let raw_welcome =
                        only_named(directory.path(), "text.add.sdk-entry.v2").with_file_name(name);
                    let parked = raw_welcome.with_extension("test-parked");
                    if present {
                        std::fs::rename(&raw_welcome, &parked).unwrap();
                    } else {
                        std::fs::rename(&parked, &raw_welcome).unwrap();
                    }
                    return;
                }
                assert!(matches!(
                    name,
                    "text.add.sdk-entry.v2" | "text.add.outcome.v2"
                ));
                let path = only_named(directory.path(), "text.add.request.v2").with_file_name(name);
                let parked_control = path.with_extension("test-parked");
                if present {
                    if path.exists() {
                        let bytes = std::fs::read(&path).unwrap();
                        std::fs::rename(&path, &parked_control).unwrap();
                        std::fs::write(&path, bytes).unwrap();
                    } else {
                        assert_eq!(name, "text.add.outcome.v2");
                        std::fs::write(&path, vec![3; 4096]).unwrap();
                    }
                } else {
                    let replacement = std::fs::read(&path).unwrap();
                    std::fs::remove_file(&path).unwrap();
                    if parked_control.exists() {
                        assert_eq!(std::fs::read(&parked_control).unwrap(), replacement);
                        std::fs::rename(&parked_control, &path).unwrap();
                    } else {
                        assert_eq!(name, "text.add.outcome.v2");
                        assert_eq!(replacement, vec![3; 4096]);
                    }
                }
            },
        )
        .unwrap();
    job.inner.loan.recorded = true;
    drop(job);
    let fence = only_named(directory.path(), "text.wal.stage.v1");
    let frozen = std::fs::read(&fence).unwrap();
    assert!(frozen.len() > 40);
    let request = only_named(directory.path(), "text.add.request.v2");
    let request_bytes = std::fs::read(&request).unwrap();
    let entry = only_named(directory.path(), "text.add.sdk-entry.v2");
    let entry_bytes = std::fs::read(&entry).unwrap();
    assert!(entry_bytes.len() > 40);
    let outcome = only_named(directory.path(), "text.add.outcome.v2");
    let outcome_bytes = std::fs::read(&outcome).unwrap();
    assert!(outcome_bytes.len() > 40);
    let header_attempt = only_named(directory.path(), "text.add.header-attempt.v2");
    let raw_header = only_named(directory.path(), "text.add.raw-header.v2");
    let governing = only_named(directory.path(), "text.add.governing.v2");
    let welcome_intent = only_named(directory.path(), "text.add.welcome-intent.v2");
    let welcome_attempt = only_named(directory.path(), "text.add.welcome-attempt.v2");
    let raw_welcome = only_named(directory.path(), "text.add.raw-welcome.v2");
    let response = only_named(directory.path(), "text.add.response.v2");
    let head_stage = only_named(directory.path(), "text.add.head-stage.v2");
    let header_attempt_bytes = std::fs::read(&header_attempt).unwrap();
    let raw_header_bytes = std::fs::read(&raw_header).unwrap();
    let governing_bytes = std::fs::read(&governing).unwrap();
    let welcome_intent_bytes = std::fs::read(&welcome_intent).unwrap();
    let welcome_attempt_bytes = std::fs::read(&welcome_attempt).unwrap();
    let raw_welcome_bytes = std::fs::read(&raw_welcome).unwrap();
    let response_bytes = std::fs::read(&response).unwrap();
    let head_stage_bytes = std::fs::read(&head_stage).unwrap();
    assert!(raw_header_bytes.len() > header_attempt_bytes.len());
    assert!(check().is_err());
    let parked_fence = fence.with_extension("held");
    let parked_request = request.with_extension("held");
    let parked_entry = entry.with_extension("held");
    let parked_outcome = outcome.with_extension("held");
    let parked_header_attempt = header_attempt.with_extension("held");
    let parked_raw_header = raw_header.with_extension("held");
    let parked_governing = governing.with_extension("held");
    let parked_welcome_intent = welcome_intent.with_extension("held");
    let parked_welcome_attempt = welcome_attempt.with_extension("held");
    let parked_raw_welcome = raw_welcome.with_extension("held");
    let parked_response = response.with_extension("held");
    let parked_head_stage = head_stage.with_extension("held");
    std::fs::rename(&fence, &parked_fence).unwrap();
    std::fs::rename(&request, &parked_request).unwrap();
    std::fs::rename(&entry, &parked_entry).unwrap();
    std::fs::rename(&outcome, &parked_outcome).unwrap();
    std::fs::rename(&header_attempt, &parked_header_attempt).unwrap();
    std::fs::rename(&raw_header, &parked_raw_header).unwrap();
    std::fs::rename(&governing, &parked_governing).unwrap();
    std::fs::rename(&welcome_intent, &parked_welcome_intent).unwrap();
    std::fs::rename(&welcome_attempt, &parked_welcome_attempt).unwrap();
    std::fs::rename(&raw_welcome, &parked_raw_welcome).unwrap();
    std::fs::rename(&response, &parked_response).unwrap();
    std::fs::rename(&head_stage, &parked_head_stage).unwrap();
    assert!(check().is_ok());
    let orphan = fence.with_file_name("text.add.outcome.v2");
    std::fs::write(&orphan, b"incomplete held outcome").unwrap();
    assert!(check().is_err());
    assert_eq!(std::fs::read(&orphan).unwrap(), b"incomplete held outcome");
    std::fs::remove_file(&orphan).unwrap();
    assert!(check().is_ok());
    std::fs::rename(&parked_fence, &fence).unwrap();
    std::fs::rename(&parked_request, &request).unwrap();
    std::fs::rename(&parked_entry, &entry).unwrap();
    std::fs::rename(&parked_outcome, &outcome).unwrap();
    std::fs::rename(&parked_header_attempt, &header_attempt).unwrap();
    std::fs::rename(&parked_raw_header, &raw_header).unwrap();
    std::fs::rename(&parked_governing, &governing).unwrap();
    std::fs::rename(&parked_welcome_intent, &welcome_intent).unwrap();
    std::fs::rename(&parked_welcome_attempt, &welcome_attempt).unwrap();
    std::fs::rename(&parked_raw_welcome, &raw_welcome).unwrap();
    std::fs::rename(&parked_response, &response).unwrap();
    std::fs::rename(&parked_head_stage, &head_stage).unwrap();
    assert_eq!(std::fs::read(fence).unwrap(), frozen);
    assert_eq!(std::fs::read(request).unwrap(), request_bytes);
    assert_eq!(std::fs::read(entry).unwrap(), entry_bytes);
    assert_eq!(std::fs::read(outcome).unwrap(), outcome_bytes);
    assert_eq!(std::fs::read(header_attempt).unwrap(), header_attempt_bytes);
    assert_eq!(std::fs::read(raw_header).unwrap(), raw_header_bytes);
    assert_eq!(std::fs::read(governing).unwrap(), governing_bytes);
    assert_eq!(std::fs::read(welcome_intent).unwrap(), welcome_intent_bytes);
    assert_eq!(
        std::fs::read(welcome_attempt).unwrap(),
        welcome_attempt_bytes
    );
    assert_eq!(std::fs::read(raw_welcome).unwrap(), raw_welcome_bytes);
    assert_eq!(std::fs::read(response).unwrap(), response_bytes);
    assert_eq!(std::fs::read(&head_stage).unwrap(), head_stage_bytes);

    if case == JoinCase::InterruptedInstall {
        let head = head_stage.with_file_name("head.bin");
        let original_head = head.with_extension("test-parked");
        let mut job = prepare(&owner, &row, &vault, &budget);
        let runtime = job.inner.loan.body.as_mut().unwrap();
        runtime
            .driver
            .as_mut()
            .unwrap()
            .host_for_governed_add_test()
            .install_governed_add_for_test(
                runtime.work.current_for_governed_add_test(),
                &packet,
                &route,
                (&job.inner.keys, &negative),
                runtime.rng.as_mut().unwrap(),
                |replace| {
                    if replace {
                        std::fs::rename(&head, &original_head).unwrap();
                        std::fs::write(&head, &head_stage_bytes).unwrap();
                    } else {
                        std::fs::remove_file(&head).unwrap();
                        std::fs::rename(&original_head, &head).unwrap();
                    }
                },
            )
            .unwrap();
        job.inner.loan.recorded = true;
        drop(job);
        assert!(!head_stage.exists());
        assert_eq!(
            std::fs::read(head_stage.with_file_name("head.bin")).unwrap(),
            head_stage_bytes
        );
        assert!(check().is_err());
        assert!(accept(replacement.packet_bytes_data()).is_err());
        assert!(accept(bytes).is_ok());
        let mut close = owner.prepare_retirement().unwrap();
        close.try_retire().unwrap();
        return;
    }

    let key_work = {
        let entries = owner.entries.lock().unwrap();
        assert_eq!(entries.len(), 1);
        entries[0].owner.observe_retirement()
    };
    let unpolled = prepare(&owner, &row, &vault, &budget);
    let cleanup = owner.capture_ui_add_retirement();
    let retiring = vault.begin_ui_retirement(7).unwrap();
    let ui = retiring.observe_drain().unwrap();
    let mut batch = retiring.into_batch().unwrap();
    assert!(!cleanup.try_retire(&ui).unwrap());
    batch.close_owners();
    assert!(!ui.is_drained_cached());
    assert!(
        !cleanup.try_retire(&ui).unwrap(),
        "the original runtime is still loaned"
    );
    let original_cell = unpolled.inner.loan.cell.clone();
    drop(unpolled);
    assert!(cleanup.try_retire(&ui).unwrap());
    assert!(ui.is_drained_cached());
    assert!(original_cell.state.lock().unwrap().interrupted);
    assert!(
        !key_work.is_closed_cached(),
        "UI lock keeps the original Source open"
    );
    let mut close = owner.prepare_retirement().unwrap();
    close.try_retire().unwrap();
    assert!(key_work.is_drained());
}

#[tokio::test]
async fn native_runtime_invite_recovery_reports_exact_original_and_holds_missing_raw() {
    type Host = crate::store::PreparedV2TextHost<MeshService, ChaCha20Rng>;
    use NativeTextInviteRecovery as Recovery;
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe70e);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let source = RequestCancellation::new(receiver, None);
    let token = [55; 32];
    let inspect = |token, lifetime| {
        prepare(&owner, &row, &vault, &budget).inspect_invite(token, lifetime, &source)
    };
    assert!(inspect(token, 60_000).is_err());
    assert!(find_named(directory.path(), "invite.intent.v1").is_empty());
    prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent(token, 60_000, &source)
        .unwrap();
    assert_eq!(inspect(token, 60_000), Ok(Recovery::IntentOnly));
    assert!(inspect([56; 32], 60_000).is_err());
    assert!(inspect(token, 60_001).is_err());

    let intent = only_named(directory.path(), "invite.intent.v1");
    let attempt = intent.with_file_name("invite.attempt.v1");
    let raw = intent.with_file_name("invite.raw.v1");
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let cancelled = RequestCancellation::new(receiver, None);
    Host::after_invite_key_for_test(Box::new(move || {
        sender.send_replace(true);
    }));
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).save_invite(token, 60_000, &cancelled),
        Err(V2MemberSaveRefusal::Cancelled)
    );
    let attempt_frame = std::fs::read(&attempt).unwrap();
    assert_eq!(inspect(token, 60_000), Ok(Recovery::KeyAttemptHeld));
    assert!(!raw.exists());
    assert_eq!(std::fs::read(&attempt).unwrap(), attempt_frame);

    let saved = prepare(&owner, &row, &vault, &budget)
        .save_invite(token, 60_000, &source)
        .unwrap();
    let signed = Recovery::SignatureRecovered {
        binding_id: saved.binding_id(),
        expires_at_ms: saved.expires_at_ms(),
    };
    assert_eq!(inspect(token, 60_000), Ok(signed));
    let attempt_parked = attempt.with_extension("held");
    let raw_frame = std::fs::read(&raw).unwrap();
    std::fs::rename(&attempt, &attempt_parked).unwrap();
    assert!(
        inspect(token, 60_000).is_err(),
        "Raw cannot outlive its attempted parent"
    );
    assert_eq!(std::fs::read(&raw).unwrap(), raw_frame);
    std::fs::rename(&attempt_parked, &attempt).unwrap();
    assert_eq!(inspect(token, 60_000), Ok(signed));

    let raw_parked = raw.with_extension("held");
    std::fs::rename(&raw, &raw_parked).unwrap();
    assert_eq!(inspect(token, 60_000), Ok(Recovery::KeyAttemptHeld));
    assert!(prepare(&owner, &row, &vault, &budget)
        .save_invite(token, 60_000, &source)
        .is_err());
    assert!(!raw.exists());
    assert_eq!(std::fs::read(raw_parked).unwrap(), raw_frame);
}

#[tokio::test]
async fn native_runtime_invite_recovery_rechecks_file_identity_after_authentication() {
    type Host = crate::store::PreparedV2TextHost<MeshService, ChaCha20Rng>;
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe70f);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let negative = RequestCancellation::new(receiver, None);
    let token = [57; 32];
    prepare(&owner, &row, &vault, &budget)
        .save_invite(token, 60_000, &negative)
        .unwrap();
    let raw = only_named(directory.path(), "invite.raw.v1");
    let raw_frame = std::fs::read(&raw).unwrap();
    let held = raw.with_extension("held");
    let held_for_hook = held.clone();
    let path = raw.clone();
    let copy = raw_frame.clone();
    Host::after_invite_read_for_test(Box::new(move || {
        std::fs::rename(&path, &held_for_hook).unwrap();
        std::fs::write(path, copy).unwrap();
    }));
    assert!(prepare(&owner, &row, &vault, &budget)
        .inspect_invite(token, 60_000, &negative)
        .is_err());
    assert_eq!(std::fs::read(&raw).unwrap(), raw_frame);
    assert_eq!(std::fs::read(&held).unwrap(), raw_frame);
    std::fs::remove_file(&raw).unwrap();
    std::fs::rename(held, &raw).unwrap();

    // This replacement has a valid tag under the same domain, context and
    // intent. It still cannot satisfy Raw's phase and parent grammar.
    let attempt = raw.with_file_name("invite.attempt.v1");
    let wrong_phase = std::fs::read(attempt).unwrap();
    std::fs::write(&raw, &wrong_phase).unwrap();
    assert!(prepare(&owner, &row, &vault, &budget)
        .inspect_invite(token, 60_000, &negative)
        .is_err());
    assert_eq!(std::fs::read(&raw).unwrap(), wrong_phase);

    // A present torn record is a refusal, not evidence that Raw is absent.
    std::fs::write(&raw, &raw_frame[..128]).unwrap();
    assert!(prepare(&owner, &row, &vault, &budget)
        .inspect_invite(token, 60_000, &negative)
        .is_err());
    assert_eq!(std::fs::read(raw).unwrap(), &raw_frame[..128]);
}

#[tokio::test]
async fn native_runtime_invite_signing_requires_covered_attempt_and_replays_only_covered_raw() {
    type Host = crate::store::PreparedV2TextHost<MeshService, ChaCha20Rng>;
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe70b);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    let token = [52; 32];
    let (_, expires) = prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent(token, 60_000, &session)
        .unwrap();
    let intent = only_named(directory.path(), "invite.intent.v1");
    let attempt = intent.with_file_name("invite.attempt.v1");
    let raw = intent.with_file_name("invite.raw.v1");
    let original = std::fs::read(&intent).unwrap();

    // Leave the attempt torn. The key hook must survive this first failure.
    Host::fail_partial_invite_write_for_test();
    let key_entries = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed_entries = key_entries.clone();
    Host::after_invite_key_for_test(Box::new(move || {
        observed_entries.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Host::fail_partial_invite_write_for_test();
    }));
    let save = || prepare(&owner, &row, &vault, &budget).save_invite(token, 60_000, &session);
    assert!(save().is_err());
    assert_eq!(key_entries.load(std::sync::atomic::Ordering::SeqCst), 0);
    let partial_attempt = std::fs::read(&attempt).unwrap();
    assert_eq!(partial_attempt.len(), 128);
    assert!(!raw.exists());

    // The key returns once; the first Raw write loses its result after a prefix.
    assert!(save().is_err());
    assert_eq!(key_entries.load(std::sync::atomic::Ordering::SeqCst), 1);
    let covered_attempt = std::fs::read(&attempt).unwrap();
    assert!(covered_attempt.starts_with(&partial_attempt));
    assert!(covered_attempt.len() > partial_attempt.len());
    let partial_raw = std::fs::read(&raw).unwrap();
    assert_eq!(partial_raw.len(), 128);

    let saved = save().unwrap();
    assert_ne!(saved.binding_id(), [0; 32]);
    assert_eq!(saved.expires_at_ms(), expires);
    let packet =
        crate::store::NativeTextInvitePacketData::decode(saved.packet_bytes_data()).unwrap();
    assert_eq!(packet.binding().id_data(), saved.binding_id());
    assert_eq!(packet.binding().spec_data().expires_at_ms, expires);
    assert_eq!(save(), Ok(saved));
    assert_eq!(std::fs::read(&intent).unwrap(), original);
    assert_eq!(std::fs::read(&attempt).unwrap(), covered_attempt);
    let covered_raw = std::fs::read(&raw).unwrap();
    assert!(covered_raw.starts_with(&partial_raw));
    assert!(covered_raw.len() > partial_raw.len());
    std::fs::write(&raw, &partial_raw).unwrap();
    assert!(
        save().is_err(),
        "a covered Raw cannot be repaired as an in-flight prefix"
    );
    assert_eq!(std::fs::read(&raw).unwrap(), partial_raw);
}

#[tokio::test]
async fn native_runtime_invite_signing_refuses_preexisting_attempt_or_orphan_raw() {
    for (name, other) in [
        ("invite.attempt.v1", "invite.raw.v1"),
        ("invite.raw.v1", "invite.attempt.v1"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let (vault, budget) = selected_governed(directory.path());
        let (owner, row) = active(&vault, &budget, 0xe70c);
        let (_sender, receiver) = tokio::sync::watch::channel(false);
        let session = RequestCancellation::new(receiver, None);
        let token = [53; 32];
        prepare(&owner, &row, &vault, &budget)
            .prepare_invite_intent(token, 60_000, &session)
            .unwrap();
        let intent = only_named(directory.path(), "invite.intent.v1");
        let path = intent.with_file_name(name);
        std::fs::write(&path, b"unknown previous signing state").unwrap();
        let save = || prepare(&owner, &row, &vault, &budget).save_invite(token, 60_000, &session);
        assert!(save().is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"unknown previous signing state"
        );
        assert!(!intent.with_file_name(other).exists());
        std::fs::remove_file(&path).unwrap();
        assert!(
            save().is_err(),
            "observed unknown state must survive removal"
        );
        assert!(!path.exists());
        assert!(!intent.with_file_name(other).exists());
    }
}

#[tokio::test]
async fn native_runtime_invite_signing_late_cancel_keeps_the_exact_saved_result() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe70d);
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    super::super::super::invite::AFTER_COVER.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(Box::new(move || {
            sender.send_replace(true);
        }));
    });
    let token = [54; 32];
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).save_invite(token, 60_000, &session),
        Err(V2MemberSaveRefusal::Cancelled)
    );
    let path = only_named(directory.path(), "invite.raw.v1");
    let covered = std::fs::read(&path).unwrap();
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let fresh = RequestCancellation::new(receiver, None);
    assert!(prepare(&owner, &row, &vault, &budget)
        .save_invite(token, 60_001, &fresh)
        .is_err());
    let saved = prepare(&owner, &row, &vault, &budget)
        .save_invite(token, 60_000, &fresh)
        .unwrap();
    assert_ne!(saved.binding_id(), [0; 32]);
    assert_eq!(std::fs::read(path).unwrap(), covered);
}

#[tokio::test]
async fn native_runtime_invite_original_uses_current4_and_does_not_block_ordinary_member() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe701);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    let original = prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([41; 32], 60_000, &session)
        .unwrap();
    assert_ne!(original.0, [0; 32]);
    assert!(original.1 >= 60_000);
    let journal = only_named(directory.path(), "invite.intent.v1");
    let frame = std::fs::read(&journal).unwrap();
    assert!(frame.len() > 40 && frame.len() <= 8192);
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_invite_intent([41; 32], 60_000, &session),
        Ok(original)
    );
    assert_eq!(
        std::fs::read(&journal).unwrap(),
        frame,
        "exact retry preserves the same sealed frame"
    );
    // Different token/settings cannot replace the retained draw.
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([42; 32], 60_000, &session)
        .is_err());
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([41; 32], 60_001, &session)
        .is_err());
    let text = body("ordinary authoring after unsigned invite preparation");
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&text), &session),
        Ok(V2MemberSaveOutcome::Ready)
    );
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_invite_intent([41; 32], 60_000, &session),
        Ok(original)
    );
    assert_eq!(
        std::fs::read(journal).unwrap(),
        frame,
        "ordinary authoring preserves the invitation family"
    );
}

#[tokio::test]
async fn native_runtime_invite_partial_write_reuses_the_same_original_and_ciphertext() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe706);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    crate::store::PreparedV2TextHost::<MeshService, ChaCha20Rng>::fail_partial_invite_write_for_test();
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([47; 32], 60_000, &session)
        .is_err());
    let path = only_named(directory.path(), "invite.intent.v1");
    let prefix = std::fs::read(&path).unwrap();
    assert_eq!(prefix.len(), 128);
    let original = prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([47; 32], 60_000, &session)
        .unwrap();
    let frame = std::fs::read(&path).unwrap();
    assert!(frame.len() > prefix.len() && frame.starts_with(&prefix));
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_invite_intent([47; 32], 60_000, &session),
        Ok(original)
    );
    assert_eq!(std::fs::read(path).unwrap(), frame);
}

#[tokio::test]
async fn native_runtime_invite_corrupt_or_missing_covered_journal_never_becomes_empty_usage() {
    for missing in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let (vault, budget) = selected_governed(directory.path());
        let (owner, row) = active(&vault, &budget, 0xe707 + u64::from(missing));
        let (_sender, receiver) = tokio::sync::watch::channel(false);
        let session = RequestCancellation::new(receiver, None);
        prepare(&owner, &row, &vault, &budget)
            .prepare_invite_intent([48; 32], 60_000, &session)
            .unwrap();
        let path = only_named(directory.path(), "invite.intent.v1");
        let original = std::fs::read(&path).unwrap();
        if missing {
            std::fs::rename(&path, path.with_extension("held")).unwrap();
        } else {
            std::fs::write(&path, b"torn quota/intent").unwrap();
        }
        assert!(prepare(&owner, &row, &vault, &budget)
            .prepare_invite_intent([48; 32], 60_000, &session)
            .is_err());
        assert!(prepare(&owner, &row, &vault, &budget)
            .prepare_invite_intent([49; 32], 60_000, &session)
            .is_err());
        if missing {
            assert!(!path.exists());
        } else {
            assert_eq!(std::fs::read(&path).unwrap(), b"torn quota/intent");
        }
        assert!(original.len() > 40);
    }
}

#[tokio::test]
async fn native_runtime_invite_unknown_preexisting_state_is_preserved_and_ordinary_saves_still_work(
) {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe709);
    // Enter the real ordinary lane first to ensure its generation-1 pages exist.
    let text = body("ordinary state before the invitation journal");
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&text), &session),
        Ok(V2MemberSaveOutcome::Ready)
    );
    let path = only_named(directory.path(), "text.pages").join("invite.intent.v1");
    std::fs::write(&path, b"unknown/future journal").unwrap();
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([50; 32], 60_000, &session)
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"unknown/future journal");
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&text), &session),
        Ok(V2MemberSaveOutcome::Ready)
    );
    std::fs::remove_file(&path).unwrap();
    assert!(
        prepare(&owner, &row, &vault, &budget)
            .prepare_invite_intent([50; 32], 60_000, &session)
            .is_err(),
        "removing previously unknown quota evidence cannot reset usage"
    );
    assert!(!path.exists());
}

#[tokio::test]
async fn native_runtime_invite_lost_reply_after_cover_retries_without_rewriting_the_intent() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe70a);
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    super::super::super::invite::AFTER_COVER.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(Box::new(move || {
            sender.send_replace(true);
        }));
    });
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_invite_intent([51; 32], 60_000, &session),
        Err(V2MemberSaveRefusal::Cancelled)
    );
    let path = only_named(directory.path(), "invite.intent.v1");
    let frame = std::fs::read(&path).unwrap();
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let fresh = RequestCancellation::new(receiver, None);
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([51; 32], 60_000, &fresh)
        .is_ok());
    assert_eq!(std::fs::read(path).unwrap(), frame);
    let publication = prepare(&owner, &row, &vault, &budget)
        .prepare_invite_publication([51; 32], 60_000, fresh.clone())
        .unwrap();
    assert!(publication.is_current_cached());
    let exact = publication.packet_bytes_data().to_vec();
    assert!(matches!(
        owner
            .capture_member(
                &row,
                command(&vault, &budget),
                owner.policy.prepare_member().unwrap()
            )
            .finish(),
        Err(V2MemberSaveRefusal::Busy)
    ));
    sender.send_replace(true);
    assert!(!publication.is_current_cached());
    drop(publication);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let retried = prepare(&owner, &row, &vault, &budget)
        .prepare_invite_publication([51; 32], 60_000, RequestCancellation::new(receiver, None))
        .unwrap();
    assert_eq!(retried.packet_bytes_data(), exact.as_slice());
}

#[tokio::test]
async fn native_runtime_invite_refuses_plain_native3_without_disabling_ordinary_member() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe702);
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_invite_intent([43; 32], 60_000, &session),
        Err(V2MemberSaveRefusal::Failed)
    );
    let text = body("old-family member authoring still works");
    assert_eq!(
        prepare(&owner, &row, &vault, &budget).prepare_member_save(sign_request(&text), &session),
        Ok(V2MemberSaveOutcome::Ready)
    );
}

#[tokio::test]
async fn native_runtime_invite_requires_original4_after_outer_admission() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe703);
    let marker = directory
        .path()
        .join(ARCHIVE_BOOTSTRAP_ROOT)
        .join(GOVERNANCE_MARKER);
    let parked = directory.path().join("invite-original4.held");
    let target = marker.clone();
    let keep = parked.clone();
    let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    set_after_original_source_hook_for_test(Box::new(move || {
        std::fs::rename(&target, keep).unwrap();
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    }));
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([44; 32], 60_000, &session)
        .is_err());
    assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
    std::fs::rename(parked, marker).unwrap();
    assert!(prepare(&owner, &row, &vault, &budget)
        .prepare_invite_intent([44; 32], 60_000, &session)
        .is_ok());
}

#[tokio::test]
async fn native_runtime_invite_cancelled_or_closed_source_never_returns_prepared_success() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let (owner, row) = active(&vault, &budget, 0xe704);
    let (sender, receiver) = tokio::sync::watch::channel(false);
    let session = RequestCancellation::new(receiver, None);
    let job = prepare(&owner, &row, &vault, &budget);
    sender.send_replace(true);
    assert_eq!(
        job.prepare_invite_intent([45; 32], 60_000, &session),
        Err(V2MemberSaveRefusal::Cancelled)
    );
    sender.send_replace(false);
    let job = prepare(&owner, &row, &vault, &budget);
    owner.entries.lock().unwrap()[0].owner.close();
    assert_eq!(
        job.prepare_invite_intent([45; 32], 60_000, &session),
        Err(V2MemberSaveRefusal::Unavailable)
    );
}

#[tokio::test]
async fn review_hold_native_open_requires_a_real_founder_and_the_held_marker() {
    use super::super::super::tests::selected_joined;
    use crate::store::critical_namespaces::{
        native_registry::preparation::tests::{current_policy, SECRET},
        pending_join_codec as grammar,
        review_hold_namespace::{self as review, declaration::ReviewDeclarationKind},
        Slot,
    };
    use crate::store::persistence::governance_layout::joined::review_hold::{
        DIRECTORY_NAME, MARKER_NAME,
    };
    use crate::store::NativeTextJoinedStorage;
    use rand_core::SeedableRng;

    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x1410);
    for founder in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (vault, budget) = selected_joined(root.path());
        if founder {
            let (sources, row) = active(&vault, &budget, 0x1411);
            let mut retirement = sources.prepare_retirement().unwrap();
            tokio::time::timeout(Duration::from_secs(8), async {
                while retirement.try_retire().unwrap()
                    == crate::store::NativeTextSourceRetirementStatus::Pending
                {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            drop((retirement, row, sources));
        }
        drop((vault, budget));
        let ordinary = NativeTextJoinedStorage::open_for_native_startup(
            root.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .unwrap();
        let store = ordinary.actual_store_for_test().unwrap();
        let key = zeroize::Zeroizing::new(store.keys.db_key().unwrap());
        let domain = store.chat_vault_domain().unwrap();
        let proof = crate::store::critical_namespaces::native_registry::VerifiedFounderReviewParent::capture(store, ReviewDeclarationKind::Hold);
        if founder {
            let proof = proof.unwrap();
            assert_eq!(proof.layout().vault, domain);
            assert_eq!(
                proof.original_catalog(),
                std::fs::read(root.path().join(Slot::Current.name())).unwrap()
            );
            assert_ne!(proof.index_digest(), [0; 32]);
            assert_ne!(proof.founder_digest(), [0; 32]);

            // The declaration verifier must be able to reprove the fixed
            // founder leaves while its separately checked Stage exists.
            // This helper reads only and cannot bless or select that Stage.
            let stage = root.path().join(Slot::Stage.name());
            std::fs::write(&stage, b"inert test stage").unwrap();
            proof.require_original(store).unwrap();
            assert_eq!(std::fs::read(&stage).unwrap(), b"inert test stage");
            std::fs::remove_file(stage).unwrap();
        } else {
            assert!(proof.is_err());
        }
        if founder {
            let current = root.path().join(Slot::Current.name());
            let scratch = root
                .path()
                .join("chat-critical-namespaces.review-hold.claim");
            let raw = std::fs::read(&current).unwrap();
            let draft = store
                .prepare_founder_review_declaration(ReviewDeclarationKind::Hold, &mut rng)
                .expect("prepare the genuine founder claim");
            let mut corrupt = draft.seed_for_test().to_vec();
            let torn = corrupt[..corrupt.len() - 1].to_vec();
            *corrupt.last_mut().unwrap() ^= 1;
            drop(draft);
            drop(ordinary);
            std::fs::write(&scratch, &corrupt).unwrap();
            assert!(NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy()
            )
            .is_err());
            assert_eq!(std::fs::read(&scratch).unwrap(), corrupt);
            assert_eq!(std::fs::read(&current).unwrap(), raw);
            std::fs::write(&scratch, &torn).unwrap();
            let unrelated = root.path().join(Slot::Stage.name());
            std::fs::write(&unrelated, b"separate unfinished catalog").unwrap();
            assert!(NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy()
            )
            .is_err());
            assert_eq!(std::fs::read(&scratch).unwrap(), torn);
            assert_eq!(
                std::fs::read(&unrelated).unwrap(),
                b"separate unfinished catalog"
            );
            std::fs::remove_file(&unrelated).unwrap();
            let ordinary = NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
            .expect("a provably truncated private scratch leaves the founder readable");
            assert_eq!(std::fs::read(&current).unwrap(), raw);
            assert!(!scratch.exists());
            let store = ordinary.actual_store_for_test().unwrap();
            let mut declaration = store
                .prepare_founder_review_declaration(ReviewDeclarationKind::Hold, &mut rng)
                .unwrap();
            declaration
                .stage_for_test(store)
                .expect("cover the claim, 32-byte marker and genuine catalog Stage");
            drop(declaration);
            drop(ordinary);
            // Cold startup must settle these actual, previously admitted
            // files before the ordinary catalog/registry inspector can run.
            let stage = root.path().join(Slot::Stage.name());
            let candidate = std::fs::read(&stage).unwrap();
            let raw = std::fs::read(root.path().join(Slot::Current.name())).unwrap();
            assert_ne!(raw, candidate);
            let prior = zeroize::Zeroizing::new(
                catcoms_crypto::unseal(&key, &crate::store::unframe(&raw).unwrap()).unwrap(),
            );
            let capability = grammar::parse_review_hold_family(&prior, &domain, true)
                .unwrap()
                .governance
                .unwrap();
            let governance_marker = root
                .path()
                .join(crate::store::critical_namespaces::ARCHIVE_BOOTSTRAP_ROOT)
                .join(crate::store::critical_namespaces::governance_layout::GOVERNANCE_MARKER);
            let exact = std::fs::read(&governance_marker).unwrap();
            let alternate =
                crate::store::critical_namespaces::governance_layout::codec::seal_marker(
                    &key, capability, &mut rng,
                )
                .unwrap();
            assert_ne!(exact.as_slice(), alternate.as_slice());
            std::fs::write(&governance_marker, &*alternate).unwrap();
            assert!(NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
            .is_err());
            assert_eq!(std::fs::read(&current).unwrap(), raw);
            assert_eq!(std::fs::read(&stage).unwrap(), candidate);
            std::fs::write(&governance_marker, exact).unwrap();
            let mounted = NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy(),
            )
            .expect("recover the exact founder declaration through the cold catalog gate");
            assert_eq!(
                std::fs::read(root.path().join(Slot::Current.name())).unwrap(),
                candidate
            );
            assert!(!stage.exists());
            assert!(!root
                .path()
                .join(crate::store::critical_namespaces::governance_layout::GOVERNANCE_SEED)
                .exists());
            assert!(mounted
                .actual_store_for_test()
                .unwrap()
                .has_mounted_review_hold()
                .unwrap());
            let marker_path = root.path().join(MARKER_NAME);
            let marker = std::fs::read(&marker_path).unwrap();
            let store = mounted.actual_store_for_test().unwrap();
            assert!(store.has_mounted_review_hold().unwrap());
            let scope = crate::store::persistence::v2_shared_history::SharedHistoryScope {
                vault: domain,
                group: [71; 16],
                profile: catcoms_replication::chat::owner_facts::OwnerFactId::from_bytes([72; 32]),
                tenure: catcoms_replication::chat::owner_header::OwnerTenureId::from_bytes(
                    [73; 32],
                ),
                creation: [74; 32],
                channel: 75,
            };
            let directory = store
                .review_hold_partition_for_test(scope, || Ok(()))
                .unwrap();
            // Windows cannot rename the parent while its child is held
            // open. Replacing the child exercises the same cached branch
            // and its recheck after the original parent sync.
            let displaced = directory.with_extension("parked");
            let mut snapped = false;
            assert!(store
                .review_hold_partition_for_test(scope, || {
                    snapped = true;
                    std::fs::rename(&directory, &displaced).unwrap();
                    std::fs::create_dir(&directory).unwrap();
                    Ok(())
                })
                .is_err());
            assert!(
                snapped,
                "a cached partition still crosses the parent barrier"
            );
            assert!(store
                .review_hold_partition_for_test(scope, || Ok(()))
                .is_err());
            let parked = marker_path.with_extension("parked");
            std::fs::rename(&marker_path, &parked).unwrap();
            std::fs::write(&marker_path, marker).unwrap();
            assert!(store.has_mounted_review_hold().is_err());
            continue;
        }
        drop(ordinary);

        // Emulate an already selected, authenticated declaration. The
        // production declaration writer and its power-cut recovery have
        // independent obligations outside this read-only opener fixture.
        let current = root.path().join(Slot::Current.name());
        let raw = std::fs::read(&current).unwrap();
        let prior = zeroize::Zeroizing::new(
            catcoms_crypto::unseal(&key, &crate::store::unframe(&raw).unwrap()).unwrap(),
        );
        let layout = review::prepare_declaration(&prior, &domain).unwrap();
        let parsed = grammar::parse_review_hold_family(&layout, &domain, true).unwrap();
        let marker = review::marker_data(&key, parsed.review_hold_payload.unwrap()).unwrap();
        let selected = crate::store::frame(&catcoms_crypto::seal(&key, &layout, &mut rng).unwrap());
        let marker_path = root.path().join(MARKER_NAME);
        std::fs::write(&current, &selected).unwrap();
        std::fs::create_dir(root.path().join(DIRECTORY_NAME)).unwrap();
        assert!(NativeTextJoinedStorage::open_for_native_startup(
            root.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .is_err());

        std::fs::write(&marker_path, marker).unwrap();
        assert!(
            NativeTextJoinedStorage::open_for_native_startup(
                root.path(),
                SECRET,
                &mut rng,
                current_policy()
            )
            .is_err(),
            "an already-selected catalog and valid marker cannot create a founder"
        );
        assert_eq!(std::fs::read(&current).unwrap(), selected);
        assert_eq!(std::fs::read(&marker_path).unwrap(), marker);
    }
}

#[tokio::test]
async fn review_decision_native_cold_selection_requires_the_original_hold_and_an_empty_journal() {
    use super::super::super::tests::selected_joined;
    use crate::store::critical_namespaces::{
        governance_layout::GOVERNANCE_SEED,
        native_registry::preparation::tests::{current_policy, SECRET},
        pending_join_codec as grammar,
        review_hold_namespace::declaration::ReviewDeclarationKind,
        Slot,
    };
    use crate::store::persistence::governance_layout::joined::review_hold::MARKER_NAME;
    use crate::store::NativeTextJoinedStorage;
    use rand_core::SeedableRng;

    let root = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_joined(root.path());
    let (sources, row) = active(&vault, &budget, 0x1511);
    let mut retirement = sources.prepare_retirement().unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while retirement.try_retire().unwrap()
            == crate::store::NativeTextSourceRetirementStatus::Pending
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop((retirement, row, sources, vault, budget));

    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x1510);
    let open = |rng: &mut rand_chacha::ChaCha20Rng| {
        NativeTextJoinedStorage::open_for_native_startup(root.path(), SECRET, rng, current_policy())
    };
    let ordinary = open(&mut rng).unwrap();
    assert!(ordinary
        .select_review_storage_before_founder_startup(&mut rng)
        .unwrap());
    drop(ordinary);
    let held = open(&mut rng).unwrap();
    let store = held.actual_store_for_test().unwrap();
    assert!(store.has_mounted_review_hold().unwrap());
    assert!(!store.has_mounted_review_decision().unwrap());
    let key = zeroize::Zeroizing::new(store.keys.db_key().unwrap());
    let domain = store.chat_vault_domain().unwrap();
    let marker_path = root.path().join(MARKER_NAME);
    let marker = std::fs::read(&marker_path).unwrap();
    let current_path = root.path().join(Slot::Current.name());
    let old = std::fs::read(&current_path).unwrap();
    let mut declaration = store
        .prepare_founder_review_declaration(ReviewDeclarationKind::Decision, &mut rng)
        .unwrap();
    declaration.stage_for_test(store).unwrap();
    drop(declaration);
    drop(held);

    let stage = root.path().join(Slot::Stage.name());
    let candidate = std::fs::read(&stage).unwrap();
    let claim = root.path().join(GOVERNANCE_SEED);
    let original_claim = std::fs::read(&claim).unwrap();
    let mut crossed = marker.clone();
    crossed[0] ^= 1;
    std::fs::write(&marker_path, crossed).unwrap();
    assert!(open(&mut rng).is_err());
    assert_eq!(std::fs::read(&current_path).unwrap(), old);
    assert_eq!(std::fs::read(&stage).unwrap(), candidate);
    assert_eq!(std::fs::read(&claim).unwrap(), original_claim);
    std::fs::write(&marker_path, &marker).unwrap();

    let selected = open(&mut rng).expect("cold startup selects exactly the covered ID11 Stage");
    let store = selected.actual_store_for_test().unwrap();
    assert!(store.has_mounted_review_hold().unwrap());
    assert!(store.has_mounted_review_decision().unwrap());
    assert!(!selected
        .select_review_storage_before_founder_startup(&mut rng)
        .unwrap());
    assert_eq!(selected.row_count_data().unwrap(), 1);
    assert_eq!(std::fs::read(&current_path).unwrap(), candidate);
    assert_eq!(std::fs::read(&marker_path).unwrap(), marker);
    assert!(!stage.exists());
    assert!(!claim.exists());
    let plain = zeroize::Zeroizing::new(
        catcoms_crypto::unseal(&key, &crate::store::unframe(&candidate).unwrap()).unwrap(),
    );
    assert!(grammar::parse_native_review_startup(&plain, &domain, true).is_err());
    assert!(grammar::parse_review_decision_family(&plain, &domain, true).is_ok());
    drop(selected);
    let debris = root.path().join("chat-v2-review-decisions/torn-record");
    std::fs::write(&debris, b"torn decision record").unwrap();
    let reopened = open(&mut rng).expect("the selected founder can use ordinary history");
    assert_eq!(reopened.row_count_data().unwrap(), 1);
    let store = reopened.actual_store_for_test().unwrap();
    assert!(store
        .with_review_decision_control::<()>(|_, _| panic!(
            "unexpected files cannot enter a decision"
        ))
        .is_err());
    assert_eq!(std::fs::read(&debris).unwrap(), b"torn decision record");
    assert_eq!(std::fs::read(&current_path).unwrap(), candidate);
    drop(reopened);

    // The catalog still owns the exact ID11 declaration when an optional
    // physical anchor is damaged. It can neither repair nor recreate it.
    let decision_dir = root.path().join("chat-v2-review-decisions");
    let decision_marker = root
        .path()
        .join("chat-critical-namespaces.review-decision.marker");
    let original_marker = std::fs::read(&decision_marker).unwrap();
    let check_ordinary = |rng: &mut rand_chacha::ChaCha20Rng| {
        let ordinary = open(rng).unwrap();
        assert_eq!(ordinary.row_count_data().unwrap(), 1);
        assert!(!ordinary
            .select_review_storage_before_founder_startup(rng)
            .unwrap());
        let store = ordinary.actual_store_for_test().unwrap();
        assert!(!store.has_mounted_review_decision().unwrap());
        assert!(store
            .with_review_decision_control::<()>(|_, _| {
                panic!("a damaged optional journal cannot act")
            })
            .is_err());
        assert!(ordinary.prepare_recovered_founder().is_ok());
        assert_eq!(std::fs::read(&current_path).unwrap(), candidate);
        assert!(!stage.exists() && !claim.exists());
    };
    for missing in [&decision_marker, &decision_dir] {
        let parked = missing.with_extension("parked-for-recovery-test");
        std::fs::rename(missing, &parked).unwrap();
        check_ordinary(&mut rng);
        assert!(!missing.exists());
        std::fs::rename(parked, missing).unwrap();
    }
    let mut corrupt = original_marker.clone();
    corrupt[0] ^= 0x40;
    std::fs::write(&decision_marker, &corrupt).unwrap();
    check_ordinary(&mut rng);
    assert_eq!(std::fs::read(&decision_marker).unwrap(), corrupt);
    std::fs::write(decision_marker, original_marker).unwrap();
    assert_eq!(std::fs::read(debris).unwrap(), b"torn decision record");
}
