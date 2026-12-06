//! Comprehensive negative and end-to-end safety tests for sensitive user data protection,
//! dangling-symlink fail-closed behavior, Project Purge false-positive refusal, Browser Privacy
//! boundaries, Duplicate/LargeFile/SmartDownload/Scanner/Process safety.
//!
//! All tests that read or write under `HOME` run inside `isolated_home::run_in_child`, so the
//! real user's home directory is never touched.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use tuxmaid_core::browser_storage::BrowserStorageInspector;
use tuxmaid_core::cancellation::CancellationToken;
use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::config::Config;
use tuxmaid_core::duplicates::DuplicateFinder;
use tuxmaid_core::large_files::LargeOldFileScanner;
use tuxmaid_core::memory::{is_protected_process, MemoryService, PROTECTED_PROCESS_NAMES};
use tuxmaid_core::models::{
    CleanupAction, CleanupCategory, CleanupItem, CleanupProfile, RiskLevel,
};
use tuxmaid_core::operations::OperationService;
use tuxmaid_core::purge::ProjectPurgeManager;
use tuxmaid_core::recovery::RecoveryCenter;
use tuxmaid_core::reporting::AuditLogger;
use tuxmaid_core::safety::{PathSafety, PathSafetyError};
use tuxmaid_core::scan_utils::safe_user_scan_roots;
use tuxmaid_core::scanner::Scanner;
use tuxmaid_core::smart_downloads::SmartDownloadsScanner;
use tuxmaid_core::system::process_running;

#[test]
fn sensitive_credentials_and_bundles_are_rejected_across_all_validators() {
    const TEST_NAME: &str = "sensitive_credentials_and_bundles_are_rejected_across_all_validators";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    // Credentials, keys, mail, browser profiles and sandboxed application state.
    let protected_roots = [
        ".ssh/id_ed25519",
        ".gnupg/private-keys-v1.d/key",
        ".aws/credentials",
        ".kube/config",
        ".docker/config.json",
        ".azure/accessTokens.json",
        ".gcloud/credentials.db",
        ".config/gcloud/credentials.db",
        ".terraform.d/credentials.tfrc.json",
        ".password-store/bank.gpg",
        ".local/share/keyrings/login.keyring",
        ".1password/agent.sock",
        ".bitwarden/data.json",
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".git-credentials",
        ".vault-token",
        ".mozilla/firefox/abcd.default/logins.json",
        ".thunderbird/abcd.default/ImapMail/inbox",
        ".local/share/evolution/mail/local/inbox",
        ".pki/nssdb/key4.db",
        ".var/app/org.signal.Signal/config/Signal/config.json",
        "snap/firefox/common/.mozilla/firefox/abcd.default/logins.json",
    ];
    // Credential stores recognised by name wherever they sit.
    let credential_files = [
        "Documents/Vault.kdbx",
        "Documents/certs/client.p12",
        "Desktop/office.ovpn",
        "Documents/backup/wallet.dat",
    ];

    for rel in protected_roots.iter().chain(credential_files.iter()) {
        let path = home.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture parent");
        }
        fs::write(&path, b"sensitive-secret").expect("create sensitive fixture");

        assert!(
            PathSafety::validate_analyzer_candidate(&path).is_err(),
            "analyzer must reject sensitive path {rel}"
        );
        assert!(
            PathSafety::validate_user_file_candidate(&path).is_err(),
            "user_file must reject sensitive path {rel}"
        );
    }
    for rel in protected_roots {
        assert!(
            PathSafety::default()
                .validate_deletion_path(home.join(rel))
                .is_err(),
            "deletion_path must reject sensitive path {rel}"
        );
    }
    // The fixture home sits below the shared temp root, which the deletion policy treats as a
    // temporary location. The same relative paths are therefore also checked below a home
    // outside it, where the policy resolves exactly as for a real account.
    isolated_home::with_lexical_home(|lexical| {
        for rel in protected_roots.iter().chain(credential_files.iter()) {
            assert!(
                PathSafety::default()
                    .validate_deletion_path(lexical.join(rel))
                    .is_err(),
                "deletion_path must reject sensitive path {rel} below a real home"
            );
        }
    });

    // Credential stores and files inside managed containers in Downloads or on the Desktop must
    // also be rejected as Trash/download candidates.
    for rel in [
        "Downloads/Shared.kdbx",
        "Downloads/client.pfx",
        "Desktop/Keys.kdbx",
        "Downloads/clone/.git/config",
        "Downloads/Old.vmwarevm/disk.vmdk",
    ] {
        let path = home.join(rel);
        fs::create_dir_all(path.parent().unwrap()).expect("fixture dir");
        fs::write(&path, b"secret").expect("fixture file");
        match PathSafety::validate_trash_candidate(&path) {
            Err(PathSafetyError::ProtectedBundle(_)) => {}
            other => panic!("trash candidate must reject {rel}, got {other:?}"),
        }
        if rel.starts_with("Downloads/") {
            match PathSafety::validate_download_candidate(&path) {
                Err(PathSafetyError::ProtectedBundle(_)) => {}
                other => panic!("download candidate must reject {rel}, got {other:?}"),
            }
        }
    }

    // safe_user_scan_roots must reject application data, credentials, caches, hidden folders,
    // VM bundles and version-control metadata.
    for dir_rel in [
        ".config/someapp",
        ".local/share/someapp",
        ".ssh",
        ".kube",
        ".cache/someapp",
        ".var/app/org.example.App",
        "snap/firefox",
        "VirtualBox VMs/Win11",
        "Documents/Old.vmwarevm",
        "Projects/repo/.git",
        "Projects/web/node_modules",
    ] {
        let dir = home.join(dir_rel);
        fs::create_dir_all(&dir).expect("create excluded dir");
        assert!(
            safe_user_scan_roots(&[dir]).is_empty(),
            "safe_user_scan_roots must reject {dir_rel}"
        );
    }
    // Positive control: an ordinary folder stays a scan root.
    assert_eq!(
        safe_user_scan_roots(&[home.join("Documents")]),
        vec![home.join("Documents")]
    );
}

