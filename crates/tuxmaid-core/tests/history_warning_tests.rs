//! A Trash move that happened is never reported as failed because its History record could not be
//! written; it is reported as done, with a warning that says how to restore it.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::os::unix::fs::PermissionsExt;
use tuxmaid_core::cleaner::Cleaner;
use tuxmaid_core::config::Config;
use tuxmaid_core::safety::PathSafety;

#[test]
fn a_trash_move_without_its_history_record_is_done_with_a_warning() {
    const TEST_NAME: &str = "a_trash_move_without_its_history_record_is_done_with_a_warning";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    std::fs::create_dir_all(home.join(".local/share")).unwrap();
    let documents = home.join("Documents");
    std::fs::create_dir_all(&documents).unwrap();
    let file = documents.join("old-report.bin");
    std::fs::write(&file, vec![7u8; 4096]).unwrap();
    let reviewed = tuxmaid_core::fs_ops::identity_of(&file).unwrap();

    let cleaner = Cleaner::new(Config::default());
    // History cannot be written: the log exists and is read-only.
    std::fs::create_dir_all(&cleaner.logger.log_dir).unwrap();
    std::fs::write(&cleaner.logger.log_file, b"").unwrap();
    std::fs::set_permissions(
        &cleaner.logger.log_file,
        std::fs::Permissions::from_mode(0o444),
    )
    .unwrap();

    let destination = cleaner
        .move_bound_item_to_trash(
            &file,
            Some(&reviewed),
            |candidate| PathSafety::validate_user_file_candidate(candidate),
            None,
        )
        .expect("the move happened, so it is not a failure");
    assert!(!file.exists(), "the item left its place");
    assert!(destination.is_file(), "the item is in the Trash");
    let warnings = cleaner.take_warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("History record could not be written"));
}
