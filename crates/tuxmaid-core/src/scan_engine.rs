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
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Condvar, Mutex};

use crate::cancellation::CancellationToken;
use crate::fs_ops::{AnchoredDirectory, AnchoredEntry, AnchoredEntryKind, EntryTypeHint};

/// Queued tasks allowed per worker before a worker descends into a subdirectory itself.
pub const QUEUE_PER_WORKER: usize = 2;
const INODE_SHARDS: usize = 64;

/// A pool of worker threads that scans running at the same time share.
pub struct WorkerBudget {
    left: AtomicUsize,
}

impl WorkerBudget {
    pub const fn new(total: usize) -> Self {
        Self {
            left: AtomicUsize::new(total),
        }
    }

    /// Take up to `wanted` workers. A scan always gets at least one worker, so scans running
    /// together never wait for each other; the budget only keeps them from multiplying the
    /// machine's thread count.
    pub fn acquire(&self, wanted: usize) -> WorkerPermit<'_> {
        let wanted = wanted.max(1);
        let mut left = self.left.load(Ordering::SeqCst);
        loop {
            let taken = left.min(wanted);
            match self.left.compare_exchange_weak(
                left,
                left - taken,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => {
                    return WorkerPermit {
                        budget: self,
                        taken,
                    }
                }
                Err(now) => left = now,
            }
        }
    }
}

/// Every engine walk in this process takes its workers from here, so walks running at the same
/// time share the machine instead of multiplying its thread count.
static PROCESS_BUDGET: std::sync::OnceLock<WorkerBudget> = std::sync::OnceLock::new();

/// The process-wide worker budget: the machine's parallelism.
pub fn process_budget() -> &'static WorkerBudget {
    PROCESS_BUDGET.get_or_init(|| WorkerBudget::new(budget_total()))
}

fn budget_total() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Worker threads taken from a budget; returned when dropped.
pub struct WorkerPermit<'a> {
    budget: &'a WorkerBudget,
    taken: usize,
}

impl WorkerPermit<'_> {
    /// Workers to start: the ones taken, or one when the budget was exhausted.
    pub fn workers(&self) -> usize {
        self.taken.max(1)
    }
}

impl Drop for WorkerPermit<'_> {
    fn drop(&mut self) {
        self.budget.left.fetch_add(self.taken, Ordering::SeqCst);
    }
}

/// Workers a walk may run without risking the descriptor limit: each worker holds one directory
/// descriptor per level it is inside (up to `max_depth`), and the queue holds
/// [`QUEUE_PER_WORKER`] more each. The descriptors the process already has open and a reserve of
/// 64 are set aside first. With a low limit this is 1, which is what the sequential walk needs:
/// a parallel walk never turns a complete row into a partial one for lack of descriptors.
pub fn workers_within_descriptor_limit(wanted: usize, max_depth: usize) -> usize {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid out-pointer for getrlimit.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return 1;
    }
    let open = std::fs::read_dir("/proc/self/fd").map_or(256, |dir| dir.count() as u64);
    workers_for_limit(wanted, max_depth, limit.rlim_cur, open)
}

fn workers_for_limit(wanted: usize, max_depth: usize, limit: u64, open: u64) -> usize {
    let per_worker = (max_depth + 2 + QUEUE_PER_WORKER) as u64;
    let free = limit.saturating_sub(open + 64);
    (free / per_worker).clamp(1, wanted.max(1) as u64) as usize
}

/// The default worker count: at most 8, and one core left for the interface. Measured on 1M
/// entries (docs/scan-engine/REPORT.md): 8 workers take 217 ms, 20 take 169 ms for 77 % more
/// system CPU, so more than 8 buys little.
pub fn default_workers() -> usize {
    default_workers_for(budget_total())
}

fn default_workers_for(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(1, 8)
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
    inodes: InodeMap,
    stop: AtomicBool,
    remeasure: AtomicBool,
    cancellation: Option<&'a CancellationToken>,
}

/// Per-worker state, merged once at the end.
#[derive(Default)]
struct Local {
    counts: WalkCounts,
    issues: Vec<String>,
}

