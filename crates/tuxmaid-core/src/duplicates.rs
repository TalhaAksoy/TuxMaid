use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::cancellation::CancellationToken;
use crate::config::Config;
use crate::safety::dirs_home;
use crate::scan_engine::ScanBackend;
use crate::scan_utils::{
    is_excluded_directory, is_excluded_file, is_icloud_dataless, is_version_controlled_tree,
    safe_user_scan_roots,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    pub files: Vec<String>,
}

/// A finished search: the groups, and how many candidates were left out of the comparison and
/// why, so a view can say that the result does not cover them.
#[derive(Debug, Clone, Default)]
pub struct DuplicateSearch {
    pub groups: Vec<DuplicateGroup>,
    /// Candidates replaced, renamed, deleted, turned into a non-regular file (symlink, FIFO,
    /// socket, device) or modified while they were read.
    pub skipped_changed: usize,
    /// Candidates that could not be opened or read.
    pub skipped_unreadable: usize,
}

impl DuplicateSearch {
    fn count(&mut self, skip: Skip) {
        match skip {
            Skip::Changed => self.skipped_changed += 1,
            Skip::Unreadable => self.skipped_unreadable += 1,
            Skip::Cancelled => {}
        }
    }
}

/// What a duplicate scan progress callback is reporting. The phases count different work, so a
/// view must not present one count as another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuplicatePhase {
    /// Walking the roots and grouping candidate files by size. The count is walk entries.
    Enumerating,
    /// Reading the first 4 KiB of candidates that share a size. The file is named before the
    /// read starts, because a candidate can be stored on a slow volume even though only a prefix
    /// is read.
    PrefixHashing,
    /// Reading a candidate end to end because its 4 KiB prefix matched. The count is files whose
    /// full hash has finished, which says nothing about how far the walk got.
    Hashing,
}

pub struct DuplicateFinder;

impl DuplicateFinder {
    /// The search the application runs: [`Self::application_backend`], unless
    /// `TUXMAID_SCAN_ENGINE` overrides it.
    pub fn find_duplicates<F>(
        paths: &[PathBuf],
        min_size: u64,
        cancellation: Option<&CancellationToken>,
        progress: F,
    ) -> Vec<DuplicateGroup>
    where
        F: FnMut(usize, &str, DuplicatePhase),
    {
        Self::find_duplicates_with(
            paths,
            min_size,
            cancellation,
            ScanBackend::for_application(Self::application_backend()),
            progress,
        )
    }

    /// The default walk: the adaptive engine ([`crate::scan_engine::adaptive_backend`]).
    pub fn application_backend() -> ScanBackend {
        crate::scan_engine::adaptive_backend()
    }

    /// [`Self::find_duplicates`] with a choice of walk and hashing. Both backends use the same
    /// filters, the same candidates (one name per inode — the smallest path, so the choice never
    /// depends on walk order), size grouping, a 4 KiB prefix hash and a full SHA-256 of every
    /// prefix collision; only files whose full hashes match are a group. The parallel backend
    /// discovers candidates with the engine (falling back to the sequential walk at the depth
    /// limit, on an unopenable root or without a worker; never mixing the two) and hashes on
    /// workers drawn from the same process budget.
    pub fn find_duplicates_with<F>(
        paths: &[PathBuf],
        min_size: u64,
        cancellation: Option<&CancellationToken>,
        backend: ScanBackend,
        progress: F,
    ) -> Vec<DuplicateGroup>
    where
        F: FnMut(usize, &str, DuplicatePhase),
    {
        Self::search_with(paths, min_size, cancellation, backend, progress).groups
    }

    /// The search the application runs ([`Self::application_backend`] unless
    /// `TUXMAID_SCAN_ENGINE` overrides it), with the candidates it had to leave out.
    pub fn search<F>(
        paths: &[PathBuf],
        min_size: u64,
        cancellation: Option<&CancellationToken>,
        progress: F,
    ) -> DuplicateSearch
    where
        F: FnMut(usize, &str, DuplicatePhase),
    {
        Self::search_with(
            paths,
            min_size,
            cancellation,
            ScanBackend::for_application(Self::application_backend()),
            progress,
        )
    }