#[test]
fn dangling_symlinks_on_audit_trash_and_config_fail_closed() {
    const TEST_NAME: &str = "dangling_symlinks_on_audit_trash_and_config_fail_closed";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();

    // 1. Dangling symlink at audit log file fails closed before any deletion.
    let log_dir = home.join(".local/state/tuxmaid");
    fs::create_dir_all(&log_dir).expect("log dir");
    let log_file = log_dir.join("operations.jsonl");
    symlink(home.join("nonexistent-target.jsonl"), &log_file).expect("dangling log symlink");
    let logger = AuditLogger::default();
    assert_eq!(
        logger.log_file, log_file,
        "the audit log lives in $XDG_STATE_HOME/tuxmaid"
    );
    assert!(
        logger.ensure_audit_safe().is_err(),
        "dangling symlink at operations.jsonl must fail ensure_audit_safe"
    );

    let cache_dir = home.join(".cache/com.example.safe");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let payload = cache_dir.join("cache.bin");
    fs::write(&payload, vec![1u8; 4096]).expect("cache payload");
    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "safe",
        Some(cache_dir.clone()),
        4096,
        RiskLevel::Safe,
        "cache",
        CleanupAction::remove_path(),
    );
    let err = Cleaner::default()
        .execute(std::slice::from_ref(&item), true, false, |_, _, _, _| {})
        .expect_err("cleanup must abort when audit log is a dangling symlink");
    assert!(!err.is_empty());
    assert!(
        payload.exists(),
        "cache payload must survive when audit log safety check fails"
    );
    assert!(
        !home.join("nonexistent-target.jsonl").exists(),
        "nothing may be written through the dangling log link"
    );

    // 1b. A log directory that is itself a link to a real directory fails closed too.
    fs::remove_file(&log_file).expect("remove dangling log symlink");
    fs::remove_dir(&log_dir).expect("remove log dir");
    let elsewhere_logs = home.join("elsewhere-logs");
    fs::create_dir_all(&elsewhere_logs).expect("elsewhere logs");
    symlink(&elsewhere_logs, &log_dir).expect("log dir symlink");
    let err = Cleaner::default()
        .execute(std::slice::from_ref(&item), true, false, |_, _, _, _| {})
        .expect_err("cleanup must abort when the audit folder is a link");
    assert!(!err.is_empty());
    assert!(payload.exists());
    assert!(fs::read_dir(&elsewhere_logs).unwrap().next().is_none());
    fs::remove_file(&log_dir).expect("remove log dir symlink");

    // 2. Dangling symlink at the home Trash fails closed.
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    symlink(
        home.join("nonexistent-trash-dir"),
        home.join(".local/share/Trash"),
    )
    .expect("dangling trash link");
    let downloads = home.join("Downloads");
    fs::create_dir_all(&downloads).expect("downloads");
    let dl = downloads.join("sample.deb");
    fs::write(&dl, b"deb").expect("dl");
    let trash_err = Cleaner::default()
        .move_reviewed_item_to_trash(&dl, |p| PathSafety::validate_download_candidate(p), None)
        .expect_err("dangling symlink at the Trash must fail closed");
    assert!(!trash_err.is_empty());
    assert!(
        dl.exists(),
        "source must survive when the Trash is a dangling symlink"
    );
    assert!(
        !home.join("nonexistent-trash-dir").exists(),
        "no Trash may be created through the dangling link"
    );

    // 3. Dangling symlink at ~/.config/tuxmaid fails closed.
    fs::create_dir_all(home.join(".config")).expect("config parent");
    symlink(
        home.join("nonexistent-config-dir"),
        home.join(".config/tuxmaid"),
    )
    .expect("dangling config dir symlink");
    let config = Config::default();
    assert_eq!(config.config_dir, home.join(".config/tuxmaid"));
    assert!(
        config.ensure_config_dir().is_err(),
        "dangling symlink at ~/.config/tuxmaid must fail closed"
    );
    assert!(!home.join("nonexistent-config-dir").exists());
}

