//! Independent probe copied alone into the pinned direct-A2 App checkout.
use catcoms_app::store::{
    ArchiveBootstrapCatalogPolicy, ArchiveFounderPolicy, CanonicalFilenameInventoryPolicy,
    CriticalCatalogReadPool, FreshV2TextFounderPolicy, GenesisSeedBudget, NativeTextJoinedRecovery,
    NativeTextJoinedStorage, NativeTextSourcePolicy, NativeTextSourceRetirementStatus,
    NativeUiInvocationBudget, V2CurrentLayoutPolicy, V2MemberOutboxPolicy, V2TextHostPolicy,
};
use catcoms_app::AppError;
use catcoms_crypto::keystore::KeystoreError;
use catcoms_rt::{RequestCancellation, SystemClock};
use catcoms_sync::owner_v2::FounderSnapshotLimits;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use std::{
    fs,
    io::ErrorKind,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64},
        Arc,
    },
    time::Duration,
};

const SECRET: &[u8] = b"native text fixture secret";
const CAPACITY: usize = 1 << 30;
const ROWS: usize = 2;
const CURRENT: &str = "chat-critical-namespaces.bin";
const CLAIM: &str = "chat-critical-namespaces.governance.seed";
const STAGE: &str = "chat-critical-namespaces.replace.tmp";
const PREDECESSOR: &str = "chat-critical-namespaces.rejoin-review-parent.bin";
const MARKER: &str = "chat-critical-namespaces.review-receiver.marker";
const DIRECTORY: &str = "chat-v2-review-received";
const MANIFEST: &str = "chat-v2-review-received/manifest.current";
const SCRATCH: &str = "chat-critical-namespaces.review-receiver.linked-claim";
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

fn catalog_policy() -> V2CurrentLayoutPolicy {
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
            CriticalCatalogReadPool::new(64 * 1024 * 1024).unwrap(),
            256,
            256 * 1024 * 1024,
            1 << 20,
            ROWS,
            CAPACITY,
        )
        .unwrap(),
    )
    .unwrap()
}

fn source_policy() -> NativeTextSourcePolicy {
    const PAYLOAD: usize = 8 * 1024 * 1024;
    const SEALED: usize = PAYLOAD + 64 * 1024;
    let founder = FreshV2TextFounderPolicy::new(
        ArchiveFounderPolicy::new(
            FounderSnapshotLimits::new(SEALED, PAYLOAD, PAYLOAD).unwrap(),
            3,
            CAPACITY as u64,
        )
        .unwrap(),
        GenesisSeedBudget::new(SEALED, PAYLOAD, PAYLOAD, 1024 * 1024, 16 * 1024 * 1024).unwrap(),
        V2TextHostPolicy::new(CAPACITY as u128, 1024 * 1024).unwrap(),
    )
    .unwrap();
    let pool =
        CriticalCatalogReadPool::new(NativeTextSourcePolicy::required_capacity(ROWS).unwrap())
            .unwrap();
    NativeTextSourcePolicy::new(pool, ROWS, founder).unwrap()
}

