//! Duplicate Finder hashing must never block on, follow or read anything but the regular file
//! discovery saw. Each case replaces or changes a candidate at the moment the search names it,
//! just before it is read (the progress contract), in a disposable home, with both backends.
#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::ffi::CString;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use tuxmaid_core::cancellation::CancellationToken;
use tuxmaid_core::duplicates::{DuplicateFinder, DuplicatePhase, DuplicateSearch};
use tuxmaid_core::scan_engine::ScanBackend;

const SIZE: usize = 64 * 1024;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn mkfifo(path: &Path) {
    let name = CString::new(path.to_string_lossy().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
}

/// Three identical files in `Documents/same`; returns them sorted.
fn fixture(home: &Path) -> Vec<PathBuf> {
    let dir = home.join("Documents/same");
    let files: Vec<PathBuf> = ["a", "b", "c"].iter().map(|n| dir.join(n)).collect();
    for file in &files {
        write(file, &vec![7u8; SIZE]);
    }
    files
}

const BACKENDS: [ScanBackend; 2] = [
    ScanBackend::Sequential,
    ScanBackend::Parallel { threads: 4 },
];

/// Run a search on `home`; `act` is called with (phase, path) before each file is read. Fails
/// the test if the search does not end within 30 seconds (a blocked read).
fn search(
    home: &Path,
    backend: ScanBackend,
    cancel: Option<CancellationToken>,
    act: impl FnMut(DuplicatePhase, &Path) + Send + 'static,
) -> DuplicateSearch {
    let (tx, rx) = mpsc::channel();
    let home = home.to_path_buf();
    let mut act = act;
    std::thread::spawn(move || {
        let result = DuplicateFinder::search_with(
            &[home],
            1024,
            cancel.as_ref(),
            backend,
            |_, path, phase| {
                if !path.is_empty() {
                    act(phase, Path::new(path));
                }
            },
        );
        let _ = tx.send(result);
    });
    rx.recv_timeout(Duration::from_secs(30))
        .expect("the search blocked instead of finishing")
}

fn grouped(result: &DuplicateSearch) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = result
        .groups
        .iter()
        .map(|g| {
            let mut f = g.files.clone();
            f.sort();
            f
        })
        .collect();
    groups.sort();
    groups
}

fn names(files: &[&PathBuf]) -> Vec<String> {
    let mut v: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

/// Replace `target` once, when it is named in `phase`.
fn once(
    target: PathBuf,
    phase: DuplicatePhase,
    replace: impl Fn(&Path) + Send + 'static,
) -> impl FnMut(DuplicatePhase, &Path) + Send + 'static {
    let mut done = false;
    move |seen, path| {
        if !done && seen == phase && path == target {
            done = true;
            replace(&target);
        }
    }
}

#[test]
fn a_candidate_replaced_by_a_fifo_is_skipped_without_blocking() {
    if !isolated_home::run_in_child("a_candidate_replaced_by_a_fifo_is_skipped_without_blocking") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        for phase in [DuplicatePhase::PrefixHashing, DuplicatePhase::Hashing] {
            let files = fixture(&home);
            let result = search(
                &home,
                backend,
                None,
                once(files[0].clone(), phase, |p| {
                    fs::remove_file(p).unwrap();
                    mkfifo(p);
                }),
            );
            assert_eq!(
                grouped(&result),
                vec![names(&[&files[1], &files[2]])],
                "{backend:?} {phase:?}"
            );
            assert_eq!(result.skipped_changed, 1, "{backend:?} {phase:?}");
            fs::remove_dir_all(home.join("Documents")).unwrap();
        }
    }
}

