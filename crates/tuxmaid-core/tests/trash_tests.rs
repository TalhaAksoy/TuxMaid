//! freedesktop.org Trash regressions: name reservation, collision handling, restore and the
//! refusal of redirected Trash directories.
//!
//! These are the Linux analogues of the macOS `~/.Trash` exclusivity tests. Every case writes into
//! a Trash, so each one re-executes itself in a child process whose `HOME` and every `XDG_*` base
//! variable point at a disposable fixture. The real `~/.local/share/Trash` is never touched.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::recovery::RecoveryCenter;
use tuxmaid_core::safety::{PathSafety, PathSafetyError};
use tuxmaid_core::trash::{move_to_trash, parse_trashinfo};

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("parent")).expect("parent directory");
    fs::write(path, bytes).expect("fixture file");
}

/// The isolated home with `$XDG_DATA_HOME` present. Core creates `Trash/{files,info}` itself but
/// never invents the data home.
fn prepared_home() -> PathBuf {
    let home = isolated_home::home();
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    home
}

fn trash_root(home: &Path) -> PathBuf {
    home.join(".local/share/Trash")
}

fn info_original(info: &Path) -> PathBuf {
    let text = fs::read_to_string(info).expect("read .trashinfo");
    parse_trashinfo(&text)
        .unwrap_or_else(|| panic!("{} must be a valid .trashinfo: {text}", info.display()))
        .path
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|entry| {
                    entry
                        .expect("directory entry")
                        .file_name()
                        .to_string_lossy()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn two_items_with_the_same_name_both_survive_with_their_own_trashinfo() {
    const TEST_NAME: &str = "two_items_with_the_same_name_both_survive_with_their_own_trashinfo";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let first = home.join("Documents/a/report.txt");
    let second = home.join("Documents/b/report.txt");
    write(&first, b"first report");
    write(&second, b"second report");

    let moved_first = move_to_trash(&first, || Ok(())).expect("trash the first item");
    let moved_second = move_to_trash(&second, || Ok(())).expect("trash the second item");

    let trash = trash_root(&home);
    assert_eq!(moved_first.files_path, trash.join("files/report.txt"));
    assert_eq!(moved_second.files_path, trash.join("files/report.txt.2"));
    assert_eq!(
        moved_first.info_path,
        trash.join("info/report.txt.trashinfo")
    );
    assert_eq!(
        moved_second.info_path,
        trash.join("info/report.txt.2.trashinfo")
    );

    // Neither move overwrote the other.
    assert_eq!(fs::read(&moved_first.files_path).unwrap(), b"first report");
    assert_eq!(
        fs::read(&moved_second.files_path).unwrap(),
        b"second report"
    );
    assert!(!first.exists() && !second.exists());

    // Each `.trashinfo` names its own original, not the other one.
    assert_eq!(info_original(&moved_first.info_path), first);
    assert_eq!(info_original(&moved_second.info_path), second);
    assert_eq!(
        entries(&trash.join("files")),
        ["report.txt", "report.txt.2"]
    );
    assert_eq!(
        entries(&trash.join("info")),
        ["report.txt.2.trashinfo", "report.txt.trashinfo"]
    );

    // The deletion date has the specification's `YYYY-MM-DDThh:mm:ss` form.
    let info = parse_trashinfo(&fs::read_to_string(&moved_first.info_path).unwrap()).unwrap();
    let date = info.deletion_date.expect("DeletionDate");
    assert!(
        date.len() == 19
            && date.chars().enumerate().all(|(i, c)| match i {
                4 | 7 => c == '-',
                10 => c == 'T',
                13 | 16 => c == ':',
                _ => c.is_ascii_digit(),
            }),
        "unexpected DeletionDate {date}"
    );

    // A Trash created by TuxMaid is private to the user.
    for dir in [trash.clone(), trash.join("files"), trash.join("info")] {
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{} must be 0700, is {mode:o}", dir.display());
    }
}

#[test]
fn a_stale_trashinfo_reservation_is_skipped_and_left_untouched() {
    const TEST_NAME: &str = "a_stale_trashinfo_reservation_is_skipped_and_left_untouched";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let trash = trash_root(&home);
    // Another mover (or a crash) left `info/notes.md.trashinfo` without a `files/notes.md`.
    let stale_body =
        b"[Trash Info]\nPath=/somewhere/else/notes.md\nDeletionDate=2020-01-01T00:00:00\n";
    write(&trash.join("info/notes.md.trashinfo"), stale_body);
    fs::create_dir_all(trash.join("files")).expect("files directory");

    let original = home.join("Documents/notes.md");
    write(&original, b"my notes");
    let moved = move_to_trash(&original, || Ok(())).expect("trash past the stale reservation");

    assert_eq!(moved.files_path, trash.join("files/notes.md.2"));
    assert_eq!(moved.info_path, trash.join("info/notes.md.2.trashinfo"));
    assert_eq!(info_original(&moved.info_path), original);
    assert_eq!(
        fs::read(trash.join("info/notes.md.trashinfo")).unwrap(),
        stale_body,
        "the stale reservation belongs to someone else and must stay byte-identical"
    );
    assert!(
        !trash.join("files/notes.md").exists(),
        "the reserved name must not be taken"
    );
}

#[test]
fn an_orphan_in_files_is_never_overwritten_and_its_reservation_is_withdrawn() {
    const TEST_NAME: &str =
        "an_orphan_in_files_is_never_overwritten_and_its_reservation_is_withdrawn";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let trash = trash_root(&home);
    // `files/photo.jpg` exists without a `.trashinfo`, so the info reservation succeeds and only
    // the kernel's RENAME_NOREPLACE can stop the overwrite.
    write(&trash.join("files/photo.jpg"), b"orphaned bytes");
    fs::create_dir_all(trash.join("info")).expect("info directory");

    let original = home.join("Pictures/photo.jpg");
    write(&original, b"new photo");
    let moved = move_to_trash(&original, || Ok(())).expect("trash past the orphan");

    assert_eq!(moved.files_path, trash.join("files/photo.jpg.2"));
    assert_eq!(
        fs::read(trash.join("files/photo.jpg")).unwrap(),
        b"orphaned bytes",
        "an existing Trash entry must never be overwritten"
    );
    assert_eq!(fs::read(&moved.files_path).unwrap(), b"new photo");
    assert_eq!(
        entries(&trash.join("info")),
        ["photo.jpg.2.trashinfo"],
        "the reservation for the refused name must be withdrawn"
    );
}

#[test]
fn a_refused_authorization_moves_nothing_and_reserves_nothing() {
    const TEST_NAME: &str = "a_refused_authorization_moves_nothing_and_reserves_nothing";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let original = home.join("Documents/keep.txt");
    write(&original, b"keep");

    let error = move_to_trash(&original, || {
        Err(PathSafetyError::ProtectedPath(original.clone()))
    })
    .expect_err("a refused authorization must stop the move");
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read(&original).unwrap(), b"keep");
    let trash = trash_root(&home);
    assert!(entries(&trash.join("files")).is_empty());
    assert!(entries(&trash.join("info")).is_empty());

    // A symbolic link is never moved to the Trash, and neither is its target.
    let target = home.join("Documents/target.txt");
    write(&target, b"target");
    let link = home.join("Documents/link.txt");
    symlink(&target, &link).expect("symlink fixture");
    move_to_trash(&link, || Ok(())).expect_err("a symlink must not be trashed");
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read(&target).unwrap(), b"target");
    assert!(entries(&trash.join("files")).is_empty());
    assert!(entries(&trash.join("info")).is_empty());
}

