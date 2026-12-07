//! S6: a permanent recursive deletion removes only what the review saw.
//!
//! Every entry below a reviewed folder is recorded when the operation is staged. An entry added
//! after that, a reviewed entry replaced by another object, or a new name for a reviewed object is
//! kept, and the folder holding it is kept with it. Each test writes a disposable fixture below a
//! disposable `HOME` in a child process (see `support/isolated_home.rs`).

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};
use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::config::Config;
use tuxmaid_core::models::{ActionType, CleanupAction, CleanupCategory, CleanupItem, RiskLevel};
use tuxmaid_core::operations::{OperationReport, OperationService, StagedOperation};
use tuxmaid_core::reporting::AuditLogger;
use tuxmaid_core::safety::PathSafety;

struct Fixture {
    service: OperationService,
    root: PathBuf,
    action: CleanupAction,
    category: CleanupCategory,
    _audit: tempfile::TempDir,
    _cache: Option<tempfile::TempDir>,
}

/// A reviewed folder in the isolated home and a service whose audit log lives there too. Removing
/// a whole folder uses a disposable folder below `~/.cache` (a user cache item); emptying a folder
/// uses `~/.cache/thumbnails` (the thumbnail item), the folders their scans offer.
fn fixture(action: CleanupAction) -> Fixture {
    let home = isolated_home::home();
    let cache_root = home.join(".cache");
    fs::create_dir_all(&cache_root).expect("cache root");
    let (root, category, cache) = if action.kind == ActionType::RemoveChildren {
        let thumbnails = cache_root.join("thumbnails");
        fs::create_dir_all(&thumbnails).expect("thumbnails");
        (thumbnails, CleanupCategory::Thumbnails, None)
    } else {
        let cache = tempfile::Builder::new()
            .prefix(".tuxmaid-tree-test-")
            .tempdir_in(&cache_root)
            .expect("cache fixture");
        (
            cache.path().to_path_buf(),
            CleanupCategory::UserCaches,
            Some(cache),
        )
    };
    let audit = tempfile::Builder::new()
        .prefix(".tuxmaid-audit-test-")
        .tempdir_in(&home)
        .expect("audit fixture");
    let config = Config {
        config_dir: audit.path().join("config"),
        whitelist_path: audit.path().join("config/whitelist"),
        settings_path: audit.path().join("config/settings.json"),
    };
    let log_dir = audit.path().join("logs");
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
    Fixture {
        service: OperationService::with_cleaner(cleaner),
        root,
        action,
        category,
        _audit: audit,
        _cache: cache,
    }
}

fn write(path: &Path, bytes: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent");
    }
    fs::write(path, vec![7u8; bytes]).expect("write fixture file");
}

/// A reviewed tree: two files at the top, a nested folder two levels deep.
fn populate(root: &Path) {
    write(&root.join("a.bin"), 4096);
    write(&root.join("b.bin"), 4096);
    write(&root.join("nested/c.bin"), 4096);
    write(&root.join("nested/deeper/d.bin"), 4096);
}

fn stage(fixture: &Fixture) -> StagedOperation {
    let item = CleanupItem::new(
        fixture.category.clone(),
        "Disposable cache",
        Some(fixture.root.clone()),
        16 * 1024,
        RiskLevel::Safe,
        "Integration fixture",
        fixture.action.clone(),
    );
    fixture.service.stage_clean(vec![item]).expect("stage")
}

fn execute(fixture: &Fixture, staged: StagedOperation) -> OperationReport {
    fixture.service.execute(staged, false).expect("execute")
}

fn reviewed_files_gone(root: &Path) {
    for name in ["a.bin", "b.bin", "nested/c.bin", "nested/deeper/d.bin"] {
        assert!(!root.join(name).exists(), "reviewed {name} must be removed");
    }
}

fn mentions_kept(report: &OperationReport) -> bool {
    report.kept_unreviewed > 0
}

