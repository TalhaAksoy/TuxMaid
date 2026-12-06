//! freedesktop.org Trash (Trash specification 1.0).
//!
//! # Layout
//!
//! - Home trash: `$XDG_DATA_HOME/Trash/{files,info}` (default `~/.local/share/Trash`).
//! - Other filesystems: `$topdir/.Trash/$uid/{files,info}` when `$topdir/.Trash` is a real,
//!   sticky directory, otherwise `$topdir/.Trash-$uid/{files,info}`.
//!
//! # Move protocol
//!
//! 1. The source parent, `files/` and `info/` are pinned by no-follow directory descriptors.
//! 2. A name is **reserved** by creating `info/<name>.trashinfo` with `O_CREAT | O_EXCL |
//!    O_NOFOLLOW`, so two movers can never claim the same name.
//! 3. The item is moved with `renameat2(..., RENAME_NOREPLACE)` into `files/<name>`; an existing
//!    `files/<name>` (an orphan without info) makes the kernel refuse, the reservation is withdrawn
//!    and the next name is tried.
//! 4. The moved object's device and inode are compared with the source's, and the source name must
//!    be gone.
//!
//! A cross-filesystem move (`EXDEV`) or a filesystem without `RENAME_NOREPLACE` support (`EINVAL`)
//! is an error. TuxMaid never falls back to copy-and-delete or to permanent deletion: if no Trash
//! on the item's own filesystem can be used, nothing is moved.
//!
//! Btrfs subvolumes report their own device number. An item on a subvolume that is neither the
//! home Trash's subvolume nor the top of a mount therefore has no usable Trash and is refused
//! with that reason, instead of being moved across subvolumes.
//!
//! The optional `directorysizes` cache of the specification is not maintained.

use std::ffi::{CStr, CString, OsStr};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::io::{FromRawFd, RawFd};
use std::path::{Path, PathBuf};

use crate::fs_ops::directory_fd;
use crate::safety::{PathSafety, PathSafetyError};

/// Upper bound on name attempts before a move is refused.
const MAX_NAME_ATTEMPTS: u32 = 10_000;
/// Longest file name most Linux filesystems accept.
const NAME_MAX: usize = 255;
const TRASHINFO_SUFFIX: &str = ".trashinfo";

/// Where a Trash directory lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrashKind {
    /// `$XDG_DATA_HOME/Trash`; `Path=` entries are absolute.
    Home,
    /// A per-mount Trash below `topdir`; `Path=` entries are relative to `topdir`.
    TopDir { topdir: PathBuf },
}

/// One usable Trash directory with its `files` and `info` children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashDir {
    pub root: PathBuf,
    pub files: PathBuf,
    pub info: PathBuf,
    pub kind: TrashKind,
    /// Device of `files/`; only items on this device can be moved into it.
    pub device: u64,
    /// `(device, inode)` of `files/` and `info/` as they were checked. The descriptors a move
    /// pins must name these very directories.
    files_identity: (u64, u64),
    info_identity: (u64, u64),
}

/// The result of one successful Trash move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashedItem {
    pub original_path: PathBuf,
    /// `<trash>/files/<name>`.
    pub files_path: PathBuf,
    /// `<trash>/info/<name>.trashinfo`.
    pub info_path: PathBuf,
    pub device: u64,
    pub inode: u64,
}

fn uid() -> u32 {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }
}

fn permission(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message.into())
}

/// The home Trash root, `$XDG_DATA_HOME/Trash`, without touching the filesystem.
pub fn home_trash_root() -> Option<PathBuf> {
    tuxmaid_linux::xdg::data_home().map(|data| data.join("Trash"))
}

