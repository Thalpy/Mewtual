//! Genuine native A2 donor and round trip for the pinned older App reader.
use super::*;
use catcoms_app::store::NativeTextJoinedStorage;
use catcoms_storage::kept::session_id;
use std::{fs, io::ErrorKind};

const CURRENT: &str = "chat-critical-namespaces.bin";
const PREDECESSOR: &str = "chat-critical-namespaces.rejoin-review-parent.bin";
const OUTPUTS: [&str; 3] = [
    PREDECESSOR,
    "chat-critical-namespaces.review-receiver.marker",
    "chat-v2-review-received/manifest.current",
];
const OLD_ROLES: [&str; 8] = [
    "chat-critical-namespaces.rejoin-attempt.bin",
    "chat-critical-namespaces.rejoin-pending.bin",
    "chat-critical-namespaces.rejoin-received.bin",
    "chat-critical-namespaces.rejoin-welcome-attempt.bin",
    "chat-critical-namespaces.rejoin-outcome.bin",
    "chat-critical-namespaces.rejoin-initial-prefix.bin",
    "chat-critical-namespaces.rejoin-native-index.bin",
    "chat-critical-namespaces.joined-pin.index",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    Claim,
    Stage,
    Selected,
}

impl Cut {
    fn directory(self) -> &'static str {
        match self {
            Self::Claim => "claim",
            Self::Stage => "stage",
            Self::Selected => "selected",
        }
    }
}

const CUTS: [Cut; 3] = [Cut::Claim, Cut::Stage, Cut::Selected];

