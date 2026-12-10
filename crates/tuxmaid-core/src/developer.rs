use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::cancellation::CancellationToken;
use crate::cleaner::Cleaner;
use crate::safety::dirs_home;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeveloperSection {
    pub name: String,
    pub path: Option<String>,
    pub bytes: u64,
    pub description: String,
    pub cleanable: bool,
    pub action_type: String, // "delete_children", "command", "trash"
}

pub struct DeveloperStorageCenter;

/// Which base directory a section's path is relative to.
#[derive(Clone, Copy)]
enum Base {
    Home,
    Cache,
}

/// One known developer-tool location.
struct SectionSpec {
    name: &'static str,
    base: Base,
    relative: &'static str,
    description: &'static str,
    /// `delete_children` (cleanable) or `info` (shown with its size and the owning tool's own
    /// clean command, never deleted by TuxMaid).
    action: &'static str,
}

/// Every developer location TuxMaid knows. Only `delete_children` entries are cleanable, and
/// each of them is a pure download or build cache the owning tool recreates on demand. Stores
/// that installed environments or offline builds depend on are `info` only.
const SECTIONS: &[SectionSpec] = &[
    SectionSpec {
        name: "Rust / Cargo Registry Archives",
        base: Base::Home,
        relative: ".cargo/registry/cache",
        description: "Downloaded .crate archive packages",
        action: "delete_children",
    },
    SectionSpec {
        name: "Rust / Cargo Git Repositories",
        base: Base::Home,
        relative: ".cargo/git/db",
        description: "Cloned git dependencies for Cargo projects",
        action: "delete_children",
    },
    SectionSpec {
        name: "npm Cache",
        base: Base::Home,
        relative: ".npm/_cacache",
        description: "Content-addressable tarball cache for npm",
        action: "delete_children",
    },
    SectionSpec {
        name: "Yarn Cache",
        base: Base::Cache,
        relative: "yarn",
        description: "Yarn classic package cache",
        action: "delete_children",
    },
    SectionSpec {
        name: "Bun Cache",
        base: Base::Home,
        relative: ".bun/install/cache",
        description: "Bun package install cache",
        action: "delete_children",
    },
    SectionSpec {
        name: "pnpm Store",
        base: Base::Home,
        relative: ".local/share/pnpm/store",
        description: "Hard-linked content-addressable store; clean it with `pnpm store prune`",
        action: "info",
    },
    SectionSpec {
        name: "pip Cache",
        base: Base::Cache,
        relative: "pip",
        description: "Python wheel and source download cache",
        action: "delete_children",
    },
    SectionSpec {
        name: "Poetry Cache",
        base: Base::Cache,
        relative: "pypoetry/cache",
        description: "Poetry package metadata cache; virtual environments are kept",
        action: "delete_children",
    },
    SectionSpec {
        name: "Poetry Artifacts",
        base: Base::Cache,
        relative: "pypoetry/artifacts",
        description: "Downloaded Poetry wheels and sdists; virtual environments are kept",
        action: "delete_children",
    },
    SectionSpec {
        name: "uv Cache",
        base: Base::Cache,
        relative: "uv",
        description: "Environments may link into this cache; clean it with `uv cache clean`",
        action: "info",
    },
    SectionSpec {
        name: "Go Build Cache",
        base: Base::Cache,
        relative: "go-build",
        description: "Compiled Go package cache, rebuilt on demand",
        action: "delete_children",
    },
    SectionSpec {
        name: "Go Module Cache",
        base: Base::Home,
        relative: "go/pkg/mod",
        description: "Read-only module downloads; clean them with `go clean -modcache`",
        action: "info",
    },
    SectionSpec {
        name: "Gradle Caches",
        base: Base::Home,
        relative: ".gradle/caches",
        description: "Downloaded dependencies and transform caches for Gradle",
        action: "delete_children",
    },
    SectionSpec {
        name: "Maven Repository",
        base: Base::Home,
        relative: ".m2/repository",
        description: "Local Maven artifacts; offline builds depend on it",
        action: "info",
    },
    SectionSpec {
        name: "Dart / Flutter Pub Cache",
        base: Base::Home,
        relative: ".pub-cache",
        description: "Pub packages; clean them with `dart pub cache clean`",
        action: "info",
    },
    SectionSpec {
        name: "Android SDK",
        base: Base::Home,
        relative: "Android/Sdk",
        description: "Installed Android SDK packages; manage them with sdkmanager",
        action: "info",
    },
    SectionSpec {
        name: "Android Virtual Devices (AVD)",
        base: Base::Home,
        relative: ".android/avd",
        description: "Configured Android emulator virtual device disks",
        action: "info",
    },
    SectionSpec {
        name: "node-gyp Headers",
        base: Base::Cache,
        relative: "node-gyp",
        description: "Downloaded Node.js headers for native addon builds",
        action: "delete_children",
    },
    SectionSpec {
        name: "Electron Downloads",
        base: Base::Cache,
        relative: "electron",
        description: "Cached Electron release archives",
        action: "delete_children",
    },
    SectionSpec {
        name: "sccache",
        base: Base::Cache,
        relative: "sccache",
        description: "Shared compilation cache for Rust and C/C++",
        action: "delete_children",
    },
    SectionSpec {
        name: "ccache",
        base: Base::Cache,
        relative: "ccache",
        description: "C/C++ compiler cache with its own configuration; clean it with `ccache -C`",
        action: "info",
    },
    SectionSpec {
        name: "Podman Storage",
        base: Base::Home,
        relative: ".local/share/containers/storage",
        description: "Rootless container images and layers; manage them with `podman system prune`",
        action: "info",
    },
];

