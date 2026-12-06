//! Reclaim estimates must not count space that deleting the target would not free: holes in
//! sparse files, and hard-linked files whose other names stay outside the target.

use std::fs;
use tuxmaid_core::system::size_of;

#[test]
fn a_sparse_file_counts_its_allocation_not_its_length() {
    let dir = tempfile::tempdir().unwrap();
    let sparse = dir.path().join("sparse.img");
    let file = fs::File::create(&sparse).unwrap();
    file.set_len(256 * 1024 * 1024).unwrap();
    drop(file);
    let size = size_of(&sparse, None);
    assert!(
        size <= 64 * 1024,
        "a 256 MiB hole must not be counted as reclaimable: {size}"
    );
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    fs::rename(&sparse, folder.join("sparse.img")).unwrap();
    assert!(size_of(&folder, None) <= 64 * 1024);
}

#[test]
fn a_hard_link_kept_outside_the_target_frees_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    fs::create_dir(&target).unwrap();
    let inside = target.join("movie.mkv");
    fs::write(&inside, vec![7u8; 1024 * 1024]).unwrap();
    let alone = size_of(&target, None);
    assert!(alone >= 1024 * 1024);

    fs::hard_link(&inside, dir.path().join("backup.mkv")).unwrap();
    assert_eq!(
        size_of(&target, None),
        0,
        "the data stays reachable through the outside link"
    );
    assert_eq!(size_of(&inside, None), 0);

    // Both names inside the target: freed once, counted once.
    fs::remove_file(dir.path().join("backup.mkv")).unwrap();
    fs::hard_link(&inside, target.join("copy.mkv")).unwrap();
    assert_eq!(size_of(&target, None), alone);
}

#[test]
fn one_filesystem_is_measured_once_whatever_the_paths() {
    // Items reached through different top-level folders of the same filesystem were each
    // counted, so the observed free-space change was summed two or three times.
    let dir = tempfile::tempdir().unwrap();
    for name in ["a/x", "b/y", "c/z"] {
        fs::create_dir_all(dir.path().join(name)).unwrap();
    }
    let a = dir.path().join("a/x");
    let b = dir.path().join("b/y");
    let c = dir.path().join("c/z");
    let probe = tuxmaid_core::reporting::FreeSpaceProbe::capture([
        Some(a.as_path()),
        Some(b.as_path()),
        Some(c.as_path()),
    ]);
    assert_eq!(probe.filesystems(), 1);
}