    /// [`Self::find_duplicates_with`], with the candidates it had to leave out.
    pub fn search_with<F>(
        paths: &[PathBuf],
        min_size: u64,
        cancellation: Option<&CancellationToken>,
        backend: ScanBackend,
        mut progress: F,
    ) -> DuplicateSearch
    where
        F: FnMut(usize, &str, DuplicatePhase),
    {
        let min_size = min_size.max(1);
        let Ok(protection_rules) = Config::default().load_protection_rules() else {
            return DuplicateSearch::default();
        };
        let uid = unsafe { libc::getuid() };
        let filters = Filters {
            uid,
            min_size,
            rules: &protection_rules,
        };
        let candidates = match backend {
            ScanBackend::Parallel { threads } => {
                match discover_parallel(paths, &filters, cancellation, threads, &mut progress) {
                    Discovery::Found(found) => Some(found),
                    Discovery::Cancelled => return DuplicateSearch::default(),
                    Discovery::UseSequential => None,
                }
            }
            ScanBackend::Sequential => None,
        };
        let candidates = match candidates {
            Some(found) => found,
            None => match discover_sequential(paths, &filters, cancellation, &mut progress) {
                Some(found) => found,
                None => return DuplicateSearch::default(),
            },
        };
        let hash_workers = match backend {
            ScanBackend::Parallel { threads } => threads,
            ScanBackend::Sequential => 1,
        };
        group_and_hash(candidates, hash_workers, cancellation, &mut progress)
    }

    fn hash_prefix(path: &Path, expected: Expected, prefix_len: usize) -> Result<[u8; 32], Skip> {
        let (mut file, before) = open_candidate(path, expected)?;
        let mut buffer = [0u8; PREFIX_LEN];
        let prefix_len = prefix_len.min(PREFIX_LEN);
        let mut total_read = 0usize;
        while total_read < prefix_len {
            match file.read(&mut buffer[total_read..]) {
                Ok(0) => break,
                Ok(n) => total_read += n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Skip::Unreadable),
            }
        }
        unchanged(&file, before)?;
        let mut hasher = Sha256::new();
        hasher.update(&buffer[..total_read]);
        let result = hasher.finalize();
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&result);
        Ok(arr)
    }

    /// SHA-256 of a candidate's whole content, read through [`open_candidate`]: refused if the
    /// name no longer is the regular file `expected` describes, or if the file changed while it
    /// was read (length, modification or change time, or a different number of bytes read).
    pub(crate) fn hash_full(
        path: &Path,
        expected: Expected,
        cancellation: Option<&CancellationToken>,
    ) -> Result<String, Skip> {
        Self::digest_full(path, expected, cancellation).map(|digest| hex(&digest))
    }

    /// [`Self::hash_full`] as the 32 bytes of the digest (what grouping keeps per file).
    fn digest_full(
        path: &Path,
        expected: Expected,
        cancellation: Option<&CancellationToken>,
    ) -> Result<[u8; 32], Skip> {
        let (mut file, before) = open_candidate(path, expected)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 65536];
        let mut total = 0u64;
        loop {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return Err(Skip::Cancelled);
            }
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    hasher.update(&buffer[..n]);
                    total += n as u64;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Skip::Unreadable),
            }
        }
        if total != before.length {
            return Err(Skip::Changed);
        }
        unchanged(&file, before)?;
        Ok(hasher.finalize().into())
    }
}

