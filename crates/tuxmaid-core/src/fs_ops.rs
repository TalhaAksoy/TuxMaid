use std::ffi::{CStr, CString, OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::io::RawFd;
use std::path::{Component, Path};

use crate::cancellation::CancellationToken;
use crate::safety::PathSafetyError;
use crate::system::allocated_or_length;

pub struct DirFdGuard(RawFd);

impl DirFdGuard {
    pub fn fd(&self) -> RawFd {
        self.0
    }
}

impl Drop for DirFdGuard {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe {
                libc::close(self.0);
            }
        }
    }
}

/// Open every directory component without following links, pinning the parent descriptor.
///
/// Every descriptor is opened with `O_CLOEXEC` in the `open` call itself, so a child process this
/// app spawns can never inherit a descriptor that names the user's directories. The flag is part
/// of the open rather than a later `fcntl`, which would leave a window in which the descriptor is
/// inheritable.
pub fn directory_fd(path: &Path) -> io::Result<DirFdGuard> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "absolute lexical directory required",
        ));
    }

    let root_flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    let component_flags = root_flags | libc::O_NOFOLLOW;

    let root_c = CString::new("/").unwrap();
    let mut current_fd = unsafe { libc::open(root_c.as_ptr(), root_flags) };
    if current_fd < 0 {
        return Err(io::Error::last_os_error());
    }

    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(c) => {
                let bytes = c.as_bytes();
                if bytes.contains(&0) {
                    unsafe {
                        libc::close(current_fd);
                    }
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "null byte in component",
                    ));
                }
                let c_name = CString::new(bytes).unwrap();
                let next_fd = unsafe { libc::openat(current_fd, c_name.as_ptr(), component_flags) };
                unsafe {
                    libc::close(current_fd);
                }
                if next_fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                current_fd = next_fd;
            }
            _ => {
                unsafe {
                    libc::close(current_fd);
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid path component in directory_fd",
                ));
            }
        }
    }

    Ok(DirFdGuard(current_fd))
}

/// What a review plan records for a target that did not exist when it was reviewed. A target found
/// at execution never matches it, so an item that appears later under a reviewed name is refused.
pub const ABSENT_IDENTITY: &str = "absent";

/// The identity of the object `name` names inside the pinned directory `dir_fd`:
/// `device:inode`, then `:g<generation>` when the filesystem reports an inode generation, then
/// `:b<seconds>.<nanoseconds>` when it reports a birth time.
///
/// Device and inode alone are not enough, because a filesystem such as ext4 reuses a freed inode
/// number at once; the generation and the birth time tell the new object from the old one. The
/// generation is read only from a regular file or a directory (opening anything else could have a
/// side effect), through a descriptor that must name the object that was measured. A component that
/// cannot be read is left out, so the same object measured the same way gives the same string and a
/// changed object, or one that became unreadable, does not match.
pub fn identity_at(dir_fd: RawFd, name: &CStr) -> io::Result<String> {
    let mut stx: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `stx` is a valid out-pointer.
    let res = unsafe {
        libc::statx(
            dir_fd,
            name.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_BASIC_STATS | libc::STATX_BTIME,
            &mut stx,
        )
    };
    if res != 0 {
        return Err(io::Error::last_os_error());
    }
    let device = libc::makedev(stx.stx_dev_major, stx.stx_dev_minor);
    let mut identity = format!("{device}:{}", stx.stx_ino);
    let kind = u32::from(stx.stx_mode) & libc::S_IFMT;
    if kind == libc::S_IFREG || kind == libc::S_IFDIR {
        if let Some(generation) =
            generation_at(dir_fd, name, kind == libc::S_IFDIR, (device, stx.stx_ino))?
        {
            identity.push_str(&format!(":g{generation}"));
        }
    }
    if stx.stx_mask & libc::STATX_BTIME != 0 && stx.stx_btime.tv_sec >= 0 {
        identity.push_str(&format!(
            ":b{}.{:09}",
            stx.stx_btime.tv_sec, stx.stx_btime.tv_nsec
        ));
    }
    Ok(identity)
}

/// Whether an identity can tell a recreated object from the original: it carries an inode
/// generation or a birth time. Without either, a freed inode number reused by a new file under
/// the same name would compare equal.
pub fn identity_is_strong(identity: &str) -> bool {
    identity
        .split(':')
        .skip(2)
        .any(|part| part.starts_with('g') || part.starts_with('b'))
}

/// The identity of the object at `path`, measured through its pinned parent directory.
pub fn identity_of(path: &Path) -> io::Result<String> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let c_name = CString::new(name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let dir = directory_fd(parent)?;
    identity_at(dir.fd(), &c_name)
}

/// The reviewed identity, or `absent` when the target does not exist.
pub fn reviewed_identity_of(path: &Path) -> io::Result<String> {
    match identity_of(path) {
        Ok(identity) => Ok(identity),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ABSENT_IDENTITY.to_string()),
        Err(error) => Err(error),
    }
}

/// Refuse a target whose identity is not the one its review recorded.
pub fn require_reviewed_identity(dir_fd: RawFd, name: &CStr, expected: &str) -> io::Result<()> {
    let found = identity_at(dir_fd, name)?;
    if found != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} is no longer the item that was reviewed; nothing was changed",
                name.to_string_lossy()
            ),
        ));
    }
    Ok(())
}

