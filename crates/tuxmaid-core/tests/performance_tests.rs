//! Performance measurements for docs/PERFORMANCE.md: scan throughput and how quickly a cancelled
//! scan stops. `#[ignore]`d (timings depend on the machine); run with
//!
//!   cargo test --release -p tuxmaid-core --test performance_tests -- --ignored --nocapture --test-threads=1
//!
//! The synthetic tree lives in a temporary directory. The home-directory scans only read: they
//! are the same scans the application runs, and nothing is selected, moved or deleted.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tuxmaid_core::analyzer::IncrementalAnalyzer;
use tuxmaid_core::cancellation::CancellationToken;

const DIRS: usize = 400;
const FILES_PER_DIR: usize = 500;

fn synthetic_tree() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("fixture");
    for d in 0..DIRS {
        let dir = root.path().join(format!("d{d:03}")).join("nested");
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..FILES_PER_DIR {
            std::fs::write(dir.join(format!("f{f:03}.bin")), [f as u8; 64]).unwrap();
        }
    }
    root
}

/// Start `scan` on a thread, cancel it after `after`, and return how long it took to return.
fn cancellation_latency(
    after: Duration,
    scan: impl FnOnce(CancellationToken) + Send + 'static,
) -> Duration {
    let token = CancellationToken::new();
    let worker_token = token.clone();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        scan(worker_token);
        let _ = done_tx.send(Instant::now());
    });
    std::thread::sleep(after);
    let cancelled_at = Instant::now();
    token.cancel();
    let finished = done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("scan stopped");
    finished.saturating_duration_since(cancelled_at)
}

#[test]
#[ignore = "timing measurement; run explicitly"]
fn analyzer_throughput_and_cancellation_on_a_synthetic_tree() {
    let tree = synthetic_tree();
    let files = DIRS * FILES_PER_DIR;
    let start = Instant::now();
    let report = IncrementalAnalyzer::analyze(tree.path(), 50, 0, None, |_, _, _| {}).unwrap();
    let elapsed = start.elapsed();
    println!(
        "analyzer: {files} files in {DIRS} directories walked in {:.0} ms ({:.0} files/s), {} bytes",
        elapsed.as_secs_f64() * 1000.0,
        files as f64 / elapsed.as_secs_f64(),
        report.total_bytes
    );
    let mut latencies: Vec<Duration> = (0..7)
        .map(|_| {
            let path: PathBuf = tree.path().to_path_buf();
            cancellation_latency(elapsed / 3, move |token| {
                let _ = IncrementalAnalyzer::analyze(&path, 50, 0, Some(&token), |_, _, _| {});
            })
        })
        .collect();
    latencies.sort();
    println!(
        "analyzer cancellation latency over 7 runs: median {:.1} ms, max {:.1} ms",
        latencies[3].as_secs_f64() * 1000.0,
        latencies[6].as_secs_f64() * 1000.0
    );
    assert!(
        latencies[6] < Duration::from_millis(500),
        "a cancelled scan must stop within half a second"
    );
}

fn home() -> PathBuf {
    PathBuf::from(
        std::env::var("TUXMAID_PERF_ROOT").unwrap_or_else(|_| std::env::var("HOME").unwrap()),
    )
}

fn timed_scan(label: &str, limit: Duration, scan: impl FnOnce(&CancellationToken) -> String) {
    let token = CancellationToken::new();
    let watchdog = token.clone();
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        watchdog.cancel();
    });
    let start = Instant::now();
    let summary = scan(&token);
    let elapsed = start.elapsed();
    if token.is_cancelled() {
        println!(
            "{label}: not finished within {} s (cancelled)",
            limit.as_secs()
        );
    } else {
        println!("{label}: {:.1} s · {summary}", elapsed.as_secs_f64());
    }
}

