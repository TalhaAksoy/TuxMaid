//! Behaviour on real filesystems: a second mounted filesystem below the home folder, a mount
//! point inside a cleanup target, a full filesystem and (on Btrfs) a nested subvolume.
//!
//! These tests need real mounts, so they are `#[ignore]`d by default and run only through
//! `scripts/test-filesystems.sh`, which builds ext4 and Btrfs images, mounts them inside a
//! disposable container and runs this binary there as an unprivileged user with
//! `--test-threads=1`. Nothing on the host is mounted or written. The layout the script provides:
//!
//! - `TUXMAID_FS_HOME`: a fresh home directory on the primary filesystem (ext4 or Btrfs);
//! - `$TUXMAID_FS_HOME/data`: the top of a second filesystem (ext4), writable by the user;
//! - `$TUXMAID_FS_HOME/.cache/appcache/mnt`: a third filesystem mounted inside a cache folder;
//! - `$TUXMAID_FS_HOME/tiny`: a small ext4 filesystem the tests may fill completely;
//! - `TUXMAID_FS_SUBVOLUME` (Btrfs only): a nested subvolume below the home folder;
//! - `$TUXMAID_FS_HOME/shared`: a world-writable sticky filesystem whose `.Trash` (mode 1777)
//!   belongs to a second user, not to root;
//! - `$TUXMAID_FS_HOME/bindsrc`, bind-mounted at `$TUXMAID_FS_HOME/.cache/bindcache/bound`: a
//!   mount of the *same* filesystem inside a cleanup target, invisible to a device comparison.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::models::{CleanupAction, CleanupCategory, CleanupItem, RiskLevel};
use tuxmaid_core::recovery::RecoveryCenter;

