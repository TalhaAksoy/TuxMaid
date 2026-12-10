//! Parallel, read-only, descriptor-anchored directory measurement.
//!
//! The engine walks one or more *rows* (directories, each already opened through
//! [`AnchoredDirectory`]) with a bounded pool of worker threads and adds up the allocated bytes of
//! the files below each row. It keeps every rule of the sequential Storage Treemap walk:
//!
//! - every directory is opened from its parent's descriptor with `O_NOFOLLOW | O_DIRECTORY`, and
//!   the opened directory must be the inode the lookup reported, so a directory replaced by a
//!   symlink or by another directory during the walk is refused, never followed;
//! - the walk stays on the starting device and below the depth limit, and records why when it
//!   does not descend;
//! - each inode is counted once, in the first row of the caller's row order that reaches it (the
//!   sequential walk's rule), so the per-row totals are deterministic whichever thread got there
//!   first;
//! - a directory that could not be read leaves its row incomplete with the bytes that were counted
//!   (a lower bound), and cancellation is an error, never a partial success.
//!
//! The engine never writes, moves or deletes anything, and its result never authorizes a change:
//! every destructive step revalidates the filesystem itself.
//!
//! # Work scheduling
//!
//! Each worker walks depth-first on its own stack. A worker shares an opened subdirectory through
//! a small shared queue only while that queue holds fewer than [`QUEUE_PER_WORKER`] tasks per
//! worker; otherwise it descends itself. Pushing therefore never blocks and never fails, so no
//! worker can wait on a full queue while holding work: the queue is bounded, and so are the
//! descriptors queued tasks hold. Idle workers take a queued task, or the next row nobody has
//! started, and stop when no task is queued, no row is left and no worker is busy.
//!
//! # Hard links
//!
//! An inode with one name can be reached twice only through a mount of the same filesystem inside
//! the walk (a bind mount). Such inodes are only recorded when the caller says a mount may be
//! inside the rows; otherwise only inodes with more than one name go into the shared, sharded
//! inode map. Every directory's mount id is compared with its row's, so a same-device mount found
//! during a walk that was told there was none makes the walk report [`WalkError::Remeasure`], and
//! the caller measures again with every inode recorded.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Condvar, Mutex};

use crate::cancellation::CancellationToken;
use crate::fs_ops::{AnchoredDirectory, AnchoredEntry, AnchoredEntryKind, EntryTypeHint};

/// Queued tasks allowed per worker before a worker descends into a subdirectory itself.
pub const QUEUE_PER_WORKER: usize = 2;
const INODE_SHARDS: usize = 64;

/// Descriptors one worker may hold at once: one per directory level it is inside (up to
/// `max_depth`), the row's parent lookups, and its share of the shared queue.
pub fn descriptors_per_worker(max_depth: usize) -> u64 {
    (max_depth + 2 + QUEUE_PER_WORKER) as u64
}

/// The workers one walk asks for: at most 8 (measured: more buys little, docs/scan-engine).
/// The process budget ([`crate::scan_budget`]) decides how many it gets.
pub fn default_workers() -> usize {
    let cpus = crate::scan_budget::available_cpus();
    crate::scan_budget::requested_workers(cpus, policy_workers(cpus))
}

/// Machines with fewer CPUs than this keep the sequential walks by default.
pub const ADAPTIVE_MIN_CPUS: usize = 4;

/// The default backend of every migrated module: the engine with [`policy_workers`] on a machine
/// with at least [`ADAPTIVE_MIN_CPUS`] CPUs available to the process, the sequential walk below.
///
/// Measured in the real window (docs/scan-engine/REPORT-PHASE3.md): at four CPUs and more the
/// engine with half the CPUs met the responsiveness targets on every desktop tested (host GPU,
/// GNOME Wayland and X11, Fedora GNOME, Plasma; software rendering in the guests) at 2.2–2.4×
/// the speed; at two CPUs the sequential walk already stutters and one engine worker stuttered a
/// little more for a 1.3× gain, so small machines stay sequential.
/// `TUXMAID_SCAN_ENGINE=sequential|parallel` overrides it ([`ScanBackend::for_application`]).
pub fn adaptive_backend() -> ScanBackend {
    adaptive_backend_for(crate::scan_budget::available_cpus())
}

/// [`adaptive_backend`] for a given number of available CPUs.
pub fn adaptive_backend_for(cpus: usize) -> ScanBackend {
    if cpus >= ADAPTIVE_MIN_CPUS {
        ScanBackend::Parallel {
            threads: crate::scan_budget::requested_workers(cpus, policy_workers(cpus)),
        }
    } else {
        ScanBackend::Sequential
    }
}