#[test]
fn a_candidate_replaced_by_a_symlink_is_not_followed() {
    if !isolated_home::run_in_child("a_candidate_replaced_by_a_symlink_is_not_followed") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let files = fixture(&home);
        let target = files[1].clone();
        let result = search(
            &home,
            backend,
            None,
            once(files[0].clone(), DuplicatePhase::PrefixHashing, move |p| {
                fs::remove_file(p).unwrap();
                symlink(&target, p).unwrap();
            }),
        );
        assert_eq!(
            grouped(&result),
            vec![names(&[&files[1], &files[2]])],
            "{backend:?}"
        );
        assert_eq!(result.skipped_changed, 1);
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn a_candidate_replaced_by_another_regular_file_is_not_trusted() {
    if !isolated_home::run_in_child("a_candidate_replaced_by_another_regular_file_is_not_trusted") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let files = fixture(&home);
        // Same name, same size, same content, but a different file than the one discovered.
        let result = search(
            &home,
            backend,
            None,
            once(files[0].clone(), DuplicatePhase::Hashing, |p| {
                let staged = p.with_extension("new");
                fs::write(&staged, vec![7u8; SIZE]).unwrap();
                fs::rename(&staged, p).unwrap();
            }),
        );
        assert_eq!(
            grouped(&result),
            vec![names(&[&files[1], &files[2]])],
            "{backend:?}"
        );
        assert_eq!(result.skipped_changed, 1);
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn a_replaced_parent_directory_is_noticed() {
    if !isolated_home::run_in_child("a_replaced_parent_directory_is_noticed") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let dir = home.join("Documents/one");
        let a = dir.join("a");
        let b = home.join("Documents/two/b");
        write(&a, &vec![3u8; SIZE]);
        write(&b, &vec![3u8; SIZE]);
        let result = search(
            &home,
            backend,
            None,
            once(a.clone(), DuplicatePhase::PrefixHashing, |p| {
                let parent = p.parent().unwrap();
                fs::rename(parent, parent.with_file_name("moved")).unwrap();
                write(p, &vec![3u8; SIZE]);
            }),
        );
        assert!(result.groups.is_empty(), "{backend:?}: {:?}", result.groups);
        assert_eq!(result.skipped_changed, 1);
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn a_file_modified_while_it_is_hashed_is_not_grouped() {
    if !isolated_home::run_in_child("a_file_modified_while_it_is_hashed_is_not_grouped") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        // Large enough that the full read takes a while; a writer keeps rewriting the same bytes
        // (content and length unchanged, modification time moving) from the moment it is named.
        let big = 48 * 1024 * 1024;
        let dir = home.join("Documents/big");
        let files: Vec<PathBuf> = ["a", "b"].iter().map(|n| dir.join(n)).collect();
        for file in &files {
            write(file, &vec![5u8; big]);
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer_stop = std::sync::Arc::clone(&stop);
        let result = search(
            &home,
            backend,
            None,
            once(files[0].clone(), DuplicatePhase::Hashing, move |p| {
                let p = p.to_path_buf();
                let stop = std::sync::Arc::clone(&writer_stop);
                let (started_tx, started) = mpsc::channel();
                std::thread::spawn(move || {
                    use std::io::{Seek, Write};
                    let mut file = fs::OpenOptions::new().write(true).open(&p).unwrap();
                    let mut first = true;
                    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                        file.seek(std::io::SeekFrom::Start(0)).unwrap();
                        file.write_all(&[5u8; 4096]).unwrap();
                        if first {
                            first = false;
                            let _ = started_tx.send(());
                        }
                    }
                });
                started.recv().unwrap();
            }),
        );
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(result.groups.is_empty(), "{backend:?}: {:?}", result.groups);
        assert_eq!(result.skipped_changed, 1, "{backend:?}");
        std::thread::sleep(Duration::from_millis(50));
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn cancelling_while_hashing_returns_promptly_with_nothing() {
    if !isolated_home::run_in_child("cancelling_while_hashing_returns_promptly_with_nothing") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let files = fixture(&home);
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let result = search(
            &home,
            backend,
            Some(cancel),
            once(files[1].clone(), DuplicatePhase::Hashing, move |_| {
                trigger.cancel()
            }),
        );
        assert!(result.groups.is_empty(), "{backend:?}");
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn an_unreadable_candidate_is_reported_as_unreadable() {
    if !isolated_home::run_in_child("an_unreadable_candidate_is_reported_as_unreadable") {
        return;
    }
    if unsafe { libc::geteuid() } == 0 {
        return; // root reads anything; the case cannot be shown
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let files = fixture(&home);
        let result = search(
            &home,
            backend,
            None,
            once(files[0].clone(), DuplicatePhase::PrefixHashing, |p| {
                fs::set_permissions(p, fs::Permissions::from_mode(0o000)).unwrap();
            }),
        );
        assert_eq!(
            grouped(&result),
            vec![names(&[&files[1], &files[2]])],
            "{backend:?}"
        );
        assert_eq!(result.skipped_unreadable, 1, "{backend:?}");
        fs::set_permissions(&files[0], fs::Permissions::from_mode(0o600)).unwrap();
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}

#[test]
fn deleted_and_renamed_candidates_are_skipped() {
    if !isolated_home::run_in_child("deleted_and_renamed_candidates_are_skipped") {
        return;
    }
    let home = isolated_home::home();
    for backend in BACKENDS {
        let dir = home.join("Documents/same");
        let files: Vec<PathBuf> = ["a", "b", "c", "d"].iter().map(|n| dir.join(n)).collect();
        for file in &files {
            write(file, &vec![9u8; SIZE]);
        }
        let (gone, renamed) = (files[0].clone(), files[1].clone());
        let mut acted = 0;
        let result = search(&home, backend, None, move |phase, path| {
            if phase != DuplicatePhase::PrefixHashing {
                return;
            }
            if path == gone && acted & 1 == 0 {
                acted |= 1;
                fs::remove_file(&gone).unwrap();
            }
            if path == renamed && acted & 2 == 0 {
                acted |= 2;
                fs::rename(&renamed, renamed.with_file_name("elsewhere")).unwrap();
            }
        });
        assert_eq!(
            grouped(&result),
            vec![names(&[&files[2], &files[3]])],
            "{backend:?}"
        );
        assert_eq!(result.skipped_changed, 2, "{backend:?}");
        fs::remove_dir_all(home.join("Documents")).unwrap();
    }
}