#[test]
fn deletion_safety_rejects_allowed_root_removal_and_empty_profile_name() {
    const TEST_NAME: &str = "deletion_safety_rejects_allowed_root_removal_and_empty_profile_name";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let caches = home.join(".cache");
    fs::create_dir_all(&caches).expect("caches");
    let keep = caches.join("keep.txt");
    fs::write(&keep, b"data").expect("keep");

    // Removing the entire cache home itself via RemovePath must be refused.
    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "Caches root",
        Some(caches.clone()),
        4,
        RiskLevel::Safe,
        "root",
        CleanupAction::remove_path(),
    );
    let result = Cleaner::default()
        .execute(&[item], true, false, |_, _, _, _| {})
        .expect("returns report");
    assert_eq!(result.failed, 1);
    assert!(
        caches.is_dir(),
        "allowed root directory itself must survive"
    );
    assert!(keep.is_file());

    // Chromium profile validation must reject trailing-space "Profile " with no digits.
    let safety = PathSafety::default();
    assert!(
        safety
            .validate_deletion_path(home.join(".config/google-chrome/Profile /Cache"))
            .is_err(),
        "empty profile suffix must be rejected"
    );
    assert!(
        safety
            .validate_deletion_path(home.join(".config/google-chrome/Profile 2/Cache"))
            .is_ok(),
        "valid numbered profile cache must be accepted"
    );
    // The same decisions below a home outside the shared temp root.
    isolated_home::with_lexical_home(|lexical| {
        let safety = PathSafety::default();
        for refused in [
            ".config/google-chrome/Profile /Cache",
            ".config/google-chrome/Profile 2x/Cache",
            ".config/google-chrome/Default/Cookies",
            ".config/someapp/Cache",
        ] {
            assert!(
                safety
                    .validate_deletion_path(lexical.join(refused))
                    .is_err(),
                "{refused} must be rejected"
            );
        }
        for accepted in [
            ".config/google-chrome/Profile 2/Cache",
            ".config/Code/CachedData/abc",
            ".cache/some-app/blob",
        ] {
            assert!(
                safety
                    .validate_deletion_path(lexical.join(accepted))
                    .is_ok(),
                "{accepted} must be accepted"
            );
        }
    });

    // Unset HOME and XDG bases yield no cleanup roots rather than a guessed location.
    let variables = [
        "HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
    ];
    let previous: Vec<_> = variables
        .iter()
        .map(|variable| (*variable, std::env::var_os(variable)))
        .collect();
    for variable in variables {
        std::env::remove_var(variable);
    }
    let empty_safety = PathSafety::default();
    assert!(
        empty_safety.allowed_roots.is_empty(),
        "{:?}",
        empty_safety.allowed_roots
    );
    for (variable, value) in previous {
        if let Some(value) = value {
            std::env::set_var(variable, value);
        }
    }
}

