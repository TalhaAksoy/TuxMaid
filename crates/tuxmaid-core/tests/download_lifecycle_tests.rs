//! End-to-end review lifecycle for disposable downloads: scan, cancel, execute, audit and
//! restore.
//!
//! The test re-executes itself through `isolated_home::run_in_child`, so `HOME`, `TMPDIR` and
//! every `XDG_*` base variable point at a disposable fixture before any core call. It can never
//! reach the real Downloads folder, the real `~/.local/share/Trash` or the real audit log, and the
//! parent process never changes its own environment.

#[path = "support/isolated_home.rs"]
mod isolated_home;

use std::fs;
use std::path::{Path, PathBuf};
use tuxmaid_core::operations::{OperationService, TrashSource};
use tuxmaid_core::recovery::RecoveryCenter;
use tuxmaid_core::smart_downloads::SmartDownloadsScanner;

struct IsolatedHome {
    home: PathBuf,
}

impl IsolatedHome {
    fn new() -> Self {
        let home = isolated_home::home();
        // Core creates `Trash/{files,info}` and the audit folder itself, but never invents the
        // XDG data home.
        for directory in ["Downloads", ".local/share"] {
            fs::create_dir_all(home.join(directory)).expect("fixture home directory");
        }
        Self { home }
    }

    fn downloads(&self) -> PathBuf {
        self.home.join("Downloads")
    }

    fn trash(&self) -> PathBuf {
        self.home.join(".local/share/Trash")
    }

    fn trash_entries(&self) -> Vec<PathBuf> {
        match fs::read_dir(self.trash().join("files")) {
            Ok(entries) => entries
                .map(|entry| entry.expect("Trash entry").path())
                .collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("fixture Trash: {error}"),
        }
    }
}

fn stage_download(
    service: &OperationService,
    path: &Path,
) -> tuxmaid_core::operations::StagedOperation {
    service
        .stage_trash(TrashSource::Download, vec![path.to_path_buf()])
        .expect("a reviewed disposable download must be stageable")
}

fn audit_trash_path(service: &OperationService, original: &Path) -> PathBuf {
    let original_text = original.to_string_lossy().to_string();
    let record = service
        .audit_history(50)
        .into_iter()
        .find(|record| {
            record.event_type.as_deref() == Some("item")
                && record.status == "success"
                && record.path.as_deref() == Some(original_text.as_str())
        })
        .expect("a successful Trash move must be audited with the original path");
    PathBuf::from(
        record
            .trash_path
            .expect("the audit record must remember the Trash destination"),
    )
}

#[test]
fn disposable_download_cancel_execute_restore_and_collision_refusal() {
    const TEST_NAME: &str = "disposable_download_cancel_execute_restore_and_collision_refusal";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let fixture = IsolatedHome::new();
    let service = OperationService::new();
    let original_bytes = b"disposable download payload".to_vec();

    let download = fixture.downloads().join("quarterly-report.zip");
    fs::write(&download, &original_bytes).expect("fixture download");

    let scanned = SmartDownloadsScanner::scan(0, None);
    assert!(
        scanned
            .archives
            .iter()
            .any(|item| Path::new(&item.path) == download),
        "the isolated scan must report the disposable download"
    );

    // Scan -> review -> cancel: dropping a staged operation without executing must leave the file.
    let cancelled = stage_download(&service, &download);
    let cancelled_plan = cancelled.plan();
    assert_eq!(
        cancelled_plan.items.len(),
        1,
        "the cancelled review must describe exactly the staged download"
    );
    assert_eq!(cancelled_plan.items[0].target, download.to_string_lossy());
    drop(cancelled);
    assert!(
        download.is_file(),
        "a cancelled review must not move the file"
    );
    assert_eq!(
        fs::read(&download).expect("download survives"),
        original_bytes
    );
    assert!(
        fixture.trash_entries().is_empty(),
        "a cancelled review must not write into Trash"
    );
    assert_eq!(
        service.audit_history(10).len(),
        0,
        "a cancelled review must not produce an audit record"
    );

    // Scan -> review -> execute: the file moves to Trash and the move is audited.
    let staged = stage_download(&service, &download);
    // Downloads are the user's files, so the reviewed move carries the user-file opt-in.
    let report = service
        .execute(staged, true)
        .expect("reviewed Trash move must execute");
    assert_eq!(report.failed, 0, "no reviewed step may fail: {report:?}");
    assert!(
        report.trashed_bytes > 0,
        "a Trash move reports processed bytes"
    );
    assert!(!download.exists(), "an executed move removes the source");
    let trash_path = audit_trash_path(&service, &download);
    assert!(trash_path.is_file(), "the audited Trash item must exist");
    assert_eq!(
        trash_path,
        fixture.trash().join("files/quarterly-report.zip"),
        "the move must land in the freedesktop home Trash"
    );
    let info = fixture.trash().join("info/quarterly-report.zip.trashinfo");
    let info_text = fs::read_to_string(&info).expect("the move must write its .trashinfo");
    let parsed = tuxmaid_core::trash::parse_trashinfo(&info_text).expect("valid .trashinfo");
    assert_eq!(
        parsed.path, download,
        "the .trashinfo must name the original path"
    );
    assert_eq!(
        fs::read(&trash_path).expect("trashed bytes"),
        original_bytes,
        "the Trash copy must keep the original bytes"
    );

    // Public recovery call: RecoveryCenter::restore moves the audited Trash item back, so the
    // original path is recreated with the same bytes.
    let restored = RecoveryCenter::restore(&trash_path, &download).expect("restore from Trash");
    assert_eq!(restored, download);
    assert_eq!(
        fs::read(&download).expect("restored bytes"),
        original_bytes,
        "restore must preserve the original byte content"
    );
    assert!(!trash_path.exists(), "restore moves the item out of Trash");
    assert!(!info.exists(), "restore removes the item's .trashinfo");
    assert!(
        service
            .audit_history(20)
            .iter()
            .any(|record| record.event_type.as_deref() == Some("restore")),
        "restore must be audited"
    );

    // A restore collision must be refused and preserve the Trash copy.
    let second_bytes = b"second disposable payload".to_vec();
    let second = fixture.downloads().join("installer-candidate.deb");
    fs::write(&second, &second_bytes).expect("second fixture download");
    let staged = stage_download(&service, &second);
    service
        .execute(staged, true)
        .expect("second reviewed Trash move must execute");
    let second_trash_path = audit_trash_path(&service, &second);
    let occupied_bytes = b"a newer file now occupies the original path".to_vec();
    fs::write(&second, &occupied_bytes).expect("collision fixture");

    let refusal = RecoveryCenter::restore(&second_trash_path, &second);
    assert!(
        refusal.is_err(),
        "restore must refuse an occupied original path"
    );
    assert!(
        second_trash_path.is_file(),
        "a refused restore must keep the Trash copy"
    );
    assert_eq!(
        fs::read(&second_trash_path).expect("preserved Trash bytes"),
        second_bytes,
        "a refused restore must preserve the Trash byte content"
    );
    assert_eq!(
        fs::read(&second).expect("occupying bytes"),
        occupied_bytes,
        "a refused restore must not overwrite the occupying file"
    );
    assert!(
        fixture
            .trash()
            .join("info/installer-candidate.deb.trashinfo")
            .is_file(),
        "a refused restore must keep the item's .trashinfo"
    );

    // Every fixture action stayed below the isolated HOME.
    assert!(
        fixture
            .trash_entries()
            .iter()
            .all(|path| path.starts_with(fixture.trash())),
        "Trash writes must stay inside the disposable fixture home"
    );
}