#[test]
fn a_file_added_to_a_removed_folder_after_review_is_kept() {
    const TEST_NAME: &str = "a_file_added_to_a_removed_folder_after_review_is_kept";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_path());
    populate(&fixture.root);
    let staged = stage(&fixture);
    write(&fixture.root.join("new.bin"), 1024);
    write(&fixture.root.join("nested/deeper/new.bin"), 1024);
    let report = execute(&fixture, staged);

    assert!(
        fixture.root.join("new.bin").exists(),
        "new top-level file kept"
    );
    assert!(
        fixture.root.join("nested/deeper/new.bin").exists(),
        "new nested file kept"
    );
    reviewed_files_gone(&fixture.root);
    assert!(
        mentions_kept(&report),
        "the report must say entries were kept"
    );
    assert_eq!(
        report.failed, 0,
        "keeping unreviewed entries is not a failure"
    );
}

#[test]
fn a_file_added_to_an_emptied_folder_after_review_is_kept() {
    const TEST_NAME: &str = "a_file_added_to_an_emptied_folder_after_review_is_kept";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_children());
    populate(&fixture.root);
    let staged = stage(&fixture);
    write(&fixture.root.join("new.bin"), 1024);
    write(&fixture.root.join("fresh/inner/e.bin"), 1024);
    write(&fixture.root.join("nested/new.bin"), 1024);
    let report = execute(&fixture, staged);

    assert!(fixture.root.join("new.bin").exists());
    assert!(fixture.root.join("fresh/inner/e.bin").exists());
    assert!(fixture.root.join("nested/new.bin").exists());
    reviewed_files_gone(&fixture.root);
    assert!(
        !fixture.root.join("nested/deeper").exists(),
        "a reviewed folder left empty is removed"
    );
    assert!(mentions_kept(&report));
    assert_eq!(report.failed, 0);
}

#[test]
fn a_reviewed_file_replaced_after_review_is_kept() {
    const TEST_NAME: &str = "a_reviewed_file_replaced_after_review_is_kept";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_children());
    populate(&fixture.root);
    let staged = stage(&fixture);
    // The usual way a program replaces a file: write a new one and rename it over the old name.
    let staging = fixture.root.join("nested/.replacement");
    fs::write(&staging, b"replacement").expect("replacement");
    fs::rename(&staging, fixture.root.join("nested/c.bin")).expect("rename over");
    let report = execute(&fixture, staged);

    assert_eq!(
        fs::read(fixture.root.join("nested/c.bin")).expect("replacement kept"),
        b"replacement"
    );
    assert!(!fixture.root.join("a.bin").exists());
    assert!(!fixture.root.join("nested/deeper/d.bin").exists());
    assert!(mentions_kept(&report));
}

#[test]
fn a_reviewed_folder_replaced_after_review_is_kept_whole() {
    const TEST_NAME: &str = "a_reviewed_folder_replaced_after_review_is_kept_whole";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_children());
    populate(&fixture.root);
    let staged = stage(&fixture);
    fs::rename(fixture.root.join("nested"), fixture.root.join("old-nested")).expect("move away");
    write(&fixture.root.join("nested/other.bin"), 512);
    let report = execute(&fixture, staged);

    assert!(
        fixture.root.join("nested/other.bin").exists(),
        "a new folder under a reviewed name is not entered"
    );
    assert!(!fixture.root.join("a.bin").exists());
    assert!(mentions_kept(&report));
}

#[test]
fn a_new_name_for_a_reviewed_file_is_kept() {
    const TEST_NAME: &str = "a_new_name_for_a_reviewed_file_is_kept";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_children());
    populate(&fixture.root);
    let staged = stage(&fixture);
    fs::hard_link(fixture.root.join("a.bin"), fixture.root.join("link.bin")).expect("hard link");
    symlink("a.bin", fixture.root.join("sym.bin")).expect("symlink");
    let report = execute(&fixture, staged);

    let link = fs::symlink_metadata(fixture.root.join("link.bin")).expect("hard link kept");
    assert_eq!(link.nlink(), 1, "only the reviewed name was removed");
    assert!(
        fs::symlink_metadata(fixture.root.join("sym.bin")).is_ok(),
        "symlink kept"
    );
    assert!(!fixture.root.join("a.bin").exists());
    assert!(mentions_kept(&report));
}