/// `FS_IOC_GETVERSION` on `name` inside `dir_fd`. `Ok(None)` when the object cannot be opened for
/// reading or the filesystem keeps no generation; an error when the opened object is not the one
/// that was measured.
fn generation_at(
    dir_fd: RawFd,
    name: &CStr,
    is_dir: bool,
    measured: (u64, u64),
) -> io::Result<Option<u64>> {
    // `_IOR('v', 1, long)` on 64-bit Linux.
    const FS_IOC_GETVERSION: libc::c_ulong = 0x8008_7601;
    let mut flags =
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY;
    if is_dir {
        flags |= libc::O_DIRECTORY;
    }
    // SAFETY: openat on a pinned directory descriptor with a single-component name.
    let fd = unsafe { libc::openat(dir_fd, name.as_ptr(), flags) };
    if fd < 0 {
        return Ok(None);
    }
    let guard = DirFdGuard(fd);
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd` is open and `stat` is a valid out-pointer.
    if unsafe { libc::fstat(guard.fd(), &mut stat) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if (stat.st_dev, stat.st_ino) != measured {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} changed while it was measured", name.to_string_lossy()),
        ));
    }
    let mut generation: libc::c_long = 0;
    // SAFETY: the ioctl writes one `long` into `generation`.
    let result = unsafe { libc::ioctl(guard.fd(), FS_IOC_GETVERSION, &mut generation) };
    Ok((result == 0).then_some(generation as u64))
}

/// A directory pinned by an open descriptor that was reached without following a symbolic link.
///
/// Every lookup after the open is relative to this descriptor, so replacing a path component with
/// a symlink cannot redirect the walk: the descriptor keeps naming the directory that was opened.
pub struct AnchoredDirectory {
    guard: DirFdGuard,
    device: u64,
    inode: u64,
    /// The mount the directory is reached through (`statx` mount id of the descriptor).
    mount: u64,
}

/// What one entry of an [`AnchoredDirectory`] is, without following a final symbolic link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchoredEntryKind {
    Directory,
    File,
    Symlink,
    Other,
}

/// One entry of an [`AnchoredDirectory`], as `fstatat` with `AT_SYMLINK_NOFOLLOW` reports it.
#[derive(Clone, Copy, Debug)]
pub struct AnchoredEntry {
    pub kind: AnchoredEntryKind,
    /// Device and inode of the entry. They let a caller prove that a descriptor it opens for this
    /// name is the object it measured, so a replacement between the lookup and the open is visible
    /// instead of being traversed.
    pub device: u64,
    pub inode: u64,
    /// Allocated bytes when the filesystem reports them, otherwise the entry length.
    pub bytes: u64,
    /// The number of names the inode has (`st_nlink`).
    pub links: u64,
    /// The entry's length in bytes (`st_size`), which is not what it occupies on disk.
    pub length: u64,
    /// The owner's user id.
    pub owner: u32,
    /// Last modification time, seconds and nanoseconds since the epoch.
    pub modified: (i64, i64),
}

/// Metadata of one name or one open descriptor, reduced to the identity a caller checks.
///
/// Device, inode, owner and file type are the four properties a destructive step must still see
/// before it removes something: a different device is another filesystem, a different inode is
/// another object, a different owner is not the user's data, and a different type is not the
/// directory that was measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EntryIdentity {
    device: u64,
    inode: u64,
    owner: u32,
    kind: AnchoredEntryKind,
    /// The kernel's id of the mount the object is reached through. A bind mount of the same
    /// filesystem keeps the device number but has its own mount id.
    mount: u64,
}

impl EntryIdentity {
    fn of(stx: &libc::statx) -> Self {
        Self {
            device: libc::makedev(stx.stx_dev_major, stx.stx_dev_minor),
            inode: stx.stx_ino,
            owner: stx.stx_uid,
            kind: file_kind(libc::mode_t::from(stx.stx_mode)),
            mount: stx.stx_mnt_id,
        }
    }

    /// `statx` with the mount id. A kernel that does not report it (before Linux 5.8) cannot
    /// show where a bind mount begins, so nothing is removed through it.
    fn statx(directory: RawFd, name: &CStr, flags: libc::c_int) -> io::Result<Self> {
        let mut stx: libc::statx = unsafe { std::mem::zeroed() };
        // SAFETY: `name` is NUL-terminated and `stx` is a valid out-pointer.
        let res = unsafe {
            libc::statx(
                directory,
                name.as_ptr(),
                flags,
                libc::STATX_BASIC_STATS | libc::STATX_MNT_ID,
                &mut stx,
            )
        };
        if res != 0 {
            return Err(io::Error::last_os_error());
        }
        if stx.stx_mask & libc::STATX_MNT_ID == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the kernel does not report mount ids (Linux 5.8 or later is needed), so a mount point cannot be recognised; nothing was removed",
            ));
        }
        Ok(Self::of(&stx))
    }

    /// The identity of the object an open descriptor names, never of the path it was opened from.
    fn of_descriptor(descriptor: RawFd) -> io::Result<Self> {
        Self::statx(descriptor, c"", libc::AT_EMPTY_PATH)
    }

    /// The identity of one name inside `directory`, without following a final symbolic link.
    fn at(directory: RawFd, name: &CStr) -> io::Result<Self> {
        Self::statx(directory, name, libc::AT_SYMLINK_NOFOLLOW)
    }
}

/// What kind of object a `stat` mode describes, without following a final symbolic link.
fn file_kind(mode: libc::mode_t) -> AnchoredEntryKind {
    match mode & libc::S_IFMT {
        libc::S_IFDIR => AnchoredEntryKind::Directory,
        libc::S_IFREG => AnchoredEntryKind::File,
        libc::S_IFLNK => AnchoredEntryKind::Symlink,
        _ => AnchoredEntryKind::Other,
    }
}

/// A directory stream that closes itself. `fdopendir` takes ownership of the descriptor it is
/// given, so `closedir` is the only release path.
struct DirStreamGuard(*mut libc::DIR);

impl Drop for DirStreamGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                libc::closedir(self.0);
            }
        }
    }
}

/// Duplicate a directory descriptor for `fdopendir`, close-on-exec in the same call.
///
/// `F_DUPFD_CLOEXEC` sets the flag while the duplicate is created, so there is no moment in which
/// a spawned child process could inherit a descriptor that walks the user's filesystem.
fn duplicate_for_stream(descriptor: RawFd) -> io::Result<RawFd> {
    let duplicate = unsafe { libc::fcntl(descriptor, libc::F_DUPFD_CLOEXEC, 0) };
    if duplicate < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(duplicate)
}

/// Clear this thread's `errno`, so a following call's failure cannot be confused with an earlier
/// one's.
fn clear_errno() {
    // SAFETY: `__errno_location` returns this thread's errno slot.
    unsafe {
        *libc::__errno_location() = 0;
    }
}

/// This thread's `errno`, read where a just-returned failure left it.
fn read_errno() -> i32 {
    // SAFETY: `__errno_location` returns this thread's errno slot.
    unsafe { *libc::__errno_location() }
}

/// The next name of a directory stream, or `None` at its end.
///
/// `readdir` reports end-of-directory and failure the same way, by returning NULL; only `errno`
/// tells them apart. It is cleared immediately before the call and read immediately after, because
/// a value left behind by an earlier failing system call would otherwise turn a completely read
/// directory into a read failure. The name is copied out of the stream's buffer before the next
/// call, since the buffer is reused by `readdir`.
fn cancelled_enumeration() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "operation cancelled")
}

/// What `readdir` says an entry is, before any lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryTypeHint {
    Directory,
    File,
    Symlink,
    Other,
    /// `DT_UNKNOWN`: the filesystem does not say; the entry has to be looked up.
    Unknown,
}

/// Decode the `linux_dirent64` records `getdents64` wrote: `d_ino` (8 bytes), `d_off` (8),
/// `d_reclen` (2), `d_type` (1), then the NUL-terminated name. Every length is checked against the
/// bytes actually returned; a malformed record is an error, never a guess.
fn parse_dirents(bytes: &[u8], names: &mut Vec<(OsString, EntryTypeHint)>) -> io::Result<()> {
    const NAME_OFFSET: usize = 19;
    let malformed = || io::Error::new(io::ErrorKind::InvalidData, "malformed directory record");
    let mut at = 0;
    while at < bytes.len() {
        let header = bytes.get(at..at + NAME_OFFSET).ok_or_else(malformed)?;
        let record_length = u16::from_ne_bytes([header[16], header[17]]) as usize;
        if record_length < NAME_OFFSET + 1 {
            return Err(malformed());
        }
        let record = bytes.get(at..at + record_length).ok_or_else(malformed)?;
        let name_field = &record[NAME_OFFSET..];
        let end = name_field
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(malformed)?;
        let name = &name_field[..end];
        if name != b"." && name != b".." {
            let hint = match record[18] {
                libc::DT_DIR => EntryTypeHint::Directory,
                libc::DT_REG => EntryTypeHint::File,
                libc::DT_LNK => EntryTypeHint::Symlink,
                libc::DT_UNKNOWN => EntryTypeHint::Unknown,
                _ => EntryTypeHint::Other,
            };
            names.push((OsString::from_vec(name.to_vec()), hint));
        }
        at += record_length;
    }
    Ok(())
}

/// [`next_entry_name`] with the entry's `d_type`.
fn next_typed_entry(stream: *mut libc::DIR) -> io::Result<Option<(Vec<u8>, EntryTypeHint)>> {
    clear_errno();
    let entry = unsafe { libc::readdir(stream) };
    if entry.is_null() {
        let errno = read_errno();
        if errno == 0 {
            return Ok(None);
        }
        return Err(io::Error::from_raw_os_error(errno));
    }
    // SAFETY: `entry` is the non-null record `readdir` just returned for this stream; it stays
    // valid until the next `readdir` or `closedir` on the stream, and both fields are read here.
    let (name, d_type) = unsafe {
        (
            CStr::from_ptr((*entry).d_name.as_ptr()).to_bytes().to_vec(),
            (*entry).d_type,
        )
    };
    let hint = match d_type {
        libc::DT_DIR => EntryTypeHint::Directory,
        libc::DT_REG => EntryTypeHint::File,
        libc::DT_LNK => EntryTypeHint::Symlink,
        libc::DT_UNKNOWN => EntryTypeHint::Unknown,
        _ => EntryTypeHint::Other,
    };
    Ok(Some((name, hint)))
}

fn next_entry_name(stream: *mut libc::DIR) -> io::Result<Option<Vec<u8>>> {
    clear_errno();
    let entry = unsafe { libc::readdir(stream) };
    if entry.is_null() {
        let errno = read_errno();
        if errno == 0 {
            return Ok(None);
        }
        return Err(io::Error::from_raw_os_error(errno));
    }
    let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
    Ok(Some(name.to_bytes().to_vec()))
}

impl AnchoredDirectory {
    /// Open `path` as a directory without following a symbolic link in any component.
    ///
    /// `directory_fd` opens every component with
    /// `openat(parent, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)`, so a symlinked
    /// ancestor or final component is refused by the kernel instead of being resolved somewhere
    /// else. No path is re-resolved after this call. The path must already be absolute and lexically
    /// normalized: `.` and `..` are refused rather than interpreted, because a descriptor-relative
    /// walk must know which component it walks.
    ///
    /// The returned identity comes from `fstat` on the descriptor that was opened, never from the
    /// path, so it describes the directory actually pinned.
    pub fn open(path: &Path) -> io::Result<Self> {
        let guard = directory_fd(path)?;
        let identity = EntryIdentity::of_descriptor(guard.fd())?;
        Ok(Self {
            guard,
            device: identity.device,
            inode: identity.inode,
            mount: identity.mount,
        })
    }

    /// Device of the directory this descriptor names.
    pub fn device(&self) -> u64 {
        self.device
    }

    /// Inode of the directory this descriptor names.
    pub fn inode(&self) -> u64 {
        self.inode
    }

    /// The kernel's id of the mount this directory is reached through. A bind mount of the same
    /// filesystem keeps the device number but has its own mount id.
    pub fn mount_id(&self) -> u64 {
        self.mount
    }

    /// The names in this directory, in the order the filesystem reports them.
    ///
    /// `fdopendir` is given a duplicate of the pinned descriptor: the stream cannot outlive the
    /// directory it reads, and closing the stream cannot close the caller's descriptor. Every name
    /// is copied out of the stream's buffers before the stream is closed. A directory changed while
    /// it is read can yield a shorter list; a name that vanishes afterwards is reported by the
    /// per-entry lookup, never skipped silently.
    ///
    /// A stream that fails part-way through is an error, never a short list: an enumeration that
    /// silently stopped early would be read as "the folder holds only these entries".
    pub fn entry_names(&self) -> io::Result<Vec<OsString>> {
        self.entry_names_cancellable(None)
    }

    /// The names in this directory, stopping cooperatively when `cancellation` is set.
    ///
    /// A wide directory can take long enough to enumerate that the user has already navigated
    /// away. The loop checks the token between names and returns [`io::ErrorKind::Interrupted`]
    /// instead of finishing a listing whose result would be refused. A caller that treats a
    /// failed enumeration as a best-effort partial result must check the token again before doing
    /// so: this error deliberately does not carry the caller's cancellation string.
    pub fn entry_names_cancellable(
        &self,
        cancellation: Option<&CancellationToken>,
    ) -> io::Result<Vec<OsString>> {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            return Err(cancelled_enumeration());
        }
        let duplicate = duplicate_for_stream(self.guard.fd())?;
        // From here on `duplicate` belongs to the stream, so only `closedir` may release it.
        let stream = unsafe { libc::fdopendir(duplicate) };
        if stream.is_null() {
            let error = io::Error::last_os_error();
            unsafe {
                libc::close(duplicate);
            }
            return Err(error);
        }
        let stream = DirStreamGuard(stream);

        let mut names = Vec::new();
        while let Some(bytes) = next_entry_name(stream.0)? {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return Err(cancelled_enumeration());
            }
            if bytes == b"." || bytes == b".." {
                continue;
            }
            names.push(OsString::from_vec(bytes));
        }
        Ok(names)
    }

    /// The names in this directory with the type `readdir` reports for each (`d_type`), stopping
    /// cooperatively when `cancellation` is set.
    ///
    /// The type is a hint the caller may use to skip a lookup it does not need: a directory is
    /// still opened with `O_NOFOLLOW | O_DIRECTORY` and its identity read from the descriptor, so a
    /// hint that went stale between `readdir` and `openat` is refused by the kernel, not trusted.
    /// [`EntryTypeHint::Unknown`] (`DT_UNKNOWN`, which some filesystems always report) means the
    /// caller has to look the entry up. Same failure rules as [`Self::entry_names_cancellable`].
    pub fn typed_entry_names_cancellable(
        &self,
        cancellation: Option<&CancellationToken>,
    ) -> io::Result<Vec<(OsString, EntryTypeHint)>> {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            return Err(cancelled_enumeration());
        }
        let duplicate = duplicate_for_stream(self.guard.fd())?;
        // From here on `duplicate` belongs to the stream, so only `closedir` may release it.
        let stream = unsafe { libc::fdopendir(duplicate) };
        if stream.is_null() {
            let error = io::Error::last_os_error();
            unsafe {
                libc::close(duplicate);
            }
            return Err(error);
        }
        let stream = DirStreamGuard(stream);

        let mut names = Vec::new();
        while let Some((bytes, kind)) = next_typed_entry(stream.0)? {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return Err(cancelled_enumeration());
            }
            if bytes == b"." || bytes == b".." {
                continue;
            }
            names.push((OsString::from_vec(bytes), kind));
        }
        Ok(names)
    }

    /// [`Self::typed_entry_names_cancellable`] read straight from this descriptor with
    /// `getdents64`, without the `dup` + `fdopendir` + `closedir` a directory stream costs.
    ///
    /// It reads from the descriptor's current position, so it is only for a descriptor that was
    /// just opened and is enumerated once (the parallel walk opens every directory it reads).
    /// A failure part-way through is an error, never a short list.
    pub fn read_fresh_typed_entries(
        &self,
        cancellation: Option<&CancellationToken>,
    ) -> io::Result<Vec<(OsString, EntryTypeHint)>> {
        let mut names = Vec::new();
        // u64 elements keep the buffer 8-byte aligned, as getdents64 records are.
        let mut buffer = vec![0u64; 4096];
        loop {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return Err(cancelled_enumeration());
            }
            let length = buffer.len() * std::mem::size_of::<u64>();
            // SAFETY: the pointer and length describe `buffer`, which outlives the call; the
            // kernel writes at most `length` bytes and returns how many it wrote.
            let read = unsafe {
                libc::syscall(
                    libc::SYS_getdents64,
                    self.guard.fd(),
                    buffer.as_mut_ptr(),
                    length,
                )
            };
            if read < 0 {
                return Err(io::Error::last_os_error());
            }
            if read == 0 {
                return Ok(names);
            }
            // SAFETY: the kernel initialized the first `read` bytes of the u64 buffer; viewing
            // them as bytes is valid for any bit pattern.
            let bytes =
                unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), read as usize) };
            parse_dirents(bytes, &mut names)?;
        }
    }

    /// Move this descriptor's read position back to its first name (`lseek` to 0).
    pub fn rewind(&self) -> io::Result<()> {
        // SAFETY: lseek on a descriptor this value owns.
        if unsafe { libc::lseek(self.guard.fd(), 0, libc::SEEK_SET) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// One `getdents64` read from this freshly opened descriptor into `buffer`, its names (and
    /// `readdir` types) decoded into `chunk` (cleared first). `Ok(false)` at the end of the
    /// directory. Lets a walk handle a directory a bufferful at a time, so a directory with a
    /// million names never has to be held in memory at once. Same rules as
    /// [`Self::read_fresh_typed_entries`].
    pub fn read_fresh_chunk(
        &self,
        buffer: &mut [u64],
        chunk: &mut Vec<(OsString, EntryTypeHint)>,
    ) -> io::Result<bool> {
        chunk.clear();
        let length = std::mem::size_of_val(buffer);
        // SAFETY: the pointer and length describe `buffer`, which outlives the call; the kernel
        // writes at most `length` bytes and returns how many it wrote.
        let read = unsafe {
            libc::syscall(
                libc::SYS_getdents64,
                self.guard.fd(),
                buffer.as_mut_ptr(),
                length,
            )
        };
        if read < 0 {
            return Err(io::Error::last_os_error());
        }
        if read == 0 {
            return Ok(false);
        }
        // SAFETY: the kernel initialized the first `read` bytes of the u64 buffer; viewing them
        // as bytes is valid for any bit pattern.
        let bytes =
            unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), read as usize) };
        parse_dirents(bytes, chunk)?;
        Ok(true)
    }

    /// Metadata of one entry of this directory, without following a final symbolic link.
    ///
    /// `name` must be one normal path component. An empty name, `.`, `..` and any name containing
    /// `/` or a NUL byte are refused with [`io::ErrorKind::InvalidInput`] rather than interpreted,
    /// because each of them would make the `fstatat` name something other than a child of this
    /// descriptor: `..` walks to the parent, a name with a slash is resolved component by
    /// component, and a NUL byte would be truncated by the C string conversion.
    pub fn entry(&self, name: &OsStr) -> io::Result<AnchoredEntry> {
        let name = c_child_name(name)?;
        let stat = stat_at(self.guard.fd(), &name)?;
        Ok(AnchoredEntry {
            kind: file_kind(stat.st_mode),
            device: stat.st_dev as u64,
            inode: stat.st_ino as u64,
            bytes: allocated_or_length(stat.st_blocks.max(0) as u64, stat.st_size.max(0) as u64),
            links: stat.st_nlink as u64,
            length: stat.st_size.max(0) as u64,
            owner: stat.st_uid,
            modified: (stat.st_mtime, stat.st_mtime_nsec),
        })
    }

    /// Open one child of this directory for reading its content, only if it is a regular file.
    ///
    /// The name is first examined with `fstatat(AT_SYMLINK_NOFOLLOW)`: a symlink, FIFO, socket or
    /// device is refused without being opened (opening a device can have effects of its own).
    /// It is then opened with `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, so a name replaced by a FIFO in
    /// between cannot block the open, and the opened descriptor is checked with `fstat`: it must
    /// be a regular file with the identity just examined. A reader compares the returned state
    /// with [`regular_file_state`] after reading to notice a file that changed meanwhile.
    pub fn open_regular_file(&self, name: &OsStr) -> io::Result<(std::fs::File, RegularFileState)> {
        let name = c_child_name(name)?;
        let examined = stat_at(self.guard.fd(), &name)?;
        if examined.st_mode & libc::S_IFMT != libc::S_IFREG {
            return Err(not_a_regular_file());
        }
        let descriptor = unsafe {
            libc::openat(
                self.guard.fd(),
                name.as_ptr(),
                libc::O_RDONLY
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK
                    | libc::O_NOCTTY
                    | libc::O_CLOEXEC,
            )
        };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `descriptor` was just opened and is owned by nothing else.
        let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(descriptor) };
        let state = regular_file_state(&file)?;
        if (state.device, state.inode) != (examined.st_dev as u64, examined.st_ino as u64) {
            return Err(io::Error::other(
                "the file was replaced while it was opened",
            ));
        }
        Ok((file, state))
    }

    /// Open one child directory of this directory without following a symbolic link.
    ///
    /// The `openat` is relative to the pinned descriptor and cannot escape it, and a child that
    /// was replaced by a symlink is refused by `O_NOFOLLOW` instead of being traversed. Compare the
    /// returned identity with the [`AnchoredEntry`] that was measured, so a replacement by a
    /// different directory is refused as well. The descriptor is opened close-on-exec, so a
    /// process started while it is open cannot inherit it.
    ///
    /// `name` must be one normal path component; the same rule as [`Self::entry`] applies, and an
    /// absolute name or a `..` component is refused here because `openat` would resolve it outside
    /// the pinned descriptor.
    pub fn open_child(&self, name: &OsStr) -> io::Result<Self> {
        let name = c_child_name(name)?;
        let descriptor = unsafe {
            libc::openat(
                self.guard.fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        let guard = DirFdGuard(descriptor);
        let identity = EntryIdentity::of_descriptor(guard.fd())?;
        Ok(Self {
            guard,
            device: identity.device,
            inode: identity.inode,
            mount: identity.mount,
        })
    }
}

/// Convert one entry name into the C string that a descriptor-relative call takes.
///
/// Only a single normal basename is accepted: the name must be non-empty, must not be `.` or `..`,
/// must not contain `/` and must not contain a NUL byte. Every refused spelling would name
/// something other than one child of the pinned descriptor, so the refusal happens here, before
/// any `fstatat`, `openat` or `unlinkat` sees the name.
fn c_child_name(name: &OsStr) -> io::Result<CString> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty entry name",
        ));
    }
    if bytes == b"." || bytes == b".." {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "relative entry name",
        ));
    }
    if bytes.contains(&b'/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "entry name is not a single component",
        ));
    }
    CString::new(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "null byte in entry name"))
}

