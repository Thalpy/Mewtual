//! Actual fresh native1→2→3→4/ID8→ID13-v2 physical ownership. Signed action
//! DATA below exercises storage, not a fabricated native membership grant.
use super::*;
use crate::store::critical_namespaces::indexed_shared_history_namespace::{
    bootstrap::AuthenticatedArchiveSeed, IndexedArchiveFormat,
};
use crate::store::persistence::{
    governance_layout::joined::{
        indexed_history_declaration::{interrupt_after_indexed_claim_for_test, CLAIM_STAGE_NAME},
        shared_history::{DIRECTORY_NAME, INDEXED_MARKER_NAME},
    },
    v2_member_outbox::member_outbox_key,
    v2_shared_history::{PreparedSharedHistoryRecord, SharedHistoryScope, INDEXED_HEAD_NAME},
};
use catcoms_replication::chat::{
    owner_facts::OwnerFactId, owner_header::OwnerTenureId, ActionId, ActionSpec, BasisId, Body,
    GrantId, Realm, SignedAction,
};

mod predecessor;

fn base(path: &Path, rng: &mut ChaCha20Rng) -> NativeTextJoinedVaultUpgrade {
    let mut plan = original(path, rng).prepare_governance().unwrap();
    plan.retry(rng).unwrap();
    let mut next = plan.prepare_joined_vault().unwrap();
    next.retry_with_shared_history(rng).unwrap();
    next
}
fn open(path: &Path) -> Result<NativeTextJoinedStorage, AppError> {
    NativeTextJoinedStorage::open_for_ranges_native_startup(
        path,
        SECRET,
        &mut NeverRng,
        current_policy(),
    )
}

fn open_review(path: &Path) -> Result<NativeTextJoinedStorage, AppError> {
    NativeTextJoinedStorage::open_for_ranges_review_native_startup(
        path,
        SECRET,
        &mut NeverRng,
        current_policy(),
    )
}
fn scope(store: &crate::store::ServerStore) -> SharedHistoryScope {
    SharedHistoryScope {
        vault: store.chat_vault_domain().unwrap(),
        group: [0x74; 16],
        profile: OwnerFactId::from_bytes([0x75; 32]),
        tenure: OwnerTenureId::from_bytes([0x76; 32]),
        creation: [0x77; 32],
        channel: 19,
    }
}
fn signed(nonce: u8, body: Body) -> SignedAction {
    let parent = match &body {
        Body::Create { reply_to, .. } => *reply_to,
        _ => body.create(),
    };
    SignedAction::sign(
        &catcoms_crypto::DeviceKeypair::from_seed(&[0x78; 32]),
        ActionSpec {
            realm: Realm::new(&[0x74; 16], 19).unwrap(),
            basis: BasisId::from_bytes([0x79; 32]),
            grant: GrantId::from_bytes([0x7a; 32]),
            nonce: [nonce; 16],
            presented_ms: u64::from(nonce),
            parents: parent.into_iter().collect(),
            body,
        },
    )
    .unwrap()
}
fn save(store: &crate::store::ServerStore, action: &SignedAction, rng: &mut ChaCha20Rng) {
    let scope = scope(store);
    let key = member_outbox_key(store).unwrap();
    let record = PreparedSharedHistoryRecord::prepare(
        &scope,
        &key,
        OwnerFactId::from_bytes([0x7b; 32]),
        action,
        &action.encode(),
        rng,
    )
    .unwrap();
    store
        .save_shared_history_record(
            scope,
            action.id(),
            record.manifest.id(),
            &record.encode_bundle().unwrap(),
            rng,
        )
        .unwrap();
}

