//! A real short SMART self-test through the reviewed path: stage → single-use token → polkit
//! (UDisks2 asks the desktop's authentication agent) → the drive starts → the drive reports a
//! result. It touches real hardware, so it is `#[ignore]`d and runs only when the drive is named
//! explicitly:
//!
//! ```sh
//! TUXMAID_SELFTEST_DRIVE=/org/freedesktop/UDisks2/drives/<id> \
//!     cargo test -p tuxmaid-core --test smart_selftest_tests -- --ignored --nocapture
//! ```
//!
//! A short self-test reads the drive and never writes user data. The audit record is written in
//! an isolated home.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::time::{Duration, Instant};
use tuxmaid_core::operations::OperationService;
use tuxmaid_linux::udisks::{selftest_state, SmartInterface};

#[test]
#[ignore = "starts a real self-test on the drive named by TUXMAID_SELFTEST_DRIVE"]
fn a_reviewed_short_selftest_runs_to_a_result() {
    const TEST_NAME: &str = "a_reviewed_short_selftest_runs_to_a_result";
    let drive = std::env::var("TUXMAID_SELFTEST_DRIVE")
        .expect("name the drive explicitly with TUXMAID_SELFTEST_DRIVE");
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    assert!(tuxmaid_core::reporting::AuditLogger::default()
        .log_file
        .starts_with(isolated_home::home()));
    let service = OperationService::default();
    let staged = service
        .stage_smart_selftest(&drive)
        .expect("stage the review");
    assert_eq!(staged.plan().items.len(), 1);
    assert!(!staged.plan().requires_extra_opt_in);

    let started = Instant::now();
    let report = service
        .execute(staged, false)
        .expect("authorized and started");
    assert_eq!(report.failed, 0, "{:?}", report.details);
    println!("{:?}", report.details);

    // NVMe short self-tests take up to about two minutes.
    let deadline = started + Duration::from_secs(10 * 60);
    let mut last = selftest_state(&drive, SmartInterface::Nvme).expect("state");
    while last.running() && Instant::now() < deadline {
        println!(
            "running, {}% remaining",
            last.percent_remaining
                .map(|p| p.to_string())
                .unwrap_or_else(|| "?".into())
        );
        std::thread::sleep(Duration::from_secs(10));
        last = selftest_state(&drive, SmartInterface::Nvme).expect("state");
    }
    println!(
        "finished after {} s with status {:?}",
        started.elapsed().as_secs(),
        last.status
    );
    assert!(!last.running(), "the test did not finish in ten minutes");
    assert_eq!(
        last.status, "success",
        "the drive reported {:?}",
        last.status
    );
    // The run is audited like every operation.
    assert!(tuxmaid_core::reporting::AuditLogger::default()
        .read_history(10)
        .iter()
        .any(|record| record.status == "completed"));
}