#[test]
fn redirected_trash_directories_fail_closed() {
    const TEST_NAME: &str = "redirected_trash_directories_fail_closed";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let elsewhere = home.join("elsewhere");
    let original = home.join("Documents/item.txt");
    write(&original, b"item");
    let trash = trash_root(&home);

    let assert_refused = |what: &str| {
        let error = move_to_trash(&original, || Ok(()))
            .expect_err("a redirected Trash directory must be refused");
        assert!(
            original.is_file(),
            "{what}: the item must stay in place ({error})"
        );
        assert!(
            entries(&elsewhere).iter().all(|name| name != "item.txt")
                && !elsewhere.join("files/item.txt").exists()
                && !elsewhere.join("Trash/files/item.txt").exists(),
            "{what}: nothing may be written through the link"
        );
    };

    // `Trash` itself is a link.
    fs::create_dir_all(elsewhere.join("files")).unwrap();
    fs::create_dir_all(elsewhere.join("info")).unwrap();
    symlink(&elsewhere, &trash).unwrap();
    assert_refused("Trash");
    assert!(entries(&elsewhere.join("files")).is_empty());
    assert!(entries(&elsewhere.join("info")).is_empty());
    fs::remove_file(&trash).unwrap();

    // `files` is a link.
    fs::create_dir_all(trash.join("info")).unwrap();
    symlink(elsewhere.join("files"), trash.join("files")).unwrap();
    assert_refused("files");
    assert!(entries(&elsewhere.join("files")).is_empty());
    assert!(entries(&trash.join("info")).is_empty());
    fs::remove_file(trash.join("files")).unwrap();

    // `info` is a link.
    fs::remove_dir(trash.join("info")).unwrap();
    fs::create_dir_all(trash.join("files")).unwrap();
    symlink(elsewhere.join("info"), trash.join("info")).unwrap();
    assert_refused("info");
    assert!(entries(&elsewhere.join("info")).is_empty());
    assert!(entries(&trash.join("files")).is_empty());
    fs::remove_file(trash.join("info")).unwrap();
    fs::remove_dir_all(&trash).unwrap();

    // The data home itself is a link: the Trash below it is not where it claims to be.
    let real_data = home.join("real-data");
    fs::create_dir_all(&real_data).unwrap();
    fs::remove_dir(home.join(".local/share")).unwrap();
    symlink(&real_data, home.join(".local/share")).unwrap();
    let error =
        move_to_trash(&original, || Ok(())).expect_err("a symlinked data home must be refused");
    assert!(original.is_file(), "the item must stay in place ({error})");
    assert!(
        entries(&real_data).is_empty(),
        "no Trash may be created through the link"
    );
}