fn base_dir(base: Base) -> Option<PathBuf> {
    match base {
        Base::Home => dirs_home(),
        Base::Cache => tuxmaid_linux::xdg::cache_home(),
    }
}

impl DeveloperStorageCenter {
    pub fn scan_storage(cancellation: Option<&CancellationToken>) -> Vec<DeveloperSection> {
        Self::sections_measured_by(cancellation, crate::system::size_of_for_scan)
    }

    /// The sections, each measured by `measure`: the scan's estimate (`size_of_for_scan`, which
    /// may use the engine) for the page, the plain sequential `size_of` when an operation
    /// revalidates a reviewed section — an operation never waits for scan workers.
    fn sections_measured_by(
        cancellation: Option<&CancellationToken>,
        measure: fn(&Path, Option<&CancellationToken>) -> u64,
    ) -> Vec<DeveloperSection> {
        let mut sections = Vec::new();
        for spec in SECTIONS {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                break;
            }
            let Some(base) = base_dir(spec.base) else {
                continue;
            };
            let path = base.join(spec.relative);
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let bytes = measure(&path, cancellation);
            sections.push(DeveloperSection {
                name: spec.name.into(),
                path: Some(path.to_string_lossy().to_string()),
                bytes,
                description: spec.description.into(),
                cleanable: spec.action == "delete_children",
                action_type: spec.action.into(),
            });
        }
        sections.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        sections
    }

    /// Every path a cleanable developer section may point at, without measuring anything.
    ///
    /// Smart Clean revalidates a developer item against this list at execution, so a forged or
    /// stale item cannot turn another allowed root (for example `~/.m2/repository`) into a
    /// recursive cleanup target.
    pub fn cleanable_section_paths() -> Vec<PathBuf> {
        SECTIONS
            .iter()
            .filter(|spec| spec.action == "delete_children")
            .filter_map(|spec| base_dir(spec.base).map(|base| base.join(spec.relative)))
            .collect()
    }

    pub fn validate_developer_path(raw: &Path) -> Result<PathBuf, crate::safety::PathSafetyError> {
        let path = crate::safety::PathSafety::lexical(raw)?;
        let home = dirs_home().ok_or_else(|| {
            crate::safety::PathSafetyError::EmptyOrSuspicious("no home directory".into())
        })?;
        if path == home || !path.starts_with(&home) {
            return Err(crate::safety::PathSafetyError::OutsideCleanupRoots(path));
        }
        crate::safety::PathSafety::default().validate_deletion_path(&path)?;
        crate::safety::PathSafety::reject_symlink_ancestors(&path)?;
        Ok(path)
    }

    pub fn reviewed_item(section: &DeveloperSection) -> Result<crate::models::CleanupItem, String> {
        let path_str = section
            .path
            .as_ref()
            .ok_or_else(|| "No path associated with this section".to_string())?;
        let path = Self::validate_developer_path(Path::new(path_str))
            .map_err(|error| error.to_string())?;

        // A section is only executable if it is still the exact, currently discovered
        // cache belonging to the owning tool. This prevents a stale or forged section
        // from turning an arbitrary home directory into a recursive cleanup target.
        let current = Self::sections_measured_by(None, crate::system::size_of)
            .into_iter()
            .find(|candidate| {
                candidate.name == section.name
                    && candidate.path.as_deref() == Some(path_str)
                    && candidate.action_type == section.action_type
            })
            .ok_or_else(|| "Developer cache changed or is no longer recognized".to_string())?;
        if !current.cleanable || current.bytes == 0 {
            return Err("Developer cache is not cleanable".into());
        }
        let action = match current.action_type.as_str() {
            "delete_children" => crate::models::CleanupAction::remove_children(),
            "trash" => crate::models::CleanupAction::move_to_trash(),
            _ => {
                return Err(format!(
                    "Action type {} is not directly cleanable",
                    current.action_type
                ))
            }
        };
        Ok(crate::models::CleanupItem::new(
            crate::models::CleanupCategory::Developer,
            current.name,
            Some(path),
            current.bytes,
            crate::models::RiskLevel::Moderate,
            current.description,
            action,
        ))
    }

    /// Clean one reviewed section. `expected` is the identity of its folder that the review
    /// recorded.
    pub fn clean_section(
        section: &DeveloperSection,
        expected: Option<&str>,
        tree: Option<std::sync::Arc<crate::fs_ops::ReviewedTree>>,
        cleaner: &Cleaner,
    ) -> Result<crate::models::OperationResult, String> {
        let mut item = Self::reviewed_item(section)?;
        item.reviewed_identity = expected.map(str::to_string);
        item.reviewed_tree = tree;
        let result = cleaner.execute(&[item], true, false, |_, _, _, _| {})?;
        if result.failed > 0 {
            return Err(result
                .details
                .first()
                .cloned()
                .unwrap_or_else(|| "Developer cache cleanup failed".into()));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cleanable_section_is_inside_a_deletion_allow_root() {
        let safety = crate::safety::PathSafety::default();
        for path in DeveloperStorageCenter::cleanable_section_paths() {
            let child = path.join("entry");
            assert!(
                safety
                    .allowed_roots
                    .iter()
                    .any(|root| child.starts_with(root)),
                "{} must be below an allow-root",
                path.display()
            );
        }
    }

    #[test]
    fn stores_that_environments_depend_on_are_never_cleanable() {
        for spec in SECTIONS {
            if [
                "pnpm Store",
                "uv Cache",
                "Go Module Cache",
                "Maven Repository",
                "Podman Storage",
            ]
            .contains(&spec.name)
            {
                assert_eq!(spec.action, "info", "{} must be info only", spec.name);
            }
        }
    }
}
