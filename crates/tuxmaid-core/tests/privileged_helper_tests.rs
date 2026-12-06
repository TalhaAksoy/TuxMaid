//! The whole privileged chain — review → single-use token → pkexec → polkit → `tuxmaid-helper` →
//! audit — against a real polkit, inside the disposable container that
//! `scripts/test-system-services.sh` boots. The helper and its policy are installed there at their
//! real paths; the container's own `/etc/hosts` is the file changed. Refuses to run elsewhere.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use tuxmaid_core::operations::OperationService;

const HOSTS: &str = "/etc/hosts";
const MARKER: &str = "tuxmaid-helper-test";

fn phase() -> String {
    assert!(
        std::path::Path::new("/.dockerenv").exists()
            || std::path::Path::new("/etc/tuxmaid-disposable-test-vm").exists(),
        "privileged helper tests run only inside the disposable test VM or container"
    );
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "the tests run as an ordinary user"
    );
    std::env::var("TUXMAID_POLKIT_PHASE").expect("run through scripts/test-system-services.sh")
}

#[test]
#[ignore = "changes /etc/hosts through pkexec; run scripts/test-system-services.sh"]
fn a_hosts_change_follows_the_polkit_decision_for_its_own_action() {
    const TEST_NAME: &str = "a_hosts_change_follows_the_polkit_decision_for_its_own_action";
    let phase = phase();
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    assert!(tuxmaid_core::reporting::AuditLogger::default()
        .log_file
        .starts_with(isolated_home::home()));
    let before = std::fs::read_to_string(HOSTS).unwrap();
    let line = format!("10.77.0.{}\t{MARKER}-{phase}", before.lines().count() % 250);
    let next = format!("{}{}\n", before, line);
    let service = OperationService::default();
    let staged = service
        .stage_hosts_change(next.clone())
        .expect("staging needs no authorization");
    assert_eq!(staged.plan().items.len(), 1);
    let outcome = service.execute(staged, false);
    let after = std::fs::read_to_string(HOSTS).unwrap();
    match phase.as_str() {
        // No rule (administrator authentication, no agent), a deny rule, and an allow rule for a
        // *different* action must all leave the file untouched.
        "no-agent" | "deny" | "allow" | "no-reload" | "cache-allow" => {
            assert!(outcome.is_err(), "{phase}: {outcome:?}");
            assert_eq!(after, before, "{phase}: nothing was written");
        }
        "hosts-allow" => {
            let report = outcome.expect("authorized");
            assert_eq!(report.failed, 0, "{:?}", report.details);
            assert_eq!(after, next, "exactly the reviewed content");
            let backup = report
                .details
                .iter()
                .find_map(|d| d.strip_prefix("previous version saved as "))
                .expect("a backup is reported");
            assert_eq!(std::fs::read_to_string(backup).unwrap(), before);
            let meta = std::fs::metadata(HOSTS).unwrap();
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            assert_eq!(meta.uid(), 0, "still owned by root");
            assert_eq!(meta.permissions().mode() & 0o777, 0o644);
        }
        other => panic!("unknown phase {other}"),
    }
}

#[test]
#[ignore = "needs the disposable container; run scripts/test-system-services.sh"]
fn the_helper_refuses_requests_that_do_not_come_through_pkexec() {
    phase();
    // Run directly (not through pkexec) the helper must refuse, whatever it is asked.
    let output = std::process::Command::new(tuxmaid_core::privileged::HELPER_PATH)
        .arg("hosts-write")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("helper installed");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("must be started by pkexec"));
}

#[test]
#[ignore = "cleans the container's pacman cache through pkexec; run scripts/test-system-services.sh"]
fn a_package_cache_clean_removes_exactly_the_reviewed_files() {
    use tuxmaid_core::packages::{cache_listing, CacheManager};
    const TEST_NAME: &str = "a_package_cache_clean_removes_exactly_the_reviewed_files";
    let phase = phase();
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let dir = std::path::Path::new(CacheManager::Pacman.cache_dir());
    let before = cache_listing(dir);
    let service = OperationService::default();
    let staged = service
        .stage_package_cache_clean(CacheManager::Pacman)
        .expect("staging reads the cache as the user");
    let reviewed: Vec<String> = staged
        .plan()
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect();
    // The setup downloaded nano (not installed) and installed which.
    assert!(
        reviewed.iter().any(|n| n.starts_with("nano-")),
        "{reviewed:?}"
    );
    assert!(
        !reviewed.iter().any(|n| n.starts_with("which-")),
        "{reviewed:?}"
    );
    let outcome = service.execute(staged, false);
    let after = cache_listing(dir);
    if phase == "cache-allow" {
        let report = outcome.expect("authorized");
        assert_eq!(report.failed, 0, "{:?}", report.details);
        let removed: Vec<String> = before
            .iter()
            .filter(|f| !after.contains(f))
            .map(|(n, _)| n.clone())
            .collect();
        let mut reviewed_files: Vec<String> = reviewed
            .into_iter()
            .filter(|n| n.contains(".pkg.tar"))
            .collect();
        reviewed_files.sort();
        assert_eq!(
            removed, reviewed_files,
            "exactly the reviewed files were removed"
        );
        assert!(
            after.iter().any(|(n, _)| n.starts_with("which-")),
            "installed versions stay"
        );
    } else {
        assert!(outcome.is_err(), "{phase}: {outcome:?}");
        assert_eq!(after, before, "{phase}: nothing was removed");
    }
}