/// Create (if missing) and verify one private directory of a Trash.
///
/// The directory must end up a real directory owned by the current user. A symlink or a foreign
/// owner fails closed. New directories are created with mode `0700`.
fn ensure_private_directory(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid() {
                return Err(permission(format!(
                    "Trash directory must be a real directory owned by the current user: {}",
                    path.display()
                )));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut builder = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(path) {
                Ok(()) => {}
                // Another mover (a second TuxMaid, a file manager) created it first: verify what
                // is there exactly as if it had existed all along.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
            let meta = std::fs::symlink_metadata(path)?;
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid() {
                return Err(permission(format!(
                    "Trash directory changed while it was created: {}",
                    path.display()
                )));
            }
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

fn reject_symlink_ancestors(path: &Path) -> io::Result<()> {
    PathSafety::reject_symlink_ancestors(path).map_err(|error| permission(error.to_string()))
}

fn finish_trash_dir(root: PathBuf, kind: TrashKind) -> io::Result<TrashDir> {
    let files = root.join("files");
    let info = root.join("info");
    ensure_private_directory(&files)?;
    ensure_private_directory(&info)?;
    let files_meta = std::fs::symlink_metadata(&files)?;
    let info_meta = std::fs::symlink_metadata(&info)?;
    let files_device = files_meta.dev();
    let info_device = info_meta.dev();
    if files_device != info_device {
        return Err(permission(
            "Trash files and info directories are on different filesystems",
        ));
    }
    Ok(TrashDir {
        root,
        files,
        info,
        kind,
        device: files_device,
        files_identity: (files_device, files_meta.ino()),
        info_identity: (info_device, info_meta.ino()),
    })
}

/// The home Trash, created with private permissions when it does not exist yet.
pub fn home_trash() -> io::Result<TrashDir> {
    let data_home = tuxmaid_linux::xdg::data_home()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "XDG data home unavailable"))?;
    let root = data_home.join("Trash");
    reject_symlink_ancestors(&root)?;
    // `$XDG_DATA_HOME` itself must already exist and be the user's: TuxMaid does not invent a
    // data home below an unexpected location.
    let data_meta = std::fs::symlink_metadata(&data_home)?;
    if data_meta.file_type().is_symlink() || !data_meta.is_dir() || data_meta.uid() != uid() {
        return Err(permission(format!(
            "XDG data home must be a real directory owned by the current user: {}",
            data_home.display()
        )));
    }
    ensure_private_directory(&root)?;
    finish_trash_dir(root, TrashKind::Home)
}

/// The per-mount Trash for an item on another filesystem than the home Trash.
fn topdir_trash(topdir: &Path, item_device: u64) -> io::Result<TrashDir> {
    reject_symlink_ancestors(&topdir.join(".Trash-x"))?;
    let top_meta = std::fs::symlink_metadata(topdir)?;
    if top_meta.dev() != item_device {
        return Err(permission(format!(
            "no Trash is usable for this item: it is on a different filesystem or Btrfs subvolume than {}",
            topdir.display()
        )));
    }

    // Method 1: an administrator-provided, sticky `$topdir/.Trash` with a per-user child. It must
    // belong to root: the sticky bit does not stop the directory's owner from renaming the
    // per-user directories inside it, so a `.Trash` another user created is never used.
    let shared = topdir.join(".Trash");
    if let Ok(meta) = std::fs::symlink_metadata(&shared) {
        let sticky = meta.permissions().mode() & 0o1000 != 0;
        if meta.is_dir() && !meta.file_type().is_symlink() && sticky && meta.uid() == 0 {
            let root = shared.join(uid().to_string());
            if ensure_private_directory(&root).is_ok() {
                if let Ok(dir) = finish_trash_dir(
                    root,
                    TrashKind::TopDir {
                        topdir: topdir.to_path_buf(),
                    },
                ) {
                    if dir.device == item_device {
                        return Ok(dir);
                    }
                }
            }
        }
    }

    // Method 2: `$topdir/.Trash-$uid`.
    let root = topdir.join(format!(".Trash-{}", uid()));
    ensure_private_directory(&root)?;
    let dir = finish_trash_dir(
        root,
        TrashKind::TopDir {
            topdir: topdir.to_path_buf(),
        },
    )?;
    if dir.device != item_device {
        return Err(permission(
            "the per-mount Trash is not on the item's filesystem",
        ));
    }
    Ok(dir)
}

/// The Trash an item must go to: the home Trash when the item shares its filesystem, otherwise
/// the per-mount Trash of the item's mount.
pub fn trash_for(item: &Path) -> io::Result<TrashDir> {
    let item_meta = std::fs::symlink_metadata(item)?;
    let home = home_trash()?;
    if home.device == item_meta.dev() {
        return Ok(home);
    }
    let mounts = tuxmaid_linux::procfs::read_mountinfo();
    let mount = tuxmaid_linux::procfs::mount_containing(&mounts, item).ok_or_else(|| {
        permission(format!(
            "no mount found for {}; nothing was moved",
            item.display()
        ))
    })?;
    topdir_trash(&mount.mount_point, item_meta.dev())
}

/// Percent-encode a path for the `Path=` key: every byte outside the unreserved set and `/`.
pub fn encode_trash_path(path: &[u8]) -> String {
    let mut out = String::with_capacity(path.len());
    for &byte in path {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Decode a `Path=` value. Malformed escapes are refused rather than guessed.
pub fn decode_trash_path(encoded: &str) -> Option<Vec<u8>> {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = encoded.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The `.trashinfo` body for one item.
pub fn trashinfo_contents(path_value: &str, deletion_date: &str) -> String {
    format!("[Trash Info]\nPath={path_value}\nDeletionDate={deletion_date}\n")
}

/// Parsed `.trashinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashInfo {
    /// Decoded `Path=` value (absolute for the home Trash, relative to `topdir` otherwise).
    pub path: PathBuf,
    pub deletion_date: Option<String>,
}

pub fn parse_trashinfo(contents: &str) -> Option<TrashInfo> {
    let mut lines = contents.lines().map(str::trim);
    // The group header must be the first non-empty line.
    let header = lines.by_ref().find(|line| !line.is_empty())?;
    if header != "[Trash Info]" {
        return None;
    }
    let mut path = None;
    let mut date = None;
    for line in lines {
        if line.starts_with('[') {
            break;
        }
        if let Some(value) = line.strip_prefix("Path=") {
            path = Some(PathBuf::from(OsStr::from_bytes(&decode_trash_path(value)?)));
        } else if let Some(value) = line.strip_prefix("DeletionDate=") {
            date = Some(value.to_string());
        }
    }
    Some(TrashInfo {
        path: path?,
        deletion_date: date,
    })
}

/// Candidate name number `n` for `base`, kept within `NAME_MAX` including `.trashinfo`.
fn candidate_name(base: &[u8], attempt: u32) -> Vec<u8> {
    let suffix = if attempt == 0 {
        Vec::new()
    } else {
        format!(".{}", attempt + 1).into_bytes()
    };
    let budget = NAME_MAX - TRASHINFO_SUFFIX.len() - suffix.len();
    let mut name = base.to_vec();
    if name.len() > budget {
        name.truncate(budget);
        // Do not leave a split UTF-8 sequence at the end of a name that started as UTF-8.
        while !name.is_empty() && std::str::from_utf8(&name).is_err() {
            name.pop();
        }
    }
    name.extend_from_slice(&suffix);
    name
}

fn stat_at(dir: RawFd, name: &CStr) -> io::Result<libc::stat> {
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `stat` is a valid out-pointer.
    if unsafe { libc::fstatat(dir, name.as_ptr(), &mut stat, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(stat)
}

/// Withdraw a `.trashinfo` reservation this mover created, only if the name still names it.
fn withdraw_reservation(info_dir: RawFd, name: &CStr, created: (u64, u64)) {
    if let Ok(stat) = stat_at(info_dir, name) {
        if (stat.st_dev, stat.st_ino) == created {
            // SAFETY: unlinkat on a descriptor-relative single component.
            unsafe {
                libc::unlinkat(info_dir, name.as_ptr(), 0);
            }
        }
    }
}

/// Refuse a pinned Trash directory that is not the one that was checked, or that another user
/// could change.
fn require_private_pinned(fd: RawFd, checked: (u64, u64), path: &Path) -> io::Result<()> {
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd` is an open descriptor and `stat` a valid out-pointer.
    if unsafe { libc::fstat(fd, &mut stat) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let is_dir = stat.st_mode & libc::S_IFMT == libc::S_IFDIR;
    if !is_dir
        || (stat.st_dev, stat.st_ino) != checked
        || stat.st_uid != uid()
        || stat.st_mode & 0o002 != 0
        // Group write is accepted only for the user's own primary group (user-private-group
        // systems create directories 0775).
        || (stat.st_mode & 0o020 != 0 && stat.st_gid != unsafe { libc::getgid() })
    {
        return Err(permission(format!(
            "Trash directory changed or is writable by others; nothing was moved: {}",
            path.display()
        )));
    }
    Ok(())
}

/// Create `info/<name>.trashinfo` exclusively and write its body. Returns `Ok(None)` when the name
/// is already taken.
fn reserve_info(info_dir: RawFd, info_name: &CStr, body: &str) -> io::Result<Option<(u64, u64)>> {
    // SAFETY: openat on a pinned directory descriptor with a single-component name.
    let fd = unsafe {
        libc::openat(
            info_dir,
            info_name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EEXIST) {
            return Ok(None);
        }
        return Err(error);
    }
    // SAFETY: `fd` is a fresh descriptor owned here; File takes ownership.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    let identity = (meta.dev(), meta.ino());
    let written = file
        .write_all(body.as_bytes())
        .and_then(|()| file.sync_all());
    if let Err(error) = written {
        drop(file);
        withdraw_reservation(info_dir, info_name, identity);
        return Err(error);
    }
    Ok(Some(identity))
}

/// Local time in the `YYYY-MM-DDThh:mm:ss` form the specification requires.
fn deletion_date_now() -> String {
    tuxmaid_linux::timefmt::local_naive(std::time::SystemTime::now())
}

/// Move one validated path into the Trash of its filesystem.
///
/// `authorize` re-runs the caller's validation immediately before the move, after every directory
/// is pinned. The source must be owned by the current user and must not be a symbolic link.
pub fn move_to_trash<F>(source: &Path, authorize: F) -> io::Result<TrashedItem>
where
    F: Fn() -> Result<(), PathSafetyError>,
{
    move_reviewed_to_trash(source, None, authorize)
}

/// [`move_to_trash`] for a reviewed target: when `expected` is given, the object the name reaches
/// inside the pinned source directory must still be the one the review recorded, or nothing moves.
pub fn move_reviewed_to_trash<F>(
    source: &Path,
    expected: Option<&str>,
    authorize: F,
) -> io::Result<TrashedItem>
where
    F: Fn() -> Result<(), PathSafetyError>,
{
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let base = source
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let c_source = CString::new(base.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;

    let trash = trash_for(source)?;
    let original_value = match &trash.kind {
        TrashKind::Home => encode_trash_path(source.as_os_str().as_bytes()),
        TrashKind::TopDir { topdir } => {
            let relative = source
                .strip_prefix(topdir)
                .map_err(|_| permission("item is not below the mount of its per-mount Trash"))?;
            encode_trash_path(relative.as_os_str().as_bytes())
        }
    };
    let body = trashinfo_contents(&original_value, &deletion_date_now());

    let source_dir = directory_fd(parent)?;
    let files_dir = directory_fd(&trash.files)?;
    let info_dir = directory_fd(&trash.info)?;
    // The paths were checked first and pinned afterwards; a directory renamed in between must
    // not receive the item. Each descriptor must name the directory that was checked, still be
    // the user's own and not be writable by anyone else.
    require_private_pinned(files_dir.fd(), trash.files_identity, &trash.files)?;
    require_private_pinned(info_dir.fd(), trash.info_identity, &trash.info)?;
    authorize().map_err(|error| permission(error.to_string()))?;

    if let Some(expected) = expected {
        crate::fs_ops::require_reviewed_identity(source_dir.fd(), &c_source, expected)?;
    }
    // Measured after the identity check, and required to be that same reviewed object: the
    // object found in the Trash after the move is compared with this measurement.
    let source_stat = stat_at(source_dir.fd(), &c_source)?;
    if let Some(expected) = expected {
        let mut parts = expected.split(':');
        let measured = (
            source_stat.st_dev.to_string(),
            source_stat.st_ino.to_string(),
        );
        if (parts.next(), parts.next()) != (Some(measured.0.as_str()), Some(measured.1.as_str())) {
            return Err(permission(
                "the item changed while it was checked; nothing was moved",
            ));
        }
    }
    if source_stat.st_uid != uid() {
        return Err(permission(
            "Trash target changed or is not owned by the current user",
        ));
    }
    if source_stat.st_mode & libc::S_IFMT == libc::S_IFLNK {
        return Err(permission("symlink Trash target rejected"));
    }
    if source_stat.st_dev as u64 != trash.device {
        return Err(permission(
            "Trash target is not on the filesystem of its Trash; nothing was moved",
        ));
    }

    for attempt in 0..MAX_NAME_ATTEMPTS {
        let name = candidate_name(base.as_bytes(), attempt);
        let mut info_name = name.clone();
        info_name.extend_from_slice(TRASHINFO_SUFFIX.as_bytes());
        let c_name = CString::new(name.clone())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let c_info = CString::new(info_name.clone())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;

        let Some(reservation) = reserve_info(info_dir.fd(), &c_info, &body)? else {
            continue;
        };

        // SAFETY: renameat2 through syscall with pinned directory descriptors.
        let renamed = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                source_dir.fd(),
                c_source.as_ptr(),
                files_dir.fd(),
                c_name.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if renamed != 0 {
            let error = io::Error::last_os_error();
            withdraw_reservation(info_dir.fd(), &c_info, reservation);
            if error.raw_os_error() == Some(libc::EEXIST) {
                continue;
            }
            return Err(error);
        }

        let moved = stat_at(files_dir.fd(), &c_name)?;
        if (moved.st_dev, moved.st_ino) != (source_stat.st_dev, source_stat.st_ino) {
            // Something else took the reviewed name just before the rename. Put it back where it
            // was (never over anything) and withdraw the information file written for it.
            let restored = unsafe {
                libc::syscall(
                    libc::SYS_renameat2,
                    files_dir.fd(),
                    c_name.as_ptr(),
                    source_dir.fd(),
                    c_source.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            } == 0;
            if restored {
                withdraw_reservation(info_dir.fd(), &c_info, reservation);
                return Err(io::Error::other(
                    "the item changed during the move; it was put back and nothing was moved",
                ));
            }
            return Err(io::Error::other(format!(
                "the item changed during the move and could not be put back; it is in the Trash as {}",
                OsStr::from_bytes(&name).to_string_lossy()
            )));
        }
        if stat_at(source_dir.fd(), &c_source).is_ok() {
            return Err(io::Error::other("Trash source still exists after move"));
        }
        let name_os = OsStr::from_bytes(&name);
        let info_os = OsStr::from_bytes(&info_name);
        return Ok(TrashedItem {
            original_path: source.to_path_buf(),
            files_path: trash.files.join(name_os),
            info_path: trash.info.join(info_os),
            device: moved.st_dev as u64,
            inode: moved.st_ino,
        });
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free Trash name could be reserved",
    ))
}

/// The `info/<name>.trashinfo` path that belongs to `files/<name>`.
pub fn info_path_for(files_path: &Path) -> Option<PathBuf> {
    let name = files_path.file_name()?;
    let files_dir = files_path.parent()?;
    if files_dir.file_name()? != "files" {
        return None;
    }
    let mut info_name = name.to_os_string();
    info_name.push(TRASHINFO_SUFFIX);
    Some(files_dir.parent()?.join("info").join(info_name))
}

/// Whether `dir` is the `files` directory of the home Trash or of a per-mount Trash of the
/// current user. A per-mount Trash only counts when its `topdir` is an actual mount point, so a
/// `.Trash-$uid` folder somewhere inside a filesystem is never a restore source. Callers still
/// verify ownership and symlinks.
pub fn is_trash_files_dir(dir: &Path) -> bool {
    if home_trash_root().is_some_and(|root| dir == root.join("files")) {
        return true;
    }
    let mounts = tuxmaid_linux::procfs::read_mountinfo();
    is_per_mount_trash_files_dir(dir, |topdir| {
        mounts.iter().any(|mount| mount.mount_point == topdir)
    })
}

/// [`is_trash_files_dir`] for per-mount Trash directories, with the mount-point test injected.
fn is_per_mount_trash_files_dir(dir: &Path, is_mount_point: impl Fn(&Path) -> bool) -> bool {
    let uid = uid().to_string();
    if dir.file_name() != Some(OsStr::new("files")) {
        return false;
    }
    let Some(root) = dir.parent() else {
        return false;
    };
    let per_user = format!(".Trash-{uid}");
    if root.file_name() == Some(OsStr::new(per_user.as_str())) {
        return root.parent().is_some_and(is_mount_point);
    }
    if root.file_name() == Some(OsStr::new(uid.as_str())) {
        if let Some(shared) = root.parent() {
            if shared.file_name() == Some(OsStr::new(".Trash")) {
                return shared.parent().is_some_and(is_mount_point);
            }
        }
    }
    false
}

/// Remove the `.trashinfo` of an item that just left `files/` (restored or deleted), only when it
/// is a regular file owned by the current user.
pub fn remove_info_for(files_path: &Path) -> io::Result<()> {
    let Some(info) = info_path_for(files_path) else {
        return Ok(());
    };
    let parent = info
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "info has no parent"))?;
    let name = info
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "info has no name"))?;
    let c_name = CString::new(name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let dir = directory_fd(parent)?;
    let stat = match stat_at(dir.fd(), &c_name) {
        Ok(stat) => stat,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG || stat.st_uid != uid() {
        return Err(permission(
            ".trashinfo is not a regular file owned by the user",
        ));
    }
    // SAFETY: unlinkat relative to a pinned descriptor.
    if unsafe { libc::unlinkat(dir.fd(), c_name.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Read and parse the `.trashinfo` of `files/<name>`.
pub fn read_info_for(files_path: &Path) -> Option<TrashInfo> {
    let info = info_path_for(files_path)?;
    let meta = std::fs::symlink_metadata(&info).ok()?;
    if !meta.is_file() || meta.uid() != uid() || meta.len() > 64 * 1024 {
        return None;
    }
    parse_trashinfo(&std::fs::read_to_string(info).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_encoding_round_trips_reserved_and_non_ascii_bytes() {
        let raw = "/home/u/My File%#?ç.txt";
        let encoded = encode_trash_path(raw.as_bytes());
        assert_eq!(encoded, "/home/u/My%20File%25%23%3F%C3%A7.txt");
        assert_eq!(decode_trash_path(&encoded).unwrap(), raw.as_bytes());
    }

    #[test]
    fn malformed_escapes_are_refused() {
        assert_eq!(decode_trash_path("/a%2"), None);
        assert_eq!(decode_trash_path("/a%zz"), None);
    }

    #[test]
    fn trashinfo_parses_and_requires_the_header_first() {
        let body = trashinfo_contents("/home/u/a%20b", "2026-12-06T10:00:00");
        let info = parse_trashinfo(&body).expect("valid info");
        assert_eq!(info.path, PathBuf::from("/home/u/a b"));
        assert_eq!(info.deletion_date.as_deref(), Some("2026-12-06T10:00:00"));
        assert_eq!(parse_trashinfo("Path=/x\n[Trash Info]\n"), None);
        assert_eq!(parse_trashinfo("[Other]\nPath=/x\n"), None);
    }

    #[test]
    fn candidate_names_stay_within_name_max() {
        let long = vec![b'a'; 400];
        for attempt in [0, 1, 999] {
            let name = candidate_name(&long, attempt);
            assert!(name.len() + TRASHINFO_SUFFIX.len() <= NAME_MAX);
        }
        assert_eq!(candidate_name(b"x.txt", 0), b"x.txt");
        assert_eq!(candidate_name(b"x.txt", 1), b"x.txt.2");
    }

    #[test]
    fn candidate_names_never_end_in_a_split_utf8_sequence() {
        let base = "ç".repeat(200);
        let name = candidate_name(base.as_bytes(), 0);
        assert!(std::str::from_utf8(&name).is_ok());
    }

    #[test]
    fn per_mount_trash_needs_its_topdir_to_be_a_mount_point() {
        let uid = uid();
        let at_top = PathBuf::from(format!("/mnt/data/.Trash-{uid}/files"));
        let nested = PathBuf::from(format!("/mnt/data/sub/.Trash-{uid}/files"));
        let shared = PathBuf::from(format!("/mnt/data/.Trash/{uid}/files"));
        let is_mount = |p: &Path| p == Path::new("/mnt/data");
        assert!(is_per_mount_trash_files_dir(&at_top, is_mount));
        assert!(is_per_mount_trash_files_dir(&shared, is_mount));
        assert!(!is_per_mount_trash_files_dir(&nested, is_mount));
        let other_uid = PathBuf::from(format!("/mnt/data/.Trash-{}/files", uid + 1));
        assert!(!is_per_mount_trash_files_dir(&other_uid, is_mount));
    }

    #[test]
    fn info_path_pairs_with_files_path() {
        assert_eq!(
            info_path_for(Path::new("/h/.local/share/Trash/files/a.txt")),
            Some(PathBuf::from("/h/.local/share/Trash/info/a.txt.trashinfo"))
        );
        assert_eq!(info_path_for(Path::new("/h/elsewhere/a.txt")), None);
    }
}
