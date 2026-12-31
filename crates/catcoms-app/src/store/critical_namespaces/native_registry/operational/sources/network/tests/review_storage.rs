//! Actual whole warm founder and native review-catalog selection.
use super::*;
use crate::store::critical_namespaces::{
    governance_layout::GOVERNANCE_SEED,
    native_registry::preparation::tests::{current_policy, SECRET},
    Slot,
};
use crate::store::persistence::governance_layout::joined::review_hold::{
    with_warm_review_hook, WarmReviewCut, MARKER_NAME,
};
use crate::store::{NativeTextJoinedStorage, NativeTextSourceRetirementStatus};
use rand_core::SeedableRng;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

fn command_at(
    vault: &NativeTextVault,
    budget: &crate::store::NativeUiInvocationBudget,
    generation: u64,
) -> NativeTextSourceCommand {
    let mut candidate = vault
        .capture_ui(generation, budget.prepare().unwrap())
        .finish()
        .unwrap();
    let mut capture = Some(vault.admit_ui(&mut candidate).unwrap());
    vault.bind_native_source_command(&mut capture).unwrap()
}

#[tokio::test]
async fn warm_founder_review_selects_both_catalogs_with_same_source_across_lock_and_pressure() {
    use super::super::super::tests::selected_with_ui;
    let dir = tempfile::tempdir().unwrap();
    let generation = Arc::new(AtomicU64::new(7));
    let authorized = Arc::new(AtomicU64::new(7));
    let locked = Arc::new(AtomicBool::new(false));
    let (vault, budget) = selected_with_ui(
        dir.path(),
        true,
        (generation.clone(), authorized.clone(), locked.clone()),
    );
    let owner = prepared_mesh_founder(&vault, &budget, 0x15f3);
    let capture = |generation| {
        owner
            .prepare_creation(
                command_at(&vault, &budget, generation),
                request(1, "Original"),
                inputs(),
            )
            .unwrap()
    };
    capture(7).cover_founder_activation().unwrap();
    let current = dir.path().join(Slot::Current.name());
    let hold = dir.path().join(MARKER_NAME);
    let decision = dir
        .path()
        .join("chat-critical-namespaces.review-decision.marker");
    let claim = dir.path().join(GOVERNANCE_SEED);
    let stage = dir.path().join(Slot::Stage.name());
    let hold_scratch = dir
        .path()
        .join("chat-critical-namespaces.review-hold.claim");
    let decision_scratch = dir
        .path()
        .join("chat-critical-namespaces.review-decision.claim");
    let before = std::fs::read(&current).unwrap();
    assert!(matches!(
        capture(7).select_stored_review_runtime(),
        Err(NativeTextCreationRefusal::Storage)
    ));
    assert_eq!(std::fs::read(&current).unwrap(), before);
    assert!(!hold.exists() && !decision.exists() && !claim.exists() && !stage.exists());
    let (pool, activation, peer, phase0_peer, port) = {
        let job = capture(7);
        let body = job.loan.body.as_ref().unwrap();
        let network = body.network.as_ref().unwrap();
        let store = body
            .work
            .current_for_governed_add_test()
            .checked_store()
            .unwrap();
        (
            store
                .governance_layout_policy
                .as_ref()
                .unwrap()
                .current
                .archive
                .pending
                .pool
                .clone(),
            network.activation.as_ref().unwrap().clone(),
            network.actual_peer.clone().unwrap(),
            network.public.as_ref().unwrap().phase0_peer_data(),
            network.port,
        )
    };
    let calls = TRANSPORT_CALLS.with(|calls| calls.get());
    let pressure = Rc::new(RefCell::new(None));
    let exhaust = || {
        let held = pressure.clone();
        let pool = pool.clone();
        move || {
            let remaining = pool.capacity() - pool.charged_for_test();
            *held.borrow_mut() = Some(pool.try_reserve(remaining).unwrap());
            assert_eq!(pool.capacity(), pool.charged_for_test());
            Ok(())
        }
    };
    let funded = capture(7);
    exhaust()().unwrap();
    assert_eq!(
        funded.cover_founder_review_storage(),
        Err(NativeTextCreationRefusal::Busy)
    );
    drop(pressure.borrow_mut().take());
    assert_eq!(std::fs::read(&current).unwrap(), before);
    assert!([
        &hold,
        &decision,
        &claim,
        &stage,
        &hold_scratch,
        &decision_scratch
    ]
    .iter()
    .all(|path| !path.exists()));

    let foreign_marker = b"invalid review marker";
    std::fs::write(&hold, foreign_marker).unwrap();
    assert_eq!(
        capture(7).cover_founder_review_storage(),
        Err(NativeTextCreationRefusal::Storage)
    );
    assert_eq!(std::fs::read(&hold).unwrap().as_slice(), foreign_marker);
    assert_eq!(std::fs::read(&current).unwrap(), before);
    assert!([&claim, &stage, &hold_scratch, &decision_scratch]
        .iter()
        .all(|path| !path.exists()));
    std::fs::remove_file(&hold).unwrap();

    let (before_write, reached) = with_warm_review_hook(
        ReviewDeclarationKind::Hold,
        WarmReviewCut::Preflight,
        exhaust(),
        || capture(7).cover_founder_review_storage(),
    );
    assert!(reached);
    assert_eq!(before_write, Err(NativeTextCreationRefusal::Busy));
    drop(pressure.borrow_mut().take());
    assert_eq!(std::fs::read(&current).unwrap(), before);
    assert!(!hold.exists() && !claim.exists() && !stage.exists());

    let (requested, next_generation) = (locked.clone(), generation.clone());
    let hold_cost = exhaust();
    let (revoked, reached) = with_warm_review_hook(
        ReviewDeclarationKind::Hold,
        WarmReviewCut::Stage,
        move || {
            hold_cost()?;
            requested.store(true, Ordering::SeqCst);
            next_generation.store(8, Ordering::SeqCst);
            Ok(())
        },
        || capture(7).cover_founder_review_storage(),
    );
    assert!(reached);
    assert_eq!(revoked, Err(NativeTextCreationRefusal::Unavailable));
    drop(pressure.borrow_mut().take());
    let id10 = std::fs::read(&current).unwrap();
    let original_hold = std::fs::read(&hold).unwrap();
    assert_ne!(id10, before);
    assert!(!decision.exists() && !claim.exists() && !stage.exists());
    let old = vault.begin_ui_retirement(7).unwrap();
    drop(old);
    authorized.store(8, Ordering::SeqCst);
    locked.store(false, Ordering::SeqCst);
    assert!(matches!(
        capture(8).select_stored_review_runtime(),
        Err(NativeTextCreationRefusal::Storage)
    ));

    let (result, reached) = with_warm_review_hook(
        ReviewDeclarationKind::Decision,
        WarmReviewCut::Stage,
        exhaust(),
        || capture(8).cover_founder_review_storage(),
    );
    assert!(reached);
    assert_eq!(result, Ok(NativeTextCreationProgress::FounderStored));
    drop(pressure.borrow_mut().take());
    let id11 = std::fs::read(&current).unwrap();
    assert_ne!(id11, id10);
    assert_eq!(std::fs::read(&hold).unwrap(), original_hold);
    assert!(decision.is_file() && !claim.exists() && !stage.exists());
    // Make a valid older selection and a byte-identical fresh inode visible
    // in turn, with all selected review markers still in place. Warm retry
    // and row publication both require the actual renamed Stage owner.
    let parked = dir.path().join("test-original-review-current");
    std::fs::rename(&current, &parked).unwrap();
    for substitute in [&id10, &id11] {
        std::fs::write(&current, substitute).unwrap();
        assert_eq!(
            capture(8).cover_founder_review_storage(),
            Err(NativeTextCreationRefusal::Storage)
        );
        assert!(matches!(
            capture(8).select_stored_review_runtime(),
            Err(NativeTextCreationRefusal::Storage)
        ));
        assert_eq!(&std::fs::read(&current).unwrap(), substitute);
        std::fs::remove_file(&current).unwrap();
    }
    std::fs::rename(&parked, &current).unwrap();
    capture(8).cover_founder_review_storage().unwrap();
    {
        let job = capture(8);
        let body = job.loan.body.as_ref().unwrap();
        let network = body.network.as_ref().unwrap();
        let store = body
            .work
            .current_for_governed_add_test()
            .checked_store()
            .unwrap();
        assert!(store.has_mounted_review_hold().unwrap());
        assert!(store.has_mounted_review_decision().unwrap());
        assert!(Arc::ptr_eq(
            network.activation.as_ref().unwrap(),
            &activation
        ));
        assert_eq!(network.actual_peer.as_ref().unwrap(), &peer);
        assert_eq!(network.port, port);
        assert_eq!(TRANSPORT_CALLS.with(|calls| calls.get()), calls);
    }
    assert_eq!(std::fs::read(&current).unwrap(), id11);
    let row = capture(8).select_stored_review_runtime().unwrap();
    assert!(row.same_original(&capture(8).select_stored_review_runtime().unwrap()));
    let (_live, signal) = tokio::sync::watch::channel(false);
    let saved = owner
        .capture_member(
            &row,
            command_at(&vault, &budget, 8),
            owner.policy.prepare_member().unwrap(),
        )
        .finish()
        .unwrap()
        .save_invite(
            [0x63; 32],
            60_000,
            &catcoms_rt::RequestCancellation::new(signal, None),
        )
        .unwrap();
    let invite =
        crate::store::NativeTextInvitePacketData::decode(saved.packet_bytes_data()).unwrap();
    assert_eq!(invite.connected_peer_data(), phase0_peer);
}