/// The worker policy: half the CPUs available to the process, at least one, at most eight.
///
/// Measured in the real window (docs/scan-engine/REPORT-PHASE3.md): with a software renderer on
/// four CPUs, three workers (CPUs − 1) starved the compositor and the renderer in bursts, while
/// two kept frame pacing at the level of one worker and of the sequential walk, at 2.2× its
/// speed. Lowering the workers' priority did not help. With a hardware renderer no policy showed
/// a long frame. The process budget still caps all workers together at CPUs − 1.
pub fn policy_workers(cpus: usize) -> usize {
    (cpus / 2).clamp(1, 8)
}

/// Which walk a module uses: its existing sequential one or the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanBackend {
    Sequential,
    Parallel { threads: usize },
}

impl ScanBackend {
    /// `TUXMAID_SCAN_ENGINE=sequential|parallel` overrides a module's `default` (a rollback
    /// switch for testers, not a user setting).
    pub fn for_application(default: Self) -> Self {
        Self::from_setting(
            std::env::var("TUXMAID_SCAN_ENGINE").ok().as_deref(),
            default,
        )
    }

    pub fn from_setting(setting: Option<&str>, default: Self) -> Self {
        match setting {
            Some("sequential") => Self::Sequential,
            Some("parallel") => Self::Parallel {
                threads: default_workers(),
            },
            _ => default,
        }
    }
}

/// Why a row was not walked at all (its issue says which entry and why).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowFailure {
    /// The row could not be looked up or opened.
    Unavailable,
    /// The row is no longer the directory the caller listed.
    Changed,
    /// The row is on another filesystem.
    OtherDevice,
}

/// How a row's walk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowTotal {
    pub bytes: u64,
    /// False when any directory below the row could not be read, was on another filesystem or
    /// lay below the depth limit: `bytes` is then a lower bound.
    pub complete: bool,
    /// Set when the row itself was not walked.
    pub failure: Option<RowFailure>,
}

/// Counts of what the walk saw below the rows (the rows themselves not included).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WalkCounts {
    pub entries: u64,
    pub files: u64,
    pub dirs: u64,
    pub symlinks: u64,
    pub other: u64,
    /// File lengths, each inode once.
    pub logical_bytes: u64,
    /// Directories not entered because they lie below `max_depth`. A caller that needs every
    /// entry (not a lower bound) uses the sequential walk when this is not zero.
    pub depth_limited: u64,
}

#[derive(Debug)]
pub enum WalkError {
    /// The cancellation token was set.
    Cancelled(String),
    /// A mount of the same filesystem was found inside rows the caller said had none.
    Remeasure,
}

/// Where a row's directory comes from.
pub enum RowSource {
    /// Already opened by the caller.
    Opened(AnchoredDirectory),
    /// A child of the walk's parent directory, opened by the worker that starts the row, so a
    /// listing with thousands of subdirectories never holds a descriptor for each.
    Child(OsString),
}

/// One row to walk, the native path it is shown under, and its rank in the caller's row order
/// (lower ranks own shared inodes).
pub struct Row {
    pub source: RowSource,
    pub path: PathBuf,
    pub rank: u32,
}

/// What a walk is asked to do.
pub struct WalkConfig {
    pub workers: usize,
    /// Directories deeper than this below their row are not read (the row's depth is 1).
    pub max_depth: usize,
    /// Only directories on this device are read.
    pub device: u64,
    /// The mount the rows are reached through; a directory on another mount of the same device
    /// is a bind mount (see `record_every_inode`).
    pub mount: u64,
    /// Record every inode (a mount of the same filesystem may be inside the rows).
    pub record_every_inode: bool,
    /// Stat files (sizes). Without it files are counted from `readdir`'s type alone.
    pub sizes: bool,
    /// Keep each row's byte total (inode ownership, the mount check). A walk that only visits
    /// entries ([`Visitor`]) turns it off.
    pub totals: bool,
    /// Read only directories on `device` (the Treemap's policy). Off, the walk follows the
    /// directory tree across mounts, as Large & Old Files always has.
    pub stay_on_device: bool,
}

/// What a walk saw an entry to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeenKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// Per-entry hooks for a module that needs more than totals (file lists, candidates). The walk
/// stays read-only and anchored; a visitor only observes.
pub trait Visitor: Sync {
    /// A sink for one worker. It is dropped after the walk, before [`walk`] returns (flush
    /// there). A walk with `totals` that has to measure again visits entries again.
    fn sink(&self) -> Box<dyn VisitSink + Send + '_>;
    /// Whether to read the subdirectory `name` of `parent` (exclusions). Not consulted for rows.
    fn descend(&self, parent: &Path, name: &OsStr) -> bool {
        let _ = (parent, name);
        true
    }
}

