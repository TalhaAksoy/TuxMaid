//! Regression tests for the deletion walk found by the Phase 3 re-audit: a cleanup root that is
//! exchanged with another directory while its children are removed, and a tree too deep to walk.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// `renameat2(RENAME_EXCHANGE)`: atomically swap two names.
fn exchange(a: &Path, b: &Path) {
    let a = CString::new(a.as_os_str().as_bytes()).unwrap();
    let b = CString::new(b.as_os_str().as_bytes()).unwrap();
    let res = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            2u32, // RENAME_EXCHANGE
        )
    };
    assert_eq!(res, 0, "{}", std::io::Error::last_os_error());
}

#[test]
fn a_root_exchanged_mid_clean_never_redirects_the_removal() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("thumbnails");
    let decoy = fixture.path().join("decoy");
    for dir in [&root, &decoy] {
        for i in 0..50 {
            let child = dir.join(format!("c{i:02}"));
            std::fs::create_dir_all(&child).unwrap();
            std::fs::write(child.join("precious.txt"), b"keep").unwrap();
        }
    }
    let reviewed = tuxmaid_core::fs_ops::reviewed_identity_of(&root).unwrap();
    let tree = tuxmaid_core::fs_ops::ReviewedTree::measure(&root).unwrap();
    let swapped = AtomicBool::new(false);
    let (failures, _) =
        tuxmaid_core::fs_ops::remove_children_reviewed(&root, Some(&reviewed), Some(&tree), |_| {
            // After the first child is authorized, the root's name now points at the decoy.
            if !swapped.swap(true, Ordering::SeqCst) {
                exchange(&root, &decoy);
            }
            Ok(())
        })
        .unwrap();
    assert!(failures.is_empty(), "{failures:?}");
    // The directory now named "decoy" is the reviewed one: emptied. The one now named
    // "thumbnails" is the decoy: untouched.
    assert_eq!(std::fs::read_dir(&decoy).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 50);
    for i in 0..50 {
        assert!(root.join(format!("c{i:02}/precious.txt")).is_file());
    }
}

#[test]
fn a_root_that_is_not_the_reviewed_one_is_refused_before_anything_is_removed() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("cache");
    let other = fixture.path().join("other");
    std::fs::create_dir_all(root.join("a")).unwrap();
    std::fs::create_dir_all(other.join("a")).unwrap();
    let reviewed = tuxmaid_core::fs_ops::reviewed_identity_of(&root).unwrap();
    let tree = tuxmaid_core::fs_ops::ReviewedTree::measure(&root).unwrap();
    exchange(&root, &other);
    assert!(tuxmaid_core::fs_ops::remove_children_reviewed(
        &root,
        Some(&reviewed),
        Some(&tree),
        |_| Ok(())
    )
    .is_err());
    assert!(root.join("a").is_dir() && other.join("a").is_dir());
}

#[test]
fn a_tree_deeper_than_the_walk_allows_is_refused_whole() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("deep");
    let mut path = root.clone();
    for _ in 0..(tuxmaid_core::fs_ops::MAX_REMOVAL_DEPTH + 10) {
        path.push("d");
    }
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("leaf.txt"), b"x").unwrap();
    let error = tuxmaid_core::fs_ops::remove_validated_path(&root, || Ok(())).unwrap_err();
    assert!(error.to_string().contains("levels deep"), "{error}");
    assert!(path.join("leaf.txt").is_file(), "nothing was removed");
}