#[test]
fn move_reviewed_item_to_trash_checks_nested_whitelist_and_audits_real_size() {
    const TEST_NAME: &str =
        "move_reviewed_item_to_trash_checks_nested_whitelist_and_audits_real_size";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    let config = Config::default();
    config
        .add_rule(&format!("{}/Projects/*/secret.key", home.display()))
        .expect("add whitelist rule");

    let project_dir = home.join("Projects/demo");
    fs::create_dir_all(project_dir.join("nested")).expect("project dir");
    let secret = project_dir.join("secret.key");
    fs::write(&secret, b"top-secret").expect("secret");

    let err = Cleaner::default()
        .move_analyzer_item_to_trash(&project_dir, None)
        .expect_err("directory with whitelisted descendant must not move to Trash");
    assert!(err.contains("protected"), "unexpected error: {err}");
    assert!(secret.exists());

    // Now test moving a normal file with estimated_bytes: None records real bytes in audit log.
    let doc = home.join("Documents/archive.bin");
    fs::create_dir_all(doc.parent().unwrap()).expect("docs");
    fs::write(&doc, vec![0xAAu8; 8192]).expect("write archive");
    let trash_dest = Cleaner::default()
        .move_analyzer_item_to_trash(&doc, None)
        .expect("normal file moves to Trash");
    assert!(!doc.exists());
    assert!(trash_dest.exists());
    assert_eq!(
        trash_dest,
        home.join(".local/share/Trash/files/archive.bin"),
        "the item must land in the freedesktop home Trash"
    );

    let records = AuditLogger::default().read_history(5);
    let record = records.first().expect("audit record");
    assert!(
        record.processed_estimated_bytes >= 8192,
        "audit record must capture real size before move, got {}",
        record.processed_estimated_bytes
    );
}

#[test]
fn browser_privacy_protects_persistent_data_and_only_cleans_disposable_caches() {
    const TEST_NAME: &str =
        "browser_privacy_protects_persistent_data_and_only_cleans_disposable_caches";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();

    // Chromium keeps its profile below the config home and its disk cache below the cache home.
    let chrome_profile = home.join(".config/chromium/Default");
    let cache_dir = chrome_profile.join("GPUCache");
    fs::create_dir_all(&cache_dir).expect("profile cache");
    fs::write(cache_dir.join("data_0"), vec![1u8; 4096]).expect("profile cache entry");
    let disk_cache = home.join(".cache/chromium/Default/Cache");
    fs::create_dir_all(disk_cache.join("Cache_Data")).expect("disk cache");
    fs::write(disk_cache.join("Cache_Data/entry.bin"), vec![1u8; 4096]).expect("disk cache entry");

    let cookies = chrome_profile.join("Cookies");
    let login_data = chrome_profile.join("Login Data");
    let history = chrome_profile.join("History");
    let local_storage = chrome_profile.join("Local Storage");
    fs::create_dir_all(&local_storage).expect("local storage");
    fs::write(&cookies, b"session-cookie-secret").expect("cookies");
    fs::write(&login_data, b"encrypted-passwords").expect("login data");
    fs::write(&history, b"browsing-history").expect("history");
    fs::write(local_storage.join("data.ldb"), b"site-state").expect("local storage file");

    let ff_cache = home.join(".cache/mozilla/firefox/test.default/cache2");
    let ff_support = home.join(".mozilla/firefox/test.default");
    fs::create_dir_all(&ff_cache).expect("ff cache");
    fs::create_dir_all(&ff_support).expect("ff support");
    fs::write(ff_cache.join("cached.bin"), vec![2u8; 2048]).expect("ff cache file");
    fs::write(ff_support.join("cookies.sqlite"), b"ff-cookies").expect("ff cookies");
    fs::write(ff_support.join("key4.db"), b"ff-keys").expect("ff keys");
    fs::write(ff_support.join("logins.json"), b"ff-logins").expect("ff logins");

    let reports = BrowserStorageInspector::inspect();
    let chromium_report = reports
        .iter()
        .find(|r| r.browser == "Chromium")
        .expect("Chromium report");
    assert!(chromium_report.cache_bytes >= 8192);
    assert!(chromium_report.persistent_bytes > 0);
    let chromium_caches: Vec<&str> = chromium_report
        .cache_paths
        .iter()
        .map(|p| p.path.as_str())
        .collect();
    assert!(chromium_caches.contains(&cache_dir.to_str().unwrap()));
    assert!(chromium_caches.contains(&disk_cache.to_str().unwrap()));
    assert!(
        !chromium_report
            .cache_paths
            .iter()
            .any(|p| p.path.contains("Cookies")
                || p.path.contains("Login Data")
                || p.path.contains("History")
                || p.path.contains("Local Storage")),
        "persistent files must never appear in cache_paths"
    );

    let ff_report = reports
        .iter()
        .find(|r| r.browser == "Firefox")
        .expect("Firefox report");
    assert!(ff_report.persistent_bytes > 0);
    assert!(ff_report
        .persistent_paths
        .iter()
        .any(|p| p.ends_with("cookies.sqlite")));
    assert_eq!(
        ff_report
            .cache_paths
            .iter()
            .map(|p| p.path.as_str())
            .collect::<Vec<_>>(),
        vec![ff_cache.to_str().unwrap()]
    );

    let service = OperationService::new();
    for forbidden in [
        &cookies,
        &login_data,
        &history,
        &local_storage,
        &chrome_profile,
        &ff_support,
        &ff_support.join("cookies.sqlite"),
    ] {
        assert!(
            BrowserStorageInspector::validate_cache_path(forbidden).is_err(),
            "validate_cache_path must reject {}",
            forbidden.display()
        );
        assert!(
            service
                .stage_browser_caches(vec![forbidden.clone()])
                .is_err(),
            "stage_browser_caches must reject {}",
            forbidden.display()
        );
    }

    if !chromium_report.is_running {
        let staged = service
            .stage_browser_caches(vec![cache_dir.clone(), disk_cache.clone()])
            .expect("stage Chromium caches");
        let report = service
            .execute(staged, false)
            .expect("clean Chromium caches");
        assert_eq!(report.failed, 0, "{:?}", report.details);
        for cleaned in [&cache_dir, &disk_cache] {
            assert!(cleaned.is_dir(), "the cache folder itself remains");
            assert!(
                fs::read_dir(cleaned).unwrap().next().is_none(),
                "cache contents are cleaned: {}",
                cleaned.display()
            );
        }
    }

    // All persistent browser data must remain byte-for-byte untouched.
    assert_eq!(fs::read(&cookies).unwrap(), b"session-cookie-secret");
    assert_eq!(fs::read(&login_data).unwrap(), b"encrypted-passwords");
    assert_eq!(fs::read(&history).unwrap(), b"browsing-history");
    assert_eq!(
        fs::read(local_storage.join("data.ldb")).unwrap(),
        b"site-state"
    );
    assert_eq!(
        fs::read(ff_support.join("cookies.sqlite")).unwrap(),
        b"ff-cookies"
    );
    assert_eq!(fs::read(ff_support.join("key4.db")).unwrap(), b"ff-keys");
    assert_eq!(
        fs::read(ff_support.join("logins.json")).unwrap(),
        b"ff-logins"
    );
    assert!(
        ff_cache.join("cached.bin").is_file(),
        "only the reviewed caches are cleaned"
    );
}