/// Point `HOME` and every XDG base directory at the provided home. The container runs this binary
/// with one test thread, so changing the environment cannot race another test.
fn home() -> PathBuf {
    let home = PathBuf::from(
        std::env::var_os("TUXMAID_FS_HOME").expect("run through scripts/test-filesystems.sh"),
    );
    // Only the disposable test VM sets this up: a home on a test image mounted below /mnt.
    assert!(
        std::path::Path::new("/etc/tuxmaid-disposable-test-vm").exists()
            && home.starts_with("/mnt/"),
        "filesystem tests never run against a real home; run scripts/test-filesystems.sh"
    );
    std::env::set_var("HOME", &home);
    std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
    std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
    std::env::set_var("XDG_STATE_HOME", home.join(".local/state"));
    std::env::set_var("XDG_CACHE_HOME", home.join(".cache"));
    for dir in [".config", ".local/share", ".local/state", ".cache"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    home
}

fn device(path: &Path) -> u64 {
    fs::symlink_metadata(path).unwrap().dev()
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn an_item_on_a_second_filesystem_goes_to_its_own_trash_and_restores() {
    let home = home();
    let data = home.join("data");
    assert_ne!(
        device(&data),
        device(&home),
        "data must be a separate filesystem"
    );
    let original = data.join("report.bin");
    fs::write(&original, vec![7u8; 4096]).unwrap();

    let trashed = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("move to the per-mount Trash");
    let expected_files = data.join(format!(".Trash-{}/files", unsafe { libc::getuid() }));
    assert_eq!(trashed.parent(), Some(expected_files.as_path()));
    assert_eq!(
        device(&trashed),
        device(&data),
        "never moved across filesystems"
    );
    assert!(!original.exists());
    let info = fs::read_to_string(tuxmaid_core::trash::info_path_for(&trashed).expect("info path"))
        .unwrap();
    assert!(
        info.contains("Path=report.bin"),
        "per-mount Trash stores a relative path: {info}"
    );

    let restored = RecoveryCenter::restore(&trashed, &original).expect("restore");
    assert_eq!(restored, original);
    assert_eq!(fs::read(&original).unwrap(), vec![7u8; 4096]);
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn a_recursive_cleanup_never_enters_a_mounted_filesystem() {
    let home = home();
    let target = home.join(".cache/appcache");
    let mount = target.join("mnt");
    assert_ne!(
        device(&mount),
        device(&target),
        "a filesystem must be mounted inside"
    );
    fs::write(target.join("disposable.bin"), vec![1u8; 4096]).unwrap();
    fs::write(mount.join("precious.txt"), b"on another filesystem").unwrap();

    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "appcache",
        Some(target.clone()),
        8192,
        RiskLevel::Safe,
        "test",
        CleanupAction::remove_path(),
    );
    let result = Cleaner::default()
        .execute(&[item], true, false, |_, _, _, _| {})
        .expect("the operation runs and reports per item");
    assert_eq!(
        result.failed, 1,
        "crossing a mount must be a failure: {:?}",
        result.details
    );
    assert_eq!(
        fs::read(mount.join("precious.txt")).unwrap(),
        b"on another filesystem",
        "nothing on the mounted filesystem may be removed"
    );
    assert!(
        target.join("disposable.bin").exists(),
        "a refused item is refused whole: nothing beside the mount point was removed either"
    );
}

/// Fill a filesystem until the kernel refuses another byte for this user.
fn fill(dir: &Path) {
    use std::io::Write;
    let mut file = fs::File::create(dir.join("filler")).unwrap();
    let block = vec![0u8; 1024 * 1024];
    while file.write_all(&block).is_ok() {}
    let small = vec![0u8; 4096];
    while file.write_all(&small).is_ok() {}
    let _ = file.sync_all();
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn a_full_filesystem_fails_closed_for_trash_moves_and_config_writes() {
    let home = home();
    let tiny = home.join("tiny");
    assert_ne!(device(&tiny), device(&home));
    let item = tiny.join("keep-me.txt");
    fs::write(&item, b"must survive").unwrap();
    let config = tiny.join("settings.conf");
    fs::write(&config, b"reviewed").unwrap();
    // A fresh per-mount Trash would need new directories and a .trashinfo; with no space left the
    // move must be refused and the item must stay where it is.
    fill(&tiny);

    let error = Cleaner::default()
        .move_analyzer_item_to_trash(&item, None)
        .expect_err("no space for Trash metadata");
    assert!(!error.is_empty());
    assert_eq!(fs::read(&item).unwrap(), b"must survive");

    let write = tuxmaid_core::atomic::write_atomic(
        &config,
        &vec![b'x'; 64 * 1024],
        0o644,
        &tuxmaid_core::atomic::Expected::Content(tuxmaid_core::atomic::sha256_hex(b"reviewed")),
    );
    assert!(write.is_err(), "ENOSPC must fail the write");
    assert_eq!(
        fs::read(&config).unwrap(),
        b"reviewed",
        "the original is untouched"
    );
    let leftovers: Vec<_> = fs::read_dir(&tiny)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tuxmaid-"))
        .collect();
    assert!(leftovers.is_empty(), "no temporary file is left behind");
    fs::remove_file(tiny.join("filler")).unwrap();
}

#[test]
#[ignore = "needs a Btrfs subvolume; run scripts/test-filesystems.sh"]
fn an_item_in_a_nested_btrfs_subvolume_is_refused_not_moved_across() {
    let home = home();
    let Some(subvolume) = std::env::var_os("TUXMAID_FS_SUBVOLUME").map(PathBuf::from) else {
        panic!("TUXMAID_FS_SUBVOLUME must name a nested subvolume below the home folder");
    };
    assert!(subvolume.starts_with(&home));
    assert_ne!(
        device(&subvolume),
        device(&home),
        "a subvolume has its own device number"
    );
    let item = subvolume.join("notes.txt");
    fs::write(&item, b"inside a subvolume").unwrap();
    let error = Cleaner::default()
        .move_analyzer_item_to_trash(&item, None)
        .expect_err("no Trash on the item's own subvolume");
    assert!(
        error.contains("subvolume") || error.contains("filesystem"),
        "the refusal names the reason: {error}"
    );
    assert_eq!(fs::read(&item).unwrap(), b"inside a subvolume");
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn a_shared_trash_owned_by_another_user_is_never_used() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    let shared = home.join("shared");
    let foreign = fs::symlink_metadata(shared.join(".Trash")).unwrap();
    assert_ne!(foreign.uid(), unsafe { libc::getuid() });
    assert_ne!(
        foreign.uid(),
        0,
        "the fixture .Trash is owned by another user"
    );
    assert!(
        foreign.permissions().mode() & 0o1000 != 0,
        "and it is sticky"
    );

    let item = shared.join("ledger.ods");
    fs::write(&item, b"private").unwrap();
    let trashed = Cleaner::default()
        .move_analyzer_item_to_trash(&item, None)
        .expect("trash into the user's own per-mount Trash");
    let own = shared.join(format!(".Trash-{}/files", unsafe { libc::getuid() }));
    assert_eq!(
        trashed.parent(),
        Some(own.as_path()),
        "a .Trash another user can rearrange is not used"
    );
    assert!(!shared
        .join(format!(".Trash/{}", unsafe { libc::getuid() }))
        .exists());
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn a_recursive_cleanup_never_enters_a_bind_mount_of_the_same_filesystem() {
    let home = home();
    let target = home.join(".cache/bindcache");
    let bound = target.join("bound");
    assert_eq!(
        device(&bound),
        device(&target),
        "a bind mount of the same filesystem has the same device number"
    );
    fs::write(target.join("disposable.bin"), vec![1u8; 4096]).unwrap();
    fs::write(
        home.join("bindsrc/precious.txt"),
        b"reached through a bind mount",
    )
    .unwrap();

    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "bindcache",
        Some(target.clone()),
        8192,
        RiskLevel::Safe,
        "test",
        CleanupAction::remove_path(),
    );
    let result = Cleaner::default()
        .execute(&[item], true, false, |_, _, _, _| {})
        .expect("the operation runs and reports per item");
    assert_eq!(result.failed, 1, "{:?}", result.details);
    assert_eq!(
        fs::read(home.join("bindsrc/precious.txt")).unwrap(),
        b"reached through a bind mount",
        "nothing behind the bind mount may be removed"
    );
    assert!(
        target.join("disposable.bin").exists(),
        "a refused item is refused whole: nothing beside the bind mount was removed either"
    );
}

/// Which identity components each mounted filesystem provides, and whether a file deleted and
/// recreated under the same name gets an identity that differs from the original. Run by
/// `scripts/test-filesystems.sh` with `TUXMAID_FS_PROBE_DIRS` listing one directory per filesystem.
#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn identity_components_and_reuse_per_filesystem() {
    let dirs =
        std::env::var("TUXMAID_FS_PROBE_DIRS").expect("run through scripts/test-filesystems.sh");
    for dir in dirs.split(':').filter(|d| !d.is_empty()) {
        let dir = Path::new(dir);
        let path = dir.join("identity-probe.bin");
        fs::write(&path, b"first").unwrap();
        let first = tuxmaid_core::fs_ops::identity_of(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"second").unwrap();
        let second = tuxmaid_core::fs_ops::identity_of(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let strong = tuxmaid_core::fs_ops::identity_is_strong(&first);
        println!(
            "PROBE {} first={first} second={second} reused_inode={} strong={strong}",
            dir.display(),
            first.split(':').nth(1) == second.split(':').nth(1),
        );
        if strong {
            assert_ne!(
                first,
                second,
                "{}: a recreated file must not match",
                dir.display()
            );
        }
    }
}

/// S6 on each probed filesystem: a folder's tree is recorded where the filesystem reports birth
/// times, and an entry added after the recording is kept by the removal. Where it does not (ramfs),
/// recording fails closed and nothing is removed.
#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn reviewed_trees_per_filesystem() {
    let dirs =
        std::env::var("TUXMAID_FS_PROBE_DIRS").expect("run through scripts/test-filesystems.sh");
    let weak = std::env::var("TUXMAID_FS_WEAK_DIR").unwrap_or_default();
    for dir in dirs.split(':').filter(|d| !d.is_empty()) {
        let root = Path::new(dir).join("tree-probe");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/reviewed"), b"reviewed").unwrap();
        fs::write(root.join("top"), b"reviewed").unwrap();
        match tuxmaid_core::fs_ops::ReviewedTree::measure(&root) {
            Ok(tree) => {
                fs::write(root.join("sub/added"), b"added").unwrap();
                let outcome =
                    tuxmaid_core::fs_ops::remove_reviewed_path(&root, None, Some(&tree), || Ok(()))
                        .unwrap();
                println!(
                    "PROBE-TREE {dir} recorded={} kept={}",
                    tree.len(),
                    outcome.kept_unreviewed
                );
                assert_eq!(fs::read(root.join("sub/added")).unwrap(), b"added");
                assert!(!root.join("sub/reviewed").exists() && !root.join("top").exists());
                assert_eq!(outcome.kept_unreviewed, 1);
                fs::remove_dir_all(&root).unwrap();
            }
            Err(error) => {
                println!("PROBE-TREE {dir} refused: {error}");
                assert!(
                    error
                        .to_string()
                        .contains("does not record when files were created"),
                    "{dir}: {error}"
                );
                assert_eq!(dir, weak, "only the weak-identity probe may refuse");
                assert!(root.join("sub/reviewed").exists() && root.join("top").exists());
                fs::remove_dir_all(&root).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "needs real mounts; run scripts/test-filesystems.sh"]
fn permanent_deletion_is_refused_where_identity_is_weak() {
    let home = home();
    // The script mounts a ramfs (identity is device and inode only) inside the cache home.
    let weak = home.join(".cache/weakcache");
    let probe = weak.join("probe");
    fs::write(&probe, b"x").unwrap();
    let identity = tuxmaid_core::fs_ops::identity_of(&probe).unwrap();
    fs::remove_file(&probe).unwrap();
    assert!(
        !tuxmaid_core::fs_ops::identity_is_strong(&identity),
        "the fixture must be a weak-identity filesystem: {identity}"
    );
    // The cache folder itself is the target, as Smart Clean offers direct children of the cache
    // home.
    let target = weak.clone();
    fs::write(target.join("blob"), vec![1u8; 4096]).unwrap();
    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "weakcache",
        Some(target.clone()),
        4096,
        RiskLevel::Safe,
        "test",
        CleanupAction::remove_path(),
    );
    let error = match tuxmaid_core::operations::OperationService::new().stage_clean(vec![item]) {
        Ok(_) => panic!("a permanent deletion on a weak-identity filesystem must not be staged"),
        Err(error) => error,
    };
    assert!(error.contains("cannot tell a replaced file"), "{error}");
    assert!(target.join("blob").exists());
}

#[test]
#[ignore = "needs a Btrfs subvolume; run scripts/test-filesystems.sh"]
fn a_btrfs_subvolume_shares_one_free_space_measurement_with_its_parent() {
    // Subvolumes have their own st_dev but one free-space pool; counting each would multiply
    // the observed change. A second filesystem is still measured on its own.
    let home = home();
    let subvolume = PathBuf::from(std::env::var_os("TUXMAID_FS_SUBVOLUME").expect("subvolume"));
    assert_ne!(device(&subvolume), device(&home));
    let a = home.join("probe-a");
    let b = subvolume.join("probe-b");
    let probe =
        tuxmaid_core::reporting::FreeSpaceProbe::capture([Some(a.as_path()), Some(b.as_path())]);
    assert_eq!(
        probe.filesystems(),
        1,
        "one Btrfs filesystem, one measurement"
    );
    let c = home.join("data/probe-c");
    let probe =
        tuxmaid_core::reporting::FreeSpaceProbe::capture([Some(a.as_path()), Some(c.as_path())]);
    assert_eq!(
        probe.filesystems(),
        2,
        "a second filesystem is measured separately"
    );
}

#[test]
#[ignore = "needs a second user; run scripts/test-filesystems.sh"]
fn another_users_file_deep_inside_a_target_refuses_the_whole_item() {
    use std::os::unix::fs::MetadataExt;
    let home = home();
    let target = home.join(".cache/sharedcache");
    let theirs = target.join("open/theirs.txt");
    assert_ne!(fs::metadata(&theirs).unwrap().uid(), unsafe {
        libc::getuid()
    });
    fs::write(target.join("a-mine.bin"), vec![1u8; 4096]).unwrap();
    let item = CleanupItem::new(
        CleanupCategory::UserCaches,
        "sharedcache",
        Some(target.clone()),
        8192,
        RiskLevel::Safe,
        "test",
        CleanupAction::remove_path(),
    );
    let result = Cleaner::default()
        .execute(&[item], true, false, |_, _, _, _| {})
        .expect("the operation runs and reports per item");
    assert_eq!(result.failed, 1, "{:?}", result.details);
    assert!(
        fs::read(&theirs).is_ok(),
        "another user's file is never touched"
    );
    assert!(
        target.join("a-mine.bin").exists(),
        "refused whole: the user's own sibling file is still there"
    );
}
