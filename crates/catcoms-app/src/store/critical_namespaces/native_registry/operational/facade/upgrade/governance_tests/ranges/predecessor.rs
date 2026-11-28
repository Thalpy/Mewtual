//! Owned real-file fixtures for the old ID13 ActionV1 executable.
use super::*;
use crate::store::persistence::governance_layout::joined::indexed_history_declaration::set_indexed_final_selection_cut_for_test;
use catcoms_storage::kept::session_id;
use std::io::ErrorKind;
use std::path::PathBuf;

const CONTROLS: [&str; 2] = ["id8", "action-v1"];
const RANGES: [&str; 4] = ["claim", "declaration-stage", "selected", "join-stage"];

fn fixture_root() -> PathBuf {
    let root = PathBuf::from(
        std::env::var_os("MEWTUAL_RANGES_ARCHIVE_FIXTURES").expect("owned fixture root"),
    );
    assert!(root.is_absolute());
    root
}

fn require_absent(path: &Path) {
    assert_eq!(
        fs::symlink_metadata(path).unwrap_err().kind(),
        ErrorKind::NotFound,
        "{} must be absent",
        path.display(),
    );
}

#[cfg(test)]
fn observe(path: &Path) -> fs::File {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // The exact object remains open through the real Stage rename.
        options.share_mode(0x1 | 0x2 | 0x4);
    }
    options.open(path).unwrap()
}

fn selected_action() -> SignedAction {
    signed(
        71,
        Body::Create {
            text: "original retained by the selected ranges archive".into(),
            reply_to: None,
        },
    )
}

fn require_covered(path: &Path) {
    let metadata = fs::symlink_metadata(path).unwrap();
    assert!(metadata.is_file() && metadata.len() > 0);
}

#[test]
#[ignore = "writes the isolated RangesV2 corpus for the pinned older executable"]
#[cfg(test)]
fn generate() {
    let root = fixture_root();
    fs::create_dir(&root).unwrap();
    for (index, name) in CONTROLS.into_iter().chain(RANGES).enumerate() {
        let path = root.join(name);
        fs::create_dir(&path).unwrap();
        let seed = 0xe620 + index as u64;
        if name == "join-stage" {
            // A real ordinary checkpoint JOIN writer covers this successor
            // under an already selected range mount. It has no ID13 claim.
            let exact =
                super::super::indexed_join::staged(&path, IndexedArchiveFormat::RangesV2, seed);
            assert_eq!(fs::read(path.join(Slot::Stage.name())).unwrap(), exact);
            require_absent(&path.join(governance::GOVERNANCE_SEED));
            continue;
        }
        let mut rng = ChaCha20Rng::seed_from_u64(seed);
        let mut upgrade = base(&path, &mut rng);
        let current = path.join(Slot::Current.name());
        let original = fs::read(&current).unwrap();
        let stage = path.join(Slot::Stage.name());
        let claim = path.join(governance::GOVERNANCE_SEED);
        let marker = path.join(INDEXED_MARKER_NAME);
        let head = path.join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
        match name {
            "claim" | "declaration-stage" => {
                let has_stage = name == "declaration-stage";
                let pause = path.join("chat-critical-namespaces.rejoin.stage");
                if has_stage {
                    // A complete synced Stage is still owned by its claim.
                    // The real final gate refuses the temporary competing cut.
                    let pause = pause.clone();
                    set_indexed_final_selection_cut_for_test(Box::new(move || {
                        fs::write(pause, b"pause only at the exact declaration Stage").unwrap();
                    }));
                } else {
                    interrupt_after_indexed_claim_for_test();
                }
                assert!(upgrade.retry_with_indexed_ranges(&mut rng).is_err());
                assert_eq!(fs::read(&current).unwrap(), original);
                require_covered(&claim);
                assert!(fs::read(&claim).unwrap().starts_with(b"RV2-IN-HIST\x02"));
                for role in [&stage, &marker, &head] {
                    if has_stage {
                        require_covered(role);
                    } else {
                        require_absent(role);
                    }
                }
                if has_stage {
                    fs::remove_file(pause).unwrap();
                }
            }
            "id8" | "action-v1" | "selected" => {
                if name == "action-v1" {
                    upgrade.retry_with_indexed_history(&mut rng).unwrap();
                } else if name == "selected" {
                    upgrade.retry_with_indexed_ranges(&mut rng).unwrap();
                }
                let vault = upgrade.into_vault().ok().unwrap();
                assert_eq!(vault.row_count_data().unwrap(), 0);
                drop(vault);
                if name == "selected" {
                    let selected = open(&path).unwrap();
                    // Populate the actual selected archive. This tests exact
                    // signed storage, without claiming a live member source.
                    save(
                        selected.actual_store_for_test().unwrap(),
                        &selected_action(),
                        &mut rng,
                    );
                }
                continue;
            }
            _ => unreachable!("the fixture family is closed"),
        }
        require_absent(&path.join(CLAIM_STAGE_NAME));
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 6);
    println!("ranges archive predecessor fixtures: 6 written");
}