#[test]
fn project_purge_rejects_false_positives_and_restores_valid_artifacts() {
    const TEST_NAME: &str = "project_purge_rejects_false_positives_and_restores_valid_artifacts";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    fs::create_dir_all(home.join(".local/share")).expect("data home");

    // 1. Even if a marker sits in $HOME itself, ~/Documents/build must NEVER be treated as a project artifact.
    fs::write(home.join("package.json"), b"{}").expect("home package.json");
    let docs_build = home.join("Documents/build");
    fs::create_dir_all(&docs_build).expect("docs build");
    fs::write(docs_build.join("important.docx"), b"work").expect("important doc");

    // 2. A git repo with a docs/build folder (and NO compatible build marker in docs/) must NOT be flagged.
    let git_repo = home.join("Projects/my-book");
    fs::create_dir_all(git_repo.join(".git")).expect(".git");
    let repo_docs_build = git_repo.join("docs/build");
    fs::create_dir_all(&repo_docs_build).expect("docs/build");
    fs::write(repo_docs_build.join("chapter1.md"), b"source").expect("chapter");

    // 3. A sensitive dotdir ~/.ssh/repo/target with Cargo.toml must be rejected.
    let ssh_proj = home.join(".ssh/repo");
    fs::create_dir_all(ssh_proj.join("target")).expect("ssh target");
    fs::write(ssh_proj.join("Cargo.toml"), b"[package]\n").expect("cargo toml");
    fs::write(ssh_proj.join("target/bin"), b"x").expect("bin");
    assert!(ProjectPurgeManager::validate_project_artifact(&ssh_proj.join("target")).is_err());

    // 3b. A project inside application data is never purged either.
    let config_proj = home.join(".config/someapp/plugin");
    fs::create_dir_all(config_proj.join("target")).expect("config target");
    fs::write(config_proj.join("Cargo.toml"), b"[package]\n").expect("cargo toml");
    fs::write(config_proj.join("target/bin"), b"x").expect("bin");
    match ProjectPurgeManager::validate_project_artifact(&config_proj.join("target")) {
        Err(PathSafetyError::ProtectedApplicationData(_)) => {}
        other => panic!("a project inside application data must be refused, got {other:?}"),
    }

    // 4. A real Cargo project with Cargo.toml + target + src/main.rs IS discovered and safely purged.
    let rust_proj = home.join("Projects/real-app");
    fs::create_dir_all(rust_proj.join("src")).expect("src");
    fs::write(rust_proj.join("src/main.rs"), b"fn main() {}").expect("main.rs");
    fs::write(
        rust_proj.join("Cargo.toml"),
        b"[package]\nname=\"real-app\"\n",
    )
    .expect("Cargo.toml");
    let rust_target = rust_proj.join("target");
    fs::create_dir_all(&rust_target).expect("target");
    fs::write(rust_target.join("debug.bin"), vec![9u8; 4096]).expect("debug bin");

    let discovered =
        ProjectPurgeManager::scan_projects(std::slice::from_ref(&home), None, |_, _, _| {});
    let found_paths: Vec<&str> = discovered.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(
        found_paths,
        vec![rust_target.to_string_lossy().as_ref()],
        "only the genuine Cargo target should be discovered, got {found_paths:?}"
    );

    let service = OperationService::new();
    let staged = service.stage_purge(discovered).expect("stage purge");
    let report = service.execute(staged, false).expect("execute purge");
    assert_eq!(report.failed, 0);
    assert!(!rust_target.exists(), "target moved to Trash");
    assert!(
        rust_proj.join("src/main.rs").is_file(),
        "project source code must remain intact"
    );

    // Verify Trash recovery restores target completely.
    let restorable = RecoveryCenter::list_restorable(10);
    let entry = restorable
        .iter()
        .find(|item| Path::new(&item.original_path) == rust_target)
        .expect("restorable purge entry");
    assert!(entry.exists_in_trash);
    assert_eq!(
        Path::new(&entry.trash_path),
        home.join(".local/share/Trash/files/target")
    );
    RecoveryCenter::restore(Path::new(&entry.trash_path), &rust_target).expect("restore target");
    assert!(rust_target.join("debug.bin").is_file());
    assert!(!home
        .join(".local/share/Trash/info/target.trashinfo")
        .exists());
}

