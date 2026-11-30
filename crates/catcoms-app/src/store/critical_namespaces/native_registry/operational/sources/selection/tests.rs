//! Genuine Mesh/whole NativeRequired founder. Synthetic UI proves no native
//! caller authentication. A selection must remain metadata after actual teardown.
use super::super::network::tests::prepared_mesh_founder;
use super::super::tests::{command, inputs, request, selected};
use super::*;
use catcoms_rt::Clock;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;

#[tokio::test]
async fn native_runtime_selection_requires_the_genuine_covered_active_runtime() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected(directory.path());
    let owner = prepared_mesh_founder(&vault, &budget, 0xef01);
    assert!(matches!(
        owner
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
            .select_stored_runtime(),
        Err(NativeTextCreationRefusal::Unavailable)
    ));
    owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .cover_founder_activation()
        .unwrap();
    let job = owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap();
    let stored = {
        let body = job.loan.body.as_ref().unwrap();
        let original = body.request.as_ref().unwrap();
        body.work
            .lookup_creation(original.invocation, original.digest)
            .unwrap()
            .unwrap()
    };
    assert_eq!(stored.state, crate::store::NativeCreationStateData::Founder);
    let selection = job.select_stored_runtime().unwrap();
    assert_eq!(selection.id_data(), stored.id);
}

#[tokio::test]
async fn native_runtime_selection_reuses_one_paid_allocation_through_actual_retirement() {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected(directory.path());
    let owner = prepared_mesh_founder(&vault, &budget, 0xef02);
    owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .cover_founder_activation()
        .unwrap();
    let pool = owner.policy.pool.clone();
    let charged = pool.charged_for_test();
    let first = owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .select_stored_runtime()
        .unwrap();
    let mut retained = Vec::new();
    for _ in 0..32 {
        let next = owner
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
            .select_stored_runtime()
            .unwrap();
        assert!(first.same_original(&next));
        assert!(
            Arc::ptr_eq(&first.original, &next.original),
            "one actual canonical allocation, not unbounded retries on one debit"
        );
        retained.push(next);
        assert_eq!(pool.charged_for_test(), charged);
    }
    let stale = owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap();
    first.close_original_cached();
    let mut retirement = owner.prepare_retirement().unwrap();
    assert!(matches!(
        stale.select_stored_runtime(),
        Err(NativeTextCreationRefusal::Unavailable)
    ));
    let mut drained = false;
    for _ in 0..1000 {
        if retirement.try_retire().unwrap() == NativeTextSourceRetirementStatus::Drained {
            drained = true;
            break;
        }
        catcoms_rt::SystemClock
            .sleep(std::time::Duration::from_millis(10))
            .await;
    }
    assert!(drained, "actual SDK/body/original TCP must drain");
    assert!(
        first.same_original(&retained[0]),
        "closure does not turn identity into authority"
    );
    drop(retirement);
    drop(owner);
    drop(vault);
    // The actual original files are free despite live selection handles.
    crate::store::NativeIndexStore::open_lifecycle3_for_test(
        directory.path(),
        crate::store::critical_namespaces::native_registry::preparation::tests::SECRET,
        &mut rand_chacha::ChaCha20Rng::from_seed([0xef; 32]),
        crate::store::critical_namespaces::native_registry::preparation::tests::current_policy(),
    )
    .unwrap();
    assert_eq!(
        pool.charged_for_test(),
        ENTRY_BYTES,
        "only the exact selector's original debit remains"
    );
    drop(retained);
    assert_eq!(pool.charged_for_test(), ENTRY_BYTES);
    drop(first);
    assert_eq!(pool.charged_for_test(), 0);
}

