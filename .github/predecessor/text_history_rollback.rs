//! Copied alone into the pinned main checkout. Exercise its plain vault opener.
use catcoms_app::{store::ServerStore, AppError};
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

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