/// Lower-case hexadecimal of a digest (the form `DuplicateGroup::hash` carries).
fn hex(digest: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(64);
    for byte in digest {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Give memory freed by worker threads back to the system. glibc keeps what a worker allocated
/// in that thread's arena after the worker ends; after a large pass this kept the process tens
/// of MiB above the sequential search. Only on glibc; elsewhere nothing to do.
fn release_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim only returns free heap pages to the kernel.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Bytes read from the start of every same-size candidate before any full hash.
const PREFIX_LEN: usize = 4096;

/// The identity and length discovery recorded for a candidate; hashing refuses anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Expected {
    pub device: u64,
    pub inode: u64,
    pub length: u64,
}

impl Expected {
    /// The identity and length of a file whose metadata was just read by path.
    fn of(meta: &std::fs::Metadata) -> Self {
        Self {
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
        }
    }
}

/// Why a candidate's content was not compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skip {
    /// Replaced, renamed, deleted, turned into another kind of file, or modified while read.
    Changed,
    /// Could not be opened or read (permissions, I/O error).
    Unreadable,
    /// The search was cancelled.
    Cancelled,
}

/// Open a candidate for reading only if it still is the regular file discovery saw: never
/// follows a symlink, never blocks on a FIFO and never opens a socket or device
/// ([`crate::fs_ops::open_regular_file`]), and the descriptor must be the very inode, of the very
/// length, that discovery recorded. Hashing only reads, so the identity of the file read is what
/// matters; anchoring every parent directory (one `openat` per path component per file) cost
/// more than the hashing itself and adds nothing to that guarantee.
fn open_candidate(
    path: &Path,
    expected: Expected,
) -> Result<(std::fs::File, crate::fs_ops::RegularFileState), Skip> {
    let (file, state) =
        crate::fs_ops::open_regular_file(path).map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied => Skip::Unreadable,
            _ => Skip::Changed,
        })?;
    if (state.device, state.inode, state.length)
        != (expected.device, expected.inode, expected.length)
    {
        return Err(Skip::Changed);
    }
    Ok((file, state))
}

/// The file still has the state it had when it was opened.
fn unchanged(file: &std::fs::File, before: crate::fs_ops::RegularFileState) -> Result<(), Skip> {
    match crate::fs_ops::regular_file_state(file) {
        Ok(after) if after == before => Ok(()),
        _ => Err(Skip::Changed),
    }
}

/// The file filters of Duplicate Finder, shared by both walks.
struct Filters<'a> {
    uid: u32,
    min_size: u64,
    rules: &'a crate::config::ProtectionRules,
}

impl Filters<'_> {
    fn accepts(&self, path: &Path, owner: u32, length: u64) -> bool {
        owner == self.uid
            && !is_excluded_file(path)
            && length >= self.min_size
            && !self.rules.protects_checked(path)
    }
}

/// One candidate: the inode's identity, its length and one of its names.
type Candidate = ((u64, u64), u64, PathBuf);
/// A file to hash and the identity it must still have.
type Job = (Expected, PathBuf);

enum Discovery {
    Found(Vec<Candidate>),
    Cancelled,
    UseSequential,
}

/// The sequential walk (walkdir, by path); `None` when cancelled.
fn discover_sequential<F>(
    paths: &[PathBuf],
    filters: &Filters<'_>,
    cancellation: Option<&CancellationToken>,
    progress: &mut F,
) -> Option<Vec<Candidate>>
where
    F: FnMut(usize, &str, DuplicatePhase),
{
    let mut found = Vec::new();
    let mut scanned_count: usize = 0;
    for root in safe_user_scan_roots(paths) {
        let walker = WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                let walkable = entry.depth() == 0
                    || (!entry.file_type().is_symlink() && !is_excluded_directory(entry.path()));
                // A version-controlled working tree is skipped whole: its files belong to the
                // project, and two clones are not copies to thin out file by file.
                walkable
                    && !(entry.file_type().is_dir() && is_version_controlled_tree(entry.path()))
            });
        for entry in walker.filter_map(Result::ok) {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return None;
            }
            scanned_count += 1;
            if scanned_count.is_multiple_of(500) {
                progress(
                    scanned_count,
                    &entry.path().to_string_lossy(),
                    DuplicatePhase::Enumerating,
                );
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink()
                || !meta.is_file()
                || is_icloud_dataless(&meta)
                || !filters.accepts(entry.path(), meta.uid(), meta.len())
            {
                continue;
            }
            found.push(((meta.dev(), meta.ino()), meta.len(), entry.into_path()));
        }
    }
    Some(found)
}