#[cfg(test)]
#[test]
fn ranges_review_keeps_one_owner_and_rejects_a_plain_range_retry() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe581);
    let mut upgrade = base(path, &mut rng);
    interrupt_after_indexed_claim_for_test();
    assert!(upgrade.retry_with_ranges_review_archive(&mut rng).is_err());
    let mut upgrade = match upgrade.into_vault() {
        Err(original) => original,
        Ok(_) => panic!("an interrupted archive claim cannot publish a vault"),
    };
    assert!(upgrade.retry_with_indexed_ranges(&mut NeverRng).is_err());
    assert!(upgrade.retry_with_shared_history(&mut NeverRng).is_err());
    upgrade
        .retry_with_ranges_review_archive(&mut NeverRng)
        .unwrap();
    let snapshot = || {
        [
            path.join(crate::store::critical_namespaces::Slot::Current.name()),
            path.join(INDEXED_MARKER_NAME),
            path.join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME),
        ]
        .map(|path| {
            let file = std::fs::File::open(&path).unwrap();
            let identity = catcoms_storage::kept::session_id(&file).unwrap();
            (identity, std::fs::read(path).unwrap())
        })
    };
    let selected = snapshot();
    upgrade
        .retry_with_ranges_review_archive(&mut NeverRng)
        .unwrap();
    assert!(upgrade.retry_with_indexed_ranges(&mut NeverRng).is_err());
    assert!(snapshot() == selected);

    let owner = upgrade.into_vault().ok().unwrap();
    let reopen = |rng: &mut ChaCha20Rng| {
        NativeTextJoinedStorage::open_for_ranges_review_native_startup(
            path,
            SECRET,
            rng,
            current_policy(),
        )
    };
    assert!(
        reopen(&mut rng).is_err(),
        "handoff kept the exclusive vault lease"
    );
    drop(owner);
    let opened = reopen(&mut rng).unwrap();
    assert!(opened.recovered_join_registration_data().unwrap().is_none());
    assert!(opened.actual_store_for_test().unwrap().uses_ranges_review());
    assert!(snapshot() == selected);
}

#[cfg(test)]
#[test]
fn ranges_review_cold_recovers_only_a_covered_indexed_claim() {
    use crate::store::critical_namespaces::{governance_layout::GOVERNANCE_SEED, Slot};
    use crate::store::persistence::governance_layout::joined::{
        indexed_history_declaration::set_indexed_final_selection_cut_for_test,
        shared_history::CLAIM_STAGE_NAME as SHARED_CLAIM,
    };

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe582);
    let mut upgrade = base(path, &mut rng);
    let current = path.join(Slot::Current.name());
    let old_catalog = std::fs::read(&current).unwrap();
    let claim = path.join(GOVERNANCE_SEED);
    interrupt_after_indexed_claim_for_test();
    assert!(upgrade.retry_with_ranges_review_archive(&mut rng).is_err());
    drop(upgrade);
    let covered = std::fs::read(&claim).unwrap();

    let mut corrupted = covered.clone();
    *corrupted.last_mut().unwrap() ^= 1;
    std::fs::write(&claim, &corrupted).unwrap();
    assert!(open_review(path).is_err());
    assert_eq!(std::fs::read(&claim).unwrap(), corrupted);
    assert_eq!(std::fs::read(&current).unwrap(), old_catalog);
    std::fs::write(&claim, &covered).unwrap();

    let competing = path.join("chat-critical-namespaces.review-receiver.claim");
    std::fs::write(&competing, b"competing review claim").unwrap();
    assert!(open_review(path).is_err());
    assert_eq!(
        std::fs::read(&competing).unwrap(),
        b"competing review claim"
    );
    assert_eq!(std::fs::read(&claim).unwrap(), covered);
    assert_eq!(std::fs::read(&current).unwrap(), old_catalog);
    std::fs::remove_file(competing).unwrap();

    let late = path.join(SHARED_CLAIM);
    let inject = late.clone();
    set_indexed_final_selection_cut_for_test(Box::new(move || {
        std::fs::write(inject, b"late shared-history claim").unwrap();
    }));
    assert!(open_review(path).is_err());
    assert_eq!(std::fs::read(&late).unwrap(), b"late shared-history claim");
    assert_eq!(std::fs::read(&claim).unwrap(), covered);
    assert_eq!(std::fs::read(&current).unwrap(), old_catalog);
    std::fs::remove_file(late).unwrap();

    let selected = open_review(path).unwrap();
    assert!(selected
        .recovered_join_registration_data()
        .unwrap()
        .is_none());
    let store = selected.actual_store_for_test().unwrap();
    assert!(store.uses_ranges_review());
    store
        .require_mounted_indexed_history_format(IndexedArchiveFormat::RangesV2)
        .unwrap();
    assert!(claim.try_exists().is_ok_and(|exists| !exists));
    assert_ne!(std::fs::read(&current).unwrap(), old_catalog);
}

