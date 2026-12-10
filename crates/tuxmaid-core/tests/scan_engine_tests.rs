//! The parallel Storage Treemap walk against the sequential one: same rows, bytes, states and
//! issues on a tree built to be hard (hard links across and within rows and to immediate files,
//! unreadable directories, symlinks and loops, special files, names that are not UTF-8, a chain
//! deeper than the depth limit, many rows), for several worker counts and many repetitions.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tuxmaid_core::analyzer::{
    DirectoryListing, IncrementalAnalyzer, MeasureBackend, MAX_ANALYZER_DEPTH,
};
use tuxmaid_core::cancellation::CancellationToken;
use tuxmaid_core::scan_engine;

fn write(path: &Path, len: usize) {
    fs::write(path, vec![b'x'; len]).unwrap();
}

/// The tree. Returns the root (absolute, normalized).
fn hostile_tree(fixture: &tempfile::TempDir) -> PathBuf {
    let root = fs::canonicalize(fixture.path()).unwrap().join("tree");
    fs::create_dir(&root).unwrap();
    // Immediate files, one hard-linked into a directory row.
    write(&root.join("top-file"), 5000);
    write(&root.join("top-shared"), 70_000);
    // Rows a..f with nested content.
    for row in ["a", "b", "c", "d", "e", "f"] {
        let dir = root.join(row);
        for sub in 0..6 {
            let sub = dir.join(format!("sub-{sub}"));
            fs::create_dir_all(sub.join("deeper/still")).unwrap();
            for f in 0..10 {
                write(&sub.join(format!("f{f}")), 100 * (f + 1));
            }
            write(&sub.join("deeper/still/leaf"), 9000);
        }
    }
    // Hard links: across rows (a owns it in row order), within one row, and to an immediate file.
    write(&root.join("d/across"), 123_456);
    fs::hard_link(root.join("d/across"), root.join("b/across-link")).unwrap();
    fs::hard_link(root.join("d/across"), root.join("f/sub-1/across-link-2")).unwrap();
    fs::hard_link(root.join("c/sub-0/f3"), root.join("c/sub-5/f3-link")).unwrap();
    fs::hard_link(root.join("top-shared"), root.join("e/sub-2/top-link")).unwrap();
    // Symlinks (never followed), a loop, special files, names that are not UTF-8.
    symlink("../a", root.join("b/link-to-a")).unwrap();
    symlink("loop-2", root.join("c/loop-1")).unwrap();
    symlink("loop-1", root.join("c/loop-2")).unwrap();
    symlink("/nonexistent", root.join("e/broken")).unwrap();
    let fifo = std::ffi::CString::new(root.join("f/fifo").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    write(&root.join("a").join(OsStr::from_bytes(b"latin-\xe9")), 333);
    fs::create_dir(root.join("a").join(OsStr::from_bytes(b"dir-\xff"))).unwrap();
    write(
        &root.join("a").join(OsStr::from_bytes(b"dir-\xff/inside")),
        444,
    );
    // Unreadable directories: one inside a row, one as a row.
    fs::create_dir(root.join("e/locked")).unwrap();
    write(&root.join("e/locked/secret"), 10);
    fs::set_permissions(root.join("e/locked"), fs::Permissions::from_mode(0o000)).unwrap();
    fs::create_dir(root.join("locked-row")).unwrap();
    fs::set_permissions(root.join("locked-row"), fs::Permissions::from_mode(0o000)).unwrap();
    // A chain deeper than the depth limit.
    let mut deep = root.join("deep");
    for level in 0..(MAX_ANALYZER_DEPTH + 6) {
        deep = deep.join(format!("{level}"));
    }
    fs::create_dir_all(&deep).unwrap();
    write(&deep.join("bottom"), 1234);
    // Many small rows, and an empty one.
    for i in 0..300 {
        let dir = root.join(format!("many-{i:03}"));
        fs::create_dir(&dir).unwrap();
        write(&dir.join("x"), i);
    }
    fs::create_dir(root.join("empty-row")).unwrap();
    root
}

fn unlock(root: &Path) {
    for dir in [root.join("e/locked"), root.join("locked-row")] {
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
}

/// Flush the fixtures' filesystem before a measurement that is compared with another one. On
/// Btrfs (a container's overlay upper layer, or TMPDIR on Btrfs) the allocated size a file reports
/// changes for a moment while writeback of freshly written data runs, so two exact measurements
/// of a just-written tree taken at different times may legitimately differ by a block. The
/// comparison is between walks, not between moments.
fn settle() {
    let dir = fs::File::open(std::env::temp_dir()).expect("temporary directory");
    use std::os::fd::AsRawFd;
    // SAFETY: syncfs on a descriptor this function owns.
    assert_eq!(unsafe { libc::syncfs(dir.as_raw_fd()) }, 0);
}

fn measure(listing: &DirectoryListing, backend: MeasureBackend) -> DirectoryListing {
    settle();
    IncrementalAnalyzer::measure_sizes_with(listing, None, backend, |_, _| {}, |_| {})
        .expect("measurement")
}

fn rows(listing: &DirectoryListing) -> Vec<(PathBuf, u64, String)> {
    let mut rows: Vec<_> = listing
        .entries
        .iter()
        .map(|e| (e.path.clone(), e.bytes, format!("{:?}", e.state)))
        .collect();
    rows.sort();
    rows
}

fn sorted(mut issues: Vec<String>) -> Vec<String> {
    issues.sort();
    issues
}

#[test]
fn the_parallel_walk_measures_every_row_exactly_as_the_sequential_walk() {
    let fixture = tempfile::tempdir().unwrap();
    let root = hostile_tree(&fixture);
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    let expected = measure(&listing, MeasureBackend::Sequential);
    // The fixture really exercises what it claims to.
    assert!(expected
        .issues
        .iter()
        .any(|i| i.contains("Depth limit reached")));
    assert!(expected
        .issues
        .iter()
        .any(|i| i.contains("Permission denied")));
    for threads in [1, 2, 3, 4, 8, 16] {
        for repetition in 0..15 {
            let got = measure(&listing, MeasureBackend::Parallel { threads });
            assert_eq!(
                rows(&got),
                rows(&expected),
                "rows differ with {threads} workers (repetition {repetition})"
            );
            assert_eq!(
                sorted(got.issues.clone()),
                sorted(expected.issues.clone()),
                "issues differ with {threads} workers"
            );
            assert_eq!(got.complete, expected.complete);
        }
    }
    unlock(&root);
}

#[test]
fn a_shared_inode_belongs_to_the_first_row_in_row_order_whichever_worker_finds_it() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    // "z" is huge, so a worker on it is still busy when another reaches the link in "a"... and
    // the other way round; the owner must be "a" (row order) every time.
    fs::create_dir_all(root.join("a")).unwrap();
    fs::create_dir_all(root.join("z")).unwrap();
    for i in 0..2000 {
        write(&root.join(format!("z/filler-{i}")), 10);
    }
    write(&root.join("z/shared"), 50_000);
    fs::hard_link(root.join("z/shared"), root.join("a/shared")).unwrap();
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    let expected = measure(&listing, MeasureBackend::Sequential);
    for _ in 0..30 {
        let got = measure(&listing, MeasureBackend::Parallel { threads: 4 });
        assert_eq!(rows(&got), rows(&expected));
    }
}

#[test]
fn a_cancelled_parallel_walk_is_an_error_and_stops_promptly() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    for d in 0..40 {
        let dir = root.join(format!("d{d}"));
        fs::create_dir(&dir).unwrap();
        for f in 0..300 {
            write(&dir.join(format!("f{f}")), 1);
        }
    }
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    // Cancelled before it starts.
    let token = CancellationToken::new();
    token.cancel();
    assert!(IncrementalAnalyzer::measure_sizes_with(
        &listing,
        Some(&token),
        MeasureBackend::Parallel { threads: 4 },
        |_, _| {},
        |_| {}
    )
    .is_err());
    // Cancelled from a progress callback while workers are walking: an error, never a listing,
    // and the call returns with every worker joined.
    let token = CancellationToken::new();
    let started = Instant::now();
    let result = IncrementalAnalyzer::measure_sizes_with(
        &listing,
        Some(&token),
        MeasureBackend::Parallel { threads: 4 },
        |rows, _| {
            if rows == 2 {
                token.cancel();
            }
        },
        |_| {},
    );
    assert!(
        result.is_err(),
        "a cancelled walk is never a measured listing"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn many_rows_never_hold_a_descriptor_each() {
    // Rows are opened by the worker that starts them, so a listing with more rows than the
    // descriptor limit allows is measured completely.
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let rows_count = 3000;
    for i in 0..rows_count {
        let dir = root.join(format!("r{i:04}"));
        fs::create_dir(&dir).unwrap();
        write(&dir.join("f"), 1);
    }
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    // Only meaningful when the limit is below the row count; it is 1024 on most desktops.
    let got = measure(&listing, MeasureBackend::Parallel { threads: 8 });
    assert!(
        got.issues.is_empty(),
        "{:?}",
        &got.issues[..got.issues.len().min(3)]
    );
    assert_eq!(got.entries.len(), rows_count);
    let _ = limit;
}

#[test]
fn a_mount_below_the_root_is_seen_in_mountinfo() {
    // Read-only: the host's own mounts. "/" has mounts below it on every Linux system.
    assert!(scan_engine::mounts_below(&[Path::new("/")]));
}

/// Re-run this test binary for one test in a child process with `env` set; the descriptor limit
/// is per process, so lowering it in a child affects no other test.
fn in_child(test: &str, env: &[(&str, String)]) {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args([test, "--exact", "--test-threads=1"]);
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "child {test} {env:?} failed:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

const LIMIT_CHILD: &str = "TUXMAID_SCAN_LIMIT_CHILD";
const BUDGET_NOTE: &str = "Measured one directory at a time";

/// A tree with deep rows (90 levels, side branches at every level so workers have to descend
/// themselves) and wide rows (2000 entries in one directory).
fn deep_and_wide_tree(root: &Path) {
    for row in 0..6 {
        let mut dir = root.join(format!("deep-{row}"));
        for level in 0..90 {
            dir = dir.join(format!("{level}"));
            for side in 0..2 {
                let branch = dir.join(format!("side-{side}"));
                fs::create_dir_all(&branch).unwrap();
                write(&branch.join("f"), 1);
            }
        }
        fs::create_dir_all(&dir).unwrap();
        for f in 0..500 {
            write(&dir.join(format!("bottom-{f}")), 1 + row);
        }
    }
    for row in 0..4 {
        let dir = root.join(format!("wide-{row}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..2000 {
            write(&dir.join(format!("entry-{f}")), 2);
        }
        for d in 0..50 {
            fs::create_dir_all(dir.join(format!("sub-{d}/inner"))).unwrap();
            write(&dir.join(format!("sub-{d}/inner/x")), 3);
        }
    }
}

#[test]
fn every_descriptor_limit_gives_the_sequential_answer_or_says_why_not() {
    if let Ok(limit) = std::env::var(LIMIT_CHILD) {
        let limit: u64 = limit.parse().unwrap();
        let fixture = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(fixture.path()).unwrap();
        deep_and_wide_tree(&root);
        let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
        let lowered = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lowered) }, 0);
        let expected = measure(&listing, MeasureBackend::Sequential);
        assert!(expected.issues.is_empty(), "{:?}", expected.issues);
        // Four measurements at once, all drawing from the same process budget.
        let results: Vec<_> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| measure(&listing, MeasureBackend::Parallel { threads: 8 })))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let budget = tuxmaid_core::scan_budget::process_budget();
        for got in &results {
            assert_eq!(rows(got), rows(&expected), "limit {limit}");
            // No row is partial for lack of descriptors; the only possible issue is the note
            // that the budget could not hold one parallel worker.
            assert!(
                got.issues
                    .iter()
                    .all(|issue| issue.starts_with(BUDGET_NOTE)),
                "limit {limit}: {:?}",
                got.issues
            );
            let ran_sequentially = got.issues.iter().any(|i| i.starts_with(BUDGET_NOTE));
            let fits_one_worker = budget.capacity().descriptors
                >= scan_engine::descriptors_per_worker(MAX_ANALYZER_DEPTH);
            assert_eq!(ran_sequentially, !fits_one_worker, "limit {limit}");
        }
        assert!(budget.peak_workers_in_use() <= budget.capacity().workers);
        println!(
            "limit {limit}: capacity {:?}, peak workers {}",
            budget.capacity(),
            budget.peak_workers_in_use()
        );
        return;
    }
    for limit in [128u64, 160, 256, 512, 1024] {
        in_child(
            "every_descriptor_limit_gives_the_sequential_answer_or_says_why_not",
            &[(LIMIT_CHILD, limit.to_string())],
        );
    }
}