/// The engine's walk with the same rules.
fn discover_parallel<F>(
    paths: &[PathBuf],
    filters: &Filters<'_>,
    cancellation: Option<&CancellationToken>,
    threads: usize,
    progress: &mut F,
) -> Discovery
where
    F: FnMut(usize, &str, DuplicatePhase),
{
    use crate::scan_engine::{self, Row, RowSource, WalkConfig, WalkError, WalkInput};
    let roots = safe_user_scan_roots(paths);
    let mut rows = Vec::new();
    for root in &roots {
        // The sequential walk drops a root that is itself a version-controlled tree.
        if is_version_controlled_tree(root) {
            continue;
        }
        let Ok(dir) = crate::fs_ops::AnchoredDirectory::open(root) else {
            return Discovery::UseSequential;
        };
        let rank = rows.len() as u32;
        rows.push(Row {
            source: RowSource::Opened(dir),
            path: root.clone(),
            rank,
        });
    }
    let Some(RowSource::Opened(first)) = rows.first().map(|row| &row.source) else {
        return Discovery::Found(Vec::new());
    };
    let (device, mount) = (first.device(), first.mount_id());
    let max_depth = crate::analyzer::MAX_ANALYZER_DEPTH;
    let grant = match crate::scan_budget::process_budget().acquire(
        threads,
        scan_engine::descriptors_per_worker(max_depth),
        cancellation,
    ) {
        Ok(grant) => grant,
        Err(crate::scan_budget::BudgetError::Cancelled) => return Discovery::Cancelled,
        Err(crate::scan_budget::BudgetError::Insufficient { .. }) => {
            return Discovery::UseSequential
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
    let collector = Collector {
        filters,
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
        Some(&collector),
        cancellation,
        |_, _| {},
        |seen| progress(seen as usize, &label, DuplicatePhase::Enumerating),
    );
    drop(grant);
    match outcome {
        Err(WalkError::Cancelled(_)) => Discovery::Cancelled,
        Err(WalkError::Remeasure) => Discovery::UseSequential,
        Ok(outcome) if outcome.counts.depth_limited > 0 => Discovery::UseSequential,
        Ok(_) => Discovery::Found(
            collector
                .found
                .into_inner()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        ),
    }
}

struct Collector<'a> {
    filters: &'a Filters<'a>,
    found: std::sync::Mutex<Vec<Candidate>>,
}

struct CollectorSink<'a> {
    collector: &'a Collector<'a>,
    found: Vec<Candidate>,
}

impl crate::scan_engine::Visitor for Collector<'_> {
    fn sink(&self) -> Box<dyn crate::scan_engine::VisitSink + Send + '_> {
        Box::new(CollectorSink {
            collector: self,
            found: Vec::new(),
        })
    }

    fn descend(&self, parent: &Path, name: &std::ffi::OsStr) -> bool {
        let path = parent.join(name);
        !is_excluded_directory(&path) && !is_version_controlled_tree(&path)
    }
}

impl crate::scan_engine::VisitSink for CollectorSink<'_> {
    fn entry(
        &mut self,
        parent: &Path,
        name: &std::ffi::OsStr,
        kind: crate::scan_engine::SeenKind,
        meta: Option<&crate::fs_ops::AnchoredEntry>,
    ) {
        let (crate::scan_engine::SeenKind::File, Some(meta)) = (kind, meta) else {
            return;
        };
        let path = parent.join(name);
        // The sequential walk's filter_entry rejects excluded names for files as well.
        if is_excluded_directory(&path)
            || !self
                .collector
                .filters
                .accepts(&path, meta.owner, meta.length)
        {
            return;
        }
        self.found
            .push(((meta.device, meta.inode), meta.length, path));
    }
}

