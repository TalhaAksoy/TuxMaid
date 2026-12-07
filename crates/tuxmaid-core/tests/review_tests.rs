use std::path::PathBuf;
use tuxmaid_core::memory::ProcessInfo;
use tuxmaid_core::models::{ActionType, CleanupAction, CleanupCategory, CleanupItem, RiskLevel};
use tuxmaid_core::purge::ProjectArtifact;
use tuxmaid_core::review::{
    analyzer_trash_plan, cleanup_plan, process_plan, purge_plan, AuthorizationError,
    AuthorizationManager, TrashPlanEntry, OPT_IN_FORCE_KILL, OPT_IN_USER_FILES_TO_TRASH,
};

fn make_test_item(id: &str, bytes: u64) -> CleanupItem {
    CleanupItem {
        id: id.into(),
        category: CleanupCategory::UserCaches,
        label: format!("Test {id}"),
        path: Some(PathBuf::from(format!("/tmp/{id}"))),
        estimated_bytes: bytes,
        risk: RiskLevel::Safe,
        reason: "Test cache".into(),
        action: CleanupAction {
            kind: ActionType::RemovePath,
            executable: None,
            arguments: vec![],
            dry_run_arguments: None,
            fallback_manager: None,
        },
        requires_app_closed: None,
        reviewed_identity: None,
        reviewed_tree: None,
    }
}

#[test]
fn test_review_plan_fingerprint_deterministic() {
    let item1 = make_test_item("cache1", 1024);
    let plan1 = cleanup_plan("Test Plan", std::slice::from_ref(&item1));
    let plan2 = cleanup_plan("Test Plan", std::slice::from_ref(&item1));

    assert_eq!(plan1.fingerprint(), plan2.fingerprint());
}

#[test]
fn test_review_plan_fingerprint_changes_on_tampering() {
    let item1 = make_test_item("cache1", 1024);
    let item2 = make_test_item("cache1", 2048);

    let plan1 = cleanup_plan("Test Plan", &[item1]);
    let plan2 = cleanup_plan("Test Plan", &[item2]);

    assert_ne!(plan1.fingerprint(), plan2.fingerprint());
}

#[test]
fn test_authorization_token_lifecycle_single_use() {
    let auth = AuthorizationManager::new();
    let item = make_test_item("cache1", 1024);
    let plan = cleanup_plan("Test", &[item]);

    let token = auth.issue_token("clean", &plan);
    assert!(!token.is_empty());

    // 1. First consumption succeeds
    let res = auth.validate_and_consume("clean", &token, &plan, false);
    assert!(res.is_ok(), "First consumption should succeed");

    // 2. Second consumption fails with TokenAlreadyConsumed (single-use!)
    let res_second = auth.validate_and_consume("clean", &token, &plan, false);
    assert_eq!(res_second, Err(AuthorizationError::TokenAlreadyConsumed));
}

#[test]
fn test_authorization_generation_bump_invalidates_tokens() {
    let auth = AuthorizationManager::new();
    let item = make_test_item("cache1", 1024);
    let plan = cleanup_plan("Test", &[item]);
    let token = auth.issue_token("clean", &plan);

    // Whitelist or config change occurs -> generation bumped
    auth.bump_generation("clean");

    // Token must be rejected as stale generation
    let res = auth.validate_and_consume("clean", &token, &plan, false);
    assert_eq!(
        res,
        Err(AuthorizationError::StaleGeneration {
            token_gen: 0,
            current_gen: 1
        })
    );
}

#[test]
fn test_authorization_fingerprint_mismatch_rejected() {
    let auth = AuthorizationManager::new();
    let item1 = make_test_item("cache1", 1024);
    let item2 = make_test_item("cache2", 1024);

    let plan1 = cleanup_plan("Test 1", &[item1]);
    let plan2 = cleanup_plan("Test 2", &[item2]);

    let token = auth.issue_token("clean", &plan1);

    // Attempting to authorize plan2 with token issued for plan1 must fail
    let res = auth.validate_and_consume("clean", &token, &plan2, false);
    assert_eq!(res, Err(AuthorizationError::FingerprintMismatch));
}

fn process(name: &str) -> ProcessInfo {
    ProcessInfo {
        pid: 1234,
        ppid: 1,
        name: name.into(),
        executable: "/usr/bin/node".into(),
        application: None,
        rss_bytes: 150_000_000,
        cpu_percent: 12.5,
        category: "developer".into(),
        is_protected: false,
        growth_bytes_per_sec: 0.0,
        start_time: 1700000000,
        uid: Some(1000),
        bundle_path: None,
        command_line: "node server.js".into(),
        state: 'S',
        threads: 11,
        growth_bytes: None,
        growing: false,
        history_ready: false,
        growth_window_seconds: 600,
        growth_elapsed_seconds: 0,
        growth_remaining_seconds: 600,
        memory_history: Vec::new(),
        cpu_history: Vec::new(),
    }
}