/// Walk `rows` with `config.workers` threads. `parent` is the directory [`RowSource::Child`]
/// rows are opened from. `seeds` are inodes already counted by the caller, with the rank that
/// owns them. `on_row_done(row, total)` is called on the calling thread as each row finishes, in
/// completion order, with that row's total so far (a row of lower rank can still take over a
/// hard-linked inode later; the final totals are in the outcome).
pub fn walk<F>(
    parent: Option<&AnchoredDirectory>,
    rows: Vec<Row>,
    seeds: &[((u64, u64), u32, u64)],
    config: &WalkConfig,
    cancellation: Option<&CancellationToken>,
    mut on_row_done: F,
) -> Result<WalkOutcome, WalkError>
where
    F: FnMut(usize, RowTotal),
{
    let row_count = rows.len();
    let ranks: Vec<u32> = rows.iter().map(|row| row.rank).collect();
    let rank_to_row = ranks.iter().enumerate().map(|(i, r)| (*r, i)).collect();
    let shared = Shared {
        config,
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
        inodes: InodeMap::new(),
        stop: AtomicBool::new(false),
        remeasure: AtomicBool::new(false),
        cancellation,
    };
    for (key, rank, bytes) in seeds {
        let _ = shared.inodes.claim(*key, *rank, *bytes);
    }
    let workers = config.workers.max(1).min(row_count.max(1) * 64);
    let (done_tx, done_rx) = sync_channel::<usize>(1024);
    let locals: Vec<Local> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let shared = &shared;
                let done_tx = done_tx.clone();
                scope.spawn(move || worker(shared, done_tx))
            })
            .collect();
        drop(done_tx);
        // The caller's callbacks run here, on its own thread, while the workers walk.
        for row in done_rx {
            on_row_done(row, shared.total(row));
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
            self.bytes[row].fetch_add(delta, Ordering::SeqCst);
        }
    }
}

enum Work {
    Start(usize, Row),
    Task(Task),
}

fn worker(shared: &Shared<'_>, done: SyncSender<usize>) -> Local {
    let mut local = Local::default();
    while let Some(work) = shared.next() {
        // A row that cannot be started has its failure recorded and finishes like any other.
        let (row, task) = match work {
            Work::Task(task) => (task.row, Some(task)),
            Work::Start(row, start) => (row, open_row(shared, &mut local, row, start)),
        };
        let mut row_bytes = 0i64;
        if let Some(task) = task {
            if !shared.cancelled() {
                walk_directory(shared, &mut local, task, &mut row_bytes);
            }
        }
        shared.add_bytes(row, row_bytes);
        shared.finished(row, &done);
    }
    local
}

