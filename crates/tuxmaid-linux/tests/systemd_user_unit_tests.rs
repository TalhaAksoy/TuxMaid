//! Real systemd calls against a disposable transient **user** unit. Nothing system-wide is touched
//! and no authorization is needed. Skips (with a message) where no user manager is reachable,
//! such as CI containers.

use std::process::Command;
use std::time::{Duration, Instant};
use tuxmaid_linux::systemd::{apply, list_units, unit_details, Scope, UnitAction};

/// These tests drive a real systemd user manager. They are `#[ignore]`d so a run without one
/// reports them as ignored instead of silently passing; run them with `--ignored` on a machine
/// that has a user session. Inside, a missing manager is a failure, never a skip.
fn require_user_manager() {
    assert!(
        tuxmaid_linux::systemd::available()
            && tuxmaid_linux::systemd::list_units(Scope::User).is_ok(),
        "a systemd user manager is required for this test"
    );
}

fn wait_for_state(unit: &str, wanted: &[&str]) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = unit_details(Scope::User, unit)
            .map(|d| d.active_state)
            .unwrap_or_else(|e| format!("error: {e}"));
        if wanted.contains(&state.as_str()) || Instant::now() > deadline {
            return state;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs a systemd user manager; run with --ignored in a user session"]
fn a_transient_user_unit_restarts_and_stops_through_dbus() {
    require_user_manager();
    let unit = format!("tuxmaid-it-{}.service", std::process::id());
    let created = Command::new("/usr/bin/systemd-run")
        .args([
            "--user",
            "--quiet",
            "--unit",
            &unit,
            "--",
            "/bin/sleep",
            "300",
        ])
        .status()
        .expect("systemd-run");
    assert!(created.success(), "transient unit must start");
    assert_eq!(wait_for_state(&unit, &["active"]), "active");

    let listed = list_units(Scope::User).expect("list user units");
    assert!(
        listed.iter().any(|u| u.name == unit),
        "the new unit is listed"
    );

    apply(Scope::User, &unit, UnitAction::Restart).expect("restart through D-Bus");
    assert_eq!(wait_for_state(&unit, &["active"]), "active");

    apply(Scope::User, &unit, UnitAction::Stop).expect("stop through D-Bus");
    let state = wait_for_state(&unit, &["inactive", "failed"]);
    assert!(
        state == "inactive" || state == "failed" || state.starts_with("error"),
        "stopped transient unit is inactive or already collected, got {state}"
    );
    // Clean up a failed transient unit, if systemd kept it.
    let _ = Command::new("/usr/bin/systemctl")
        .args(["--user", "reset-failed", &unit])
        .status();
}

#[test]
fn a_target_is_refused_before_systemd_is_asked() {
    let error = apply(Scope::User, "default.target", UnitAction::Stop).unwrap_err();
    assert!(error.contains("refusing"), "{error}");
}