#[test]
#[ignore = "uninstalls a package in the container through pkexec; run scripts/test-system-services.sh"]
fn package_removal_follows_polkit_and_never_cascades() {
    use tuxmaid_linux::packages::{installed, Manager};
    const TEST_NAME: &str = "package_removal_follows_polkit_and_never_cascades";
    let phase = phase();
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let service = OperationService::default();
    let is_installed = |name: &str| {
        installed(Manager::Pacman)
            .unwrap()
            .iter()
            .any(|p| p.name == name)
    };
    // Refused before any authorization: pacman itself says bash needs readline, and base is
    // essential.
    let error = match service.stage_package_removal(Manager::Pacman, &["readline".into()]) {
        Ok(_) => panic!("readline is needed by bash"),
        Err(error) => error,
    };
    assert!(error.contains("required by bash"), "{error}");
    let error = match service.stage_package_removal(Manager::Pacman, &["base".into()]) {
        Ok(_) => panic!("base is essential"),
        Err(error) => error,
    };
    assert!(error.contains("never removed"), "{error}");

    let staged = service
        .stage_package_removal(Manager::Pacman, &["which".into()])
        .expect("which can be removed on its own");
    assert!(staged.plan().requires_extra_opt_in);
    let packages_before = installed(Manager::Pacman).unwrap().len();
    let outcome = service.execute(staged, true);
    if phase == "remove-allow" {
        let report = outcome.expect("authorized");
        assert_eq!(report.failed, 0, "{:?}", report.details);
        assert!(!is_installed("which"));
        assert!(is_installed("bash") && is_installed("readline"));
        assert_eq!(
            installed(Manager::Pacman).unwrap().len(),
            packages_before - 1,
            "exactly one package was removed"
        );
    } else {
        assert!(outcome.is_err(), "{phase}: {outcome:?}");
        assert!(is_installed("which"), "{phase}: nothing was removed");
    }
}

#[test]
#[ignore = "runs journald's vacuum in the container through pkexec; run scripts/test-system-services.sh"]
fn the_journal_vacuum_verb_follows_its_own_polkit_action() {
    use tuxmaid_core::privileged::{run_helper, Request};
    let phase = phase();
    // The container's journal is far below the 64 MiB floor, so journald removes nothing; this
    // proves the authorization chain and the command, not that files are removed.
    let outcome = run_helper(&Request::JournalVacuum {
        max_bytes: tuxmaid_core::review::MIN_JOURNAL_BYTES,
    });
    if phase == "journal-allow" {
        let response = outcome.expect("authorized");
        assert!(response.ok, "{response:?}");
        assert!(response.message.contains("Vacuuming done"), "{response:?}");
    } else {
        let refused = match outcome {
            Ok(response) => !response.ok,
            Err(_) => true,
        };
        assert!(
            refused,
            "{phase}: journal-vacuum must not run without its own action"
        );
    }
    // Below the floor the helper refuses whatever polkit says.
    let below = run_helper(&Request::JournalVacuum { max_bytes: 1024 });
    assert!(match below {
        Ok(response) => !response.ok,
        Err(_) => true,
    });
}

#[test]
#[ignore = "calls the snapshot verbs through pkexec; run scripts/test-system-services.sh"]
fn the_snapshot_verbs_follow_their_own_polkit_actions() {
    use tuxmaid_core::privileged::{run_helper, Request};
    let phase = phase();
    let refused = |outcome: Result<tuxmaid_core::privileged::Response, String>| match outcome {
        Ok(response) => !response.ok,
        Err(_) => true,
    };
    let list = run_helper(&Request::SnapshotsList {});
    if phase == "snapshots-allow" {
        let response = list.expect("authorized");
        assert!(response.ok, "{response:?}");
        assert!(
            response.payload.is_some(),
            "the listing carries the inventory"
        );
    } else {
        assert!(
            refused(list),
            "{phase}: snapshots-list needs its own action"
        );
    }
    // Allowing the listing unlocks neither creation nor deletion.
    let create = run_helper(&Request::SnapshotCreate {
        config: "root".into(),
        description: "tuxmaid polkit test".into(),
    });
    assert!(
        refused(create),
        "{phase}: snapshot-create needs its own action"
    );
    let delete = run_helper(&Request::SnapshotDelete {
        config: "root".into(),
        number: 1,
        date: String::new(),
        description: String::new(),
    });
    assert!(
        refused(delete),
        "{phase}: snapshot-delete needs its own action"
    );
}

#[test]
#[ignore = "inspects the helper installed in the disposable VM; run scripts/test-system-services.sh"]
fn the_helper_is_trusted_only_when_root_owned_and_installed() {
    use tuxmaid_core::privileged::{helper_status, run_helper, Request};
    let phase = phase();
    if phase == "helper-user-owned" {
        let error = helper_status().expect_err("a helper the user owns is never trusted");
        assert!(error.contains("not owned by root"), "{error}");
        let refused = run_helper(&Request::SnapshotsList {}).expect_err("refused before pkexec");
        assert!(refused.contains("not owned by root"), "{refused}");
        assert!(tuxmaid_core::operations::OperationService::default()
            .stage_journal_vacuum(tuxmaid_core::review::MIN_JOURNAL_BYTES)
            .is_err());
    } else {
        helper_status().expect("the packaged layout is trusted");
    }
}