#[test]
fn reviewed_links_are_removed_as_links_and_their_targets_survive() {
    const TEST_NAME: &str = "reviewed_links_are_removed_as_links_and_their_targets_survive";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_children());
    populate(&fixture.root);
    let outside = isolated_home::home().join("outside.txt");
    fs::write(&outside, b"keep me").expect("outside file");
    symlink(&outside, fixture.root.join("to-outside")).expect("symlink");
    fs::hard_link(&outside, fixture.root.join("hard-outside")).expect("hard link");
    let staged = stage(&fixture);
    let report = execute(&fixture, staged);

    assert_eq!(fs::read(&outside).expect("target survives"), b"keep me");
    assert!(fs::symlink_metadata(fixture.root.join("to-outside")).is_err());
    assert!(fs::symlink_metadata(fixture.root.join("hard-outside")).is_err());
    assert_eq!(report.failed, 0);
    assert_eq!(report.kept_unreviewed, 0);
}

#[test]
fn an_unchanged_tree_is_removed_whole() {
    const TEST_NAME: &str = "an_unchanged_tree_is_removed_whole";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = fixture(CleanupAction::remove_path());
    populate(&fixture.root);
    let staged = stage(&fixture);
    let report = execute(&fixture, staged);
    assert!(!fixture.root.exists());
    assert_eq!(report.failed, 0);
    assert_eq!(report.kept_unreviewed, 0);
}

/// A reviewed tree of `folders` folders holding `per_folder` files each, every file holding
/// `reviewed`.
fn populate_wide(root: &Path, folders: usize, per_folder: usize) {
    for folder in 0..folders {
        let dir = root.join(format!("d{folder:03}"));
        fs::create_dir_all(&dir).expect("folder");
        for file in 0..per_folder {
            fs::write(dir.join(format!("f{file:03}")), b"reviewed").expect("file");
        }
    }
}

#[test]
fn files_created_and_replaced_while_the_removal_runs_are_kept() {
    const TEST_NAME: &str = "files_created_and_replaced_while_the_removal_runs_are_kept";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let fixture = fixture(CleanupAction::remove_children());
    populate_wide(&fixture.root, 40, 100);
    let staged = stage(&fixture);

    // While the removal runs, another program keeps writing: new files in every folder, new
    // folders, and replacements renamed over reviewed names.
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (stop, root) = (stop.clone(), fixture.root.clone());
        std::thread::spawn(move || {
            let mut created = Vec::new();
            let mut replaced = Vec::new();
            let mut round = 0usize;
            while !stop.load(Ordering::Relaxed) && round < 4000 {
                let folder = root.join(format!("d{:03}", round % 40));
                let new = folder.join(format!("new-{round}"));
                if fs::write(&new, format!("new-{round}")).is_ok() {
                    created.push(new);
                }
                let fresh = root.join(format!("fresh-{round}/inner"));
                if fs::create_dir_all(&fresh).is_ok()
                    && fs::write(fresh.join("x"), b"fresh").is_ok()
                {
                    created.push(fresh.join("x"));
                }
                // Each reviewed name is replaced at most once, so a replacement is never itself
                // replaced while the removal holds it under its private name.
                let target = root
                    .join(format!("d{:03}", (round / 100) % 40))
                    .join(format!("f{:03}", round % 100));
                let staging = target.with_file_name(format!(".tmp-{round}"));
                if fs::write(&staging, format!("replacement-{round}")).is_ok()
                    && fs::rename(&staging, &target).is_ok()
                {
                    replaced.push((target, format!("replacement-{round}")));
                } else {
                    let _ = fs::remove_file(&staging);
                }
                round += 1;
            }
            (created, replaced)
        })
    };
    let report = execute(&fixture, staged);
    stop.store(true, Ordering::Relaxed);
    let (created, replaced) = writer.join().expect("writer");

    for path in &created {
        assert!(
            path.exists(),
            "{} was created after the review and must be kept",
            path.display()
        );
    }
    // A name replaced more than once holds the latest replacement; each name must still hold one.
    let mut latest = std::collections::HashMap::new();
    for (path, content) in replaced {
        latest.insert(path, content);
    }
    for (path, content) in &latest {
        assert_eq!(
            fs::read_to_string(path).ok().as_deref(),
            Some(content.as_str()),
            "{} was replaced after the review and must be kept",
            path.display()
        );
    }
    assert_eq!(report.failed, 0, "{:?}", report.details);
    // Everything else under the reviewed names is gone: no reviewed content remains.
    for entry in walk(&fixture.root) {
        if entry.is_file() {
            assert_ne!(
                fs::read(&entry).expect("read"),
                b"reviewed",
                "{} is a reviewed file that should have been removed",
                entry.display()
            );
        }
    }
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if fs::symlink_metadata(&path).expect("meta").is_dir() {
                pending.push(path.clone());
            }
            found.push(path);
        }
    }
    found
}

