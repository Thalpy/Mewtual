//! One private, non-authoritative claim is written only through a new held
//! file. The caller owns the original vault session and source authentication.
use super::*;
use std::io::{Read, Write};

pub const CHAT_ARCHIVE_MIGRATION_CLAIM: &str = "chat-v2-archive-migration-v2.claim";
pub const CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES: usize = 96;
const ARCHIVE_SHADOW: &str = "chat-v2-archive-migration-v2.shadow";
#[cfg(target_os = "linux")]
const RETIRED_CLAIM: &str = "chat-v2-archive-migration-v2.retired";
const CLAIM_BYTES: usize = CHAT_ARCHIVE_MIGRATION_CLAIM_BYTES;

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests;
#[cfg(test)]
thread_local! {
    static FAIL_NEXT_FILE_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct ClaimFile {
    file: File,
    identity: SessionId,
    bytes: Vec<u8>,
}

/// Cover the exact commitment in the caller's original held directory.
/// A matching torn prefix or complete earlier claim authenticated by the
/// caller can be retired while the shadow role is absent. Existing inodes
/// are never written. A refused claim stays available for diagnosis.
pub fn cover_chat_archive_migration_claim(
    vault: &File,
    expected: &[u8; CLAIM_BYTES],
    authenticate_previous: impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<()> {
    if !vault.metadata()?.is_dir() {
        return Err(bad_claim());
    }
    // Check both names before retiring any old bytes. An unrecognized file
    // at either fixed role stops recovery.
    let canonical = existing_claim(
        vault,
        CHAT_ARCHIVE_MIGRATION_CLAIM,
        expected,
        &authenticate_previous,
    )?;
    #[cfg(target_os = "linux")]
    settle_retired_claim(vault, expected, &authenticate_previous)?;
    if let Some(canonical) = canonical {
        if canonical.bytes.as_slice() == expected {
            sync_claim_file(&canonical.file)?;
            vault.sync_all()?;
            return require_claim(vault, canonical.identity, expected);
        }
        require_no_shadow(vault)?;
        retire_claim(vault, &canonical, expected, &authenticate_previous)?;
        drop(canonical);
        vault.sync_all()?;
    }
    require_no_shadow(vault)?;
    let mut file = open_claim(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, true)?;
    let identity = plain_single_link(&file)?;
    file.write_all(expected)?;
    sync_claim_file(&file)?;
    vault.sync_all()?;
    require_claim(vault, identity, expected)
}

fn bad_claim() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "archive migration claim changed",
    )
}

