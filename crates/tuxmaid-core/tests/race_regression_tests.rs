//! Stress regression for the swap races found by the Phase 3 re-audit: while a reviewed item is
//! removed or moved to the Trash, another thread exchanges its name with a decoy as fast as it
//! can (`renameat2(RENAME_EXCHANGE)`). The reviewed object may be removed or the operation may
//! refuse; the decoy must never be removed, emptied or moved.
//!
//!   TUXMAID_RACE_ITERATIONS=3000 cargo test --release -p tuxmaid-core --test race_regression_tests \
//!       -- --ignored --nocapture --test-threads=1
//!
//! Ignored by default because it is a timing stress test (seconds to minutes).

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn exchange(a: &Path, b: &Path) {
    let a = CString::new(a.as_os_str().as_bytes()).unwrap();
    let b = CString::new(b.as_os_str().as_bytes()).unwrap();
    unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            2u32, // RENAME_EXCHANGE
        );
    }
}

fn iterations() -> usize {
    std::env::var("TUXMAID_RACE_ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000)
}

/// "T" for the reviewed object, "D" for the decoy, wherever they are now (`None` once gone).
fn marker(path: &Path) -> Option<String> {
    if path.is_dir() {
        std::fs::read_to_string(path.join("marker")).ok()
    } else {
        std::fs::read_to_string(path).ok()
    }
}

fn setup(base: &Path, dirs: bool) -> (PathBuf, PathBuf) {
    let target = base.join("target");
    let decoy = base.join("decoy");
    for (path, mark) in [(&target, "T"), (&decoy, "D")] {
        if dirs {
            std::fs::create_dir_all(path.join("sub")).unwrap();
            std::fs::write(path.join("marker"), mark).unwrap();
            std::fs::write(path.join("sub/data"), mark).unwrap();
        } else {
            std::fs::write(path, mark).unwrap();
        }
    }
    (target, decoy)
}

/// The decoy, wherever the swaps left it, still exists with its contents.
fn decoy_intact(target: &Path, decoy: &Path, dirs: bool) -> bool {
    [target, decoy]
        .iter()
        .any(|p| marker(p).as_deref() == Some("D") && (!dirs || p.join("sub/data").is_file()))
}

fn race(base: &Path, dirs: bool, trash: bool) -> (usize, usize) {
    let mut lost = 0;
    let mut runs = 0;
    for _ in 0..iterations() {
        let (target, decoy) = setup(base, dirs);
        let reviewed = tuxmaid_core::fs_ops::identity_of(&target).unwrap();
        // A reviewed folder is removed only with the entries recorded when it was reviewed.
        let tree = dirs.then(|| tuxmaid_core::fs_ops::ReviewedTree::measure(&target).unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = {
            let (stop, target, decoy) = (stop.clone(), target.clone(), decoy.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    exchange(&target, &decoy);
                }
            })
        };
        let _ = if trash {
            tuxmaid_core::trash::move_reviewed_to_trash(&target, Some(&reviewed), || Ok(()))
                .map(|_| ())
                .map_err(|e| e.to_string())
        } else {
            tuxmaid_core::fs_ops::remove_reviewed_path(
                &target,
                Some(&reviewed),
                tree.as_ref(),
                || Ok(()),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        };
        stop.store(true, Ordering::Relaxed);
        swapper.join().unwrap();
        runs += 1;
        if !decoy_intact(&target, &decoy, dirs) {
            lost += 1;
        }
        for p in [&target, &decoy] {
            let _ = std::fs::remove_dir_all(p);
            let _ = std::fs::remove_file(p);
        }
    }
    (runs, lost)
}

#[test]
#[ignore = "timing stress test; run explicitly (see the module comment)"]
fn a_name_swapped_during_removal_or_a_trash_move_never_costs_the_decoy() {
    const TEST_NAME: &str = "a_name_swapped_during_removal_or_a_trash_move_never_costs_the_decoy";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let base = isolated_home::home().join("race");
    std::fs::create_dir_all(&base).unwrap();
    let mut total = 0;
    for (dirs, trash, what) in [
        (false, false, "permanent removal of a file"),
        (true, false, "permanent removal of a directory"),
        (false, true, "Trash move of a file"),
        (true, true, "Trash move of a directory"),
    ] {
        let (runs, lost) = race(&base, dirs, trash);
        println!("{what}: {runs} swapped runs, decoy lost {lost}");
        assert_eq!(lost, 0, "{what}: the decoy was removed or moved");
        assert_eq!(runs, iterations(), "{what}: every iteration ran");
        total += runs;
    }
    println!("total swapped runs: {total}");
}
