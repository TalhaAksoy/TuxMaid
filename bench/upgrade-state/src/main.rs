//! User state written by one TuxMaid version and read by the next (scripts/test-upgrade.sh).
//!
//!   upgrade-state write    (built from 0.1.0-beta.2): settings, a protection rule, and one real
//!                          reviewed move of a synthetic file to the Trash (history + .trashinfo)
//!   upgrade-state verify   (built from the candidate): reads them, lists the item as restorable,
//!                          restores it, then records one operation of its own
//!
//! HOME and the XDG directories must point into a disposable directory: the caller sets them, and
//! this program refuses to run unless HOME is below the system temporary directory.
use std::fs;
use std::path::PathBuf;
use tuxmaid_core::config::{AppSettings, Config};
use tuxmaid_core::operations::{OperationService, TrashSource};
use tuxmaid_core::recovery::RecoveryCenter;
use tuxmaid_core::reporting::AuditLogger;

fn home() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let temp = std::env::temp_dir();
    assert!(
        home.starts_with(&temp) && home != temp,
        "refusing: HOME {} is not a disposable directory below {}",
        home.display(),
        temp.display()
    );
    home
}

fn trash_one(name: &str, byte: u8) -> PathBuf {
    let file = home().join("Documents").join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, vec![byte; 32 * 1024]).unwrap();
    let service = OperationService::new();
    let staged = service
        .stage_trash(TrashSource::Analyzer, vec![file.clone()])
        .expect("stage the move to the Trash");
    let report = service.execute(staged, true).expect("execute the move");
    assert_eq!(report.failed, 0, "{report:?}");
    assert!(!file.exists());
    file
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let home = home();
    // A real home has its data directory; TuxMaid creates the Trash in it but never invents it.
    fs::create_dir_all(home.join(".local/share")).expect("data home");
    let config = Config::default();
    match mode.as_str() {
        "write" => {
            config
                .save_settings(&AppSettings {
                    language: "tr".into(),
                    theme: "light".into(),
                })
                .expect("save settings");
            config
                .add_rule(&home.join("Documents/keep").to_string_lossy())
                .expect("add a protection rule");
            let file = trash_one("from-beta2.bin", 7);
            println!("written: settings, rule, trashed {}", file.display());
        }
        "verify" => {
            let settings = config.load_settings();
            assert_eq!((settings.language.as_str(), settings.theme.as_str()), ("tr", "light"));
            let rule = home.join("Documents/keep").to_string_lossy().to_string();
            assert!(
                config.patterns(false).expect("rules").iter().any(|r| *r == rule),
                "the protection rule was lost"
            );
            let original = home.join("Documents/from-beta2.bin");
            let history = AuditLogger::default().read_history(50);
            assert!(
                history
                    .iter()
                    .any(|r| r.path.as_deref() == Some(original.to_string_lossy().as_ref())),
                "the beta.2 operation is missing from the history"
            );
            let item = RecoveryCenter::list_restorable(20)
                .into_iter()
                .find(|item| item.original_path == original.to_string_lossy())
                .expect("the beta.2 item is not offered for restore");
            let restored = RecoveryCenter::restore(
                std::path::Path::new(&item.trash_path),
                std::path::Path::new(&item.original_path),
            )
            .expect("restore");
            assert_eq!(fs::read(&restored).unwrap(), vec![7u8; 32 * 1024]);
            let before = AuditLogger::default().read_history(500).len();
            trash_one("from-candidate.bin", 9);
            assert!(AuditLogger::default().read_history(500).len() > before);
            println!(
                "verified: settings, rule, history, restore of the beta.2 item, a new operation \
                 ({} history records)",
                AuditLogger::default().read_history(500).len()
            );
        }
        _ => {
            eprintln!("usage: upgrade-state write|verify");
            std::process::exit(2);
        }
    }
}
