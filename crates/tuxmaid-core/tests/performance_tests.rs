//! Performance measurements for docs/PERFORMANCE.md: scan throughput and how quickly a cancelled
//! scan stops. `#[ignore]`d (timings depend on the machine); run with
//!
//!   cargo test --release -p tuxmaid-core --test performance_tests -- --ignored --nocapture --test-threads=1
//!
//! The synthetic tree lives in a temporary directory. The home-directory scans only read: they
//! are the same scans the application runs, and nothing is selected, moved or deleted.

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