#[test]
fn every_published_row_is_final_and_published_once() {
    // "a" ranks first but is slow; "b" and "c" are quick and hold inodes that "a" also reaches.
    // The quick rows must not be published before "a" has finished, or they would show bytes
    // that "a" later takes over.
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    for i in 0..4000 {
        let dir = root.join(format!("a/d{}", i % 40));
        fs::create_dir_all(&dir).unwrap();
        write(&dir.join(format!("f{i}")), 10);
    }
    fs::create_dir_all(root.join("b")).unwrap();
    fs::create_dir_all(root.join("c")).unwrap();
    fs::create_dir_all(root.join("d")).unwrap();
    write(&root.join("b/shared-1"), 60_000);
    write(&root.join("c/shared-2"), 70_000);
    write(&root.join("d/alone"), 80_000);
    fs::hard_link(root.join("b/shared-1"), root.join("a/d39/link-1")).unwrap();
    fs::hard_link(root.join("c/shared-2"), root.join("a/d38/link-2")).unwrap();
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    let expected = measure(&listing, MeasureBackend::Sequential);
    let finals: std::collections::HashMap<PathBuf, (u64, String)> = expected
        .entries
        .iter()
        .map(|e| (e.path.clone(), (e.bytes, format!("{:?}", e.state))))
        .collect();
    for _ in 0..30 {
        let mut published: Vec<(PathBuf, u64, String)> = Vec::new();
        settle();
        let got = IncrementalAnalyzer::measure_sizes_with(
            &listing,
            None,
            MeasureBackend::Parallel { threads: 4 },
            |_, _| {},
            |rows| {
                for row in rows {
                    published.push((row.path.clone(), row.bytes, format!("{:?}", row.state)));
                }
            },
        )
        .unwrap();
        assert_eq!(rows(&got), rows(&expected));
        let mut seen = std::collections::HashSet::new();
        for (path, bytes, state) in &published {
            assert!(
                seen.insert(path.clone()),
                "{} published twice",
                path.display()
            );
            assert_eq!(
                Some(&(*bytes, state.clone())),
                finals.get(path),
                "{} was published with a value that is not its final one",
                path.display()
            );
        }
    }
}