pub(super) fn fixture_root() -> PathBuf {
    let root = PathBuf::from(
        std::env::var_os("MEWTUAL_LINKED_A2_FIXTURES").expect("isolated predecessor fixtures"),
    );
    assert!(root.is_absolute() && root.is_dir());
    root
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the pinned predecessor compatibility harness"]
async fn generate() {
    assert!(fs::read_dir(fixture_root()).unwrap().next().is_none());
    native_text_membership_removal_reopen(MembershipAfterRemove::RejoinLinkedPredecessor).await;
    assert_eq!(fs::read_dir(fixture_root()).unwrap().count(), 5);
    println!("linked rejoin predecessor fixtures: 4 written");
}

fn absent(path: &Path) {
    assert_eq!(
        fs::symlink_metadata(path).unwrap_err().kind(),
        ErrorKind::NotFound,
        "{} must be absent",
        path.display()
    );
}

/// Copy the fully drained original before creating any linked transaction.
/// Each copy gets its own physical proof when the real writer starts.
fn copy_closed_tree(source: &Path, destination: &Path, depth: usize, remaining: &mut usize) {
    assert!(depth <= 12);
    fs::create_dir(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        *remaining = remaining.checked_sub(1).expect("bounded fixture tree");
        let kind = entry.file_type().unwrap();
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_closed_tree(&entry.path(), &target, depth + 1, remaining);
        } else {
            assert!(kind.is_file());
            assert!(entry.metadata().unwrap().len() <= 32 * 1024 * 1024);
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

pub(super) fn export(original: &Path, caller: &catcoms_rt::RequestCancellation, expected_row: u64) {
    let root = fixture_root();
    assert_eq!(original, root.join("ordinary"));
    // The donor router and its TCP owner have fully drained. Check that
    // here, then release the lock before copying its file on Windows.
    drop(catcoms_storage::vault::acquire_vault_session(original).unwrap());
    let current = fs::read(original.join(CURRENT)).unwrap();
    for cut in CUTS {
        let path = root.join(cut.directory());
        copy_closed_tree(original, &path, 0, &mut 256);
        let cover = || {
            NativeTextJoinedStorage::open_for_native_startup(
                &path,
                SECRET.as_bytes(),
                &mut OsCryptoRng,
                boot::current_policy().unwrap(),
            )
            .expect("authenticate the closed direct catalog copy")
            .cover_linked_review_before_native_startup(
                caller,
                (OsCryptoRng, Box::new(SystemClock)),
                (OsCryptoRng, Box::new(SystemClock)),
                &mut OsCryptoRng,
            )
        };
        if cut == Cut::Selected {
            cover().unwrap();
            assert_ne!(fs::read(path.join(CURRENT)).unwrap(), current);
            assert_eq!(fs::read(path.join(PREDECESSOR)).unwrap(), current);
            absent(&path.join(LINKED_REVIEW_CLAIM));
            absent(&path.join(LINKED_CATALOG_STAGE));
        } else {
            let (result, reached) = match cut {
                Cut::Claim => {
                    NativeTextJoinedStorage::with_linked_review_claim_fault_for_test(cover)
                }
                Cut::Stage => {
                    NativeTextJoinedStorage::with_linked_review_stage_fault_for_test(cover)
                }
                Cut::Selected => unreachable!(),
            };
            assert!(reached, "reached the real synced cut {}", cut.directory());
            assert!(matches!(result, Err(catcoms_app::AppError::Io(_))));
            assert_eq!(fs::read(path.join(CURRENT)).unwrap(), current);
            assert!(path.join(LINKED_REVIEW_CLAIM).is_file());
            if cut == Cut::Claim {
                for output in OUTPUTS {
                    absent(&path.join(output));
                }
                absent(&path.join(LINKED_CATALOG_STAGE));
            } else {
                assert!(path.join(LINKED_CATALOG_STAGE).is_file());
                assert_eq!(fs::read(path.join(PREDECESSOR)).unwrap(), current);
            }
        }
        absent(&path.join(LINKED_REVIEW_SCRATCH));
        drop(catcoms_storage::vault::acquire_vault_session(&path).unwrap());
    }
    fs::write(root.join("replacement-row"), expected_row.to_string()).unwrap();
}

fn observe(path: &Path) -> fs::File {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Hold the native identity without preventing the real Stage rename.
        options.share_mode(0x1 | 0x2 | 0x4);
    }
    options.open(path).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the pinned predecessor compatibility harness"]
async fn recover() {
    let root = fixture_root();
    let ordinary = root.join("ordinary");
    let old_current = fs::read(ordinary.join(CURRENT)).unwrap();
    let original = NativeTextJoinedStorage::open_for_native_startup(
        &ordinary,
        SECRET.as_bytes(),
        &mut OsCryptoRng,
        boot::current_policy().unwrap(),
    )
    .unwrap();
    let (_, old_port) = original.recovered_join_transport_data().unwrap().unwrap();
    drop(original);
    let _old_port = std::net::TcpListener::bind(("0.0.0.0", old_port)).unwrap();
    let expected = fs::read_to_string(root.join("replacement-row"))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let old_files = OLD_ROLES.map(|name| (name, fs::read(ordinary.join(name)).unwrap()));
    for cut in CUTS {
        let path = root.join(cut.directory());
        let previous = match cut {
            Cut::Claim => None,
            Cut::Stage => Some(LINKED_CATALOG_STAGE),
            Cut::Selected => Some(CURRENT),
        }
        .map(|name| {
            (
                observe(&path.join(name)),
                fs::read(path.join(name)).unwrap(),
            )
        });
        let preserved_outputs = (cut != Cut::Claim)
            .then(|| OUTPUTS.map(|name| (name, fs::read(path.join(name)).unwrap())));

        let (desktop, window, queue) = app(path.clone(), None, true);
        *desktop
            .state::<AppState>()
            .native_text
            .review_layout_fixture
            .lock()
            .unwrap() = ReviewLayoutFixture::LinkedRejoin;
        unlock_current(&desktop, &window, &queue).await;
        let resume = resume_request(&window);
        run(&queue).await;
        let resumed = found_value(resume.await.unwrap());
        let [active] = resumed["servers"].as_array().unwrap().as_slice() else {
            panic!("the recovered catalog must activate exactly one replacement row");
        };
        assert_eq!(active["server"].as_u64(), Some(expected));
        let reviewed = command_value_after_busy(
            &window,
            &queue,
            "get_message_page",
            history::BUSY,
            removal_history_args(active, serde_json::json!({"reviewedAfter": null})),
        )
        .await;
        assert_eq!(reviewed["scope"], "reviewed-archive-index");
        assert_eq!(reviewed["status"], "current");
        assert_eq!(reviewed["ids"], serde_json::json!([]));

        let current = path.join(CURRENT);
        assert_ne!(fs::read(&current).unwrap(), old_current);
        assert_eq!(fs::read(path.join(PREDECESSOR)).unwrap(), old_current);
        if let Some((file, bytes)) = previous {
            assert_eq!(
                session_id(&observe(&current)).unwrap(),
                session_id(&file).unwrap()
            );
            assert_eq!(fs::read(&current).unwrap(), bytes);
        }
        if let Some(outputs) = preserved_outputs {
            for (name, bytes) in outputs {
                assert_eq!(fs::read(path.join(name)).unwrap(), bytes);
            }
        }
        for (name, bytes) in &old_files {
            assert_eq!(&fs::read(path.join(name)).unwrap(), bytes);
        }
        for name in [
            LINKED_REVIEW_CLAIM,
            LINKED_CATALOG_STAGE,
            LINKED_REVIEW_SCRATCH,
        ] {
            absent(&path.join(name));
        }
        let state = desktop.state::<AppState>();
        let close = register_vault_close(&state).await.unwrap();
        sources::close_server_rows(&state, &SystemClock)
            .await
            .unwrap();
        drop((close, state, window));
        drop(desktop);
    }
    println!("linked rejoin predecessor fixtures: 3 recovered");
}