/// What `fstat` says about an open regular file: its identity and what changes when its content
/// does. Two equal states taken before and after reading mean the reader saw one version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegularFileState {
    pub device: u64,
    pub inode: u64,
    pub length: u64,
    pub modified: (i64, i64),
    pub changed: (i64, i64),
}

/// The [`RegularFileState`] of an open file; an error if it is not a regular file.
pub fn regular_file_state(file: &std::fs::File) -> io::Result<RegularFileState> {
    use std::os::fd::AsRawFd;
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: fstat on a descriptor `file` owns, into a zeroed buffer.
    if unsafe { libc::fstat(file.as_raw_fd(), &mut stat) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err(not_a_regular_file());
    }
    Ok(RegularFileState {
        device: stat.st_dev as u64,
        inode: stat.st_ino as u64,
        length: stat.st_size.max(0) as u64,
        modified: (stat.st_mtime, stat.st_mtime_nsec),
        changed: (stat.st_ctime, stat.st_ctime_nsec),
    })
}

fn not_a_regular_file() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")
}

fn stat_at(directory: RawFd, name: &CStr) -> io::Result<libc::stat> {
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe {
        libc::fstatat(
            directory,
            name.as_ptr(),
            &mut stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(stat)
}

/// Why the anchored deletion walk refuses to continue.
///
/// The rules are kept apart from `io::Error` so each one can be tested with metadata alone, without
/// a filesystem that would have to be mounted or raced into the state the rule refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecursionRefusal {
    /// The root target is not on the device of the directory that pins it, so it is a mount point
    /// below the reviewed path. Descending would destroy a filesystem the review never covered.
    RootOnAnotherDevice {
        parent_device: u64,
        root_device: u64,
    },
    /// The root target is on the parent's filesystem but is the root of another mount (a bind
    /// mount), which a device comparison cannot see.
    RootOnAnotherMount { parent_mount: u64, root_mount: u64 },
    /// The descriptor opened for a directory does not name the directory that was measured: a
    /// different device, inode, owner or file type.
    OpenedDirectoryChanged {
        expected: EntryIdentity,
        opened: EntryIdentity,
    },
    /// The name no longer names the directory that was measured before its contents were removed.
    DirectoryNameChanged {
        expected: EntryIdentity,
        found: EntryIdentity,
    },
}

impl RecursionRefusal {
    fn into_io_error(self) -> io::Error {
        let message = match self {
            Self::RootOnAnotherDevice {
                parent_device,
                root_device,
            } => format!(
                "refusing to recurse into a root on device {root_device} below a parent on device {parent_device}"
            ),
            Self::RootOnAnotherMount {
                parent_mount,
                root_mount,
            } => format!(
                "refusing to recurse into a root on mount {root_mount} below a parent on mount {parent_mount}"
            ),
            Self::OpenedDirectoryChanged { expected, opened } => format!(
                "refusing to walk a directory that changed after it was measured: expected {expected:?}, opened {opened:?}"
            ),
            Self::DirectoryNameChanged { expected, found } => format!(
                "refusing to remove a directory that changed while it was emptied: expected {expected:?}, found {found:?}"
            ),
        };
        io::Error::new(io::ErrorKind::PermissionDenied, message)
    }
}

/// A test-only seam for the metadata the deletion guards compare.
///
/// A disposable fixture is always a directory the account owns, on the device of its parent, and
/// nothing in it is swapped while it is walked. The kernel therefore never reports the state these
/// guards exist to refuse, so a test that only calls a guard through its helper never proves that
/// the deletion walk consults it. Arming one comparison makes the walk compare a mismatched
/// identity while every other step — the open, the measurement, the refusal and the directory —
/// stays real, so a fixture that is still whole afterwards proves the guard ran before the first
/// removal. The production build has no seam: the walk compares what the kernel reported.
/// A test-only seam: another program removes one named entry right after a walk listed it and
/// before the walk measures it, which a test cannot otherwise time reliably.
#[cfg(test)]
mod simulated_vanish {
    use std::cell::RefCell;
    use std::ffi::{CStr, CString};
    use std::os::unix::io::RawFd;

    thread_local! {
        static NAME: RefCell<Option<CString>> = const { RefCell::new(None) };
    }

    /// Run `body` while `name` disappears the first time a walk is about to measure it.
    pub fn with_vanishing<T>(name: &str, body: impl FnOnce() -> T) -> T {
        NAME.with(|slot| *slot.borrow_mut() = Some(CString::new(name).unwrap()));
        let result = body();
        NAME.with(|slot| *slot.borrow_mut() = None);
        result
    }

    /// Called by the walks just before they measure `name` inside `dir_fd`.
    pub fn before_measure(dir_fd: RawFd, name: &CStr) {
        let armed = NAME.with(|slot| slot.borrow().as_deref() == Some(name));
        if armed {
            NAME.with(|slot| *slot.borrow_mut() = None);
            // SAFETY: a single-component name inside an open directory descriptor.
            unsafe {
                if libc::unlinkat(dir_fd, name.as_ptr(), 0) != 0 {
                    libc::unlinkat(dir_fd, name.as_ptr(), libc::AT_REMOVEDIR);
                }
            }
        }
    }
}

#[cfg(test)]
mod simulated_metadata {
    use std::cell::Cell;

    use super::EntryIdentity;

    /// The identity comparison a test asks to run against simulated metadata.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Comparison {
        /// The root target measured against the directory that pins it, as for a mount point.
        RootDevice,
        /// The opened directory descriptor measured against the identity taken before the open.
        OpenedDirectory,
    }

    thread_local! {
        static ARMED: Cell<Option<Comparison>> = const { Cell::new(None) };
    }

    /// Disarms the comparison when the test body ends, including while it panics.
    struct Disarm;

    impl Drop for Disarm {
        fn drop(&mut self) {
            ARMED.with(|armed| armed.set(None));
        }
    }

    /// Run `body` with one deletion guard comparing simulated metadata.
    pub fn with_simulated<T>(comparison: Comparison, body: impl FnOnce() -> T) -> T {
        ARMED.with(|armed| armed.set(Some(comparison)));
        let _disarm = Disarm;
        body()
    }

    /// The same object seen on another device, which is what a mount point below the path is.
    fn on_another_device(identity: EntryIdentity) -> EntryIdentity {
        EntryIdentity {
            device: identity.device.wrapping_add(1),
            ..identity
        }
    }

    /// The root target the deletion walk compares.
    pub fn root_target(identity: EntryIdentity) -> EntryIdentity {
        match ARMED.with(Cell::get) {
            Some(Comparison::RootDevice) => on_another_device(identity),
            _ => identity,
        }
    }

    /// The opened directory descriptor the deletion walk compares.
    pub fn opened_directory(identity: EntryIdentity) -> EntryIdentity {
        match ARMED.with(Cell::get) {
            Some(Comparison::OpenedDirectory) => on_another_device(identity),
            _ => identity,
        }
    }
}

