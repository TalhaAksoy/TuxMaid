//! Path-safety and filesystem-mutation regressions.
//!
//! The Trash candidate case creates a fixture below `HOME`, so it re-executes itself in a child
//! process with a disposable `HOME`. The parent process never changes its environment, which keeps
//! the inherited home untouched and avoids races with the other tests in this binary. Every fixture
//! is allocated through the same checked temp base, so no case creates state below the inherited
//! home even when the inherited `TMPDIR` resolves inside it.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tuxmaid_core::config::Config;
use tuxmaid_core::fs_ops::{remove_validated_path, rename_exclusive};
use tuxmaid_core::memory::MemoryService;
use tuxmaid_core::safety::{manual_cache_allowed, PathSafety, PathSafetyError};

#[test]
fn test_hard_blocked_roots() {
    let safety = PathSafety::default();
    for blocked in &[
        "/", "/bin", "/sbin", "/usr", "/etc", "/var", "/boot", "/home", "/root", "/proc", "/sys",
        "/dev", "/run", "/opt", "/lib", "/lib64", "/tmp", "/var/tmp", "/var/lib", "/var/log",
    ] {
        // The hard block itself must refuse these roots, not the later allowlist check.
        match safety.validate_deletion_path(blocked) {
            Err(PathSafetyError::ProtectedPath(path)) => assert_eq!(path, PathBuf::from(blocked)),
            other => panic!("Expected {blocked} to be hard-blocked, got {other:?}"),
        }
    }
}

#[test]
fn test_path_traversal_rejection() {
    let safety = PathSafety::default();
    let res = safety.validate_deletion_path("/home/test/.cache/../../etc/passwd");
    assert!(res.is_err());
    match res {
        Err(PathSafetyError::EmptyOrSuspicious(msg)) => {
            assert!(msg.contains("parent traversal"));
        }
        other => panic!("Expected EmptyOrSuspicious, got {:?}", other),
    }
}

#[test]
fn test_symlink_ancestor_rejection() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-safety-");
    let canonical = temp.path().canonicalize().unwrap();
    let real_dir = canonical.join("real_target");
    fs::create_dir_all(&real_dir).unwrap();

    let symlink_dir = canonical.join("symlink_ancestor");
    std::os::unix::fs::symlink(&real_dir, &symlink_dir).unwrap();

    let nested_file = symlink_dir.join("payload.txt");
    File::create(&nested_file).unwrap();

    let res = PathSafety::reject_symlink_ancestors(&nested_file);
    assert!(res.is_err(), "Expected symlink ancestor to be rejected");
}

#[test]
fn test_whitelist_protection() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-safety-");
    let canonical = temp.path().canonicalize().unwrap();
    let config_dir = canonical.join(".config/tuxmaid");
    fs::create_dir_all(&config_dir).unwrap();

    let whitelist_file = config_dir.join("whitelist");
    let mut f = File::create(&whitelist_file).unwrap();
    writeln!(f, "/home/test/ProtectedDir").unwrap();
    writeln!(f, "*.secret").unwrap();

    let config = Config {
        config_dir: config_dir.clone(),
        whitelist_path: whitelist_file,
        settings_path: config_dir.join("settings.json"),
    };

    assert!(config
        .is_protected(&PathBuf::from("/home/test/ProtectedDir/data.txt"))
        .unwrap());
    assert!(config
        .is_protected(&PathBuf::from("/any/path/file.secret"))
        .unwrap());
    assert!(!config
        .is_protected(&PathBuf::from("/home/test/OtherDir/normal.txt"))
        .unwrap());
}

#[test]
fn unreadable_policy_fails_closed_instead_of_becoming_empty() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-policy-");
    let canonical = temp.path().canonicalize().unwrap();
    let config_dir = canonical.join(".config/tuxmaid");
    fs::create_dir_all(&config_dir).unwrap();

    // A dangling symlink is a policy file that cannot be read. Treating it as "no rules" would
    // let every path look unprotected, so the policy lookup must report the failure instead.
    let whitelist_file = config_dir.join("whitelist");
    std::os::unix::fs::symlink(canonical.join("missing-whitelist"), &whitelist_file).unwrap();

    let config = Config {
        config_dir: config_dir.clone(),
        whitelist_path: whitelist_file.clone(),
        settings_path: config_dir.join("settings.json"),
    };

    match config.patterns(true) {
        Err(PathSafetyError::SymlinkedAncestor(rejected)) => {
            assert_eq!(rejected, whitelist_file)
        }
        other => panic!("expected an unreadable policy to fail closed, got {other:?}"),
    }
    assert!(
        config.is_protected(&canonical.join("cache/item")).is_err(),
        "a protection lookup must not succeed while the policy cannot be read"
    );
}

