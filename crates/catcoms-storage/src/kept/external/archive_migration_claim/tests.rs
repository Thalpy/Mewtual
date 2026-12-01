use super::*;

#[cfg(unix)]
fn directory(path: &Path) -> File {
    File::open(path).unwrap()
}

#[cfg(windows)]
fn directory(path: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .unwrap()
}

#[test]
fn chat_archive_migration_claim_uses_the_original_directory_after_name_replacement() {
    let root = tempfile::tempdir().unwrap();
    let named = root.path().join("vault");
    let moved = root.path().join("held-vault");
    fs::create_dir(&named).unwrap();
    let vault = directory(&named);
    fs::rename(&named, &moved).unwrap();
    fs::create_dir(&named).unwrap();
    let foreign = named.join(CHAT_ARCHIVE_MIGRATION_CLAIM);
    fs::write(&foreign, b"unchanged").unwrap();
    let expected = [0x71; CLAIM_BYTES];
    cover_chat_archive_migration_claim(&vault, &expected).unwrap();
    assert_eq!(
        fs::read(moved.join(CHAT_ARCHIVE_MIGRATION_CLAIM)).unwrap(),
        expected
    );
    assert_eq!(fs::read(foreign).unwrap(), b"unchanged");
}

#[test]
fn chat_archive_migration_claim_recreates_a_prefix_and_preserves_linked_and_conflicting_names() {
    let root = tempfile::tempdir().unwrap();
    let vault = directory(root.path());
    let path = root.path().join(CHAT_ARCHIVE_MIGRATION_CLAIM);
    let alias = root.path().join("alias");
    let expected = [0x72; CLAIM_BYTES];
    fs::write(&path, &expected[..17]).unwrap();
    fs::hard_link(&path, &alias).unwrap();
    assert!(cover_chat_archive_migration_claim(&vault, &expected).is_err());
    assert_eq!(fs::read(&alias).unwrap(), &expected[..17]);
    fs::remove_file(alias).unwrap();

    // On Unix an observer may keep reading the old object after its name
    // is retired. The copy must still contain just its original prefix.
    #[cfg(unix)]
    let prefix = File::open(&path).unwrap();
    cover_chat_archive_migration_claim(&vault, &expected).unwrap();
    #[cfg(unix)]
    {
        let mut bytes = Vec::new();
        (&prefix).read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, &expected[..17]);
        assert_ne!(
            session_id(&prefix).unwrap(),
            session_id(&File::open(&path).unwrap()).unwrap()
        );
    }
    assert_eq!(fs::read(&path).unwrap(), expected);
    cover_chat_archive_migration_claim(&vault, &expected).unwrap();
    assert!(cover_chat_archive_migration_claim(&vault, &[0x73; CLAIM_BYTES]).is_err());
    assert_eq!(fs::read(&path).unwrap(), expected);

    #[cfg(target_os = "linux")]
    {
        // Simulate stopping after the canonical prefix was renamed aside.
        fs::remove_file(&path).unwrap();
        let side = root.path().join(RETIRED_PREFIX);
        fs::write(&side, b"foreign").unwrap();
        assert!(cover_chat_archive_migration_claim(&vault, &expected).is_err());
        assert_eq!(fs::read(&side).unwrap(), b"foreign");
        assert!(!path.exists());
        fs::write(&side, &expected[..17]).unwrap();
        cover_chat_archive_migration_claim(&vault, &expected).unwrap();
        assert_eq!(fs::read(path).unwrap(), expected);
        assert!(!side.exists());
    }
}

#[test]
fn chat_archive_migration_claim_retries_the_file_barrier_before_reporting_durable() {
    let root = tempfile::tempdir().unwrap();
    let vault = directory(root.path());
    let path = root.path().join(CHAT_ARCHIVE_MIGRATION_CLAIM);
    let expected = [0x74; CLAIM_BYTES];
    FAIL_NEXT_FILE_SYNC.with(|value| value.set(true));
    assert!(cover_chat_archive_migration_claim(&vault, &expected).is_err());
    assert_eq!(fs::read(&path).unwrap(), expected);
    let original = File::open(&path).unwrap();
    FAIL_NEXT_FILE_SYNC.with(|value| value.set(true));
    assert!(cover_chat_archive_migration_claim(&vault, &expected).is_err());
    cover_chat_archive_migration_claim(&vault, &expected).unwrap();
    assert_eq!(
        session_id(&File::open(&path).unwrap()).unwrap(),
        session_id(&original).unwrap()
    );
}
