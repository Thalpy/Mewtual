//! Genuine warm ordinary JOIN Stage data through the explicit native indexed
//! cold opener. The checkpoint source is a real owned founder, not a fabricated
//! native membership proof. These cases select no native row or transport.
use super::*;
use crate::store::critical_namespaces::indexed_shared_history_namespace::IndexedArchiveFormat;
use crate::store::persistence::governance_layout::joined::{
    set_indexed_join_before_change_for_test, shared_history::DIRECTORY_NAME,
};
use crate::store::persistence::v2_shared_history::INDEXED_HEAD_NAME;
use crate::store::{OwnerEvidenceBudget, ServerStore};
use catcoms_mls::MlsDevice;
use catcoms_rt::{Hub, ManualClock, PeerId};

fn budget() -> OwnerEvidenceBudget {
    OwnerEvidenceBudget::checkpoint(
        8,
        256 * 1024 * 1024,
        256 * 1024 * 1024,
        24 * 1024 * 1024,
        512 * 1024,
        512 * 1024,
    )
    .unwrap()
}

fn open(path: &Path, format: IndexedArchiveFormat) -> Result<NativeTextJoinedStorage, AppError> {
    match format {
        IndexedArchiveFormat::ActionV1 => NativeTextJoinedStorage::open_for_indexed_native_startup(
            path,
            SECRET,
            &mut NeverRng,
            current_policy(),
        ),
        IndexedArchiveFormat::RangesV2 => NativeTextJoinedStorage::open_for_ranges_native_startup(
            path,
            SECRET,
            &mut NeverRng,
            current_policy(),
        ),
    }
}

#[cfg(test)]
pub(super) fn staged(path: &Path, format: IndexedArchiveFormat, seed: u64) -> Vec<u8> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let mut governance = original(path, &mut rng).prepare_governance().unwrap();
    governance.retry(&mut rng).unwrap();
    let mut joined = governance.prepare_joined_vault().unwrap();
    match format {
        IndexedArchiveFormat::ActionV1 => joined.retry_with_indexed_history(&mut rng).unwrap(),
        IndexedArchiveFormat::RangesV2 => joined.retry_with_indexed_ranges(&mut rng).unwrap(),
    }
    drop(joined.into_vault().ok().unwrap());
    let vault = open(path, format).unwrap();
    let destination = vault.actual_store_for_test().unwrap();
    destination
        .configure_owner_evidence_budget(budget())
        .unwrap();

    let source_path = tempfile::tempdir().unwrap();
    let source = ServerStore::open(source_path.path(), SECRET, &mut rng)
        .unwrap()
        .into_critical_namespace_store(SECRET, &mut rng)
        .unwrap();
    source.configure_owner_evidence_budget(budget()).unwrap();
    let hub = Hub::new();
    let mut preparation = source
        .prepare_owner_evidence_founder(
            hub.join(PeerId::from_u64(seed)),
            MlsDevice::generate().unwrap(),
            ChaCha20Rng::seed_from_u64(seed + 1),
            Box::new(ManualClock::new(1_000)),
            "actual ordinary JOIN Stage parent",
            9,
        )
        .unwrap();
    let owner = preparation.retry(&source, &mut rng).unwrap();
    let invite = owner
        .mint_owner_checkpoint_invite(&source, [0x91; 16], 100_000, vec![])
        .unwrap();
    let mut pending = destination
        .prepare_journalled_owner_checkpoint_join(
            &source,
            &owner,
            MlsDevice::generate().unwrap(),
            invite,
            &mut rng,
        )
        .unwrap();
    let current = fs::read(path.join(Slot::Current.name())).unwrap();
    destination
        .critical_namespace_fault
        .store(1, Ordering::SeqCst);
    assert!(pending.save_pending(destination, &mut rng).is_err());
    destination
        .critical_namespace_fault
        .store(0, Ordering::SeqCst);
    let stage = fs::read(path.join(Slot::Stage.name())).unwrap();
    assert_ne!(stage, current);
    assert_eq!(fs::read(path.join(Slot::Current.name())).unwrap(), current);
    drop((pending, vault, owner, preparation, source));
    stage
}

#[cfg(test)]
#[test]
fn indexed_join_stage_real_warm_successor_selects_same_file_and_cold_archive_for_both_formats() {
    for (i, format) in [
        IndexedArchiveFormat::ActionV1,
        IndexedArchiveFormat::RangesV2,
    ]
    .into_iter()
    .enumerate()
    {
        let temp = tempfile::tempdir().unwrap();
        let expected = staged(temp.path(), format, 0xe5b0 + i as u64 * 4);
        let stage = temp.path().join(Slot::Stage.name());
        let held = fs::File::open(&stage).unwrap();
        let identity = catcoms_storage::kept::session_id(&held).unwrap();
        let head_path = temp.path().join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
        let head = fs::read(&head_path).unwrap();
        let vault = open(temp.path(), format).unwrap();
        assert_eq!(vault.row_count_data().unwrap(), 0);
        assert!(matches!(
            catcoms_storage::kept::session_at(&temp.path().join(Slot::Current.name()), identity),
            catcoms_storage::kept::SessionAt::Ours
        ));
        assert_eq!(
            fs::read(temp.path().join(Slot::Current.name())).unwrap(),
            expected
        );
        assert!(!stage.exists());
        assert_eq!(fs::read(&head_path).unwrap(), head);
        vault
            .actual_store_for_test()
            .unwrap()
            .require_mounted_indexed_history_format(format)
            .unwrap();
        drop((held, vault));
        let reopened = open(temp.path(), format).unwrap();
        assert_eq!(reopened.row_count_data().unwrap(), 0);
        assert_eq!(fs::read(head_path).unwrap(), head);
    }
}