impl Drop for CollectorSink<'_> {
    fn drop(&mut self) {
        self.collector
            .found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .append(&mut self.found);
    }
}

/// Group candidates and hash them. One name per inode (the smallest path), sizes with at least
/// two files, then the prefix hash, then the full hash of every prefix collision, on up to
/// `workers` hashing threads taken from the process budget. Groups are files whose full hashes
/// match; the result's order does not depend on hash-map or thread order.
fn group_and_hash<F>(
    mut candidates: Vec<Candidate>,
    workers: usize,
    cancellation: Option<&CancellationToken>,
    progress: &mut F,
) -> DuplicateSearch
where
    F: FnMut(usize, &str, DuplicatePhase),
{
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    candidates.dedup_by(|later, first| later.0 == first.0);
    // Sizes shared by two or more files, in size order. Sorting and retaining in place, then
    // turning each candidate into a job of the same size, never copies the list.
    candidates.sort_by_key(|candidate| candidate.1);
    let mut keep = vec![false; candidates.len()];
    for (index, window) in candidates.windows(2).enumerate() {
        if window[0].1 == window[1].1 {
            keep[index] = true;
            keep[index + 1] = true;
        }
    }
    let mut flags = keep.into_iter();
    candidates.retain(|_| flags.next().unwrap_or(false));
    let jobs: Vec<Job> = candidates
        .into_iter()
        .map(|((device, inode), length, path)| {
            (
                Expected {
                    device,
                    inode,
                    length,
                },
                path,
            )
        })
        .collect();
    release_freed_memory();
    let mut search = DuplicateSearch::default();

    // 2. Fast pass: the first 4 KiB of every candidate.
    let Some(prefixes) = hash_all(
        &jobs,
        workers,
        cancellation,
        DuplicatePhase::PrefixHashing,
        progress,
        |expected, file| DuplicateFinder::hash_prefix(file, expected, PREFIX_LEN),
    ) else {
        return search;
    };
    let mut prefix_groups: std::collections::BTreeMap<(u64, [u8; 32]), Vec<Job>> =
        Default::default();
    for ((expected, file), hash) in jobs.into_iter().zip(prefixes) {
        match hash {
            Some(Ok(hash)) => prefix_groups
                .entry((expected.length, hash))
                .or_default()
                .push((expected, file)),
            Some(Err(skip)) => search.count(skip),
            None => {}
        }
    }
    prefix_groups.retain(|_, files| files.len() >= 2);
    release_freed_memory();

    // 3. Full pass: the whole file, for every prefix collision.
    let jobs: Vec<(Expected, PathBuf)> = prefix_groups.into_values().flatten().collect();
    let Some(fulls) = hash_all(
        &jobs,
        workers,
        cancellation,
        DuplicatePhase::Hashing,
        progress,
        |expected, file| DuplicateFinder::digest_full(file, expected, cancellation),
    ) else {
        return search;
    };
    release_freed_memory();
    let mut full_groups: std::collections::BTreeMap<(u64, [u8; 32]), Vec<String>> =
        Default::default();
    for ((expected, file), hash) in jobs.into_iter().zip(fulls) {
        match hash {
            Some(Ok(hash)) => full_groups
                .entry((expected.length, hash))
                .or_default()
                // The path's own buffer becomes the string (no copy) unless the name is not
                // UTF-8; a copy here, made while the paths are freed, cost tens of MiB.
                .push(
                    file.into_os_string()
                        .into_string()
                        .unwrap_or_else(|name| name.to_string_lossy().into_owned()),
                ),
            Some(Err(skip)) => search.count(skip),
            None => {}
        }
    }
    release_freed_memory();
    let mut results = Vec::new();
    for ((size, digest), mut files) in full_groups {
        let hash = hex(&digest);
        if files.len() >= 2 {
            files.sort();
            order_by_keeper_preference(&mut files);
            results.push(DuplicateGroup { hash, size, files });
        }
    }
    results.sort_by(|a, b| {
        b.size
            .saturating_mul(b.files.len() as u64)
            .cmp(&a.size.saturating_mul(a.files.len() as u64))
            .then_with(|| a.hash.cmp(&b.hash))
    });
    search.groups = results;
    release_freed_memory();
    search
}

