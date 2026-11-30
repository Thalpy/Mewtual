//! Copied alone into pinned main. Exercise its legacy vault and TCP paths.
use catcoms_app::{channel_id, spawn, store::ServerStore, AppError, Server};
use catcoms_mls::MlsDevice;
use catcoms_net::MeshService;
use catcoms_rt::{Clock, OsCryptoRng, PeerId, SystemClock};
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

const SECRET: &[u8] = b"native text fixture secret";
const UNSUPPORTED: &str = "critical vault metadata is unavailable or unsupported";

fn inventory(root: &Path) -> BTreeMap<PathBuf, Option<blake3::Hash>> {
    let mut result = BTreeMap::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_path_buf();
            let kind = entry.file_type().unwrap();
            let digest = if kind.is_dir() {
                directories.push(path);
                None
            } else {
                assert!(kind.is_file(), "fixture must contain only ordinary names");
                Some(blake3::hash(&fs::read(path).unwrap()))
            };
            assert!(result.insert(name, digest).is_none());
        }
    }
    result
}

#[test]
fn pinned_main_refuses_populated_text_history_and_preserves_files() {
    let path = PathBuf::from(
        std::env::var_os("MEWTUAL_TEXT_ROLLBACK_VAULT").expect("closed holder's fixture path"),
    );
    assert!(path.is_absolute() && path.is_dir());
    assert!(path.join("chat-critical-namespaces.bin").is_file());

    // A separate legacy control at a longer sibling path checks the same
    // opener while ruling out a pathname bound as the cause of refusal.
    let control = path.with_file_name("legacy-rollback-control");
    fs::create_dir(&control).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(0xe519);
    let bytes = br#"{"rollbackControl":true}"#;
    let legacy = ServerStore::open(&control, SECRET, &mut rng).unwrap();
    legacy.save_ui_state(bytes, &mut rng).unwrap();
    drop(legacy);
    let reopened = ServerStore::open(&control, SECRET, &mut rng).unwrap();
    assert_eq!(reopened.load_ui_state().unwrap().as_slice(), bytes);
    drop(reopened);

    let before = inventory(&path);
    let refusal = ServerStore::open(&path, SECRET, &mut rng)
        .err()
        .expect("pinned main must refuse a populated Chat V2 vault");
    assert!(matches!(refusal, AppError::Invalid(ref reason) if reason == UNSUPPORTED));
    assert_eq!(
        inventory(&path),
        before,
        "the refusal changed the holder vault"
    );
    println!("pinned main refused populated Text Chat V2 and preserved its files");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pinned_main_rejects_text_v2_kinds_and_serves_legacy_chat() {
    let directory = PathBuf::from(
        std::env::var_os("MEWTUAL_TEXT_COMPAT_DIRECTORY").expect("isolated TCP fixture directory"),
    );
    assert!(directory.is_absolute() && directory.is_dir());
    timeout(Duration::from_secs(50), async {
        let (mesh, identity) =
            MeshService::new_tcp(Some("/ip4/127.0.0.1/tcp/0".parse().unwrap()), &[]).unwrap();
        let address = mesh.next_listen_addr().await.unwrap();
        let endpoint = format!("{address}/p2p/{identity}");
        let general = channel_id("general");
        let mut legacy = Server::found(
            mesh,
            MlsDevice::generate().unwrap(),
            OsCryptoRng,
            Box::new(SystemClock),
            "pinned legacy founder",
        )
        .unwrap();
        legacy.subscribe_control().await.unwrap();
        let (legacy, _events, _task) = spawn(legacy);
        legacy.open_channel(general).await;
        legacy
            .publish_self_record(vec![address.to_string()], 65_536)
            .await;
        let invite = legacy
            .mint_invite([49; 16], u64::MAX, vec![endpoint])
            .await
            .unwrap();
        assert_eq!(legacy.member_count().await, 1);
        assert!(legacy.messages(general).await.is_empty());
        let mode = legacy.group_mode().await.unwrap();
        fs::write(directory.join("invite.next"), invite).unwrap();
        fs::rename(directory.join("invite.next"), directory.join("invite.raw")).unwrap();

        // The candidate observes all four terminal outcomes before allowing
        // ordinary Join. These reads query the same legacy App actor.
        while !directory.join("text-v2-probes-finished").is_file() {
            SystemClock.sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(legacy.member_count().await, 1);
        assert!(legacy.messages(general).await.is_empty());
        assert_eq!(legacy.group_mode().await.unwrap(), mode);
        fs::write(directory.join("legacy-ready"), []).unwrap();

        let sent = directory.join("legacy-message.raw");
        while !sent.is_file() {
            SystemClock.sleep(Duration::from_millis(10)).await;
        }
        let sent = fs::read(sent).unwrap();
        let (peer, expected_id) = sent.split_at(32);
        legacy
            .catch_up(PeerId::new(peer.try_into().unwrap()), general)
            .await;
        loop {
            let messages = legacy.messages(general).await;
            if let Some(message) = messages.first() {
                assert_eq!(messages.len(), 1);
                assert_eq!(message.text, "mixed-version legacy chat control");
                assert_eq!(message.id.as_bytes(), expected_id);
                assert_eq!(legacy.member_count().await, 2);
                assert_eq!(legacy.group_mode().await.unwrap(), mode);
                break;
            }
            SystemClock.sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("pinned main processed the reserved requests and real legacy chat");
    println!("pinned main rejected Text Chat V2 traffic and received legacy chat");
}
