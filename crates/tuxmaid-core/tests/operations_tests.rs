//! Operation staging and execution regressions.
//!
//! The reviewed cleanup case writes a fixture below `HOME`, so it re-executes itself in a child
//! process with a disposable `HOME`. The parent process never changes its environment, which keeps
//! the inherited home untouched and avoids races with the other tests in this binary.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::config::Config;
use tuxmaid_core::duplicates::DuplicateGroup;
use tuxmaid_core::memory::ProcessInfo;
use tuxmaid_core::models::{CleanupAction, CleanupCategory, CleanupItem, RiskLevel};
use tuxmaid_core::operations::{OperationService, TrashSource};
use tuxmaid_core::reporting::AuditLogger;
use tuxmaid_core::safety::PathSafety;

fn process(is_protected: bool) -> ProcessInfo {
    ProcessInfo {
        pid: 4242,
        ppid: 1,
        name: "Example".into(),
        executable: "/usr/bin/example".into(),
        application: Some("Example".into()),
        rss_bytes: 64 * 1024 * 1024,
        cpu_percent: 2.0,
        category: "applications".into(),
        is_protected,
        growth_bytes_per_sec: 0.0,
        start_time: 100,
        uid: Some(unsafe { libc::getuid() }),
        bundle_path: None,
        command_line: "/usr/bin/example --flag".into(),
        state: 'S',
        threads: 4,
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

#[test]
fn duplicate_cleanup_refuses_to_remove_every_copy() {
    let group = DuplicateGroup {
        hash: "abc".into(),
        size: 1024,
        files: vec![
            "/home/test/Documents/a.txt".into(),
            "/home/test/Downloads/a.txt".into(),
        ],
    };
    let result = OperationService::new().stage_duplicate_trash(
        &[group],
        vec![
            PathBuf::from("/home/test/Documents/a.txt"),
            PathBuf::from("/home/test/Downloads/a.txt"),
        ],
    );
    let error = result.expect_err("all copies of a duplicate group must never be selectable");
    assert!(error.contains("At least one copy"), "{error}");
}

#[test]
fn duplicate_cleanup_rejects_paths_outside_the_reviewed_groups() {
    let group = DuplicateGroup {
        hash: "abc".into(),
        size: 1024,
        files: vec![
            "/home/test/Documents/a.txt".into(),
            "/home/test/Downloads/a.txt".into(),
        ],
    };
    let result = OperationService::new().stage_duplicate_trash(
        &[group],
        vec![PathBuf::from("/home/test/Pictures/not-in-group.txt")],
    );
    let error = result.expect_err("a path outside every reviewed group must be refused");
    assert!(
        error.contains("not part of a reviewed duplicate group"),
        "{error}"
    );
}

#[test]
fn protected_process_cannot_be_staged_for_termination() {
    let result = OperationService::new().stage_process(process(true), false);
    assert!(result.is_err());
}

#[test]
fn arbitrary_home_directory_cannot_be_staged_as_browser_cache() {
    const TEST_NAME: &str = "arbitrary_home_directory_cannot_be_staged_as_browser_cache";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    let path = home.join("Documents");
    fs::create_dir_all(&path).expect("documents");
    fs::write(path.join("report.pdf"), b"report").expect("document");
    // A directory named like a cache leaf but outside every browser profile is refused too.
    let lookalike = home.join("Projects/app/Cache");
    fs::create_dir_all(&lookalike).expect("look-alike cache");
    for candidate in [path.clone(), lookalike] {
        let result = OperationService::new().stage_browser_caches(vec![candidate.clone()]);
        assert!(result.is_err(), "{} must be refused", candidate.display());
    }
    assert!(path.join("report.pdf").is_file());
}

#[test]
fn purge_rejects_a_non_artifact_path_before_review() {
    const TEST_NAME: &str = "purge_rejects_a_non_artifact_path_before_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let path = isolated_home::home().join("Documents");
    fs::create_dir_all(&path).expect("documents");
    let artifact = tuxmaid_core::purge::ProjectArtifact {
        name: "Documents".into(),
        path: path.to_string_lossy().to_string(),
        project_path: path.to_string_lossy().to_string(),
        project_name: "Documents".into(),
        bytes: 1,
        artifact_type: "build".into(),
    };
    assert!(OperationService::new().stage_purge(vec![artifact]).is_err());
}

#[test]
fn reviewed_cleanup_executes_once_and_audits_a_disposable_cache() {
    const TEST_NAME: &str = "reviewed_cleanup_executes_once_and_audits_a_disposable_cache";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let cache_root = home.join(".cache");
    fs::create_dir_all(&cache_root).expect("cache root");
    let fixture = tempfile::Builder::new()
        .prefix(".tuxmaid-operation-test-")
        .tempdir_in(&cache_root)
        .expect("cache fixture");
    let file = fixture.path().join("cache.bin");
    fs::write(&file, vec![0u8; 64 * 1024]).expect("cache file");

    let audit_root = tempfile::Builder::new()
        .prefix(".tuxmaid-audit-test-")
        .tempdir_in(&home)
        .expect("audit fixture");
    let config = Config {
        config_dir: audit_root.path().join("config"),
        whitelist_path: audit_root.path().join("config/whitelist"),
        settings_path: audit_root.path().join("config/settings.json"),
    };
    let log_dir = audit_root.path().join("logs");
    let logger = AuditLogger {
        log_file: log_dir.join("operations.jsonl"),
        log_dir,
    };
    let cleaner = Cleaner {
        config,
        safety: PathSafety::default(),
        logger,
        warnings: Default::default(),
    };
    let service = OperationService::with_cleaner(cleaner);
    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "Disposable cache",
        Some(fixture.path().to_path_buf()),
        64 * 1024,
        RiskLevel::Safe,
        "Integration fixture",
        CleanupAction::remove_path(),
    );

    let staged = service.stage_clean(vec![item]).expect("stage operation");
    let replay = staged.clone();
    let report = service.execute(staged, false).expect("execute operation");
    assert_eq!(report.failed, 0);
    assert!(!fixture.path().exists(), "reviewed cache must be removed");
    assert!(
        service.execute(replay, false).is_err(),
        "a consumed review token must not be replayable"
    );
    let history = service.audit_history(10);
    assert!(
        !history.is_empty(),
        "execution must produce an audit record"
    );
    // History counts the permanent deletion once, with the bytes it freed.
    let (operations, reclaimed) = tuxmaid_core::reporting::history_totals(&history);
    assert_eq!(operations, 1, "one reviewed cleanup is one operation");
    assert_eq!(reclaimed, report.reclaimed_bytes);
    assert!(reclaimed > 0, "a permanent deletion reclaims its bytes");
}

#[test]
fn trash_source_requires_matching_user_scope() {
    const TEST_NAME: &str = "trash_source_requires_matching_user_scope";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    let documents = home.join("Documents/not-a-download.txt");
    fs::create_dir_all(documents.parent().unwrap()).expect("documents");
    fs::write(&documents, b"document").expect("document");
    // The file exists, so only the Downloads scope check can refuse it.
    let error = OperationService::new()
        .stage_trash(TrashSource::Download, vec![documents.clone()])
        .expect_err("a Documents file is not a download");
    assert!(error.contains("outside Trash candidate roots"), "{error}");
    assert!(documents.is_file());
}

#[test]
fn cleanup_staging_refuses_a_non_utf8_trash_move() {
    let target = PathBuf::from(std::ffi::OsString::from_vec(
        b"/home/test/Downloads/\xff.deb".to_vec(),
    ));
    let item = CleanupItem::new(
        CleanupCategory::Installers,
        "old installer",
        Some(target),
        1024,
        RiskLevel::Moderate,
        "reversible Trash move",
        CleanupAction::move_to_trash(),
    );

    let error = OperationService::new()
        .stage_clean(vec![item])
        .expect_err("a non-UTF-8 Trash item must not reach a review plan");

    assert!(error.contains("UTF-8"), "{error}");
}

#[test]
fn trash_staging_refuses_a_non_utf8_target_before_authorization() {
    // Review and History both carry the path as a string, so a non-UTF-8 name cannot be restored
    // to its exact original path. Staging must refuse it rather than authorize a lossy move.
    let target = PathBuf::from(std::ffi::OsString::from_vec(
        b"/home/test/Documents/\xff.bin".to_vec(),
    ));

    let error = OperationService::new()
        .stage_trash(TrashSource::Analyzer, vec![target])
        .expect_err("a non-UTF-8 Trash target must not reach a review plan");

    assert!(error.contains("UTF-8"), "{error}");
}

#[test]
fn the_reviewed_trash_boundary_refuses_a_non_utf8_target_before_anything_moves() {
    // The GUI stages through `OperationService`, but `Cleaner::move_analyzer_item_to_trash` is the
    // core boundary a caller can reach directly. It must refuse the same target before it
    // authorizes or moves anything, because the audit record cannot carry the path back exactly.
    const TEST_NAME: &str =
        "the_reviewed_trash_boundary_refuses_a_non_utf8_target_before_anything_moves";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let documents = home.join("Documents");
    fs::create_dir_all(&documents).expect("documents fixture");
    // The data home exists, so a move that got past the UTF-8 rule could create the Trash.
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    // Linux file systems hold non-UTF-8 names, so the target really exists and would otherwise be
    // a valid analyzer candidate: only the UTF-8 rule can refuse it.
    let target = documents.join(std::ffi::OsString::from_vec(b"\xff-installer.deb".to_vec()));
    fs::write(&target, b"payload").expect("non-UTF-8 fixture");

    let error = Cleaner::default()
        .move_analyzer_item_to_trash(&target, Some(4096))
        .expect_err("a non-UTF-8 Trash target must be refused by the reviewed boundary");

    assert!(error.contains("UTF-8"), "{error}");
    assert_eq!(
        fs::read(&target).expect("the refused target stays"),
        b"payload",
        "a refused Trash move must not touch the target"
    );
    assert!(
        !home.join(".local/share/Trash").exists(),
        "a refused Trash move must not create a Trash destination"
    );
}

#[test]
fn analyzer_trash_execution_records_verified_removed_entries() {
    const TEST_NAME: &str = "analyzer_trash_execution_records_verified_removed_entries";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let docs = home.join("Documents");
    fs::create_dir_all(&docs).expect("documents");
    // Core creates the Trash itself but never invents the XDG data home.
    fs::create_dir_all(home.join(".local/share")).expect("data home");

    let target = docs.join("disposable-bundle.bin");
    fs::write(&target, vec![7u8; 32 * 1024]).expect("target file");
    let vanished = docs.join("vanished-after-stage.bin");
    fs::write(&vanished, vec![9u8; 8 * 1024]).expect("vanished file");

    let audit_root = tempfile::Builder::new()
        .prefix(".tuxmaid-op-removed-")
        .tempdir_in(&home)
        .expect("audit fixture");
    let config = Config {
        config_dir: audit_root.path().join("config"),
        whitelist_path: audit_root.path().join("config/whitelist"),
        settings_path: audit_root.path().join("config/settings.json"),
    };
    let log_dir = audit_root.path().join("logs");
    let logger = AuditLogger {
        log_file: log_dir.join("operations.jsonl"),
        log_dir,
    };
    let service = OperationService::with_cleaner(Cleaner {
        config,
        safety: PathSafety::default(),
        logger,
        warnings: Default::default(),
    });

    let staged = service
        .stage_trash(
            TrashSource::Analyzer,
            vec![target.clone(), vanished.clone()],
        )
        .expect("stage analyzer trash");
    // Remove one file after staging so execution sees 1 success and 1 failure.
    fs::remove_file(&vanished).expect("remove vanished before execute");

    let report = service.execute(staged, true).expect("execute report");
    assert_eq!(report.failed, 1);
    assert_eq!(report.removed_entries.len(), 1);
    assert_eq!(report.removed_entries[0].path, target);
    assert!(report.removed_entries[0].bytes > 0);
    assert!(report.removed_entries[0].moved_to_trash);
    assert!(!target.exists());
    let trash = home.join(".local/share/Trash");
    assert_eq!(
        fs::read(trash.join("files/disposable-bundle.bin")).expect("trashed file"),
        vec![7u8; 32 * 1024],
        "the item must be recoverable from the freedesktop Trash"
    );
    assert!(trash.join("info/disposable-bundle.bin.trashinfo").is_file());
}