#[test]
fn restore_removes_only_its_own_trashinfo_and_refuses_an_occupied_destination() {
    const TEST_NAME: &str =
        "restore_removes_only_its_own_trashinfo_and_refuses_an_occupied_destination";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let first = home.join("Documents/a/plan.txt");
    let second = home.join("Documents/b/plan.txt");
    write(&first, b"plan a");
    write(&second, b"plan b");
    let cleaner = Cleaner::default();
    let first_trash = cleaner
        .move_analyzer_item_to_trash(&first, None)
        .expect("trash plan a");
    let second_trash = cleaner
        .move_analyzer_item_to_trash(&second, None)
        .expect("trash plan b");
    let trash = trash_root(&home);
    assert_eq!(first_trash, trash.join("files/plan.txt"));
    assert_eq!(second_trash, trash.join("files/plan.txt.2"));

    // An occupied original location is refused: the Trash item and its info stay.
    write(&first, b"a newer plan a");
    let error = RecoveryCenter::restore(&first_trash, &first)
        .expect_err("an occupied destination must be refused");
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(fs::read(&first).unwrap(), b"a newer plan a");
    assert_eq!(fs::read(&first_trash).unwrap(), b"plan a");
    assert!(trash.join("info/plan.txt.trashinfo").is_file());

    // A successful restore moves the item back and removes only its own `.trashinfo`.
    let restored = RecoveryCenter::restore(&second_trash, &second).expect("restore plan b");
    assert_eq!(restored, second);
    assert_eq!(fs::read(&second).unwrap(), b"plan b");
    assert!(!second_trash.exists());
    assert!(
        !trash.join("info/plan.txt.2.trashinfo").exists(),
        "the restored item's .trashinfo must be removed"
    );
    assert!(
        trash.join("info/plan.txt.trashinfo").is_file(),
        "another item's .trashinfo must stay"
    );
    assert_eq!(fs::read(&first_trash).unwrap(), b"plan a");

    // Restoring the same item again finds nothing to restore and changes nothing.
    fs::remove_file(&second).unwrap();
    assert!(RecoveryCenter::restore(&second_trash, &second).is_err());
    assert!(!second.exists());
}