#[test]
#[ignore = "reopens exact RangesV2 fixtures after the pinned older executable"]
fn recover() {
    let root = fixture_root();
    for name in RANGES {
        let path = root.join(name);
        let current_path = path.join(Slot::Current.name());
        let stage_path = path.join(Slot::Stage.name());
        let claim_path = path.join(governance::GOVERNANCE_SEED);
        let marker_path = path.join(INDEXED_MARKER_NAME);
        let head_path = path.join(DIRECTORY_NAME).join(INDEXED_HEAD_NAME);
        let original = fs::read(&current_path).unwrap();
        let claim =
            matches!(name, "claim" | "declaration-stage").then(|| fs::read(&claim_path).unwrap());
        let selected_input = match name {
            "declaration-stage" | "join-stage" => Some(&stage_path),
            "selected" => Some(&current_path),
            _ => None,
        };
        let selected_input = selected_input.map(|file| (observe(file), fs::read(file).unwrap()));
        let held_outputs = (name != "claim").then(|| {
            [&marker_path, &head_path].map(|file| (file, observe(file), fs::read(file).unwrap()))
        });
        let recovered = open(&path).unwrap(); // NeverRng, even at the two repair cuts.
        assert_eq!(recovered.row_count_data().unwrap(), 0);
        let store = recovered.actual_store_for_test().unwrap();
        store
            .require_mounted_indexed_history_format(IndexedArchiveFormat::RangesV2)
            .unwrap();
        let selected = fs::read(&current_path).unwrap();
        if let Some(claim) = claim {
            let key = zeroize::Zeroizing::new(store.keys.db_key().unwrap());
            let seed =
                AuthenticatedArchiveSeed::open_for(IndexedArchiveFormat::RangesV2, &key, &claim)
                    .unwrap();
            assert_eq!(seed.original_catalog().unwrap(), original);
            assert_ne!(selected, original);
        }
        if let Some((file, bytes)) = selected_input {
            assert_eq!(
                session_id(&observe(&current_path)).unwrap(),
                session_id(&file).unwrap()
            );
            assert_eq!(selected, bytes);
        }
        if let Some(outputs) = held_outputs {
            for (path, file, bytes) in outputs {
                assert_eq!(
                    session_id(&observe(path)).unwrap(),
                    session_id(&file).unwrap()
                );
                assert_eq!(fs::read(path).unwrap(), bytes);
            }
        } else {
            require_covered(&marker_path);
            require_covered(&head_path);
        }
        if name == "selected" {
            let action = selected_action();
            let archived = store
                .read_selected_shared_history_record(scope(store), action.id())
                .unwrap()
                .unwrap();
            assert_eq!(archived.original.original_bytes(), action.encode());
        }
        for file in [stage_path, claim_path, path.join(CLAIM_STAGE_NAME)] {
            require_absent(&file);
        }
    }
    println!("ranges archive predecessor fixtures: 4 recovered");
}