/// Receives the entries one worker meets.
pub trait VisitSink {
    /// `meta` is the entry's metadata when the walk looked it up (always for directories, for
    /// files when `sizes` is on).
    fn entry(&mut self, parent: &Path, name: &OsStr, kind: SeenKind, meta: Option<&AnchoredEntry>);
}

/// The result of [`walk`].
pub struct WalkOutcome {
    pub totals: Vec<RowTotal>,
    pub counts: WalkCounts,
    /// Issues in a stable order (sorted), whatever order the workers met them in.
    pub issues: Vec<String>,
}

/// (device, inode) of a counted file → (rank of the row that owns it, its bytes).
type InodeShard = HashMap<(u64, u64), (u32, u64)>;

/// Inodes already counted, with the rank of the row that owns them and their bytes.
struct InodeMap {
    shards: Vec<Mutex<InodeShard>>,
}

impl InodeMap {
    fn new() -> Self {
        Self {
            shards: (0..INODE_SHARDS)
                .map(|_| Mutex::new(HashMap::new()))
                .collect(),
        }
    }

    /// Record `bytes` of inode `key` for the row ranked `rank`. Returns the byte changes to apply:
    /// to `rank` when the inode is new or `rank` now owns it, and away from the previous owner.
    fn claim(&self, key: (u64, u64), rank: u32, bytes: u64) -> Claim {
        let shard = &self.shards[(key.1 as usize ^ key.0 as usize) % INODE_SHARDS];
        let mut map = shard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match map.get_mut(&key) {
            None => {
                map.insert(key, (rank, bytes));
                Claim::New
            }
            Some((owner, owned_bytes)) if rank < *owner => {
                let previous = *owner;
                let moved = *owned_bytes;
                *owner = rank;
                Claim::Moved {
                    from: previous,
                    bytes: moved,
                }
            }
            Some(_) => Claim::Counted,
        }
    }
}

enum Claim {
    New,
    Moved { from: u32, bytes: u64 },
    Counted,
}

/// One directory to walk: opened, identity checked, with its row.
struct Task {
    dir: AnchoredDirectory,
    path: PathBuf,
    depth: usize,
    row: usize,
}

struct Queue {
    tasks: Vec<Task>,
    next_row: usize,
    busy: usize,
    done: bool,
}

struct Shared<'a> {
    config: &'a WalkConfig,
    visitor: Option<&'a dyn Visitor>,
    parent: Option<&'a AnchoredDirectory>,
    failures: Vec<Mutex<Option<RowFailure>>>,
    rows: Mutex<Vec<Option<Row>>>,
    row_count: usize,
    ranks: Vec<u32>,
    rank_to_row: HashMap<u32, usize>,
    queue: Mutex<Queue>,
    wake: Condvar,
    pending: Vec<AtomicUsize>,
    bytes: Vec<AtomicI64>,
    incomplete: Vec<AtomicBool>,
    /// The row holds an inode with more than one name (or every inode is recorded): a row of
    /// lower rank that is still walking may take it over, so its total is final only when every
    /// lower row has finished.
    holds_shared: Vec<AtomicBool>,
    inodes: InodeMap,
    stop: AtomicBool,
    remeasure: AtomicBool,
    cancellation: Option<&'a CancellationToken>,
    /// Entries seen so far, for progress (updated a directory at a time).
    entries_seen: std::sync::atomic::AtomicU64,
}

/// Per-worker state, merged once at the end.
#[derive(Default)]
struct Local<'v> {
    counts: WalkCounts,
    issues: Vec<String>,
    /// getdents64 buffers, one per directory level this worker is inside, reused.
    buffers: Vec<Vec<u64>>,
    sink: Option<Box<dyn VisitSink + Send + 'v>>,
}

impl Local<'_> {
    fn visit(&mut self, parent: &Path, name: &OsStr, kind: SeenKind, meta: Option<&AnchoredEntry>) {
        if let Some(sink) = self.sink.as_mut() {
            sink.entry(parent, name, kind, meta);
        }
    }
}

/// One getdents64 buffer: 32 KiB (u64 words keep it aligned like the kernel's records).
const DIRENT_BUFFER_WORDS: usize = 4096;