/// `hash` of every job's file, in job order, on up to `workers` threads from the process
/// budget (one, on the calling thread, when `workers` is 1 or the budget gives none); `None` when
/// cancelled. Progress names each file, in job order, before any worker can start reading it.
fn hash_all<F, H, R>(
    jobs: &[(Expected, PathBuf)],
    workers: usize,
    cancellation: Option<&CancellationToken>,
    phase: DuplicatePhase,
    progress: &mut F,
    hash: H,
) -> Option<Vec<Option<R>>>
where
    F: FnMut(usize, &str, DuplicatePhase),
    H: Fn(Expected, &Path) -> R + Sync,
    R: Send + Sync,
{
    let cancelled = || cancellation.is_some_and(CancellationToken::is_cancelled);
    let grant = if workers > 1 && jobs.len() > 1 {
        // A hashing worker holds one file open at a time.
        match crate::scan_budget::process_budget().acquire(workers, 2, cancellation) {
            Ok(grant) => Some(grant),
            Err(crate::scan_budget::BudgetError::Cancelled) => return None,
            Err(crate::scan_budget::BudgetError::Insufficient { .. }) => None,
        }
    } else {
        None
    };
    let Some(grant) = grant else {
        let mut results = Vec::with_capacity(jobs.len());
        for (done, (expected, file)) in jobs.iter().enumerate() {
            if cancelled() {
                return None;
            }
            progress(done, &file.to_string_lossy(), phase);
            results.push(Some(hash(*expected, file)));
            if cancelled() {
                return None;
            }
        }
        return Some(results);
    };
    // One slot per job, written once by whichever worker hashed it: no per-worker result lists
    // (which doubled the memory of a large pass) and no copy at the end.
    let slots: Vec<std::sync::OnceLock<R>> = (0..jobs.len()).map(|_| Default::default()).collect();
    // The calling thread hands the jobs out in order through a bounded channel and names each
    // file just before handing it out, as the sequential pass names a file before reading it.
    // Every worker owns a clone of the receiving end: if they all end (a panic included), the
    // channel closes, handing out stops and the join re-raises the panic.
    let (sender, receiver) = std::sync::mpsc::sync_channel::<usize>(grant.workers());
    let receiver = std::sync::Arc::new(std::sync::Mutex::new(receiver));
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..grant.workers())
            .map(|_| {
                let receiver = std::sync::Arc::clone(&receiver);
                let hash = &hash;
                let cancelled = &cancelled;
                let slots = &slots;
                scope.spawn(move || {
                    crate::scan_budget::lower_worker_priority();
                    loop {
                        let next = receiver
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .recv();
                        let Ok(index) = next else {
                            return;
                        };
                        if cancelled() {
                            return;
                        }
                        let (expected, file) = &jobs[index];
                        let _ = slots[index].set(hash(*expected, file));
                    }
                })
            })
            .collect();
        drop(receiver);
        for (index, (_, file)) in jobs.iter().enumerate() {
            if cancelled() {
                break;
            }
            progress(index, &file.to_string_lossy(), phase);
            if sender.send(index).is_err() {
                break;
            }
        }
        drop(sender);
        for handle in handles {
            handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        }
    });
    let results: Vec<Option<R>> = slots
        .into_iter()
        .map(std::sync::OnceLock::into_inner)
        .collect();
    drop(grant);
    if cancelled() {
        return None;
    }
    Some(results)
}

