//! Atomic, race-aware configuration file writes.
//!
//! A new file is written to a temporary name created with `O_EXCL` in the same directory, synced,
//! and moved into place with `renameat2(RENAME_NOREPLACE)`, so an existing file is never
//! overwritten by a "create". A replacement first proves the current file is still exactly the
//! reviewed one (regular, user-owned, same SHA-256), then renames the synced temporary file over
//! it. Every step is relative to a parent directory pinned by a no-follow descriptor. The check and
//! the replacing rename are separate system calls; the window between them is not atomic, and a
//! change inside it is the only one this cannot detect.

use sha2::{Digest, Sha256};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::io::FromRawFd;
use std::path::Path;

use crate::fs_ops::directory_fd;

/// What the target must be right before it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// The target must not exist.
    Absent,
    /// The target must be a regular user-owned file with this SHA-256 (hex).
    Content(String),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn uid() -> u32 {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }
}

fn cstring(bytes: &[u8]) -> io::Result<CString> {
    CString::new(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

/// Read a regular, user-owned file without following a symbolic link, bounded in size.
pub fn read_regular_file(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let dir = directory_fd(parent)?;
    let c_name = cstring(name.as_bytes())?;
    // SAFETY: openat relative to a pinned directory with a single-component name.
    let fd = unsafe {
        libc::openat(
            dir.fd(),
            c_name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fresh descriptor owned by the File.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "not a regular file owned by the current user",
        ));
    }
    if meta.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }
    let mut buffer = Vec::with_capacity(meta.len() as usize);
    Read::by_ref(&mut file)
        .take(limit + 1)
        .read_to_end(&mut buffer)?;
    Ok(buffer)
}

/// Write `contents` to `target` according to `expected`. The parent directory must already exist,
/// be reachable without symbolic links and belong to the current user.
pub fn write_atomic(
    target: &Path,
    contents: &[u8],
    mode: u32,
    expected: &Expected,
) -> io::Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent"))?;
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let dir = directory_fd(parent)?;
    let dir_meta = {
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: fstat on a pinned descriptor.
        if unsafe { libc::fstat(dir.fd(), &mut stat) } != 0 {
            return Err(io::Error::last_os_error());
        }
        stat
    };
    if dir_meta.st_uid != uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "target directory is not owned by the current user",
        ));
    }
    let c_name = cstring(name.as_bytes())?;

    // A new file gets `mode`; a replacement keeps the permission bits of the file it replaces
    // (never set-id or sticky bits), so a private file never becomes readable by others.
    let mut final_mode = mode & 0o777;
    // Owner and group of the replaced file; root keeps them (an ordinary user cannot change them).
    let mut final_owner: Option<(libc::uid_t, libc::gid_t)> = None;
    if let Expected::Content(hash) = expected {
        let current = read_regular_file(target, 16 * 1024 * 1024)?;
        if &sha256_hex(&current) != hash {
            return Err(io::Error::other(
                "the file changed since it was reviewed; nothing was written",
            ));
        }
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: fstatat relative to the pinned directory, without following a link.
        if unsafe {
            libc::fstatat(
                dir.fd(),
                c_name.as_ptr(),
                &mut stat,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        final_mode = stat.st_mode & 0o777;
        final_owner = Some((stat.st_uid, stat.st_gid));
    }

    // Temporary file next to the target, created exclusively.
    let temp_name = format!(
        ".{}.tuxmaid-{}",
        name.to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    );
    let c_temp = cstring(temp_name.as_bytes())?;
    // SAFETY: openat with O_EXCL on a pinned directory.
    let fd = unsafe {
        libc::openat(
            dir.fd(),
            c_temp.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let remove_temp = || {
        // SAFETY: unlink of the temporary name this function created.
        unsafe {
            libc::unlinkat(dir.fd(), c_temp.as_ptr(), 0);
        }
    };
    // SAFETY: fresh descriptor owned by the File.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    // The temporary file starts private and gets its final mode exactly, whatever the umask.
    // SAFETY: fchmod on the descriptor this function owns.
    let chmod = if unsafe { libc::fchmod(fd, final_mode as libc::mode_t) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    };
    // SAFETY: fchown on the descriptor this function owns.
    let chmod = chmod.and_then(|()| match final_owner {
        Some((uid, gid)) if unsafe { libc::geteuid() } == 0 => {
            if unsafe { libc::fchown(fd, uid, gid) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
        _ => Ok(()),
    });
    if let Err(error) = chmod
        .and_then(|()| file.write_all(contents))
        .and_then(|()| file.sync_all())
    {
        drop(file);
        remove_temp();
        return Err(error);
    }
    drop(file);

    // SAFETY: renames between names relative to the same pinned directory.
    let result = unsafe {
        match expected {
            Expected::Absent => libc::syscall(
                libc::SYS_renameat2,
                dir.fd(),
                c_temp.as_ptr(),
                dir.fd(),
                c_name.as_ptr(),
                libc::RENAME_NOREPLACE,
            ) as libc::c_int,
            Expected::Content(_) => {
                libc::renameat(dir.fd(), c_temp.as_ptr(), dir.fd(), c_name.as_ptr())
            }
        }
    };
    if result != 0 {
        let error = io::Error::last_os_error();
        remove_temp();
        return Err(error);
    }
    // SAFETY: fsync on the pinned directory makes the rename durable.
    unsafe {
        libc::fsync(dir.fd());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().expect("fixture")
    }

    fn canonical(dir: &tempfile::TempDir) -> std::path::PathBuf {
        std::fs::canonicalize(dir.path()).unwrap()
    }

    #[test]
    fn a_replacement_keeps_the_permissions_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("private.desktop");
        std::fs::write(&target, b"reviewed").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(
            &target,
            b"new",
            0o644,
            &Expected::Content(sha256_hex(b"reviewed")),
        )
        .expect("replace");
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o7777;
        assert_eq!(
            mode, 0o600,
            "a private file must not become readable by others"
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn a_create_never_overwrites_an_existing_file() {
        let dir = root();
        let target = canonical(&dir).join("a.desktop");
        std::fs::write(&target, b"original").unwrap();
        let error = write_atomic(&target, b"new", 0o644, &Expected::Absent).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        // No temporary file is left behind.
        assert_eq!(std::fs::read_dir(canonical(&dir)).unwrap().count(), 1);
    }

    #[test]
    fn a_replacement_requires_the_reviewed_content() {
        let dir = root();
        let target = canonical(&dir).join("hosts");
        std::fs::write(&target, b"reviewed").unwrap();
        let reviewed = sha256_hex(b"reviewed");
        std::fs::write(&target, b"changed behind our back").unwrap();
        let error =
            write_atomic(&target, b"new", 0o644, &Expected::Content(reviewed.clone())).unwrap_err();
        assert!(error.to_string().contains("changed since it was reviewed"));
        assert_eq!(std::fs::read(&target).unwrap(), b"changed behind our back");

        std::fs::write(&target, b"reviewed").unwrap();
        write_atomic(&target, b"new", 0o644, &Expected::Content(reviewed)).expect("replace");
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(canonical(&dir)).unwrap().count(), 1);
    }

    #[test]
    fn a_symlinked_target_is_never_read_or_replaced() {
        let dir = root();
        let base = canonical(&dir);
        let real = base.join("real");
        std::fs::write(&real, b"secret").unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(read_regular_file(&link, 1024).is_err());
        let error = write_atomic(
            &link,
            b"x",
            0o644,
            &Expected::Content(sha256_hex(b"secret")),
        );
        assert!(error.is_err());
        assert_eq!(std::fs::read(&real).unwrap(), b"secret");
    }
}