/// Walk `rows` (in rank order) with `config.workers` threads. `parent` is the directory
/// [`RowSource::Child`] rows are opened from. `seeds` are inodes already counted by the caller,
/// with the rank that owns them. `on_row_done(row, total)` is called on the calling thread once
/// per row with that row's final total, as soon as it cannot change any more; never for a row of
/// a cancelled walk that had not finished, and never twice.
pub fn walk<F>(
    parent: Option<&AnchoredDirectory>,
    rows: Vec<Row>,
    seeds: &[((u64, u64), u32, u64)],
    config: &WalkConfig,
    visitor: Option<&dyn Visitor>,
    cancellation: Option<&CancellationToken>,
    on_row_done: F,
) -> Result<WalkOutcome, WalkError>
where
    F: FnMut(usize, RowTotal),
{
    walk_with_progress(
        WalkInput {
            parent,
            rows,
            seeds,
        },
        config,
        visitor,
        cancellation,
        on_row_done,
        |_| {},
    )
}

/// The directories a walk starts from (see [`walk`]).
pub struct WalkInput<'a> {
    pub parent: Option<&'a AnchoredDirectory>,
    pub rows: Vec<Row>,
    pub seeds: &'a [((u64, u64), u32, u64)],
}

/// [`walk`] that also calls `on_progress(entries seen so far)` on the calling thread about every
/// 100 ms while the workers walk.
pub fn walk_with_progress<F, G>(
    input: WalkInput<'_>,
    config: &WalkConfig,
    visitor: Option<&dyn Visitor>,
    cancellation: Option<&CancellationToken>,
    mut on_row_done: F,
    mut on_progress: G,
) -> Result<WalkOutcome, WalkError>
where
    F: FnMut(usize, RowTotal),
    G: FnMut(u64),
{
    let WalkInput {
        parent,
        rows,
        seeds,
    } = input;
    let row_count = rows.len();
    let ranks: Vec<u32> = rows.iter().map(|row| row.rank).collect();
    debug_assert!(
        ranks.windows(2).all(|pair| pair[0] < pair[1]),
        "rows must be given in rank order"
    );
    let rank_to_row = ranks.iter().enumerate().map(|(i, r)| (*r, i)).collect();
    let shared = Shared {
        config,
        visitor,
        parent,
        failures: (0..row_count).map(|_| Mutex::new(None)).collect(),
        rows: Mutex::new(rows.into_iter().map(Some).collect()),
        row_count,
        ranks,
        rank_to_row,
        queue: Mutex::new(Queue {
            tasks: Vec::new(),
            next_row: 0,
            busy: 0,
            done: false,
        }),
        wake: Condvar::new(),
        pending: (0..row_count).map(|_| AtomicUsize::new(0)).collect(),
        bytes: (0..row_count).map(|_| AtomicI64::new(0)).collect(),
        incomplete: (0..row_count).map(|_| AtomicBool::new(false)).collect(),
        holds_shared: (0..row_count).map(|_| AtomicBool::new(false)).collect(),
        inodes: InodeMap::new(),
        stop: AtomicBool::new(false),
        remeasure: AtomicBool::new(false),
        cancellation,
        entries_seen: std::sync::atomic::AtomicU64::new(0),
    };
    for (key, rank, bytes) in seeds {
        let _ = shared.inodes.claim(*key, *rank, *bytes);
    }
    let workers = config.workers.max(1).min(row_count.max(1) * 64);
    let (done_tx, done_rx) = sync_channel::<usize>(1024);
    let locals: Vec<Local<'_>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let shared = &shared;
                let done_tx = done_tx.clone();
                scope.spawn(move || {
                    crate::scan_budget::lower_worker_priority();
                    worker(shared, done_tx)
                })
            })
            .collect();
        drop(done_tx);
        // The caller's callbacks run here, on its own thread, while the workers walk. Each row is
        // reported once, with its final total: at once when it holds no shared inode, otherwise
        // when every row of lower rank (rows are in rank order) has finished too.
        let mut done = vec![false; row_count];
        let mut waiting: Vec<usize> = Vec::new();
        let mut lowest_unfinished = 0;
        loop {
            let row = match done_rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(row) => row,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    on_progress(shared.entries_seen.load(Ordering::Relaxed));
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            };
            done[row] = true;
            while lowest_unfinished < row_count && done[lowest_unfinished] {
                lowest_unfinished += 1;
            }
            if shared.holds_shared[row].load(Ordering::SeqCst) {
                waiting.push(row);
            } else {
                on_row_done(row, shared.total(row));
            }
            waiting.retain(|&candidate| {
                if lowest_unfinished >= candidate {
                    on_row_done(candidate, shared.total(candidate));
                    false
                } else {
                    true
                }
            });
        }
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });

    if let Some(token) = cancellation {
        token
            .check()
            .map_err(|message| WalkError::Cancelled(message.to_string()))?;
    }
    if shared.remeasure.load(Ordering::SeqCst) {
        return Err(WalkError::Remeasure);
    }
    let mut counts = WalkCounts::default();
    let mut issues = Vec::new();
    for local in locals {
        counts.entries += local.counts.entries;
        counts.files += local.counts.files;
        counts.dirs += local.counts.dirs;
        counts.symlinks += local.counts.symlinks;
        counts.other += local.counts.other;
        counts.logical_bytes += local.counts.logical_bytes;
        counts.depth_limited += local.counts.depth_limited;
        issues.extend(local.issues);
    }
    issues.sort();
    let totals = (0..row_count).map(|row| shared.total(row)).collect();
    Ok(WalkOutcome {
        totals,
        counts,
        issues,
    })
}

