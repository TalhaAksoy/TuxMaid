//! Duplicate Finder: the engine's discovery and the bounded hashing pool must give exactly the
//! groups the sequential search gives, in a disposable home, for any worker count.
#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::os::unix::fs::symlink;
use tuxmaid_core::duplicates::{DuplicateFinder, DuplicateGroup};
use tuxmaid_core::scan_engine::ScanBackend;

fn write(path: &std::path::Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn key(groups: &[DuplicateGroup]) -> Vec<(String, u64, Vec<String>)> {
    groups
        .iter()
        .map(|g| (g.hash.clone(), g.size, g.files.clone()))
        .collect()
}

#[test]
fn the_engine_finds_exactly_the_sequential_groups() {
    if !isolated_home::run_in_child("the_engine_finds_exactly_the_sequential_groups") {
        return;
    }
    let home = isolated_home::home();
    let docs = home.join("Documents");
    // Real duplicate groups of several sizes, spread over directories.
    for group in 0..40u32 {
        let content: Vec<u8> = (0..(1000 + group * 137))
            .map(|i| (i % 251) as u8 ^ group as u8)
            .collect();
        for copy in 0..(2 + group % 3) {
            write(
                &docs.join(format!("g{}/c{copy}/file-{group}.bin", group % 7)),
                &content,
            );
        }
    }
    // Same size and same first 4 KiB, different afterwards: never a group.
    let mut a = vec![7u8; 9000];
    let mut b = a.clone();
    a[8000] = 1;
    b[8000] = 2;
    write(&docs.join("prefix/a.bin"), &a);
    write(&docs.join("prefix/b.bin"), &b);
    // Hard links: one inode with three names is one candidate, not a group of its own.
    write(&docs.join("links/original.bin"), &vec![9u8; 5000]);
    fs::hard_link(
        docs.join("links/original.bin"),
        docs.join("links/second.bin"),
    )
    .unwrap();
    fs::hard_link(
        docs.join("links/original.bin"),
        docs.join("links/third.bin"),
    )
    .unwrap();
    write(&docs.join("links-copy/copy.bin"), &vec![9u8; 5000]);
    // Skipped: a Git working tree, hidden and blocked names, symlinks.
    write(&docs.join("project/.git/HEAD"), b"ref");
    write(&docs.join("project/dup.bin"), &vec![5u8; 3000]);
    write(&docs.join("elsewhere/dup.bin"), &vec![5u8; 3000]);
    write(&docs.join(".hidden/dup.bin"), &vec![5u8; 3000]);
    write(&docs.join("node_modules/dup.bin"), &vec![5u8; 3000]);
    symlink(docs.join("g1"), docs.join("link-to-g1")).unwrap();
    // Empty files are below every minimum.
    write(&docs.join("empty/a"), b"");
    write(&docs.join("empty/b"), b"");
    let roots = vec![docs.clone(), home.join("missing")];

    for min_size in [1u64, 2000, 6000] {
        let expected = DuplicateFinder::find_duplicates_with(
            &roots,
            min_size,
            None,
            ScanBackend::Sequential,
            |_, _, _| {},
        );
        if min_size == 1 {
            assert!(
                expected.len() >= 40,
                "the fixture holds groups: {}",
                expected.len()
            );
            let all: Vec<&String> = expected.iter().flat_map(|g| &g.files).collect();
            assert!(
                !all.iter().any(|f| f.contains("/prefix/")),
                "same prefix is not a group"
            );
            assert!(
                !all.iter().any(|f| f.contains("/project/")),
                "a Git tree is skipped"
            );
            assert!(!all
                .iter()
                .any(|f| f.contains(".hidden") || f.contains("node_modules")));
            let links = all.iter().filter(|f| f.contains("/links/")).count();
            assert_eq!(links, 1, "one name per inode");
        }
        for threads in [1, 2, 4, 8] {
            for _ in 0..3 {
                let got = DuplicateFinder::find_duplicates_with(
                    &roots,
                    min_size,
                    None,
                    ScanBackend::Parallel { threads },
                    |_, _, _| {},
                );
                assert_eq!(
                    key(&got),
                    key(&expected),
                    "min {min_size}, {threads} workers"
                );
            }
        }
    }
}

#[test]
fn a_cancelled_parallel_search_returns_nothing() {
    if !isolated_home::run_in_child("a_cancelled_parallel_search_returns_nothing") {
        return;
    }
    let home = isolated_home::home();
    for i in 0..300 {
        write(
            &home.join(format!("Documents/d{}/f{i}", i % 10)),
            &vec![(i % 3) as u8; 20_000],
        );
    }
    let token = tuxmaid_core::cancellation::CancellationToken::new();
    token.cancel();
    let got = DuplicateFinder::find_duplicates_with(
        &[home.join("Documents")],
        1,
        Some(&token),
        ScanBackend::Parallel { threads: 4 },
        |_, _, _| {},
    );
    assert!(got.is_empty());
}

/// The copy that is kept: Pictures, then Documents, then Desktop, then other folders, Downloads
/// last; within one folder the oldest, then the shortest path, then the path text. Checked against
/// the rule written out, in a disposable home whose XDG folders are the defaults.
#[test]
fn the_kept_copy_follows_the_folder_rank_then_age_then_path() {
    if !isolated_home::run_in_child("the_kept_copy_follows_the_folder_rank_then_age_then_path") {
        return;
    }
    use std::time::{Duration, SystemTime};
    let home = isolated_home::home();
    let at = |secs: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + secs);
    // (folder, name, age offset): newer files in better folders must still win on folder rank.
    let layout = [
        ("Downloads", "a", 0),
        ("Downloads", "bb", 0),
        ("Music", "old", 0),
        ("Music", "new", 500),
        ("Desktop", "x", 900),
        ("Documents", "y", 800),
        ("Documents", "z", 800),
        ("Documents/deeper", "y", 800),
        ("Pictures", "newest", 1000),
    ];
    let mut files = Vec::new();
    for (folder, name, age) in layout {
        let path = home.join(folder).join(name);
        write(&path, b"same");
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at(age))
            .unwrap();
        files.push(path.to_string_lossy().to_string());
    }
    let expected: Vec<String> = [
        "Pictures/newest",
        "Documents/y",
        "Documents/z",
        "Documents/deeper/y",
        "Desktop/x",
        "Music/old",
        "Music/new",
        "Downloads/a",
        "Downloads/bb",
    ]
    .iter()
    .map(|rel| home.join(rel).to_string_lossy().to_string())
    .collect();
    for rotation in 0..files.len() {
        let mut order = files.clone();
        order.rotate_left(rotation);
        tuxmaid_core::duplicates::order_by_keeper_preference(&mut order);
        assert_eq!(order, expected, "input rotated by {rotation}");
    }
}