#[tokio::test]
async fn warm_founder_review_uncertain_decision_requires_cold_recovery_of_the_exact_current() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, budget) = super::super::super::tests::selected_joined(dir.path());
    let owner = prepared_mesh_founder(&vault, &budget, 0x15f5);
    let capture = || {
        owner
            .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
            .unwrap()
    };
    capture().cover_founder_activation().unwrap();
    let current = dir.path().join(Slot::Current.name());
    let claim = dir.path().join(GOVERNANCE_SEED);
    let stage = dir.path().join(Slot::Stage.name());
    let net = dir.path().join("servers").join("1.native-net-v1");
    let exact_net = std::fs::read(&net).unwrap();
    let (interrupted, reached) = with_warm_review_hook(
        ReviewDeclarationKind::Decision,
        WarmReviewCut::Selected,
        || {
            Err(AppError::Io(
                "injected founder-review interruption after Current".into(),
            ))
        },
        || capture().cover_founder_review_storage(),
    );
    assert!(reached);
    assert_eq!(
        interrupted,
        Err(NativeTextCreationRefusal::ReviewCatalogReopen)
    );
    assert!(claim.is_file() && !stage.exists());
    let exact = std::fs::read(&current).unwrap();
    assert_eq!(
        capture().cover_founder_review_storage(),
        Err(NativeTextCreationRefusal::ReviewCatalogReopen)
    );
    assert_eq!(
        capture().prepare_device(),
        Err(NativeTextCreationRefusal::ReviewCatalogReopen)
    );
    assert!(matches!(
        capture().select_stored_runtime(),
        Err(NativeTextCreationRefusal::ReviewCatalogReopen)
    ));
    assert_eq!(std::fs::read(&current).unwrap(), exact);
    assert_eq!(std::fs::read(&net).unwrap(), exact_net);
    let mut retirement = owner.prepare_retirement().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while retirement.try_retire().unwrap() == NativeTextSourceRetirementStatus::Pending {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop((retirement, owner, vault));
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x15f6);
    let cold = NativeTextJoinedStorage::open_for_native_startup(
        dir.path(),
        SECRET,
        &mut rng,
        current_policy(),
    )
    .unwrap();
    assert_eq!(cold.row_count_data().unwrap(), 1);
    assert!(!cold
        .select_review_storage_before_founder_startup(&mut rng)
        .unwrap());
    assert!(!claim.exists() && !stage.exists());
    assert_eq!(std::fs::read(&current).unwrap(), exact);
    assert_eq!(std::fs::read(&net).unwrap(), exact_net);
}

