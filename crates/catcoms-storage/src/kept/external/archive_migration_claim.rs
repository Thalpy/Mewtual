//! One private, non-authoritative claim is written only through a new held
//! file. The caller owns the original vault session and source authentication.
use super::*;
use std::io::{Read, Write};

pub const CHAT_ARCHIVE_MIGRATION_CLAIM: &str = "chat-v2-archive-migration-v1.claim";
#[cfg(target_os = "linux")]
const RETIRED_PREFIX: &str = "chat-v2-archive-migration-v1.retired";
const CLAIM_BYTES: usize = 32;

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

/// Cover the exact authenticated commitment in the original held directory.
/// A torn prefix is inert. Its name may be retired and created anew, but no
/// bytes are ever written to the existing file. Mismatches are preserved.
pub fn cover_chat_archive_migration_claim(
    vault: &File,
    expected: &[u8; CLAIM_BYTES],
) -> io::Result<()> {
    if !vault.metadata()?.is_dir() {
        return Err(bad_claim());
    }
    // Check both names before retiring any old bytes. An unrecognized file
    // at either fixed role stops recovery.
    let canonical = existing_claim(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, expected)?;
    #[cfg(target_os = "linux")]
    settle_retired_prefix(vault, expected)?;
    if let Some(canonical) = canonical {
        if canonical.bytes.len() == CLAIM_BYTES {
            sync_claim_file(&canonical.file)?;
            vault.sync_all()?;
            return require_claim(vault, canonical.identity, expected);
        }
        // A matching short prefix is never authority. Retire that name
        // through the same parent and let the fresh proof cover a new file.
        retire_prefix(vault, canonical.identity, &canonical.bytes, expected)?;
        drop(canonical);
        vault.sync_all()?;
    }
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
) -> io::Result<Option<ClaimFile>> {
    let mut file = match open_claim(vault, role, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let (identity, bytes) = read_claim(&mut file)?;
    if !expected.starts_with(&bytes) {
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

#[cfg(target_os = "linux")]
fn retire_prefix(
    vault: &File,
    identity: SessionId,
    bytes: &[u8],
    expected: &[u8; CLAIM_BYTES],
) -> io::Result<()> {
    require_exact_prefix(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, identity, bytes)?;
    // No-replace and a fixed second role preserve any file moved by a
    // concurrent name swap and bound restart residue to one named prefix.
    rustix::fs::renameat_with(
        vault,
        CHAT_ARCHIVE_MIGRATION_CLAIM,
        vault,
        RETIRED_PREFIX,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    require_exact_prefix(vault, RETIRED_PREFIX, identity, bytes)?;
    vault.sync_all()?;
    settle_retired_prefix(vault, expected)
}

#[cfg(target_os = "linux")]
fn settle_retired_prefix(vault: &File, expected: &[u8; CLAIM_BYTES]) -> io::Result<()> {
    let Some(retired) = existing_claim(vault, RETIRED_PREFIX, expected)? else {
        return Ok(());
    };
    if retired.bytes.len() == CLAIM_BYTES {
        return Err(bad_claim());
    }
    require_exact_prefix(vault, RETIRED_PREFIX, retired.identity, &retired.bytes)?;
    rustix::fs::unlinkat(vault, RETIRED_PREFIX, rustix::fs::AtFlags::empty())?;
    vault.sync_all()?;
    if existing_claim(vault, RETIRED_PREFIX, expected)?.is_some() {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
fn require_exact_prefix(vault: &File, role: &str, id: SessionId, bytes: &[u8]) -> io::Result<()> {
    let (found, current) = read_claim(&mut open_claim(vault, role, false)?)?;
    if found != id || current != bytes {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(windows)]
fn retire_prefix(
    vault: &File,
    identity: SessionId,
    bytes: &[u8],
    _expected: &[u8; CLAIM_BYTES],
) -> io::Result<()> {
    require_exact_prefix(vault, CHAT_ARCHIVE_MIGRATION_CLAIM, identity, bytes)?;
    let retired = HeldFolder {
        dir: vault.try_clone()?,
    }
    .remove_session(CHAT_ARCHIVE_MIGRATION_CLAIM, identity)?;
    if !matches!(retired, Verified::Removed { .. }) {
        return Err(bad_claim());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn retire_prefix(
    _vault: &File,
    _identity: SessionId,
    _bytes: &[u8],
    _expected: &[u8; CLAIM_BYTES],
) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
