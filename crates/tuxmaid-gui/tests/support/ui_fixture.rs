//! Deterministic populated view state shared by the headless layout tests and the
//! developer-only screenshot harness. Nothing here scans the real filesystem.

use std::collections::HashSet;
use std::path::PathBuf;
use tuxmaid_core::developer::DeveloperSection;
use tuxmaid_core::duplicates::DuplicateGroup;
use tuxmaid_core::large_files::LargeOldFile;
use tuxmaid_core::purge::ProjectArtifact;
use tuxmaid_gui::views::developer::DeveloperStorageViewState;
use tuxmaid_gui::views::duplicates::DuplicateFinderViewState;
use tuxmaid_gui::views::large_files::LargeFilesViewState;
use tuxmaid_gui::views::project_purge::ProjectPurgeViewState;

pub fn populated_developer_state() -> DeveloperStorageViewState {
    let sections = [
        (
            "Node package managers and global caches",
            "~/.npm/_cacache and ~/.yarn/berry/cache",
            12_889_112_445,
            true,
        ),
        (
            "Rust build artifacts and cargo registry sources",
            "~/Library/Caches/org.rust-lang.cargo and ~/Projects/uzun-proje-dizini/target",
            8_112_889_004,
            true,
        ),
        (
            "Homebrew download cache",
            "~/Library/Caches/Homebrew",
            4_889_112_339,
            true,
        ),
        (
            "Xcode DerivedData and simulator runtimes",
            "~/Library/Developer/Xcode/DerivedData",
            22_112_889_004,
            false,
        ),
    ];
    DeveloperStorageViewState {
        is_scanning: false,
        has_scanned: true,
        managed: None,
        sections: sections
            .into_iter()
            .map(|(name, path, bytes, cleanable)| DeveloperSection {
                name: name.to_string(),
                path: Some(path.to_string()),
                bytes,
                description: "Rebuildable cache".to_string(),
                cleanable,
                action_type: "delete_children".to_string(),
            })
            .collect(),
    }
}

pub fn populated_project_purge_state() -> ProjectPurgeViewState {
    let artifacts = [
        (
            "node_modules",
            "/home/tester/Projects/uzun-proje-dizini/node_modules",
            "uzun-proje-dizini",
            3_112_889_004,
        ),
        (
            "target",
            "/home/tester/Projects/ikinci-proje/target",
            "ikinci-proje",
            8_889_112_445,
        ),
        (
            ".venv",
            "/home/tester/Projects/veri-bilimi-calisma-alani/.venv",
            "veri-bilimi-calisma-alani",
            1_889_004_112,
        ),
    ];
    ProjectPurgeViewState {
        search_paths: vec![PathBuf::from("/home/tester/Projects")],
        selected_paths: HashSet::new(),
        is_scanning: false,
        artifacts: artifacts
            .into_iter()
            .map(|(name, path, project_name, bytes)| ProjectArtifact {
                name: name.to_string(),
                path: path.to_string(),
                project_path: format!("/home/tester/Projects/{project_name}"),
                project_name: project_name.to_string(),
                bytes,
                artifact_type: "build".to_string(),
            })
            .collect(),
    }
}

pub fn populated_large_files_state() -> LargeFilesViewState {
    let files = [
        (
            "Uzun İsimli Büyük Video Prodüksiyon Arşivi 2025.mov",
            "/home/tester/Movies/Arsiv/Uzun İsimli Büyük Video Prodüksiyon Arşivi 2025.mov",
            18_889_112_445,
        ),
        (
            "veritabani-yedek-2025-11-18.sql",
            "/home/tester/Documents/Yedekler/veritabani-yedek-2025-11-18.sql",
            6_112_889_004,
        ),
        (
            "Tasarım Varlık Kütüphanesi Arşivi.psd",
            "/home/tester/Downloads/Tasarım Varlık Kütüphanesi Arşivi.psd",
            4_889_004_112,
        ),
    ];
    LargeFilesViewState {
        search_paths: vec![PathBuf::from("/home/tester")],
        min_size_bytes: 500 * 1024 * 1024,
        older_than_days: None,
        selected_paths: HashSet::new(),
        is_scanning: false,
        has_scanned: true,
        files: files
            .into_iter()
            .map(|(name, path, size)| LargeOldFile {
                path: path.to_string(),
                name: name.to_string(),
                size,
                modified: "2025-11-18 08:33:02".to_string(),
                extension: "mov".to_string(),
            })
            .collect(),
    }
}

pub fn populated_duplicates_state() -> DuplicateFinderViewState {
    let groups = (0..4)
        .map(|index| DuplicateGroup {
            hash: format!("fixture-hash-{index}"),
            size: 889_112_004 + index * 1024,
            files: vec![
                format!("/home/tester/Downloads/uzun-dosya-adi-kopya-{index}.dmg"),
                format!("/home/tester/Documents/Arsiv/uzun-dosya-adi-kopya-{index}.dmg"),
            ],
        })
        .collect();
    DuplicateFinderViewState {
        search_paths: vec![PathBuf::from("/home/tester/Downloads")],
        min_size_bytes: 1024 * 1024,
        groups,
        selected_paths: HashSet::new(),
        is_scanning: false,
        has_scanned: true,
        skipped_changed: 0,
        skipped_unreadable: 0,
    }
}
