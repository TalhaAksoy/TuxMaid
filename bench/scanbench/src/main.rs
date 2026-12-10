//! scanbench — dataset generator and one-run-per-process benchmark harness for TuxMaid scanning.
//!
//!   scanbench gen  --out DIR --seed N --entries N [--max-bytes N]
//!   scanbench run  --backend B --root DIR [--threads N] [--workload meta|enum] [--cancel-after-ms N]
//!   scanbench exec -- PROGRAM ARGS...        (time an external reference tool)
//!
//! `run` prints one JSON object: what the walk found (counts, logical and allocated bytes, errors)
//! and what it cost (wall time, time to first entry, CPU time, peak RSS, context switches, bytes
//! read from storage, peak thread and descriptor counts). One process per run, so peak RSS and
//! the counters describe that run only.
//!
//! Every backend applies the same policy: hidden names included, no ignore files, symbolic links
//! never followed (counted as entries), the walk stays on the root's device, each inode's size is
//! counted once (`meta`). Sizes use TuxMaid's own allocated-size rule.

mod gen;

use serde::Serialize;
use std::collections::HashSet;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A digest of a module's result set on stderr: every reported (path or key, bytes), sorted.
fn digest(mut rows: Vec<(String, u64)>) {
    use std::hash::{Hash, Hasher};
    rows.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    rows.hash(&mut h);
    eprintln!("DIGEST {} rows {:016x}", rows.len(), h.finish());
}

#[derive(Default, Serialize, Clone, Debug)]
struct Found {
    entries: u64,
    files: u64,
    dirs: u64,
    symlinks: u64,
    other: u64,
    logical_bytes: u64,
    allocated_bytes: u64,
    errors: u64,
    complete: bool,
}

impl Found {
    fn add(&mut self, o: &Found) {
        self.entries += o.entries;
        self.files += o.files;
        self.dirs += o.dirs;
        self.symlinks += o.symlinks;
        self.other += o.other;
        self.logical_bytes += o.logical_bytes;
        self.allocated_bytes += o.allocated_bytes;
        self.errors += o.errors;
    }
}

#[derive(Serialize)]
struct Report {
    backend: String,
    workload: String,
    threads: usize,
    root: String,
    found: Found,
    wall_ms: f64,
    first_entry_ms: Option<f64>,
    /// Treemap only: when the first measured row reached the caller (progress callback).
    first_row_ms: Option<f64>,
    cancel_latency_ms: Option<f64>,
    user_cpu_ms: f64,
    sys_cpu_ms: f64,
    peak_rss_kib: i64,
    voluntary_ctx: i64,
    involuntary_ctx: i64,
    read_bytes: u64,
    peak_threads: u64,
    peak_fds: u64,
    entries_per_s: f64,
}

/// TuxMaid's allocated-size rule (`system::allocated_or_length`).
fn allocated(blocks: u64, len: u64) -> u64 {
    let a = blocks.saturating_mul(512);
    if a > 0 {
        a
    } else {
        len.min(4096)
    }
}

/// Time of the first entry seen, shared by every backend.
struct First {
    start: Instant,
    at_us: AtomicU64,
}

impl First {
    fn mark(&self) {
        if self.at_us.load(Ordering::Relaxed) == 0 {
            let us = self.start.elapsed().as_micros().max(1) as u64;
            let _ = self
                .at_us
                .compare_exchange(0, us, Ordering::Relaxed, Ordering::Relaxed);
        }
    }
}

/// Classify one metadata record and add it (each inode's size once, through `seen`).
fn account(f: &mut Found, meta: &std::fs::Metadata, seen: &mut HashSet<(u64, u64)>, meta_on: bool) {
    f.entries += 1;
    let ft = meta.file_type();
    if ft.is_symlink() {
        f.symlinks += 1;
    } else if ft.is_dir() {
        f.dirs += 1;
    } else if ft.is_file() {
        f.files += 1;
        if meta_on && seen.insert((meta.dev(), meta.ino())) {
            f.logical_bytes += meta.len();
            f.allocated_bytes += allocated(meta.blocks(), meta.len());
        }
    } else {
        f.other += 1;
    }
}

fn walkdir_backend(root: &Path, meta_on: bool, first: &First) -> Found {
    let mut f = Found::default();
    let mut seen = HashSet::new();
    for item in walkdir::WalkDir::new(root)
        .min_depth(1)
        .follow_links(false)
        .same_file_system(true)
    {
        let entry = match item {
            Ok(e) => e,
            Err(_) => {
                f.errors += 1;
                continue;
            }
        };
        first.mark();
        if meta_on {
            match entry.metadata() {
                Ok(m) => account(&mut f, &m, &mut seen, true),
                Err(_) => {
                    f.errors += 1;
                    f.entries += 1;
                }
            }
        } else {
            count_type(&mut f, entry.file_type());
        }
    }
    f.complete = f.errors == 0;
    f
}

fn count_type(f: &mut Found, ft: std::fs::FileType) {
    f.entries += 1;
    if ft.is_symlink() {
        f.symlinks += 1;
    } else if ft.is_dir() {
        f.dirs += 1;
    } else if ft.is_file() {
        f.files += 1;
    } else if ft.is_fifo() || ft.is_socket() || ft.is_block_device() || ft.is_char_device() {
        f.other += 1;
    } else {
        f.other += 1;
    }
}