#[test]
fn ranges_rejoin_stage_holds_its_current_stage_and_archive_head() {
    use crate::store::critical_namespaces::{rejoin_namespace, Slot};

    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe584);
    let mut upgrade = base(temp.path(), &mut rng);
    upgrade.retry_with_ranges_review_archive(&mut rng).unwrap();
    drop(upgrade.into_vault().ok().unwrap());
    let vault = open_review(temp.path()).unwrap();
    let store = vault.actual_store_for_test().unwrap();
    assert!(store.capture_range_rejoin_stage().unwrap().is_none());

    let current = temp.path().join(Slot::Current.name());
    let original = std::fs::read(&current).unwrap();
    let stage = temp.path().join("chat-critical-namespaces.rejoin.stage");
    let key = zeroize::Zeroizing::new(store.keys.db_key().unwrap());
    let successor = rejoin_namespace::prepare_framed_ranges_declaration(
        &key,
        &original,
        &store.chat_vault_domain().unwrap(),
        &mut rng,
    ).unwrap();

    std::fs::write(&stage, &successor[..successor.len() - 1]).unwrap();
    assert!(store.capture_range_rejoin_stage().is_err());
    assert_eq!(std::fs::read(&stage).unwrap(), &successor[..successor.len() - 1]);
    assert_eq!(std::fs::read(&current).unwrap(), original);
    std::fs::write(&stage, &successor).unwrap();
    let proof = store.capture_range_rejoin_stage().unwrap().unwrap();
    proof.require(store).unwrap();

    let archive_stage = temp.path().join(DIRECTORY_NAME).join("archive-indexed.stage");
    std::fs::write(&archive_stage, b"an unfinished archive write").unwrap();
    assert!(proof.require(store).is_err());
    assert!(store.capture_range_rejoin_stage().is_err());
    assert_eq!(std::fs::read(&archive_stage).unwrap(), b"an unfinished archive write");
    std::fs::remove_file(archive_stage).unwrap();

    let linked_predecessor = temp.path().join("chat-critical-namespaces.rejoin-review-parent.bin");
    std::fs::write(&linked_predecessor, b"competing review evidence").unwrap();
    assert!(proof.require(store).is_err());
    assert_eq!(std::fs::read(&linked_predecessor).unwrap(), b"competing review evidence");
    std::fs::remove_file(linked_predecessor).unwrap();

    let parked_stage = temp.path().join("parked-rejoin-stage");
    std::fs::rename(&stage, &parked_stage).unwrap();
    std::fs::write(&stage, &successor).unwrap();
    assert!(proof.require(store).is_err());
    std::fs::remove_file(&stage).unwrap();
    std::fs::rename(&parked_stage, &stage).unwrap();
    proof.require(store).unwrap();

    let head = temp.path().join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
    let original_head = std::fs::read(&head).unwrap();
    let parked_head = head.with_file_name("parked-range-head");
    std::fs::rename(&head, &parked_head).unwrap();
    std::fs::write(&head, &original_head).unwrap();
    assert!(proof.require(store).is_err());
    assert_eq!(std::fs::read(&current).unwrap(), original);
    assert_eq!(std::fs::read(&stage).unwrap(), successor.as_slice());
}

