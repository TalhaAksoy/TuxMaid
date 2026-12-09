use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

use crate::cancellation::CancellationToken;
use crate::config::Config;
use crate::fs_ops::AnchoredDirectory;
use crate::scan_engine::ScanBackend;
use crate::scan_utils::{
    is_excluded_directory, is_excluded_file, is_icloud_dataless, safe_user_scan_roots,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeOldFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: String,
    pub extension: String,
}

pub struct LargeOldFileScanner;

impl LargeOldFileScanner {
    /// The scan the application runs: [`Self::application_backend`], unless
    /// `TUXMAID_SCAN_ENGINE` overrides it.
    pub fn scan<F>(
        paths: &[PathBuf],
        min_size: u64,
        older_than_days: Option<u64>,
        cancellation: Option<&CancellationToken>,
        progress: F,
    ) -> Vec<LargeOldFile>
    where
        F: FnMut(usize, &str),
    {
        Self::scan_with(
            paths,
            min_size,
            older_than_days,
            cancellation,
            ScanBackend::for_application(Self::application_backend()),
            progress,
        )
    }

    /// The default walk of Large & Old Files.
    pub fn application_backend() -> ScanBackend {
        ScanBackend::Sequential
    }

    /// [`Self::scan`] with a choice of walk. The parallel walk applies exactly the same filters
    /// (hidden and blocked names for files and directories, the user's own regular files only,
    /// credential names, the minimum length, protection rules, the age cutoff), follows the tree
    /// across mounts as the sequential walk does, and skips what it cannot read the same way.
    /// It reads directories anchored and never follows a symlink. If the parallel walk meets the
    /// depth limit, cannot open a root or gets no worker, the whole scan is the sequential one;
    /// results of the two are never mixed.
    pub fn scan_with<F>(
        paths: &[PathBuf],
        min_size: u64,
        older_than_days: Option<u64>,
        cancellation: Option<&CancellationToken>,
        backend: ScanBackend,
        mut progress: F,
    ) -> Vec<LargeOldFile>
    where
        F: FnMut(usize, &str),
    {
        if let ScanBackend::Parallel { threads } = backend {
            match Self::scan_parallel(
                paths,
                min_size,
                older_than_days,
                cancellation,
                threads,
                &mut progress,
            ) {
                Parallel::Done(results) => return results,
                Parallel::Cancelled => return Vec::new(),
                Parallel::UseSequential => {}
            }
        }
        Self::scan_sequential(paths, min_size, older_than_days, cancellation, progress)
    }

    fn scan_sequential<F>(
        paths: &[PathBuf],
        min_size: u64,
        older_than_days: Option<u64>,
        cancellation: Option<&CancellationToken>,
        mut progress: F,
    ) -> Vec<LargeOldFile>
    where
        F: FnMut(usize, &str),
    {
        let Ok(protection_rules) = Config::default().load_protection_rules() else {
            return Vec::new();
        };
        let uid = unsafe { libc::getuid() };
        let cutoff = older_than_days.and_then(|days| {
            SystemTime::now().checked_sub(Duration::from_secs(days.saturating_mul(86400)))
        });
        let mut results = Vec::new();
        let mut scanned: usize = 0;

        for root in safe_user_scan_roots(paths) {
            let walker = WalkDir::new(root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    entry.depth() == 0
                        || (!entry.file_type().is_symlink() && !is_excluded_directory(entry.path()))
                });
            for entry in walker.filter_map(Result::ok) {
                if cancellation.is_some_and(CancellationToken::is_cancelled) {
                    return Vec::new();
                }
                scanned += 1;
                if scanned.is_multiple_of(500) {
                    progress(scanned, &entry.path().to_string_lossy());
                }

                let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if meta.file_type().is_symlink()
                    || !meta.is_file()
                    || meta.uid() != uid
                    || is_icloud_dataless(&meta)
                    || is_excluded_file(entry.path())
                    || crate::safety::is_credential_file_name(entry.path())
                    || meta.len() < min_size
                    || protection_rules.protects_checked(entry.path())
                {
                    continue;
                }
                // An unknown modification time must never make a file look old.
                let mtime = meta.modified().unwrap_or_else(|_| SystemTime::now());
                if cutoff.is_some_and(|cut| mtime > cut) {
                    continue;
                }
                let path = entry.into_path();
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let extension = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();

                results.push(LargeOldFile {
                    path: path.to_string_lossy().to_string(),
                    name,
                    size: meta.len(),
                    modified: tuxmaid_linux::timefmt::rfc3339_utc(mtime),
                    extension,
                });
            }
        }