fn jwalk_backend(root: &Path, threads: usize, meta_on: bool, first: &First) -> Found {
    let root_dev = std::fs::symlink_metadata(root)
        .map(|m| m.dev())
        .unwrap_or(0);
    let mut f = Found::default();
    let mut seen = HashSet::new();
    let walk = jwalk::WalkDirGeneric::<((), ())>::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .min_depth(1)
        .parallelism(jwalk::Parallelism::RayonNewPool(threads))
        .process_read_dir(move |_, _, _, children| {
            // Stay on the root's device, like every other backend.
            for child in children.iter_mut().flatten() {
                if child.file_type.is_dir() {
                    match std::fs::symlink_metadata(child.path()) {
                        Ok(m) if m.dev() != root_dev => child.read_children_path = None,
                        _ => {}
                    }
                }
            }
        });
    for item in walk {
        let entry = match item {
            Ok(e) => e,
            Err(_) => {
                f.errors += 1;
                continue;
            }
        };
        first.mark();
        if meta_on {
            match std::fs::symlink_metadata(entry.path()) {
                Ok(m) => account(&mut f, &m, &mut seen, true),
                Err(_) => {
                    f.errors += 1;
                    f.entries += 1;
                }
            }
        } else {
            count_type(&mut f, entry.file_type);
        }
        if entry.read_children_error.is_some() {
            f.errors += 1;
        }
    }
    f.complete = f.errors == 0;
    f
}

fn ignore_backend(root: &Path, threads: usize, meta_on: bool, first: &First) -> Found {
    let total = Arc::new(Mutex::new((Found::default(), HashSet::<(u64, u64)>::new())));
    let walker = ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .hidden(false)
        .follow_links(false)
        .same_file_system(true)
        .threads(threads)
        .build_parallel();
    type Sizes = Arc<Mutex<std::collections::HashMap<(u64, u64), (u64, u64)>>>;
    struct Local {
        f: Found,
        seen: HashSet<(u64, u64)>,
        total: Arc<Mutex<(Found, HashSet<(u64, u64)>)>>,
        buf: Vec<((u64, u64), (u64, u64))>,
        sizes: Sizes,
    }
    impl Drop for Local {
        fn drop(&mut self) {
            self.sizes.lock().unwrap().extend(self.buf.drain(..));
            // Thread-local results merged once; inode sets merged so each inode counts once.
            let mut t = self.total.lock().unwrap();
            t.0.entries += self.f.entries;
            t.0.files += self.f.files;
            t.0.dirs += self.f.dirs;
            t.0.symlinks += self.f.symlinks;
            t.0.other += self.f.other;
            t.0.errors += self.f.errors;
            for (key, _) in std::mem::take(&mut self.seen).into_iter().map(|k| (k, ())) {
                let _ = t.1.insert(key);
            }
        }
    }
    // Sizes per inode are summed after the merge: (dev, ino) -> (logical, allocated), so an
    // inode reached from two threads counts once.
    let sizes: Sizes = Arc::new(Mutex::new(std::collections::HashMap::new()));
    walker.run(|| {
        let mut local = Local {
            f: Found::default(),
            seen: HashSet::new(),
            total: total.clone(),
            buf: Vec::new(),
            sizes: sizes.clone(),
        };
        Box::new(move |item| {
            let entry = match item {
                Ok(e) => e,
                Err(_) => {
                    local.f.errors += 1;
                    return ignore::WalkState::Continue;
                }
            };
            if entry.depth() == 0 {
                return ignore::WalkState::Continue;
            }
            first.mark();
            if meta_on {
                match entry.metadata() {
                    Ok(m) => {
                        let ft = m.file_type();
                        local.f.entries += 1;
                        if ft.is_symlink() {
                            local.f.symlinks += 1;
                        } else if ft.is_dir() {
                            local.f.dirs += 1;
                        } else if ft.is_file() {
                            local.f.files += 1;
                            if local.seen.insert((m.dev(), m.ino())) {
                                local.buf.push((
                                    (m.dev(), m.ino()),
                                    (m.len(), allocated(m.blocks(), m.len())),
                                ));
                                if local.buf.len() >= 4096 {
                                    let mut s = local.sizes.lock().unwrap();
                                    s.extend(local.buf.drain(..));
                                }
                            }
                        } else {
                            local.f.other += 1;
                        }
                    }
                    Err(_) => {
                        local.f.errors += 1;
                        local.f.entries += 1;
                    }
                }
            } else if let Some(ft) = entry.file_type() {
                count_type(&mut local.f, ft);
            }
            ignore::WalkState::Continue
        })
    });
    // Every visitor (and its buffer) is dropped when `run` returns.
    let t = Arc::try_unwrap(total).ok().unwrap().into_inner().unwrap();
    let mut f = t.0;
    let s = Arc::try_unwrap(sizes).ok().unwrap().into_inner().unwrap();
    let _ = t.1;
    for (_, (l, a)) in s {
        f.logical_bytes += l;
        f.allocated_bytes += a;
    }
    f.complete = f.errors == 0;
    f
}

/// A plain parallel walk over `std::fs` by path: a shared stack of directories, scoped threads,
/// thread-local counts merged at the end. The reference for "what std alone gives".
fn stdpar_backend(root: &Path, threads: usize, meta_on: bool, first: &First) -> Found {
    let root_dev = std::fs::symlink_metadata(root)
        .map(|m| m.dev())
        .unwrap_or(0);
    let queue = Mutex::new((vec![root.to_path_buf()], 0usize));
    let cv = std::sync::Condvar::new();
    let total = Mutex::new((
        Found::default(),
        std::collections::HashMap::<(u64, u64), (u64, u64)>::new(),
    ));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut f = Found::default();
                let mut sizes = std::collections::HashMap::<(u64, u64), (u64, u64)>::new();
                loop {
                    let dir = {
                        let mut q = queue.lock().unwrap();
                        loop {
                            if let Some(d) = q.0.pop() {
                                q.1 += 1;
                                break Some(d);
                            }
                            if q.1 == 0 {
                                break None;
                            }
                            q = cv.wait(q).unwrap();
                        }
                    };
                    let Some(dir) = dir else {
                        cv.notify_all();
                        break;
                    };
                    let mut subdirs = Vec::new();
                    match std::fs::read_dir(&dir) {
                        Ok(rd) => {
                            for e in rd {
                                let Ok(e) = e else {
                                    f.errors += 1;
                                    continue;
                                };
                                first.mark();
                                let path = e.path();
                                let m = match std::fs::symlink_metadata(&path) {
                                    Ok(m) => m,
                                    Err(_) => {
                                        f.errors += 1;
                                        f.entries += 1;
                                        continue;
                                    }
                                };
                                if meta_on {
                                    count_type(&mut f, m.file_type());
                                    if m.is_file() {
                                        sizes.insert(
                                            (m.dev(), m.ino()),
                                            (m.len(), allocated(m.blocks(), m.len())),
                                        );
                                    }
                                } else {
                                    count_type(&mut f, m.file_type());
                                }
                                if m.is_dir() && m.dev() == root_dev {
                                    subdirs.push(path);
                                }
                            }
                        }
                        Err(_) => f.errors += 1,
                    }
                    let mut q = queue.lock().unwrap();
                    q.0.extend(subdirs);
                    q.1 -= 1;
                    drop(q);
                    cv.notify_all();
                }
                let mut t = total.lock().unwrap();
                t.0.add(&f);
                t.1.extend(sizes);
            });
        }
    });
    let (mut f, sizes) = total.into_inner().unwrap();
    for (_, (l, a)) in sizes {
        f.logical_bytes += l;
        f.allocated_bytes += a;
    }
    f.complete = f.errors == 0;
    f
}

