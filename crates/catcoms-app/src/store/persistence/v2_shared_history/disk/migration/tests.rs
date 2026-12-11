use super::super::tests::{encode, original, KEY};
use super::*;
use crate::store::persistence::v2_text::private_index::SharedArchiveIndexValueData;
use catcoms_crypto::DeviceKeypair;
use catcoms_storage::acquire_vault_session;
#[cfg(any(windows, target_os = "linux"))]
use catcoms_storage::kept::{cover_chat_archive_migration_claim, CHAT_ARCHIVE_MIGRATION_CLAIM};
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;

#[test]
fn shared_history_migration_census_reads_all_targetless_originals_in_paid_turns() {
    let scope = SharedHistoryScope {
        vault: [103; 32],
        group: [104; 16],
        profile: OwnerFactId::from_bytes([105; 32]),
        tenure: OwnerTenureId::from_bytes([106; 32]),
        creation: [107; 32],
        channel: 108,
    };
    let source_directory = tempfile::tempdir().unwrap();
    let archive = source_directory.path().join("received");
    std::fs::create_dir(&archive).unwrap();
    let session = acquire_vault_session(source_directory.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(ARCHIVE_CENSUS_FEE + DISK_FEE).unwrap();
    let owner = |quota| {
        SharedHistoryDisk::from_held(
            HeldDirectory::open(archive.clone()).unwrap(),
            scope,
            quota,
            pool.clone(),
            &KEY,
        )
        .unwrap()
    };
    let disk = owner(SharedHistoryDiskQuota::native());
    let mut rng = ChaCha20Rng::seed_from_u64(109);
    let creator = original(&scope, 110);
    let create = creator.id();
    let mut parent = create;
    let mut actions = vec![creator];
    for edit in 1u8..=9 {
        let mut spec = actions[0].spec().clone();
        spec.nonce = [edit; 16];
        spec.parents = vec![parent];
        spec.body = if edit == 9 {
            Body::Delete { create }
        } else {
            Body::Edit {
                create,
                text: format!("Revision {edit}"),
            }
        };
        let action = SignedAction::sign(&DeviceKeypair::from_seed(&[1; 32]), spec).unwrap();
        parent = action.id();
        actions.push(action);
    }
    let admission = OwnerFactId::from_bytes([111; 32]);
    let mut originals = Vec::new();
    for action in actions {
        let (selected, bundle) = encode(&scope, &action, admission, &mut rng);
        let selector = disk.seal_selector(&KEY, selected, None, &mut rng).unwrap();
        let name = disk.selector_path(&KEY, action.id());
        std::fs::write(&name, &selector[..]).unwrap();
        std::fs::write(disk.bundle_path(selected.manifest), &bundle[..]).unwrap();
        originals.push((name, selector, selected, action, bundle));
    }
    originals.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    let begin = |disk: &SharedHistoryDisk| {
        disk.begin_migration_census(
            &KEY,
            &session,
            pool.try_reserve(ARCHIVE_CENSUS_FEE).unwrap(),
            &pool.try_reserve(DISK_FEE).unwrap(),
        )
    };
    let step = |disk: &SharedHistoryDisk, census| {
        disk.advance_migration_census(
            &KEY,
            &session,
            census,
            &pool.try_reserve(DISK_FEE).unwrap(),
            || Ok(()),
        )
    };

    // The lexical first selector is read last. Its invalid bundle cannot
    // affect name capture or the eight independent reads in the first turn.
    let late_bundle_path = disk.bundle_path(originals[0].2.manifest);
    std::fs::write(&late_bundle_path, b"incomplete").unwrap();
    let census = begin(&disk).unwrap();
    assert_eq!(census.progress(), (0, 10));
    assert!(census.completed_digest().is_none());
    let census = step(&disk, census).unwrap();
    assert_eq!(census.progress(), (8, 10));
    assert!(census.completed_digest().is_none());
    assert!(step(&disk, census).is_err());
    assert_eq!(std::fs::read(&late_bundle_path).unwrap(), b"incomplete");
    std::fs::write(&late_bundle_path, &originals[0].4[..]).unwrap();

    // A second disk can hold the same directory and start at the same
    // revision. Only the disk that captured this inventory may advance it.
    let other = owner(SharedHistoryDiskQuota::native());
    assert!(step(&other, begin(&disk).unwrap()).is_err());
    let low_quota = owner(SharedHistoryDiskQuota::new(16, SELECTOR_BYTES + 1).unwrap());
    assert!(step(&low_quota, begin(&low_quota).unwrap()).is_err());
    let wal = disk.directory.child(WAL_NAME);
    let census = begin(&disk).unwrap();
    std::fs::write(&wal, b"pending").unwrap();
    assert!(step(&disk, census).is_err());
    assert!(begin(&disk).is_err());
    assert_eq!(std::fs::read(&wal).unwrap(), b"pending");
    std::fs::remove_file(&wal).unwrap();

    let census = step(&disk, begin(&disk).unwrap()).unwrap();
    let census = step(&disk, census).unwrap();
    assert_eq!(census.progress(), (10, 10));
    let digest = census.completed_digest().unwrap();
    assert_eq!(std::fs::read_dir(&archive).unwrap().count(), 20);
    for ((name, selector, selected, expected, bundle), checked) in
        originals.iter().rev().zip(&census.records)
    {
        assert_eq!(checked.selected, *selected);
        assert_eq!(checked.admission, admission);
        assert_eq!(checked.target, create);
        assert_eq!(checked.is_create, selected.action == create);
        assert_eq!(checked.bundle_digest, *blake3::hash(bundle).as_bytes());
        assert_eq!(checked.bundle_bytes, bundle.len());
        let (_, original) =
            open_shared_history_bundle(&scope, &KEY, (selected.action, selected.manifest), bundle)
                .unwrap();
        assert_eq!(
            checked.original_digest,
            *original.original_digest().as_bytes()
        );
        assert_eq!(original.original_bytes(), expected.encode());
        assert_eq!(std::fs::read(name).unwrap(), **selector);
        assert_eq!(
            std::fs::read(disk.bundle_path(selected.manifest)).unwrap(),
            **bundle
        );
    }
    assert_eq!(census.completed_digest(), Some(digest));
    let claim = disk
        .migration_claim_frame(&KEY, &census, [114; 32])
        .unwrap();
    assert_eq!(
        disk.migration_claim_frame(&KEY, &census, [114; 32])
            .unwrap()
            .bytes(),
        claim.bytes()
    );
    assert_ne!(
        disk.migration_claim_frame(&KEY, &census, [115; 32])
            .unwrap()
            .bytes(),
        claim.bytes()
    );
    assert!(other
        .migration_claim_frame(&KEY, &census, [114; 32])
        .is_err());

    let reopen = |ordinal| {
        disk.reopen_migration_bundle(
            &KEY,
            &session,
            &census,
            ordinal,
            pool.try_reserve(DISK_FEE).unwrap(),
        )
    };
    assert!(reopen(10).is_err());
    let (path, raw, selected, _, _) = originals.last().unwrap();
    // A freshly encrypted equivalent selector changes the captured file
    // commitment. Leave those bytes untouched on refusal.
    let resealed = disk.seal_selector(&KEY, *selected, None, &mut rng).unwrap();
    std::fs::write(path, &resealed[..]).unwrap();
    assert!(reopen(0).is_err());
    assert_eq!(std::fs::read(path).unwrap().as_slice(), &resealed[..]);
    std::fs::write(path, &raw[..]).unwrap();

    // The actual RangesV2 writer copies the exact old ciphertext to a
    // separate directory. The source is still held and selected as ID8.
    let stage = tempfile::tempdir().unwrap();
    let stage_path = stage.path().join("archive-copy");
    std::fs::create_dir(&stage_path).unwrap();
    let layout = indexed::IndexedRangesLayout([113; 32]);
    let head = indexed::prepare_empty_indexed_ranges_head(&KEY, layout, &mut rng).unwrap();
    let shadow_directory = HeldDirectory::open(stage_path.clone()).unwrap();
    ensure_exact_held(&shadow_directory.child(indexed::INDEXED_HEAD_NAME), &head).unwrap();
    shadow_directory.sync().unwrap();
    drop(shadow_directory);
    let shadow_pool = CriticalCatalogReadPool::new(indexed::INDEXED_RANGES_DISK_FEE).unwrap();
    let open_shadow = || {
        let directory = HeldDirectory::open(stage_path.clone()).unwrap();
        let head = indexed::IndexedHeadOwner::capture_ranges(&directory, &KEY, layout).unwrap();
        SharedHistoryDisk::from_indexed_held(
            directory,
            scope,
            SharedHistoryDiskQuota::native(),
            shadow_pool.clone(),
            &KEY,
            head,
        )
        .unwrap()
    };
    let shadow_session = acquire_vault_session(stage.path()).unwrap();
    let shadow = open_shadow();
    let first = reopen(0).unwrap();
    let mut pending = shadow
        .prepare_save(
            &KEY,
            first.record.selected,
            first.ciphertext(),
            &mut rng,
            &shadow_session,
            shadow_pool.try_reserve(shadow.disk_fee()).unwrap(),
        )
        .unwrap();
    indexed::stop_after_next_indexed_head_for_test();
    assert!(pending.commit(&shadow, &KEY).is_err());
    let first_id = first.record.selected;
    let covered = std::fs::read(stage_path.join(indexed::INDEXED_HEAD_NAME)).unwrap();
    assert_ne!(covered.as_slice(), head.as_slice());
    drop((pending, first, shadow, shadow_session));

    let shadow_session = acquire_vault_session(stage.path()).unwrap();
    let shadow = open_shadow();
    assert_eq!(
        shadow
            .recover(
                &KEY,
                &shadow_session,
                shadow_pool.try_reserve(shadow.disk_fee()).unwrap(),
            )
            .unwrap(),
        Some(first_id),
    );
    assert_eq!(
        std::fs::read(stage_path.join(indexed::INDEXED_HEAD_NAME)).unwrap(),
        covered
    );
    for (ordinal, recorded) in census.records.iter().enumerate() {
        let source = reopen(ordinal).unwrap();
        let id = recorded.selected;
        if ordinal > 0 {
            assert_eq!(
                shadow
                    .prepare_save(
                        &KEY,
                        id,
                        source.ciphertext(),
                        &mut rng,
                        &shadow_session,
                        shadow_pool.try_reserve(shadow.disk_fee()).unwrap(),
                    )
                    .unwrap()
                    .commit(&shadow, &KEY)
                    .unwrap(),
                id
            );
        }
        let row = SharedArchiveIndexValueData {
            action: id.action,
            target: recorded.target,
            admission: recorded.admission,
            manifest: id.manifest,
            bundle_digest: recorded.bundle_digest,
            bundle_bytes: recorded.bundle_bytes as u64,
        };
        let _paid = shadow_pool.try_reserve(shadow.disk_fee()).unwrap();
        let (_, _, original) = shadow
            .indexed_read_selected_checked(&KEY, id.action, Some(row), true, || Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(
            original.original_digest().as_bytes(),
            &recorded.original_digest
        );
        assert_eq!(
            std::fs::read(shadow.bundle_path(id.manifest)).unwrap(),
            source.ciphertext()
        );
        assert_eq!(
            std::fs::read(disk.bundle_path(id.manifest)).unwrap(),
            source.ciphertext()
        );
    }
    assert_eq!(std::fs::read_dir(&archive).unwrap().count(), 20);

    #[cfg(any(windows, target_os = "linux"))]
    let vault = crate::store::persistence::open_archive_directory(source_directory.path()).unwrap();
    #[cfg(any(windows, target_os = "linux"))]
    cover_chat_archive_migration_claim(&vault, claim.bytes(), |previous| {
        claim.authenticates(previous)
    })
    .unwrap();
    let added = original(&scope, 112);
    let (selected, bundle) = encode(&scope, &added, admission, &mut rng);
    disk.prepare_save(
        &KEY,
        selected,
        &bundle,
        &mut rng,
        &session,
        pool.try_reserve(DISK_FEE).unwrap(),
    )
    .unwrap()
    .commit(&disk, &KEY)
    .unwrap();
    assert!(census.completed_digest().is_none());
    assert!(reopen(0).is_err());
    assert!(disk
        .migration_claim_frame(&KEY, &census, [114; 32])
        .is_err());
    assert!(step(&disk, census).is_err());
    assert_eq!(std::fs::read_dir(&archive).unwrap().count(), 22);

    // An actual signed save invalidates the old census. A fresh owner can
    // authenticate the old complete metadata without replaying its source
    // or changing either archive. A forged frame cannot be retired.
    let fresh_disk = owner(SharedHistoryDiskQuota::native());
    let current = step(&fresh_disk, begin(&fresh_disk).unwrap()).unwrap();
    let current = step(&fresh_disk, current).unwrap();
    assert_eq!(current.progress(), (11, 11));
    assert!(current
        .records
        .iter()
        .any(|record| record.selected == selected));
    let updated = fresh_disk
        .migration_claim_frame(&KEY, &current, [114; 32])
        .unwrap();
    assert_ne!(updated.bytes(), claim.bytes());
    assert!(updated.authenticates(claim.bytes()));
    #[cfg(any(windows, target_os = "linux"))]
    {
        let metapath = source_directory.path().join(CHAT_ARCHIVE_MIGRATION_CLAIM);
        let stale_prefix = &claim.bytes()[..48];
        assert!(!updated.bytes().starts_with(stale_prefix));
        std::fs::write(&metapath, stale_prefix).unwrap();
        assert!(
            cover_chat_archive_migration_claim(&vault, updated.bytes(), |previous| {
                updated.authenticates(previous)
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&metapath).unwrap().as_slice(), stale_prefix);
        let mut forged = *claim.bytes();
        forged[CLAIM_PAYLOAD_BYTES - 1] ^= 1;
        std::fs::write(&metapath, forged).unwrap();
        assert!(
            cover_chat_archive_migration_claim(&vault, updated.bytes(), |previous| updated
                .authenticates(previous))
            .is_err()
        );
        assert_eq!(std::fs::read(&metapath).unwrap(), forged);
        std::fs::write(&metapath, claim.bytes()).unwrap();
        cover_chat_archive_migration_claim(&vault, updated.bytes(), |previous| {
            updated.authenticates(previous)
        })
        .unwrap();
        assert_eq!(std::fs::read(metapath).unwrap().as_slice(), updated.bytes());
    }
    drop(current);
    let different = tempfile::tempdir().unwrap();
    let different_scope = SharedHistoryScope {
        channel: scope.channel + 1,
        ..scope
    };
    let other_scope = SharedHistoryDisk::from_held(
        HeldDirectory::open(different.path().to_path_buf()).unwrap(),
        different_scope,
        SharedHistoryDiskQuota::native(),
        pool.clone(),
        &KEY,
    )
    .unwrap();
    let other_census = begin(&other_scope).unwrap();
    let other_claim = other_scope
        .migration_claim_frame(&KEY, &other_census, [114; 32])
        .unwrap();
    assert!(!other_claim.authenticates(claim.bytes()));
    assert_eq!(std::fs::read_dir(archive).unwrap().count(), 22);
}