#[test]
fn duplicates_large_files_and_downloads_enforce_safety_rules() {
    const TEST_NAME: &str = "duplicates_large_files_and_downloads_enforce_safety_rules";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    let docs = home.join("Documents");
    let downloads = home.join("Downloads");
    fs::create_dir_all(&docs).expect("docs");
    fs::create_dir_all(&downloads).expect("downloads");

    // Zero-byte files must never be reported as duplicates even when min_size == 0.
    fs::write(docs.join("__init__.py"), b"").expect("empty 1");
    fs::write(downloads.join("__init__.py"), b"").expect("empty 2");

    // Hardlinks to the same inode must not be reported as duplicates.
    let hl_a = docs.join("hardlink_a.bin");
    let hl_b = docs.join("hardlink_b.bin");
    fs::write(&hl_a, vec![0x55u8; 4096]).expect("hl_a");
    fs::hard_link(&hl_a, &hl_b).expect("hl_b");

    // Real duplicate pair (5 KB, identical) vs prefix-only collision (same first 4KB, different tail).
    let mut payload_a = vec![0x11u8; 5000];
    let payload_b = payload_a.clone();
    let mut payload_c = payload_a.clone();
    payload_c[4500] = 0x99;
    let dup1 = docs.join("copy1.dat");
    let dup2 = downloads.join("copy2.dat");
    let near = docs.join("near.dat");
    fs::write(&dup1, &payload_a).expect("dup1");
    fs::write(&dup2, &payload_b).expect("dup2");
    fs::write(&near, &payload_c).expect("near");
    payload_a.clear();

    // Whitelisted duplicate pair & large file & download must be skipped.
    let protected_dir = docs.join("Protected");
    fs::create_dir_all(&protected_dir).expect("protected dir");
    let prot1 = protected_dir.join("p1.dat");
    let prot2 = protected_dir.join("p2.dat");
    fs::write(&prot1, vec![0x77u8; 8192]).expect("prot1");
    fs::write(&prot2, vec![0x77u8; 8192]).expect("prot2");
    let wl_dl = downloads.join("protected.deb");
    fs::write(&wl_dl, vec![0x33u8; 4096]).expect("wl_dl");

    let config = Config::default();
    config
        .add_rule(&format!("{}/*", protected_dir.display()))
        .expect("add protected dir rule");
    config
        .add_rule(&wl_dl.to_string_lossy())
        .expect("add protected dl rule");

    let groups =
        DuplicateFinder::find_duplicates(&[docs.clone(), downloads.clone()], 0, None, |_, _, _| {});
    assert_eq!(
        groups.len(),
        1,
        "only the unprotected real pair matches: {groups:?}"
    );
    assert_eq!(groups[0].files.len(), 2);
    assert!(!groups[0]
        .files
        .contains(&near.to_string_lossy().to_string()));

    // Execution-time surviving-copy check: if copy1 disappears after staging, trashing copy2 fails closed.
    let service = OperationService::new();
    let staged = service
        .stage_duplicate_trash(&groups, vec![dup2.clone()])
        .expect("stage copy2");
    fs::remove_file(&dup1).expect("simulate copy1 disappearing before execute");
    // The opt-in is given, so the refusal below can only come from the surviving-copy check.
    let err = service
        .execute(staged, true)
        .expect_err("must refuse when no surviving copy remains at execution");
    assert!(err.contains("surviving copy"), "unexpected error: {err}");
    assert!(dup2.is_file(), "copy2 must be preserved when refused");

    // Large files must omit whitelisted files.
    let large = LargeOldFileScanner::scan(&[docs], 4096, None, None, |_, _| {});
    assert!(!large.iter().any(|f| f.path.contains("Protected")));

    // Smart Downloads must omit whitelisted files and symlinks.
    let normal_incomplete = downloads.join("pending.crdownload");
    fs::write(&normal_incomplete, b"part").expect("crdownload");
    // A partial download is only offered once it is old enough not to be in progress.
    fs::File::options()
        .write(true)
        .open(&normal_incomplete)
        .and_then(|file| {
            file.set_modified(
                std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400),
            )
        })
        .expect("age the partial download");
    let sym_incomplete = downloads.join("link.crdownload");
    symlink(&normal_incomplete, &sym_incomplete).expect("symlink");
    let dl_report = SmartDownloadsScanner::scan(0, None);
    assert!(!dl_report
        .installers
        .iter()
        .any(|i| i.path == wl_dl.to_string_lossy()));
    assert_eq!(dl_report.incomplete.len(), 1);
    assert_eq!(dl_report.incomplete[0].name, "pending.crdownload");

    // Cancelled duplicate scan returns empty.
    let token = CancellationToken::new();
    token.cancel();
    assert!(
        DuplicateFinder::find_duplicates(&[downloads], 1, Some(&token), |_, _, _| {}).is_empty()
    );
}