#[cfg(feature = "engine")]
fn engine_backend(
    root: &Path,
    threads: usize,
    meta_on: bool,
    first: &First,
    cancel: Option<&tuxmaid_core::cancellation::CancellationToken>,
) -> Found {
    // The engine walks rows; one row per immediate subdirectory gives the workers rows to start
    // from, like the Treemap's listing does. The root's own files are counted here.
    let root_dir = match tuxmaid_core::fs_ops::AnchoredDirectory::open(root) {
        Ok(d) => d,
        Err(_) => return Found::default(),
    };
    let mut f = Found::default();
    let mut rows = Vec::new();
    for name in root_dir.entry_names().unwrap_or_default() {
        f.entries += 1;
        match root_dir.entry(&name) {
            Ok(m) if m.kind == tuxmaid_core::fs_ops::AnchoredEntryKind::Directory => {
                f.dirs += 1;
                rows.push(root.join(&name));
            }
            Ok(m) if m.kind == tuxmaid_core::fs_ops::AnchoredEntryKind::File => {
                f.files += 1;
                if meta_on {
                    f.allocated_bytes += m.bytes;
                }
            }
            Ok(m) if m.kind == tuxmaid_core::fs_ops::AnchoredEntryKind::Symlink => f.symlinks += 1,
            Ok(_) => f.other += 1,
            Err(_) => f.errors += 1,
        }
    }
    first.mark();
    match tuxmaid_core::scan_engine::scan_paths(&rows, threads, meta_on, cancel, |_, _| {
        first.mark()
    }) {
        Ok(o) => {
            f.entries += o.counts.entries;
            f.files += o.counts.files;
            f.dirs += o.counts.dirs;
            f.symlinks += o.counts.symlinks;
            f.other += o.counts.other;
            f.allocated_bytes += o.totals.iter().map(|t| t.bytes).sum::<u64>();
            f.errors += o.issues.len() as u64;
            f.complete = f.errors == 0 && o.totals.iter().all(|t| t.complete);
            f
        }
        Err(_) => Found::default(),
    }
}

/// The engine as a plain walker at one of the fd comparison levels: `count` (count entries),
/// `paths` (build every native path), `filter` (paths of names containing "a"), `stream`
/// (paths in batches of 256 through a bounded channel to a consumer thread), `print` (the
/// consumer writes every path and a newline to stdout). No sizes are read; the walk crosses no
/// device boundary and follows no symlink, like `fd -HI --one-file-system`.
#[cfg(feature = "engine")]
fn engine_level(root: &Path, threads: usize, level: &str, first: &First) -> Found {
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use tuxmaid_core::fs_ops::AnchoredEntry;
    use tuxmaid_core::scan_engine::{SeenKind, VisitSink, Visitor};
    struct Sink<'a> {
        level: &'a str,
        count: u64,
        batch: Vec<PathBuf>,
        tx: Option<std::sync::mpsc::SyncSender<Vec<PathBuf>>>,
        total: &'a std::sync::atomic::AtomicU64,
        first: &'a First,
    }
    impl VisitSink for Sink<'_> {
        fn entry(&mut self, parent: &Path, name: &OsStr, _: SeenKind, _: Option<&AnchoredEntry>) {
            self.first.mark();
            match self.level {
                "count" => self.count += 1,
                "paths" => {
                    let path = parent.join(name);
                    self.count += path.as_os_str().len().min(1) as u64;
                }
                "filter" => {
                    if name.as_bytes().contains(&b'a') {
                        let path = parent.join(name);
                        self.count += path.as_os_str().len().min(1) as u64;
                    }
                }
                _ => {
                    self.batch.push(parent.join(name));
                    if self.batch.len() == 256 {
                        let full = std::mem::take(&mut self.batch);
                        let _ = self.tx.as_ref().unwrap().send(full);
                    }
                }
            }
        }
    }
    impl Drop for Sink<'_> {
        fn drop(&mut self) {
            if !self.batch.is_empty() {
                let rest = std::mem::take(&mut self.batch);
                let _ = self.tx.as_ref().unwrap().send(rest);
            }
            self.total.fetch_add(self.count, Ordering::Relaxed);
        }
    }
    struct Walker<'a> {
        level: &'a str,
        tx: Option<std::sync::mpsc::SyncSender<Vec<PathBuf>>>,
        total: &'a std::sync::atomic::AtomicU64,
        first: &'a First,
    }
    impl Visitor for Walker<'_> {
        fn sink(&self) -> Box<dyn VisitSink + Send + '_> {
            Box::new(Sink {
                level: self.level,
                count: 0,
                batch: Vec::new(),
                tx: self.tx.clone(),
                total: self.total,
                first: self.first,
            })
        }
    }
    let total = std::sync::atomic::AtomicU64::new(0);
    let streamed = std::sync::atomic::AtomicU64::new(0);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<PathBuf>>(2 * threads);
    let print = level == "print";
    let mut errors = 0;
    std::thread::scope(|scope| {
        let consumer = scope.spawn(|| {
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            for batch in rx {
                streamed.fetch_add(batch.len() as u64, Ordering::Relaxed);
                if print {
                    for path in batch {
                        let _ = out.write_all(path.as_os_str().as_bytes());
                        let _ = out.write_all(b"\n");
                    }
                }
            }
        });
        let walker = Walker {
            level,
            tx: Some(tx),
            total: &total,
            first,
        };
        let rows = tuxmaid_core::scan_engine::rows_from_paths(&[root.to_path_buf()]).unwrap();
        let dir = tuxmaid_core::fs_ops::AnchoredDirectory::open(root).unwrap();
        let config = tuxmaid_core::scan_engine::WalkConfig {
            workers: threads,
            max_depth: 4096,
            device: dir.device(),
            mount: dir.mount_id(),
            record_every_inode: false,
            sizes: false,
            totals: false,
            stay_on_device: true,
        };
        match tuxmaid_core::scan_engine::walk(
            None,
            rows,
            &[],
            &config,
            Some(&walker),
            None,
            |_, _| {},
        ) {
            Ok(outcome) => errors = outcome.issues.len() as u64,
            Err(_) => errors = u64::MAX,
        }
        drop(walker);
        consumer.join().unwrap();
    });
    let entries = total.load(Ordering::Relaxed) + streamed.load(Ordering::Relaxed);
    Found {
        entries,
        errors,
        complete: errors == 0,
        ..Found::default()
    }
}