/// Refuse a root target that is not on the device of the directory that pins it.
///
/// The caller runs this before the first child of the root is looked at, so a mount point is
/// refused while it is still whole instead of after part of a foreign filesystem was removed.
fn require_same_device(parent: EntryIdentity, root: EntryIdentity) -> Result<(), RecursionRefusal> {
    #[cfg(test)]
    let root = simulated_metadata::root_target(root);
    if root.device != parent.device {
        return Err(RecursionRefusal::RootOnAnotherDevice {
            parent_device: parent.device,
            root_device: root.device,
        });
    }
    if root.mount != parent.mount {
        return Err(RecursionRefusal::RootOnAnotherMount {
            parent_mount: parent.mount,
            root_mount: root.mount,
        });
    }
    Ok(())
}

/// Refuse to walk a directory descriptor that is not the directory that was measured.
///
/// `expected` is what `fstatat` reported for the name before the descriptor was opened, and it was
/// always a directory, so the comparison also refuses a name that became a file or a link.
fn require_opened_directory(
    expected: EntryIdentity,
    opened: EntryIdentity,
) -> Result<(), RecursionRefusal> {
    #[cfg(test)]
    let opened = simulated_metadata::opened_directory(opened);
    if opened != expected {
        return Err(RecursionRefusal::OpenedDirectoryChanged { expected, opened });
    }
    Ok(())
}

/// Refuse a folder whose name stopped naming the directory that was measured.
///
/// This is a check between two system calls, not an atomic name-conditional removal, and must
/// never be read as one. The removal itself goes through [`remove_if_reviewed`], which moves the
/// name to a private name first and removes only the object it measures there.
fn require_name_unchanged(
    expected: EntryIdentity,
    found: EntryIdentity,
) -> Result<(), RecursionRefusal> {
    if found != expected {
        return Err(RecursionRefusal::DirectoryNameChanged { expected, found });
    }
    Ok(())
}

/// What one name below a reviewed folder reached when the review recorded it: the object, not the
/// name. The birth time tells a recreated object that reuses a freed inode number from the
/// reviewed one; it never changes during an object's life, unlike the change and modification
/// times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReviewedStamp {
    inode: u64,
    kind: AnchoredEntryKind,
    born_sec: i64,
    born_nsec: u32,
}

/// The most entries one reviewed folder may hold. Each costs about 40 bytes of memory while the
/// operation is staged; a larger tree is refused at review instead of being removed unrecorded.
pub const MAX_REVIEWED_ENTRIES: usize = 4_000_000;

/// Every entry below a reviewed folder, recorded when the operation is staged (S6).
///
/// Entries are keyed by the inode of the reviewed folder that holds them and their name, and each
/// records the object that name reached. A permanent recursive deletion removes a name only while
/// it still reaches that object, inside a folder that is itself the reviewed one. An entry added
/// after the review, a reviewed entry replaced by another object, and a new name for a reviewed
/// object are therefore kept, and so is every folder that holds one. This makes no claim that the
/// removal of a whole folder is atomic: it is a sequence of single removals, each checked.
#[derive(Clone)]
pub struct ReviewedTree {
    keys: std::collections::hash_map::RandomState,
    device: u64,
    mount: u64,
    root: ReviewedStamp,
    entries: std::collections::HashMap<u64, ReviewedStamp>,
}

impl std::fmt::Debug for ReviewedTree {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReviewedTree")
            .field("device", &self.device)
            .field("root", &self.root)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl ReviewedTree {
    /// Record the folder `path` and everything below it. The same rules as the removal apply:
    /// every entry must belong to the current user, sit on the folder's device and mount, and
    /// report a birth time; otherwise the folder cannot be reviewed exactly and is refused.
    pub fn measure(path: &Path) -> io::Result<Self> {
        Self::measure_cancellable(path, None)
    }

    /// [`Self::measure`], stopping with [`io::ErrorKind::Interrupted`] once `cancel` is cancelled.
    /// A cancelled measurement yields no tree, so nothing can be authorized from it.
    pub fn measure_cancellable(
        path: &Path,
        cancel: Option<&crate::cancellation::CancellationToken>,
    ) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
        let c_name = CString::new(name.as_bytes())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let parent_dir = directory_fd(parent)?;
        Self::measure_at(parent_dir.fd(), &c_name, cancel)
    }

    fn measure_at(
        parent_fd: RawFd,
        name: &CStr,
        cancel: Option<&crate::cancellation::CancellationToken>,
    ) -> io::Result<Self> {
        let (identity, stamp) = measure_entry(parent_fd, name)?;
        if identity.kind != AnchoredEntryKind::Directory {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "only a folder has a reviewed tree",
            ));
        }
        let root = require_stamp(stamp, name)?;
        let mut tree = Self {
            keys: std::collections::hash_map::RandomState::new(),
            device: identity.device,
            mount: identity.mount,
            root,
            entries: std::collections::HashMap::new(),
        };
        tree.record_contents(parent_fd, name, identity, 0, cancel)?;
        Ok(tree)
    }

    /// How many entries below the folder were recorded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn key(&self, folder_inode: u64, name: &[u8]) -> u64 {
        use std::hash::BuildHasher;
        self.keys.hash_one((folder_inode, name))
    }

    /// Whether `name` inside the reviewed folder `folder_inode` still reaches the object the
    /// review recorded for it.
    fn reviewed(&self, folder_inode: u64, name: &[u8], found: Option<ReviewedStamp>) -> bool {
        found.is_some() && self.entries.get(&self.key(folder_inode, name)).copied() == found
    }

    fn record_contents(
        &mut self,
        parent_fd: RawFd,
        dir_name: &CStr,
        expected: EntryIdentity,
        depth: usize,
        cancel: Option<&crate::cancellation::CancellationToken>,
    ) -> io::Result<()> {
        if cancel.is_some_and(|cancel| cancel.is_cancelled()) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "the review preparation was cancelled",
            ));
        }
        if depth >= MAX_REMOVAL_DEPTH {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "the folder is nested more than {MAX_REMOVAL_DEPTH} levels deep; nothing was removed"
                ),
            ));
        }
        let guard = open_measured_directory(parent_fd, dir_name, expected)?;
        let folder_inode = expected.inode;
        let uid = unsafe { libc::getuid() };
        for name_bytes in list_names(guard.fd())? {
            let name = c_child_name(OsStr::from_bytes(&name_bytes))?;
            #[cfg(test)]
            simulated_vanish::before_measure(guard.fd(), &name);
            let (entry, stamp) = match measure_entry(guard.fd(), &name) {
                Ok(measured) => measured,
                // Removed while it was being listed: it is simply not part of the review.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if entry.owner != uid {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "nested entry is not owned by the current user: {}; nothing was removed",
                        name.to_string_lossy()
                    ),
                ));
            }
            if entry.device != self.device || entry.mount != self.mount {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "a filesystem or mount boundary lies below: {}; nothing was removed",
                        name.to_string_lossy()
                    ),
                ));
            }
            let stamp = require_stamp(stamp, &name)?;
            if self.entries.len() >= MAX_REVIEWED_ENTRIES {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "the folder holds more than {MAX_REVIEWED_ENTRIES} entries, too many to review one by one; nothing was removed"
                    ),
                ));
            }
            let key = self.key(folder_inode, &name_bytes);
            self.entries.insert(key, stamp);
            if entry.kind == AnchoredEntryKind::Directory {
                match self.record_contents(guard.fd(), &name, entry, depth + 1, cancel) {
                    // The folder vanished after it was listed: its contents are not reviewed, so
                    // none of them can be removed.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    result => result?,
                }
            }
        }
        Ok(())
    }
}

/// What a reviewed recursive deletion left in place because the review did not cover it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemovalOutcome {
    /// Entries kept: added after the review, replaced since, or new names for reviewed objects.
    /// A folder kept only because it still holds such an entry is not counted again.
    pub kept_unreviewed: usize,
    /// Up to [`KEPT_EXAMPLES`] of them, relative to the reviewed folder.
    pub kept_examples: Vec<String>,
}

/// How many kept entries a [`RemovalOutcome`] names.
pub const KEPT_EXAMPLES: usize = 3;

impl RemovalOutcome {
    fn keep(&mut self, relative: &Path) {
        self.kept_unreviewed += 1;
        if self.kept_examples.len() < KEPT_EXAMPLES {
            self.kept_examples
                .push(relative.to_string_lossy().into_owned());
        }
    }

    pub fn merge(&mut self, other: RemovalOutcome) {
        self.kept_unreviewed += other.kept_unreviewed;
        for example in other.kept_examples {
            if self.kept_examples.len() < KEPT_EXAMPLES {
                self.kept_examples.push(example);
            }
        }
    }
}