#[cfg(test)]
#[test]
fn ranges_history_physical_mounted_append_point_target_and_cold_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe580);
    let mut upgrade = base(temp.path(), &mut rng);
    upgrade.retry_with_indexed_ranges(&mut rng).unwrap();
    upgrade.retry_with_indexed_ranges(&mut NeverRng).unwrap();
    assert!(upgrade.retry_with_indexed_history(&mut NeverRng).is_err());
    assert!(upgrade
        .retry_with_ranges_review_archive(&mut NeverRng)
        .is_err());
    drop(upgrade.into_vault().ok().unwrap());
    let vault = open(temp.path()).unwrap();
    assert!(vault.recovered_join_registration_data().unwrap().is_none());
    let store = vault.actual_store_for_test().unwrap();
    store
        .require_mounted_indexed_history_format(IndexedArchiveFormat::RangesV2)
        .unwrap();
    let mut originals = Vec::new();
    for nonce in 1..=9 {
        let action = signed(
            nonce,
            Body::Create {
                text: format!("ranges mounted {nonce}"),
                reply_to: None,
            },
        );
        save(store, &action, &mut rng);
        originals.push(action);
    }
    let target = originals[0].id();
    for (nonce, body) in [
        (
            10,
            Body::Edit {
                create: target,
                text: "exact revision".into(),
            },
        ),
        (11, Body::Delete { create: target }),
    ] {
        let action = signed(nonce, body);
        save(store, &action, &mut rng);
        originals.push(action);
    }
    let scope = scope(store);
    let expected: Vec<ActionId> = originals
        .iter()
        .filter(|action| action.id() == target || action.spec().body.create() == Some(target))
        .map(SignedAction::id)
        .collect();
    let mut expected = expected;
    expected.sort_unstable();
    assert_eq!(
        store
            .shared_history_target_snapshot(scope, target)
            .unwrap()
            .actions,
        expected
    );
    for action in &originals {
        let saved = store
            .read_selected_shared_history_record(scope, action.id())
            .unwrap()
            .unwrap();
        assert_eq!(saved.original.original_bytes(), action.encode());
    }
    let head = temp.path().join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
    let selected = fs::read(&head).unwrap();
    let key = zeroize::Zeroizing::new(store.keys.db_key().unwrap());
    drop(vault);
    // A common ordinary duplicate keeps the very same selected Current and
    // archive, including different encryption of the same authenticated
    // plaintext. This is separate from the dedicated declaration claim path.
    let current = temp.path().join(Slot::Current.name());
    let catalog = fs::read(&current).unwrap();
    let generic_stage = temp.path().join(Slot::Stage.name());
    let plain = zeroize::Zeroizing::new(
        catcoms_crypto::unseal(&key, &crate::store::unframe(&catalog).unwrap()).unwrap(),
    );
    let duplicate_frame =
        crate::store::frame(&catcoms_crypto::seal(&key, &plain, &mut rng).unwrap());
    assert_ne!(duplicate_frame, catalog);
    fs::write(&generic_stage, &duplicate_frame).unwrap();
    let duplicate = open(temp.path()).unwrap();
    assert!(!generic_stage.exists());
    assert_eq!(fs::read(&current).unwrap(), catalog);
    assert_eq!(fs::read(&head).unwrap(), selected);
    drop(duplicate);
    assert!(NativeTextJoinedStorage::open_for_native_startup(
        temp.path(),
        SECRET,
        &mut NeverRng,
        current_policy()
    )
    .is_err());
    assert!(NativeTextJoinedStorage::open_for_indexed_native_startup(
        temp.path(),
        SECRET,
        &mut NeverRng,
        current_policy()
    )
    .is_err());
    assert_eq!(fs::read(&head).unwrap(), selected);
    let cold = open(temp.path()).unwrap();
    let store = cold.actual_store_for_test().unwrap();
    assert_eq!(
        store
            .shared_history_target_snapshot(scope, target)
            .unwrap()
            .actions,
        expected
    );
    for action in &originals {
        assert_eq!(
            store
                .read_selected_shared_history_record(scope, action.id())
                .unwrap()
                .unwrap()
                .original
                .original_bytes(),
            action.encode()
        );
    }
    assert_eq!(fs::read(&head).unwrap(), selected);
}

