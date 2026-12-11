//! Real bounded files, AEAD, native identities and physical leases. This
//! internal mount fixture supplies no catalog, membership or native grant;
//! the separate physical declaration must issue the production v2 mount.
use super::*;

const RANGE_LAYOUT: IndexedRangesLayout = IndexedRangesLayout([84; 32]);
fn initialize_ranges(root: &HeldDirectory, rng: &mut ChaCha20Rng) {
    let bytes = prepare_empty_indexed_ranges_head(&KEY, RANGE_LAYOUT, rng).unwrap();
    verify_empty_indexed_ranges_head(&KEY, RANGE_LAYOUT, &bytes).unwrap();
    let mut file = ensure_exact_held(&root.child(INDEXED_HEAD_NAME), &bytes).unwrap();
    root.sync().unwrap();
    require_exact_held(&root.child(INDEXED_HEAD_NAME), &mut file, &bytes).unwrap();
}
fn ranges_owner(path: &std::path::Path, pool: &CriticalCatalogReadPool) -> SharedHistoryDisk {
    let directory = HeldDirectory::open(path.to_owned()).unwrap();
    let owner = IndexedHeadOwner::capture_ranges(&directory, &KEY, RANGE_LAYOUT).unwrap();
    SharedHistoryDisk::from_indexed_held(
        directory,
        scope(),
        SharedHistoryDiskQuota::native(),
        pool.clone(),
        &KEY,
        owner,
    )
    .unwrap()
}
fn save(
    disk: &SharedHistoryDisk,
    original: &SignedAction,
    admission: OwnerFactId,
    rng: &mut ChaCha20Rng,
    session: &VaultSessionGuard,
) -> SelectedHistoryRecord {
    let (record, bytes) = bundle(original, admission, rng);
    disk.prepare_save(
        &KEY,
        record,
        &bytes,
        rng,
        session,
        disk.pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap(),
    )
    .unwrap()
    .commit(disk, &KEY)
    .unwrap()
}
#[test]
fn indexed_action_v1_migration_refuses_an_unfiltered_ranges_v2_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(4 * INDEXED_RANGES_DISK_FEE).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1341);
    initialize_ranges(&root, &mut rng);
    let disk = ranges_owner(&path, &pool);
    let record = save(
        &disk,
        &create(1),
        OwnerFactId::from_bytes([21; 32]),
        &mut rng,
        &session,
    );
    let page = disk
        .indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    assert_eq!(page.rows_data()[0].action, record.action);
    assert!(disk
        .visit_indexed_action_v1_migration_original::<()>(&KEY, &page, 0, &session, |_, _, _| {
            panic!(
                "an otherwise eligible snapshot from the wrong archive format cannot supply input"
            )
        })
        .is_err());
}