const KILL_FIXTURE: &str = "TUXMAID_TREE_KILL_FIXTURE";

/// Worker for the interrupted-removal test: inert unless that test starts it with a fixture.
/// It stages the folder, waits until unreviewed files were added, and starts the removal, which
/// the test then interrupts with SIGKILL.
#[test]
fn interrupted_removal_worker() {
    let Some(root) = std::env::var_os(KILL_FIXTURE).map(PathBuf::from) else {
        return;
    };
    let fixture = Fixture {
        root: root.clone(),
        ..fixture(CleanupAction::remove_children())
    };
    let staged = stage(&fixture);
    fs::write(root.with_extension("staged"), b"").expect("staged marker");
    while !root.with_extension("go").exists() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    fs::write(root.with_extension("running"), b"").expect("running marker");
    let _ = fixture.service.execute(staged, false);
    fs::write(root.with_extension("finished"), b"").expect("finished marker");
}

#[test]
fn a_removal_killed_midway_loses_nothing_unreviewed_and_leaves_recoverable_files() {
    const TEST_NAME: &str =
        "a_removal_killed_midway_loses_nothing_unreviewed_and_leaves_recoverable_files";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let root = isolated_home::home().join(".cache/thumbnails");
    // On a heavily loaded machine the removal can finish before this process sees it start;
    // that attempt proves nothing about interruption, so the fixture is rebuilt and the kill is
    // tried again. Every attempt checks that nothing unreviewed was lost.
    let mut interrupted = false;
    for _attempt in 0..5 {
        if kill_midway(&root) {
            interrupted = true;
            break;
        }
    }
    assert!(
        interrupted,
        "no attempt interrupted the removal before it finished"
    );
}

