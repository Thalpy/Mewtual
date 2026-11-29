use super::*;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use std::fs;

#[test]
fn remove_recovery_copy_never_retires_a_late_equal_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(REMOVE_OUTPUT_PAIR);
    let parked = directory.path().join("original-copy.test");
    let frame = b"original sealed outputs";
    fs::write(&path, frame).unwrap();
    let copy = read_control(&path, frame.len()).unwrap();
    let original_id = copy.id;
    retire_remove_copy(directory.path(), &path, copy, || {
        fs::rename(&path, &parked).unwrap();
        fs::write(&path, frame).unwrap();
        Ok(())
    });
    let replacement = read_control(&path, frame.len()).unwrap();
    assert_ne!(replacement.id, original_id);
    assert_eq!(replacement.frame.as_slice(), frame);
    assert_eq!(read_control(&parked, frame.len()).unwrap().id, original_id);
    drop(replacement);

    fs::remove_file(&path).unwrap();
    fs::rename(&parked, &path).unwrap();
    let copy = read_control(&path, frame.len()).unwrap();
    retire_remove_copy(directory.path(), &path, copy, || Err(refused()));
    assert_eq!(read_control(&path, frame.len()).unwrap().id, original_id);
    let copy = read_control(&path, frame.len()).unwrap();
    retire_remove_copy(directory.path(), &path, copy, || Ok(()));
    assert!(!path.try_exists().unwrap());
}

#[test]
fn recovered_first_output_refuses_late_equal_prefix_replacement() {
    use crate::store::persistence::v2_text::io::read_paid_control_prefix;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("head-stage.test");
    let retired = directory.path().join("original-prefix.test");
    let full = b"first output";
    let prefix = &full[..5];
    fs::write(&path, prefix).unwrap();
    let observed = read_paid_control_prefix(&path, full.len()).unwrap();
    let original_id = observed.id;
    fs::rename(&path, &retired).unwrap();
    fs::write(&path, prefix).unwrap();
    assert!(cover_recovery_control(&path, Zeroizing::new(full.to_vec()), Some(observed)).is_err());
    assert_eq!(fs::read(&path).unwrap(), prefix);
    assert!(cover_recovery_control(&path, Zeroizing::new(full.to_vec()), None).is_err());
    assert_eq!(fs::read(&path).unwrap(), prefix);

    fs::remove_file(&path).unwrap();
    fs::rename(&retired, &path).unwrap();
    let observed = read_paid_control_prefix(&path, full.len()).unwrap();
    let covered =
        cover_recovery_control(&path, Zeroizing::new(full.to_vec()), Some(observed)).unwrap();
    assert_eq!(covered.id, original_id);
    assert_eq!(fs::read(&path).unwrap(), full);
}

#[test]
fn governed_add_fence_same_handle_refuses_in_place_edits_and_equal_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(STAGE);
    let parked = directory.path().join("original.held");
    let raw = GovernedAddFenceData {
        context: TextContextIdData::from_bytes([1; 32]),
        parent: TextHeadIdData::from_bytes([2; 32]),
        invite: [3; 32],
        request: [4; 32],
    }
    .seal_data(&[5; 32], &mut ChaCha20Rng::seed_from_u64(6))
    .unwrap();
    fs::write(&path, raw.as_slice()).unwrap();
    let mut original = read_control(&path, FRAME_BYTES).unwrap();
    require_exact_held(&path, &mut original).unwrap();

    let mut changed = raw.to_vec();
    changed[FRAME_BYTES - 1] ^= 1;
    fs::write(&path, changed).unwrap();
    assert!(require_exact_held(&path, &mut original).is_err());
    fs::write(&path, raw.as_slice()).unwrap();
    require_exact_held(&path, &mut original).unwrap();

    fs::rename(&path, &parked).unwrap();
    fs::write(&path, raw.as_slice()).unwrap();
    assert!(require_exact_held(&path, &mut original).is_err());
    fs::remove_file(&path).unwrap();
    fs::rename(&parked, &path).unwrap();
    require_exact_held(&path, &mut original).unwrap();
}