impl Shared<'_> {
    fn total(&self, row: usize) -> RowTotal {
        RowTotal {
            bytes: self.bytes[row].load(Ordering::SeqCst).max(0) as u64,
            complete: !self.incomplete[row].load(Ordering::SeqCst),
            failure: *self.failures[row].lock().unwrap_or_else(|p| p.into_inner()),
        }
    }

    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || self.cancellation.is_some_and(|token| {
                let cancelled = token.is_cancelled();
                if cancelled {
                    self.stop.store(true, Ordering::Relaxed);
                }
                cancelled
            })
    }

    /// The next work for an idle worker: a queued directory, or the next row nobody started.
    /// `None` when the walk is over.
    fn next(&self) -> Option<Work> {
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if self.stop.load(Ordering::Relaxed) || queue.done {
                queue.done = true;
                self.wake.notify_all();
                return None;
            }
            if let Some(task) = queue.tasks.pop() {
                queue.busy += 1;
                return Some(Work::Task(task));
            }
            if queue.next_row < self.row_count {
                let row = queue.next_row;
                queue.next_row += 1;
                queue.busy += 1;
                drop(queue);
                let taken = self.rows.lock().unwrap_or_else(|p| p.into_inner())[row].take();
                let Some(start) = taken else {
                    queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
                    queue.busy -= 1;
                    continue;
                };
                self.pending[row].store(1, Ordering::SeqCst);
                return Some(Work::Start(row, start));
            }
            if queue.busy == 0 {
                queue.done = true;
                self.wake.notify_all();
                return None;
            }
            queue = self.wake.wait(queue).unwrap_or_else(|p| p.into_inner());
        }
    }

    /// Hand `task` to an idle worker if the queue has room. Gives it back when it does not, so
    /// the caller walks it itself: a push never blocks.
    fn offer(&self, task: Task) -> Option<Task> {
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        if queue.tasks.len() >= self.config.workers * QUEUE_PER_WORKER {
            return Some(task);
        }
        self.pending[task.row].fetch_add(1, Ordering::SeqCst);
        queue.tasks.push(task);
        drop(queue);
        self.wake.notify_one();
        None
    }

    /// A task (and everything it walked itself) is finished.
    fn finished(&self, row: usize, done: &SyncSender<usize>) {
        if self.pending[row].fetch_sub(1, Ordering::SeqCst) == 1 && !self.cancelled() {
            let _ = done.send(row);
        }
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        queue.busy -= 1;
        if queue.busy == 0 && queue.tasks.is_empty() && queue.next_row >= self.row_count {
            queue.done = true;
        }
        drop(queue);
        self.wake.notify_all();
    }

    fn add_bytes(&self, row: usize, delta: i64) {
        if delta != 0 {
            // Saturating, like the sequential walk's totals: a filesystem reporting absurd block
            // counts gives a capped total, never a wrapped one.
            let mut current = self.bytes[row].load(Ordering::SeqCst);
            loop {
                let next = current.saturating_add(delta);
                match self.bytes[row].compare_exchange_weak(
                    current,
                    next,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                ) {
                    Ok(_) => break,
                    Err(now) => current = now,
                }
            }
        }
    }
}

enum Work {
    Start(usize, Row),
    Task(Task),
}

fn worker<'a>(shared: &Shared<'a>, done: SyncSender<usize>) -> Local<'a> {
    let mut local = Local {
        sink: shared.visitor.map(|visitor| visitor.sink()),
        ..Local::default()
    };
    while let Some(work) = shared.next() {
        let row = match &work {
            Work::Task(task) => task.row,
            Work::Start(row, _) => *row,
        };
        // Finishes this unit of work even if a visitor (or anything below) panics: the walk then
        // stops, every other worker is woken and the panic reaches the caller, instead of the
        // others waiting forever for a worker that will never finish.
        let mut guard = FinishGuard {
            shared,
            row,
            done: &done,
            row_bytes: 0,
        };
        // A row that cannot be started has its failure recorded and finishes like any other.
        let task = match work {
            Work::Task(task) => Some(task),
            Work::Start(row, start) => open_row(shared, &mut local, row, start),
        };
        if let Some(task) = task {
            if !shared.cancelled() {
                walk_directory(shared, &mut local, task, &mut guard.row_bytes);
            }
        }
    }
    local
}