/// `ignore` at the same levels as [`engine_level`].
fn ignore_level(root: &Path, threads: usize, level: &str, first: &First) -> Found {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    let total = std::sync::atomic::AtomicU64::new(0);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<PathBuf>>(2 * threads);
    let print = level == "print";
    std::thread::scope(|scope| {
        let consumer = scope.spawn(|| {
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            let mut n = 0u64;
            for batch in rx {
                n += batch.len() as u64;
                if print {
                    for path in batch {
                        let _ = out.write_all(path.as_os_str().as_bytes());
                        let _ = out.write_all(b"\n");
                    }
                }
            }
            n
        });
        ignore::WalkBuilder::new(root)
            .standard_filters(false)
            .hidden(false)
            .follow_links(false)
            .same_file_system(true)
            .threads(threads)
            .build_parallel()
            .run(|| {
                struct Local<'a> {
                    count: u64,
                    batch: Vec<PathBuf>,
                    tx: std::sync::mpsc::SyncSender<Vec<PathBuf>>,
                    total: &'a std::sync::atomic::AtomicU64,
                }
                impl Drop for Local<'_> {
                    fn drop(&mut self) {
                        if !self.batch.is_empty() {
                            let _ = self.tx.send(std::mem::take(&mut self.batch));
                        }
                        self.total.fetch_add(self.count, Ordering::Relaxed);
                    }
                }
                let mut local = Local {
                    count: 0,
                    batch: Vec::new(),
                    tx: tx.clone(),
                    total: &total,
                };
                Box::new(move |item| {
                    let Ok(entry) = item else {
                        return ignore::WalkState::Continue;
                    };
                    if entry.depth() == 0 {
                        return ignore::WalkState::Continue;
                    }
                    first.mark();
                    match level {
                        "count" => local.count += 1,
                        "paths" => {
                            let path = entry.into_path();
                            local.count += path.as_os_str().len().min(1) as u64;
                        }
                        "filter" => {
                            if entry.file_name().as_bytes().contains(&b'a') {
                                let path = entry.into_path();
                                local.count += path.as_os_str().len().min(1) as u64;
                            }
                        }
                        _ => {
                            local.batch.push(entry.into_path());
                            if local.batch.len() == 256 {
                                let _ = local.tx.send(std::mem::take(&mut local.batch));
                            }
                        }
                    }
                    ignore::WalkState::Continue
                })
            });
        drop(tx);
        let streamed = consumer.join().unwrap();
        total.fetch_add(streamed, Ordering::Relaxed);
    });
    Found {
        entries: total.load(Ordering::Relaxed),
        complete: true,
        ..Found::default()
    }
}

/// The Storage Treemap's own measurement: the immediate listing, then `measure_sizes`.
fn treemap_backend(
    root: &Path,
    threads: usize,
    first: &First,
    first_row: &First,
    cancel: Option<&tuxmaid_core::cancellation::CancellationToken>,
) -> Found {
    use tuxmaid_core::analyzer::IncrementalAnalyzer;
    let _ = threads;
    let listing = match IncrementalAnalyzer::list_immediate(root, cancel) {
        Ok(l) => l,
        Err(_) => return Found::default(),
    };
    first.mark();
    #[cfg(feature = "engine")]
    let result = if threads > 0 {
        IncrementalAnalyzer::measure_sizes_with(
            &listing,
            cancel,
            tuxmaid_core::analyzer::MeasureBackend::Parallel { threads },
            |_, _| first_row.mark(),
            |_| {},
        )
    } else {
        IncrementalAnalyzer::measure_sizes(&listing, cancel, |_, _| first_row.mark(), |_| {})
    };
    #[cfg(not(feature = "engine"))]
    let result =
        IncrementalAnalyzer::measure_sizes(&listing, cancel, |_, _| first_row.mark(), |_| {});
    match result {
        Ok(measured) => Found {
            entries: measured.entries.len() as u64,
            allocated_bytes: measured.entries.iter().map(|e| e.bytes).sum(),
            errors: measured.issues.len() as u64,
            complete: measured.complete
                && measured
                    .entries
                    .iter()
                    .all(|e| e.state == tuxmaid_core::analyzer::MeasurementState::Complete),
            ..Found::default()
        },
        Err(_) => Found::default(),
    }
}