#[cfg(test)]
#[test]
fn ranges_history_physical_claim_and_partial_outputs_recover_exact_without_mode_downgrade() {
    for stage_cut in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0xe581 + u64::from(stage_cut));
        let mut upgrade = base(temp.path(), &mut rng);
        let pause = temp.path().join("chat-critical-namespaces.rejoin.stage");
        if stage_cut {
            let named = pause.clone();
            governance::set_stage_selection_hook_for_test(Box::new(move || {
                fs::write(named, b"exact ranges fixture pause").unwrap();
            }));
        } else {
            interrupt_after_indexed_claim_for_test();
        }
        assert!(upgrade.retry_with_indexed_ranges(&mut rng).is_err());
        let current = temp.path().join(Slot::Current.name());
        let before = fs::read(&current).unwrap();
        let claim = temp.path().join(governance::GOVERNANCE_SEED);
        let covered = fs::read(&claim).unwrap();
        assert!(upgrade.retry_with_indexed_history(&mut NeverRng).is_err());
        assert_eq!(fs::read(&claim).unwrap(), covered);
        let stage = temp.path().join(Slot::Stage.name());
        let marker = temp.path().join(INDEXED_MARKER_NAME);
        let head = temp.path().join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
        let expected = if stage_cut {
            let bytes = [
                fs::read(&stage).unwrap(),
                fs::read(&marker).unwrap(),
                fs::read(&head).unwrap(),
            ];
            fs::remove_file(&pause).unwrap();
            for (path, data) in [
                (&stage, &bytes[0]),
                (&marker, &bytes[1]),
                (&head, &bytes[2]),
            ] {
                fs::write(path, &data[..data.len() / 2]).unwrap();
            }
            Some(bytes)
        } else {
            None
        };
        drop(upgrade);
        if !stage_cut {
            let mut corrupt = covered.clone();
            let last = corrupt.len() - 1;
            corrupt[last] ^= 1;
            fs::write(&claim, &corrupt).unwrap();
            assert!(open(temp.path()).is_err());
            assert_eq!(fs::read(&claim).unwrap(), corrupt);
            assert_eq!(fs::read(&current).unwrap(), before);
            fs::write(&claim, &covered).unwrap();
        }
        for old in [false, true] {
            let refused = if old {
                NativeTextJoinedStorage::open_for_indexed_native_startup(
                    temp.path(),
                    SECRET,
                    &mut NeverRng,
                    current_policy(),
                )
            } else {
                NativeTextJoinedStorage::open_for_native_startup(
                    temp.path(),
                    SECRET,
                    &mut NeverRng,
                    current_policy(),
                )
            };
            assert!(refused.is_err());
            assert_eq!(fs::read(&current).unwrap(), before);
            assert_eq!(fs::read(&claim).unwrap(), covered);
        }
        // The indexed opener has enough authentic evidence to repair these
        // files. A different profile's private scratch still fences every
        // write, even though that profile hasn't selected a shared claim.
        let foreign = temp
            .path()
            .join("chat-critical-namespaces.review-receiver.linked-claim");
        fs::write(&foreign, b"foreign linked profile evidence").unwrap();
        let interrupted_outputs = [&stage, &marker, &head].map(|path| fs::read(path).ok());
        assert!(open(temp.path()).is_err());
        assert_eq!(fs::read(&current).unwrap(), before);
        assert_eq!(fs::read(&claim).unwrap(), covered);
        assert_eq!(
            fs::read(&foreign).unwrap(),
            b"foreign linked profile evidence"
        );
        for (path, expected) in [&stage, &marker, &head]
            .into_iter()
            .zip(interrupted_outputs)
        {
            assert_eq!(fs::read(path).ok(), expected);
        }
        fs::remove_file(&foreign).unwrap();
        let recovered = open(temp.path()).unwrap();
        recovered
            .actual_store_for_test()
            .unwrap()
            .require_mounted_indexed_history_format(IndexedArchiveFormat::RangesV2)
            .unwrap();
        assert_eq!(recovered.row_count_data().unwrap(), 0);
        if let Some(expected) = expected {
            assert_eq!(fs::read(&current).unwrap(), expected[0]);
            assert_eq!(fs::read(&marker).unwrap(), expected[1]);
            assert_eq!(fs::read(&head).unwrap(), expected[2]);
        }
        assert!(!claim.exists());
        assert!(!stage.exists());
        assert!(!temp.path().join(CLAIM_STAGE_NAME).exists());
    }
}