/// One attempt: stage, add unreviewed files, start the removal in a worker process and SIGKILL it
/// once the first reviewed folder is gone. Returns whether the kill landed before the end.
fn kill_midway(root: &Path) -> bool {
    for marker in ["staged", "go", "running", "finished"] {
        let _ = fs::remove_file(root.with_extension(marker));
    }
    if root.exists() {
        fs::remove_dir_all(root).expect("previous attempt's fixture");
    }
    fs::create_dir_all(root).expect("root");
    populate_wide(root, 60, 250);

    let mut worker = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            "interrupted_removal_worker",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(KILL_FIXTURE, root)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("worker");
    let wait_for = |marker: &str| {
        let path = root.with_extension(marker);
        let started = std::time::Instant::now();
        while !path.exists() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(300),
                "worker never reached {marker}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    wait_for("staged");
    let mut unreviewed = Vec::new();
    for folder in (0..60).step_by(3) {
        let path = root.join(format!("d{folder:03}/unreviewed"));
        fs::write(&path, b"unreviewed").expect("unreviewed file");
        unreviewed.push(path);
    }
    fs::write(root.with_extension("go"), b"").expect("go");
    wait_for("running");
    // Interrupt as soon as the first reviewed folder is gone, while the others still wait.
    let started = std::time::Instant::now();
    while (0..60).all(|folder| root.join(format!("d{folder:03}")).exists()) {
        if root.with_extension("finished").exists() {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(300),
            "the removal never started"
        );
        std::thread::yield_now();
    }
    // SIGKILL: no destructor, no cleanup, exactly like a crash or power loss mid-walk.
    worker.kill().expect("kill");
    worker.wait().expect("reap");

    for path in &unreviewed {
        assert_eq!(fs::read(path).expect("unreviewed kept"), b"unreviewed");
    }
    let mut reviewed_left = 0;
    for entry in walk(root) {
        let name = entry.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with(tuxmaid_core::fs_ops::REMOVING_PREFIX) && entry.is_file() {
            // A reviewed object caught between its private rename and its removal: whole.
            assert_eq!(fs::read(&entry).expect("private name"), b"reviewed");
        }
        if entry.is_file() && fs::read(&entry).expect("read") == b"reviewed" {
            reviewed_left += 1;
        }
    }
    assert!(reviewed_left < 60 * 250, "the removal had started");
    !root.with_extension("finished").exists() && reviewed_left > 0
}

#[test]
fn a_trash_folder_that_kept_new_entries_keeps_its_trash_information() {
    const TEST_NAME: &str = "a_trash_folder_that_kept_new_entries_keeps_its_trash_information";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let base = fixture(CleanupAction::remove_path());
    let trash = tuxmaid_core::trash::home_trash_root().expect("isolated Trash");
    let folder = trash.join("files/old-project");
    let info = trash.join("info/old-project.trashinfo");
    populate(&folder);
    fs::create_dir_all(info.parent().unwrap()).expect("info dir");
    fs::write(
        &info,
        "[Trash Info]\nPath=/tmp/old-project\nDeletionDate=2026-01-01T00:00:00\n",
    )
    .expect("trashinfo");
    let item = CleanupItem::new(
        CleanupCategory::Trash,
        "old-project",
        Some(folder.clone()),
        16 * 1024,
        RiskLevel::Aggressive,
        "Item in Trash",
        CleanupAction::remove_path(),
    );
    let staged = base.service.stage_clean(vec![item]).expect("stage");
    write(&folder.join("nested/added.bin"), 64);
    // Deleting from the Trash is an aggressive item: the review's extra opt-in is given.
    let report = base.service.execute(staged, true).expect("execute");

    assert!(folder.join("nested/added.bin").exists());
    assert!(!folder.join("a.bin").exists());
    assert!(
        info.exists(),
        "the folder is still in the Trash, so its information file stays"
    );
    assert_eq!(report.partial, 1);
}

/// F7b: a Trash item that was deleted but whose `.trashinfo` could not be removed is reported as
/// partially completed (the deletion happened), not as a failed deletion.
#[test]
fn a_deleted_trash_item_whose_information_file_stays_is_partial_not_failed() {
    const TEST_NAME: &str =
        "a_deleted_trash_item_whose_information_file_stays_is_partial_not_failed";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let base = fixture(CleanupAction::remove_path());
    let trash = tuxmaid_core::trash::home_trash_root().expect("isolated Trash");
    let file = trash.join("files/old-notes.txt");
    let info_dir = trash.join("info");
    let info = info_dir.join("old-notes.txt.trashinfo");
    write(&file, 128);
    fs::create_dir_all(&info_dir).expect("info dir");
    fs::write(
        &info,
        "[Trash Info]\nPath=/tmp/old-notes.txt\nDeletionDate=2026-01-01T00:00:00\n",
    )
    .expect("trashinfo");
    let item = CleanupItem::new(
        CleanupCategory::Trash,
        "old-notes.txt",
        Some(file.clone()),
        128,
        RiskLevel::Aggressive,
        "Item in Trash",
        CleanupAction::remove_path(),
    );
    let staged = base.service.stage_clean(vec![item]).expect("stage");
    // The information folder refuses removals, so only the metadata cleanup fails.
    fs::set_permissions(&info_dir, fs::Permissions::from_mode(0o555)).expect("read-only info");
    let report = base.service.execute(staged, true).expect("execute");
    fs::set_permissions(&info_dir, fs::Permissions::from_mode(0o755)).expect("restore mode");

    assert!(!file.exists(), "the item itself was deleted");
    assert!(info.exists());
    assert_eq!(report.failed, 0, "{:?}", report.details);
    assert_eq!(report.partial, 1);
    assert!(report
        .details
        .iter()
        .any(|detail| detail.contains("Trash information file could not be removed")));
}

/// A developer cache whose folder gained a file after the review: the operation report says
/// partially completed and how many entries were kept, instead of a plain completion.
#[test]
fn a_developer_cache_that_kept_new_entries_is_reported_as_partial() {
    const TEST_NAME: &str = "a_developer_cache_that_kept_new_entries_is_reported_as_partial";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let base = fixture(CleanupAction::remove_path());
    let pip = isolated_home::home().join(".cache/pip");
    for n in 0..3 {
        write(&pip.join(format!("http-v2/{n}/body")), 2048);
    }
    let section = tuxmaid_core::developer::DeveloperStorageCenter::scan_storage(None)
        .into_iter()
        .find(|section| section.path.as_deref().map(Path::new) == Some(pip.as_path()))
        .expect("the pip cache is discovered");
    let staged = base
        .service
        .stage_developer_clean(section)
        .expect("stage developer clean");
    write(&pip.join("http-v2/0/late"), 64);
    let report = base.service.execute(staged, false).expect("execute");

    assert!(pip.join("http-v2/0/late").exists(), "the late file is kept");
    assert!(
        !pip.join("http-v2/1/body").exists(),
        "reviewed files are removed"
    );
    assert_eq!(report.failed, 0, "{:?}", report.details);
    assert_eq!(report.partial, 1);
    assert_eq!(report.kept_unreviewed, 1);
    assert!(report
        .details
        .iter()
        .any(|detail| detail.contains("partially completed")));
}

/// A staging the user cancels while its folders are being recorded yields no review and no token,
/// never a partial tree; the same staging without cancellation records and removes as before.
#[test]
fn a_cancelled_review_preparation_yields_no_review() {
    const TEST_NAME: &str = "a_cancelled_review_preparation_yields_no_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::cancellation::CancellationToken;
    let mut fixture = fixture(CleanupAction::remove_path());
    populate(&fixture.root);

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error =
        tuxmaid_core::fs_ops::ReviewedTree::measure_cancellable(&fixture.root, Some(&cancelled))
            .expect_err("a cancelled measurement records nothing");
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);

    let item = CleanupItem::new(
        fixture.category.clone(),
        "Disposable cache",
        Some(fixture.root.clone()),
        16 * 1024,
        RiskLevel::Safe,
        "Integration fixture",
        fixture.action.clone(),
    );
    let service = std::mem::take(&mut fixture.service).with_cancellation(cancelled);
    let error = service
        .stage_clean(vec![item])
        .expect_err("a cancelled staging yields no review");
    assert_eq!(
        error,
        tuxmaid_core::operations::REVIEW_PREPARATION_CANCELLED
    );
    assert!(fixture.root.join("a.bin").exists(), "nothing was touched");

    // Not cancelled: the review records the tree and the removal behaves as always.
    fixture.service = service.with_cancellation(CancellationToken::new());
    let staged = stage(&fixture);
    let report = execute(&fixture, staged);
    assert_eq!(report.failed, 0, "{:?}", report.details);
    reviewed_files_gone(&fixture.root);
}