/// Destroy the original device, transport and vault, as closing the app does.
async fn close_original(
    vault: NativeTextVault,
    owner: NativeTextSources<catcoms_net::MeshService, rand_chacha::ChaCha20Rng>,
) {
    let mut retirement = owner.prepare_retirement().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while retirement.try_retire().unwrap() == NativeTextSourceRetirementStatus::Pending {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop((retirement, owner, vault));
}

#[tokio::test]
async fn interrupted_founder_is_named_only_beside_bytes_its_creation_could_leave() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, budget) = super::super::super::tests::selected_joined(dir.path());
    let owner = prepared_mesh_pending(&vault, &budget, 0x15f7);
    close_original(vault, owner).await;
    let index = selected_index(dir.path());
    let net = dir.path().join("servers").join("1.native-net-v1");
    let pending = std::fs::read(&index).unwrap();
    let frame = std::fs::read(&net).unwrap();
    // The same calls, in the same order, as an ordinary desktop unlock.
    let cold_refusal = || {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x15f9);
        let storage = NativeTextJoinedStorage::open_for_native_startup(
            dir.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .unwrap();
        assert_eq!(storage.row_count_data().unwrap(), 1);
        assert!(!storage
            .select_review_storage_before_founder_startup(&mut rng)
            .unwrap());
        assert!(storage
            .recovered_join_registration_data()
            .unwrap()
            .is_none());
        match storage.prepare_recovered_founder() {
            Ok(_) => panic!("a lost signing device cannot be recovered"),
            Err((_original, error)) => error,
        }
    };
    // The refusal is repeatable, because the first start changed nothing.
    for _ in 0..2 {
        assert!(matches!(
            cold_refusal(),
            AppError::ChatV2FounderCreationInterrupted
        ));
        assert_eq!(std::fs::read(&index).unwrap(), pending);
        assert_eq!(std::fs::read(&net).unwrap(), frame);
    }

    let mut changed = frame.clone();
    *changed.last_mut().unwrap() ^= 1;
    let mut longer = frame.clone();
    longer.push(0);
    for (case, saved, interrupted) in [
        ("absent", None, true),
        ("zero length", Some(Vec::new()), true),
        (
            "exact prefix",
            Some(frame[..frame.len() / 2].to_vec()),
            true,
        ),
        ("changed byte", Some(changed), false),
        ("extra byte", Some(longer), false),
        ("unrelated", Some(b"another program's file".to_vec()), false),
    ] {
        match &saved {
            Some(bytes) => std::fs::write(&net, bytes).unwrap(),
            None => std::fs::remove_file(&net).unwrap(),
        }
        assert_eq!(
            matches!(cold_refusal(), AppError::ChatV2FounderCreationInterrupted),
            interrupted,
            "{case}"
        );
        assert_eq!(std::fs::read(&net).ok(), saved, "{case}");
        assert_eq!(std::fs::read(&index).unwrap(), pending, "{case}");
    }
}