fn read_proc_io() -> u64 {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| {
                    l.strip_prefix("read_bytes: ")
                        .map(|v| v.trim().parse().ok())
                })
                .flatten()
        })
        .unwrap_or(0)
}

/// Samples the process's thread and descriptor counts every 2 ms while a run is going.
fn sampler(stop: Arc<AtomicBool>) -> std::thread::JoinHandle<(u64, u64)> {
    std::thread::spawn(move || {
        let (mut threads, mut fds) = (0u64, 0u64);
        while !stop.load(Ordering::Relaxed) {
            if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
                if let Some(t) = s
                    .lines()
                    .find_map(|l| {
                        l.strip_prefix("Threads:")
                            .map(|v| v.trim().parse::<u64>().ok())
                    })
                    .flatten()
                {
                    // The sampler itself is not part of the run.
                    threads = threads.max(t.saturating_sub(1));
                }
            }
            if let Ok(rd) = std::fs::read_dir("/proc/self/fd") {
                // The read_dir handle itself is one descriptor.
                fds = fds.max((rd.count() as u64).saturating_sub(1));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        (threads, fds)
    })
}

fn rusage(who: i32) -> libc::rusage {
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(who, &mut r) };
    r
}

fn ms(tv: libc::timeval) -> f64 {
    tv.tv_sec as f64 * 1000.0 + tv.tv_usec as f64 / 1000.0
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("gen") => {
            let out = PathBuf::from(arg(&args, "--out").expect("--out"));
            let seed = arg(&args, "--seed").map_or(42, |s| s.parse().unwrap());
            let entries = arg(&args, "--entries").expect("--entries").parse().unwrap();
            let max_bytes = arg(&args, "--max-bytes").map_or(8 << 30, |s| s.parse().unwrap());
            let plain = args.iter().any(|a| a == "--plain");
            let m = gen::generate(&out, seed, entries, &gen::Limits { max_bytes, plain })
                .unwrap_or_else(|e| {
                    eprintln!("gen: {e}");
                    std::process::exit(1)
                });
            println!("{}", serde_json::to_string(&m).unwrap());
        }
        Some("run") => run(&args),
        Some("gen-links") => {
            // `--entries` files spread over 100 directories in two rows, every file with a second
            // name in the other row: every inode goes through the shared inode map.
            let out = PathBuf::from(arg(&args, "--out").expect("--out"));
            let entries: u64 = arg(&args, "--entries").expect("--entries").parse().unwrap();
            assert!(std::fs::symlink_metadata(&out).is_err(), "exists");
            for i in 0..entries {
                let d = i % 100;
                let a = out.join(format!("a/d{d:03}"));
                let b = out.join(format!("b/d{d:03}"));
                if i < 100 {
                    std::fs::create_dir_all(&a).unwrap();
                    std::fs::create_dir_all(&b).unwrap();
                }
                std::fs::write(a.join(format!("f{i}")), b"0123456789").unwrap();
                std::fs::hard_link(a.join(format!("f{i}")), b.join(format!("f{i}"))).unwrap();
            }
            println!("{{\"files\":{entries}}}");
        }
        Some("gen-errors") => {
            // `--entries` unreadable directories (each one an issue), in 10 rows.
            use std::os::unix::fs::PermissionsExt;
            let out = PathBuf::from(arg(&args, "--out").expect("--out"));
            let entries: u64 = arg(&args, "--entries").expect("--entries").parse().unwrap();
            assert!(std::fs::symlink_metadata(&out).is_err(), "exists");
            for i in 0..entries {
                let d = out.join(format!("row-{}/locked-{i}", i % 10));
                std::fs::create_dir_all(&d).unwrap();
                std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o000)).unwrap();
            }
            println!("{{\"unreadable\":{entries}}}");
        }
        Some("gen-wide") => {
            // One row holding one directory of `--entries` empty files (inodes only).
            let out = PathBuf::from(arg(&args, "--out").expect("--out"));
            let entries: u64 = arg(&args, "--entries").expect("--entries").parse().unwrap();
            if std::fs::symlink_metadata(&out).is_ok() {
                eprintln!("gen-wide: {} already exists", out.display());
                std::process::exit(1);
            }
            let dir = out.join("wide");
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..entries {
                std::fs::File::create_new(dir.join(format!("entry-{i:08}"))).unwrap();
            }
            println!("{{\"entries\":{entries}}}");
        }
        Some("exec") => exec(&args),
        #[cfg(feature = "engine")]
        Some("parity") => parity(&args),
        #[cfg(feature = "engine")]
        Some("concurrent") => concurrent(&args),
        _ => {
            eprintln!("usage: scanbench gen|run|exec …");
            std::process::exit(2);
        }
    }
}

