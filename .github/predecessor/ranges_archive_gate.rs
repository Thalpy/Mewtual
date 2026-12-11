//! Copied alone into the pinned ID13 ActionV1 predecessor checkout.
use catcoms_app::store::{
    ArchiveBootstrapCatalogPolicy, CanonicalFilenameInventoryPolicy, CriticalCatalogReadPool,
    NativeTextJoinedStorage, V2CurrentLayoutPolicy, V2MemberOutboxPolicy,
};
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const SECRET: &[u8] = b"private native registry preparation";
const CAPACITY: usize = 1 << 30;
const CURRENT: &str = "chat-critical-namespaces.bin";
const CLAIM: &str = "chat-critical-namespaces.governance.seed";
const STAGE: &str = "chat-critical-namespaces.replace.tmp";
const SCRATCH: &str = "chat-critical-namespaces.indexed-shared-history.claim";
const MARKER: &str = "chat-critical-namespaces.indexed-shared-history.marker";
const HEAD: &str = "chat-v2-received-history/archive-indexed.head";

fn policy() -> V2CurrentLayoutPolicy {
    V2CurrentLayoutPolicy::new(
        ArchiveBootstrapCatalogPolicy::new(
            CriticalCatalogReadPool::new(CAPACITY).unwrap(),
            CAPACITY,
        )
        .unwrap()
        .with_bootstrap_source_data_read()
        .with_checkpoint_join_execution(2, 10_000)
        .unwrap(),
        CanonicalFilenameInventoryPolicy::new(16, 144 * 1024 * 1024 + 1064).unwrap(),
        CAPACITY,
    )
    .unwrap()
    .with_member_outbox(
        V2MemberOutboxPolicy::new(
            CriticalCatalogReadPool::new(CAPACITY).unwrap(),
            256,
            256 * 1024 * 1024,
            1 << 20,
            1,
            CAPACITY,
        )
        .unwrap(),
    )
    .unwrap()
}

fn root() -> PathBuf {
    PathBuf::from(std::env::var_os("MEWTUAL_RANGES_ARCHIVE_FIXTURES").expect("owned fixture root"))
}

fn fixed_files(path: &Path) -> [Option<Vec<u8>>; 6] {
    [CURRENT, CLAIM, STAGE, MARKER, HEAD, SCRATCH].map(|file| {
        let name = path.join(file);
        match fs::symlink_metadata(&name) {
            Ok(metadata) => {
                assert!(metadata.is_file() && (1..=32 * 1024 * 1024).contains(&metadata.len()));
                Some(fs::read(name).unwrap())
            }
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => panic!("cannot observe {}: {error}", name.display()),
        }
    })
}

fn open(path: &Path, indexed: bool) -> Result<NativeTextJoinedStorage, catcoms_app::AppError> {
    let mut rng = ChaCha20Rng::seed_from_u64(0xe627);
    if indexed {
        NativeTextJoinedStorage::open_for_indexed_native_startup(path, SECRET, &mut rng, policy())
    } else {
        NativeTextJoinedStorage::open_for_native_startup(path, SECRET, &mut rng, policy())
    }
}

#[test]
fn predecessor_opens_actual_id8_and_action_v1() {
    let root = root();
    let id8 = root.join("id8");
    let action = root.join("action-v1");
    let id8_files = fixed_files(&id8);
    assert_eq!(
        id8_files.each_ref().map(Option::is_some),
        [true, false, false, false, false, false]
    );
    let old = open(&id8, false).expect("old ordinary opener must accept actual ID8");
    assert_eq!(old.row_count_data().unwrap(), 0);
    drop(old);
    assert_eq!(fixed_files(&id8), id8_files);

    let action_files = fixed_files(&action);
    assert_eq!(
        action_files.each_ref().map(Option::is_some),
        [true, false, false, true, true, false]
    );
    assert!(
        open(&action, false).is_err(),
        "ordinary startup cannot treat ActionV1 as ID8"
    );
    assert_eq!(fixed_files(&action), action_files);
    let old = open(&action, true).expect("old indexed opener must accept actual ID13 v1");
    assert_eq!(old.row_count_data().unwrap(), 0);
    drop(old);
    assert_eq!(fixed_files(&action), action_files);
    println!("ranges archive predecessor: 2 controls opened");
}

#[test]
fn predecessor_refuses_ranges_on_both_real_openers() {
    let root = root();
    for (case, claim, stage, outputs) in [
        ("claim", true, false, false),
        ("declaration-stage", true, true, true),
        ("selected", false, false, true),
        ("join-stage", false, true, true),
    ] {
        let path = root.join(case);
        let expected = fixed_files(&path);
        assert_eq!(
            expected.each_ref().map(Option::is_some),
            [true, claim, stage, outputs, outputs, false]
        );
        if let Some(frame) = &expected[1] {
            assert!(frame.starts_with(b"RV2-IN-HIST\x02"));
        }
        if let Some(candidate) = &expected[2] {
            assert_ne!(candidate, expected[0].as_ref().unwrap());
        }
        for indexed in [false, true] {
            assert!(
                open(&path, indexed).is_err(),
                "older opener accepted {case} (indexed={indexed})"
            );
            assert_eq!(
                fixed_files(&path),
                expected,
                "older opener changed {case} (indexed={indexed})"
            );
        }
    }
    println!("ranges archive predecessor: 4 fixtures refused by 2 openers");
}
