use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::path::{Path, PathBuf};

use crate::cancellation::CancellationToken;

/// Locate a system tool in the fixed system directories (never through a user-controlled
/// `PATH`).
pub fn which(name: &str) -> Option<PathBuf> {
    tuxmaid_linux::command::find_program(name)
}

/// Whether a process of the current user with this exact name or executable file name runs.
///
/// The kernel truncates `comm` to 15 bytes, so the executable's file name is compared as well.
/// Matching is exact; there is no substring or pattern matching that could confuse two programs.
pub fn process_running(needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    let uid = unsafe { libc::getuid() };
    tuxmaid_linux::procfs::list_pids().into_iter().any(|pid| {
        let Ok(status) = tuxmaid_linux::procfs::read_status(pid) else {
            return false;
        };
        if status.real_uid != uid {
            return false;
        }
        let comm_matches = tuxmaid_linux::procfs::read_stat(pid)
            .map(|stat| stat.comm == needle)
            .unwrap_or(false);
        comm_matches
            || tuxmaid_linux::procfs::read_exe(pid)
                .and_then(|exe| exe.file_name().map(|n| n.to_string_lossy().to_string()))
                .is_some_and(|name| name.trim_end_matches(" (deleted)") == needle)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskStats {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub available_bytes: u64,
}

pub fn statvfs_disk_info(path: &Path) -> Option<DiskStats> {
    let c_path = CString::new(path.as_os_str().to_string_lossy().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let res = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if res == 0 {
        let fragment_size = stat.f_frsize as u64;
        let total_bytes = stat.f_blocks as u64 * fragment_size;
        let free_bytes = stat.f_bfree as u64 * fragment_size;
        let available_bytes = stat.f_bavail as u64 * fragment_size;
        Some(DiskStats {
            total_bytes,
            free_bytes,
            available_bytes,
        })
    } else {
        None
    }
}

pub fn human_bytes(value: u64) -> String {
    let mut amount = value as f64;
    let units = ["B", "KB", "MB", "GB", "TB"];
    for (i, unit) in units.iter().enumerate() {
        if amount < 1024.0 || i == units.len() - 1 {
            return if *unit == "B" {
                format!("{amount:.0} {unit}")
            } else {
                format!("{amount:.1} {unit}")
            };
        }
        amount /= 1024.0;
    }
    format!("{amount:.1} TB")
}

pub fn size_of(path: &Path, cancellation: Option<&CancellationToken>) -> u64 {
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt;

    if cancellation.is_some_and(CancellationToken::is_cancelled) {
        return 0;
    }
    let Ok(root_meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if root_meta.file_type().is_symlink() {
        return 0;
    }
    if root_meta.is_file() {
        // Another name keeps the data alive; deleting this one frees nothing.
        return if root_meta.nlink() > 1 {
            0
        } else {
            allocated_or_len(&root_meta)
        };
    }
    if !root_meta.is_dir() {
        return 0;
    }

    let mut total = 0u64;
    let mut seen_files = HashSet::new();
    // Hard-linked files: names seen inside the tree, their link count and size. Their data is
    // freed only when every name is inside the target.
    let mut linked: std::collections::HashMap<(u64, u64), (u64, u64, u64)> =
        std::collections::HashMap::new();
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        if meta.nlink() > 1 {
            let entry = linked.entry((meta.dev(), meta.ino())).or_insert((
                0,
                meta.nlink(),
                allocated_or_len(&meta),
            ));
            entry.0 += 1;
            continue;
        }
        if !seen_files.insert((meta.dev(), meta.ino())) {
            continue;
        }
        total = total.saturating_add(allocated_or_len(&meta));
    }
    for (seen, links, bytes) in linked.into_values() {
        if seen >= links {
            total = total.saturating_add(bytes);
        }
    }
    total
}

pub(crate) fn allocated_or_len(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    allocated_or_length(meta.blocks(), meta.len())
}

/// Allocated bytes for a block count and a length, so an opened `Metadata` and a descriptor's
/// `stat` describe storage the same way.
pub(crate) fn allocated_or_length(blocks: u64, len: u64) -> u64 {
    let allocated = blocks.saturating_mul(512);
    if allocated > 0 {
        allocated
    } else {
        // No allocated block: either a tiny file stored inline in metadata (Btrfs, ext4
        // inline_data), whose length is what it costs, or a sparse file that is all hole, whose
        // logical length frees nothing. One block bounds both honestly.
        len.min(4096)
    }
}