/// `statx` of one name: its identity for the boundary checks and, when the filesystem reports a
/// birth time, the stamp a reviewed tree records.
fn measure_entry(
    directory: RawFd,
    name: &CStr,
) -> io::Result<(EntryIdentity, Option<ReviewedStamp>)> {
    let mut stx: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `stx` is a valid out-pointer.
    let res = unsafe {
        libc::statx(
            directory,
            name.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_BASIC_STATS | libc::STATX_MNT_ID | libc::STATX_BTIME,
            &mut stx,
        )
    };
    if res != 0 {
        return Err(io::Error::last_os_error());
    }
    if stx.stx_mask & libc::STATX_MNT_ID == 0 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the kernel does not report mount ids (Linux 5.8 or later is needed), so a mount point cannot be recognised; nothing was removed",
        ));
    }
    let identity = EntryIdentity::of(&stx);
    let stamp = (stx.stx_mask & libc::STATX_BTIME != 0).then_some(ReviewedStamp {
        inode: stx.stx_ino,
        kind: identity.kind,
        born_sec: stx.stx_btime.tv_sec,
        born_nsec: stx.stx_btime.tv_nsec,
    });
    Ok((identity, stamp))
}

fn require_stamp(stamp: Option<ReviewedStamp>, name: &CStr) -> io::Result<ReviewedStamp> {
    stamp.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "{} is on a filesystem that does not record when files were created, so an entry added after the review could not be told apart from a reviewed one; nothing was removed",
                name.to_string_lossy()
            ),
        )
    })
}

/// Open the directory `dir_name` inside `parent_fd` without following a link, and prove the
/// descriptor names the directory that was measured as `expected`.
fn open_measured_directory(
    parent_fd: RawFd,
    dir_name: &CStr,
    expected: EntryIdentity,
) -> io::Result<DirFdGuard> {
    let fd = unsafe {
        libc::openat(
            parent_fd,
            dir_name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let guard = DirFdGuard(fd);
    let opened = EntryIdentity::of_descriptor(guard.fd())?;
    require_opened_directory(expected, opened).map_err(RecursionRefusal::into_io_error)?;
    Ok(guard)
}

/// Every name of an open directory except `.` and `..`, read before anything in it is removed.
fn list_names(dir_fd: RawFd) -> io::Result<Vec<Vec<u8>>> {
    let dup_fd = duplicate_for_stream(dir_fd)?;
    let stream = unsafe { libc::fdopendir(dup_fd) };
    if stream.is_null() {
        let error = io::Error::last_os_error();
        unsafe {
            libc::close(dup_fd);
        }
        return Err(error);
    }
    let stream_guard = DirStreamGuard(stream);
    let mut names = Vec::new();
    while let Some(bytes) = next_entry_name(stream_guard.0)? {
        if bytes != b"." && bytes != b".." {
            names.push(bytes);
        }
    }
    Ok(names)
}

/// A private name in the same folder, used for the moment between the last check of an object
/// and its removal. Nothing else knows it, so nothing can be exchanged into it.
fn private_removal_name() -> io::Result<CString> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let unique = format!(
        "{REMOVING_PREFIX}{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    CString::new(unique).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

/// Remove `name` inside `dir_fd` only if it is the reviewed object `stamp`.
///
/// Checking a name and then removing it is two lookups, and a program that replaces files by
/// renaming a new one over the old name could slip its new file in between. So the name is first
/// moved to a private name (never over anything), the object is measured there, and only the
/// reviewed object is removed; anything else is put back where it was and kept. A folder that
/// gained an entry since it was emptied is put back and kept the same way.
fn remove_if_reviewed(
    dir_fd: RawFd,
    name: &CStr,
    stamp: ReviewedStamp,
    outcome: &mut RemovalOutcome,
    relative: &Path,
) -> io::Result<()> {
    let private = private_removal_name()?;
    match rename_noreplace(dir_fd, name, dir_fd, &private) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let found = measure_entry(dir_fd, &private).map(|(_, stamp)| stamp);
    let is_reviewed = matches!(found, Ok(Some(found)) if found == stamp);
    if is_reviewed {
        let flags = if stamp.kind == AnchoredEntryKind::Directory {
            libc::AT_REMOVEDIR
        } else {
            0
        };
        if unsafe { libc::unlinkat(dir_fd, private.as_ptr(), flags) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        let not_empty = matches!(error.raw_os_error(), Some(libc::ENOTEMPTY | libc::EEXIST));
        put_back(dir_fd, &private, name)?;
        if not_empty {
            outcome.keep(relative);
            return Ok(());
        }
        return Err(error);
    }
    put_back(dir_fd, &private, name)?;
    outcome.keep(relative);
    Ok(())
}

/// Move an object from its private name back to the name it had. When that name was taken again in
/// the meantime the object stays, intact, under the private name next to it, and the error says so.
fn put_back(dir_fd: RawFd, private: &CStr, name: &CStr) -> io::Result<()> {
    rename_noreplace(dir_fd, private, dir_fd, name).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} changed while it was being removed and its name is taken again; it was kept as {} next to it",
                name.to_string_lossy(),
                private.to_string_lossy()
            ),
        )
    })
}

/// Remove one entry `name` of the reviewed folder pinned by `dir_fd` (inode `folder_inode`),
/// recursing into a reviewed folder, and keeping whatever the review did not record.
fn remove_reviewed_entry(
    dir_fd: RawFd,
    folder_inode: u64,
    name: &CStr,
    tree: &ReviewedTree,
    depth: usize,
    outcome: &mut RemovalOutcome,
    relative: &Path,
) -> io::Result<()> {
    #[cfg(test)]
    simulated_vanish::before_measure(dir_fd, name);
    let (entry, found) = match measure_entry(dir_fd, name) {
        Ok(measured) => measured,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if entry.owner != unsafe { libc::getuid() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "nested entry is not owned by the current user: {}",
                name.to_string_lossy()
            ),
        ));
    }
    if entry.device != tree.device || entry.mount != tree.mount {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "refusing to cross a filesystem or mount boundary below: {}",
                name.to_string_lossy()
            ),
        ));
    }
    if !tree.reviewed(folder_inode, name.to_bytes(), found) {
        outcome.keep(relative);
        return Ok(());
    }
    let Some(stamp) = found else {
        outcome.keep(relative);
        return Ok(());
    };
    if entry.kind == AnchoredEntryKind::Directory {
        let kept_before = outcome.kept_unreviewed;
        match remove_reviewed_contents(dir_fd, name, entry, tree, depth + 1, outcome, relative) {
            // The folder was removed or renamed by another program after it was measured.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        }
        if outcome.kept_unreviewed > kept_before {
            // The folder still holds what the review did not cover; it stays with it.
            return Ok(());
        }
    }
    remove_if_reviewed(dir_fd, name, stamp, outcome, relative)
}

/// Remove the reviewed contents of the folder `dir_name` inside `parent_fd`, measured as
/// `expected`. The descriptor opened here must name that folder before anything in it is touched.
fn remove_reviewed_contents(
    parent_fd: RawFd,
    dir_name: &CStr,
    expected: EntryIdentity,
    tree: &ReviewedTree,
    depth: usize,
    outcome: &mut RemovalOutcome,
    relative: &Path,
) -> io::Result<()> {
    // The review refuses deeper trees; this holds even if the tree grew after it.
    if depth >= MAX_REMOVAL_DEPTH {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the folder became nested more than {MAX_REMOVAL_DEPTH} levels deep"),
        ));
    }
    let guard = open_measured_directory(parent_fd, dir_name, expected)?;
    for name_bytes in list_names(guard.fd())? {
        let name = c_child_name(OsStr::from_bytes(&name_bytes))?;
        let child = relative.join(OsStr::from_bytes(&name_bytes));
        remove_reviewed_entry(
            guard.fd(),
            expected.inode,
            &name,
            tree,
            depth,
            outcome,
            &child,
        )?;
    }
    Ok(())
}

/// The tree to remove for a folder target: the reviewed one, or, for a removal that had no review,
/// what the folder holds right now. A reviewed folder without a recorded tree is refused.
fn tree_for_folder<'a>(
    parent_fd: RawFd,
    name: &CStr,
    expected: Option<&str>,
    tree: Option<&'a ReviewedTree>,
) -> io::Result<std::borrow::Cow<'a, ReviewedTree>> {
    match (tree, expected) {
        (Some(tree), _) => Ok(std::borrow::Cow::Borrowed(tree)),
        (None, Some(_)) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the review recorded no list of this folder's contents; nothing was removed",
        )),
        (None, None) => Ok(std::borrow::Cow::Owned(ReviewedTree::measure_at(
            parent_fd, name, None,
        )?)),
    }
}

/// Refuse a folder whose name no longer reaches the folder the tree was recorded for.
fn require_tree_root(
    tree: &ReviewedTree,
    found: EntryIdentity,
    stamp: Option<ReviewedStamp>,
) -> io::Result<()> {
    if found.device != tree.device || found.mount != tree.mount || stamp != Some(tree.root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the folder is no longer the one that was reviewed; nothing was removed",
        ));
    }
    Ok(())
}

/// Delete one name reached through a pinned parent descriptor.
///
/// The name is measured inside the parent descriptor and the caller's `authorize` closure runs
/// before anything is removed. A directory is entered only after the target is proven to be on the
/// parent's device, so a mount point below the reviewed path is refused before a single child is
/// looked at. Its contents are then removed through descriptors that are each compared with the
/// identity measured for them, and only the entries a reviewed tree recorded are removed. A
/// symbolic link is removed as a link and never followed, so its target is untouched.
pub fn remove_validated_path<F>(path: &Path, authorize: F) -> io::Result<()>
where
    F: Fn() -> Result<(), PathSafetyError>,
{
    remove_reviewed_path(path, None, None, authorize).map(|_| ())
}