fn run(args: &[String]) {
    let backend = arg(args, "--backend").expect("--backend");
    // The Treemap opens an absolute, normalized path one component at a time.
    let root = std::fs::canonicalize(arg(args, "--root").expect("--root")).expect("root");
    let threads: usize = arg(args, "--threads").map_or(8, |s| s.parse().unwrap());
    let workload = arg(args, "--workload").unwrap_or_else(|| "meta".into());
    let meta_on = workload == "meta";
    let cancel_after = arg(args, "--cancel-after-ms").map(|s| s.parse::<u64>().unwrap());

    // Grow the descriptor table once before timing: a new process pays for that growth the first
    // time it holds more than 64 descriptors (a multi-threaded one waits for an RCU grace period),
    // which the application pays at most once per session. Without this, small walks that hold
    // many descriptors at once are charged for it in every run.
    // SAFETY: duplicating stdin to a free descriptor number and closing the duplicate.
    unsafe {
        let high = libc::fcntl(0, libc::F_DUPFD_CLOEXEC, 900);
        if high >= 0 {
            libc::close(high);
        }
    }
    let io_before = read_proc_io();
    let stop = Arc::new(AtomicBool::new(false));
    let sampler = sampler(stop.clone());
    let token = tuxmaid_core::cancellation::CancellationToken::new();
    let cancelled_at = Arc::new(Mutex::new(None::<Instant>));
    if let Some(after) = cancel_after {
        let token = token.clone();
        let cancelled_at = cancelled_at.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(after));
            *cancelled_at.lock().unwrap() = Some(Instant::now());
            token.cancel();
        });
    }
    let first = First {
        start: Instant::now(),
        at_us: AtomicU64::new(0),
    };
    let start = first.start;
    let first_row = First {
        start,
        at_us: AtomicU64::new(0),
    };
    let cancel = cancel_after.map(|_| &token);
    let found = match backend.as_str() {
        "walkdir" => walkdir_backend(&root, meta_on, &first),
        "jwalk" => jwalk_backend(&root, threads, meta_on, &first),
        "ignore" => ignore_backend(&root, threads, meta_on, &first),
        "stdpar" => stdpar_backend(&root, threads, meta_on, &first),
        "treemap-legacy" => treemap_backend(&root, 0, &first, &first_row, cancel),
        "dups" | "dups-parallel" => {
            std::env::set_var("HOME", root.parent().expect("parent"));
            // The user's own XDG folders must not decide anything in a benchmark.
            std::env::set_var("XDG_CONFIG_HOME", root.parent().expect("parent").join(".config"));
            let start = Instant::now();
            let phases = std::cell::RefCell::new(Vec::<(String, f64)>::new());
            let mark = |phase: &str| {
                let mut p = phases.borrow_mut();
                if p.last().map(|(name, _)| name.as_str()) != Some(phase) {
                    p.push((phase.to_string(), start.elapsed().as_secs_f64() * 1000.0));
                }
            };
            let on_progress = |_: usize, _: &str, phase: tuxmaid_core::duplicates::DuplicatePhase| {
                first.mark();
                mark(&format!("{phase:?}"));
            };
            #[cfg(feature = "engine")]
            let groups = tuxmaid_core::duplicates::DuplicateFinder::find_duplicates_with(
                std::slice::from_ref(&root),
                1,
                cancel,
                if backend == "dups-parallel" {
                    tuxmaid_core::scan_engine::ScanBackend::Parallel { threads }
                } else {
                    tuxmaid_core::scan_engine::ScanBackend::Sequential
                },
                on_progress,
            );
            #[cfg(not(feature = "engine"))]
            let groups = tuxmaid_core::duplicates::DuplicateFinder::find_duplicates(
                std::slice::from_ref(&root),
                1,
                cancel,
                on_progress,
            );
            eprintln!("PHASES {:?}", phases.borrow());
            digest(
                groups
                    .iter()
                    .map(|g| (format!("{} {}", g.hash, g.files.join("\t")), g.size))
                    .collect(),
            );
            Found {
                entries: groups.len() as u64,
                files: groups.iter().map(|g| g.files.len() as u64).sum(),
                logical_bytes: groups.iter().map(|g| g.size * (g.files.len() as u64 - 1)).sum(),
                complete: true,
                ..Found::default()
            }
        }
        "purge" | "purge-parallel" | "developer" | "developer-parallel" | "browser"
        | "browser-parallel" | "downloads" | "downloads-parallel" => {
            // One module's real scan of a synthetic home (bench/scanbench/gen-modules-home.sh).
            // The digest covers every reported (path, bytes), so result sets can be compared.
            std::env::set_var("HOME", &root);
            std::env::set_var("XDG_CONFIG_HOME", root.join(".config"));
            std::env::set_var("XDG_CACHE_HOME", root.join(".cache"));
            std::env::set_var("XDG_DATA_HOME", root.join(".local/share"));
            if backend.ends_with("-parallel") {
                std::env::set_var("TUXMAID_SCAN_ENGINE", "parallel");
            }
            let mut rows: Vec<(String, u64)> = Vec::new();
            match backend.trim_end_matches("-parallel") {
                "purge" => {
                    for a in tuxmaid_core::purge::ProjectPurgeManager::scan_projects(
                        std::slice::from_ref(&root),
                        cancel,
                        |_, _, _| first.mark(),
                    ) {
                        rows.push((a.path, a.bytes));
                    }
                }
                "developer" => {
                    for s in tuxmaid_core::developer::DeveloperStorageCenter::scan_storage(cancel) {
                        rows.push((s.path.unwrap_or_default(), s.bytes));
                    }
                }
                "browser" => {
                    for r in tuxmaid_core::browser_storage::BrowserStorageInspector::inspect() {
                        rows.push((format!("{}/{}", r.browser, r.profile), r.cache_bytes));
                        rows.push((format!("{}/{} persistent", r.browser, r.profile), r.persistent_bytes));
                    }
                }
                _ => {
                    let r = tuxmaid_core::smart_downloads::SmartDownloadsScanner::scan(0, cancel);
                    for i in r
                        .installers
                        .iter()
                        .chain(&r.archives)
                        .chain(&r.incomplete)
                        .chain(&r.duplicates)
                    {
                        rows.push((i.path.clone(), i.size));
                    }
                }
            }
            first.mark();
            digest(rows.clone());
            Found {
                entries: rows.len() as u64,
                allocated_bytes: rows.iter().map(|(_, b)| b).sum(),
                complete: true,
                ..Found::default()
            }
        }
        "smartclean" | "smartclean-parallel" => {
            // A real Smart Clean scan (safe profile) of a home whose ~/.cache is the dataset's
            // .cache folder; the parallel case selects the engine for its size estimates.
            std::env::set_var("HOME", &root);
            std::env::set_var("XDG_CONFIG_HOME", root.join(".config"));
            std::env::remove_var("XDG_CACHE_HOME");
            if backend == "smartclean-parallel" {
                std::env::set_var("TUXMAID_SCAN_ENGINE", "parallel");
            }
            let scanner = tuxmaid_core::scanner::Scanner::new(tuxmaid_core::config::Config::default());
            let result = scanner.scan(
                tuxmaid_core::models::CleanupProfile::Safe,
                false,
                false,
                cancel,
                |_, _, _| first.mark(),
            );
            Found {
                entries: result.items.len() as u64,
                allocated_bytes: result.items.iter().map(|i| i.estimated_bytes).sum(),
                complete: result.issues.is_empty(),
                errors: result.issues.len() as u64,
                ..Found::default()
            }
        }
        "sizeof-parallel" => {
            #[cfg(feature = "engine")]
            let bytes = tuxmaid_core::system::size_of_parallel(&root, cancel, threads).unwrap_or(0);
            #[cfg(not(feature = "engine"))]
            let bytes = 0;
            first.mark();
            Found {
                allocated_bytes: bytes,
                complete: true,
                ..Found::default()
            }
        }
        "sizeof" => {
            // system::size_of, the reclaimable-size walk Smart Clean, Developer Storage, Project
            // Purge and Browser Privacy use for every item they offer.
            let bytes = tuxmaid_core::system::size_of(&root, cancel);
            first.mark();
            Found {
                allocated_bytes: bytes,
                complete: true,
                ..Found::default()
            }
        }
        "largefiles" | "largefiles-parallel" => {
            // Large & Old Files only scans below $HOME: the dataset's parent stands in for it.
            std::env::set_var("HOME", root.parent().expect("parent"));
            // The user's own XDG folders must not decide anything in a benchmark.
            std::env::set_var("XDG_CONFIG_HOME", root.parent().expect("parent").join(".config"));
            #[cfg(feature = "engine")]
            let backend_choice = if backend == "largefiles-parallel" {
                tuxmaid_core::scan_engine::ScanBackend::Parallel { threads }
            } else {
                tuxmaid_core::scan_engine::ScanBackend::Sequential
            };
            #[cfg(feature = "engine")]
            let found = tuxmaid_core::large_files::LargeOldFileScanner::scan_with(
                std::slice::from_ref(&root),
                50_000,
                None,
                cancel,
                backend_choice,
                |_, _| first.mark(),
            );
            #[cfg(not(feature = "engine"))]
            let found = tuxmaid_core::large_files::LargeOldFileScanner::scan(
                std::slice::from_ref(&root),
                50_000,
                None,
                cancel,
                |_, _| first.mark(),
            );
            digest(found.iter().map(|f| (f.path.clone(), f.size)).collect());
            Found {
                entries: found.len() as u64,
                files: found.len() as u64,
                logical_bytes: found.iter().map(|f| f.size).sum(),
                complete: true,
                ..Found::default()
            }
        }
        level @ ("ignore-count" | "ignore-paths" | "ignore-filter" | "ignore-stream"
        | "ignore-print") => ignore_level(&root, threads, &level["ignore-".len()..], &first),
        #[cfg(feature = "engine")]
        level @ ("engine-count" | "engine-paths" | "engine-filter" | "engine-stream"
        | "engine-print") => engine_level(&root, threads, &level["engine-".len()..], &first),
        #[cfg(feature = "engine")]
        "treemap-parallel" => treemap_backend(&root, threads, &first, &first_row, cancel),
        #[cfg(feature = "engine")]
        "engine" => engine_backend(&root, threads, meta_on, &first, cancel),
        other => {
            eprintln!("unknown backend {other}");
            std::process::exit(2);
        }
    };
    let end = Instant::now();
    let wall = end - start;
    stop.store(true, Ordering::Relaxed);
    let (peak_threads, peak_fds) = sampler.join().unwrap();
    let r = rusage(libc::RUSAGE_SELF);
    let cancel_latency_ms = cancelled_at
        .lock()
        .unwrap()
        .map(|at| end.saturating_duration_since(at).as_secs_f64() * 1000.0);
    let first_us = first.at_us.load(Ordering::Relaxed);
    let report = Report {
        backend,
        workload,
        threads,
        root: root.display().to_string(),
        entries_per_s: found.entries as f64 / wall.as_secs_f64(),
        found,
        wall_ms: wall.as_secs_f64() * 1000.0,
        first_entry_ms: (first_us > 0).then(|| first_us as f64 / 1000.0),
        first_row_ms: {
            let us = first_row.at_us.load(Ordering::Relaxed);
            (us > 0).then(|| us as f64 / 1000.0)
        },
        cancel_latency_ms,
        user_cpu_ms: ms(r.ru_utime),
        sys_cpu_ms: ms(r.ru_stime),
        peak_rss_kib: r.ru_maxrss,
        voluntary_ctx: r.ru_nvcsw,
        involuntary_ctx: r.ru_nivcsw,
        read_bytes: read_proc_io().saturating_sub(io_before),
        peak_threads,
        peak_fds,
    };
    println!("{}", serde_json::to_string(&report).unwrap());
}