#[tokio::test]
async fn local_departure_waits_for_the_original_live_founder_source() {
    use super::super::tests::selected_with_ui;
    use crate::store::critical_namespaces::native_registry::preparation::tests::{
        current_policy, SECRET,
    };
    use crate::store::NativeTextJoinedStorage;
    use std::time::Duration;

    let directory = tempfile::tempdir().unwrap();
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let generation = Arc::new(AtomicU64::new(7));
    let authorized = Arc::new(AtomicU64::new(7));
    let locked = Arc::new(AtomicBool::new(false));
    let (vault, budget) = selected_with_ui(
        directory.path(),
        true,
        (generation.clone(), authorized.clone(), locked.clone()),
    );
    let sources = prepared_mesh_founder(&vault, &budget, 0xeb41);
    let start = || {
        sources
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
    };
    start().cover_founder_activation().unwrap();
    let row = start().select_stored_runtime().unwrap();
    let parent = directory.path().join("chat-critical-namespaces.bin");
    let previous = std::fs::read(&parent).unwrap();
    let shared = directory
        .path()
        .join(crate::store::critical_namespaces::governance_layout::GOVERNANCE_SEED);
    let mut rng = ChaCha20Rng::seed_from_u64(0xeb42);
    let command_at = |generation| {
        let mut candidate = vault
            .capture_ui(generation, budget.prepare().unwrap())
            .finish()
            .unwrap();
        vault
            .bind_native_source_command(&mut Some(vault.admit_ui(&mut candidate).unwrap()))
            .unwrap()
    };
    let prep = |generation, rng: &mut ChaCha20Rng| {
        let mut credit = Some(budget.prepare().unwrap());
        let mut command = Some(command_at(generation));
        let capture = sources
            .capture_founder_local_departure(&mut command, &row, &mut credit)
            .unwrap();
        assert!(credit.is_none() && command.is_none());
        Some(capture.finish(rng).unwrap())
    };
    let mut obsolete = prep(7, &mut rng);
    generation.store(8, Ordering::SeqCst);
    locked.store(true, Ordering::SeqCst);
    assert!(sources.admit_local_departure(&mut obsolete).is_err());
    generation.store(9, Ordering::SeqCst);
    authorized.store(9, Ordering::SeqCst);
    locked.store(false, Ordering::SeqCst);
    assert!(sources.admit_local_departure(&mut obsolete).is_err());
    assert!(obsolete.is_some());
    drop(obsolete);

    let mut prepared = prep(9, &mut rng);
    assert!(!shared.exists());
    assert_eq!(std::fs::read(&parent).unwrap(), previous);
    assert!(row.original.source_close.is_open());

    // A real captured member preparation is still in the original source's
    // counted work. The first retirement pass may not publish any Leave data.
    let member = sources.capture_member(
        &row,
        command_at(9),
        sources.policy.prepare_member().unwrap(),
    );
    let mut retirement = sources.admit_local_departure(&mut prepared).unwrap();
    row.close_original_cached();
    assert!(retirement.try_finish().unwrap().is_none());
    assert!(prepared.is_none());
    assert!(!shared.exists());
    assert_eq!(std::fs::read(&parent).unwrap(), previous);
    drop(member);
    let receipt = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(receipt) = retirement.try_finish().unwrap() {
                break receipt;
            }
            catcoms_rt::SystemClock
                .sleep(Duration::from_millis(10))
                .await;
        }
    })
    .await
    .unwrap();
    assert_eq!(receipt.row_data(), row.id_data());
    assert!(prepared.is_none());
    assert!(!shared.exists());
    assert_ne!(std::fs::read(&parent).unwrap(), previous);
    assert_eq!(
        std::fs::read(
            directory
                .path()
                .join("chat-critical-namespaces.leave-parent.v1")
        )
        .unwrap(),
        previous,
    );
    drop((retirement, sources, vault));
    assert!(matches!(
        NativeTextJoinedStorage::open_for_native_startup(
            directory.path(),
            SECRET,
            &mut rng,
            current_policy(),
        ),
        Err(AppError::ChatV2LocalDeparture)
    ));
    assert!(NativeTextJoinedStorage::open_departed_archive(
        directory.path(),
        b"wrong secret",
        current_policy(),
    )
    .is_err());
    let archive =
        NativeTextJoinedStorage::open_departed_archive(directory.path(), SECRET, current_policy())
            .unwrap();
    assert!(archive.can_audit());
    let (cancel, observed) = tokio::sync::watch::channel(false);
    let caller = catcoms_rt::RequestCancellation::new(observed, None);
    let wal = directory
        .path()
        .join("chat-v2-received-history/history.wal");
    let debt = b"interrupted write";
    std::fs::write(&wal, debt).unwrap();
    assert!(archive
        .read_founder_history(None, None, 8, &caller)
        .is_err());
    assert_eq!(std::fs::read(&wal).unwrap(), debt);
    std::fs::remove_file(wal).unwrap();
    let page = archive
        .read_founder_history(None, None, 8, &caller)
        .unwrap();
    page.with_records(|rows, next| {
        assert!(rows.unwrap().is_empty());
        assert!(next.is_none());
    })
    .unwrap();
    cancel.send_replace(true);
    assert!(page
        .with_records(|_, _| panic!("revoked archive page escaped"))
        .is_err());
    let (_still_authorized, viewer) = tokio::sync::watch::channel(false);
    let caller = catcoms_rt::RequestCancellation::new(viewer, None);
    let page = archive
        .read_founder_history(None, None, 8, &caller)
        .unwrap();
    drop(archive);
    assert!(page
        .with_records(|_, _| panic!("page outlived the original archive"))
        .is_err());

    // An authenticated archived vault still needs its existing directory.
    // The viewer cannot repair a stopped or incomplete vault.
    drop(page);
    let servers = directory.path().join("servers");
    let absent = directory.path().join("servers.original");
    std::fs::rename(&servers, &absent).unwrap();
    assert!(NativeTextJoinedStorage::open_departed_archive(
        directory.path(),
        SECRET,
        current_policy(),
    )
    .is_err());
    assert!(!servers.exists());
    assert!(absent.is_dir());
}

