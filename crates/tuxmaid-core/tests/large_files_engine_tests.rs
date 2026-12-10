//! Large & Old Files: the engine's scan must find exactly the files the sequential scan finds
//! (same paths, sizes, dates, order) in a disposable home, whatever the worker count.
#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::{Duration, SystemTime};
use tuxmaid_core::large_files::{LargeOldFile, LargeOldFileScanner};
use tuxmaid_core::scan_engine::ScanBackend;

fn write(path: &std::path::Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; len]).unwrap();
}

fn key(files: &[LargeOldFile]) -> Vec<(String, u64, String)> {
    files
        .iter()
        .map(|f| (f.path.clone(), f.size, f.modified.clone()))
        .collect()
}

#[test]
fn the_engine_finds_exactly_what_the_sequential_scan_finds() {
    if !isolated_home::run_in_child("the_engine_finds_exactly_what_the_sequential_scan_finds") {
        return;
    }
    let home = isolated_home::home();
    let docs = home.join("Documents");
    // Sizes around the threshold, equal sizes (order), nested and wide directories.
    for i in 0..400 {
        write(
            &docs.join(format!("dir-{}/file-{i}.bin", i % 37)),
            900 + (i % 7) * 100,
        );
    }
    write(&docs.join("same-a.bin"), 5000);
    write(&docs.join("same-b.bin"), 5000);
    // Excluded: hidden files and directories, blocked directory names, credential names.
    write(&docs.join(".hidden-file.bin"), 9000);
    write(&docs.join(".hidden-dir/inside.bin"), 9000);
    write(&docs.join("node_modules/pkg/big.bin"), 9000);
    // (A file named id_rsa is listed by both scans: the credential-name rule does not cover
    // it. Recorded in docs/scan-engine/REPORT.md; this phase does not change module rules.)
    write(&docs.join("id_rsa"), 9000);
    // Symlinks are never followed, broken ones included; a directory link would double results.
    symlink(docs.join("dir-1"), docs.join("link-to-dir")).unwrap();
    symlink("/nonexistent", docs.join("broken")).unwrap();
    // A name that is not UTF-8 and one with a newline.
    write(&docs.join(OsStr::from_bytes(b"latin-\xe9.bin")), 7000);
    write(&docs.join("new\nline.bin"), 7000);
    // An unreadable directory is skipped silently by both.
    write(&docs.join("locked/secret.bin"), 9000);
    fs::set_permissions(docs.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    // An old file for the age filter.
    let old = docs.join("old.bin");
    write(&old, 8000);
    let past = SystemTime::now() - Duration::from_secs(400 * 86400);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let roots = vec![docs.clone(), home.join("Downloads"), home.join("missing")];
    fs::create_dir_all(home.join("Downloads")).unwrap();
    write(&home.join("Downloads/setup.iso"), 20_000);

    for (min_size, older) in [(1000, None), (4096, None), (1, Some(365)), (100_000, None)] {
        let expected = LargeOldFileScanner::scan_with(
            &roots,
            min_size,
            older,
            None,
            ScanBackend::Sequential,
            |_, _| {},
        );
        for threads in [1, 2, 4, 8] {
            for _ in 0..5 {
                let got = LargeOldFileScanner::scan_with(
                    &roots,
                    min_size,
                    older,
                    None,
                    ScanBackend::Parallel { threads },
                    |_, _| {},
                );
                assert_eq!(
                    key(&got),
                    key(&expected),
                    "min {min_size}, older {older:?}, {threads} workers"
                );
            }
        }
        if min_size == 1000 {
            assert!(expected.len() > 300, "the fixture exercises the scan");
            assert!(!expected.iter().any(|f| f.path.contains("hidden")
                || f.path.contains("node_modules")
                || f.path.contains("locked")
                || f.path.contains("link-to-dir")));
        }
        if older.is_some() {
            assert_eq!(key(&expected).len(), 1, "only the old file");
        }
    }
    fs::set_permissions(docs.join("locked"), fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn a_cancelled_engine_scan_returns_nothing() {
    if !isolated_home::run_in_child("a_cancelled_engine_scan_returns_nothing") {
        return;
    }
    let home = isolated_home::home();
    for i in 0..2000 {
        write(&home.join(format!("Documents/d{}/f{i}", i % 50)), 5000);
    }
    let token = tuxmaid_core::cancellation::CancellationToken::new();
    token.cancel();
    let got = LargeOldFileScanner::scan_with(
        &[home.join("Documents")],
        1,
        None,
        Some(&token),
        ScanBackend::Parallel { threads: 4 },
        |_, _| {},
    );
    assert!(got.is_empty(), "a cancelled scan is never a partial list");
}
