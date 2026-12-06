//! Package inventory: what each native package manager has installed, which packages the system
//! cannot do without, which dependencies are orphaned, and how much its download cache holds.
//!
//! Read-only. Removing packages, removing orphans and cleaning caches are not offered yet; when
//! they are, they go through the native manager and a reviewed operation, and the essential marks
//! computed here are what refuses them.

use std::collections::HashSet;
use std::path::PathBuf;

use tuxmaid_linux::packages::{self as provider, InstalledPackage, Manager};

/// Why a package is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Explicit,
    Dependency,
    /// The manager does not record it (rpm, or dpkg without APT's state file).
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageRow {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub bytes: Option<u64>,
    pub reason: Reason,
    /// pacman only: a dependency nothing requires any more.
    pub orphan: bool,
    /// Why removing this package would break the system, when it would.
    pub essential: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInventory {
    pub manager: Manager,
    pub rows: Vec<PackageRow>,
    /// Sum of the installed sizes the manager reported.
    pub installed_bytes: u64,
    pub cache_dir: Option<PathBuf>,
    /// Disk space the download cache uses, when it could be measured.
    pub cache_bytes: Option<u64>,
    /// Anything that could not be read, said plainly.
    pub notes: Vec<String>,
}

impl PackageInventory {
    pub fn orphan_count(&self) -> usize {
        self.rows.iter().filter(|row| row.orphan).count()
    }

    pub fn essential_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.essential.is_some())
            .count()
    }
}

pub const ESSENTIAL_BASE: &str = "part of the base system";
pub const ESSENTIAL_KERNEL: &str = "an installed kernel";
pub const ESSENTIAL_DPKG: &str = "marked Essential by the distribution";
pub const ESSENTIAL_PRIORITY: &str = "required priority";
pub const ESSENTIAL_PROTECTED: &str = "protected by the package manager";
pub const ESSENTIAL_CORE: &str = "core of the system";

fn is_kernel(manager: Manager, name: &str) -> bool {
    match manager {
        Manager::Pacman => {
            name == "linux"
                || (name.starts_with("linux-")
                    && !name.contains("headers")
                    && !name.contains("docs")
                    && !name.contains("firmware")
                    && !name.contains("tools"))
        }
        Manager::Dpkg => name.starts_with("linux-image-"),
        Manager::Rpm => {
            name == "kernel"
                || name.starts_with("kernel-core")
                || name.starts_with("kernel-default")
        }
    }
}

/// Why a package is essential, if it is. `base` is pacman's `base` meta-package with its direct
/// dependencies; `protected` is DNF's protected list.
pub fn essential_reason(
    manager: Manager,
    package: &InstalledPackage,
    base: &HashSet<String>,
    protected: &HashSet<String>,
) -> Option<&'static str> {
    if is_kernel(manager, &package.name) {
        return Some(ESSENTIAL_KERNEL);
    }
    match manager {
        Manager::Pacman => base.contains(&package.name).then_some(ESSENTIAL_BASE),
        Manager::Dpkg => {
            if package.essential_flag {
                Some(ESSENTIAL_DPKG)
            } else if package.priority.as_deref() == Some("required") {
                Some(ESSENTIAL_PRIORITY)
            } else {
                None
            }
        }
        Manager::Rpm => {
            const CORE: &[&str] = &[
                "rpm",
                "glibc",
                "systemd",
                "setup",
                "filesystem",
                "bash",
                "coreutils",
                "dnf5",
                "dnf",
                "zypper",
                "libzypp",
            ];
            if protected.contains(&package.name) {
                Some(ESSENTIAL_PROTECTED)
            } else if CORE.contains(&package.name.as_str()) {
                Some(ESSENTIAL_CORE)
            } else {
                None
            }
        }
    }
}

