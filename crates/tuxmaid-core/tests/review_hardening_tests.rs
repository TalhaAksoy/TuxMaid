//! Regressions for the safety review of Smart Clean, Trash emptying, duplicates, Project Purge,
//! protected locations and package handling.
//!
//! Every test that reads or writes below `HOME` re-executes itself through
//! `isolated_home::run_in_child`, so only a disposable fixture home is ever touched. Tests that
//! guard a side effect (running a command) check the pure refusal and never start a process.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::developer::DeveloperStorageCenter;
use tuxmaid_core::duplicates::{redundant_copies, DuplicateFinder, DuplicateGroup};
use tuxmaid_core::large_files::LargeOldFileScanner;
use tuxmaid_core::models::{
    CleanupAction, CleanupCategory, CleanupItem, CleanupProfile, RiskLevel,
};
use tuxmaid_core::operations::OperationService;
use tuxmaid_core::purge::ProjectPurgeManager;
use tuxmaid_core::review::{RecoverySummary, Reversibility};
use tuxmaid_core::safety::{PathSafety, PathSafetyError};
use tuxmaid_core::scanner::Scanner;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("parent")).expect("parent directory");
    fs::write(path, bytes).expect("fixture file");
}

/// The isolated home with `$XDG_DATA_HOME` present. Core creates the audit folder below
/// `$XDG_STATE_HOME` and the Trash below `$XDG_DATA_HOME` itself, but never invents the data home.
fn prepared_home() -> PathBuf {
    let home = isolated_home::home();
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    home
}

fn trash_files(home: &Path) -> PathBuf {
    home.join(".local/share/Trash/files")
}

/// One item in the fixture Trash, with its `.trashinfo`.
fn trash_entry(home: &Path, name: &str, original: &str) -> PathBuf {
    let files = trash_files(home);
    let info = home.join(".local/share/Trash/info");
    fs::create_dir_all(&info).expect("Trash info");
    fs::write(
        info.join(format!("{name}.trashinfo")),
        format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-01-01T00:00:00\n",
            home.join(original).display()
        ),
    )
    .expect("trashinfo");
    files.join(name)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn item(
    category: CleanupCategory,
    path: Option<PathBuf>,
    risk: RiskLevel,
    action: CleanupAction,
) -> CleanupItem {
    CleanupItem::new(category, "fixture", path, 4096, risk, "fixture", action)
}

// ──────────────────────────────────────────────
// Trash emptying
// ──────────────────────────────────────────────

#[test]
fn emptying_the_trash_cannot_share_an_operation_with_trash_moves() {
    const TEST_NAME: &str = "emptying_the_trash_cannot_share_an_operation_with_trash_moves";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let installer = home.join("Downloads/old-installer.deb");
    write(&installer, &[1u8; 8192]);
    let earlier = trash_entry(
        &home,
        "trashed-last-week.txt",
        "Documents/trashed-last-week.txt",
    );
    write(&earlier, b"still recoverable");

    let items = vec![
        item(
            CleanupCategory::Installers,
            Some(installer.clone()),
            RiskLevel::Moderate,
            CleanupAction::move_to_trash(),
        ),
        item(
            CleanupCategory::Trash,
            Some(trash_files(&home)),
            RiskLevel::Aggressive,
            CleanupAction::remove_children(),
        ),
    ];

    let error = OperationService::new()
        .stage_clean(items.clone())
        .expect_err("a plan that trashes and empties the Trash must not be staged");
    assert!(error.contains("reviewed on its own"), "{error}");

    // The cleaner is the execution boundary a caller can reach without staging.
    let error = Cleaner::default()
        .execute(&items, true, true, |_, _, _, _| {})
        .expect_err("the cleaner must refuse the same mixed batch");
    assert!(error.contains("reviewed on its own"), "{error}");

    assert!(installer.is_file(), "the installer must stay where it was");
    assert!(
        earlier.is_file(),
        "an earlier Trash item must stay recoverable"
    );
    assert!(home
        .join(".local/share/Trash/info/trashed-last-week.txt.trashinfo")
        .is_file());
}

#[test]
fn emptying_the_trash_deletes_only_the_entries_listed_in_the_review() {
    const TEST_NAME: &str = "emptying_the_trash_deletes_only_the_entries_listed_in_the_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let trash = trash_files(&home);
    let info = home.join(".local/share/Trash/info");
    write(
        &trash_entry(&home, "old-notes.txt", "Documents/old-notes.txt"),
        b"reviewed",
    );
    write(
        &trash_entry(&home, "old-folder", "Documents/old-folder").join("inner.bin"),
        &[2u8; 4096],
    );

    let service = OperationService::new();
    let staged = service
        .stage_clean(vec![item(
            CleanupCategory::Trash,
            Some(trash.clone()),
            RiskLevel::Aggressive,
            CleanupAction::remove_children(),
        )])
        .expect("stage Trash emptying");

    let targets: Vec<&str> = staged
        .plan()
        .items
        .iter()
        .map(|item| item.target.as_str())
        .collect();
    assert_eq!(
        targets,
        vec![
            trash.join("old-folder").to_string_lossy().as_ref(),
            trash.join("old-notes.txt").to_string_lossy().as_ref(),
        ],
        "every Trash entry must be listed by name"
    );
    assert!(staged.plan().requires_extra_opt_in);
    assert_eq!(
        staged.plan().recovery_summary(),
        RecoverySummary::AllPermanent
    );

    // Something reaches the Trash after the review; it was never shown and must survive.
    let late = trash_entry(&home, "trashed-after-review.txt", "Documents/late.txt");
    write(&late, b"not reviewed");

    let report = service.execute(staged, true).expect("execute");
    assert_eq!(report.failed, 0, "{:?}", report.details);
    assert!(!trash.join("old-notes.txt").exists());
    assert!(!trash.join("old-folder").exists());
    // A permanently deleted Trash item takes its `.trashinfo` with it.
    assert!(!info.join("old-notes.txt.trashinfo").exists());
    assert!(!info.join("old-folder.trashinfo").exists());
    assert!(
        late.is_file(),
        "an item trashed after the review must remain"
    );
    assert!(
        info.join("trashed-after-review.txt.trashinfo").is_file(),
        "the late item's .trashinfo must remain"
    );

    let error = Cleaner::default()
        .remove_children(&trash)
        .expect_err("the Trash must never be emptied wholesale");
    assert!(error.to_string().contains("per-item"), "{error}");
    assert!(
        Cleaner::default()
            .remove_children(&home.join(".local/share/Trash"))
            .is_err(),
        "the Trash root must never be emptied wholesale either"
    );
    assert!(late.is_file());
    assert!(info.join("trashed-after-review.txt.trashinfo").is_file());
}

