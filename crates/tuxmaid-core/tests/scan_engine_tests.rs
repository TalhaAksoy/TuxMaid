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

fn measure(listing: &DirectoryListing, backend: MeasureBackend) -> DirectoryListing {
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

#[test]
fn deep_rows_under_a_low_descriptor_limit_measure_like_the_sequential_walk() {
    const CHILD: &str = "TUXMAID_SCAN_LOW_LIMIT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        // The limit is per process; lower it in a child so no other test is affected.
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "deep_rows_under_a_low_descriptor_limit_measure_like_the_sequential_walk",
                "--exact",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success(), "the low-limit child failed");
        return;
    }
    let fixture = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    // Eight rows, each a chain 90 levels deep: eight workers would need ~740 descriptors.
    for row in 0..8 {
        let mut dir = root.join(format!("row-{row}"));
        for level in 0..90 {
            dir = dir.join(format!("{level}"));
            // Side branches at every level keep the shared queue full, so workers have to
            // descend the chains themselves, holding a descriptor per level.
            for side in 0..3 {
                let branch = dir.join(format!("side-{side}"));
                fs::create_dir_all(&branch).unwrap();
                write(&branch.join("f"), 1);
            }
        }
        fs::create_dir_all(&dir).unwrap();
        // Enough work at the bottom that every worker sits at full depth at the same time.
        for f in 0..3000 {
            write(&dir.join(format!("bottom-{f}")), 1 + row);
        }
    }
    let listing = IncrementalAnalyzer::list_immediate(&root, None).unwrap();
    // The sequential walk needs ~100 descriptors; give the process 160 in all.
    let limit = libc::rlimit {
        rlim_cur: 160,
        rlim_max: 160,
    };
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
    let expected = measure(&listing, MeasureBackend::Sequential);
    assert!(expected.issues.is_empty(), "{:?}", expected.issues);
    let got = measure(&listing, MeasureBackend::Parallel { threads: 8 });
    assert_eq!(rows(&got), rows(&expected));
    assert!(
        got.issues.is_empty(),
        "no row may be partial for lack of descriptors: {:?}",
        got.issues
    );
}
