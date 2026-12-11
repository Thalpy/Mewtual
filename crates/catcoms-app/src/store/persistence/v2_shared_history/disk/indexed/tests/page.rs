//! Bounded locator queries, not native serving/authoring authority.
use super::*;

#[test]
fn indexed_action_v1_migration_reads_exact_bundles_under_one_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1338);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let mut originals = (1..=8).map(create).collect::<Vec<_>>();
    let target = originals[0].id();
    originals.push(action(
        9,
        Body::Edit {
            create: target,
            text: "edited".into(),
        },
    ));
    originals.push(action(10, Body::Delete { create: target }));
    let mut expected = std::collections::BTreeMap::new();
    for (index, original) in originals.iter().enumerate() {
        let member = if index < 8 {
            21 + (index % 2) as u8
        } else {
            21
        };
        let admission = OwnerFactId::from_bytes([member; 32]);
        let (record, bytes) = bundle(original, admission, &mut rng);
        disk.prepare_save(
            &KEY,
            record,
            &bytes,
            &mut rng,
            &session,
            pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
        )
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap();
        expected.insert(
            original.id(),
            (admission, record.manifest, original.encode(), bytes),
        );
    }

    let head_path = path.join(INDEXED_HEAD_NAME);
    let current = std::fs::read(&head_path).unwrap();
    let mut page = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    loop {
        for rank in 0..page.rows_data().len() {
            disk.visit_indexed_action_v1_migration_original(
                &KEY,
                &page,
                rank,
                &session,
                |row, signed, sealed| {
                    let (admission, manifest, original, bundle) =
                        expected.remove(&row.action).unwrap();
                    assert_eq!((row.admission, row.manifest), (admission, manifest));
                    assert_eq!(signed, original.as_slice());
                    assert_eq!(sealed, bundle.as_slice());
                    Ok(())
                },
            )
            .unwrap();
        }
        let Some(cursor) = page.next_cursor() else {
            break;
        };
        page = disk
            .indexed_action_page(&KEY, Some(cursor), None, &session, work())
            .unwrap();
    }
    assert!(expected.is_empty());
    assert_eq!(std::fs::read(&head_path).unwrap(), current);

    let (_, head) = disk.indexed_head(&KEY).unwrap();
    let leaf = root.child(&index_name(head.root.unwrap().page));
    let exact_leaf = std::fs::read(&leaf).unwrap();
    std::fs::remove_file(&leaf).unwrap();
    assert!(disk
        .visit_indexed_action_v1_migration_original::<()>(
            &KEY,
            &page,
            0,
            &session,
            |_, _, _| panic!("a missing selected path cannot supply input"),
        )
        .is_err());
    assert!(!leaf.exists());
    std::fs::write(&leaf, &exact_leaf).unwrap();
    let old_leaf = root.child("migration-test-original-leaf.bin");
    assert!(disk
        .visit_indexed_action_v1_migration_original(&KEY, &page, 0, &session, |_, _, _| {
            std::fs::rename(&leaf, &old_leaf).unwrap();
            std::fs::write(&leaf, &exact_leaf).unwrap();
            Ok(())
        },)
        .is_err());
    assert_eq!(std::fs::read(&leaf).unwrap(), exact_leaf);
    assert_eq!(std::fs::read(&old_leaf).unwrap(), exact_leaf);
    assert_eq!(std::fs::read(&head_path).unwrap(), current);
    std::fs::remove_file(&old_leaf).unwrap();

    let stage = path.join(STAGE);
    std::fs::write(&stage, b"unrelated archive work").unwrap();
    assert!(disk
        .visit_indexed_action_v1_migration_original::<()>(
            &KEY,
            &page,
            0,
            &session,
            |_, _, _| panic!("a staged archive cannot supply migration input"),
        )
        .is_err());
    assert_eq!(std::fs::read(&stage).unwrap(), b"unrelated archive work");
    std::fs::remove_file(stage).unwrap();

    // Even a valid append while the consumer runs invalidates the snapshot.
    // The original writer wins, and migration may start a fresh census.
    let appended = create(11);
    let (record, bytes) = bundle(&appended, OwnerFactId::from_bytes([21; 32]), &mut rng);
    assert!(matches!(
        disk.visit_indexed_action_v1_migration_original(&KEY, &page, 0, &session, |_, _, _| {
            disk.prepare_save(
                &KEY,
                record,
                &bytes,
                &mut rng,
                &session,
                pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
            )
            .expect("the competing append must prepare")
            .commit(&disk, &KEY)
            .expect("the competing append must finish committing");
            Ok(())
        }),
        Err(AppError::ChatV2ArchiveBusy)
    ));
    assert_ne!(std::fs::read(&head_path).unwrap(), current);
    drop(page);
    let mut remaining = originals
        .iter()
        .chain([&appended])
        .map(SignedAction::id)
        .collect::<std::collections::BTreeSet<_>>();
    let mut fresh = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    loop {
        for rank in 0..fresh.rows_data().len() {
            disk.visit_indexed_action_v1_migration_original(
                &KEY,
                &fresh,
                rank,
                &session,
                |row, _, _| {
                    assert!(remaining.remove(&row.action));
                    Ok(())
                },
            )
            .unwrap();
        }
        let Some(cursor) = fresh.next_cursor() else {
            break;
        };
        fresh = disk
            .indexed_action_page(&KEY, Some(cursor), None, &session, work())
            .unwrap();
    }
    assert!(remaining.is_empty());
}