#[tokio::test]
async fn local_departure_refuses_a_closed_original_with_the_same_ui_session() {
    use super::super::tests::selected_joined;

    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_joined(directory.path());
    let sources = prepared_mesh_founder(&vault, &budget, 0xeb45);
    let start = || {
        sources
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
    };
    start().cover_founder_activation().unwrap();
    let row = start().select_stored_runtime().unwrap();
    let current = directory.path().join("chat-critical-namespaces.bin");
    let parent = std::fs::read(&current).unwrap();
    let capture = sources
        .capture_founder_local_departure(
            &mut Some(command(&vault, &budget)),
            &row,
            &mut Some(budget.prepare().unwrap()),
        )
        .unwrap();
    let mut prepared = Some(
        capture
            .finish(&mut ChaCha20Rng::seed_from_u64(0xeb46))
            .unwrap(),
    );
    row.close_original_cached();
    assert!(sources.admit_local_departure(&mut prepared).is_err());
    assert!(prepared.is_some());
    assert!(
        sources.scope.is_open(),
        "the original collection was not fenced"
    );
    assert_eq!(std::fs::read(&current).unwrap(), parent);
}

#[tokio::test]
async fn local_departure_refuses_a_nonnative_startup_profile_before_fencing() {
    use super::super::tests::selected_governed;

    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected_governed(directory.path());
    let sources = prepared_mesh_founder(&vault, &budget, 0xeb43);
    let start = || {
        sources
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
    };
    start().cover_founder_activation().unwrap();
    let row = start().select_stored_runtime().unwrap();
    let path = directory.path().join("chat-critical-namespaces.bin");
    let original = std::fs::read(&path).unwrap();
    let capture = sources
        .capture_founder_local_departure(
            &mut Some(command(&vault, &budget)),
            &row,
            &mut Some(budget.prepare().unwrap()),
        )
        .unwrap();
    assert!(capture
        .finish(&mut ChaCha20Rng::seed_from_u64(0xeb44))
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(row.original.source_close.is_open());
    assert!(row.same_original(&start().select_stored_runtime().unwrap()));
}

#[tokio::test]
async fn native_runtime_selection_close_fences_only_the_original_row_with_its_whole_runtime_borrowed(
) {
    let directory = tempfile::tempdir().unwrap();
    let (vault, budget) = selected(directory.path());
    let owner = prepared_mesh_founder(&vault, &budget, 0xeb01);
    owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .cover_founder_activation()
        .unwrap();
    let first = owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .select_stored_runtime()
        .unwrap();
    let second_on_original_vault = || {
        owner
            .prepare_creation(command(&vault, &budget), request(2, "Other"), inputs())
            .unwrap()
    };
    second_on_original_vault().prepare_device().unwrap();
    second_on_original_vault().prepare_network().unwrap();
    assert!(matches!(
        second_on_original_vault().cover_pending_network(),
        Err(crate::store::NativeTextCreationRefusal::FounderAlreadyExists)
    ));
    // Keep the independent runtime on a second supported vault. Matching
    // numeric row IDs must not couple the two native close owners.
    let other_directory = tempfile::tempdir().unwrap();
    let (other_vault, other_budget) = selected(other_directory.path());
    let other_owner = prepared_mesh_founder(&other_vault, &other_budget, 0xeb11);
    let next = || {
        other_owner
            .prepare_creation(
                command(&other_vault, &other_budget),
                request(1, "Original"),
                inputs(),
            )
            .unwrap()
    };
    next().cover_founder_activation().unwrap();
    let other = next().select_stored_runtime().unwrap();
    assert_eq!(first.id_data(), other.id_data());
    assert!(!first.same_original(&other));
    let old = owner
        .capture_member(
            &first,
            command(&vault, &budget),
            owner.policy.prepare_member().unwrap(),
        )
        .finish()
        .unwrap();
    let (_sender, receiver) = tokio::sync::watch::channel(false);
    let session = catcoms_rt::RequestCancellation::new(receiver, None);
    #[cfg(windows)]
    let before=crate::store::PreparedV2TextHost::<catcoms_net::MeshService,ChaCha20Rng>::native_member_sign_dispatches_for_test();
    {
        // This is the actual original book writer, while the whole first
        // runtime is already on loan. The cached fence must need neither.
        let _writer = owner.entries.lock().unwrap();
        first.close_original_cached();
        first.close_original_cached();
    }
    let body = catcoms_replication::chat::Body::Create {
        text: "other row still works".into(),
        reply_to: None,
    };
    let request = crate::store::V2MemberSignRequest {
        token: [0xeb; 32],
        channel: 7,
        body: &body,
        parents: &[],
        dependencies: &[],
    };
    assert_eq!(
        old.prepare_member_save(request, &session),
        Err(crate::store::V2MemberSaveRefusal::Unavailable)
    );
    let current = other_owner
        .capture_member(
            &other,
            command(&other_vault, &other_budget),
            other_owner.policy.prepare_member().unwrap(),
        )
        .finish()
        .unwrap();
    assert_eq!(
        current.prepare_member_save(
            crate::store::V2MemberSignRequest {
                token: [0xeb; 32],
                channel: 7,
                body: &body,
                parents: &[],
                dependencies: &[]
            },
            &session
        ),
        Ok(crate::store::V2MemberSaveOutcome::Ready)
    );
    #[cfg(windows)]
    assert_eq!(crate::store::PreparedV2TextHost::<catcoms_net::MeshService,ChaCha20Rng>::native_member_sign_dispatches_for_test(),before+1);
    assert!(matches!(
        owner
            .capture_member(
                &first,
                command(&vault, &budget),
                owner.policy.prepare_member().unwrap()
            )
            .finish(),
        Err(crate::store::V2MemberSaveRefusal::Unavailable)
    ));
}

#[tokio::test]
async fn native_runtime_selection_same_numeric_row_in_another_vault_is_foreign() {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let (first, first_budget) = selected(first_dir.path());
    let (second, second_budget) = selected(second_dir.path());
    let first_owner = prepared_mesh_founder(&first, &first_budget, 0xef03);
    let second_owner = prepared_mesh_founder(&second, &second_budget, 0xef04);
    let mut rows = Vec::new();
    for (owner, vault, budget) in [
        (&first_owner, &first, &first_budget),
        (&second_owner, &second, &second_budget),
    ] {
        owner
            .prepare_creation(command(vault, budget), request(1, "Original"), inputs())
            .unwrap()
            .cover_founder_activation()
            .unwrap();
        rows.push(
            owner
                .prepare_creation(command(vault, budget), request(1, "Original"), inputs())
                .unwrap()
                .select_stored_runtime()
                .unwrap(),
        );
    }
    assert_eq!(rows[0].id_data(), rows[1].id_data());
    assert!(!rows[0].same_original(&rows[1]));
}