/// Open a row the way the sequential Treemap walk does: look the name up, require a directory on
/// the walk's device, open it without following a symlink and require the opened directory to be
/// the inode looked up. Any failure is the row's result.
fn open_row(shared: &Shared<'_>, local: &mut Local, row: usize, start: Row) -> Option<Task> {
    let fail = |local: &mut Local, failure: RowFailure, issue: String| {
        local.issues.push(issue);
        *shared.failures[row]
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(failure);
        if failure == RowFailure::OtherDevice {
            mark_incomplete(shared, row);
        }
    };
    let dir = match start.source {
        RowSource::Opened(dir) => dir,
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
            if meta.device != shared.config.device {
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
fn walk_directory(shared: &Shared<'_>, local: &mut Local, task: Task, row_bytes: &mut i64) {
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
        mark_incomplete(shared, row);
        return;
    }
    if !config.record_every_inode && dir.mount_id() != config.mount {
        // A mount of the same filesystem inside the walk: an inode with one name can be reached
        // twice, which this walk does not record. Measure again with every inode recorded.
        shared.remeasure.store(true, Ordering::SeqCst);
        shared.stop.store(true, Ordering::SeqCst);
        return;
    }
    // Every directory the walk reads was opened by the walk and is read once.
    let names = match dir.read_fresh_typed_entries(shared.cancellation) {
        Ok(names) => names,
        Err(error) => {
            if shared.cancelled() {
                return;
            }
            local.issues.push(format!("{}: {error}", path.display()));
            mark_incomplete(shared, row);
            return;
        }
    };
    let rank = shared.ranks[row];
    for (name, hint) in names {
        if shared.cancelled() {
            return;
        }
        local.counts.entries += 1;
        match hint {
            // A symbolic link or a special file is never followed and holds no bytes of its own
            // that the walk counts; readdir's type is enough.
            EntryTypeHint::Symlink => {
                local.counts.symlinks += 1;
                continue;
            }
            EntryTypeHint::Other => {
                local.counts.other += 1;
                continue;
            }
            EntryTypeHint::File if !config.sizes => {
                local.counts.files += 1;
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
                count_file(shared, local, rank, &meta, row_bytes);
            }
            AnchoredEntryKind::Directory => {
                local.counts.dirs += 1;
                if meta.device != config.device {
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
            AnchoredEntryKind::Symlink => local.counts.symlinks += 1,
            AnchoredEntryKind::Other => local.counts.other += 1,
        }
    }
}

/// Count one file for the row ranked `rank` (its bytes go to `row_bytes`): directly when its inode
/// cannot be reached again, otherwise through the shared inode map so the lowest-ranked row owns
/// it.
fn count_file(
    shared: &Shared<'_>,
    local: &mut Local,
    rank: u32,
    meta: &AnchoredEntry,
    row_bytes: &mut i64,
) {
    let (key, bytes) = ((meta.device, meta.inode), meta.bytes);
    if meta.links <= 1 && !shared.config.record_every_inode {
        *row_bytes += bytes as i64;
        local.counts.logical_bytes += bytes;
        return;
    }
    match shared.inodes.claim(key, rank, bytes) {
        Claim::New => {
            *row_bytes += bytes as i64;
            local.counts.logical_bytes += bytes;
        }
        Claim::Moved { from, bytes } => {
            *row_bytes += bytes as i64;
            if let Some(previous) = shared.rank_to_row.get(&from) {
                shared.add_bytes(*previous, -(bytes as i64));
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
    let mut config = WalkConfig {
        workers: workers_within_descriptor_limit(workers, crate::analyzer::MAX_ANALYZER_DEPTH),
        max_depth: crate::analyzer::MAX_ANALYZER_DEPTH,
        device: first.device(),
        mount: first.mount_id(),
        record_every_inode: mounts_below(&roots.iter().map(PathBuf::as_path).collect::<Vec<_>>()),
        sizes,
    };
    loop {
        let rows = rows_from_paths(roots).map_err(|error| error.to_string())?;
        match walk(None, rows, &[], &config, cancellation, &mut on_row_done) {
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
    fn the_worker_budget_is_shared_and_returned() {
        let budget = WorkerBudget::new(6);
        let first = budget.acquire(4);
        assert_eq!(first.workers(), 4);
        let second = budget.acquire(4);
        assert_eq!(second.workers(), 2, "only what is left");
        let third = budget.acquire(4);
        assert_eq!(third.workers(), 1, "a scan always gets one worker");
        drop((first, second, third));
        assert_eq!(budget.acquire(6).workers(), 6, "every permit came back");
    }

    #[test]
    fn a_low_descriptor_limit_leaves_one_worker() {
        // 1024 (a common soft limit), 200 open: (1024 - 264) / 100 = 7 workers.
        assert_eq!(workers_for_limit(8, 96, 1024, 200), 7);
        assert_eq!(workers_for_limit(8, 96, 1 << 20, 200), 8);
        assert_eq!(workers_for_limit(8, 96, 256, 100), 1);
        assert_eq!(workers_for_limit(8, 96, 64, 100), 1);
        assert_eq!(workers_for_limit(0, 96, 1 << 20, 0), 1);
    }

    #[test]
    fn the_default_leaves_a_core_for_the_interface() {
        assert_eq!(default_workers_for(1), 1);
        assert_eq!(default_workers_for(2), 1);
        assert_eq!(default_workers_for(4), 3);
        assert_eq!(default_workers_for(9), 8);
        assert_eq!(default_workers_for(20), 8);
    }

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