#[test]
#[ignore = "reads this machine's home directory for timing; run explicitly"]
fn read_only_scans_of_the_real_home_directory() {
    let root = home();
    let limit = Duration::from_secs(300);
    timed_scan("treemap analysis of the home directory", limit, |token| {
        match IncrementalAnalyzer::analyze(&root, 50, 0, Some(token), |_, _, _| {}) {
            Ok(report) => format!(
                "{} bytes, {} issues",
                report.total_bytes,
                report.issues.len()
            ),
            Err(error) => format!("error: {error}"),
        }
    });
    timed_scan("large & old files (≥ 100 MiB, 180 days)", limit, |token| {
        let found = tuxmaid_core::large_files::LargeOldFileScanner::scan(
            std::slice::from_ref(&root),
            100 << 20,
            Some(180),
            Some(token),
            |_, _| {},
        );
        format!("{} files", found.len())
    });
    timed_scan("Smart Clean scan (safe profile)", limit, |token| {
        let scanner = tuxmaid_core::scanner::Scanner::new(tuxmaid_core::config::Config::default());
        let result = scanner.scan(
            tuxmaid_core::models::CleanupProfile::Safe,
            true,
            false,
            Some(token),
            |_, _, _| {},
        );
        format!("{} items, status {}", result.items.len(), result.status)
    });
    let latency = cancellation_latency(Duration::from_millis(1500), {
        let root = root.clone();
        move |token| {
            let _ =
                IncrementalAnalyzer::analyze(Path::new(&root), 50, 0, Some(&token), |_, _, _| {});
        }
    });
    println!(
        "cancelling the home-directory analysis after 1.5 s took {:.1} ms",
        latency.as_secs_f64() * 1000.0
    );
    assert!(latency < Duration::from_millis(500));
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

#[test]
#[ignore = "timing measurement; run explicitly"]
fn duplicate_detection_throughput_and_memory_after_repeated_scans() {
    const TEST_NAME: &str = "duplicate_detection_throughput_and_memory_after_repeated_scans";
    let report = std::env::temp_dir().join(format!("tuxmaid-perf-{}.txt", std::process::id()));
    if !isolated_home::is_isolated_child() {
        // The isolated child inherits this and writes what it measured there.
        std::env::set_var("TUXMAID_PERF_REPORT", &report);
    }
    if !isolated_home::run_in_child(TEST_NAME) {
        // The parent prints what the isolated child measured.
        print!("{}", std::fs::read_to_string(&report).unwrap_or_default());
        let _ = std::fs::remove_file(&report);
        return;
    }
    let report = PathBuf::from(std::env::var_os("TUXMAID_PERF_REPORT").unwrap());
    let say = |line: String| {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&report)
            .unwrap();
        writeln!(f, "{line}").unwrap();
    };
    // Below the disposable home: the finder scans user locations only.
    let root = isolated_home::home().join("Documents/duplicates-fixture");
    std::fs::create_dir_all(&root).unwrap();
    let root = &root;
    // 1 000 distinct 256 KiB files, each copied once: 2 000 files, 500 MiB, 1 000 groups.
    for i in 0..1000u32 {
        let dir = root.join(format!("d{:02}", i % 50));
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = vec![0u8; 256 * 1024];
        bytes[..4].copy_from_slice(&i.to_le_bytes());
        std::fs::write(dir.join(format!("a{i}.bin")), &bytes).unwrap();
        std::fs::write(dir.join(format!("b{i}.bin")), &bytes).unwrap();
    }
    let paths = [root.to_path_buf()];
    let start = Instant::now();
    let groups =
        tuxmaid_core::duplicates::DuplicateFinder::find_duplicates(&paths, 1, None, |_, _, _| {});
    let elapsed = start.elapsed();
    say(format!(
        "duplicates: 2000 files, 500 MiB, {} groups in {:.2} s ({:.0} MiB/s hashed)",
        groups.len(),
        elapsed.as_secs_f64(),
        500.0 / elapsed.as_secs_f64()
    ));
    assert_eq!(groups.len(), 1000);

    let before = rss_kib();
    for _ in 0..20 {
        let _ = IncrementalAnalyzer::analyze(root, 50, 0, None, |_, _, _| {}).unwrap();
        let _ = tuxmaid_core::duplicates::DuplicateFinder::find_duplicates(
            &paths,
            1,
            None,
            |_, _, _| {},
        );
    }
    let after = rss_kib();
    say(format!(
        "memory after 20 repeated analyzer + duplicate scans: {} KiB -> {} KiB ({:+} KiB)",
        before,
        after,
        after as i64 - before as i64
    ));
}

/// How long staging a permanent folder removal takes: the review records every entry below the
/// folder (S6) before the review dialog opens. Measured on synthetic trees of growing size in a
/// temporary directory; nothing is removed.
#[test]
#[ignore = "timing measurement; run explicitly"]
fn review_preparation_time_for_large_folders() {
    for (dirs, files_per_dir) in [(10, 1_000), (100, 1_000), (200, 1_000), (500, 1_000)] {
        let root = tempfile::tempdir().expect("fixture");
        let folder = root.path().join("target");
        for d in 0..dirs {
            let dir = folder.join(format!("d{d:03}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in 0..files_per_dir {
                std::fs::write(dir.join(format!("f{f:04}")), b"x").unwrap();
            }
        }
        // The tree was just written, so its metadata is in the page cache: this is the warm-cache
        // time. A cold cache (after a reboot) is slower.
        let start = Instant::now();
        let tree = tuxmaid_core::fs_ops::ReviewedTree::measure(&folder).expect("reviewed tree");
        let elapsed = start.elapsed();
        println!(
            "review preparation: {} entries recorded in {:.0} ms",
            tree.len(),
            elapsed.as_secs_f64() * 1000.0
        );
    }
}