#[test]
fn restore_sources_must_be_direct_children_of_a_trash_files_directory() {
    const TEST_NAME: &str = "restore_sources_must_be_direct_children_of_a_trash_files_directory";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let trash = trash_root(&home);
    let direct = trash.join("files/item.txt");
    write(&direct, b"item");
    let nested = trash.join("files/folder/inner.txt");
    write(&nested, b"inner");
    let info = trash.join("info/item.txt.trashinfo");
    write(&info, b"[Trash Info]\nPath=/x\n");
    let fake_files = home.join("Documents/files/item.txt");
    write(&fake_files, b"not a Trash");
    let old_mac_trash = home.join(".Trash/item.txt");
    write(&old_mac_trash, b"not a Trash on Linux");

    PathSafety::validate_restore_source(&direct).expect("a direct child of the home Trash");
    for refused in [&nested, &info, &fake_files, &old_mac_trash] {
        match PathSafety::validate_restore_source(refused) {
            Err(PathSafetyError::OutsideTrashRoots(path)) => assert_eq!(&path, refused),
            other => panic!(
                "{} must not be a restore source, got {other:?}",
                refused.display()
            ),
        }
    }

    // A symbolic link in the Trash is never a restore source.
    let link = trash.join("files/link.txt");
    symlink(&direct, &link).unwrap();
    assert!(PathSafety::validate_restore_source(&link).is_err());

    // The destination must be below the home folder, never the home folder itself.
    assert!(PathSafety::validate_restore_destination(&home).is_err());
    assert!(PathSafety::validate_restore_destination("/etc/item.txt").is_err());
    PathSafety::validate_restore_destination(home.join("Documents/item.txt"))
        .expect("a destination in an existing folder of the home");
}

#[test]
fn a_per_user_trash_name_outside_a_mount_top_is_not_a_restore_source() {
    const TEST_NAME: &str = "a_per_user_trash_name_outside_a_mount_top_is_not_a_restore_source";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let uid = unsafe { libc::getuid() };
    // A folder merely named like a per-mount Trash, inside an ordinary home folder.
    for fake in [
        home.join(format!("Documents/.Trash-{uid}/files/item.txt")),
        home.join(format!("Documents/.Trash/{uid}/files/item.txt")),
    ] {
        write(&fake, b"not a Trash");
        match PathSafety::validate_restore_source(&fake) {
            Err(PathSafetyError::OutsideTrashRoots(_)) => {}
            other => panic!(
                "{} must not be a restore source, got {other:?}",
                fake.display()
            ),
        }
    }
}