fn existing_claim(
    vault: &File,
    role: &str,
    expected: &[u8; CLAIM_BYTES],
    authenticate_previous: &impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<Option<ClaimFile>> {
    let mut file = match open_claim(vault, role, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let (identity, bytes) = read_claim(&mut file)?;
    if !expected.starts_with(&bytes)
        && !<&[u8; CLAIM_BYTES]>::try_from(bytes.as_slice()).is_ok_and(authenticate_previous)
    {
        return Err(bad_claim());
    }
    Ok(Some(ClaimFile {
        file,
        identity,
        bytes,
    }))
}

fn sync_claim_file(file: &File) -> io::Result<()> {
    #[cfg(test)]
    if FAIL_NEXT_FILE_SYNC.with(|value| value.replace(false)) {
        return Err(io::Error::other(
            "injected migration claim file sync failure",
        ));
    }
    file.sync_all()
}

fn plain_single_link(file: &File) -> io::Result<SessionId> {
    let observed = session_observe(file)?;
    if !observed.regular || observed.links != 1 {
        return Err(bad_claim());
    }
    Ok(observed.id)
}

fn read_claim(file: &mut File) -> io::Result<(SessionId, Vec<u8>)> {
    let identity = plain_single_link(file)?;
    let mut bytes = Vec::with_capacity(CLAIM_BYTES + 1);
    Read::by_ref(file)
        .take((CLAIM_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > CLAIM_BYTES || plain_single_link(file)? != identity {
        return Err(bad_claim());
    }
    Ok((identity, bytes))
}

fn require_claim(
    vault: &File,
    identity: SessionId,
    expected: &[u8; CLAIM_BYTES],
) -> io::Result<()> {
    let (named, bytes) = read_claim(&mut open_claim(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, false)?)?;
    if named != identity || bytes.as_slice() != expected {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(unix)]
fn open_claim(vault: &File, role: &str, create: bool) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let access = if create {
        OFlags::CREATE | OFlags::EXCL
    } else {
        OFlags::empty()
    };
    rustix::fs::openat(vault, role, flags | access, Mode::RUSR | Mode::WUSR)
        .map(File::from)
        .map_err(io::Error::from)
}

#[cfg(windows)]
fn open_claim(vault: &File, role: &str, create: bool) -> io::Result<File> {
    use fs_at::os::windows::OpenOptionsExt;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
    const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    fs_at::OpenOptions::default()
        .create_new(create)
        .desired_access(GENERIC_READ | GENERIC_WRITE)
        .create_options(FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT)
        .open_path_at(vault, role)
}

#[cfg(not(any(unix, windows)))]
fn open_claim(_vault: &File, _role: &str, _create: bool) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(unix)]
fn require_no_shadow(vault: &File) -> io::Result<()> {
    match rustix::fs::statat(vault, ARCHIVE_SHADOW, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => Ok(()),
        Ok(_) => Err(bad_claim()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
fn require_no_shadow(vault: &File) -> io::Result<()> {
    use fs_at::os::windows::OpenOptionsExt;
    const FILE_READ_ATTRIBUTES: u32 = 0x0080;
    match fs_at::OpenOptions::default()
        .desired_access(FILE_READ_ATTRIBUTES)
        .open_path_at(vault, ARCHIVE_SHADOW)
    {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(bad_claim()),
        Err(error) => Err(error),
    }
}

#[cfg(not(any(unix, windows)))]
fn require_no_shadow(_vault: &File) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "linux")]
fn retire_claim(
    vault: &File,
    canonical: &ClaimFile,
    expected: &[u8; CLAIM_BYTES],
    authenticate_previous: &impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<()> {
    require_exact_claim(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, canonical)?;
    // No-replace and a fixed second role preserve any file moved by a
    // concurrent name swap and bound restart residue to one named prefix.
    rustix::fs::renameat_with(
        vault,
        CHAT_ARCHIVE_MIGRATION_CLAIM,
        vault,
        RETIRED_CLAIM,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    require_exact_claim(vault, RETIRED_CLAIM, canonical)?;
    vault.sync_all()?;
    settle_retired_claim(vault, expected, authenticate_previous)
}

#[cfg(target_os = "linux")]
fn settle_retired_claim(
    vault: &File,
    expected: &[u8; CLAIM_BYTES],
    authenticate_previous: &impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<()> {
    let Some(retired) = existing_claim(vault, RETIRED_CLAIM, expected, authenticate_previous)?
    else {
        return Ok(());
    };
    require_no_shadow(vault)?;
    require_exact_claim(vault, RETIRED_CLAIM, &retired)?;
    rustix::fs::unlinkat(vault, RETIRED_CLAIM, rustix::fs::AtFlags::empty())?;
    vault.sync_all()?;
    if existing_claim(vault, RETIRED_CLAIM, expected, authenticate_previous)?.is_some() {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
fn require_exact_claim(vault: &File, role: &str, original: &ClaimFile) -> io::Result<()> {
    let (found, current) = read_claim(&mut open_claim(vault, role, false)?)?;
    if found != original.identity || current != original.bytes {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(windows)]
fn retire_claim(
    vault: &File,
    canonical: &ClaimFile,
    _expected: &[u8; CLAIM_BYTES],
    _authenticate_previous: &impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<()> {
    require_exact_claim(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, canonical)?;
    let retired = HeldFolder {
        dir: vault.try_clone()?,
    }
    .remove_session(CHAT_ARCHIVE_MIGRATION_CLAIM, canonical.identity)?;
    if !matches!(retired, Verified::Removed { .. }) {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn retire_claim(
    _vault: &File,
    _canonical: &ClaimFile,
    _expected: &[u8; CLAIM_BYTES],
    _authenticate_previous: &impl Fn(&[u8; CLAIM_BYTES]) -> bool,
) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
