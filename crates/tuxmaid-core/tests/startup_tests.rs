//! Reviewed autostart changes in a disposable home. `XDG_CONFIG_DIRS` is pointed at a fixture
//! inside the child's home, so no real system entry is read or written.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::path::PathBuf;
use tuxmaid_core::operations::OperationService;
use tuxmaid_core::startup::StartupChange;

/// A home with one system entry and one user entry. Runs only inside the isolated child, which is
/// single-threaded, so setting `XDG_CONFIG_DIRS` here cannot race another test.
fn prepared() -> (PathBuf, PathBuf, PathBuf) {
    let home = isolated_home::home();
    let system = home.join("fixture-xdg/autostart");
    let user = home.join(".config/autostart");
    fs::create_dir_all(&system).unwrap();
    fs::create_dir_all(&user).unwrap();
    fs::create_dir_all(home.join(".local/share")).unwrap();
    fs::write(
        system.join("vendor-agent.desktop"),
        "[Desktop Entry]\nType=Application\nName=Vendor Agent\nExec=/usr/bin/vendor-agent\n",
    )
    .unwrap();
    fs::write(
        user.join("my-tool.desktop"),
        "[Desktop Entry]\nType=Application\nName=My Tool\nExec=my-tool --tray\n",
    )
    .unwrap();
    std::env::set_var("XDG_CONFIG_DIRS", home.join("fixture-xdg"));
    (home, system, user)
}

#[test]
fn disabling_a_system_entry_writes_a_user_override_and_never_the_system_file() {
    const TEST_NAME: &str =
        "disabling_a_system_entry_writes_a_user_override_and_never_the_system_file";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let (_, system, user) = prepared();
    let before = fs::read(system.join("vendor-agent.desktop")).unwrap();
    let service = OperationService::default();
    let staged = service
        .stage_startup(StartupChange::Disable {
            id: "vendor-agent.desktop".into(),
        })
        .expect("stage disable");
    service.execute(staged, false).expect("execute disable");
    let override_text = fs::read_to_string(user.join("vendor-agent.desktop")).unwrap();
    assert!(override_text.contains("Hidden=true"));
    assert!(override_text.contains("Exec=/usr/bin/vendor-agent"));
    assert_eq!(
        fs::read(system.join("vendor-agent.desktop")).unwrap(),
        before
    );
    assert!(
        service
            .stage_startup(StartupChange::Disable {
                id: "vendor-agent.desktop".into()
            })
            .is_err(),
        "an already disabled entry cannot be disabled again"
    );

    let staged = service
        .stage_startup(StartupChange::Enable {
            id: "vendor-agent.desktop".into(),
        })
        .expect("stage enable");
    service.execute(staged, false).expect("execute enable");
    let text = fs::read_to_string(user.join("vendor-agent.desktop")).unwrap();
    assert!(text.contains("Hidden=false") && text.contains("X-GNOME-Autostart-enabled=true"));
}

#[test]
fn an_entry_edited_after_review_is_not_overwritten() {
    const TEST_NAME: &str = "an_entry_edited_after_review_is_not_overwritten";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let (_, _, user) = prepared();
    let service = OperationService::default();
    let staged = service
        .stage_startup(StartupChange::Disable {
            id: "my-tool.desktop".into(),
        })
        .expect("stage");
    let edited = "[Desktop Entry]\nType=Application\nName=My Tool\nExec=my-tool --edited\n";
    fs::write(user.join("my-tool.desktop"), edited).unwrap();
    let error = service.execute(staged, false).expect_err("stale review");
    assert!(error.contains("changed since review"), "{error}");
    assert_eq!(
        fs::read_to_string(user.join("my-tool.desktop")).unwrap(),
        edited
    );
}

#[test]
fn adding_never_overwrites_and_removal_is_recoverable_from_history() {
    const TEST_NAME: &str = "adding_never_overwrites_and_removal_is_recoverable_from_history";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let (_, _, user) = prepared();
    let service = OperationService::default();
    let add = StartupChange::Add {
        name: "Backup Helper".into(),
        exec: "backup-helper --quiet".into(),
    };
    let staged = service.stage_startup(add.clone()).expect("stage add");
    service.execute(staged, false).expect("execute add");
    let created = user.join("tuxmaid-backup-helper.desktop");
    assert!(fs::read_to_string(&created)
        .unwrap()
        .contains("Exec=backup-helper --quiet"));
    assert!(
        service.stage_startup(add).is_err(),
        "a second add must not overwrite"
    );

    assert!(
        service
            .stage_startup(StartupChange::Remove {
                id: "vendor-agent.desktop".into()
            })
            .is_err(),
        "system entries are disabled, never removed"
    );
    let staged = service
        .stage_startup(StartupChange::Remove {
            id: "my-tool.desktop".into(),
        })
        .expect("stage remove");
    assert_eq!(
        staged.plan().recovery_summary(),
        tuxmaid_core::review::RecoverySummary::AllRecoverable
    );
    service.execute(staged, false).expect("execute remove");
    assert!(!user.join("my-tool.desktop").exists());
    let restorable = tuxmaid_core::recovery::RecoveryCenter::list_restorable(10);
    let entry = restorable
        .iter()
        .find(|item| item.original_path.ends_with("my-tool.desktop"))
        .expect("History offers the removed entry");
    assert!(entry.exists_in_trash);
    tuxmaid_core::recovery::RecoveryCenter::restore(
        std::path::Path::new(&entry.trash_path),
        &user.join("my-tool.desktop"),
    )
    .expect("restore");
    assert!(user.join("my-tool.desktop").exists());
}