#[test]
fn concurrent_movers_of_the_same_name_never_overwrite_each_other() {
    const TEST_NAME: &str = "concurrent_movers_of_the_same_name_never_overwrite_each_other";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    // Four "instances" (threads here; the reservation is a kernel O_EXCL either way) trash twenty
    // different files that all share one name.
    let sources: Vec<PathBuf> = (0..20)
        .map(|i| {
            let path = home.join(format!("Documents/dir{i}/same.txt"));
            write(&path, format!("content {i}").as_bytes());
            path
        })
        .collect();
    // The movers start together, so they also race to create the Trash directories themselves.
    let start = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = sources
        .chunks(5)
        .map(|chunk| {
            let chunk = chunk.to_vec();
            let start = start.clone();
            std::thread::spawn(move || {
                start.wait();
                chunk
                    .iter()
                    .map(|p| move_to_trash(p, || Ok(())).expect("move").files_path)
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut moved: Vec<PathBuf> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    moved.sort();
    moved.dedup();
    assert_eq!(moved.len(), 20, "every item got its own Trash name");
    let mut contents: Vec<String> = moved
        .iter()
        .map(|p| fs::read_to_string(p).expect("trashed file"))
        .collect();
    contents.sort();
    let mut expected: Vec<String> = (0..20).map(|i| format!("content {i}")).collect();
    expected.sort();
    assert_eq!(contents, expected, "no content was overwritten");
    assert_eq!(entries(&trash_root(&home).join("info")).len(), 20);
}

#[test]
fn corrupt_trash_metadata_neither_blocks_nor_misdirects_a_restore() {
    const TEST_NAME: &str = "corrupt_trash_metadata_neither_blocks_nor_misdirects_a_restore";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let original = home.join("Documents/ledger.csv");
    write(&original, b"a,b,c");
    let trashed = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("trash");
    // Another program scribbles over the .trashinfo, pointing it somewhere else.
    let info = trash_root(&home).join("info/ledger.csv.trashinfo");
    fs::write(
        &info,
        "[Trash Info]\nPath=/etc/passwd\nDeletionDate=garbage\n\u{0}\u{1}",
    )
    .unwrap();

    // Restore follows TuxMaid's audit record (exact original path + object identity), never the
    // forged metadata, and removes the stale info file.
    let restored = RecoveryCenter::restore(&trashed, &original).expect("restore");
    assert_eq!(restored, original);
    assert_eq!(fs::read(&original).unwrap(), b"a,b,c");
    assert!(
        !info.exists(),
        "the corrupt .trashinfo is removed with the restore"
    );
    // A restore can never target a path outside the home folder, whatever metadata claims.
    write(&original, b"second");
    let trashed = Cleaner::default()
        .move_analyzer_item_to_trash(&original, None)
        .expect("trash again");
    assert!(RecoveryCenter::restore(&trashed, Path::new("/etc/passwd")).is_err());
    assert!(
        trashed.exists(),
        "a refused restore leaves the item in the Trash"
    );
}

#[test]
fn permission_denied_fails_the_item_and_leaves_it_in_place() {
    const TEST_NAME: &str = "permission_denied_fails_the_item_and_leaves_it_in_place";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let locked_dir = home.join("Documents/locked");
    let item = locked_dir.join("report.pdf");
    write(&item, b"pdf");
    // Without write permission on its directory the item cannot be unlinked or renamed.
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let error = Cleaner::default()
        .move_analyzer_item_to_trash(&item, None)
        .expect_err("EACCES must fail the move");
    assert!(!error.is_empty());
    assert_eq!(fs::read(&item).unwrap(), b"pdf");
    // No stray reservation is left in the Trash for the refused move.
    let info_dir = trash_root(&home).join("info");
    assert!(entries(&info_dir).is_empty(), "{:?}", entries(&info_dir));
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn an_interrupted_audit_write_loses_neither_later_records_nor_restores() {
    const TEST_NAME: &str = "an_interrupted_audit_write_loses_neither_later_records_nor_restores";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    let first = home.join("Documents/first.txt");
    write(&first, b"one");
    let trashed_first = Cleaner::default()
        .move_analyzer_item_to_trash(&first, None)
        .expect("trash first");

    // A writer killed mid-record: a fragment with an invalid UTF-8 sequence and no newline.
    let log = tuxmaid_core::reporting::AuditLogger::default().log_file;
    let mut damaged = fs::read(&log).unwrap();
    damaged.extend_from_slice(b"{\"timestamp\":\"2026-12-06T10:00:00+00:00\",\"label\":\"\xff\xfe");
    fs::write(&log, damaged).unwrap();

    let second = home.join("Documents/second.txt");
    write(&second, b"two");
    let trashed_second = Cleaner::default()
        .move_analyzer_item_to_trash(&second, None)
        .expect("trash second after the damaged tail");

    let restorable = RecoveryCenter::list_restorable(10);
    for original in [&first, &second] {
        assert!(
            restorable
                .iter()
                .any(|item| Path::new(&item.original_path) == *original),
            "{} must stay restorable after a damaged record",
            original.display()
        );
    }
    RecoveryCenter::restore(&trashed_second, &second).expect("restore the later record");
    RecoveryCenter::restore(&trashed_first, &first).expect("restore the earlier record");
    assert_eq!(fs::read(&first).unwrap(), b"one");
    assert_eq!(fs::read(&second).unwrap(), b"two");
}

/// Environment variable that turns a re-executed copy of
/// `a_mover_killed_at_any_point_never_loses_or_duplicates_an_item` into the worker it kills.
const CRASH_WORKER_DIR: &str = "TUXMAID_TEST_CRASH_WORKER_DIR";
const CRASH_ROUNDS: usize = 24;
const CRASH_ITEMS_PER_ROUND: usize = 60;

fn crash_round_dir(home: &Path, round: usize) -> PathBuf {
    home.join(format!("Documents/crash-r{round:02}"))
}

fn crash_item(home: &Path, round: usize, item: usize) -> PathBuf {
    // Every item of a round has the same file name, so the mover also works through collisions.
    crash_round_dir(home, round).join(format!("d{item:02}/same-r{round:02}.txt"))
}

fn crash_content(round: usize, item: usize) -> Vec<u8> {
    format!("round {round} item {item}").into_bytes()
}

#[test]
fn a_mover_killed_at_any_point_never_loses_or_duplicates_an_item() {
    const TEST_NAME: &str = "a_mover_killed_at_any_point_never_loses_or_duplicates_an_item";
    // Worker role: move every item of one round, then wait to be killed. Only the isolated child
    // below starts a worker, and the worker refuses to run outside that disposable home.
    if let Some(dir) = std::env::var_os(CRASH_WORKER_DIR) {
        assert!(
            isolated_home::is_isolated_child(),
            "the worker runs only in the isolated home"
        );
        let dir = PathBuf::from(dir);
        assert!(dir.starts_with(isolated_home::home()));
        let mut items: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .flat_map(|entry| fs::read_dir(entry.path()).unwrap().flatten())
            .map(|entry| entry.path())
            .collect();
        items.sort();
        for item in items {
            let _ = Cleaner::default().move_analyzer_item_to_trash(&item, None);
        }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = prepared_home();
    for round in 0..CRASH_ROUNDS {
        for item in 0..CRASH_ITEMS_PER_ROUND {
            write(&crash_item(&home, round, item), &crash_content(round, item));
        }
    }

    // The state a mover killed between the `.trashinfo` reservation and the rename leaves behind
    // (that window is too short to hit reliably with a timed kill): a complete reservation whose
    // item is still in place.
    let seeded = crash_item(&home, 0, 0);
    let info_dir = trash_root(&home).join("info");
    fs::create_dir_all(&info_dir).unwrap();
    fs::create_dir_all(trash_root(&home).join("files")).unwrap();
    fs::write(
        info_dir.join("same-r00.txt.trashinfo"),
        tuxmaid_core::trash::trashinfo_contents(
            &tuxmaid_core::trash::encode_trash_path(seeded.as_os_str().as_encoded_bytes()),
            "2026-12-06T10:00:00",
        ),
    )
    .unwrap();

    // SIGKILL a worker at a different point of its progress in every round: before its first
    // move, right after its n-th move completed (so the kill lands inside the next one: between
    // the `.trashinfo` reservation and the rename, or between the rename and the audit record),
    // and in the last round only after it finished. The kill point follows observed progress,
    // not wall-clock time, so a slow machine shifts nothing.
    let files_dir = trash_root(&home).join("files");
    let moved_so_far = || fs::read_dir(&files_dir).map(|d| d.count()).unwrap_or(0);
    let mut killed_with_work_left = 0;
    for round in 0..CRASH_ROUNDS {
        let before = moved_so_far();
        let target = if round == CRASH_ROUNDS - 1 {
            CRASH_ITEMS_PER_ROUND
        } else {
            (round * 7) % CRASH_ITEMS_PER_ROUND
        };
        let mut worker = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "--include-ignored",
                "--test-threads=1",
                TEST_NAME,
            ])
            .env(CRASH_WORKER_DIR, crash_round_dir(&home, round))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("start the worker");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while moved_so_far() < before + target {
            assert!(
                std::time::Instant::now() < deadline,
                "the worker made no progress for 60 s"
            );
            std::thread::yield_now();
        }
        worker.kill().expect("SIGKILL the worker");
        worker.wait().unwrap();
        if (0..CRASH_ITEMS_PER_ROUND).any(|item| crash_item(&home, round, item).exists()) {
            killed_with_work_left += 1;
        }
    }
    assert!(
        killed_with_work_left > 0,
        "at least one worker must die mid-round"
    );

    // Every item exists exactly once: at its original path, or in the Trash with metadata naming
    // that path. A reservation left by a killed mover points at an item that is still in place.
    let trash = trash_root(&home);
    let mut in_trash = std::collections::HashMap::new();
    for entry in fs::read_dir(trash.join("files")).unwrap().flatten() {
        let bytes = fs::read(entry.path()).unwrap();
        let info = trash
            .join("info")
            .join(format!("{}.trashinfo", entry.file_name().to_string_lossy()));
        let original = info_original(&info);
        assert!(
            in_trash.insert(bytes, original).is_none(),
            "an item was duplicated in the Trash"
        );
    }
    let mut orphans = 0;
    for entry in fs::read_dir(trash.join("info")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let files_name = name
            .strip_suffix(".trashinfo")
            .expect("only .trashinfo files");
        if !trash.join("files").join(files_name).exists() {
            // A reservation without its file: the mover died after the O_EXCL create (the body
            // may even be empty) and before the rename. It only uses up a name; the item it
            // names is still in place, or a later mover put it in the Trash under another name.
            orphans += 1;
            let text = fs::read_to_string(entry.path()).unwrap();
            if let Some(info) = parse_trashinfo(&text) {
                assert!(
                    info.path.exists() || in_trash.values().any(|o| o == &info.path),
                    "an orphaned reservation names a lost item: {}",
                    info.path.display()
                );
            }
        }
    }
    assert!(orphans >= 1, "the seeded reservation is still there");
    for round in 0..CRASH_ROUNDS {
        for item in 0..CRASH_ITEMS_PER_ROUND {
            let original = crash_item(&home, round, item);
            let content = crash_content(round, item);
            match in_trash.get(&content) {
                Some(recorded) => {
                    assert!(
                        !original.exists(),
                        "{} is in two places",
                        original.display()
                    );
                    assert_eq!(recorded, &original, "the metadata names the right original");
                }
                None => assert_eq!(
                    fs::read(&original).unwrap_or_default(),
                    content,
                    "{} was lost",
                    original.display()
                ),
            }
        }
    }

    // The audit log survived the kills: every audited move is found, and History restores it.
    let restorable = RecoveryCenter::list_restorable(CRASH_ROUNDS * CRASH_ITEMS_PER_ROUND);
    assert!(restorable.iter().all(|item| item.exists_in_trash));
    let first = restorable
        .first()
        .expect("the last round ran to completion and was audited");
    let restored = RecoveryCenter::restore(
        Path::new(&first.trash_path),
        Path::new(&first.original_path),
    )
    .expect("restore after the kills");
    assert!(restored.exists());

    // Leftover reservations never block a later, uninterrupted move of the remaining items.
    for round in 0..CRASH_ROUNDS {
        for item in 0..CRASH_ITEMS_PER_ROUND {
            let original = crash_item(&home, round, item);
            if original.exists() {
                Cleaner::default()
                    .move_analyzer_item_to_trash(&original, None)
                    .unwrap_or_else(|e| panic!("{} after the kills: {e}", original.display()));
            }
        }
    }
}
