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

fn copy_shadow_record(
    (source, shadow): (&SharedHistoryDisk, &SharedHistoryDisk),
    page: &IndexedActionPage,
    rank: usize,
    session: &VaultSessionGuard,
    rng: &mut ChaCha20Rng,
) -> Result<SelectedHistoryRecord, AppError> {
    source.visit_indexed_action_v1_migration_original(
        &KEY,
        page,
        rank,
        session,
        |row, _, sealed| {
            let expected = SelectedHistoryRecord {
                action: row.action,
                manifest: row.manifest,
            };
            let selected = shadow
                .prepare_save(
                    &KEY,
                    expected,
                    sealed,
                    rng,
                    session,
                    shadow.pool.try_reserve(INDEXED_RANGES_DISK_FEE)?,
                )?
                .commit(shadow, &KEY)?;
            // A matching signature alone does not authorize another manifest.
            if selected != expected {
                return Err(refused());
            }
            Ok(selected)
        },
    )
}

#[test]
fn action_v1_shadow_rebuild_recovers_exact_ranges_after_a_covered_write() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("source");
    let shadow_path = temp.path().join("unselected-ranges");
    std::fs::create_dir(&source_path).unwrap();
    std::fs::create_dir(&shadow_path).unwrap();
    let pool = CriticalCatalogReadPool::new(
        4 * INDEXED_RANGES_DISK_FEE + 3 * INDEXED_ACTION_PAGE_WORK_FEE,
    )
    .unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0x1d1431);
    let root = (1..=16).map(create).max_by_key(SignedAction::id).unwrap();
    let target = root.id();
    let early = |nonces: std::ops::RangeInclusive<u8>, body: Body| {
        nonces
            .map(|nonce| action(nonce, body.clone()))
            .find(|original| original.id() < target)
            .expect("a signed action before the Create key")
    };
    let edit = early(
        17..=64,
        Body::Edit {
            create: target,
            text: "edit before its target key".into(),
        },
    );
    let delete = early(65..=112, Body::Delete { create: target });
    let reply = early(
        113..=160,
        Body::Create {
            text: "reply before its parent key".into(),
            reply_to: Some(target),
        },
    );
    let author = OwnerFactId::from_bytes([24; 32]);
    let reply_author = OwnerFactId::from_bytes([25; 32]);
    let mut originals = vec![
        (root, author),
        (edit, author),
        (delete, author),
        (reply, reply_author),
    ];
    originals.extend((161..=175).map(|nonce| (create(nonce), reply_author)));
    let mut sorted: Vec<_> = originals.iter().map(|(signed, _)| signed.id()).collect();
    sorted.sort_unstable();
    let source_head_path = source_path.join(INDEXED_HEAD_NAME);
    let (source_head, interrupted) = {
        let session = acquire_vault_session(temp.path()).unwrap();
        initialize(&HeldDirectory::open(source_path.clone()).unwrap(), &mut rng);
        initialize_ranges(&HeldDirectory::open(shadow_path.clone()).unwrap(), &mut rng);
        let source = owner(&source_path, &pool, SharedHistoryDiskQuota::native()).unwrap();
        let shadow = ranges_owner(&shadow_path, &pool);
        for (original, admission) in &originals {
            let (record, sealed) = bundle(original, *admission, &mut rng);
            source
                .prepare_save(
                    &KEY,
                    record,
                    &sealed,
                    &mut rng,
                    &session,
                    pool.try_reserve(INDEXED_DISK_FEE).unwrap(),
                )
                .unwrap()
                .commit(&source, &KEY)
                .unwrap();
        }
        let head = std::fs::File::open(&source_head_path).unwrap();
        let source_head = (
            catcoms_storage::kept::session_id(&head).unwrap(),
            std::fs::read(&source_head_path).unwrap(),
        );
        let page = source
            .indexed_action_page(
                &KEY,
                None,
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
        assert!(page.rows_data()[0].action < target);
        assert_eq!(page.rows_data().len(), 8);
        for rank in 0..page.rows_data().len() {
            copy_shadow_record((&source, &shadow), &page, rank, &session, &mut rng).unwrap();
        }
        let page = source
            .indexed_action_page(
                &KEY,
                page.next_cursor(),
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
        let interrupted = page.rows_data()[0];
        assert_eq!(interrupted.action, sorted[8]);
        write::FAULT.with(|slot| slot.set(Some(write::IndexedHistoryFault::AfterHead)));
        assert!(copy_shadow_record((&source, &shadow), &page, 0, &session, &mut rng).is_err());
        assert!(write::FAULT.with(|slot| slot.get().is_none()));
        assert_eq!(shadow.indexed_head(&KEY).unwrap().1.count, 9);
        assert!(shadow_path.join(WAL).exists());
        assert!(!shadow_path.join(STAGE).exists());
        (
            source_head,
            SelectedHistoryRecord {
                action: interrupted.action,
                manifest: interrupted.manifest,
            },
        )
    };

    let session = acquire_vault_session(temp.path()).unwrap();
    let source = owner(&source_path, &pool, SharedHistoryDiskQuota::native()).unwrap();
    let shadow = ranges_owner(&shadow_path, &pool);
    assert_eq!(
        shadow
            .recover(
                &KEY,
                &session,
                pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap()
            )
            .unwrap(),
        Some(interrupted),
    );
    // The settled shadow Head is the only progress record. A read-only
    // proof must cover the entire prefix and retain the source page suffix.
    let (head_before, _) = shadow.indexed_head(&KEY).unwrap();
    let (mut page, mut rank) = source
        .verify_indexed_migration_shadow_prefix(&shadow, &KEY, &session)
        .unwrap();
    let (head_after, _) = shadow.indexed_head(&KEY).unwrap();
    assert_eq!(head_before.file.1, head_after.file.1);
    assert_eq!(head_before.bytes, head_after.bytes);
    assert_eq!(rank, 1);
    assert_eq!(page.rows_data()[rank].action, sorted[9]);
    let mut written = Vec::new();
    loop {
        for rank in rank..page.rows_data().len() {
            let row = page.rows_data()[rank];
            let copied =
                copy_shadow_record((&source, &shadow), &page, rank, &session, &mut rng).unwrap();
            assert_eq!(copied.manifest, row.manifest);
            written.push(copied.action);
        }
        let Some(next) = page.next_cursor() else {
            break;
        };
        page = source
            .indexed_action_page(
                &KEY,
                Some(next),
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
        rank = 0;
    }
    assert_eq!(written, sorted[9..]);
    drop((page, shadow));

    // An independent authentic shadow with the same count and greatest
    // ActionId still has to match the source's earlier Admission and bytes.
    let bad_path = temp.path().join("unselected-different");
    std::fs::create_dir(&bad_path).unwrap();
    initialize_ranges(&HeldDirectory::open(bad_path.clone()).unwrap(), &mut rng);
    let wrong = ranges_owner(&bad_path, &pool);
    let mut wrong_source = source
        .indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    assert_eq!(wrong_source.rows_data()[0].action, sorted[0]);
    let (signed, _) = originals
        .iter()
        .find(|(signed, _)| signed.id() == sorted[0])
        .unwrap();
    save(
        &wrong,
        signed,
        OwnerFactId::from_bytes([89; 32]),
        &mut rng,
        &session,
    );
    for rank in 1..wrong_source.rows_data().len() {
        copy_shadow_record((&source, &wrong), &wrong_source, rank, &session, &mut rng).unwrap();
    }
    wrong_source = source
        .indexed_action_page(
            &KEY,
            wrong_source.next_cursor(),
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    let last = copy_shadow_record((&source, &wrong), &wrong_source, 0, &session, &mut rng).unwrap();
    assert_eq!(last.action, sorted[8]);
    drop(wrong_source);
    assert_eq!(wrong.indexed_head(&KEY).unwrap().1.count, 9);
    assert!(source
        .verify_indexed_migration_shadow_prefix(&wrong, &KEY, &session)
        .is_err());
    drop(wrong);

    let mut page = source
        .indexed_action_page(
            &KEY,
            None,
            None,
            &session,
            pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
        )
        .unwrap();
    let mut rows = Vec::new();
    loop {
        rows.extend_from_slice(page.rows_data());
        let Some(next) = page.next_cursor() else {
            break;
        };
        page = source
            .indexed_action_page(
                &KEY,
                Some(next),
                None,
                &session,
                pool.try_reserve(INDEXED_ACTION_PAGE_WORK_FEE).unwrap(),
            )
            .unwrap();
    }
    assert_eq!(rows.len(), originals.len());
    drop(page);

    let shadow = ranges_owner(&shadow_path, &pool);
    shadow.indexed_clean().unwrap();
    assert_eq!(
        shadow.indexed_head(&KEY).unwrap().1.count,
        rows.len() as u64
    );
    for row in &rows {
        let _work = pool.try_reserve(INDEXED_RANGES_DISK_FEE).unwrap();
        let (record, admission, original) = shadow
            .indexed_read_selected_checked(&KEY, row.action, Some(*row), true, || {
                shadow.indexed_clean()
            })
            .unwrap()
            .unwrap();
        let (signed, expected_author) = originals
            .iter()
            .find(|(signed, _)| signed.id() == row.action)
            .unwrap();
        assert_eq!(admission, *expected_author);
        assert_eq!(original.original_bytes(), signed.encode());
        assert_eq!(
            std::fs::read(shadow.bundle_path(record.manifest)).unwrap(),
            std::fs::read(source.bundle_path(record.manifest)).unwrap(),
        );
    }
    assert_eq!(
        collect(&shadow, IndexedRangeQuery::Target(target), &session),
        rows.iter()
            .filter(|row| row.target == target)
            .map(|row| row.action)
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        collect(
            &shadow,
            IndexedRangeQuery::Admission(reply_author),
            &session
        ),
        rows.iter()
            .filter(|row| row.admission == reply_author)
            .map(|row| row.action)
            .collect::<Vec<_>>(),
    );
    let current_source = std::fs::File::open(&source_head_path).unwrap();
    assert_eq!(
        catcoms_storage::kept::session_id(&current_source).unwrap(),
        source_head.0
    );
    assert_eq!(std::fs::read(&source_head_path).unwrap(), source_head.1);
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
        write::IndexedHistoryFault::AfterHead,
        write::IndexedHistoryFault::AfterPageRetirement,
        write::IndexedHistoryFault::AfterWalUnlink,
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
        if fault == write::IndexedHistoryFault::AfterWalUnlink {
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