struct FinishGuard<'g, 'a> {
    shared: &'g Shared<'a>,
    row: usize,
    done: &'g SyncSender<usize>,
    row_bytes: i64,
}

impl Drop for FinishGuard<'_, '_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.shared.stop.store(true, Ordering::SeqCst);
        }
        self.shared.add_bytes(self.row, self.row_bytes);
        self.shared.finished(self.row, self.done);
    }
}

/// Open a row the way the sequential Treemap walk does: look the name up, require a directory on
/// the walk's device, open it without following a symlink and require the opened directory to be
/// the inode looked up. Any failure is the row's result.
fn open_row(shared: &Shared<'_>, local: &mut Local<'_>, row: usize, start: Row) -> Option<Task> {
    let fail = |local: &mut Local<'_>, failure: RowFailure, issue: String| {
        local.issues.push(issue);
        *shared.failures[row]
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(failure);
        if failure == RowFailure::OtherDevice {
            mark_incomplete(shared, row);
        }
    };
    let dir = match start.source {
        RowSource::Opened(dir) => {
            // A descriptor that was listed before may not be at its start; the walk reads it
            // from the first name.
            if let Err(error) = dir.rewind() {
                fail(
                    local,
                    RowFailure::Unavailable,
                    format!("{}: {error}", start.path.display()),
                );
                return None;
            }
            if shared.config.stay_on_device && dir.device() != shared.config.device {
                fail(
                    local,
                    RowFailure::OtherDevice,
                    format!(
                        "Skipped a directory on another filesystem: {}",
                        start.path.display()
                    ),
                );
                return None;
            }
            dir
        }
        RowSource::Child(name) => {
            let Some(parent) = shared.parent else {
                fail(
                    local,
                    RowFailure::Unavailable,
                    format!("{}: no parent directory", start.path.display()),
                );
                return None;
            };
            let meta = match parent.entry(&name) {
                Ok(meta) => meta,
                Err(error) => {
                    fail(
                        local,
                        RowFailure::Unavailable,
                        format!("{}: {error}", start.path.display()),
                    );
                    return None;
                }
            };
            if meta.kind != AnchoredEntryKind::Directory {
                fail(
                    local,
                    RowFailure::Changed,
                    format!("Entry is no longer a directory: {}", start.path.display()),
                );
                return None;
            }
            if shared.config.stay_on_device && meta.device != shared.config.device {
                fail(
                    local,
                    RowFailure::OtherDevice,
                    format!(
                        "Skipped a directory on another filesystem: {}",
                        start.path.display()
                    ),
                );
                return None;
            }
            let child = match parent.open_child(&name) {
                Ok(child) => child,
                Err(error) => {
                    fail(
                        local,
                        RowFailure::Unavailable,
                        format!("{}: {error}", start.path.display()),
                    );
                    return None;
                }
            };
            if (child.device(), child.inode()) != (meta.device, meta.inode) {
                fail(
                    local,
                    RowFailure::Changed,
                    format!(
                        "Directory changed while it was being opened: {}",
                        start.path.display()
                    ),
                );
                return None;
            }
            child
        }
    };
    Some(Task {
        dir,
        path: start.path,
        depth: 1,
        row,
    })
}

fn mark_incomplete(shared: &Shared<'_>, row: usize) {
    shared.incomplete[row].store(true, Ordering::SeqCst);
}

