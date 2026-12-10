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

/// [`size_of`] for the scans that estimate what a cleanup would free (Smart Clean, Developer
/// Storage, Project Purge, Browser Privacy): the sequential walk, or the engine when
/// `TUXMAID_SCAN_ENGINE` selects it ([`scan_size_backend`]). Operations measure with [`size_of`]
/// itself.
pub fn size_of_for_scan(path: &Path, cancellation: Option<&CancellationToken>) -> u64 {
    match crate::scan_engine::ScanBackend::for_application(scan_size_backend()) {
        crate::scan_engine::ScanBackend::Sequential => size_of(path, cancellation),
        crate::scan_engine::ScanBackend::Parallel { threads } => {
            size_of_parallel(path, cancellation, threads)
                .unwrap_or_else(|| size_of(path, cancellation))
        }
    }
}

/// The default walk of [`size_of_for_scan`]: the adaptive engine
/// ([`crate::scan_engine::adaptive_backend`]).
pub fn scan_size_backend() -> crate::scan_engine::ScanBackend {
    crate::scan_engine::adaptive_backend()
}

/// [`size_of`] with the engine: the same rules (no symlink followed, mounts crossed, errors
/// skipped, each inode once, a hard-linked file counted only when all its names are inside).
/// `None` when the engine cannot do it exactly (the path is not an openable directory, the depth
/// limit, no worker, a mount that appeared below the path during the walk): the caller then uses
/// the sequential walk for the whole measurement. A cancelled walk is 0 (the sequential walk
/// returns what it had counted): both are lower bounds that scans discard or show as such.
pub fn size_of_parallel(
    path: &Path,
    cancellation: Option<&CancellationToken>,
    threads: usize,
) -> Option<u64> {
    use crate::scan_engine::{self, Row, RowSource, WalkConfig, WalkError, WalkInput};
    if cancellation.is_some_and(CancellationToken::is_cancelled) {
        return Some(0);
    }
    let dir = crate::fs_ops::AnchoredDirectory::open(path).ok()?;
    let (device, mount) = (dir.device(), dir.mount_id());
    // Below a mount, an inode with one name can be reached twice: then every inode is recorded.
    let record_all = scan_engine::mounts_below(&[path]);
    let max_depth = crate::analyzer::MAX_ANALYZER_DEPTH;
    let grant = match crate::scan_budget::process_budget().acquire(
        threads,
        scan_engine::descriptors_per_worker(max_depth),
        cancellation,
    ) {
        Ok(grant) => grant,
        Err(crate::scan_budget::BudgetError::Cancelled) => return Some(0),
        Err(crate::scan_budget::BudgetError::Insufficient { .. }) => return None,
    };
    let config = WalkConfig {
        workers: grant.workers(),
        max_depth,
        device,
        mount,
        record_every_inode: false,
        sizes: true,
        totals: false,
        stay_on_device: false,
    };
    let sizer = Sizer {
        record_all,
        unrecorded: std::sync::Mutex::new(0),
        single: std::sync::Mutex::new(SingleSizes::new()),
        linked: std::sync::Mutex::new(LinkedSizes::new()),
    };
    let outcome = scan_engine::walk_with_progress(
        WalkInput {
            parent: None,
            rows: vec![Row {
                source: RowSource::Opened(dir),
                path: path.to_path_buf(),
                rank: 0,
            }],
            seeds: &[],
        },
        &config,
        Some(&sizer),
        cancellation,
        |_, _| {},
        |_| {},
    );
    drop(grant);
    match outcome {
        Err(WalkError::Cancelled(_)) => Some(0),
        Err(WalkError::Remeasure) => None,
        // A mount created below the path during the walk could show an inode twice to a walk
        // that did not record every inode: measure sequentially (it records all of them).
        Ok(_) if !record_all && scan_engine::mounts_below(&[path]) => None,
        Ok(outcome) if outcome.counts.depth_limited > 0 => None,
        Ok(_) => {
            let mut total = sizer
                .unrecorded
                .into_inner()
                .unwrap_or_else(|p| p.into_inner());
            for bytes in sizer
                .single
                .into_inner()
                .unwrap_or_else(|p| p.into_inner())
                .into_values()
            {
                total = total.saturating_add(bytes);
            }
            let linked = sizer.linked.into_inner().unwrap_or_else(|p| p.into_inner());
            for (seen, links, bytes) in linked.into_values() {
                if seen >= links {
                    total = total.saturating_add(bytes);
                }
            }
            Some(total)
        }
    }
}

type LinkedSizes = std::collections::HashMap<(u64, u64), (u64, u64, u64)>;
type SingleSizes = std::collections::HashMap<(u64, u64), u64>;

struct Sizer {
    /// Record inodes with one name too (a mount below the root can show one twice).
    record_all: bool,
    /// Total of inodes with one name when they are not recorded.
    unrecorded: std::sync::Mutex<u64>,
    /// Inodes with one name, when recorded: their bytes, each inode once.
    single: std::sync::Mutex<SingleSizes>,
    /// Hard-linked inodes: names seen, link count, bytes.
    linked: std::sync::Mutex<LinkedSizes>,
}

struct SizerSink<'a> {
    sizer: &'a Sizer,
    unrecorded: u64,
    single: SingleSizes,
    linked: LinkedSizes,
}

impl crate::scan_engine::Visitor for Sizer {
    fn sink(&self) -> Box<dyn crate::scan_engine::VisitSink + Send + '_> {
        Box::new(SizerSink {
            sizer: self,
            unrecorded: 0,
            single: SingleSizes::new(),
            linked: LinkedSizes::new(),
        })
    }
}

impl crate::scan_engine::VisitSink for SizerSink<'_> {
    fn entry(
        &mut self,
        _: &Path,
        _: &std::ffi::OsStr,
        kind: crate::scan_engine::SeenKind,
        meta: Option<&crate::fs_ops::AnchoredEntry>,
    ) {
        let (crate::scan_engine::SeenKind::File, Some(meta)) = (kind, meta) else {
            return;
        };
        let key = (meta.device, meta.inode);
        if meta.links > 1 {
            let entry = self
                .linked
                .entry(key)
                .or_insert((0, meta.links, meta.bytes));
            entry.0 += 1;
        } else if self.sizer.record_all {
            self.single.insert(key, meta.bytes);
        } else {
            self.unrecorded = self.unrecorded.saturating_add(meta.bytes);
        }
    }
}

impl Drop for SizerSink<'_> {
    fn drop(&mut self) {
        {
            let mut unrecorded = self
                .sizer
                .unrecorded
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            *unrecorded = unrecorded.saturating_add(self.unrecorded);
        }
        self.sizer
            .single
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .extend(self.single.drain());
        let mut linked = self.sizer.linked.lock().unwrap_or_else(|p| p.into_inner());
        for (key, (seen, links, bytes)) in self.linked.drain() {
            linked.entry(key).or_insert((0, links, bytes)).0 += seen;
        }
    }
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