#[cfg(test)]
#[test]
fn ranges_history_physical_preclaim_torn_is_not_an_exposed_v2_and_corrupt_or_v1_stays_held() {
    for variant in 0..3 {
        let temp = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0xe584 + variant);
        let upgrade = base(temp.path(), &mut rng);
        drop(upgrade.into_vault().ok().unwrap());
        let vault = NativeTextJoinedStorage::open_for_native_startup(
            temp.path(),
            SECRET,
            &mut NeverRng,
            current_policy(),
        )
        .unwrap();
        let store = vault.actual_store_for_test().unwrap();
        let format = if variant == 2 {
            IndexedArchiveFormat::ActionV1
        } else {
            IndexedArchiveFormat::RangesV2
        };
        let prepared = store
            .prepare_empty_indexed_history_declaration_for(format, &mut rng)
            .unwrap();
        let mut bytes = prepared.prepared_seed_for_test().to_vec();
        if variant == 0 {
            bytes.truncate(8);
        }
        if variant == 1 {
            let last = bytes.len() - 1;
            bytes[last] ^= 1;
        }
        let key = store.keys.db_key().unwrap();
        if variant == 0 {
            assert!(!AuthenticatedArchiveSeed::is_incomplete_scratch(
                &key, &bytes
            ));
        }
        let scratch = temp.path().join(CLAIM_STAGE_NAME);
        fs::write(&scratch, &bytes).unwrap();
        let current = temp.path().join(Slot::Current.name());
        let before = fs::read(&current).unwrap();
        drop(prepared);
        drop(vault);
        assert!(open(temp.path()).is_err());
        assert_eq!(fs::read(&current).unwrap(), before);
        if variant == 0 {
            assert!(!scratch.exists());
            assert!(NativeTextJoinedStorage::open_for_native_startup(
                temp.path(),
                SECRET,
                &mut NeverRng,
                current_policy()
            )
            .is_ok());
        } else {
            assert_eq!(fs::read(&scratch).unwrap(), bytes);
        }
        assert!(!temp.path().join(INDEXED_MARKER_NAME).exists());
        assert!(!temp
            .path()
            .join(DIRECTORY_NAME)
            .join(INDEXED_HEAD_NAME)
            .exists());
    }
}

#[cfg(test)]
#[test]
fn ranges_history_physical_rejects_bare_id8_and_selected_v1_without_touching_either() {
    for v1 in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0xe588 + u64::from(v1));
        let mut upgrade = base(temp.path(), &mut rng);
        if v1 {
            upgrade.retry_with_indexed_history(&mut rng).unwrap();
        }
        drop(upgrade.into_vault().ok().unwrap());
        let current = temp.path().join(Slot::Current.name());
        let before = fs::read(&current).unwrap();
        // A complete duplicate belongs to the OLD grammar's ordinary
        // cleanup path. Wrong-profile opening must not enter that path.
        let duplicate = temp.path().join(Slot::Stage.name());
        fs::write(&duplicate, &before).unwrap();
        assert!(open(temp.path()).is_err());
        assert_eq!(fs::read(&current).unwrap(), before);
        assert_eq!(fs::read(&duplicate).unwrap(), before);
        fs::remove_file(&duplicate).unwrap();
        let old = if v1 {
            NativeTextJoinedStorage::open_for_indexed_native_startup(
                temp.path(),
                SECRET,
                &mut NeverRng,
                current_policy(),
            )
        } else {
            NativeTextJoinedStorage::open_for_native_startup(
                temp.path(),
                SECRET,
                &mut NeverRng,
                current_policy(),
            )
        };
        assert_eq!(old.unwrap().row_count_data().unwrap(), 0);
    }
}

#[cfg(test)]
#[test]
fn ranges_history_physical_final_same_inode_stage_change_preserves_original_and_claim() {
    use crate::store::persistence::governance_layout::joined::indexed_history_declaration::set_indexed_final_selection_cut_for_test;
    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe58a);
    let mut upgrade = base(temp.path(), &mut rng);
    let current = temp.path().join(Slot::Current.name());
    let before = fs::read(&current).unwrap();
    let stage = temp.path().join(Slot::Stage.name());
    let expected = Arc::new(std::sync::Mutex::new(None));
    let capture = expected.clone();
    let named = stage.clone();
    set_indexed_final_selection_cut_for_test(Box::new(move || {
        let original = fs::File::open(&named).unwrap();
        let id = catcoms_storage::kept::session_id(&original).unwrap();
        *capture.lock().unwrap() = Some(fs::read(&named).unwrap());
        fs::write(&named, b"late same-inode foreign Stage").unwrap();
        assert!(matches!(
            catcoms_storage::kept::session_at(&named, id),
            catcoms_storage::kept::SessionAt::Ours
        ));
    }));
    assert!(upgrade.retry_with_indexed_ranges(&mut rng).is_err());
    assert_eq!(fs::read(&current).unwrap(), before);
    assert_eq!(fs::read(&stage).unwrap(), b"late same-inode foreign Stage");
    let claim = temp.path().join(governance::GOVERNANCE_SEED);
    let covered = fs::read(&claim).unwrap();
    let candidate = expected.lock().unwrap().take().unwrap();
    fs::write(&stage, &candidate).unwrap();
    upgrade.retry_with_indexed_ranges(&mut NeverRng).unwrap();
    assert_eq!(fs::read(&current).unwrap(), candidate);
    assert!(!claim.exists());
    assert!(!covered.is_empty());
    drop(upgrade.into_vault().ok().unwrap());
    assert_eq!(open(temp.path()).unwrap().row_count_data().unwrap(), 0);
}