/// Classify what a manager reported. Pure, so it is tested on captured output.
pub fn build_inventory(
    manager: Manager,
    packages: Vec<InstalledPackage>,
    orphans: &[String],
    protected: &[String],
) -> PackageInventory {
    let base: HashSet<String> = packages
        .iter()
        .find(|package| manager == Manager::Pacman && package.name == "base")
        .map(|base| {
            std::iter::once("base".to_string())
                .chain(base.depends_on.iter().cloned())
                .collect()
        })
        .unwrap_or_default();
    let protected: HashSet<String> = protected.iter().cloned().collect();
    let orphans: HashSet<&str> = orphans.iter().map(String::as_str).collect();
    let mut rows: Vec<PackageRow> = packages
        .iter()
        .map(|package| PackageRow {
            name: package.name.clone(),
            version: package.version.clone(),
            summary: package.summary.clone(),
            bytes: package.installed_bytes,
            reason: match package.explicit {
                Some(true) => Reason::Explicit,
                Some(false) => Reason::Dependency,
                None => Reason::Unknown,
            },
            orphan: orphans.contains(package.name.as_str()),
            essential: essential_reason(manager, package, &base, &protected),
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    PackageInventory {
        manager,
        installed_bytes: rows.iter().filter_map(|row| row.bytes).sum(),
        rows,
        cache_dir: None,
        cache_bytes: None,
        notes: Vec::new(),
    }
}

/// Read one manager's inventory from the running system.
pub fn load(manager: Manager) -> Result<PackageInventory, String> {
    let packages = provider::installed(manager)?;
    let mut notes = Vec::new();
    let orphans = if manager == Manager::Pacman {
        provider::pacman_orphans().unwrap_or_else(|error| {
            notes.push(format!("Orphans could not be listed: {error}"));
            Vec::new()
        })
    } else {
        Vec::new()
    };
    let protected = if manager == Manager::Rpm {
        provider::dnf_protected()
    } else {
        Vec::new()
    };
    let mut inventory = build_inventory(manager, packages, &orphans, &protected);
    inventory.cache_dir = manager.cache_dir();
    inventory.cache_bytes = inventory
        .cache_dir
        .as_deref()
        .map(|dir| crate::system::size_of(dir, None));
    inventory.notes = notes;
    Ok(inventory)
}

/// Every detected manager's inventory, in detection order.
pub fn load_all() -> Vec<(Manager, Result<PackageInventory, String>)> {
    provider::detect()
        .into_iter()
        .map(|manager| (manager, load(manager)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str) -> InstalledPackage {
        InstalledPackage {
            name: name.into(),
            version: "1".into(),
            ..InstalledPackage::default()
        }
    }

    #[test]
    fn pacman_base_and_kernels_are_essential_and_orphans_are_marked() {
        let mut base = package("base");
        base.depends_on = vec!["glibc".into(), "pacman".into()];
        let packages = vec![
            base,
            package("glibc"),
            package("pacman"),
            package("linux"),
            package("linux-zen"),
            package("linux-api-headers"),
            package("linux-firmware"),
            package("leftover-lib"),
            package("firefox"),
        ];
        let inventory = build_inventory(
            Manager::Pacman,
            packages,
            &["leftover-lib".to_string()],
            &[],
        );
        let essential = |name: &str| {
            inventory
                .rows
                .iter()
                .find(|row| row.name == name)
                .unwrap()
                .essential
        };
        assert_eq!(essential("base"), Some(ESSENTIAL_BASE));
        assert_eq!(essential("glibc"), Some(ESSENTIAL_BASE));
        assert_eq!(essential("pacman"), Some(ESSENTIAL_BASE));
        assert_eq!(essential("linux"), Some(ESSENTIAL_KERNEL));
        assert_eq!(essential("linux-zen"), Some(ESSENTIAL_KERNEL));
        assert_eq!(essential("linux-api-headers"), None);
        assert_eq!(essential("firefox"), None);
        assert_eq!(inventory.orphan_count(), 1);
        assert!(
            inventory
                .rows
                .iter()
                .find(|r| r.name == "leftover-lib")
                .unwrap()
                .orphan
        );
    }

    #[test]
    fn dpkg_essential_flag_and_required_priority_are_essential() {
        let mut bash = package("bash");
        bash.essential_flag = true;
        let mut libc = package("libc6");
        libc.priority = Some("required".into());
        let mut editor = package("nano");
        editor.priority = Some("important".into());
        let inventory = build_inventory(
            Manager::Dpkg,
            vec![bash, libc, editor, package("linux-image-6.8.0-31-generic")],
            &[],
            &[],
        );
        let by = |name: &str| {
            inventory
                .rows
                .iter()
                .find(|r| r.name == name)
                .unwrap()
                .essential
        };
        assert_eq!(by("bash"), Some(ESSENTIAL_DPKG));
        assert_eq!(by("libc6"), Some(ESSENTIAL_PRIORITY));
        assert_eq!(by("nano"), None);
        assert_eq!(by("linux-image-6.8.0-31-generic"), Some(ESSENTIAL_KERNEL));
    }

    #[test]
    fn rpm_protected_and_core_packages_are_essential() {
        let inventory = build_inventory(
            Manager::Rpm,
            vec![
                package("sudo"),
                package("rpm"),
                package("kernel-core"),
                package("gimp"),
            ],
            &[],
            &["sudo".to_string()],
        );
        let by = |name: &str| {
            inventory
                .rows
                .iter()
                .find(|r| r.name == name)
                .unwrap()
                .essential
        };
        assert_eq!(by("sudo"), Some(ESSENTIAL_PROTECTED));
        assert_eq!(by("rpm"), Some(ESSENTIAL_CORE));
        assert_eq!(by("kernel-core"), Some(ESSENTIAL_KERNEL));
        assert_eq!(by("gimp"), None);
        assert!(inventory.rows.iter().all(|r| r.reason == Reason::Unknown));
    }
}