#[test]
fn a_panicking_visitor_stops_the_walk_instead_of_hanging_it() {
    use tuxmaid_core::fs_ops::AnchoredEntry;
    use tuxmaid_core::scan_engine::{SeenKind, VisitSink, Visitor, WalkConfig};
    struct Exploding;
    struct Sink;
    impl Visitor for Exploding {
        fn sink(&self) -> Box<dyn VisitSink + Send + '_> {
            Box::new(Sink)
        }
    }
    impl VisitSink for Sink {
        fn entry(&mut self, _: &Path, name: &OsStr, _: SeenKind, _: Option<&AnchoredEntry>) {
            if name.as_bytes() == b"boom" {
                panic!("visitor failure");
            }
        }
    }
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    for d in 0..30 {
        let dir = root.join(format!("d{d}"));
        fs::create_dir(&dir).unwrap();
        for f in 0..200 {
            write(&dir.join(format!("f{f}")), 1);
        }
    }
    write(&root.join("d7/boom"), 1);
    let rows = scan_engine::rows_from_paths(std::slice::from_ref(&root)).unwrap();
    let dir = tuxmaid_core::fs_ops::AnchoredDirectory::open(&root).unwrap();
    let config = WalkConfig {
        workers: 4,
        max_depth: MAX_ANALYZER_DEPTH,
        device: dir.device(),
        mount: dir.mount_id(),
        record_every_inode: false,
        sizes: true,
        totals: true,
        stay_on_device: true,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan_engine::walk(None, rows, &[], &config, Some(&Exploding), None, |_, _| {})
        }));
        let _ = tx.send(result.is_err());
    });
    let panicked = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("the walk hung after a worker panicked");
    assert!(panicked, "the visitor's panic reaches the caller");
}