/// [`remove_validated_path`] for a reviewed target: when `expected` is given, the object the name
/// reaches inside the pinned parent must still be the one the review recorded (see
/// [`identity_at`]), or nothing is removed. A reviewed folder needs the [`ReviewedTree`] recorded
/// with it; whatever that tree does not list is kept and counted in the outcome.
pub fn remove_reviewed_path<F>(
    path: &Path,
    expected: Option<&str>,
    tree: Option<&ReviewedTree>,
    authorize: F,
) -> io::Result<RemovalOutcome>
where
    F: Fn() -> Result<(), PathSafetyError>,
{
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let c_name = CString::new(file_name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;

    let dir_guard = directory_fd(parent)?;
    let dir_fd = dir_guard.fd();

    authorize().map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;

    let mut stat_buf: libc::stat = unsafe { std::mem::zeroed() };
    let res = unsafe {
        libc::fstatat(
            dir_fd,
            c_name.as_ptr(),
            &mut stat_buf,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if res != 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::NotFound {
            return Ok(RemovalOutcome::default());
        }
        return Err(err);
    }

    if let Some(expected) = expected {
        require_reviewed_identity(dir_fd, &c_name, expected)?;
    }
    let target = EntryIdentity::at(dir_fd, &c_name)?;
    // The identity check and this measurement are two lookups: the object measured here (and
    // walked below) must be the reviewed one, not whatever the name was swapped to in between.
    if let Some(expected) = expected {
        require_same_object(expected, target)?;
    }
    let uid = unsafe { libc::getuid() };
    if target.owner != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "target is not owned by the current user",
        ));
    }

    let mut outcome = RemovalOutcome::default();
    if target.kind == AnchoredEntryKind::Directory {
        // The root target must sit on the device of the directory that pins it. A mount point below
        // the reviewed path is refused here, before its first child is removed.
        let parent_directory = EntryIdentity::of_descriptor(dir_fd)?;
        require_same_device(parent_directory, target).map_err(RecursionRefusal::into_io_error)?;
        let tree = tree_for_folder(dir_fd, &c_name, expected, tree)?;
        let (measured, stamp) = measure_entry(dir_fd, &c_name)?;
        require_tree_root(&tree, measured, stamp)?;
        require_name_unchanged(target, measured).map_err(RecursionRefusal::into_io_error)?;
        // Check the whole tree before the first removal, so an item that has to be refused is
        // refused whole instead of after part of it was already deleted.
        precheck_tree(dir_fd, &c_name, target)?;
        remove_reviewed_contents(
            dir_fd,
            &c_name,
            target,
            &tree,
            0,
            &mut outcome,
            Path::new(""),
        )?;
        if outcome.kept_unreviewed > 0 {
            // The folder still holds what the review did not cover; it stays with it.
            return Ok(outcome);
        }
        let root = tree.root;
        remove_if_reviewed(dir_fd, &c_name, root, &mut outcome, Path::new("."))?;
        if outcome.kept_unreviewed > 0 {
            return Ok(outcome);
        }
    } else if let Some(expected) = expected {
        // Checking a name and then unlinking it is two lookups: another object exchanged into
        // the name in between would be removed instead. So the name is first moved to a private
        // name (never over anything), the full reviewed identity is checked there, and only the
        // reviewed object is unlinked; anything else is put back where it was.
        remove_reviewed_non_directory(dir_fd, &c_name, expected)?;
        return Ok(outcome);
    } else {
        let unlink_res = unsafe { libc::unlinkat(dir_fd, c_name.as_ptr(), 0) };
        if unlink_res != 0 {
            return Err(io::Error::last_os_error());
        }
    }

    // Verify post-condition
    let verify_res = unsafe {
        libc::fstatat(
            dir_fd,
            c_name.as_ptr(),
            &mut stat_buf,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if verify_res == 0 {
        return Err(io::Error::other("target still exists after deletion"));
    }

    Ok(outcome)
}

/// Prefix of the private name a reviewed file is moved to just before it is unlinked. An
/// interrupted run (power loss, kill -9 in that window) can leave one behind; it is the reviewed
/// file, intact, next to where it was.
pub const REMOVING_PREFIX: &str = ".tuxmaid-removing-";

fn remove_reviewed_non_directory(dir_fd: RawFd, name: &CStr, expected: &str) -> io::Result<()> {
    let private = private_removal_name()?;
    rename_noreplace(dir_fd, name, dir_fd, &private)?;
    match identity_at(dir_fd, &private) {
        Ok(found) if found == expected => {
            if unsafe { libc::unlinkat(dir_fd, private.as_ptr(), 0) } != 0 {
                let error = io::Error::last_os_error();
                let _ = rename_noreplace(dir_fd, &private, dir_fd, name);
                return Err(error);
            }
            Ok(())
        }
        _ => match rename_noreplace(dir_fd, &private, dir_fd, name) {
            Ok(()) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} changed while it was being removed; it was put back and nothing was removed",
                    name.to_string_lossy()
                ),
            )),
            Err(_) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} changed while it was being removed and its name is taken again; it was kept as {} next to it",
                    name.to_string_lossy(),
                    private.to_string_lossy()
                ),
            )),
        },
    }
}

/// Read-only pass over the directory `dir_name` inside `parent_fd`: every entry must belong to
/// the current user and sit on the reviewed directory's device and mount. Nothing is removed;
/// the first violation refuses the whole item. The removal walk repeats every check, so a change
/// after this pass still fails closed.
fn precheck_tree(parent_fd: RawFd, dir_name: &CStr, expected: EntryIdentity) -> io::Result<()> {
    precheck_tree_at_depth(parent_fd, dir_name, expected, 0)
}

/// How deep the deletion walk goes. Each level holds a descriptor and a stack frame; a tree deeper
/// than this is refused whole by the read-only precheck, before anything is removed, instead of
/// exhausting descriptors or the stack half way through.
pub const MAX_REMOVAL_DEPTH: usize = 256;

fn precheck_tree_at_depth(
    parent_fd: RawFd,
    dir_name: &CStr,
    expected: EntryIdentity,
    depth: usize,
) -> io::Result<()> {
    if depth >= MAX_REMOVAL_DEPTH {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "the folder is nested more than {MAX_REMOVAL_DEPTH} levels deep; nothing was removed"
            ),
        ));
    }
    let dir_fd = unsafe {
        libc::openat(
            parent_fd,
            dir_name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if dir_fd < 0 {
        let error = io::Error::last_os_error();
        // A folder below the root that another program removed or renamed after it was listed is
        // simply no longer part of the tree: nothing in it can be removed by this item.
        if depth > 0 && error.kind() == io::ErrorKind::NotFound {
            return Ok(());
        }
        return Err(error);
    }
    let guard = DirFdGuard(dir_fd);
    let opened = EntryIdentity::of_descriptor(guard.fd())?;
    require_opened_directory(expected, opened).map_err(RecursionRefusal::into_io_error)?;
    let dup_fd = duplicate_for_stream(guard.fd())?;
    let stream = unsafe { libc::fdopendir(dup_fd) };
    if stream.is_null() {
        let error = io::Error::last_os_error();
        unsafe {
            libc::close(dup_fd);
        }
        return Err(error);
    }
    let stream_guard = DirStreamGuard(stream);
    let uid = unsafe { libc::getuid() };
    while let Some(name_bytes) = next_entry_name(stream_guard.0)? {
        if name_bytes == b"." || name_bytes == b".." {
            continue;
        }
        let name = c_child_name(OsStr::from_bytes(&name_bytes))?;
        #[cfg(test)]
        simulated_vanish::before_measure(guard.fd(), &name);
        let entry = match EntryIdentity::at(guard.fd(), &name) {
            Ok(entry) => entry,
            // Listed, then removed or renamed by another program: no longer part of the tree.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if entry.owner != uid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "nested entry is not owned by the current user: {}; nothing was removed",
                    name.to_string_lossy()
                ),
            ));
        }
        if entry.device != expected.device || entry.mount != expected.mount {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "a filesystem or mount boundary lies below: {}; nothing was removed",
                    name.to_string_lossy()
                ),
            ));
        }
        if entry.kind == AnchoredEntryKind::Directory {
            precheck_tree_at_depth(guard.fd(), &name, entry, depth + 1)?;
        }
    }
    Ok(())
}

/// The same read-only check for a directory reached by path, before its children are removed one
/// by one.
pub fn require_whole_tree_removable(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let c_name = CString::new(name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let dir = directory_fd(parent)?;
    let target = EntryIdentity::at(dir.fd(), &c_name)?;
    if target.kind != AnchoredEntryKind::Directory {
        return Ok(());
    }
    precheck_tree(dir.fd(), &c_name, target)
}

/// Refuse when `found` is not the object whose reviewed identity is `expected`: the device and
/// inode it starts with. Two objects that exist at once never share both.
fn require_same_object(expected: &str, found: EntryIdentity) -> io::Result<()> {
    require_same_dev_ino(expected, found.device, found.inode)
}

/// The device and inode a reviewed identity string starts with must be `device` and `inode`.
pub(crate) fn require_same_dev_ino(expected: &str, device: u64, inode: u64) -> io::Result<()> {
    let mut parts = expected.split(':');
    let reviewed = (parts.next(), parts.next());
    let measured = (device.to_string(), inode.to_string());
    if reviewed != (Some(measured.0.as_str()), Some(measured.1.as_str())) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the item changed while it was checked; nothing was removed",
        ));
    }
    Ok(())
}

/// Remove every reviewed child of the reviewed directory `root`, all through one descriptor.
///
/// The root's name is resolved once: its identity must be `expected` (when given), the measured
/// object must be that same reviewed object and the folder the `tree` was recorded for, the whole
/// tree is checked read-only, and the root is then opened and bound to that measurement. Listing
/// and every removal happen relative to that descriptor, so renaming or exchanging the root
/// afterwards cannot redirect the removal into another directory. `authorize_child` judges each
/// child's path (protection rules); a child it refuses, or one that fails, is reported and the
/// others are still removed. Entries the tree does not record are kept and counted.
pub fn remove_children_reviewed<F>(
    root: &Path,
    expected: Option<&str>,
    tree: Option<&ReviewedTree>,
    authorize_child: F,
) -> io::Result<(Vec<String>, RemovalOutcome)>
where
    F: Fn(&Path) -> Result<(), String>,
{
    let parent = root
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let name = root
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let c_name = CString::new(name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let parent_dir = directory_fd(parent)?;
    if let Some(expected) = expected {
        require_reviewed_identity(parent_dir.fd(), &c_name, expected)?;
    }
    let target = EntryIdentity::at(parent_dir.fd(), &c_name)?;
    if let Some(expected) = expected {
        require_same_object(expected, target)?;
    }
    if target.kind != AnchoredEntryKind::Directory {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the cleanup root is not a directory",
        ));
    }
    if target.owner != unsafe { libc::getuid() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the cleanup root is not owned by the current user",
        ));
    }
    require_same_device(EntryIdentity::of_descriptor(parent_dir.fd())?, target)
        .map_err(RecursionRefusal::into_io_error)?;
    let tree = tree_for_folder(parent_dir.fd(), &c_name, expected, tree)?;
    let (measured, stamp) = measure_entry(parent_dir.fd(), &c_name)?;
    require_tree_root(&tree, measured, stamp)?;
    precheck_tree(parent_dir.fd(), &c_name, target)?;

    let root_guard = open_measured_directory(parent_dir.fd(), &c_name, target)?;
    let mut failures = Vec::new();
    let mut outcome = RemovalOutcome::default();
    for bytes in list_names(root_guard.fd())? {
        let child = root.join(OsStr::from_bytes(&bytes));
        if let Err(error) = authorize_child(&child) {
            failures.push(format!("{}: {error}", child.display()));
            continue;
        }
        let result = c_child_name(OsStr::from_bytes(&bytes)).and_then(|c_child| {
            remove_reviewed_entry(
                root_guard.fd(),
                target.inode,
                &c_child,
                &tree,
                0,
                &mut outcome,
                Path::new(OsStr::from_bytes(&bytes)),
            )
        });
        if let Err(error) = result {
            failures.push(format!("{}: {error}", child.display()));
        }
    }
    Ok((failures, outcome))
}