#[test]
fn missing_policy_with_symlinked_ancestor_fails_closed() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-policy-ancestor-");
    let canonical = temp.path().canonicalize().unwrap();

    // The policy file is absent below a symlinked parent. Accepting that absence would report an
    // empty policy even though the real policy location is hidden behind the symlink.
    let real_config = canonical.join("real-config");
    fs::create_dir_all(&real_config).unwrap();
    let linked_config = canonical.join("linked-config");
    std::os::unix::fs::symlink(&real_config, &linked_config).unwrap();

    let config = Config {
        config_dir: linked_config.clone(),
        whitelist_path: linked_config.join("whitelist"),
        settings_path: linked_config.join("settings.json"),
    };

    match config.patterns(true) {
        Err(PathSafetyError::SymlinkedAncestor(rejected)) => assert_eq!(rejected, linked_config),
        other => panic!(
            "expected a missing policy below a symlinked ancestor to fail closed, got {other:?}"
        ),
    }
    assert!(
        config
            .is_protected(&canonical.join("cache/item"))
            .is_err(),
        "a protection lookup must not report a missing policy as empty through a symlinked ancestor"
    );

    // A policy file that is genuinely absent below real directories still means "no rules".
    let missing_config = canonical.join("missing-config");
    let missing = Config {
        config_dir: missing_config.clone(),
        whitelist_path: missing_config.join("whitelist"),
        settings_path: missing_config.join("settings.json"),
    };
    assert!(
        missing
            .patterns(true)
            .expect("a genuinely missing policy is valid")
            .is_empty(),
        "a missing policy below real directories must stay valid"
    );
    assert!(
        !missing
            .is_protected(&canonical.join("cache/item"))
            .expect("a genuinely missing policy must not fail the lookup"),
        "a genuinely missing policy must not protect the fixture path"
    );
}

/// Write a fixture file, creating its parent directories.
fn write_fixture(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture parent directory");
    fs::write(path, bytes).expect("fixture file");
}