/// Measure `--root` with the sequential Treemap walk and then, `--repeat` times for each worker
/// count in `--threads`, with the parallel one; every row (path, bytes, state), the sorted issues
/// and the completeness must be identical. Prints one JSON line; exits 1 on any difference.
#[cfg(feature = "engine")]
fn parity(args: &[String]) {
    use tuxmaid_core::analyzer::{IncrementalAnalyzer, MeasureBackend};
    let given = arg(args, "--root").expect("--root");
    let root = match std::fs::canonicalize(&given) {
        Ok(root) => root,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"root": given, "error": error.to_string(), "result": "ERROR"})
            );
            std::process::exit(2);
        }
    };
    let threads: Vec<usize> = arg(args, "--threads")
        .unwrap_or_else(|| "1,2,4,8".into())
        .split(',')
        .map(|t| t.parse().unwrap())
        .collect();
    let repeat: usize = arg(args, "--repeat").map_or(5, |s| s.parse().unwrap());
    let listing = match IncrementalAnalyzer::list_immediate(&root, None) {
        Ok(listing) => listing,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"root": root.display().to_string(), "error": error, "result": "ERROR"})
            );
            std::process::exit(2);
        }
    };
    let snapshot = |l: &tuxmaid_core::analyzer::DirectoryListing| {
        let mut rows: Vec<_> = l
            .entries
            .iter()
            .map(|e| (e.path.clone(), e.bytes, format!("{:?}", e.state)))
            .collect();
        rows.sort();
        let mut issues = l.issues.clone();
        issues.sort();
        (rows, issues, l.complete)
    };
    let sequential = IncrementalAnalyzer::measure_sizes_with(
        &listing,
        None,
        MeasureBackend::Sequential,
        |_, _| {},
        |_| {},
    );
    let mut mismatches = Vec::new();
    let mut runs = 0;
    let expected = sequential.as_ref().map(snapshot);
    for t in &threads {
        for _ in 0..repeat {
            runs += 1;
            let got = IncrementalAnalyzer::measure_sizes_with(
                &listing,
                None,
                MeasureBackend::Parallel { threads: *t },
                |_, _| {},
                |_| {},
            );
            let got = got.as_ref().map(snapshot);
            if got != expected {
                mismatches.push(format!("{t} workers: {:?}", got.as_ref().err()));
            }
        }
    }
    let (rows, issues, complete, bytes) = match &expected {
        Ok((rows, issues, complete)) => (
            rows.len(),
            issues.len(),
            *complete,
            rows.iter().map(|r| r.1).sum::<u64>(),
        ),
        Err(_) => (0, 0, false, 0),
    };
    println!(
        "{}",
        serde_json::json!({
            "root": root.display().to_string(),
            "sequential_error": expected.as_ref().err(),
            "rows": rows,
            "issues": issues,
            "complete": complete,
            "bytes": bytes,
            "parallel_runs": runs,
            "mismatches": mismatches,
            "result": if mismatches.is_empty() { "PASS" } else { "FAIL" },
        })
    );
    if !mismatches.is_empty() {
        std::process::exit(1);
    }
}