/// Issue a token, refuse it without the opt-in, then accept a fresh token with the opt-in.
fn assert_extra_opt_in_required(
    auth: &AuthorizationManager,
    scope: &str,
    plan: &tuxmaid_core::review::ReviewPlan,
) {
    assert!(plan.requires_extra_opt_in);

    let token = auth.issue_token(scope, plan);

    // Without extra opt-in: rejected
    let res_no_opt_in = auth.validate_and_consume(scope, &token, plan, false);
    assert_eq!(res_no_opt_in, Err(AuthorizationError::ExtraOptInRequired));

    // Token was consumed in validation attempt, issue a new one
    let token2 = auth.issue_token(scope, plan);
    // With extra opt-in: accepted
    let res_opt_in = auth.validate_and_consume(scope, &token2, plan, true);
    assert!(res_opt_in.is_ok());
}

#[test]
fn test_authorization_extra_opt_in_required() {
    let auth = AuthorizationManager::new();

    // Moving the user's own files to the Trash needs the user-file opt-in.
    let entries = vec![TrashPlanEntry {
        path: PathBuf::from("/home/test/Documents/old-export.zip"),
        bytes: 50_000,
    }];
    let plan = analyzer_trash_plan(&entries, 50_000);
    assert_eq!(plan.opt_in_label, OPT_IN_USER_FILES_TO_TRASH);
    assert_extra_opt_in_required(&auth, "analyzer", &plan);

    // SIGKILL needs its own opt-in; a graceful SIGTERM does not.
    let forced = process_plan(&process("node"), true);
    assert_eq!(forced.opt_in_label, OPT_IN_FORCE_KILL);
    assert_extra_opt_in_required(&auth, "memory", &forced);
    assert!(!process_plan(&process("node"), false).requires_extra_opt_in);
}

#[test]
fn test_purge_plan_and_token() {
    let auth = AuthorizationManager::new();
    let artifacts = vec![ProjectArtifact {
        path: "/home/test/dev/project/target".into(),
        project_name: "project".into(),
        project_path: "/home/test/dev/project".into(),
        artifact_type: "Rust Target".into(),
        name: "target".into(),
        bytes: 500_000,
    }];
    let plan = purge_plan(&artifacts);
    let token = auth.issue_token("purge", &plan);

    let res = auth.validate_and_consume("purge", &token, &plan, false);
    assert!(res.is_ok());
}

#[test]
fn whitelist_change_invalidates_every_operation_scope() {
    let auth = AuthorizationManager::new();
    let artifact = ProjectArtifact {
        name: "node_modules".into(),
        path: "/home/test/project/node_modules".into(),
        project_path: "/home/test/project".into(),
        project_name: "project".into(),
        bytes: 1024,
        artifact_type: "dependencies".into(),
    };
    let plan = purge_plan(&[artifact]);
    let token = auth.issue_token("purge", &plan);

    auth.bump_all_generations();

    assert!(matches!(
        auth.validate_and_consume("purge", &token, &plan, false),
        Err(AuthorizationError::StaleGeneration { .. })
    ));
}

#[test]
fn test_process_plan_and_token() {
    let auth = AuthorizationManager::new();
    let proc = process("node");

    let plan = process_plan(&proc, false);
    // The review binds the PID to its start time, so a recycled PID is a different item.
    assert_eq!(plan.items[0].key, "1234:1700000000");
    let token = auth.issue_token("memory", &plan);

    let res = auth.validate_and_consume("memory", &token, &plan, false);
    assert!(res.is_ok());
}

#[test]
fn a_startup_review_shows_the_command_it_runs_at_login() {
    let change = tuxmaid_core::startup::StartupChange::Add {
        name: "Sync".into(),
        exec: "/usr/bin/syncthing serve --no-browser".into(),
    };
    let plan = tuxmaid_core::review::startup_plan(
        &change,
        std::path::Path::new("/home/u/.config/autostart/sync.desktop"),
        "Sync",
        Some("/usr/bin/syncthing serve --no-browser"),
    );
    assert!(
        plan.items[0]
            .reason
            .contains("Exec=/usr/bin/syncthing serve --no-browser"),
        "{}",
        plan.items[0].reason
    );
}