#[test]
fn test_analyzer_candidate_validation() {
    const TEST_NAME: &str = "test_analyzer_candidate_validation";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    // Every refused location exists, so each refusal below comes from the policy and never from
    // the ownership lookup that a missing path would also fail.
    for anchor in [
        "Desktop",
        "Downloads",
        "Documents",
        "Pictures",
        ".local",
        ".local/bin",
        ".cache",
    ] {
        fs::create_dir_all(home.join(anchor)).expect("anchor fixture");
    }

    // Home root itself is rejected.
    assert!(PathSafety::validate_analyzer_candidate(&home).is_err());

    // User directories and well-known top-level folders are anchors: never a target as a whole.
    for anchor in [
        "Desktop",
        "Downloads",
        "Documents",
        "Pictures",
        ".local",
        ".local/bin",
        ".cache",
    ] {
        match PathSafety::validate_analyzer_candidate(home.join(anchor)) {
            Err(PathSafetyError::ProtectedHomeAnchor(_)) => {}
            other => panic!("{anchor} must be a protected anchor, got {other:?}"),
        }
    }

    // Application settings, data and state below the XDG bases are never analyzer targets.
    for app_data in [
        ".config/someapp/settings.ini",
        ".local/share/someapp/library.db",
        ".local/state/someapp/history",
        ".mozilla/firefox/profile.default/places.sqlite",
        ".var/app/org.example.App/data/state",
        "snap/firefox/common/state",
    ] {
        let path = home.join(app_data);
        write_fixture(&path, b"application data");
        match PathSafety::validate_analyzer_candidate(&path) {
            Err(PathSafetyError::ProtectedApplicationData(_)) => {}
            other => panic!("{app_data} must be protected application data, got {other:?}"),
        }
    }

    // The home Trash itself (below `$XDG_DATA_HOME`) is never an analyzer target.
    let trash_item = home.join(".local/share/Trash/files/old.txt");
    write_fixture(&trash_item, b"trashed");
    assert!(
        PathSafety::validate_analyzer_candidate(&trash_item).is_err(),
        "an item already in the Trash must not be an analyzer target"
    );

    // Credential folders, the XDG bases and the Trash are never analyzer targets as a whole.
    for (directory, application_data) in [
        (".ssh", false),
        (".gnupg", false),
        (".aws", false),
        (".config", true),
        (".local/share", true),
        (".local/state", true),
        (".local/share/Trash", true),
        (".local/share/Trash/files", true),
    ] {
        let path = home.join(directory);
        fs::create_dir_all(&path).expect("protected folder fixture");
        match (
            PathSafety::validate_analyzer_candidate(&path),
            application_data,
        ) {
            (Err(PathSafetyError::ProtectedApplicationData(_)), true)
            | (Err(PathSafetyError::ProtectedPath(_)), false) => {}
            (other, _) => panic!("{directory} must be protected as a whole, got {other:?}"),
        }
    }

    // Credentials are never analyzer Trash targets.
    for protected in [".ssh/id_ed25519", ".gnupg/pubring.kbx", ".aws/credentials"] {
        let path = home.join(protected);
        write_fixture(&path, b"secret");
        match PathSafety::validate_analyzer_candidate(&path) {
            Err(PathSafetyError::ProtectedPath(_)) => {}
            other => panic!("{protected} must be a protected path, got {other:?}"),
        }
    }

    // A credential store is refused wherever it sits, even inside an ordinary folder.
    let vault = home.join("Documents/passwords.kdbx");
    write_fixture(&vault, b"keepass");
    match PathSafety::validate_analyzer_candidate(&vault) {
        Err(PathSafetyError::ProtectedBundle(_)) => {}
        other => panic!("a credential store must be refused, got {other:?}"),
    }

    // Positive control: an ordinary document is accepted.
    let ordinary = home.join("Documents/old-export.zip");
    write_fixture(&ordinary, b"zip");
    PathSafety::validate_analyzer_candidate(&ordinary).expect("an ordinary document");
}

#[test]
fn browser_cache_descendants_are_valid_cleanup_targets() {
    const TEST_NAME: &str = "browser_cache_descendants_are_valid_cleanup_targets";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let safety = PathSafety::default();
    // Chromium keeps its disk cache in the cache home and secondary caches in the profile below
    // the config home; descendants of both must stay valid for recursive cleanup.
    for child in [
        ".config/google-chrome/Default/Cache/Cache_Data/entry.bin",
        ".config/google-chrome/Profile 2/GPUCache/data_0",
        ".cache/google-chrome/Default/Cache/Cache_Data/entry.bin",
    ] {
        let child = home.join(child);
        assert!(
            safety.validate_deletion_path(&child).is_ok(),
            "recursive browser-cache cleanup must allow validated descendants: {}",
            child.display()
        );
    }
    for persistent in [
        ".config/google-chrome/Default/Cookies",
        ".config/google-chrome/Default/Login Data",
        ".config/google-chrome/Default/Local Storage/leveldb/000003.log",
        ".config/google-chrome/Profile /Cache/entry",
        ".mozilla/firefox/abcd.default/cookies.sqlite",
    ] {
        let persistent = home.join(persistent);
        assert!(
            safety.validate_deletion_path(&persistent).is_err(),
            "persistent browser data must stay outside cleanup roots: {}",
            persistent.display()
        );
    }
}

#[test]
fn test_trash_candidate_validation() {
    const TEST_NAME: &str = "test_trash_candidate_validation";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();

    // Existing Downloads item accepted
    std::fs::create_dir_all(home.join("Downloads")).expect("create Downloads");
    let download = tempfile::Builder::new()
        .prefix(".tuxmaid-safety-")
        .suffix(".deb")
        .tempfile_in(home.join("Downloads"))
        .expect("create download fixture");
    assert!(PathSafety::validate_trash_candidate(download.path()).is_ok());
    drop(download);

    // An existing Documents item is rejected by the Downloads/Desktop scope check, not by the
    // ownership lookup that would also fail for a missing file.
    let documents = home.join("Documents");
    std::fs::create_dir_all(&documents).expect("create Documents");
    let doc_item = documents.join("secret.pdf");
    std::fs::write(&doc_item, b"not a Trash candidate").expect("write Documents fixture");
    match PathSafety::validate_trash_candidate(&doc_item) {
        Err(PathSafetyError::OutsideTrashRoots(rejected)) => assert_eq!(rejected, doc_item),
        other => panic!("expected OutsideTrashRoots for an existing Documents file, got {other:?}"),
    }
}