#[test]
fn scanner_and_dry_run_protect_stateful_and_whitelisted_caches() {
    const TEST_NAME: &str = "scanner_and_dry_run_protect_stateful_and_whitelisted_caches";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let caches = home.join(".cache");
    fs::create_dir_all(&caches).expect("caches");
    // Caches that hold state (password manager, mail) and TuxMaid's own are never swept.
    let keepass_cache = caches.join("keepassxc");
    let mail_cache = caches.join("evolution");
    let own_cache = caches.join("tuxmaid");
    let third_party = caches.join("com.example.tool");
    let whitelisted = caches.join("com.example.keep");
    for dir in [
        &keepass_cache,
        &mail_cache,
        &own_cache,
        &third_party,
        &whitelisted,
    ] {
        fs::create_dir_all(dir).expect("cache subdir");
        fs::write(dir.join("blob.bin"), vec![4u8; 4096]).expect("blob");
    }

    let tuxmaid_state = home.join(".local/state/tuxmaid");
    fs::create_dir_all(&tuxmaid_state).expect("tuxmaid state");
    fs::write(
        tuxmaid_state.join("operations.jsonl"),
        vec![0u8; 600 * 1024],
    )
    .expect("big log");

    Config::default()
        .add_rule(&whitelisted.to_string_lossy())
        .expect("whitelist");

    let scanner = Scanner::default();
    let result = scanner.scan(CleanupProfile::Safe, false, false, None, |_, _, _| {});
    assert!(result.is_complete(), "scan issues: {:?}", result.issues);
    assert!(result
        .items
        .iter()
        .any(|i| i.path.as_ref() == Some(&third_party)));
    for excluded in [&keepass_cache, &mail_cache, &own_cache, &whitelisted] {
        assert!(
            !result
                .items
                .iter()
                .any(|i| i.path.as_ref() == Some(excluded)),
            "{} must not be offered",
            excluded.display()
        );
    }
    for own in [
        home.join(".local/state/tuxmaid"),
        home.join(".config/tuxmaid"),
    ] {
        assert!(
            !result
                .items
                .iter()
                .any(|i| i.path.as_ref().is_some_and(|path| path.starts_with(&own))),
            "TuxMaid's own data must never be offered: {}",
            own.display()
        );
    }

    // Dry run must mutate nothing.
    let dry = Cleaner::default()
        .execute(&result.items, false, false, |_, _, _, _| {})
        .expect("dry run");
    assert_eq!(dry.skipped, result.items.len());
    assert!(third_party.join("blob.bin").is_file());

    // Cancelled scan must not report complete.
    let token = CancellationToken::new();
    token.cancel();
    let cancelled = scanner.scan(
        CleanupProfile::Safe,
        false,
        false,
        Some(&token),
        |_, _, _| {},
    );
    assert!(!cancelled.is_complete());
    assert_eq!(cancelled.status, "cancelled");
}