/// Order the files of one duplicate group so the copy to keep comes first.
///
/// The kept copy is the one in the most deliberate location: Pictures, then Documents, then
/// Desktop, then any other folder, and Downloads last. Within one location the oldest file is kept
/// (it is most likely the original), then the shortest path, then the path text, so the order is
/// stable. Every view that pre-selects redundant copies uses this order through
/// [`redundant_copies`].
pub fn order_by_keeper_preference(files: &mut [String]) {
    use tuxmaid_linux::xdg::UserDir;
    // The user's folders are resolved once and each file's key is read once, then the keys are
    // sorted: the same order as comparing them pairwise, without reading the XDG configuration
    // and both files' metadata on every comparison (which dominated a large search).
    let home = dirs_home();
    let roots: Vec<(PathBuf, u8)> = home
        .as_ref()
        .map(|home| {
            [
                (UserDir::Pictures, "Pictures", 0u8),
                (UserDir::Documents, "Documents", 1),
                (UserDir::Desktop, "Desktop", 2),
                (UserDir::Download, "Downloads", 4),
            ]
            .into_iter()
            .map(|(dir, fallback, rank)| {
                (
                    tuxmaid_linux::xdg::user_dir(dir).unwrap_or_else(|| home.join(fallback)),
                    rank,
                )
            })
            .collect()
        })
        .unwrap_or_default();
    let rank = |path: &str| -> u8 {
        if home.is_none() {
            return 3;
        }
        let path = Path::new(path);
        roots
            .iter()
            .find(|(root, _)| path.starts_with(root))
            .map_or(3, |(_, rank)| *rank)
    };
    let modified = |path: &str| {
        std::fs::symlink_metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    };
    let mut keyed: Vec<_> = files
        .iter()
        .map(|path| (rank(path), modified(path), path.len(), path.clone()))
        .collect();
    keyed.sort();
    for (slot, (_, _, _, path)) in files.iter_mut().zip(keyed) {
        *slot = path;
    }
}

/// Every copy except the preferred one of each group, as a starting selection for review.
pub fn redundant_copies(groups: &[DuplicateGroup]) -> Vec<String> {
    groups
        .iter()
        .flat_map(|group| group.files.iter().skip(1).cloned())
        .collect()
}

/// How thoroughly [`verify_duplicate_selection`] re-reads the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuplicateCheck {
    /// Metadata only: type, size and identity. Cheap enough for staging on the UI thread.
    Metadata,
    /// Metadata plus a full SHA-256 of every selected copy and of the kept copy. Used right
    /// before anything moves.
    Content,
}