#[cfg(test)]
#[test]
fn ranges_history_physical_final_linked_scratch_preserves_original_and_claim() {
    use crate::store::persistence::governance_layout::joined::indexed_history_declaration::set_indexed_final_selection_cut_for_test;
    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe58b);
    let mut upgrade = base(temp.path(), &mut rng);
    let current = temp.path().join(Slot::Current.name());
    let before = fs::read(&current).unwrap();
    let stage = temp.path().join(Slot::Stage.name());
    let claim = temp.path().join(governance::GOVERNANCE_SEED);
    let competing = temp
        .path()
        .join("chat-critical-namespaces.review-receiver.linked-claim");
    let cut_paths = [stage.clone(), claim.clone(), competing.clone()];
    let expected = Arc::new(std::sync::Mutex::new(None));
    let captured = expected.clone();
    set_indexed_final_selection_cut_for_test(Box::new(move || {
        *captured.lock().unwrap() = Some([
            fs::read(&cut_paths[0]).unwrap(),
            fs::read(&cut_paths[1]).unwrap(),
        ]);
        fs::write(&cut_paths[2], b"late linked declaration scratch").unwrap();
    }));
    assert!(upgrade.retry_with_indexed_ranges(&mut rng).is_err());
    let [stage_bytes, claim_bytes] = expected.lock().unwrap().take().unwrap();
    assert_eq!(fs::read(&current).unwrap(), before);
    assert_eq!(fs::read(&stage).unwrap(), stage_bytes);
    assert_eq!(fs::read(&claim).unwrap(), claim_bytes);
    assert_eq!(
        fs::read(&competing).unwrap(),
        b"late linked declaration scratch"
    );
    fs::remove_file(competing).unwrap();
    upgrade.retry_with_indexed_ranges(&mut NeverRng).unwrap();
    assert_eq!(fs::read(&current).unwrap(), stage_bytes);
    assert!(!claim.exists());
    drop(upgrade.into_vault().ok().unwrap());
    assert_eq!(open(temp.path()).unwrap().row_count_data().unwrap(), 0);
}