/// Walk one directory and, depth-first, everything below it that is not handed to another
/// worker. Mirrors the sequential walk's per-entry rules and issue texts.
fn walk_directory(shared: &Shared<'_>, local: &mut Local<'_>, task: Task, row_bytes: &mut i64) {
    let Task {
        dir,
        path,
        depth,
        row,
    } = task;
    let config = shared.config;
    if depth > config.max_depth {
        local.issues.push(format!(
            "Depth limit reached; contents not measured: {}",
            path.display()
        ));
        local.counts.depth_limited += 1;
        mark_incomplete(shared, row);
        return;
    }
    if config.totals && !config.record_every_inode && dir.mount_id() != config.mount {
        // A mount of the same filesystem inside the walk: an inode with one name can be reached
        // twice, which this walk does not record. Measure again with every inode recorded.
        shared.remeasure.store(true, Ordering::SeqCst);
        shared.stop.store(true, Ordering::SeqCst);
        return;
    }
    // Every directory the walk reads was opened by the walk and is read once, a bufferful at a
    // time: memory per directory is bounded by the buffer, not by the number of names. Names
    // handled before a read error stay counted; the row is then incomplete (a lower bound).
    let rank = shared.ranks[row];
    let mut buffer = local
        .buffers
        .pop()
        .unwrap_or_else(|| vec![0u64; DIRENT_BUFFER_WORDS]);
    let mut chunk = Vec::new();
    loop {
        match dir.read_fresh_chunk(&mut buffer, &mut chunk) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                if !shared.cancelled() {
                    local.issues.push(format!("{}: {error}", path.display()));
                    mark_incomplete(shared, row);
                }
                break;
            }
        }
        if shared.cancelled() {
            return;
        }
        shared
            .entries_seen
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
        for (name, hint) in chunk.drain(..) {
            if shared.cancelled() {
                return;
            }
            local.counts.entries += 1;
            match hint {
                // A symbolic link or a special file is never followed and holds no bytes of its own
                // that the walk counts; readdir's type is enough.
                EntryTypeHint::Symlink => {
                    local.counts.symlinks += 1;
                    local.visit(&path, &name, SeenKind::Symlink, None);
                    continue;
                }
                EntryTypeHint::Other => {
                    local.counts.other += 1;
                    local.visit(&path, &name, SeenKind::Other, None);
                    continue;
                }
                EntryTypeHint::File if !config.sizes => {
                    local.counts.files += 1;
                    local.visit(&path, &name, SeenKind::File, None);
                    continue;
                }
                _ => {}
            }
            let entry_path = || path.join(&name);
            let meta = match dir.entry(&name) {
                Ok(meta) => meta,
                Err(error) => {
                    local
                        .issues
                        .push(format!("{}: {error}", entry_path().display()));
                    mark_incomplete(shared, row);
                    continue;
                }
            };
            match meta.kind {
                AnchoredEntryKind::File => {
                    local.counts.files += 1;
                    local.visit(&path, &name, SeenKind::File, Some(&meta));
                    if config.totals {
                        count_file(shared, local, (row, rank), &meta, row_bytes);
                    }
                }
                AnchoredEntryKind::Directory => {
                    local.counts.dirs += 1;
                    local.visit(&path, &name, SeenKind::Directory, Some(&meta));
                    if shared
                        .visitor
                        .is_some_and(|visitor| !visitor.descend(&path, &name))
                    {
                        continue;
                    }
                    if config.stay_on_device && meta.device != config.device {
                        local.issues.push(format!(
                            "Skipped a directory on another filesystem: {}",
                            entry_path().display()
                        ));
                        mark_incomplete(shared, row);
                        continue;
                    }
                    let child = match dir.open_child(&name) {
                        Ok(child) => child,
                        Err(error) => {
                            local
                                .issues
                                .push(format!("{}: {error}", entry_path().display()));
                            mark_incomplete(shared, row);
                            continue;
                        }
                    };
                    if (child.device(), child.inode()) != (meta.device, meta.inode) {
                        local.issues.push(format!(
                            "Directory changed while it was being opened: {}",
                            entry_path().display()
                        ));
                        mark_incomplete(shared, row);
                        continue;
                    }
                    let task = Task {
                        dir: child,
                        path: entry_path(),
                        depth: depth + 1,
                        row,
                    };
                    if let Some(task) = shared.offer(task) {
                        walk_directory(shared, local, task, row_bytes);
                    }
                }
                AnchoredEntryKind::Symlink => {
                    local.counts.symlinks += 1;
                    local.visit(&path, &name, SeenKind::Symlink, Some(&meta));
                }
                AnchoredEntryKind::Other => {
                    local.counts.other += 1;
                    local.visit(&path, &name, SeenKind::Other, Some(&meta));
                }
            }
        }
    }
    local.buffers.push(buffer);
}

/// Count one file for the row ranked `rank` (its bytes go to `row_bytes`): directly when its inode
/// cannot be reached again, otherwise through the shared inode map so the lowest-ranked row owns
/// it.
fn count_file(
    shared: &Shared<'_>,
    local: &mut Local<'_>,
    (row, rank): (usize, u32),
    meta: &AnchoredEntry,
    row_bytes: &mut i64,
) {
    let (key, bytes) = ((meta.device, meta.inode), meta.bytes);
    let signed = i64::try_from(bytes).unwrap_or(i64::MAX);
    if meta.links <= 1 && !shared.config.record_every_inode {
        *row_bytes = row_bytes.saturating_add(signed);
        local.counts.logical_bytes = local.counts.logical_bytes.saturating_add(bytes);
        return;
    }
    match shared.inodes.claim(key, rank, bytes) {
        Claim::New => {
            shared.holds_shared[row].store(true, Ordering::SeqCst);
            *row_bytes = row_bytes.saturating_add(signed);
            local.counts.logical_bytes = local.counts.logical_bytes.saturating_add(bytes);
        }
        Claim::Moved { from, bytes } => {
            shared.holds_shared[row].store(true, Ordering::SeqCst);
            let moved = i64::try_from(bytes).unwrap_or(i64::MAX);
            *row_bytes = row_bytes.saturating_add(moved);
            if let Some(previous) = shared.rank_to_row.get(&from) {
                shared.add_bytes(*previous, moved.saturating_neg());
            }
        }
        Claim::Counted => {}
    }
}

