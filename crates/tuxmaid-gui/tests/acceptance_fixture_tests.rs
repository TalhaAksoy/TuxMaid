//! The manual acceptance test's synthetic data (scripts/vm/accept-fixtures.sh) is offered by
//! every module it is meant for, with the interface's default settings, so the owner finds each
//! test item where the checklist says. Runs the real fixture script in a disposable home.

#[path = "../../tuxmaid-core/tests/support/isolated_home.rs"]
mod isolated_home;

use std::path::{Path, PathBuf};
use std::process::Command;
use tuxmaid_core::browser_storage::BrowserStorageInspector;
use tuxmaid_core::developer::DeveloperStorageCenter;
use tuxmaid_core::duplicates::DuplicateFinder;
use tuxmaid_core::large_files::LargeOldFileScanner;
use tuxmaid_core::models::{CleanupCategory, CleanupProfile};
use tuxmaid_core::purge::ProjectPurgeManager;
use tuxmaid_core::scanner::Scanner;
use tuxmaid_core::smart_downloads::SmartDownloadsScanner;
use tuxmaid_gui::views::downloads::SmartDownloadsViewState;
use tuxmaid_gui::views::duplicates::DuplicateFinderViewState;
use tuxmaid_gui::views::large_files::LargeFilesViewState;
use tuxmaid_gui::views::smart_clean::SmartCleanViewState;

/// The large file is kept small here (the script's size is a parameter); the default size the
/// script uses must stay above the interface's default minimum.
const LARGE_MIB_IN_TEST: u64 = 2;
const LARGE_MIB_DEFAULT: u64 = 520;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/vm/accept-fixtures.sh")
}

#[test]
fn every_acceptance_item_is_offered_with_default_settings() {
    const TEST_NAME: &str = "every_acceptance_item_is_offered_with_default_settings";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    for dir in [".local/share", ".local/state", ".config"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    let status = Command::new("sh")
        .arg(script())
        .env("TUXMAID_ACCEPT_FIXTURE_HOME", &home)
        .env("TUXMAID_ACCEPT_LARGE_MIB", LARGE_MIB_IN_TEST.to_string())
        .status()
        .expect("run the fixture script");
    assert!(status.success(), "the fixture script failed");

    // Smart Clean, default profile: the test cache and the thumbnails; pip and Chromium have
    // their own modules and must not be offered here (B1 must not delete B6/B7's data).
    let smart = SmartCleanViewState::default();
    assert_eq!(smart.profile, CleanupProfile::Safe);
    let scan = Scanner::default().scan(
        smart.profile,
        smart.include_trash,
        smart.include_system_temp,
        None,
        |_, _, _| {},
    );
    let offered = |path: &Path| scan.items.iter().any(|i| i.path.as_deref() == Some(path));
    assert!(
        offered(&home.join(".cache/tuxmaid-accept-cache")),
        "{:#?}",
        scan.items
    );
    assert!(scan
        .items
        .iter()
        .any(|i| i.category == CleanupCategory::Thumbnails));
    assert!(!offered(&home.join(".cache/pip")));
    assert!(!offered(&home.join(".cache/chromium")));

    // Project Purge, default roots (the home folder).
    let artifacts = ProjectPurgeManager::scan_projects(
        &ProjectPurgeManager::default_search_paths(),
        None,
        |_, _, _| {},
    );
    for artifact in [
        "Projects/demo-rust/target",
        "Projects/demo-node/node_modules",
    ] {
        let path = home.join(artifact);
        assert!(
            artifacts.iter().any(|a| Path::new(&a.path) == path),
            "{artifact} not offered: {artifacts:#?}"
        );
    }

    // Duplicate Finder, default folders and minimum size: exactly the two copies.
    let duplicates = DuplicateFinderViewState::default();
    let groups = DuplicateFinder::find_duplicates(
        &duplicates.search_paths,
        duplicates.min_size_bytes,
        None,
        |_, _, _| {},
    );
    let pair: Vec<PathBuf> = ["duplicate.bin", "duplicate-copy.bin"]
        .iter()
        .map(|name| home.join("Documents/accept").join(name))
        .collect();
    assert!(
        groups.iter().any(|group| {
            let mut files: Vec<PathBuf> = group.files.iter().map(PathBuf::from).collect();
            files.sort();
            let mut expected = pair.clone();
            expected.sort();
            files == expected
        }),
        "{groups:#?}"
    );

    // Large & Old Files: the script's default size is above the default minimum, and the file is
    // found at the size used here.
    let large = LargeFilesViewState::default();
    assert!(LARGE_MIB_DEFAULT * 1024 * 1024 > large.min_size_bytes);
    let files = LargeOldFileScanner::scan(
        &large.search_paths,
        LARGE_MIB_IN_TEST * 1024 * 1024 - 1,
        large.older_than_days,
        None,
        |_, _| {},
    );
    let large_old = home.join("Documents/accept/large-old.bin");
    assert!(
        files.iter().any(|f| Path::new(&f.path) == large_old),
        "{files:#?}"
    );

    // Smart Downloads, default age.
    let downloads = SmartDownloadsViewState::default();
    let report = SmartDownloadsScanner::scan(downloads.min_age_days, None);
    let installer = home.join("Downloads/accept-installer.deb");
    assert!(
        report
            .installers
            .iter()
            .chain(&report.archives)
            .any(|item| Path::new(&item.path) == installer),
        "accept-installer.deb not offered"
    );

    // Developer Storage: the pip cache, cleanable.
    let pip = home.join(".cache/pip");
    assert!(DeveloperStorageCenter::scan_storage(None)
        .iter()
        .any(|s| s.cleanable && s.path.as_deref().map(Path::new) == Some(pip.as_path())));

    // Browser Privacy: Chromium's Default profile with its cache; History is not a cache path.
    let reports = BrowserStorageInspector::inspect();
    let chromium = reports
        .iter()
        .find(|r| r.browser == "Chromium" && r.profile == "Default")
        .expect("the Chromium profile is listed");
    assert!(chromium
        .cache_paths
        .iter()
        .any(|c| Path::new(&c.path) == home.join(".cache/chromium/Default/Cache")));
    assert!(chromium
        .cache_paths
        .iter()
        .all(|c| !c.path.ends_with("History")));
}