/// Open below `NativeTextJoinedStorage`, whose own review check refuses some
/// of these vaults before the diagnosis could run.
fn cold_registry(
    path: &std::path::Path,
) -> crate::store::critical_namespaces::native_registry::operational::upgrade_source::owning::Store
{
    use crate::store::critical_namespaces::native_registry::{
        lifecycle::preparation::{Policy, PREPARATION_FEE},
        operational::upgrade_source::owning::Store,
    };
    let policy = Policy::new(
        crate::store::CriticalCatalogReadPool::new(PREPARATION_FEE).unwrap(),
        Policy::required_persistent_capacity(),
    )
    .unwrap();
    Store::open_native_startup(
        path,
        SECRET,
        &mut rand_chacha::ChaCha20Rng::seed_from_u64(0x15fa),
        current_policy(),
        policy,
        None,
    )
    .unwrap()
}

#[tokio::test]
async fn interrupted_founder_diagnosis_excludes_other_rows_and_an_older_index_beside_review() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, _) = super::super::super::tests::selected_joined(dir.path());
    drop(vault);
    assert!(
        !cold_registry(dir.path()).has_interrupted_founder().unwrap(),
        "an empty registry has no unfinished creation"
    );

    let dir = tempfile::tempdir().unwrap();
    let (vault, budget) = super::super::super::tests::selected_joined(dir.path());
    let owner = prepared_mesh_founder(&vault, &budget, 0x15fb);
    let index = selected_index(dir.path());
    let pending = std::fs::read(&index).unwrap();
    owner
        .prepare_creation(command(&vault, &budget), request(1, "Original"), inputs())
        .unwrap()
        .cover_founder_activation()
        .unwrap();
    close_original(vault, owner).await;
    let active = std::fs::read(&index).unwrap();
    assert_ne!(active, pending);
    assert!(
        !cold_registry(dir.path()).has_interrupted_founder().unwrap(),
        "an activated founder keeps its ordinary recovery"
    );

    // These are the exact files of a creation that saved its whole source and
    // stopped before activation. Nothing may activate the row on a guess.
    std::fs::write(&index, &pending).unwrap();
    assert!(cold_registry(dir.path()).has_interrupted_founder().unwrap());
    assert_eq!(std::fs::read(&index).unwrap(), pending);

    // Declare both review namespaces, which only an active founder can have.
    std::fs::write(&index, &active).unwrap();
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(0x15fc);
    for changed in [true, true, false] {
        let storage = NativeTextJoinedStorage::open_for_native_startup(
            dir.path(),
            SECRET,
            &mut rng,
            current_policy(),
        )
        .unwrap();
        assert_eq!(
            storage
                .select_review_storage_before_founder_startup(&mut rng)
                .unwrap(),
            changed
        );
    }
    // The older index is authentic but proves a rollback, not a stopped
    // creation. The diagnosis must refuse it even without the opener's check.
    std::fs::write(&index, &pending).unwrap();
    assert!(!cold_registry(dir.path()).has_interrupted_founder().unwrap());
    assert!(NativeTextJoinedStorage::open_for_native_startup(
        dir.path(),
        SECRET,
        &mut rng,
        current_policy(),
    )
    .is_err());
    assert_eq!(std::fs::read(&index).unwrap(), pending);
}