async fn run_positive_control(ordinary: &Path, expected_row: u64) {
    let original = NativeTextJoinedStorage::open_for_native_startup(
        ordinary,
        SECRET,
        &mut ChaCha20Rng::seed_from_u64(1),
        catalog_policy(),
    )
    .expect("the predecessor accepts the genuine direct A2 vault");
    let (_, old_a1_port) = original.recovered_join_transport_data().unwrap().unwrap();
    let _occupied = TcpListener::bind(("0.0.0.0", old_a1_port)).unwrap();
    let budget = NativeUiInvocationBudget::new(
        CriticalCatalogReadPool::new(NativeUiInvocationBudget::required_capacity()).unwrap(),
    )
    .unwrap();
    let atoms = (
        Arc::new(AtomicU64::new(1)),
        Arc::new(AtomicU64::new(1)),
        Arc::new(AtomicBool::new(false)),
    );
    let (_cancel_owner, signal) = tokio::sync::watch::channel(false);
    let negative = RequestCancellation::new(signal, None);
    let result = original
        .into_native_startup_membership(
            (atoms, None),
            budget.clone(),
            &source_policy(),
            &negative,
            (ChaCha20Rng::seed_from_u64(2), Box::new(SystemClock)),
            (ChaCha20Rng::seed_from_u64(3), Box::new(SystemClock)),
        )
        .expect("the A2 control must recover on its own TCP listener");
    let NativeTextJoinedRecovery::Active(vault, mut sources) = result else {
        panic!("the ordinary control must activate A2, not return a retired A1 owner");
    };
    assert_eq!(vault.row_count_data().unwrap(), 1);
    let authentication = vault
        .prepare_native_authentication(budget.prepare().unwrap())
        .verify(SECRET)
        .unwrap();
    let row = sources
        .prepare_recovered_joined_row(&vault, &authentication)
        .expect("the predecessor must prepare the actual current A2 row");
    assert_eq!(row.id_data(), expected_row);
    drop((row, authentication));
    // The copy names the same A2 listener as the original. Wait for the
    // original owner to drain its TCP transport before opening the copy.
    let mut retirement = sources.prepare_retirement().unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        while retirement.try_retire().unwrap() != NativeTextSourceRetirementStatus::Drained {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the pinned positive control must release its original listener");
}

fn require_absent(root: &Path, name: &str) {
    assert_eq!(
        fs::symlink_metadata(root.join(name)).unwrap_err().kind(),
        ErrorKind::NotFound,
        "{name} has the wrong fixture state in {}",
        root.display()
    );
}

fn require_file(root: &Path, name: &str) {
    let file = fs::symlink_metadata(root.join(name)).unwrap();
    assert!(
        file.is_file() && file.len() > 0,
        "{name} is not a covered file in {}",
        root.display()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn predecessor_refuses_the_linked_cuts() {
    let root =
        PathBuf::from(std::env::var_os("MEWTUAL_LINKED_A2_FIXTURES").expect("head fixture root"));
    let ordinary = root.join("ordinary");
    let expected_row = fs::read_to_string(root.join("replacement-row"))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(expected_row > 1);
    let ordinary_copy = root.join("ordinary-copy");
    let old_current = fs::read(ordinary.join(CURRENT)).unwrap();
    let old_files = OLD_ROLES.map(|name| (name, fs::read(ordinary.join(name)).unwrap()));
    for path in [&ordinary, &ordinary_copy] {
        for name in [CLAIM, STAGE, PREDECESSOR, MARKER, DIRECTORY, SCRATCH] {
            require_absent(path, name);
        }
        assert_eq!(fs::read(path.join(CURRENT)).unwrap(), old_current);
        for (name, bytes) in &old_files {
            assert_eq!(&fs::read(path.join(name)).unwrap(), bytes);
        }
        run_positive_control(path, expected_row).await;
    }
    assert_eq!(fs::read(ordinary.join(CURRENT)).unwrap(), old_current);
    for (name, bytes) in &old_files {
        assert_eq!(&fs::read(ordinary.join(name)).unwrap(), bytes);
    }

    // These are independent expectations from the old-side probe. The
    // fixture producer does not supply its own refusal classification.
    for (case, claim, stage, selected, outputs) in [
        ("claim", true, false, false, false),
        ("stage", true, true, false, true),
        ("selected-with-claim", true, false, true, true),
        ("selected", false, false, true, true),
    ] {
        let path = root.join(case);
        for (name, bytes) in &old_files {
            assert_eq!(&fs::read(path.join(name)).unwrap(), bytes);
        }
        assert_eq!(
            fs::read(path.join(CURRENT)).unwrap() != old_current,
            selected
        );
        for (name, present) in [(CLAIM, claim), (STAGE, stage), (SCRATCH, false)] {
            if present {
                require_file(&path, name);
            } else {
                require_absent(&path, name);
            }
        }
        if outputs {
            assert!(fs::symlink_metadata(path.join(DIRECTORY)).unwrap().is_dir());
            require_file(&path, MARKER);
            require_file(&path, MANIFEST);
            assert_eq!(fs::read(path.join(PREDECESSOR)).unwrap(), old_current);
        } else {
            for name in [PREDECESSOR, MARKER, DIRECTORY] {
                require_absent(&path, name);
            }
        }
        let error = match NativeTextJoinedStorage::open_for_native_startup(
            &path,
            SECRET,
            &mut ChaCha20Rng::seed_from_u64(4),
            catalog_policy(),
        ) {
            Ok(_) => panic!("the pinned predecessor accepted {case}"),
            Err(error) => error,
        };
        // A bare linked claim can reach a different historical seed-key
        // domain. The other cuts must fail the older shape/presence checks.
        assert!(
            matches!(&error, AppError::Invalid(_))
                || (case == "claim"
                    && matches!(&error, AppError::Keystore(KeystoreError::Decrypt))),
            "unrelated predecessor failure for {case}: {error:?}"
        );
    }
    println!("linked rejoin predecessor gate: 6 fixtures checked");
}