        sort_results(&mut results);
        results
    }

    fn scan_parallel<F>(
        paths: &[PathBuf],
        min_size: u64,
        older_than_days: Option<u64>,
        cancellation: Option<&CancellationToken>,
        threads: usize,
        progress: &mut F,
    ) -> Parallel
    where
        F: FnMut(usize, &str),
    {
        use crate::scan_engine::{self, Row, RowSource, WalkConfig, WalkError, WalkInput};
        let Ok(protection_rules) = Config::default().load_protection_rules() else {
            return Parallel::Done(Vec::new());
        };
        let roots = safe_user_scan_roots(paths);
        let mut rows = Vec::new();
        for (rank, root) in roots.iter().enumerate() {
            let Ok(dir) = AnchoredDirectory::open(root) else {
                return Parallel::UseSequential;
            };
            rows.push(Row {
                source: RowSource::Opened(dir),
                path: root.clone(),
                rank: rank as u32,
            });
        }
        let Some(first) = rows.first() else {
            return Parallel::Done(Vec::new());
        };
        let RowSource::Opened(first_dir) = &first.source else {
            return Parallel::UseSequential;
        };
        let (device, mount) = (first_dir.device(), first_dir.mount_id());
        let max_depth = crate::analyzer::MAX_ANALYZER_DEPTH;
        let grant = match crate::scan_budget::process_budget().acquire(
            threads,
            scan_engine::descriptors_per_worker(max_depth),
            cancellation,
        ) {
            Ok(grant) => grant,
            Err(crate::scan_budget::BudgetError::Cancelled) => return Parallel::Cancelled,
            Err(crate::scan_budget::BudgetError::Insufficient { .. }) => {
                return Parallel::UseSequential
            }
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
        let finder = Finder {
            uid: unsafe { libc::getuid() },
            min_size,
            cutoff: older_than_days.and_then(|days| {
                SystemTime::now().checked_sub(Duration::from_secs(days.saturating_mul(86400)))
            }),
            rules: &protection_rules,
            found: std::sync::Mutex::new(Vec::new()),
        };
        let label = roots
            .first()
            .map(|root| root.to_string_lossy().to_string())
            .unwrap_or_default();
        let outcome = scan_engine::walk_with_progress(
            WalkInput {
                parent: None,
                rows,
                seeds: &[],
            },
            &config,
            Some(&finder),
            cancellation,
            |_, _| {},
            |seen| progress(seen as usize, &label),
        );
        drop(grant);
        match outcome {
            Err(WalkError::Cancelled(_)) => Parallel::Cancelled,
            Err(WalkError::Remeasure) => Parallel::UseSequential,
            Ok(outcome)
                if outcome
                    .issues
                    .iter()
                    .any(|issue| issue.starts_with("Depth limit reached")) =>
            {
                Parallel::UseSequential
            }
            Ok(_) => {
                let mut results = finder
                    .found
                    .into_inner()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                sort_results(&mut results);
                Parallel::Done(results)
            }
        }
    }
}

/// Largest first; files of equal size in path order, so the order never depends on which
/// directory the filesystem or a worker returned first.
fn sort_results(results: &mut [LargeOldFile]) {
    results.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
}

enum Parallel {
    Done(Vec<LargeOldFile>),
    Cancelled,
    UseSequential,
}

/// The filters of the sequential scan, applied to what the engine's workers see.
struct Finder<'a> {
    uid: u32,
    min_size: u64,
    cutoff: Option<SystemTime>,
    rules: &'a crate::config::ProtectionRules,
    found: std::sync::Mutex<Vec<LargeOldFile>>,
}

struct FinderSink<'a> {
    finder: &'a Finder<'a>,
    found: Vec<LargeOldFile>,
}

impl crate::scan_engine::Visitor for Finder<'_> {
    fn sink(&self) -> Box<dyn crate::scan_engine::VisitSink + Send + '_> {
        Box::new(FinderSink {
            finder: self,
            found: Vec::new(),
        })
    }

    fn descend(&self, parent: &std::path::Path, name: &std::ffi::OsStr) -> bool {
        !is_excluded_directory(&parent.join(name))
    }
}

impl crate::scan_engine::VisitSink for FinderSink<'_> {
    fn entry(
        &mut self,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
        kind: crate::scan_engine::SeenKind,
        meta: Option<&crate::fs_ops::AnchoredEntry>,
    ) {
        let (crate::scan_engine::SeenKind::File, Some(meta)) = (kind, meta) else {
            return;
        };
        let finder = self.finder;
        if meta.owner != finder.uid || meta.length < finder.min_size {
            return;
        }
        let path = parent.join(name);
        // The sequential walk's filter_entry rejects excluded names for files as well.
        if is_excluded_directory(&path)
            || is_excluded_file(&path)
            || crate::safety::is_credential_file_name(&path)
            || finder.rules.protects_checked(&path)
        {
            return;
        }
        let (seconds, nanos) = meta.modified;
        let mtime = if seconds >= 0 {
            SystemTime::UNIX_EPOCH
                + Duration::new(seconds as u64, nanos.clamp(0, 999_999_999) as u32)
        } else {
            SystemTime::UNIX_EPOCH
                .checked_sub(Duration::from_secs(seconds.unsigned_abs()))
                .unwrap_or(SystemTime::UNIX_EPOCH)
        };
        if finder.cutoff.is_some_and(|cut| mtime > cut) {
            return;
        }
        self.found.push(LargeOldFile {
            path: path.to_string_lossy().to_string(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            size: meta.length,
            modified: tuxmaid_linux::timefmt::rfc3339_utc(mtime),
            extension: path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        });
    }
}

impl Drop for FinderSink<'_> {
    fn drop(&mut self) {
        self.finder
            .found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .append(&mut self.found);
    }
}