#[test]
fn trash_candidates_follow_the_localized_xdg_user_dirs() {
    const TEST_NAME: &str = "trash_candidates_follow_the_localized_xdg_user_dirs";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    // `xdg-user-dirs` may rename Downloads; the configured folder is the Trash scope, and the
    // English default stops being one.
    write_fixture(
        &home.join(".config/user-dirs.dirs"),
        b"XDG_DOWNLOAD_DIR=\"$HOME/Indirilenler\"\nXDG_DESKTOP_DIR=\"$HOME/Masaustu\"\n",
    );
    let localized = home.join("Indirilenler/tool.deb");
    write_fixture(&localized, b"package");
    let desktop = home.join("Masaustu/disk.iso");
    write_fixture(&desktop, b"image");
    let english = home.join("Downloads/tool.deb");
    write_fixture(&english, b"package");

    PathSafety::validate_trash_candidate(&localized).expect("the configured Downloads folder");
    PathSafety::validate_download_candidate(&localized)
        .expect("a file in the configured Downloads");
    PathSafety::validate_trash_candidate(&desktop).expect("the configured Desktop folder");
    match PathSafety::validate_trash_candidate(&english) {
        Err(PathSafetyError::OutsideTrashRoots(rejected)) => assert_eq!(rejected, english),
        other => panic!("~/Downloads is not the Downloads folder here, got {other:?}"),
    }
    match PathSafety::validate_download_candidate(&english) {
        Err(PathSafetyError::OutsideTrashRoots(rejected)) => assert_eq!(rejected, english),
        other => panic!("~/Downloads is not the Downloads folder here, got {other:?}"),
    }

    // The Downloads folder itself is never a candidate.
    assert!(PathSafety::validate_download_candidate(home.join("Indirilenler")).is_err());
    assert!(PathSafety::validate_trash_candidate(home.join("Indirilenler")).is_err());
}

#[test]
fn test_manual_cache_allowed_matrix() {
    const TEST_NAME: &str = "test_manual_cache_allowed_matrix";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    let cache = home.join(".cache");

    assert!(manual_cache_allowed("npm", &home.join(".npm/_cacache")));
    assert!(manual_cache_allowed("npm", &home.join(".npm/_npx")));
    assert!(manual_cache_allowed("pip", &cache.join("pip")));
    assert!(manual_cache_allowed("go", &cache.join("go-build")));
    assert!(manual_cache_allowed(
        "cargo-registry",
        &home.join(".cargo/registry/cache")
    ));
    // The npm root also holds logs and configuration; only its exact cache folders qualify.
    assert!(!manual_cache_allowed("npm", &home.join(".npm")));
    assert!(!manual_cache_allowed(
        "npm",
        &home.join(".npm/malicious_arbitrary")
    ));
    // Matching is exact: neither a descendant nor the cache home itself qualifies.
    assert!(!manual_cache_allowed("pip", &cache.join("pip/http")));
    assert!(!manual_cache_allowed("pip", &cache));
    assert!(!manual_cache_allowed("pip", &home.join(".cache/../.ssh")));
    // A path that belongs to another manager is refused.
    assert!(!manual_cache_allowed("npm", &cache.join("pip")));
    assert!(!manual_cache_allowed(
        "unknown_mgr",
        &cache.join("something")
    ));
}

#[test]
fn test_descriptor_anchored_deletion() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-safety-");
    let canonical = temp.path().canonicalize().unwrap();
    let target_dir = canonical.join("safe_to_delete");
    fs::create_dir_all(&target_dir).unwrap();
    let child_file = target_dir.join("file.txt");
    fs::write(&child_file, b"sample content").unwrap();

    let res = remove_validated_path(&target_dir, || Ok(()));
    assert!(res.is_ok(), "Expected removal to succeed, got {:?}", res);
    assert!(!target_dir.exists(), "Target dir should have been deleted");
}