/// `renameat2(2)` with `RENAME_NOREPLACE`: the rename fails with `EEXIST` instead of replacing an
/// existing destination, atomically, in the kernel.
///
/// Called through `syscall(2)` so the binary does not depend on a C library wrapper. A filesystem
/// that does not support the flag returns `EINVAL`, and a cross-device move returns `EXDEV`; both
/// are returned to the caller as errors. Neither is ever turned into a copy-and-delete or an
/// overwrite-capable rename: Trash moves and restores fail closed instead.
fn rename_noreplace(
    from_dir: libc::c_int,
    from: &CStr,
    to_dir: libc::c_int,
    to: &CStr,
) -> io::Result<()> {
    // SAFETY: both names are NUL-terminated C strings that outlive the call, and both
    // descriptors are open directory descriptors owned by the caller.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            from_dir,
            from.as_ptr(),
            to_dir,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn rename_exclusive<F>(
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
    authorize: F,
) -> io::Result<()>
where
    F: Fn() -> Result<(), PathSafetyError>,
{
    let source_parent = source
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "source has no parent"))?;
    let source_name = source
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "source has no file name"))?;
    let destination_parent = destination
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "destination has no parent"))?;
    let destination_name = destination.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "destination has no file name")
    })?;

    let c_source = CString::new(source_name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let c_destination = CString::new(destination_name.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;

    let source_dir = directory_fd(source_parent)?;
    let destination_dir = directory_fd(destination_parent)?;
    authorize().map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;

    let mut source_stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe {
        libc::fstatat(
            source_dir.fd(),
            c_source.as_ptr(),
            &mut source_stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // The object measured here, and compared after the move, must be the recorded one.
    if let Some(expected) = expected {
        require_same_dev_ino(expected, source_stat.st_dev, source_stat.st_ino)?;
    }
    let uid = unsafe { libc::getuid() };
    if source_stat.st_uid != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "source is not owned by the current user",
        ));
    }
    if (source_stat.st_mode & libc::S_IFMT) == libc::S_IFLNK {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "symlink sources are not restorable",
        ));
    }

    let mut destination_stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe {
        libc::fstatat(
            destination_dir.fd(),
            c_destination.as_ptr(),
            &mut destination_stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } == 0
    {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "restore destination already exists",
        ));
    }

    rename_noreplace(
        source_dir.fd(),
        &c_source,
        destination_dir.fd(),
        &c_destination,
    )?;

    let mut moved_stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe {
        libc::fstatat(
            destination_dir.fd(),
            c_destination.as_ptr(),
            &mut moved_stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if (source_stat.st_dev, source_stat.st_ino) != (moved_stat.st_dev, moved_stat.st_ino) {
        // Another object took the source name just before the rename: put it back (never over
        // anything) instead of leaving it at the destination.
        return Err(
            match rename_noreplace(
                destination_dir.fd(),
                &c_destination,
                source_dir.fd(),
                &c_source,
            ) {
                Ok(()) => io::Error::other(
                    "the item changed during the restore; it was put back and nothing was restored",
                ),
                Err(_) => io::Error::other(format!(
                    "the item changed during the restore and could not be put back; it is at {}",
                    destination.display()
                )),
            },
        );
    }

    if unsafe {
        libc::fstatat(
            source_dir.fd(),
            c_source.as_ptr(),
            &mut source_stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } == 0
    {
        return Err(io::Error::other("restore source still exists after move"));
    }

    Ok(())
}

#[cfg(test)]
mod fixtures {
    use std::fs;
    use std::path::PathBuf;

    /// A temp root without symlinked ancestors, because every component is opened with `O_NOFOLLOW`.
    ///
    /// `TMPDIR` may sit below a symlinked directory, so the fixture is addressed by its canonical
    /// path instead of by the path `tempfile` created.
    pub fn anchored_root(fixture: &tempfile::TempDir) -> PathBuf {
        fs::canonicalize(fixture.path()).expect("canonical fixture root")
    }
}

#[cfg(test)]
mod close_on_exec_tests {
    use super::fixtures;
    use super::*;
    use std::fs;

    /// The per-descriptor flags `F_GETFD` reports for a descriptor that is still open.
    fn descriptor_flags(descriptor: RawFd) -> libc::c_int {
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        assert!(
            flags >= 0,
            "F_GETFD must report the flags of an open descriptor: {}",
            io::Error::last_os_error()
        );
        flags
    }

    #[test]
    fn every_pinned_directory_descriptor_is_close_on_exec() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        fs::create_dir(root.join("child")).expect("child directory");

        // The root open plus one `openat` per path component: a descriptor a spawned process could
        // inherit would name a directory of the user's home, so none of them may be inheritable.
        let directory = AnchoredDirectory::open(&root).expect("open fixture root");
        assert_ne!(
            descriptor_flags(directory.guard.fd()) & libc::FD_CLOEXEC,
            0,
            "the pinned directory descriptor must close on exec"
        );

        let child = directory
            .open_child(OsStr::new("child"))
            .expect("open child directory");
        assert_ne!(
            descriptor_flags(child.guard.fd()) & libc::FD_CLOEXEC,
            0,
            "an opened child directory descriptor must close on exec"
        );
    }

    #[test]
    fn the_directory_stream_duplicate_is_close_on_exec() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        let directory = AnchoredDirectory::open(&root).expect("open fixture root");

        // `fdopendir` reads through this duplicate, so it has to be created close-on-exec: a
        // process started during the walk must not inherit a descriptor into the directory.
        let duplicate = duplicate_for_stream(directory.guard.fd()).expect("duplicate descriptor");
        assert_ne!(
            descriptor_flags(duplicate) & libc::FD_CLOEXEC,
            0,
            "the stream duplicate must close on exec"
        );
        unsafe {
            libc::close(duplicate);
        }
    }
}

/// The three rules the deletion walk applies before it destroys anything.
///
/// A filesystem cannot be asked to produce a mount point, another owner or a swapped directory on
/// demand, so the rules are exercised with the metadata they compare: the guards are the whole
/// decision, and each test fails if its comparison is weakened or removed.
#[cfg(test)]
mod deletion_guard_tests {
    use super::*;

    const DIRECTORY: AnchoredEntryKind = AnchoredEntryKind::Directory;

    fn identity(device: u64, inode: u64, owner: u32, kind: AnchoredEntryKind) -> EntryIdentity {
        EntryIdentity {
            device,
            inode,
            owner,
            kind,
            mount: 0,
        }
    }

    #[test]
    fn identity_strength_needs_a_generation_or_a_birth_time() {
        // Captured on ext4, tmpfs, vfat and ramfs (scripts/test-filesystems.sh probe).
        assert!(identity_is_strong(
            "1792:37:g1406757887:b1796572605.730712544"
        ));
        assert!(identity_is_strong("183:2:b1796572605.731614493"));
        assert!(identity_is_strong("1797:4:b1796572605.730000000"));
        assert!(!identity_is_strong("186:3102891"));
        assert!(!identity_is_strong(ABSENT_IDENTITY));
    }

    #[test]
    fn a_root_on_another_device_is_refused() {
        let parent = identity(7, 2, 501, DIRECTORY);
        let root = identity(7, 11, 501, DIRECTORY);
        assert_eq!(
            require_same_device(parent, root),
            Ok(()),
            "a root on the parent's device is the reviewed object"
        );

        assert_eq!(
            require_same_device(parent, identity(8, 11, 501, DIRECTORY)),
            Err(RecursionRefusal::RootOnAnotherDevice {
                parent_device: 7,
                root_device: 8,
            }),
            "a root on another device is a mount point below the reviewed path"
        );
    }

    #[test]
    fn a_root_on_another_mount_of_the_same_device_is_refused() {
        let parent = identity(7, 2, 501, DIRECTORY);
        let bind_root = EntryIdentity {
            mount: 99,
            ..identity(7, 11, 501, DIRECTORY)
        };
        assert_eq!(
            require_same_device(parent, bind_root),
            Err(RecursionRefusal::RootOnAnotherMount {
                parent_mount: 0,
                root_mount: 99,
            }),
            "a bind mount keeps the device number but not the mount"
        );
    }

    #[test]
    fn an_opened_directory_must_still_be_the_measured_directory() {
        let expected = identity(7, 11, 501, DIRECTORY);
        assert_eq!(require_opened_directory(expected, expected), Ok(()));

        for (label, opened) in [
            ("another device", identity(8, 11, 501, DIRECTORY)),
            ("another inode", identity(7, 12, 501, DIRECTORY)),
            ("another owner", identity(7, 11, 502, DIRECTORY)),
            (
                "a regular file",
                identity(7, 11, 501, AnchoredEntryKind::File),
            ),
            (
                "a symbolic link",
                identity(7, 11, 501, AnchoredEntryKind::Symlink),
            ),
        ] {
            assert_eq!(
                require_opened_directory(expected, opened),
                Err(RecursionRefusal::OpenedDirectoryChanged { expected, opened }),
                "a descriptor naming {label} must not be walked"
            );
        }
    }

    #[test]
    fn a_name_must_still_name_the_measured_directory_before_removal() {
        let expected = identity(7, 11, 501, DIRECTORY);
        assert_eq!(require_name_unchanged(expected, expected), Ok(()));

        for (label, found) in [
            ("another device", identity(8, 11, 501, DIRECTORY)),
            ("another inode", identity(7, 13, 501, DIRECTORY)),
            ("another owner", identity(7, 11, 502, DIRECTORY)),
            (
                "a regular file",
                identity(7, 11, 501, AnchoredEntryKind::File),
            ),
        ] {
            assert_eq!(
                require_name_unchanged(expected, found),
                Err(RecursionRefusal::DirectoryNameChanged { expected, found }),
                "a name that became {label} must not be removed"
            );
        }
    }

    #[test]
    fn every_refusal_fails_closed() {
        let expected = identity(7, 11, 501, DIRECTORY);
        for refusal in [
            RecursionRefusal::RootOnAnotherDevice {
                parent_device: 7,
                root_device: 8,
            },
            RecursionRefusal::OpenedDirectoryChanged {
                expected,
                opened: identity(8, 11, 501, DIRECTORY),
            },
            RecursionRefusal::DirectoryNameChanged {
                expected,
                found: identity(7, 12, 501, DIRECTORY),
            },
        ] {
            assert_eq!(
                refusal.into_io_error().kind(),
                io::ErrorKind::PermissionDenied,
                "a refusal must surface as a permission error, never as a success"
            );
        }
    }
}

/// Deletion and single-basename behavior on disposable fixture directories.
///
/// Every fixture is a fresh temporary directory; nothing here touches the account's home folder,
/// and no filesystem is mounted to produce a state the tests could otherwise only race into.
#[cfg(test)]
mod deletion_fixture_tests {
    use super::fixtures;
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn a_disposable_directory_tree_is_removed_completely() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        let target = root.join("Cache");
        fs::create_dir_all(target.join("nested/deeper")).expect("fixture tree");
        fs::write(target.join("top.bin"), vec![0u8; 4096]).expect("fixture file");
        fs::write(target.join("nested/middle.bin"), vec![0u8; 4096]).expect("fixture file");
        fs::write(target.join("nested/deeper/bottom.bin"), vec![0u8; 4096]).expect("fixture file");
        let sibling = root.join("keep.txt");
        fs::write(&sibling, b"not reviewed").expect("fixture file");

        remove_validated_path(&target, || Ok(())).expect("a disposable directory is removable");