#[test]
fn indexed_action_v1_migration_requires_the_original_bundle_and_snapshot_scope() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1339);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let admission = OwnerFactId::from_bytes([21; 32]);
    let original = create(1);
    let (record, bytes) = bundle(&original, admission, &mut rng);
    disk.prepare_save(
        &KEY,
        record,
        &bytes,
        &mut rng,
        &session,
        pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
    )
    .unwrap()
    .commit(&disk, &KEY)
    .unwrap();
    let page = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    assert_eq!(page.rows_data().len(), 1);
    let reject = |reader: &SharedHistoryDisk, key: &[u8; 32], page: &IndexedActionPage, rank| {
        assert!(reader
            .visit_indexed_action_v1_migration_original::<()>(
                key,
                page,
                rank,
                &session,
                |_, _, _| {
                    panic!("ineligible or unavailable input must be refused before visiting")
                }
            )
            .is_err());
    };
    reject(&disk, &KEY, &page, page.rows_data().len());
    reject(&disk, &[0; 32], &page, 0);
    let other = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    reject(&other, &KEY, &page, 0);
    drop(other);
    {
        let filtered = disk
            .indexed_action_page(&KEY, None, Some(admission), &session, work())
            .unwrap();
        assert_eq!(filtered.rows_data(), page.rows_data());
        reject(&disk, &KEY, &filtered, 0);
    }
    {
        let relay = disk
            .indexed_relay_action_page(&KEY, None, None, &session, work())
            .unwrap();
        assert_eq!(relay.rows_data(), page.rows_data());
        reject(&disk, &KEY, &relay, 0);
    }

    let payload = disk.bundle_path(record.manifest);
    let parked = temp.path().join("exact-original");
    std::fs::rename(&payload, &parked).unwrap();
    reject(&disk, &KEY, &page, 0);
    let mut corrupted = bytes.to_vec();
    corrupted[0] ^= 1;
    std::fs::write(&payload, &corrupted).unwrap();
    reject(&disk, &KEY, &page, 0);
    std::fs::remove_file(&payload).unwrap();
    std::fs::rename(&parked, &payload).unwrap();
    let mut visited = false;
    assert!(disk
        .visit_indexed_action_v1_migration_original(&KEY, &page, 0, &session, |_, _, sealed| {
            assert_eq!(sealed, bytes.as_slice());
            visited = true;
            std::fs::rename(&payload, &parked).unwrap();
            std::fs::write(&payload, &bytes).unwrap();
            Ok(())
        })
        .is_err());
    assert!(visited);
    std::fs::remove_file(&payload).unwrap();
    std::fs::rename(parked, payload).unwrap();
    disk.visit_indexed_action_v1_migration_original(
        &KEY,
        &page,
        0,
        &session,
        |row, signed, sealed| {
            assert_eq!(row.action, record.action);
            assert_eq!(signed, original.encode().as_slice());
            assert_eq!(sealed, bytes.as_slice());
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn indexed_action_v1_migration_keeps_a_non_root_index_leaf_held() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1340);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let admission = OwnerFactId::from_bytes([21; 32]);
    for nonce in 1..=35 {
        let (record, bytes) = bundle(&create(nonce), admission, &mut rng);
        disk.prepare_save(
            &KEY,
            record,
            &bytes,
            &mut rng,
            &session,
            pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
        )
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap();
    }
    let page = disk
        .indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    let row = page.rows_data()[0];
    let (_, head) = disk.indexed_head(&KEY).unwrap();
    let root_id = head.root.unwrap().page;
    let index = index::ActionIndex::new(&KEY, disk.indexed_layout().unwrap(), scope());
    let mut leaf_id = None;
    let mut held = Vec::new();
    assert_eq!(
        index
            .lookup(head.root, row.action, |id| {
                leaf_id = Some(id);
                disk.indexed_page(id, &mut held)
            })
            .unwrap(),
        Some(row)
    );
    assert!(
        held.len() > 1,
        "the selected action must be below a split index root"
    );
    let leaf_id = leaf_id.unwrap();
    assert_ne!(leaf_id, root_id);
    drop(held);
    let leaf = root.child(&index_name(leaf_id));
    let indexed_root = root.child(&index_name(root_id));
    let head_path = root.child(INDEXED_HEAD_NAME);
    let root_bytes = std::fs::read(&indexed_root).unwrap();
    let head_bytes = std::fs::read(&head_path).unwrap();
    let leaf_bytes = std::fs::read(&leaf).unwrap();
    let parked = temp.path().join("original-non-root-leaf");
    let mut visited = false;
    assert!(disk
        .visit_indexed_action_v1_migration_original(&KEY, &page, 0, &session, |_, _, _| {
            visited = true;
            std::fs::rename(&leaf, &parked).unwrap();
            std::fs::write(&leaf, &leaf_bytes).unwrap();
            Ok(())
        })
        .is_err());
    assert!(visited);
    assert_eq!(std::fs::read(indexed_root).unwrap(), root_bytes);
    assert_eq!(std::fs::read(head_path).unwrap(), head_bytes);
}