#[test]
fn test_exclusive_rename_never_overwrites() {
    let temp = isolated_home::tempdir_outside_inherited_home("tuxmaid-safety-");
    let canonical = temp.path().canonicalize().unwrap();
    let source = canonical.join("item.txt");
    fs::write(&source, b"original content").unwrap();

    let destination = canonical.join("existing_dest.txt");
    fs::write(&destination, b"already exists").unwrap();

    // RENAME_NOREPLACE must refuse to overwrite an existing destination.
    let res = rename_exclusive(&source, &destination, None, || Ok(()));
    assert!(
        res.is_err(),
        "Exclusive rename must fail if destination exists"
    );
    assert!(source.exists(), "Source must not be removed on failure");
    assert_eq!(fs::read(&source).unwrap(), b"original content");
    assert_eq!(fs::read(&destination).unwrap(), b"already exists");

    // A refused authorization stops the rename before anything moves.
    let free = canonical.join("free.txt");
    let refused = rename_exclusive(&source, &free, None, || {
        Err(PathSafetyError::ProtectedPath(free.clone()))
    });
    assert!(
        refused.is_err(),
        "a refused authorization must stop the rename"
    );
    assert!(source.exists());
    assert!(!free.exists());

    // Positive control: a free destination is taken.
    rename_exclusive(&source, &free, None, || Ok(())).expect("rename to a free name");
    assert!(!source.exists());
    assert_eq!(fs::read(&free).unwrap(), b"original content");
}

#[test]
fn test_protected_process_termination_refusal() {
    let mem = MemoryService::default();
    // Refuse PID 1 and PID 0.
    for pid in [0, 1] {
        let error = mem
            .terminate_process_checked(pid, Some(1), None, false)
            .expect_err("PID 0/1 must never be signalled");
        assert!(error.contains("PID 1"), "{error}");
    }
    // Refuse TuxMaid itself, even with its exact identity.
    let error = mem
        .terminate_process_checked(std::process::id(), Some(1), None, true)
        .expect_err("the running process must never signal itself");
    assert!(error.contains("self"), "{error}");
}

#[test]
fn a_credential_store_in_a_downloads_folder_outside_home_is_refused() {
    const TEST_NAME: &str = "a_credential_store_in_a_downloads_folder_outside_home_is_refused";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }

    let home = isolated_home::home();
    // `user-dirs.dirs` may place Downloads outside the home folder (an absolute path). The
    // credential-store refusal must not depend on where the folder lives. The fixture's own temp
    // directory stands in for that outside location.
    let outside = PathBuf::from(std::env::var_os("TMPDIR").expect("fixture TMPDIR")).join("dl");
    assert!(!outside.starts_with(&home));
    write_fixture(
        &home.join(".config/user-dirs.dirs"),
        format!("XDG_DOWNLOAD_DIR=\"{}\"\n", outside.display()).as_bytes(),
    );
    let vault = outside.join("passwords.kdbx");
    write_fixture(&vault, b"keepass");
    let ordinary = outside.join("tool.deb");
    write_fixture(&ordinary, b"package");

    PathSafety::validate_download_candidate(&ordinary).expect("an ordinary download");
    match PathSafety::validate_download_candidate(&vault) {
        Err(PathSafetyError::ProtectedBundle(_)) => {}
        other => panic!("a credential store must never be a download candidate, got {other:?}"),
    }
    match PathSafety::validate_trash_candidate(&vault) {
        Err(PathSafetyError::ProtectedBundle(_)) => {}
        other => panic!("a credential store must never be a Trash candidate, got {other:?}"),
    }
}

#[test]
fn a_restore_moves_only_the_recorded_object() {
    let fixture = tempfile::tempdir().expect("fixture");
    let source = fixture.path().join("trashed.txt");
    let other = fixture.path().join("other.txt");
    fs::write(&source, b"recorded").unwrap();
    fs::write(&other, b"other").unwrap();
    let recorded = tuxmaid_core::fs_ops::identity_of(&source).unwrap();
    let destination = fixture.path().join("restored.txt");
    // The source name now holds another object than the one recorded.
    fs::rename(&source, fixture.path().join("aside.txt")).unwrap();
    fs::rename(&other, &source).unwrap();
    assert!(
        rename_exclusive(&source, &destination, Some(&recorded), || Ok(())).is_err(),
        "a different object under the recorded name is never restored"
    );
    assert!(!destination.exists());
    assert_eq!(
        fs::read(&source).unwrap(),
        b"other",
        "it stays where it was"
    );
}