#[test]
fn the_parallel_size_of_counts_exactly_what_size_of_counts() {
    let fixture = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(fixture.path()).unwrap();
    let root = base.join("cache");
    for d in 0..20 {
        fs::create_dir_all(root.join(format!("d{d}/sub"))).unwrap();
        for f in 0..50 {
            write(&root.join(format!("d{d}/sub/f{f}")), (d * 100 + f) as usize);
        }
    }
    // Hard links: all names inside (counted once), one name outside (freed by nothing: not
    // counted), three names inside of four (not counted).
    write(&root.join("inside-a"), 40_000);
    fs::hard_link(root.join("inside-a"), root.join("d3/inside-b")).unwrap();
    write(&root.join("partly"), 50_000);
    fs::hard_link(root.join("partly"), base.join("outside-name")).unwrap();
    write(&root.join("three"), 60_000);
    fs::hard_link(root.join("three"), root.join("d1/three-b")).unwrap();
    fs::hard_link(root.join("three"), root.join("d2/three-c")).unwrap();
    fs::hard_link(root.join("three"), base.join("three-outside")).unwrap();
    // Symlinks are not followed; an unreadable directory is skipped by both.
    symlink(base.join("outside-name"), root.join("link")).unwrap();
    symlink(&base, root.join("link-to-base")).unwrap();
    fs::create_dir_all(root.join("locked")).unwrap();
    write(&root.join("locked/x"), 9_999);
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    settle();
    let expected = tuxmaid_core::system::size_of(&root, None);
    for threads in [1, 2, 4, 8] {
        for _ in 0..10 {
            settle();
            assert_eq!(
                tuxmaid_core::system::size_of_parallel(&root, None, threads),
                Some(expected),
                "{threads} workers"
            );
        }
    }
    // A file or a missing path is left to the sequential function.
    assert_eq!(
        tuxmaid_core::system::size_of_parallel(&root.join("inside-a"), None, 4),
        None
    );
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn the_adaptive_default_is_sequential_below_four_cpus_and_half_the_cpus_above() {
    use tuxmaid_core::scan_engine::{adaptive_backend_for, policy_workers, ScanBackend};
    if std::env::var_os("TUXMAID_SCAN_WORKERS").is_some() {
        return; // a tester's override changes the numbers on purpose
    }
    for cpus in [1, 2, 3] {
        assert_eq!(
            adaptive_backend_for(cpus),
            ScanBackend::Sequential,
            "{cpus} CPUs"
        );
    }
    for (cpus, workers) in [(4, 2), (6, 3), (8, 4), (12, 6), (16, 8), (20, 8), (64, 8)] {
        assert_eq!(policy_workers(cpus), workers);
        assert_eq!(
            adaptive_backend_for(cpus),
            ScanBackend::Parallel { threads: workers },
            "{cpus} CPUs"
        );
    }
    // The rollback switch overrides the default either way.
    assert_eq!(
        ScanBackend::from_setting(Some("sequential"), adaptive_backend_for(20)),
        ScanBackend::Sequential
    );
    assert!(matches!(
        ScanBackend::from_setting(Some("parallel"), adaptive_backend_for(2)),
        ScanBackend::Parallel { .. }
    ));
}