        assert!(!target.exists(), "the reviewed root must be gone");
        assert!(
            sibling.exists(),
            "a sibling of the reviewed root must remain"
        );
    }

    /// A reviewed tree with one file at each depth, so a walk that removes anything on its way down
    /// is visible at the top level, one level below and two levels below.
    fn reviewed_tree(root: &Path) -> PathBuf {
        let target = root.join("Cache");
        fs::create_dir_all(target.join("nested/deeper")).expect("fixture tree");
        fs::write(target.join("top.bin"), vec![0x11u8; 4096]).expect("fixture file");
        fs::write(target.join("nested/middle.bin"), vec![0x22u8; 4096]).expect("fixture file");
        fs::write(target.join("nested/deeper/bottom.bin"), vec![0x33u8; 4096])
            .expect("fixture file");
        target
    }

    /// Assert that a refused deletion removed no file and truncated no file.
    fn assert_reviewed_tree_is_whole(target: &Path) {
        for (relative, byte) in [
            ("top.bin", 0x11u8),
            ("nested/middle.bin", 0x22u8),
            ("nested/deeper/bottom.bin", 0x33u8),
        ] {
            let path = target.join(relative);
            let contents = fs::read(&path).unwrap_or_else(|error| {
                panic!("{relative} must survive a refused deletion: {error}")
            });
            assert_eq!(
                contents,
                vec![byte; 4096],
                "{relative} must keep its contents"
            );
        }
    }

    #[test]
    fn a_simulated_mount_point_at_the_root_leaves_the_reviewed_tree_whole() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        let target = reviewed_tree(&root);

        let error =
            simulated_metadata::with_simulated(simulated_metadata::Comparison::RootDevice, || {
                remove_validated_path(&target, || Ok(()))
            })
            .expect_err("a reviewed root that sits on another device must not be descended into");

        assert_eq!(
            error.kind(),
            io::ErrorKind::PermissionDenied,
            "the refusal must fail closed: {error}"
        );
        assert!(target.is_dir(), "the refused root must still exist");
        assert_reviewed_tree_is_whole(&target);

        // With the simulated metadata withdrawn the same tree is removable, so the refusal came
        // from the guard that was exercised and from nothing else in the fixture.
        remove_validated_path(&target, || Ok(())).expect("the fixture is removable on its own");
        assert!(!target.exists(), "the disarmed walk still deletes the tree");
    }

    #[test]
    fn a_simulated_replacement_of_the_opened_root_leaves_the_reviewed_tree_whole() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        let target = reviewed_tree(&root);

        let error = simulated_metadata::with_simulated(
            simulated_metadata::Comparison::OpenedDirectory,
            || remove_validated_path(&target, || Ok(())),
        )
        .expect_err("a directory descriptor that is not the measured directory must not be walked");

        assert_eq!(
            error.kind(),
            io::ErrorKind::PermissionDenied,
            "the refusal must fail closed: {error}"
        );
        assert!(target.is_dir(), "the refused root must still exist");
        assert_reviewed_tree_is_whole(&target);

        // With the simulated metadata withdrawn the same tree is removable, so the refusal came
        // from the guard that was exercised and from nothing else in the fixture.
        remove_validated_path(&target, || Ok(())).expect("the fixture is removable on its own");
        assert!(!target.exists(), "the disarmed walk still deletes the tree");
    }

    #[test]
    fn a_symlink_inside_the_tree_is_removed_as_a_link_and_its_target_survives() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        let outside = tempfile::tempdir().expect("outside fixture");
        let outside_file = outside.path().join("secret.bin");
        fs::write(&outside_file, b"outside the reviewed tree").expect("outside file");

        let target = root.join("Cache");
        fs::create_dir_all(target.join("nested")).expect("fixture tree");
        std::os::unix::fs::symlink(outside.path(), target.join("link")).expect("directory symlink");
        std::os::unix::fs::symlink(&outside_file, target.join("nested/file-link"))
            .expect("file symlink");

        remove_validated_path(&target, || Ok(())).expect("a disposable directory is removable");

        assert!(!target.exists(), "the reviewed root must be gone");
        assert!(
            outside_file.exists(),
            "a symbolic link is removed as a link and its target is never walked"
        );
    }

    #[test]
    fn an_anchored_directory_accepts_only_a_single_normal_basename() {
        let fixture = tempfile::tempdir().expect("fixture");
        let root = fixtures::anchored_root(&fixture);
        fs::create_dir(root.join("child")).expect("child directory");
        let directory = AnchoredDirectory::open(&root).expect("open fixture root");

        // `..` names the parent, `child/..` walks back out of the child and an absolute name leaves
        // the descriptor entirely, so each spelling would name something other than one child.
        for name in [
            "",
            ".",
            "..",
            "child/..",
            "../child",
            "/child",
            "child\u{0}",
        ] {
            let error = directory
                .entry(OsStr::new(name))
                .expect_err("a name that is not one normal basename must be refused");
            assert_eq!(
                error.kind(),
                io::ErrorKind::InvalidInput,
                "entry({name:?}) must be refused before the lookup"
            );
            let error = directory
                .open_child(OsStr::new(name))
                .err()
                .expect("a name that is not one normal basename must be refused");
            assert_eq!(
                error.kind(),
                io::ErrorKind::InvalidInput,
                "open_child({name:?}) must be refused before the open"
            );
        }

        assert_eq!(
            directory
                .entry(OsStr::new("child"))
                .expect("child entry")
                .kind,
            AnchoredEntryKind::Directory
        );
        assert!(
            directory.open_child(OsStr::new("child")).is_ok(),
            "one normal basename still names the child"
        );
    }
}

#[cfg(test)]
mod reviewed_object_tests {
    use super::*;

    fn tree_with(root: &Path) {
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/kept-going"), b"x").unwrap();
        std::fs::write(root.join("gone.tmp"), b"x").unwrap();
        std::fs::write(root.join("other"), b"x").unwrap();
    }

    /// Another program renamed a temporary file away after the precheck listed it: the precheck
    /// carries on instead of failing the whole item.
    #[test]
    fn the_precheck_tolerates_an_entry_that_vanished_after_listing() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("cache");
        tree_with(&root);
        simulated_vanish::with_vanishing("gone.tmp", || {
            require_whole_tree_removable(&root).expect("a vanished entry is not an error")
        });
        assert!(!root.join("gone.tmp").exists(), "the seam removed it");
    }

    #[test]
    fn recording_a_tree_tolerates_an_entry_that_vanished_after_listing() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("cache");
        tree_with(&root);
        let tree = simulated_vanish::with_vanishing("gone.tmp", || {
            ReviewedTree::measure(&root).expect("a vanished entry is not an error")
        });
        // Root's three entries minus the vanished one, plus the file in "sub".
        assert_eq!(tree.len(), 3);
    }

    #[test]
    fn a_removal_tolerates_an_entry_that_vanished_after_listing() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("cache");
        tree_with(&root);
        let tree = ReviewedTree::measure(&root).unwrap();
        let outcome = simulated_vanish::with_vanishing("gone.tmp", || {
            remove_reviewed_path(&root, None, Some(&tree), || Ok(()))
                .expect("a vanished entry is not an error")
        });
        assert_eq!(outcome.kept_unreviewed, 0);
        assert!(!root.exists(), "everything else was removed");
    }

    #[test]
    fn a_measurement_of_another_object_never_passes_for_the_reviewed_one() {
        let fixture = tempfile::tempdir().unwrap();
        std::fs::create_dir(fixture.path().join("reviewed")).unwrap();
        std::fs::create_dir(fixture.path().join("decoy")).unwrap();
        let reviewed = identity_of(&fixture.path().join("reviewed")).unwrap();
        let dir = directory_fd(fixture.path()).unwrap();
        let same = EntryIdentity::at(dir.fd(), &CString::new("reviewed").unwrap()).unwrap();
        let decoy = EntryIdentity::at(dir.fd(), &CString::new("decoy").unwrap()).unwrap();
        assert!(require_same_object(&reviewed, same).is_ok());
        assert!(require_same_object(&reviewed, decoy).is_err());
    }
}

#[cfg(test)]
mod dirent_tests {
    use super::*;

    /// One `linux_dirent64` record, padded to 8 bytes like the kernel's.
    fn record(name: &[u8], d_type: u8) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&7u64.to_ne_bytes());
        r.extend_from_slice(&0i64.to_ne_bytes());
        let length = (19 + name.len() + 1).div_ceil(8) * 8;
        r.extend_from_slice(&(length as u16).to_ne_bytes());
        r.push(d_type);
        r.extend_from_slice(name);
        r.resize(length, 0);
        r
    }

    #[test]
    fn records_decode_with_their_types_and_exact_names() {
        let mut bytes = record(b".", libc::DT_DIR);
        bytes.extend(record(b"..", libc::DT_DIR));
        bytes.extend(record(b"dir", libc::DT_DIR));
        bytes.extend(record(b"file", libc::DT_REG));
        bytes.extend(record(b"link", libc::DT_LNK));
        bytes.extend(record(b"fifo", libc::DT_FIFO));
        bytes.extend(record(b"unknown-\xff", libc::DT_UNKNOWN));
        let mut names = Vec::new();
        parse_dirents(&bytes, &mut names).unwrap();
        let got: Vec<_> = names
            .iter()
            .map(|(n, h)| (n.as_bytes().to_vec(), *h))
            .collect();
        assert_eq!(
            got,
            vec![
                (b"dir".to_vec(), EntryTypeHint::Directory),
                (b"file".to_vec(), EntryTypeHint::File),
                (b"link".to_vec(), EntryTypeHint::Symlink),
                (b"fifo".to_vec(), EntryTypeHint::Other),
                (b"unknown-\xff".to_vec(), EntryTypeHint::Unknown),
            ]
        );
    }

    #[test]
    fn a_malformed_record_is_an_error_never_a_guess() {
        let good = record(b"name", libc::DT_REG);
        // Cut inside the header, inside the record, a record length too small or past the end,
        // and a name without its terminating NUL.
        let mut too_small = good.clone();
        too_small[16..18].copy_from_slice(&3u16.to_ne_bytes());
        let mut too_long = good.clone();
        too_long[16..18].copy_from_slice(&4096u16.to_ne_bytes());
        let mut no_nul = record(b"abcde", libc::DT_REG);
        let len = no_nul.len();
        for byte in &mut no_nul[19..len] {
            *byte = b'x';
        }
        for bad in [
            &good[..10],
            &good[..good.len() - 1],
            &too_small,
            &too_long,
            &no_nul,
        ] {
            let mut names = Vec::new();
            assert!(parse_dirents(bad, &mut names).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_fresh_descriptor_reads_every_name_of_a_large_directory() {
        let fixture = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(fixture.path()).unwrap();
        // More names than one 32 KiB getdents64 buffer holds.
        let count = 5000;
        for i in 0..count {
            std::fs::write(root.join(format!("entry-with-a-longish-name-{i:05}")), b"").unwrap();
        }
        std::fs::create_dir(root.join("sub")).unwrap();
        let dir = AnchoredDirectory::open(&root).unwrap();
        let mut fresh = dir.read_fresh_typed_entries(None).unwrap();
        let mut streamed = AnchoredDirectory::open(&root)
            .unwrap()
            .typed_entry_names_cancellable(None)
            .unwrap();
        fresh.sort_by(|a, b| a.0.cmp(&b.0));
        streamed.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(fresh.len(), count + 1);
        assert_eq!(fresh, streamed);
    }
}