/// Treemap, Large & Old Files and Duplicate Finder (discovery and hashing) at the same time, twice
/// each, all on the parallel engine in one process with a lowered descriptor limit: every result
/// equals its sequential answer, and the workers in use never exceed the process budget.
#[test]
fn mixed_modules_share_one_budget_and_give_the_sequential_answers() {
    for limit in ["256", "1024"] {
        if !isolated_home::run_in_child_with_env(
            "mixed_modules_share_one_budget_and_give_the_sequential_answers",
            &[("TUXMAID_MIXED_LIMIT", std::ffi::OsStr::new(limit))],
        ) {
            continue;
        }
        let limit: u64 = std::env::var("TUXMAID_MIXED_LIMIT")
            .unwrap()
            .parse()
            .unwrap();
        let home = isolated_home::home();
        let docs = home.join("Documents");
        for d in 0..30 {
            for f in 0..40 {
                let size = 2_000 + (f % 7) * 1_000;
                write(
                    &docs.join(format!("d{d}/s{}/f{f}", f % 3)),
                    &vec![(f % 5) as u8; size],
                );
            }
            write(
                &docs.join(format!("d{d}/big")),
                &vec![1u8; 200_000 + d * 10],
            );
        }
        let lowered = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lowered) }, 0);
        let roots = vec![docs.clone()];
        use tuxmaid_core::analyzer::{IncrementalAnalyzer, MeasureBackend};
        let listing = IncrementalAnalyzer::list_immediate(&docs, None).unwrap();
        let treemap = |backend| {
            let measured =
                IncrementalAnalyzer::measure_sizes_with(&listing, None, backend, |_, _| {}, |_| {})
                    .unwrap();
            let mut rows: Vec<_> = measured
                .entries
                .iter()
                .map(|e| (e.path.clone(), e.bytes))
                .collect();
            rows.sort();
            rows
        };
        let large = |backend| {
            tuxmaid_core::large_files::LargeOldFileScanner::scan_with(
                &roots,
                100_000,
                None,
                None,
                backend,
                |_, _| {},
            )
            .into_iter()
            .map(|f| (f.path, f.size))
            .collect::<Vec<_>>()
        };
        let dups = |backend| {
            key(&DuplicateFinder::find_duplicates_with(
                &roots,
                1_000,
                None,
                backend,
                |_, _, _| {},
            ))
        };
        let expected = (
            treemap(MeasureBackend::Sequential),
            large(ScanBackend::Sequential),
            dups(ScanBackend::Sequential),
        );
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for _ in 0..2 {
                handles.push(scope.spawn(|| {
                    assert_eq!(treemap(MeasureBackend::Parallel { threads: 8 }), expected.0)
                }));
                handles.push(
                    scope.spawn(|| {
                        assert_eq!(large(ScanBackend::Parallel { threads: 8 }), expected.1)
                    }),
                );
                handles.push(
                    scope.spawn(|| {
                        assert_eq!(dups(ScanBackend::Parallel { threads: 8 }), expected.2)
                    }),
                );
            }
            for handle in handles {
                handle.join().unwrap();
            }
        });
        let budget = tuxmaid_core::scan_budget::process_budget();
        assert!(
            budget.peak_workers_in_use() <= budget.capacity().workers,
            "limit {limit}: peak {} over capacity {:?}",
            budget.peak_workers_in_use(),
            budget.capacity()
        );
        println!(
            "limit {limit}: capacity {:?}, peak workers {}",
            budget.capacity(),
            budget.peak_workers_in_use()
        );
        return;
    }
}