#[cfg(test)]
#[test]
fn indexed_join_stage_incomplete_or_other_writer_debt_is_preserved_before_common_selection() {
    for (i, format) in [
        IndexedArchiveFormat::ActionV1,
        IndexedArchiveFormat::RangesV2,
    ]
    .into_iter()
    .enumerate()
    {
        let temp = tempfile::tempdir().unwrap();
        let expected = staged(temp.path(), format, 0xe5c0 + i as u64 * 4);
        let stage = temp.path().join(Slot::Stage.name());
        let current_path = temp.path().join(Slot::Current.name());
        let current = fs::read(&current_path).unwrap();
        let other = match format {
            IndexedArchiveFormat::ActionV1 => IndexedArchiveFormat::RangesV2,
            IndexedArchiveFormat::RangesV2 => IndexedArchiveFormat::ActionV1,
        };
        assert!(open(temp.path(), other).is_err());
        assert_eq!(fs::read(&stage).unwrap(), expected);
        assert_eq!(fs::read(&current_path).unwrap(), current);
        fs::write(&stage, &expected[..expected.len() / 2]).unwrap();
        assert!(open(temp.path(), format).is_err());
        assert_eq!(fs::read(&stage).unwrap(), expected[..expected.len() / 2]);
        assert_eq!(fs::read(&current_path).unwrap(), current);
        fs::write(&stage, &expected).unwrap();
        for debt in [
            temp.path().join("chat-critical-namespaces.rejoin.stage"),
            temp.path().join(ARCHIVE_BOOTSTRAP_ROOT).join(
                crate::store::critical_namespaces::native_registry::preparation::INDEX_STAGE_NAME,
            ),
            temp.path()
                .join("chat-critical-namespaces.review-receiver.marker"),
        ] {
            fs::write(&debt, b"unknown original writer work").unwrap();
            assert!(open(temp.path(), format).is_err());
            assert_eq!(fs::read(&debt).unwrap(), b"unknown original writer work");
            assert_eq!(fs::read(&stage).unwrap(), expected);
            assert_eq!(fs::read(&current_path).unwrap(), current);
            fs::remove_file(debt).unwrap();
        }
        drop(open(temp.path(), format).unwrap());
    }
}

#[cfg(test)]
#[test]
fn indexed_join_stage_final_changed_bytes_or_equal_replacement_cannot_replace_original_current() {
    for replacement in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let format = IndexedArchiveFormat::RangesV2;
        let expected = staged(temp.path(), format, 0xe5d0 + u64::from(replacement) * 4);
        let current_path = temp.path().join(Slot::Current.name());
        let current = fs::read(&current_path).unwrap();
        let stage = temp.path().join(Slot::Stage.name());
        let parked = temp.path().join("original-ordinary-join-stage");
        let target = stage.clone();
        let saved = parked.clone();
        let frame = expected.clone();
        set_indexed_join_before_change_for_test(Box::new(move || {
            if replacement {
                fs::rename(&target, &saved).unwrap();
                fs::write(target, frame).unwrap();
            } else {
                fs::write(target, b"late same-inode ordinary JOIN Stage corruption").unwrap();
            }
        }));
        assert!(open(temp.path(), format).is_err());
        assert_eq!(fs::read(&current_path).unwrap(), current);
        if replacement {
            assert_eq!(fs::read(&stage).unwrap(), expected);
            fs::remove_file(&stage).unwrap();
            fs::rename(parked, &stage).unwrap();
        } else {
            assert_eq!(
                fs::read(&stage).unwrap(),
                b"late same-inode ordinary JOIN Stage corruption"
            );
            fs::write(&stage, &expected).unwrap();
        }
        drop(open(temp.path(), format).unwrap());
        assert_eq!(fs::read(current_path).unwrap(), expected);
    }
}

#[cfg(test)]
#[test]
fn indexed_join_stage_final_native_pin_and_lower_marker_changes_preserve_both_catalogs() {
    use crate::store::critical_namespaces::member_outbox_layout::MEMBER_OUTBOX_MARKER;
    use crate::store::critical_namespaces::native_registry::preparation as native;
    use crate::store::persistence::governance_layout::joined::INDEX_NAME;
    for (i, (root, name)) in [
        (true, native::INDEX_NAME),
        (true, native::MARKER_NAME),
        (true, governance::GOVERNANCE_MARKER),
        (true, MEMBER_OUTBOX_MARKER),
        (false, INDEX_NAME),
    ]
    .into_iter()
    .enumerate()
    {
        let temp = tempfile::tempdir().unwrap();
        let format = IndexedArchiveFormat::RangesV2;
        let expected = staged(temp.path(), format, 0xe5e0 + i as u64 * 4);
        let current_path = temp.path().join(Slot::Current.name());
        let current = fs::read(&current_path).unwrap();
        let leaf = if root {
            temp.path().join(ARCHIVE_BOOTSTRAP_ROOT).join(name)
        } else {
            temp.path().join(name)
        };
        let original = fs::read(&leaf).unwrap();
        let changed = leaf.clone();
        set_indexed_join_before_change_for_test(Box::new(move || {
            // The same inode is kept: checking only a native filename or a
            // remembered descriptor cannot catch this final input change.
            fs::write(changed, b"late exact lower-owner input change").unwrap();
        }));
        assert!(open(temp.path(), format).is_err());
        assert_eq!(
            fs::read(&leaf).unwrap(),
            b"late exact lower-owner input change"
        );
        assert_eq!(fs::read(&current_path).unwrap(), current);
        assert_eq!(
            fs::read(temp.path().join(Slot::Stage.name())).unwrap(),
            expected
        );
        fs::write(&leaf, original).unwrap();
        drop(open(temp.path(), format).unwrap());
        assert_eq!(fs::read(current_path).unwrap(), expected);
    }
}