#[cfg(test)]
#[test]
fn removed_admission_ranges_mounted_pages_are_narrow_paid_and_strict_across_revisions() {
    use crate::store::persistence::v2_shared_history::SharedHistoryRelayPageError;
    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe610);
    let mut upgrade = base(temp.path(), &mut rng);
    upgrade.retry_with_indexed_ranges(&mut rng).unwrap();
    drop(upgrade.into_vault().ok().unwrap());
    let vault = open(temp.path()).unwrap();
    let store = vault.actual_store_for_test().unwrap();
    let archive = scope(store);
    let admission = OwnerFactId::from_bytes([0x7b; 32]);
    let other = OwnerFactId::from_bytes([0x7c; 32]);
    let mut expected = Vec::new();
    for nonce in 1..=17 {
        let action = signed(
            nonce,
            Body::Create {
                text: format!("selected old Admission {nonce}"),
                reply_to: None,
            },
        );
        save(store, &action, &mut rng);
        expected.push(action.id());
    }
    // Storage-only DATA: the provider separately checks frozen delegation.
    // This other manifest must never be revealed by the requested bucket.
    let foreign = signed(
        18,
        Body::Create {
            text: "other Admission".into(),
            reply_to: None,
        },
    );
    let key = member_outbox_key(store).unwrap();
    let record = PreparedSharedHistoryRecord::prepare(
        &archive,
        &key,
        other,
        &foreign,
        &foreign.encode(),
        &mut rng,
    )
    .unwrap();
    store
        .save_shared_history_record(
            archive,
            foreign.id(),
            record.manifest.id(),
            &record.encode_bundle().unwrap(),
            &mut rng,
        )
        .unwrap();
    assert!(store.prepare_shared_history_relay(archive).unwrap());
    assert!(store.selected_shared_history_is_ranges().unwrap());
    expected.sort_unstable();
    let first = store
        .selected_removed_review_admission_page(archive, admission, None)
        .unwrap();
    assert_eq!(first.scanned_rows_data(), 8);
    let mut other_scope = archive;
    other_scope.channel += 1;
    assert!(matches!(
        store.selected_removed_review_admission_page(other_scope, admission, Some(&first)),
        Err(SharedHistoryRelayPageError::Stale)
    ));
    assert!(matches!(
        store.selected_removed_review_admission_page(archive, other, Some(&first)),
        Err(SharedHistoryRelayPageError::Stale)
    ));
    let second = store
        .selected_removed_review_admission_page(archive, admission, Some(&first))
        .unwrap();
    let third = store
        .selected_removed_review_admission_page(archive, admission, Some(&second))
        .unwrap();
    assert_eq!(second.scanned_rows_data(), 8);
    assert_eq!(third.scanned_rows_data(), 1);
    assert!(!third.has_more_data());
    let ids = [&first, &second, &third]
        .into_iter()
        .flat_map(|page| page.entries_data())
        .map(|entry| {
            assert_eq!(entry.admission, admission);
            entry.action
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, expected);
    let absent = OwnerFactId::from_bytes([0x7d; 32]);
    let empty = store
        .selected_removed_review_admission_page(archive, absent, None)
        .unwrap();
    assert_eq!(empty.scanned_rows_data(), 0);
    assert!(empty.entries_data().next().is_none() && !empty.has_more_data());
    let appended = signed(
        19,
        Body::Create {
            text: "a later selected Head".into(),
            reply_to: None,
        },
    );
    save(store, &appended, &mut rng);
    assert!(matches!(
        store.require_selected_removed_review_admission_page(archive, admission, &first),
        Err(SharedHistoryRelayPageError::Stale)
    ));
    assert!(matches!(
        store.selected_removed_review_admission_page(archive, admission, Some(&first)),
        Err(SharedHistoryRelayPageError::Stale)
    ));
    let fresh = store
        .selected_removed_review_admission_page(archive, admission, None)
        .unwrap();
    // Even an already-saved no-op advances the checked gate revision. This
    // strict checkpoint does not inherit ordinary relay recertification.
    save(store, &appended, &mut rng);
    assert!(matches!(
        store.require_selected_removed_review_admission_page(archive, admission, &fresh),
        Err(SharedHistoryRelayPageError::Stale)
    ));
}

#[cfg(test)]
#[test]
fn removed_admission_ranges_work_pressure_refuses_without_disabling_ordinary_pages() {
    use crate::store::persistence::v2_shared_history::SharedHistoryRelayPageError;
    let temp = tempfile::tempdir().unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe611);
    let mut upgrade = base(temp.path(), &mut rng);
    upgrade.retry_with_indexed_ranges(&mut rng).unwrap();
    drop(upgrade.into_vault().ok().unwrap());
    let vault = open(temp.path()).unwrap();
    let store = vault.actual_store_for_test().unwrap();
    let archive = scope(store);
    let action = signed(
        1,
        Body::Create {
            text: "same ordinary original".into(),
            reply_to: None,
        },
    );
    save(store, &action, &mut rng);
    store.prepare_shared_history_relay(archive).unwrap();
    let ordinary = store
        .selected_shared_history_relay_page(archive, None)
        .unwrap();
    let pool = store
        .governance_layout_policy
        .as_ref()
        .unwrap()
        .current
        .archive
        .pending
        .pool
        .clone();
    let filler = pool
        .try_reserve(pool.capacity() - pool.charged_for_test())
        .unwrap();
    assert!(matches!(
        store.selected_removed_review_admission_page(
            archive,
            OwnerFactId::from_bytes([0x7b; 32]),
            None
        ),
        Err(SharedHistoryRelayPageError::Unavailable(
            AppError::ChatV2ArchiveBusy
        ))
    ));
    drop(filler);
    store
        .require_selected_shared_history_relay_page(archive, &ordinary)
        .unwrap();
    assert_eq!(
        store
            .read_selected_shared_history_record(archive, action.id())
            .unwrap()
            .unwrap()
            .original
            .original_bytes(),
        action.encode()
    );
    let page = store
        .selected_removed_review_admission_page(archive, OwnerFactId::from_bytes([0x7b; 32]), None)
        .unwrap();
    assert_eq!(
        page.entries_data()
            .map(|entry| entry.action)
            .collect::<Vec<_>>(),
        [action.id()]
    );
}