/// Prove that trashing `selected` leaves a byte-identical copy of every touched group.
///
/// Each selected file must still be a regular, non-symlinked file of the group's size (and, with
/// [`DuplicateCheck::Content`], of the group's hash). Each touched group must keep at least one
/// unselected copy that is a regular, non-symlinked file of the same size and hash on a different
/// inode than every selected copy, so a hard link or a symlink to the selected file never counts
/// as the surviving copy. Any doubt fails closed.
pub fn verify_duplicate_selection(
    groups: &[DuplicateGroup],
    selected: &[PathBuf],
    check: DuplicateCheck,
) -> Result<(), String> {
    let selected_strings: Vec<String> = selected
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    for path in &selected_strings {
        if !groups.iter().any(|group| group.files.contains(path)) {
            return Err(format!(
                "Selected path is not part of a reviewed duplicate group: {path}"
            ));
        }
    }

    for group in groups {
        let chosen: Vec<&String> = group
            .files
            .iter()
            .filter(|file| selected_strings.contains(file))
            .collect();
        if chosen.is_empty() {
            continue;
        }
        if chosen.len() == group.files.len() {
            return Err("At least one copy in every duplicate group must be preserved".into());
        }

        let mut chosen_identities = Vec::with_capacity(chosen.len());
        for file in &chosen {
            let meta = regular_file_metadata(file)
                .ok_or_else(|| format!("Duplicate selection changed before execution: {file}"))?;
            if meta.len() != group.size {
                return Err(format!(
                    "Duplicate copy is no longer identical to its group: {file}"
                ));
            }
            if check == DuplicateCheck::Content
                && DuplicateFinder::hash_full(Path::new(file.as_str()), Expected::of(&meta), None)
                    .ok()
                    .as_deref()
                    != Some(group.hash.as_str())
            {
                return Err(format!(
                    "Duplicate copy is no longer identical to its group: {file}"
                ));
            }
            chosen_identities.push((meta.dev(), meta.ino()));
        }

        let survivor = group
            .files
            .iter()
            .filter(|file| !selected_strings.contains(file))
            .any(|file| {
                let Some(meta) = regular_file_metadata(file) else {
                    return false;
                };
                if meta.len() != group.size || chosen_identities.contains(&(meta.dev(), meta.ino()))
                {
                    return false;
                }
                check == DuplicateCheck::Metadata
                    || DuplicateFinder::hash_full(
                        Path::new(file.as_str()),
                        Expected::of(&meta),
                        None,
                    )
                    .ok()
                    .as_deref()
                        == Some(group.hash.as_str())
            });
        if !survivor {
            return Err(
                "Duplicate cleanup cancelled because no verified surviving copy remains".into(),
            );
        }
    }
    Ok(())
}

/// Metadata of a regular, non-symlinked file owned by the current user.
fn regular_file_metadata(path: &str) -> Option<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.uid() != unsafe { libc::getuid() } {
        return None;
    }
    Some(meta)
}

#[cfg(test)]
mod keeper_order_tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// The ordering before the keys were computed once: compare pairwise, reading metadata on
    /// every comparison. For files outside the user's folders (rank 3 for all).
    fn pairwise(files: &mut [String]) {
        let modified = |path: &str| {
            std::fs::symlink_metadata(path)
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH)
        };
        files.sort_by(|a, b| {
            modified(a)
                .cmp(&modified(b))
                .then_with(|| a.len().cmp(&b.len()))
                .then_with(|| a.cmp(b))
        });
    }

    #[test]
    fn keys_read_once_give_the_pairwise_order() {
        let fixture = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for i in 0..60u64 {
            let dir = fixture.path().join("x".repeat((i % 5) as usize + 1));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("f{}", (i * 7919) % 61));
            std::fs::write(&path, b"x").unwrap();
            // Several files share a modification time, so length and text break ties.
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + (i % 9) * 60);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
            files.push(path.to_string_lossy().to_string());
        }
        // Outside any XDG folder of a real home: every file ranks the same.
        let mut expected = files.clone();
        pairwise(&mut expected);
        let mut got = files.clone();
        got.reverse();
        order_by_keeper_preference(&mut got);
        assert_eq!(got, expected);
    }
}

#[cfg(test)]
mod hash_pool_tests {
    use super::*;

    /// A panic while hashing reaches the caller; the pool does not wait forever for a job that
    /// will never be counted as finished.
    #[test]
    fn a_panicking_hash_is_raised_instead_of_hanging() {
        let expected = Expected {
            device: 0,
            inode: 0,
            length: 1,
        };
        let jobs: Vec<Job> = (0..64)
            .map(|i| (expected, PathBuf::from(format!("/nonexistent/{i}"))))
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hash_all(
                    &jobs,
                    4,
                    None,
                    DuplicatePhase::Hashing,
                    &mut |_, _, _| {},
                    |_, path: &Path| -> Option<u64> {
                        if path.ends_with("17") {
                            panic!("hash failed");
                        }
                        Some(1)
                    },
                )
            }));
            let _ = tx.send(outcome.is_err());
        });
        let panicked = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the hashing pool hung after a worker panicked");
        assert!(panicked);
    }
}
