//! Reviewed systemd operations end to end, against a disposable transient **user** unit.
//!
//! The audit log is written, so each case runs in an isolated child process whose `HOME` and
//! `XDG_*` base directories point at a fixture. The session bus variables are inherited, so the
//! real user manager is reached; only the transient unit this test creates is touched. Cases skip
//! with a message where no user manager exists (CI containers).

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::process::Command;
use std::time::{Duration, Instant};
use tuxmaid_core::operations::OperationService;
use tuxmaid_linux::systemd::{unit_details, Scope, UnitAction};

fn user_manager_available() -> bool {
    let available = tuxmaid_linux::systemd::available()
        && tuxmaid_linux::systemd::list_units(Scope::User).is_ok();
    // On a developer machine the real path must run: set TUXMAID_REQUIRE_USER_MANAGER=1 so a
    // silent skip becomes a failure.
    assert!(
        available || std::env::var_os("TUXMAID_REQUIRE_USER_MANAGER").is_none(),
        "TUXMAID_REQUIRE_USER_MANAGER is set but no systemd user manager is reachable"
    );
    available
}

fn start_transient(unit: &str) {
    let status = Command::new("/usr/bin/systemd-run")
        .args([
            "--user",
            "--quiet",
            "--unit",
            unit,
            "--",
            "/bin/sleep",
            "300",
        ])
        .status()
        .expect("systemd-run");
    assert!(status.success());
    let deadline = Instant::now() + Duration::from_secs(10);
    while unit_details(Scope::User, unit)
        .map(|d| d.active_state)
        .as_deref()
        != Ok("active")
    {
        assert!(Instant::now() < deadline, "transient unit did not start");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn cleanup(unit: &str) {
    let _ = Command::new("/usr/bin/systemctl")
        .args(["--user", "stop", unit])
        .status();
    let _ = Command::new("/usr/bin/systemctl")
        .args(["--user", "reset-failed", unit])
        .status();
}

#[test]
fn a_reviewed_stop_of_a_user_unit_executes_once_and_is_audited() {
    const TEST_NAME: &str = "a_reviewed_stop_of_a_user_unit_executes_once_and_is_audited";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    if !user_manager_available() {
        eprintln!("no systemd user manager reachable; skipping");
        return;
    }
    // The audit record this operation writes must land in the disposable home, never the real one.
    assert!(tuxmaid_core::reporting::AuditLogger::default()
        .log_file
        .starts_with(isolated_home::home()));
    let unit = format!("tuxmaid-svc-{}.service", std::process::id());
    start_transient(&unit);

    let service = OperationService::default();
    let staged = service
        .stage_service(Scope::User, &unit, UnitAction::Stop)
        .expect("stage stop");
    assert_eq!(staged.scope(), "services");
    assert!(
        !staged.plan().requires_extra_opt_in,
        "an ordinary user unit needs no opt-in"
    );
    let replay = staged.clone();
    let report = service.execute(staged, false).expect("execute stop");
    assert_eq!(report.failed, 0, "{:?}", report.details);
    assert!(report.details.iter().any(|d| d.contains("stop")));

    // The token is single-use: the same review cannot run twice.
    assert!(service.execute(replay, false).is_err());

    let history = service.audit_history(20);
    assert!(
        history
            .iter()
            .any(|r| r.label.as_deref().unwrap_or("").contains(&unit)
                || r.details
                    .as_ref()
                    .is_some_and(|d| d.iter().any(|l| l.contains(&unit)))),
        "the operation must be audited"
    );
    cleanup(&unit);
}

#[test]
fn a_unit_that_changed_since_review_is_not_touched() {
    const TEST_NAME: &str = "a_unit_that_changed_since_review_is_not_touched";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    if !user_manager_available() {
        eprintln!("no systemd user manager reachable; skipping");
        return;
    }
    let unit = format!("tuxmaid-chg-{}.service", std::process::id());
    start_transient(&unit);
    let service = OperationService::default();
    let staged = service
        .stage_service(Scope::User, &unit, UnitAction::Restart)
        .expect("stage restart");
    // The unit stops behind the review's back.
    cleanup(&unit);
    let error = service
        .execute(staged, false)
        .expect_err("stale review must fail");
    assert!(
        error.contains("changed since review")
            || error.contains("not loaded")
            || error.contains("not-found"),
        "{error}"
    );
}

#[test]
fn essential_and_non_service_units_are_refused_before_a_plan_exists() {
    let service = OperationService::default();
    for (scope, unit, action) in [
        (Scope::System, "dbus.service", UnitAction::Stop),
        (Scope::System, "systemd-logind.service", UnitAction::Restart),
        (Scope::User, "pipewire.service", UnitAction::Stop),
        (Scope::System, "multi-user.target", UnitAction::Stop),
    ] {
        assert!(
            service.stage_service(scope, unit, action).is_err(),
            "{unit} {action:?} must be refused"
        );
    }
}