fn collect(
    disk: &SharedHistoryDisk,
    query: IndexedRangeQuery,
    session: &VaultSessionGuard,
) -> Vec<ActionId> {
    let mut ids = Vec::new();
    let mut page = disk
        .indexed_range_page(
            &KEY,
            None,
            query,
            session,
            disk.pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    loop {
        assert!(page.scanned_rows_data() <= 8);
        disk.require_indexed_range_page(&KEY, &page, query, session)
            .unwrap();
        ids.extend(page.rows_data().iter().map(|row| row.action));
        if !page.has_more_data() {
            break;
        }
        page = disk
            .indexed_range_page(
                &KEY,
                Some(&page),
                query,
                session,
                disk.pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
    }
    ids
}

#[test]
fn indexed_ranges_v2_mounted_five_paths_split_and_reopen_one_original_per_action() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(
        4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1401);
    initialize_ranges(&root, &mut rng);
    assert!(
        owner(&path, &pool, SharedHistoryDiskQuota::native()).is_err(),
        "v1 never adopts v2"
    );
    let disk = ranges_owner(&path, &pool);
    let first = create(1);
    let admission = OwnerFactId::from_bytes([1; 32]);
    let mut all = Vec::new();
    let mut targets = Vec::new();
    let mut revisions = Vec::new();
    for nonce in 1..=35 {
        let original = create(nonce);
        let saved = save(
            &disk,
            &original,
            OwnerFactId::from_bytes([nonce; 32]),
            &mut rng,
            &session,
        );
        if nonce == 1 {
            revisions.push(saved.action);
        }
        targets.push(saved.action);
        all.push((saved, original));
    }
    for nonce in 36..=70 {
        let original = action(
            nonce,
            Body::Edit {
                create: first.id(),
                text: format!("revision {nonce}"),
            },
        );
        let saved = save(&disk, &original, admission, &mut rng, &session);
        revisions.push(saved.action);
        all.push((saved, original));
    }
    let (head_file, head) = disk.indexed_head(&KEY).unwrap();
    assert_eq!(head.count, 70);
    assert_eq!(head.root.unwrap().summary.height, 1);
    assert_eq!(head.ranges.unwrap().targets.unwrap().summary.height, 1);
    assert_eq!(head.ranges.unwrap().admissions.unwrap().summary.height, 1);
    targets.sort_unstable();
    revisions.sort_unstable();
    assert_eq!(
        collect(&disk, IndexedRangeQuery::CreateTargets, &session),
        targets
    );
    assert_eq!(
        collect(&disk, IndexedRangeQuery::Target(first.id()), &session),
        revisions
    );
    assert_eq!(
        collect(&disk, IndexedRangeQuery::Admission(admission), &session),
        revisions
    );
    let exact_head = head_file.bytes.clone();
    drop(head_file);
    drop(disk);
    let disk = ranges_owner(&path, &pool);
    assert_eq!(disk.indexed_head(&KEY).unwrap().0.bytes, exact_head);
    for (saved, original) in &all {
        let found = disk
            .read(
                &KEY,
                saved.action,
                &session,
                pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(found.selected, *saved);
        assert_eq!(found.original.original_bytes(), original.encode());
    }
    let (resealed, bytes) = bundle(&first, admission, &mut rng);
    assert_eq!(
        disk.prepare_save(
            &KEY,
            resealed,
            &bytes,
            &mut NeverRng,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap(),
        all[0].0
    );
    assert_eq!(
        std::fs::read_dir(&path)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("b-"))
            .count(),
        all.len()
    );
    assert_eq!(
        std::fs::read(root.child(INDEXED_HEAD_NAME)).unwrap(),
        exact_head.as_slice()
    );
}

#[test]
fn indexed_ranges_v2_filtered_empty_directory_advances_and_create_flag_is_monotone() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(
        4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1402);
    initialize_ranges(&root, &mut rng);
    let disk = ranges_owner(&path, &pool);
    let admission = OwnerFactId::from_bytes([21; 32]);
    let creates: Vec<_> = (1..=35).map(create).collect();
    for (i, create) in creates.iter().enumerate() {
        let join = action(
            (100 + i) as u8,
            Body::Join {
                create: create.id(),
            },
        );
        save(&disk, &join, admission, &mut rng, &session);
    }
    let mut page = disk
        .indexed_range_page(
            &KEY,
            None,
            IndexedRangeQuery::CreateTargets,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    let mut scanned = page.scanned_rows_data();
    let mut turns = 1;
    assert!(page.rows_data().is_empty());
    assert!(page.has_more_data());
    while page.has_more_data() {
        page = disk
            .indexed_range_page(
                &KEY,
                Some(&page),
                IndexedRangeQuery::CreateTargets,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
        assert!(page.rows_data().is_empty());
        scanned += page.scanned_rows_data();
        turns += 1;
    }
    assert_eq!(scanned, 35);
    assert_eq!(turns, 5);
    save(&disk, &creates[0], admission, &mut rng, &session);
    assert!(matches!(
        page.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
    assert_eq!(
        collect(&disk, IndexedRangeQuery::CreateTargets, &session),
        [creates[0].id()]
    );
    assert_eq!(
        collect(&disk, IndexedRangeQuery::Target(creates[0].id()), &session).len(),
        2
    );
    assert_eq!(
        collect(
            &disk,
            IndexedRangeQuery::Admission(OwnerFactId::from_bytes([22; 32])),
            &session
        ),
        []
    );
}

#[test]
fn indexed_ranges_v2_private_wal_binds_five_roles_and_every_crash_reuses_exact_outputs() {
    for fault in [
        write::IndexedHistoryFault::HeadCovered,
        write::IndexedHistoryFault::PageRetired,
        write::IndexedHistoryFault::WalUnlinked,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("received");
        std::fs::create_dir(&path).unwrap();
        let root = HeldDirectory::open(path.clone()).unwrap();
        let session = acquire_vault_session(temp.path()).unwrap();
        let pool = CriticalCatalogReadPool::new(
            4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
        )
        .unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(0x1d1403);
        initialize_ranges(&root, &mut rng);
        let disk = ranges_owner(&path, &pool);
        let admission = OwnerFactId::from_bytes([23; 32]);
        let first = create(1);
        save(&disk, &first, admission, &mut rng, &session);
        let original = action(2, Body::Delete { create: first.id() });
        let (record, bytes) = bundle(&original, admission, &mut rng);
        let mut pending = disk
            .prepare_save(
                &KEY,
                record,
                &bytes,
                &mut rng,
                &session,
                pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap(),
            )
            .unwrap();
        assert!(!pending
            .wal
            .windows(32)
            .any(|window| window == admission.as_bytes()));
        assert!(!pending
            .wal
            .windows(32)
            .any(|window| window == first.id().as_bytes()));
        assert!(
            codec::Wal::decode(&pending.wal).is_err(),
            "v2 WAL must be AEAD covered"
        );
        let opened = disk.open_indexed_wal(&KEY, &pending.wal).unwrap();
        let wal = codec::Wal::decode(opened.as_ref()).unwrap();
        assert_eq!(wal.paths.as_ref().unwrap().paths.len(), 5);
        let expected_head = wal.next.to_vec();
        let mut crossed = wal.paths.unwrap();
        crossed.paths.swap(1, 3);
        assert!(
            codec::Wal::commitment_paths(
                wal.old,
                wal.record,
                wal.bundle,
                &wal.original,
                &wal.outputs,
                Some(crossed)
            )
            .is_err(),
            "crossed bucket roles must not match their retained paths"
        );
        drop(wal);
        drop(opened);
        write::FAULT.with(|slot| slot.set(Some(fault)));
        assert!(pending.commit(&disk, &KEY).is_err());
        // The same warm owner retains an exact post-unlink retirement. Cold
        // reopening is tested for the cuts that still have a canonical WAL.
        if fault == write::IndexedHistoryFault::WalUnlinked {
            assert_eq!(pending.commit(&disk, &KEY).unwrap(), record);
        } else {
            drop(pending);
            drop(disk);
            let disk = ranges_owner(&path, &pool);
            assert_eq!(
                disk.recover(
                    &KEY,
                    &session,
                    pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
                )
                .unwrap(),
                Some(record)
            );
            assert_eq!(
                collect(&disk, IndexedRangeQuery::Target(first.id()), &session).len(),
                2
            );
        }
        assert_eq!(
            std::fs::read(root.child(INDEXED_HEAD_NAME)).unwrap(),
            expected_head
        );
        assert!(!root.child(WAL).exists());
        assert!(!root.child(STAGE).exists());
    }
}

#[test]
fn indexed_ranges_v2_missing_secondary_path_never_becomes_empty_or_saved() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(
        4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1404);
    initialize_ranges(&root, &mut rng);
    let disk = ranges_owner(&path, &pool);
    let admission = OwnerFactId::from_bytes([24; 32]);
    let original = create(1);
    let saved = save(&disk, &original, admission, &mut rng, &session);
    let (_, head) = disk.indexed_head(&KEY).unwrap();
    let directory = index::ActionIndex::for_range(
        &KEY,
        IndexedHistoryLayout(RANGE_LAYOUT.0),
        scope(),
        super::super::ranges::Role::TargetDirectory,
        [0; 32],
    );
    let mut files = Vec::new();
    let row = directory
        .lookup_value(
            head.ranges.unwrap().targets,
            *original.id().as_bytes(),
            |id| disk.indexed_page(id, &mut files),
        )
        .unwrap()
        .unwrap();
    let PrivateIndexValueData::SharedArchiveDirectory(value) = row.value else {
        panic!("directory role");
    };
    drop(files);
    let leaf = root.child(&index_name(value.root.page));
    let prior = std::fs::read(&leaf).unwrap();
    std::fs::remove_file(&leaf).unwrap();
    assert!(
        disk.indexed_range_page(
            &KEY,
            None,
            IndexedRangeQuery::CreateTargets,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        )
        .is_err(),
        "a directory flag cannot hide its missing selected bucket"
    );
    assert!(disk
        .indexed_range_page(
            &KEY,
            None,
            IndexedRangeQuery::Target(original.id()),
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        )
        .is_err());
    assert_eq!(
        disk.read(
            &KEY,
            saved.action,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .unwrap()
        .unwrap()
        .selected,
        saved
    );
    let (retry, bytes) = bundle(&original, admission, &mut rng);
    assert!(disk
        .prepare_save(
            &KEY,
            retry,
            &bytes,
            &mut NeverRng,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .is_err());
    std::fs::write(&leaf, prior).unwrap();
    assert_eq!(
        disk.prepare_save(
            &KEY,
            retry,
            &bytes,
            &mut NeverRng,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .unwrap()
        .commit(&disk, &KEY)
        .unwrap(),
        saved
    );
}

#[test]
fn indexed_ranges_v2_cursor_scope_and_retained_head_replacement_refuse() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let pool = CriticalCatalogReadPool::new(
        4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1405);
    initialize_ranges(&root, &mut rng);
    let disk = ranges_owner(&path, &pool);
    let admission = OwnerFactId::from_bytes([25; 32]);
    for nonce in 1..=9 {
        save(&disk, &create(nonce), admission, &mut rng, &session);
    }
    let query = IndexedRangeQuery::Admission(admission);
    let page = disk
        .indexed_range_page(
            &KEY,
            None,
            query,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    assert_eq!(page.scanned_rows_data(), 8);
    assert!(page.has_more_data());
    assert!(matches!(
        disk.indexed_range_page(
            &KEY,
            Some(&page),
            IndexedRangeQuery::CreateTargets,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        ),
        Err(IndexedActionPageError::Stale)
    ));
    assert!(disk
        .require_indexed_relay_page(&KEY, &page, &session)
        .is_err());
    let work = || pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap();
    assert!(matches!(
        disk.recertify_indexed_relay_page(&KEY, &page, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    assert!(matches!(
        disk.indexed_relay_action_page(&KEY, page.next_cursor(), None, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    let ordinary = disk
        .indexed_relay_action_page(&KEY, None, None, &session, work())
        .unwrap();
    assert!(ordinary.has_more_data());
    assert!(matches!(
        disk.indexed_range_page(&KEY, Some(&ordinary), query, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    assert!(disk
        .require_indexed_range_page(
            &KEY,
            &page,
            IndexedRangeQuery::Admission(OwnerFactId::from_bytes([26; 32])),
            &session
        )
        .is_err());
    let name = root.child(INDEXED_HEAD_NAME);
    let bytes = std::fs::read(&name).unwrap();
    let retained = root.child("test-retained-head");
    std::fs::rename(&name, &retained).unwrap();
    std::fs::write(&name, &bytes).unwrap();
    assert!(disk
        .require_indexed_range_page(&KEY, &page, query, &session)
        .is_err());
    std::fs::remove_file(&name).unwrap();
    std::fs::rename(&retained, &name).unwrap();
    disk.require_indexed_range_page(&KEY, &page, query, &session)
        .unwrap();
    save(&disk, &create(10), admission, &mut rng, &session);
    assert!(matches!(
        disk.indexed_range_page(&KEY, Some(&page), query, &session, work()),
        Err(IndexedActionPageError::Stale)
    ));
    assert!(disk
        .indexed_relay_action_page(&KEY, ordinary.next_cursor(), None, &session, work())
        .is_ok());
    assert!(matches!(
        page.require_current_data(&session),
        Err(IndexedActionPageError::Stale)
    ));
}

#[test]
fn indexed_ranges_v2_version_scope_and_credit_refuse_before_read_or_new_entropy() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("received");
    std::fs::create_dir(&path).unwrap();
    let root = HeldDirectory::open(path.clone()).unwrap();
    let session = acquire_vault_session(temp.path()).unwrap();
    let capacity = 4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE;
    let pool = CriticalCatalogReadPool::new(capacity).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1406);
    initialize_ranges(&root, &mut rng);
    let empty = std::fs::read(root.child(INDEXED_HEAD_NAME)).unwrap();
    assert!(verify_empty_indexed_history_head(&KEY, RANGE_LAYOUT.0, &empty).is_err());
    assert!(verify_empty_indexed_ranges_head(&KEY, IndexedRangesLayout([85; 32]), &empty).is_err());
    let mut tail = empty.clone();
    tail.push(0);
    assert!(verify_empty_indexed_ranges_head(&KEY, RANGE_LAYOUT, &tail).is_err());
    let disk = ranges_owner(&path, &pool);
    let filler = pool
        .try_reserve(capacity - INDEXED_ACTION_PAGE_WORK_FEE)
        .unwrap();
    let entries = pool.read_entries_for_test();
    assert!(matches!(
        disk.indexed_range_page(
            &KEY,
            None,
            IndexedRangeQuery::CreateTargets,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap()
        ),
        Err(IndexedActionPageError::Unavailable(
            AppError::ChatV2ArchiveBusy
        ))
    ));
    assert_eq!(pool.read_entries_for_test(), entries);
    assert_eq!(std::fs::read(root.child(INDEXED_HEAD_NAME)).unwrap(), empty);
    drop(filler);
    let first = create(1);
    let admission = OwnerFactId::from_bytes([27; 32]);
    save(&disk, &first, admission, &mut rng, &session);
    let owner = disk.indexed.as_ref().unwrap().clone();
    let mut foreign = scope();
    foreign.channel += 1;
    assert!(SharedHistoryDisk::from_indexed_held(
        root.try_clone().unwrap(),
        foreign,
        SharedHistoryDiskQuota::native(),
        pool.clone(),
        &KEY,
        owner
    )
    .is_err());
    let (wrong, bytes) = bundle(&first, OwnerFactId::from_bytes([28; 32]), &mut rng);
    assert!(disk
        .prepare_save(
            &KEY,
            wrong,
            &bytes,
            &mut NeverRng,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .is_err());
    // A trusted smaller quota still checks the real selected count before
    // any path copy/seal. No test fabricates a higher accepted geometry.
    let quota = SharedHistoryDiskQuota::new(1, 256 * 1024 * 1024).unwrap();
    let directory = root.try_clone().unwrap();
    let one = SharedHistoryDisk::from_indexed_held(
        directory,
        scope(),
        quota,
        pool.clone(),
        &KEY,
        disk.indexed.as_ref().unwrap().clone(),
    )
    .unwrap();
    let (second, bytes) = bundle(&create(2), admission, &mut rng);
    assert!(one
        .prepare_save(
            &KEY,
            second,
            &bytes,
            &mut NeverRng,
            &session,
            pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
        )
        .is_err());
    assert!(!root.child(WAL).exists());
    assert!(!root.child(STAGE).exists());
}