#[test]
fn indexed_archive_relay_advances_during_appends_and_recovers_exact_delayed_offer() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1331);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let mut originals = (1..=50).map(create).collect::<Vec<_>>();
    originals.sort_unstable_by_key(SignedAction::id);
    let mut append = |indices: &[usize]| {
        for &index in indices {
            let (selected, bytes) = bundle(
                &originals[index],
                OwnerFactId::from_bytes([21; 32]),
                &mut rng,
            );
            disk.prepare_save(
                &KEY,
                selected,
                &bytes,
                &mut rng,
                &session,
                pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
            )
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
        }
    };
    let ids = |indices: &[usize]| {
        indices
            .iter()
            .map(|&index| originals[index].id())
            .collect::<Vec<_>>()
    };
    let initial = (4..=40).step_by(2).collect::<Vec<_>>();
    append(&initial);
    let first = disk
        .indexed_relay_action_page(&KEY, None, None, &session, work())
        .unwrap();
    let page_ids = |page: &IndexedActionPage| {
        page.rows_data()
            .iter()
            .map(|row| row.action)
            .collect::<Vec<_>>()
    };
    assert_eq!(page_ids(&first), ids(&initial[..8]));
    append(&[1, 19, 49]);
    assert!(matches!(
        first.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
    let second = disk
        .indexed_relay_action_page(&KEY, first.next_cursor(), None, &session, work())
        .unwrap();
    assert_eq!(page_ids(&second), ids(&[19, 20, 22, 24, 26, 28, 30, 32]));
    append(&[5, 33, 45]);
    let delayed = disk
        .recertify_indexed_relay_page(&KEY, &first, &session, work())
        .unwrap();
    // The late insert inside the old page's interval stays out of its retry.
    assert_eq!(delayed.rows_data(), first.rows_data());
    assert_eq!(delayed.has_more_data(), first.has_more_data());
    delayed.require_current_data(&session).unwrap();
    let third = disk
        .indexed_relay_action_page(&KEY, second.next_cursor(), None, &session, work())
        .unwrap();
    assert_eq!(page_ids(&third), ids(&[33, 34, 36, 38, 40]));
    assert!(third.next_cursor().is_none());
    let mut next = disk
        .indexed_relay_action_page(&KEY, None, None, &session, work())
        .unwrap();
    let mut discovered = Vec::new();
    loop {
        discovered.extend(page_ids(&next));
        assert!(next.scanned_rows_data() <= INDEXED_ACTION_PAGE_SCAN);
        let Some(cursor) = next.next_cursor() else {
            break;
        };
        next = disk
            .indexed_relay_action_page(&KEY, Some(cursor), None, &session, work())
            .unwrap();
    }
    let mut all = initial;
    all.extend([1, 19, 49, 5, 33, 45]);
    all.sort_unstable();
    assert_eq!(discovered, ids(&all));
}

#[test]
fn indexed_archive_relay_filtered_empty_cursor_survives_append_and_refuses_foreign_head() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1332);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let mut actions = (1..=11).map(create).collect::<Vec<_>>();
    actions.sort_unstable_by_key(SignedAction::id);
    let included = OwnerFactId::from_bytes([21; 32]);
    let excluded = OwnerFactId::from_bytes([22; 32]);
    let mut append = |indices: &[usize]| {
        for &i in indices {
            let (selected, bytes) = bundle(
                &actions[i],
                if i == 10 { included } else { excluded },
                &mut rng,
            );
            disk.prepare_save(
                &KEY,
                selected,
                &bytes,
                &mut rng,
                &session,
                pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
            )
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
        }
    };
    append(&[0, 1, 2, 3, 4, 5, 6, 7, 10]);
    let first = disk
        .indexed_relay_action_page(&KEY, None, Some(included), &session, work())
        .unwrap();
    let cursor = first.next_cursor();
    assert!(cursor.is_some());
    assert!(first.rows_data().is_empty());
    assert_eq!(first.scanned_rows_data(), 8);
    assert!(matches!(
        disk.indexed_action_page(&KEY, cursor, Some(included), &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    append(&[8, 9]);
    let foreign = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    assert!(matches!(
        foreign.indexed_relay_action_page(&KEY, cursor, Some(included), &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    assert!(matches!(
        foreign.recertify_indexed_relay_page(&KEY, &first, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    drop(foreign);
    let head_path = root.child(INDEXED_HEAD_NAME);
    let head_bytes = std::fs::read(&head_path).unwrap();
    let original = temp.path().join("original-relay-head");
    std::fs::rename(&head_path, &original).unwrap();
    std::fs::write(&head_path, &head_bytes).unwrap();
    assert!(matches!(
        disk.indexed_relay_action_page(&KEY, cursor, Some(included), &session, work()),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert!(matches!(
        disk.recertify_indexed_relay_page(&KEY, &first, &session, work()),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    std::fs::remove_file(&head_path).unwrap();
    std::fs::rename(&original, &head_path).unwrap();
    let retry = disk
        .recertify_indexed_relay_page(&KEY, &first, &session, work())
        .unwrap();
    assert!(retry.rows_data().is_empty());
    assert!(retry.next_cursor().is_some());
    let end = disk
        .indexed_relay_action_page(&KEY, cursor, Some(included), &session, work())
        .unwrap();
    assert_eq!(end.scanned_rows_data(), 3);
    assert_eq!(end.rows_data().len(), 1);
    assert_eq!(end.rows_data()[0].action, actions[10].id());
    assert!(end.next_cursor().is_none());
}

#[test]
fn indexed_archive_page_start_empty_eight_and_ninth_keep_exact_order() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let pay = || pool.try_reserve(INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1321);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let empty = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    assert_eq!(empty.scanned_rows_data(), 0);
    assert!(empty.rows_data().is_empty());
    assert!(empty.next_cursor().is_none());
    empty.require_current_data(&session).unwrap();
    let mut expected = Vec::new();
    for nonce in 1..=8 {
        let (selected, bytes) = bundle(&create(nonce), OwnerFactId::from_bytes([21; 32]), &mut rng);
        disk.prepare_save(&KEY, selected, &bytes, &mut rng, &session, pay())
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
        expected.push(selected.action);
    }
    assert!(matches!(
        empty.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
    drop(empty);
    expected.sort_unstable();
    let eight = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    assert_eq!(eight.scanned_rows_data(), 8);
    assert!(eight.next_cursor().is_none());
    assert_eq!(
        eight
            .rows_data()
            .iter()
            .map(|row| row.action)
            .collect::<Vec<_>>(),
        expected
    );
    let (ninth, bytes) = bundle(&create(9), OwnerFactId::from_bytes([21; 32]), &mut rng);
    disk.prepare_save(&KEY, ninth, &bytes, &mut rng, &session, pay())
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap();
    assert!(matches!(
        eight.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
    drop(eight);
    expected.push(ninth.action);
    expected.sort_unstable();
    let first = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    let last = disk
        .indexed_action_page(&KEY, first.next_cursor(), None, &session, work())
        .unwrap();
    assert_eq!(first.scanned_rows_data(), 8);
    assert!(first.next_cursor().is_some());
    assert_eq!(last.scanned_rows_data(), 1);
    assert!(last.next_cursor().is_none());
    let found = first
        .rows_data()
        .iter()
        .chain(last.rows_data())
        .map(|row| row.action)
        .collect::<Vec<_>>();
    assert_eq!(found, expected);
    first.require_current_data(&session).unwrap();
    last.require_current_data(&session).unwrap();
}

#[test]
fn indexed_archive_page_filtered_empty_turns_advance_across_a_leaf_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let pay = || pool.try_reserve(INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1322);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let included = OwnerFactId::from_bytes([22; 32]);
    let excluded = OwnerFactId::from_bytes([23; 32]);
    let mut actions = (1..=41).map(create).collect::<Vec<_>>();
    actions.sort_unstable_by_key(SignedAction::id);
    let expected = actions[34].id();
    for (index, action) in actions.iter().enumerate() {
        let (selected, bytes) = bundle(
            action,
            if index == 34 { included } else { excluded },
            &mut rng,
        );
        disk.prepare_save(&KEY, selected, &bytes, &mut rng, &session, pay())
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
    }
    let filter = Some(included);
    let mut page = disk
        .indexed_action_page(&KEY, None, filter, &session, work())
        .unwrap();
    let mut scanned = 0;
    let mut turns = 0;
    let mut found = Vec::new();
    loop {
        turns += 1;
        assert!(turns <= 6);
        assert!(page.scanned_rows_data() <= INDEXED_ACTION_PAGE_SCAN);
        scanned += page.scanned_rows_data();
        found.extend(page.rows_data().iter().map(|row| row.action));
        if turns <= 4 {
            assert!(page.rows_data().is_empty());
            assert!(page.next_cursor().is_some());
        }
        let Some(cursor) = page.next_cursor() else {
            break;
        };
        let next = disk
            .indexed_action_page(&KEY, Some(cursor), filter, &session, work())
            .unwrap();
        page = next;
    }
    assert_eq!((scanned, turns), (41, 6));
    assert_eq!(found, vec![expected]);
}

#[test]
fn indexed_archive_page_stale_filter_owner_and_new_head_return_no_page() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let pay = || pool.try_reserve(INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1323);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    for nonce in 1..=9 {
        let (selected, bytes) = bundle(&create(nonce), OwnerFactId::from_bytes([24; 32]), &mut rng);
        disk.prepare_save(&KEY, selected, &bytes, &mut rng, &session, pay())
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
    }
    let first = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    assert!(matches!(
        disk.indexed_action_page(
            &KEY,
            first.next_cursor(),
            Some(OwnerFactId::from_bytes([24; 32])),
            &session,
            work()
        ),
        Err(IndexedActionPageError::Stale)
    ));
    // A separately cold-captured controller has no right to adopt this
    // original warm query, despite equal scope, files and catalogue labels.
    let foreign = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    assert!(matches!(
        foreign.indexed_action_page(&KEY, first.next_cursor(), None, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    drop(foreign);
    let head_path = root.child(INDEXED_HEAD_NAME);
    let head_bytes = std::fs::read(&head_path).unwrap();
    let parked = temp.path().join("actual-page-head");
    std::fs::rename(&head_path, &parked).unwrap();
    std::fs::write(&head_path, &head_bytes).unwrap();
    assert!(matches!(
        disk.indexed_action_page(&KEY, first.next_cursor(), None, &session, work()),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert!(matches!(
        first.require_current_data(&session),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert_eq!(std::fs::read(&head_path).unwrap(), head_bytes);
    std::fs::remove_file(&head_path).unwrap();
    std::fs::rename(parked, &head_path).unwrap();
    first.require_current_data(&session).unwrap();
    let (selected, bytes) = bundle(&create(10), OwnerFactId::from_bytes([24; 32]), &mut rng);
    disk.prepare_save(&KEY, selected, &bytes, &mut rng, &session, pay())
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap();
    assert!(matches!(
        disk.indexed_action_page(&KEY, first.next_cursor(), None, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
}

#[test]
fn indexed_archive_page_missing_branch_and_unrelated_controls_never_mean_empty() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
    let pay = || pool.try_reserve(INDEXED_DISK_FEE).unwrap();
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1324);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    for nonce in 1..=33 {
        let (selected, bytes) = bundle(&create(nonce), OwnerFactId::from_bytes([25; 32]), &mut rng);
        disk.prepare_save(&KEY, selected, &bytes, &mut rng, &session, pay())
            .unwrap()
            .commit(&disk, &KEY)
            .unwrap();
    }
    let (_, head) = disk.indexed_head(&KEY).unwrap();
    assert_eq!(head.root.unwrap().summary.height, 1);
    let branch = root.child(&index_name(head.root.unwrap().page));
    let bytes = std::fs::read(&branch).unwrap();
    std::fs::remove_file(&branch).unwrap();
    assert!(matches!(
        disk.indexed_action_page(&KEY, None, None, &session, work()),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert!(!branch.exists());
    std::fs::write(&branch, &bytes).unwrap();
    let page = disk
        .indexed_action_page(&KEY, None, None, &session, work())
        .unwrap();
    for name in [WAL, STAGE] {
        std::fs::write(root.child(name), b"unknown partial control").unwrap();
        assert!(matches!(
            disk.indexed_action_page(&KEY, None, None, &session, work()),
            Err(IndexedActionPageError::Unavailable(_))
        ));
        assert!(matches!(
            page.require_current_data(&session),
            Err(IndexedActionPageError::Unavailable(_))
        ));
        assert_eq!(
            std::fs::read(root.child(name)).unwrap(),
            b"unknown partial control"
        );
        std::fs::remove_file(root.child(name)).unwrap();
    }
    page.require_current_data(&session).unwrap();
}

#[test]
fn indexed_archive_page_work_and_retained_credit_are_independent_and_precede_reads() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(
        INDEXED_ACTION_PAGE_WORK_FEE + INDEXED_ACTION_PAGE_RETAINED_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1325);
    initialize(&root, &mut rng);
    let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let before = pool.read_entries_for_test();
    let short = pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE - 1).unwrap();
    assert!(matches!(
        disk.indexed_action_page(&KEY, None, None, &session, short),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert_eq!(pool.read_entries_for_test(), before);
    let foreign = CriticalCatalogReadPool::new(
        INDEXED_ACTION_PAGE_WORK_FEE + INDEXED_ACTION_PAGE_RETAINED_FEE,
    )
    .unwrap();
    assert!(matches!(
        disk.indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            foreign.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        ),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert_eq!(pool.read_entries_for_test(), before);
    assert_eq!(foreign.charged_for_test(), 0);
    let held = disk.gate.try_lock().unwrap();
    assert!(matches!(
        disk.indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        ),
        Err(IndexedActionPageError::Unavailable(
            AppError::ChatV2ArchiveBusy
        ))
    ));
    drop(held);
    assert_eq!(pool.charged_for_test(), 0);
    let released = Arc::new(AtomicBool::new(false));
    let mut work = pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    work.observe_drop_for_test(released.clone());
    let page = disk
        .indexed_action_page(&KEY, None, None, &session, work)
        .unwrap();
    assert!(released.load(Ordering::SeqCst));
    assert_eq!(pool.charged_for_test(), INDEXED_ACTION_PAGE_RETAINED_FEE);
    let before = pool.read_entries_for_test();
    let work = pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    assert!(matches!(
        disk.indexed_action_page(&KEY, None, None, &session, work),
        Err(IndexedActionPageError::Unavailable(_))
    ));
    assert_eq!(pool.read_entries_for_test(), before);
    page.require_current_data(&session).unwrap();
    drop(page);
    assert_eq!(pool.charged_for_test(), 0);
    let page = disk
        .indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    assert!(page.rows_data().is_empty());
    drop(disk);
    assert!(matches!(
        page.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
    assert_eq!(pool.charged_for_test(), INDEXED_ACTION_PAGE_RETAINED_FEE);
    drop(page);
    assert_eq!(pool.charged_for_test(), 0);
}

#[test]
fn indexed_archive_page_poisoned_gate_or_head_is_unavailable_not_busy() {
    for poison_head in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("received");
        std::fs::create_dir(&path).unwrap();
        let root = HeldDirectory::open(path.clone()).unwrap();
        let session = acquire_vault_session(temp.path()).unwrap();
        let pool = CriticalCatalogReadPool::new(
            2 * INDEXED_ACTION_PAGE_WORK_FEE + 2 * INDEXED_ACTION_PAGE_RETAINED_FEE,
        )
        .unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0x1d1326);
        initialize(&root, &mut rng);
        let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
        let page = disk
            .indexed_action_page(
                &KEY,
                None,
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if poison_head {
                let _guard = disk.indexed.as_ref().unwrap().head.lock().unwrap();
                panic!("poison the actual indexed Head fixture guard");
            } else {
                let _guard = disk.gate.lock().unwrap();
                panic!("poison the actual indexed archive fixture guard");
            }
        }));
        assert!(poisoned.is_err());
        assert!(matches!(
            page.require_current_data(&session),
            Err(IndexedActionPageError::Unavailable(AppError::Invalid(_)))
        ));
        assert!(matches!(
            disk.indexed_action_page(
                &KEY,
                None,
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
            ),
            Err(IndexedActionPageError::Unavailable(AppError::Invalid(_)))
        ));
    }
}

#[test]
fn indexed_archive_page_compatibility_final_guard_rejects_equal_head_replacement() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for relay in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("received");
        std::fs::create_dir(&path).unwrap();
        let root = HeldDirectory::open(path.clone()).unwrap();
        let session = acquire_vault_session(temp.path()).unwrap();
        let pool = CriticalCatalogReadPool::new(4 * INDEXED_DISK_FEE).unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0x1d1327);
        initialize(&root, &mut rng);
        let disk = owner(&path, &pool, SharedHistoryDiskQuota::native()).unwrap();
        let head = root.child(INDEXED_HEAD_NAME);
        let original = std::fs::read(&head).unwrap();
        let parked = temp.path().join("actual-compatibility-head");
        let reached = Arc::new(AtomicBool::new(false));
        let (change, source, held, bytes) = (
            reached.clone(),
            head.clone(),
            parked.clone(),
            original.clone(),
        );
        PAGE_FINAL_CUT.with(|slot| {
            assert!(slot
                .borrow_mut()
                .replace(Box::new(move || {
                    std::fs::rename(&source, held).unwrap();
                    std::fs::write(source, bytes).unwrap();
                    change.store(true, Ordering::SeqCst);
                }))
                .is_none());
        });
        let failed = if relay {
            SharedHistoryRelayIndex::start(
                &disk,
                &KEY,
                &session,
                pool.try_reserve(RELAY_INDEX_FEE).unwrap(),
                &pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
            )
            .is_err()
        } else {
            disk.action_page(
                &KEY,
                SharedHistoryActionQuery {
                    target: None,
                    after: None,
                    limit: 8,
                },
                &session,
                pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
            )
            .is_err()
        };
        let dangling = PAGE_FINAL_CUT.with(|slot| slot.borrow_mut().take());
        assert!(dangling.is_none());
        assert!(reached.load(Ordering::SeqCst));
        assert!(failed);
        assert!(parked.is_file());
        assert_eq!(std::fs::read(&head).unwrap(), original);
    }
}