#[test]
fn memory_safety_protects_critical_daemons_and_detects_pid_reuse() {
    let memory = MemoryService::new();
    let names: std::collections::HashSet<&'static str> =
        PROTECTED_PROCESS_NAMES.iter().copied().collect();

    // A disposable child whose kernel name is a protected session daemon's name. Running
    // `/bin/sleep` through a link named `gpg-agent` gives the process that `comm`.
    let fixture = isolated_home::tempdir_outside_inherited_home("tuxmaid-protected-name-");
    let disguised = fixture.path().join("gpg-agent");
    symlink("/bin/sleep", &disguised).expect("protected-name link");
    // `arg0` keeps multicall builds (uutils, busybox) dispatching to `sleep`; the kernel name
    // still comes from the link that was executed.
    let mut protected_child = Command::new(&disguised)
        .arg0("sleep")
        .arg("30")
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn protected-name child");
    let protected_pid = protected_child.id();
    let protected_start = start_ticks(protected_pid);

    let processes = memory.snapshot();
    for proc_info in &processes {
        if is_protected_process(&names, &proc_info.name, &proc_info.executable) {
            assert!(
                proc_info.is_protected,
                "{} must be marked protected",
                proc_info.name
            );
            assert!(OperationService::new()
                .stage_process(proc_info.clone(), true)
                .is_err());
        }
    }
    let snapshot_entry = processes.iter().find(|p| p.pid == protected_pid);
    if let Some(entry) = snapshot_entry {
        assert!(entry.is_protected, "the disguised child must be protected");
    }

    // Even with its exact reviewed identity, a protected process is never signalled.
    let error = memory
        .terminate_process_checked(protected_pid, Some(protected_start), None, true)
        .expect_err("a protected process must never receive SIGKILL");
    assert!(error.contains("protected"), "unexpected error: {error}");
    assert!(
        protected_child.try_wait().expect("poll child").is_none(),
        "a refused SIGKILL must leave the protected child running"
    );
    let _ = protected_child.kill();
    let _ = protected_child.wait();

    // Spawn a disposable child and simulate PID reuse via mismatched start_time.
    let mut child = Command::new("/bin/sleep")
        .arg("30")
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let pid = child.id();
    let real_start = start_ticks(pid);

    let err = memory
        .terminate_process_checked(pid, Some(real_start.wrapping_add(1)), None, true)
        .expect_err("mismatched start_time must block SIGKILL on PID reuse");
    assert!(err.contains("recycled"), "unexpected error: {err}");
    // A missing reviewed identity is refused as well, never treated as "any process".
    let err = memory
        .terminate_process_checked(pid, None, None, true)
        .expect_err("an incomplete identity must block SIGKILL");
    assert!(err.contains("incomplete"), "unexpected error: {err}");
    assert!(
        child.try_wait().expect("poll child").is_none(),
        "rejected SIGKILL must leave child running"
    );

    // Unrelated command names must not false-match `process_running`.
    assert!(!process_running("tuxmaid_nonexistent_browser_xyz"));

    let _ = child.kill();
    let _ = child.wait();
}

/// The kernel start time of `pid` in clock ticks: field 22 of `/proc/<pid>/stat`, read after the
/// parenthesised command name, which may itself contain spaces.
fn start_ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).expect("read child stat");
    let after_comm = &stat[stat.rfind(')').expect("stat command name") + 1..];
    after_comm
        .split_whitespace()
        .nth(19)
        .expect("stat start time field")
        .parse()
        .expect("numeric start time")
}
