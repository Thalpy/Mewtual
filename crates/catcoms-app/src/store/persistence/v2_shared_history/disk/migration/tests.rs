use super::super::tests::{encode, original, KEY};
use super::*;
use catcoms_crypto::DeviceKeypair;
use catcoms_storage::acquire_vault_session;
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
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("received");
    std::fs::create_dir(&archive).unwrap();
    let session = acquire_vault_session(directory.path()).unwrap();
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
    assert!(step(&disk, census).is_err());
    assert_eq!(std::fs::read_dir(&archive).unwrap().count(), 22);
}