/// Rows for [`walk`] from plain paths (the benchmark harness and tests): each root is opened
/// anchored and ranked in the given order.
pub fn rows_from_paths(paths: &[PathBuf]) -> std::io::Result<Vec<Row>> {
    paths
        .iter()
        .enumerate()
        .map(|(rank, path)| {
            Ok(Row {
                source: RowSource::Opened(AnchoredDirectory::open(path)?),
                path: path.clone(),
                rank: rank as u32,
            })
        })
        .collect()
}

/// Whether any mount point lies strictly below one of `roots` (from `/proc/self/mountinfo`). A
/// walk told there is none still checks every directory's mount id and asks to be measured again
/// when one appears.
pub fn mounts_below(roots: &[&Path]) -> bool {
    let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return true;
    };
    text.lines().any(|line| {
        line.split(' ')
            .nth(4)
            .map(unescape_mount_path)
            .is_some_and(|mount| {
                roots
                    .iter()
                    .any(|root| mount.starts_with(root) && mount.as_path() != *root)
            })
    })
}

/// `/proc/self/mountinfo` writes space, tab, newline and backslash as `\ooo` octal escapes.
fn unescape_mount_path(field: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let digits = &bytes[i + 1..i + 4];
            if digits.iter().all(|d| (b'0'..=b'7').contains(d)) {
                let value = (digits[0] - b'0') as u32 * 64
                    + (digits[1] - b'0') as u32 * 8
                    + (digits[2] - b'0') as u32;
                if let Ok(byte) = u8::try_from(value) {
                    out.push(byte);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(OsString::from_vec(out))
}

/// Walk `roots` (absolute, normalized directories on one device) and return their totals. Inodes
/// with one name are recorded only when a mount lies below a root; a same-device mount found
/// anyway makes the walk run again with every inode recorded.
pub fn scan_paths<F>(
    roots: &[PathBuf],
    workers: usize,
    sizes: bool,
    cancellation: Option<&CancellationToken>,
    mut on_row_done: F,
) -> Result<WalkOutcome, String>
where
    F: FnMut(usize, RowTotal),
{
    let first = AnchoredDirectory::open(roots.first().ok_or("no root to scan")?)
        .map_err(|error| error.to_string())?;
    let max_depth = crate::analyzer::MAX_ANALYZER_DEPTH;
    let grant = crate::scan_budget::process_budget()
        .acquire(workers, descriptors_per_worker(max_depth), cancellation)
        .map_err(|error| format!("{error:?}"))?;
    let mut config = WalkConfig {
        workers: grant.workers(),
        max_depth,
        device: first.device(),
        mount: first.mount_id(),
        record_every_inode: mounts_below(&roots.iter().map(PathBuf::as_path).collect::<Vec<_>>()),
        sizes,
        totals: true,
        stay_on_device: true,
    };
    loop {
        let rows = rows_from_paths(roots).map_err(|error| error.to_string())?;
        match walk(
            None,
            rows,
            &[],
            &config,
            None,
            cancellation,
            &mut on_row_done,
        ) {
            Ok(outcome) => return Ok(outcome),
            Err(WalkError::Cancelled(message)) => return Err(message),
            Err(WalkError::Remeasure) if !config.record_every_inode => {
                config.record_every_inode = true;
            }
            Err(WalkError::Remeasure) => return Err("the walk could not settle its mounts".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_escapes_are_decoded() {
        // A backslash itself is written as \134.
        assert_eq!(
            unescape_mount_path("/mnt/back\\134slash"),
            PathBuf::from("/mnt/back\\slash")
        );
        assert_eq!(
            unescape_mount_path("/mnt/a\\040b"),
            PathBuf::from("/mnt/a b")
        );
        assert_eq!(
            unescape_mount_path("/mnt/tab\\011x"),
            PathBuf::from("/mnt/tab\tx")
        );
        assert_eq!(unescape_mount_path("/plain"), PathBuf::from("/plain"));
    }
}