/// `--requests N` Treemap measurements of `--root` at once (parallel walk, `--threads` each),
/// sampling the process's threads and descriptors; reports their peaks, the budget's capacity and
/// peak, and the wall time. Every result must equal the sequential measurement.
#[cfg(feature = "engine")]
fn concurrent(args: &[String]) {
    use tuxmaid_core::analyzer::{IncrementalAnalyzer, MeasureBackend};
    let root = std::fs::canonicalize(arg(args, "--root").expect("--root")).expect("root");
    let requests: usize = arg(args, "--requests").map_or(4, |s| s.parse().unwrap());
    let threads: usize = arg(args, "--threads").map_or(8, |s| s.parse().unwrap());
    let listing = IncrementalAnalyzer::list_immediate(&root, None).expect("listing");
    let total = |l: &tuxmaid_core::analyzer::DirectoryListing| -> u64 {
        l.entries.iter().map(|e| e.bytes).sum()
    };
    let expected = total(
        &IncrementalAnalyzer::measure_sizes_with(
            &listing,
            None,
            MeasureBackend::Sequential,
            |_, _| {},
            |_| {},
        )
        .expect("sequential"),
    );
    let stop = Arc::new(AtomicBool::new(false));
    let sampler = sampler(stop.clone());
    let start = Instant::now();
    let results: Vec<u64> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..requests)
            .map(|_| {
                scope.spawn(|| {
                    total(
                        &IncrementalAnalyzer::measure_sizes_with(
                            &listing,
                            None,
                            MeasureBackend::Parallel { threads },
                            |_, _| {},
                            |_| {},
                        )
                        .expect("parallel"),
                    )
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let wall = start.elapsed();
    stop.store(true, Ordering::Relaxed);
    let (peak_threads, peak_fds) = sampler.join().unwrap();
    let budget = tuxmaid_core::scan_budget::process_budget();
    let r = rusage(libc::RUSAGE_SELF);
    println!(
        "{}",
        serde_json::json!({
            "requests": requests,
            "threads_per_request": threads,
            "wall_ms": wall.as_secs_f64() * 1000.0,
            "all_equal_sequential": results.iter().all(|t| *t == expected),
            "budget_workers": budget.capacity().workers,
            "budget_descriptors": budget.capacity().descriptors,
            "budget_peak_workers": budget.peak_workers_in_use(),
            "peak_threads_sampled": peak_threads,
            "peak_fds_sampled": peak_fds,
            "peak_rss_kib": r.ru_maxrss,
            "user_cpu_ms": ms(r.ru_utime),
            "sys_cpu_ms": ms(r.ru_stime),
        })
    );
}

/// Run an external reference tool (fd, find, du) and report its wall time and resource use.
fn exec(args: &[String]) {
    let pos = args
        .iter()
        .position(|a| a == "--")
        .expect("exec -- PROGRAM …");
    let cmd = &args[pos + 1..];
    let start = Instant::now();
    let child = std::process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn");
    let pid = child.id() as i32;
    let out = child.wait_with_output().expect("wait");
    let wall = start.elapsed();
    let r = rusage(libc::RUSAGE_CHILDREN);
    let _ = pid;
    let lines = out
        .stdout
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .count();
    println!(
        "{}",
        serde_json::json!({
            "backend": cmd.join(" "),
            "wall_ms": wall.as_secs_f64() * 1000.0,
            "output_lines": lines,
            "user_cpu_ms": ms(r.ru_utime),
            "sys_cpu_ms": ms(r.ru_stime),
            "peak_rss_kib": r.ru_maxrss,
            "voluntary_ctx": r.ru_nvcsw,
            "involuntary_ctx": r.ru_nivcsw,
            "exit": out.status.code(),
        })
    );
}
