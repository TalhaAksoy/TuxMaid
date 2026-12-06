//! System-scope service operations through the real system bus and real polkit.
//!
//! These tests change a system service, so they run only inside the disposable container that
//! `scripts/test-system-services.sh` boots with systemd as PID 1 and polkit installed. There the
//! script installs `tuxmaid-fixture.service` (a `sleep infinity` service that exists only in that
//! container) and runs this binary as an unprivileged user once per polkit phase:
//!
//! - `no-agent`: no rule and no authentication agent; systemd must refuse and nothing changes;
//! - `deny`: a polkit rule refuses the user; nothing changes;
//! - `allow`: a polkit rule allows `manage-units` and `manage-unit-files` for the fixture unit
//!   only; stop, start, disable and enable must take effect and be audited.
//!
//! Each test refuses to run outside such a container, so `--ignored` on a workstation fails
//! instead of touching a real service.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use tuxmaid_core::operations::OperationService;
use tuxmaid_linux::systemd::{unit_details, Scope, UnitAction};

const FIXTURE: &str = "tuxmaid-fixture.service";

/// The polkit phase the container is in. Panics outside the disposable container.
fn phase() -> String {
    assert!(
        std::path::Path::new("/.dockerenv").exists()
            || std::path::Path::new("/run/.containerenv").exists()
            // Written only by scripts/vm/run-test-vm.sh when it provisions the disposable VM.
            || std::path::Path::new("/etc/tuxmaid-disposable-test-vm").exists(),
        "system service tests run only inside the disposable test VM or container"
    );
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "the tests run as an ordinary user"
    );
    std::env::var("TUXMAID_POLKIT_PHASE").expect("run through scripts/test-system-services.sh")
}

fn state() -> (String, String) {
    let details = unit_details(Scope::System, FIXTURE).expect("fixture unit");
    (details.active_state, details.unit_file_state)
}

fn audited(status: &str) -> bool {
    tuxmaid_core::reporting::AuditLogger::default()
        .read_history(100)
        .iter()
        .any(|record| record.status == status)
}

#[test]
#[ignore = "changes a system service; run scripts/test-system-services.sh"]
fn a_system_service_change_follows_the_polkit_decision() {
    const TEST_NAME: &str = "a_system_service_change_follows_the_polkit_decision";
    let phase = phase();
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    // The audit log is written below the disposable fixture home, never the container user's.
    let home = isolated_home::home();
    assert!(tuxmaid_core::reporting::AuditLogger::default()
        .log_file
        .starts_with(&home));
    let service = OperationService::default();
    assert_eq!(
        state(),
        ("active".into(), "enabled".into()),
        "fixture starts active and enabled"
    );

    match phase.as_str() {
        "no-agent" | "deny" => {
            let staged = service
                .stage_service(Scope::System, FIXTURE, UnitAction::Stop)
                .expect("staging needs no authorization");
            let outcome = service.execute(staged, false);
            let failed = match &outcome {
                Ok(report) => report.failed > 0,
                Err(_) => true,
            };
            assert!(failed, "{phase}: polkit must refuse: {outcome:?}");
            assert_eq!(
                state(),
                ("active".into(), "enabled".into()),
                "nothing changed"
            );
            assert!(
                audited("completed_with_errors"),
                "the refusal is audited as an operation with errors"
            );
        }
        "allow" => {
            for (action, expected) in [
                (UnitAction::Stop, ("inactive", "enabled")),
                (UnitAction::Start, ("active", "enabled")),
                (UnitAction::Disable, ("active", "disabled")),
                (UnitAction::Enable, ("active", "enabled")),
            ] {
                let staged = service
                    .stage_service(Scope::System, FIXTURE, action)
                    .unwrap_or_else(|e| panic!("stage {action:?}: {e}"));
                let report = service
                    .execute(staged, false)
                    .unwrap_or_else(|e| panic!("{action:?}: {e}"));
                assert_eq!(report.failed, 0, "{action:?}: {:?}", report.details);
                let wanted = (expected.0.to_string(), expected.1.to_string());
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while state() != wanted && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                assert_eq!(state(), wanted, "after {action:?}");
            }
            assert!(audited("completed"), "each change is audited as completed");
        }
        "no-reload" => {
            // Unit files may change but the daemon reload is denied: the change happened, so it
            // must be reported as done (with the reload failure), never as a failure.
            let staged = service
                .stage_service(Scope::System, FIXTURE, UnitAction::Disable)
                .expect("stage disable");
            let report = service.execute(staged, false).expect("disable applied");
            assert_eq!(report.failed, 0, "{:?}", report.details);
            assert_eq!(state().1, "disabled", "the unit files did change");
            // Whether systemd honours the reload denial depends on its version; say which branch
            // ran instead of pretending the failure path was exercised.
            let reload_failed = report.details.iter().any(|d| d.contains("reload failed"));
            println!("RELOAD_DENIAL_HONOURED={reload_failed}");
        }
        other => panic!("unknown phase {other}"),
    }
}

#[test]
#[ignore = "needs the disposable systemd container; run scripts/test-system-services.sh"]
fn protected_and_terminating_units_are_refused_before_polkit_is_asked() {
    phase();
    let service = OperationService::default();
    for (unit, action) in [
        ("dbus.service", UnitAction::Stop),
        ("dbus-org.freedesktop.login1.service", UnitAction::Stop),
        ("systemd-reboot.service", UnitAction::Start),
        ("systemd-poweroff.service", UnitAction::Start),
        ("emergency.service", UnitAction::Start),
    ] {
        let error = match service.stage_service(Scope::System, unit, action) {
            Ok(_) => panic!("{unit} {action:?} must be refused before a review exists"),
            Err(error) => error,
        };
        assert!(!error.is_empty());
    }
}