// ──────────────────────────────────────────────
// Smart Clean revalidation
// ──────────────────────────────────────────────

#[test]
fn smart_clean_refuses_items_its_scanners_would_not_offer() {
    const TEST_NAME: &str = "smart_clean_refuses_items_its_scanners_would_not_offer";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let caches = home.join(".cache");
    let ordinary = caches.join("com.example.viewer");
    write(&ordinary.join("blob"), &[3u8; 4096]);
    let jetbrains = caches.join("JetBrains");
    write(
        &jetbrains.join("IdeaIC2024.1/LocalHistory/changes.storageData"),
        b"edits",
    );
    let poetry = caches.join("pypoetry");
    write(&poetry.join("virtualenvs/app-py3.12/bin/python"), b"env");
    let maven = home.join(".m2/repository");
    write(
        &maven.join("com/example/local-only/1.0/local-only.jar"),
        b"jar",
    );
    let aur = caches.join("yay");
    write(&aur.join("some-pkg/PKGBUILD"), b"pkgbuild");
    let nested = caches.join("com.example.viewer/sub");
    write(&nested.join("blob"), &[3u8; 4096]);

    let service = OperationService::new();
    service
        .stage_clean(vec![item(
            CleanupCategory::UserCaches,
            Some(ordinary.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        )])
        .expect("an ordinary application cache is still offered");

    let refused = [
        item(
            CleanupCategory::UserCaches,
            Some(jetbrains.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        item(
            CleanupCategory::UserCaches,
            Some(caches.join("jetbrains")),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        // A nested folder is not a direct child of the cache home.
        item(
            CleanupCategory::UserCaches,
            Some(nested.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        // The right folder with the wrong action.
        item(
            CleanupCategory::PackageManagers,
            Some(aur.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        item(
            CleanupCategory::PackageManagers,
            Some(maven.clone()),
            RiskLevel::Moderate,
            CleanupAction::remove_children(),
        ),
        item(
            CleanupCategory::Developer,
            Some(poetry.clone()),
            RiskLevel::Moderate,
            CleanupAction::remove_children(),
        ),
        item(
            CleanupCategory::UserCaches,
            Some(home.join("Documents")),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        item(
            CleanupCategory::Thumbnails,
            Some(caches.join("thumbnails")),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        ),
        item(
            CleanupCategory::PackageManagers,
            None,
            RiskLevel::Safe,
            CleanupAction::command("/bin/rm", vec!["-rf".into(), "/".into()]),
        ),
    ];
    for candidate in refused {
        let label = format!("{:?} {:?}", candidate.category, candidate.path);
        let error = service
            .stage_clean(vec![candidate])
            .expect_err("an item its scanner would not offer must not be staged");
        assert!(error.contains("no longer matches"), "{label}: {error}");
    }
    assert!(jetbrains
        .join("IdeaIC2024.1/LocalHistory/changes.storageData")
        .is_file());
    assert!(poetry.join("virtualenvs/app-py3.12/bin/python").is_file());
    assert!(maven
        .join("com/example/local-only/1.0/local-only.jar")
        .is_file());
    assert!(aur.join("some-pkg/PKGBUILD").is_file());
}

#[test]
fn the_user_cache_sweep_skips_caches_that_hold_state_or_have_their_own_route() {
    const TEST_NAME: &str =
        "the_user_cache_sweep_skips_caches_that_hold_state_or_have_their_own_route";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let caches = home.join(".cache");
    for name in [
        "JetBrains",
        "google-chrome",
        "BraveSoftware",
        "mozilla",
        "pypoetry",
        "pip",
        "deno",
        "huggingface",
        "thumbnails",
        "yay",
        "tuxmaid",
        "ksycoca6_en_abcdef",
        "com.example.viewer",
    ] {
        write(&caches.join(name).join("payload.bin"), &[4u8; 8192]);
    }

    let result = Scanner::default().scan(CleanupProfile::Safe, false, false, None, |_, _, _| {});
    let swept: Vec<&str> = result
        .items
        .iter()
        .filter(|item| item.category == CleanupCategory::UserCaches)
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(swept, vec!["com.example.viewer"], "{swept:?}");
}

#[test]
fn developer_revalidation_list_covers_every_cleanable_section() {
    const TEST_NAME: &str = "developer_revalidation_list_covers_every_cleanable_section";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let cleanable_fixtures = [
        ".cargo/registry/cache",
        ".cargo/git/db",
        ".npm/_cacache",
        ".bun/install/cache",
        ".gradle/caches",
        ".cache/yarn",
        ".cache/pip",
        ".cache/pypoetry/cache",
        ".cache/pypoetry/artifacts",
        ".cache/go-build",
        ".cache/node-gyp",
        ".cache/electron",
        ".cache/sccache",
    ];
    // Stores that installed environments, offline builds or containers depend on.
    let info_only_fixtures = [
        ".local/share/pnpm/store",
        ".cache/uv",
        "go/pkg/mod",
        ".m2/repository",
        ".pub-cache",
        "Android/Sdk",
        ".android/avd",
        ".cache/ccache",
        ".local/share/containers/storage",
    ];
    for relative in cleanable_fixtures
        .iter()
        .chain(info_only_fixtures.iter())
        .chain([".cache/pypoetry/virtualenvs"].iter())
    {
        write(&home.join(relative).join("payload.bin"), &[5u8; 4096]);
    }

    let known = DeveloperStorageCenter::cleanable_section_paths();
    let sections = DeveloperStorageCenter::scan_storage(None);
    let mut cleanable: Vec<PathBuf> = sections
        .iter()
        .filter(|section| section.cleanable)
        .filter_map(|section| section.path.as_ref().map(PathBuf::from))
        .collect();
    cleanable.sort();
    let mut expected: Vec<PathBuf> = cleanable_fixtures
        .iter()
        .map(|relative| home.join(relative))
        .collect();
    expected.sort();
    assert_eq!(cleanable, expected);
    for path in &cleanable {
        assert!(
            known.contains(path),
            "{} is not revalidated",
            path.display()
        );
    }
    for relative in info_only_fixtures {
        let path = home.join(relative);
        let section = sections
            .iter()
            .find(|section| section.path.as_deref().map(Path::new) == Some(path.as_path()))
            .unwrap_or_else(|| panic!("{relative} must be reported"));
        assert!(!section.cleanable, "{relative} must be info only");
        assert!(
            !known.contains(&path),
            "{relative} must not be revalidated as cleanable"
        );
    }
    assert!(
        !cleanable
            .iter()
            .any(|path| path.ends_with("pypoetry") || path.ends_with("virtualenvs")),
        "Poetry virtual environments must never be a cleanable section"
    );
}

// ──────────────────────────────────────────────
// Duplicates
// ──────────────────────────────────────────────

/// A Documents copy and a Downloads copy of the same 6 KiB file.
fn duplicate_pair(home: &Path) -> (PathBuf, PathBuf, Vec<DuplicateGroup>) {
    let payload = vec![0x5Au8; 6 * 1024];
    let kept = home.join("Documents/Tax/return-2023.pdf");
    let redundant = home.join("Downloads/return-2023.pdf");
    write(&kept, &payload);
    write(&redundant, &payload);
    let groups = DuplicateFinder::find_duplicates(
        &[home.join("Downloads"), home.join("Documents")],
        1,
        None,
        |_, _, _| {},
    );
    (kept, redundant, groups)
}

#[test]
fn duplicate_auto_selection_keeps_the_copy_in_the_deliberate_location() {
    const TEST_NAME: &str = "duplicate_auto_selection_keeps_the_copy_in_the_deliberate_location";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let (kept, redundant, groups) = duplicate_pair(&home);
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0].files[0], kept.to_string_lossy(), "{groups:?}");
    assert_eq!(
        redundant_copies(&groups),
        vec![redundant.to_string_lossy().to_string()],
        "the Downloads copy is the redundant one, never the organised Documents copy"
    );
}

#[test]
fn duplicate_cleanup_needs_the_user_file_opt_in() {
    const TEST_NAME: &str = "duplicate_cleanup_needs_the_user_file_opt_in";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let (_, redundant, groups) = duplicate_pair(&home);
    let service = OperationService::new();
    let staged = service
        .stage_duplicate_trash(&groups, vec![redundant.clone()])
        .expect("stage");
    let plan = staged.plan();
    assert!(plan.requires_extra_opt_in);
    assert!(plan.items.iter().all(|item| item.user_data));
    assert!(plan.items.iter().all(|item| item.risk != "SAFE"));
    assert_eq!(plan.items[0].estimated_bytes, 6 * 1024);
    assert_eq!(plan.items[0].reversibility, Reversibility::Recoverable);

    let error = service
        .execute(staged, false)
        .expect_err("duplicate cleanup without the opt-in must be refused");
    assert!(error.contains("opt-in"), "{error}");
    assert!(redundant.is_file());
}

#[test]
fn duplicate_cleanup_stops_when_the_kept_copy_changed_after_review() {
    const TEST_NAME: &str = "duplicate_cleanup_stops_when_the_kept_copy_changed_after_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let (kept, redundant, groups) = duplicate_pair(&home);
    let service = OperationService::new();
    let staged = service
        .stage_duplicate_trash(&groups, vec![redundant.clone()])
        .expect("stage");

    // Same size, different content: only a re-read can tell.
    fs::write(&kept, vec![0x00u8; 6 * 1024]).expect("edit the kept copy");

    let error = service
        .execute(staged, true)
        .expect_err("the only remaining copy of the content must not be trashed");
    assert!(error.contains("no verified surviving copy"), "{error}");
    assert!(redundant.is_file(), "the selected copy must stay");
}

#[test]
fn duplicate_cleanup_stops_when_the_selected_copy_changed_after_review() {
    const TEST_NAME: &str = "duplicate_cleanup_stops_when_the_selected_copy_changed_after_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let (_, redundant, groups) = duplicate_pair(&home);
    let service = OperationService::new();
    let staged = service
        .stage_duplicate_trash(&groups, vec![redundant.clone()])
        .expect("stage");

    fs::write(&redundant, vec![0x01u8; 6 * 1024]).expect("edit the selected copy");

    let error = service
        .execute(staged, true)
        .expect_err("a copy that is no longer a duplicate must not be trashed");
    assert!(error.contains("no longer identical"), "{error}");
    assert!(redundant.is_file());
}

#[test]
fn a_link_to_the_selected_copy_never_counts_as_the_surviving_copy() {
    const TEST_NAME: &str = "a_link_to_the_selected_copy_never_counts_as_the_surviving_copy";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let payload = vec![0x42u8; 5000];
    let selected = home.join("Downloads/photo.jpg");
    write(&selected, &payload);
    let hard_link = home.join("Documents/photo-hardlink.jpg");
    fs::create_dir_all(hard_link.parent().unwrap()).expect("documents");
    fs::hard_link(&selected, &hard_link).expect("hard link");
    let soft_link = home.join("Documents/photo-symlink.jpg");
    symlink(&selected, &soft_link).expect("symlink");

    for survivor in [&hard_link, &soft_link] {
        let group = DuplicateGroup {
            hash: sha256_hex(&payload),
            size: payload.len() as u64,
            files: vec![
                survivor.to_string_lossy().to_string(),
                selected.to_string_lossy().to_string(),
            ],
        };
        let error = OperationService::new()
            .stage_duplicate_trash(&[group], vec![selected.clone()])
            .expect_err("a link to the selected file is not a second copy");
        assert!(
            error.contains("no verified surviving copy"),
            "{}: {error}",
            survivor.display()
        );
    }
    assert!(selected.is_file());
}

#[test]
fn duplicates_skip_package_contents_and_version_controlled_trees() {
    const TEST_NAME: &str = "duplicates_skip_package_contents_and_version_controlled_trees";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let payload = vec![0x33u8; 9000];
    write(&home.join("VirtualBox VMs/Win11/Win11.vdi"), &payload);
    write(&home.join("Documents/Old.vmwarevm/disk.vmdk"), &payload);
    write(&home.join("Documents/Machine.vbox-prev/disk.vdi"), &payload);
    write(&home.join("Documents/repo-a/assets/logo.png"), &payload);
    fs::create_dir_all(home.join("Documents/repo-a/.git")).expect("git dir");
    write(&home.join("Documents/repo-b/assets/logo.png"), &payload);
    fs::create_dir_all(home.join("Documents/repo-b/.git")).expect("git dir");
    let loose = home.join("Downloads/disk.vdi");
    write(&loose, &payload);

    let groups = DuplicateFinder::find_duplicates(
        &[
            home.join("Downloads"),
            home.join("Documents"),
            home.join("VirtualBox VMs"),
        ],
        1,
        None,
        |_, _, _| {},
    );
    assert!(
        groups.is_empty(),
        "VM bundles and working trees must not be offered: {groups:?}"
    );
}

// ──────────────────────────────────────────────
// Project Purge
// ──────────────────────────────────────────────

#[test]
fn purge_only_offers_build_dist_and_target_with_tool_evidence() {
    const TEST_NAME: &str = "purge_only_offers_build_dist_and_target_with_tool_evidence";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let project = |name: &str, marker: &str, artifact: &str, inside: &str| -> PathBuf {
        let root = home.join("Projects").join(name);
        write(&root.join(marker), b"marker");
        let artifact = root.join(artifact);
        write(&artifact.join(inside), &[6u8; 4096]);
        artifact
    };

    let hand_written = [
        project("make-tool", "Makefile", "build", "release.sh"),
        project("electron-app", "package.json", "build", "icon.png"),
        project("github-action", "package.json", "dist", "index.js"),
        project("swift-pkg", "Package.swift", "build", "notes.md"),
        project("cargo-lib", "Cargo.toml", "dist", "install.sh"),
        project("gradle-app", "build.gradle", "target", "config.yml"),
        project("gradle-res", "build.gradle", "build", "icon.png"),
        project("python-docs", "pyproject.toml", "dist", "notes.md"),
    ];
    let generated = [
        project("rust-app", "Cargo.toml", "target", "debug/app"),
        project("gradle-built", "build.gradle", "build", "tmp/compileJava/x"),
        project("cmake-app", "CMakeLists.txt", "build", "CMakeCache.txt"),
        project(
            "python-wheel",
            "pyproject.toml",
            "dist",
            "pkg-1.0-py3-none-any.whl",
        ),
        project("web-app", "package.json", "dist", "bundle.js"),
    ];
    write(
        &home.join("Projects/web-app/.gitignore"),
        b"node_modules\n/dist\n",
    );

    for path in &hand_written {
        assert!(
            ProjectPurgeManager::validate_project_artifact(path).is_err(),
            "hand-written folder must not be an artifact: {}",
            path.display()
        );
    }
    for path in &generated {
        ProjectPurgeManager::validate_project_artifact(path)
            .unwrap_or_else(|error| panic!("{} must be an artifact: {error}", path.display()));
    }

    let mut found: Vec<String> =
        ProjectPurgeManager::scan_projects(&[home.join("Projects")], None, |_, _, _| {})
            .into_iter()
            .map(|artifact| artifact.path)
            .collect();
    found.sort();
    let mut expected: Vec<String> = generated
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    expected.sort();
    assert_eq!(found, expected);
}

// ──────────────────────────────────────────────
// Protected locations, letter case and packages
// ──────────────────────────────────────────────

#[test]
fn protected_locations_are_refused_in_any_letter_case() {
    const TEST_NAME: &str = "protected_locations_are_refused_in_any_letter_case";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    // Linux file systems are usually case-sensitive, so a differently cased spelling names a
    // different folder. The policy still refuses it: protection matching ignores letter case so a
    // case-folding mount or a look-alike folder can only ever be refused, never admitted. Every
    // fixture exists, so no refusal below comes from a missing path.
    for relative in [
        ".Config/app/settings.ini",
        ".LOCAL/share/app/library.db",
        ".SSH/id_ed25519",
        ".GnuPG/private-keys-v1.d/key",
    ] {
        write(&home.join(relative), b"sensitive");
    }
    fs::create_dir_all(home.join("DOCUMENTS")).expect("anchor look-alike");

    for (path, expected) in [
        (home.join(".Config/app/settings.ini"), "application"),
        (home.join(".LOCAL/share/app/library.db"), "application"),
        (home.join(".SSH/id_ed25519"), "protected"),
        (home.join(".GnuPG/private-keys-v1.d/key"), "protected"),
        (home.join("DOCUMENTS"), "anchor"),
    ] {
        let error = PathSafety::validate_analyzer_candidate(&path)
            .expect_err("a differently cased protected path must be refused");
        let matched = matches!(
            (&error, expected),
            (PathSafetyError::ProtectedApplicationData(_), "application")
                | (PathSafetyError::ProtectedPath(_), "protected")
                | (PathSafetyError::ProtectedHomeAnchor(_), "anchor")
        );
        assert!(matched, "{}: unexpected {error:?}", path.display());
    }
}

#[test]
fn credentials_history_wallets_and_packages_are_refused_for_user_file_cleanup() {
    const TEST_NAME: &str =
        "credentials_history_wallets_and_packages_are_refused_for_user_file_cleanup";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let protected = [
        ".zsh_history",
        ".bash_history",
        ".gitconfig",
        ".git-credentials",
        ".Xauthority",
        ".android/debug.keystore",
        ".cargo/credentials.toml",
        ".electrum/wallets/default_wallet",
        ".ollama/models/blob",
        ".password-store/bank.gpg",
        ".wine/drive_c/users/me/secret.txt",
    ];
    for relative in protected {
        let path = home.join(relative);
        write(&path, b"sensitive");
        match PathSafety::validate_analyzer_candidate(&path) {
            Err(PathSafetyError::ProtectedPath(_)) => {}
            other => panic!("{relative} must be a protected path, got {other:?}"),
        }
    }

    let application_data = [
        ".local/share/app/state.db",
        ".local/share/keyrings/login.keyring",
        ".config/app/settings.ini",
        ".pki/nssdb/cert9.db",
        ".mozilla/firefox/abcd.default/logins.json",
    ];
    for relative in application_data {
        let path = home.join(relative);
        write(&path, b"sensitive");
        match PathSafety::validate_analyzer_candidate(&path) {
            Err(PathSafetyError::ProtectedApplicationData(_)) => {}
            other => panic!("{relative} must be protected application data, got {other:?}"),
        }
    }

    let packages = [
        "VMs/Old.vmwarevm/disk.vmdk",
        "VMs/Machine.vbox-prev/disk.vdi",
        "Projects/repo/.git/objects/ab/cdef",
        "Projects/box/.vagrant/machines/default/id",
        "Documents/passwords.kdbx",
        "Documents/client.p12",
        "Documents/office.ovpn",
        "Documents/backup/wallet.dat",
    ];
    for relative in packages {
        let path = home.join(relative);
        write(&path, &[7u8; 4096]);
        match PathSafety::validate_analyzer_candidate(&path) {
            Err(PathSafetyError::ProtectedBundle(_)) => {}
            other => panic!("{relative} must be a protected package, got {other:?}"),
        }
    }

    // A file inside a VM bundle or a working tree is never listed on its own by Large Files.
    let large = LargeOldFileScanner::scan(
        &[home.join("VMs"), home.join("Projects")],
        1024,
        None,
        None,
        |_, _| {},
    );
    assert!(large.is_empty(), "{large:?}");

    // Positive control: an ordinary document is still accepted.
    let ordinary = home.join("Documents/old-export.zip");
    write(&ordinary, b"zip");
    PathSafety::validate_analyzer_candidate(&ordinary).expect("ordinary file");
}

#[test]
fn large_files_never_lists_a_credential_store() {
    const TEST_NAME: &str = "large_files_never_lists_a_credential_store";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    for relative in [
        "Documents/passwords.kdbx",
        "Documents/client.p12",
        "Documents/backup/wallet.dat",
    ] {
        write(&home.join(relative), &[7u8; 4096]);
    }
    let large = LargeOldFileScanner::scan(&[home.join("Documents")], 1024, None, None, |_, _| {});
    assert!(
        large.is_empty(),
        "a credential store must never be listed as a large file: {large:?}"
    );
}

#[test]
fn an_unreadable_ancestor_is_not_treated_as_a_real_directory() {
    const TEST_NAME: &str = "an_unreadable_ancestor_is_not_treated_as_a_real_directory";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let locked = home.join("Documents/locked");
    write(&locked.join("inner/file.txt"), b"x");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("lock");

    let result = PathSafety::reject_symlink_ancestors(&locked.join("inner/file.txt"));

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock");
    match result {
        Err(PathSafetyError::TargetUnavailable(path)) => {
            assert_eq!(path, locked.join("inner"));
        }
        other => panic!("an ancestor that cannot be inspected must fail closed, got {other:?}"),
    }
}

// ──────────────────────────────────────────────
// Smart Downloads
// ──────────────────────────────────────────────

fn age_days(path: &Path, days: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| {
            file.set_modified(
                std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400),
            )
        })
        .expect("set modification time");
}

#[test]
fn downloads_never_offer_an_active_partial_download_or_a_copy_by_name_alone() {
    const TEST_NAME: &str =
        "downloads_never_offer_an_active_partial_download_or_a_copy_by_name_alone";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let downloads = home.join("Downloads");
    let active = downloads.join("movie.mkv.crdownload");
    write(&active, &[1u8; 4096]);
    let stale = downloads.join("old.zip.part");
    write(&stale, &[2u8; 4096]);
    age_days(&stale, 3);

    let invoice_copy = downloads.join("Invoice (2).pdf");
    write(&invoice_copy, b"invoice number two");
    write(&downloads.join("Invoice.pdf"), b"invoice number one");
    let lonely = downloads.join("Tax Return (2023).pdf");
    write(&lonely, b"the only tax return");
    let real_copy = downloads.join("Report (1).pdf");
    write(&real_copy, b"identical report");
    write(&downloads.join("Report.pdf"), b"identical report");

    let report = tuxmaid_core::smart_downloads::SmartDownloadsScanner::scan(0, None);
    let incomplete: Vec<&str> = report
        .incomplete
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(
        incomplete,
        vec!["old.zip.part"],
        "a fresh partial download may be in progress"
    );
    let copies: Vec<&str> = report
        .duplicates
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(
        copies,
        vec!["Report (1).pdf"],
        "only a name whose original sits beside it with identical content is a copy"
    );

    assert_eq!(
        tuxmaid_core::smart_downloads::original_name_for_copy("Report (12).pdf").as_deref(),
        Some("Report.pdf")
    );
    assert_eq!(
        tuxmaid_core::smart_downloads::original_name_for_copy("Notes kopya.txt").as_deref(),
        Some("Notes.txt")
    );
    assert_eq!(
        tuxmaid_core::smart_downloads::original_name_for_copy("Tax Return (2023a).pdf"),
        None
    );
}

#[test]
fn smart_downloads_scans_the_xdg_download_folder() {
    const TEST_NAME: &str = "smart_downloads_scans_the_xdg_download_folder";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    write(
        &home.join(".config/user-dirs.dirs"),
        b"XDG_DOWNLOAD_DIR=\"$HOME/Indirilenler\"\n",
    );
    let localized = home.join("Indirilenler/tool.deb");
    write(&localized, b"package");
    // `~/Downloads` is an ordinary folder here; nothing in it is a download candidate.
    let english = home.join("Downloads/other.deb");
    write(&english, b"package");

    let report = tuxmaid_core::smart_downloads::SmartDownloadsScanner::scan(0, None);
    let installers: Vec<&str> = report
        .installers
        .iter()
        .map(|item| item.path.as_str())
        .collect();
    assert_eq!(
        installers,
        vec![localized.to_str().unwrap()],
        "the scan must follow the configured Downloads folder"
    );
    // Whatever the scan offers must also pass the staging validator.
    for item in &report.installers {
        PathSafety::validate_download_candidate(Path::new(&item.path))
            .expect("every offered download must be stageable");
    }
}

// ──────────────────────────────────────────────
// Whitelist matching
// ──────────────────────────────────────────────

#[test]
fn whitelist_rules_protect_whatever_spelling_names_the_location() {
    const TEST_NAME: &str = "whitelist_rules_protect_whatever_spelling_names_the_location";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let config = tuxmaid_core::config::Config::default();
    config
        .add_rule("~/documents/client-secrets")
        .expect("lower-case rule");
    config
        .add_rule("/tmp/tuxmaid-build-cache/")
        .expect("tmp rule with a trailing slash");
    config.add_rule("~/Projects/*/*.KEY").expect("glob rule");

    for protected in [
        home.join("Documents/Client-Secrets/contract.pdf"),
        PathBuf::from("/tmp/tuxmaid-build-cache"),
        PathBuf::from("/tmp/tuxmaid-build-cache/objects"),
        PathBuf::from("/TMP/TuxMaid-Build-Cache/objects"),
        home.join("Projects/api/server.key"),
        // A rule deeper than a candidate protects the candidate as a whole.
        home.join("Documents"),
        PathBuf::from("/tmp"),
    ] {
        assert!(
            config.is_protected(&protected).expect("rules readable"),
            "{} must be protected",
            protected.display()
        );
    }
    for unprotected in [
        home.join("Documents/other.pdf"),
        PathBuf::from("/tmp/tuxmaid-build-cache-other"),
        PathBuf::from("/var/tmp/tuxmaid-build-cache"),
    ] {
        assert!(
            !config.is_protected(&unprotected).expect("rules readable"),
            "{} stays unprotected",
            unprotected.display()
        );
    }

    for rule in ["Documents/relative", "notes.txt", "~/Projects/[unclosed"] {
        assert!(
            config.add_rule(rule).is_err(),
            "{rule} would never protect anything and must be refused"
        );
    }
}

// ──────────────────────────────────────────────
// Restore
// ──────────────────────────────────────────────

#[test]
fn restore_refuses_a_different_item_that_took_the_same_trash_name() {
    const TEST_NAME: &str = "restore_refuses_a_different_item_that_took_the_same_trash_name";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let original = home.join("Documents/plan.txt");
    write(&original, b"the reviewed plan");
    let trash_path = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("trash the reviewed file");

    // The Trash is emptied and an unrelated item later lands under the same name.
    fs::remove_file(&trash_path).expect("empty the Trash");
    write(&trash_path, b"someone else's file");

    let entry = tuxmaid_core::recovery::RecoveryCenter::list_restorable(10)
        .into_iter()
        .find(|entry| Path::new(&entry.trash_path) == trash_path)
        .expect("history entry");
    assert!(!entry.exists_in_trash, "the stranger must not be offered");

    let error = tuxmaid_core::recovery::RecoveryCenter::restore(&trash_path, &original)
        .expect_err("a different item must not be restored to the reviewed location");
    assert!(error.contains("no longer the one"), "{error}");
    assert!(!original.exists());
    assert!(trash_path.is_file());
}

#[test]
fn restore_runs_through_a_single_use_review() {
    const TEST_NAME: &str = "restore_runs_through_a_single_use_review";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let original = home.join("Documents/notes.md");
    write(&original, b"notes");
    let trash_path = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("trash");

    let service = OperationService::new();
    let staged = service
        .stage_restore(trash_path.clone(), original.clone())
        .expect("stage restore");
    assert_eq!(staged.scope(), "restore");
    assert_eq!(
        staged.plan().recovery_summary(),
        RecoverySummary::AllRecoverable
    );
    let info = home.join(".local/share/Trash/info/notes.md.trashinfo");
    assert!(info.is_file(), "the Trash move must write its .trashinfo");
    let replay = staged.clone();
    service.execute(staged, false).expect("restore");
    assert!(original.is_file());
    assert!(!trash_path.exists());
    assert!(!info.exists(), "a restore removes the item's .trashinfo");
    assert!(service.execute(replay, false).is_err(), "single use");

    // An occupied original location is refused before a review exists.
    let error = service
        .stage_restore(trash_path, original.clone())
        .expect_err("occupied destination");
    assert!(
        error.contains("already exists") || error.contains("unavailable"),
        "{error}"
    );
}

// ──────────────────────────────────────────────
// Pure guard: process protection
// ──────────────────────────────────────────────

#[test]
fn processes_are_protected_by_executable_name_and_system_location() {
    use tuxmaid_core::memory::{is_protected_process, PROTECTED_PROCESS_NAMES};
    let names: std::collections::HashSet<&'static str> =
        PROTECTED_PROCESS_NAMES.iter().copied().collect();
    // The kernel truncates `comm` to 15 bytes; the executable's own name still matches.
    assert!(is_protected_process(
        &names,
        "xdg-desktop-por",
        "/usr/lib/xdg-desktop-portal-gnome"
    ));
    assert!(is_protected_process(
        &names,
        "polkit-kde-auth",
        "/usr/lib/polkit-kde-authentication-agent-1"
    ));
    // An executable deleted by a package upgrade is still the same protected program.
    assert!(is_protected_process(
        &names,
        "gnome-shel",
        "/usr/bin/gnome-shell (deleted)"
    ));
    for (name, executable) in [
        ("plasmashell", "/usr/bin/plasmashell"),
        ("Xwayland", "/usr/bin/Xwayland"),
        ("gpg-agent", "/usr/bin/gpg-agent"),
        ("dbus-broker", "/usr/bin/dbus-broker"),
        ("pipewire", "/usr/bin/pipewire"),
    ] {
        assert!(is_protected_process(&names, name, executable), "{name}");
    }
    // Anything run from systemd's own directories is protected, whatever it is called.
    assert!(is_protected_process(
        &names,
        "helper",
        "/usr/lib/systemd/systemd-journald"
    ));
    assert!(is_protected_process(
        &names,
        "helper",
        "/lib/systemd/systemd-logind"
    ));
    assert!(!is_protected_process(&names, "example", "/usr/bin/example"));
    assert!(!is_protected_process(
        &names,
        "firefox",
        "/usr/lib/firefox/firefox"
    ));
}

// ──────────────────────────────────────────────
// Execution boundaries reached without staging
// ──────────────────────────────────────────────

#[test]
fn the_cleaner_runs_no_command_whatever_route_reaches_it() {
    const TEST_NAME: &str = "the_cleaner_runs_no_command_whatever_route_reaches_it";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    // `touch` only creates a marker inside the disposable home, so even with the guard removed
    // this test cannot change the machine; the absent marker proves nothing was started.
    let marker = home.join("command-ran");
    let command = item(
        CleanupCategory::PackageManagers,
        None,
        RiskLevel::Safe,
        CleanupAction::command("/usr/bin/touch", vec![marker.to_string_lossy().to_string()]),
    );
    let error = Cleaner::default()
        .execute_item(&command, false)
        .expect_err("an executable must never be run by the cleaner");
    assert!(error.contains("does not run manager commands"), "{error}");

    let result = Cleaner::default()
        .execute(std::slice::from_ref(&command), true, true, |_, _, _, _| {})
        .expect("the cleaner reports the refusal");
    assert_eq!(result.failed, 1, "{:?}", result.details);
    assert_eq!(result.freed, 0);
    assert!(!marker.exists(), "the command must never have run");
}

#[test]
fn a_lower_case_rule_on_a_nested_file_blocks_removal_of_its_mixed_case_parent() {
    const TEST_NAME: &str =
        "a_lower_case_rule_on_a_nested_file_blocks_removal_of_its_mixed_case_parent";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let cache = home.join(".cache/com.Example.Notes");
    let kept = cache.join("Keep/notes.txt");
    write(&kept, b"the only copy of my notes");
    write(&cache.join("blob.bin"), &[1u8; 4096]);
    tuxmaid_core::config::Config::default()
        .add_rule("~/.CACHE/com.example.notes/keep/notes.txt")
        .expect("rule");
    // A rule deeper than a target protects the target itself, whatever case either is written in.
    assert!(tuxmaid_core::config::Config::default()
        .is_protected(&cache)
        .expect("rules readable"));

    let service = OperationService::new();
    let staged = service
        .stage_clean(vec![item(
            CleanupCategory::UserCaches,
            Some(cache.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        )])
        .expect("stage");
    let report = service.execute(staged, false).expect("execute report");
    assert_eq!(report.failed, 1, "{:?}", report.details);
    assert!(kept.is_file(), "the protected nested file must survive");
    assert!(
        cache.join("blob.bin").is_file(),
        "nothing in the target may be removed"
    );
}

#[test]
fn a_refused_smart_clean_item_is_audited_as_a_failure() {
    const TEST_NAME: &str = "a_refused_smart_clean_item_is_audited_as_a_failure";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let cache = home.join(".config/chromium/Default/Cache");
    write(&cache.join("data_0"), &[9u8; 8192]);

    let service = OperationService::new();
    let staged = service
        .stage_clean(vec![item(
            CleanupCategory::BrowserCaches,
            Some(cache.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_children(),
        )])
        .expect("stage a browser cache the inventory reports");

    // The cache disappears from the inventory before execution, so the item is refused.
    fs::remove_dir_all(&cache).expect("remove cache");
    let report = service.execute(staged, false).expect("report");
    assert_eq!(report.failed, 1, "{:?}", report.details);

    let history = tuxmaid_core::reporting::AuditLogger::default().read_history(10);
    assert!(
        history
            .iter()
            .any(|record| record.status == "failed" && record.path.as_deref() == cache.to_str()),
        "the refused item must be audited: {history:?}"
    );
    assert!(
        history.iter().any(
            |record| record.event_type.as_deref() == Some("operation_summary")
                && record.failed == Some(1)
        ),
        "a run in which nothing executed still writes a summary: {history:?}"
    );
}

#[test]
fn a_whole_vm_bundle_may_be_trashed_deliberately_but_never_its_contents_or_a_credential_store() {
    const TEST_NAME: &str =
        "a_whole_vm_bundle_may_be_trashed_deliberately_but_never_its_contents_or_a_credential_store";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let vm = home.join("VMs/Old Ubuntu.vmwarevm");
    write(&vm.join("disk.vmdk"), &[1u8; 4096]);
    PathSafety::validate_analyzer_candidate(&vm).expect("a whole VM can be selected");
    assert!(PathSafety::validate_analyzer_candidate(vm.join("disk.vmdk")).is_err());

    let slides = home.join("Downloads/Quarterly.odp");
    write(&slides, b"downloaded presentation");
    PathSafety::validate_download_candidate(&slides).expect("a downloaded document file");

    // A credential store is never a target, not even as a whole file in Downloads.
    let vault = home.join("Downloads/Shared.kdbx");
    write(&vault, b"keepass");
    for result in [
        PathSafety::validate_analyzer_candidate(&vault),
        PathSafety::validate_download_candidate(&vault),
        PathSafety::validate_trash_candidate(&vault),
        PathSafety::validate_user_file_candidate(&vault),
    ] {
        match result {
            Err(PathSafetyError::ProtectedBundle(_)) => {}
            other => panic!("a credential store is never a target, got {other:?}"),
        }
    }
}

// ──────────────────────────────────────────────
// Reviewed identity (the plan binds objects, not names)
// ──────────────────────────────────────────────

#[test]
fn emptying_the_trash_never_deletes_another_item_that_took_a_reviewed_name() {
    const TEST_NAME: &str =
        "emptying_the_trash_never_deletes_another_item_that_took_a_reviewed_name";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let trash = trash_files(&home);
    let info = home.join(".local/share/Trash/info");
    let reviewed = trash_entry(&home, "report.pdf", "Documents/report.pdf");
    write(&reviewed, b"the reviewed report");

    let service = OperationService::new();
    let staged = service
        .stage_clean(vec![item(
            CleanupCategory::Trash,
            Some(trash.clone()),
            RiskLevel::Aggressive,
            CleanupAction::remove_children(),
        )])
        .expect("stage Trash emptying");

    // Before the review is confirmed, a file manager restores the reviewed report (it is renamed
    // aside, so its inode stays in use and cannot be recycled) and trashes a different file that
    // gets the freed name.
    write(&home.join("Documents/.keep"), b"");
    fs::rename(&reviewed, home.join("Documents/report.pdf")).unwrap();
    fs::remove_file(info.join("report.pdf.trashinfo")).unwrap();
    let stranger = trash_entry(&home, "report.pdf", "Downloads/report.pdf");
    write(&stranger, b"never reviewed");

    let report = service.execute(staged, true).expect("execute");
    assert_eq!(
        report.failed, 1,
        "the stranger is refused: {:?}",
        report.details
    );
    assert_eq!(fs::read(&stranger).unwrap(), b"never reviewed");
    assert!(info.join("report.pdf.trashinfo").is_file());
    assert_eq!(
        fs::read(home.join("Documents/report.pdf")).unwrap(),
        b"the reviewed report"
    );
}

#[test]
fn a_cache_recreated_after_its_review_is_not_removed() {
    const TEST_NAME: &str = "a_cache_recreated_after_its_review_is_not_removed";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let cache = home.join(".cache/com.example.viewer");
    write(&cache.join("blob"), &[3u8; 4096]);

    let service = OperationService::new();
    let staged = service
        .stage_clean(vec![item(
            CleanupCategory::UserCaches,
            Some(cache.clone()),
            RiskLevel::Safe,
            CleanupAction::remove_path(),
        )])
        .expect("stage the cache");

    // The reviewed directory goes away (kept aside) and another one appears under its name.
    fs::rename(&cache, home.join(".cache/kept-aside")).unwrap();
    write(&cache.join("fresh"), b"created after the review");

    let report = service.execute(staged, true).expect("execute");
    assert_eq!(report.failed, 1, "{:?}", report.details);
    assert_eq!(
        fs::read(cache.join("fresh")).unwrap(),
        b"created after the review"
    );
}

#[test]
fn restore_needs_the_record_of_the_move_and_its_original_location() {
    const TEST_NAME: &str = "restore_needs_the_record_of_the_move_and_its_original_location";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();

    // An item another program put in the Trash: TuxMaid has no record of moving it.
    let foreign = trash_entry(&home, "foreign.txt", "Documents/foreign.txt");
    write(&foreign, b"trashed by a file manager");
    let error = tuxmaid_core::recovery::RecoveryCenter::restore(
        &foreign,
        &home.join(".config/autostart/x.desktop"),
    )
    .expect_err("an unrecorded Trash item is not restored by TuxMaid");
    assert!(
        !home.join(".config/autostart/x.desktop").exists(),
        "{error}"
    );
    assert!(foreign.is_file());

    // A recorded item goes back only to the location it came from.
    let original = home.join("Documents/notes.md");
    write(&original, b"notes");
    let trashed = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("trash");
    let elsewhere = home.join(".bashrc");
    tuxmaid_core::recovery::RecoveryCenter::restore(&trashed, &elsewhere)
        .expect_err("a restore goes back to the recorded original only");
    assert!(!elsewhere.exists());
    assert!(trashed.is_file());
    tuxmaid_core::recovery::RecoveryCenter::restore(&trashed, &original).expect("restore");
    assert_eq!(fs::read(&original).unwrap(), b"notes");
}
