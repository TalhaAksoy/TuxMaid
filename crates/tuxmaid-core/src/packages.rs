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

// ── Download-cache cleaning ─────────────────────────────────────────────────────────────────────
//
// Cleaning uses the manager's own command (`pacman -Sc`, `apt-get clean`). The review lists what
// that command will remove, computed from the cache as it is now; the root helper recomputes the
// listing, refuses if it changed or the manager is busy, runs the command, and reports what was
// actually removed so any difference from the review is visible.

/// The managers whose cache cleaning TuxMaid offers. DNF and Zypper stay read-only until their
/// cleaning semantics are verified in containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheManager {
    Pacman,
    Apt,
}

impl CacheManager {
    pub fn from_manager(manager: Manager) -> Option<Self> {
        match manager {
            Manager::Pacman => Some(Self::Pacman),
            Manager::Dpkg => Some(Self::Apt),
            Manager::Rpm => None,
        }
    }

    pub fn cache_dir(self) -> &'static str {
        match self {
            Self::Pacman => "/var/cache/pacman/pkg",
            Self::Apt => "/var/cache/apt/archives",
        }
    }
}

/// Regular files directly in `dir` with their sizes, sorted by name. Folders (pacman's leftover
/// `download-*` directories, APT's `partial/`) are not part of the listing.
pub fn cache_listing(dir: &std::path::Path) -> Vec<(String, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, u64)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = std::fs::symlink_metadata(entry.path()).ok()?;
            meta.is_file()
                .then(|| (entry.file_name().to_string_lossy().to_string(), meta.len()))
        })
        .collect();
    files.sort();
    files
}

/// `name-pkgver-pkgrel-arch.pkg.tar.<ext>[.sig]` → (`name`, `pkgver-pkgrel`).
pub fn parse_pacman_cache_file(file: &str) -> Option<(String, String)> {
    let stem = file.strip_suffix(".sig").unwrap_or(file);
    let base = &stem[..stem.find(".pkg.tar")?];
    let mut parts = base.rsplitn(4, '-');
    let _arch = parts.next()?;
    let pkgrel = parts.next()?;
    let pkgver = parts.next()?;
    let name = parts.next()?;
    (!name.is_empty()).then(|| (name.to_string(), format!("{pkgver}-{pkgrel}")))
}

/// What a cache clean will remove, and a fingerprint of the cache it was computed from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheCleanPreview {
    pub manager: CacheManager,
    /// Files the manager's command removes, with their sizes.
    pub remove: Vec<(String, u64)>,
    /// Files it keeps (pacman keeps the installed versions).
    pub keep: usize,
    /// pacman also removes the sync databases of repositories no longer configured.
    pub unused_sync_dbs: Vec<String>,
    /// SHA-256 of the cache and sync listings the preview was computed from.
    pub listing_sha256: String,
}

impl CacheCleanPreview {
    pub fn remove_bytes(&self) -> u64 {
        self.remove.iter().map(|(_, bytes)| *bytes).sum()
    }
}

fn listing_fingerprint(cache: &[(String, u64)], sync: &[String]) -> String {
    let mut text = String::new();
    for (name, bytes) in cache {
        text.push_str(&format!("{name}\t{bytes}\n"));
    }
    for name in sync {
        text.push_str(&format!("sync\t{name}\n"));
    }
    crate::atomic::sha256_hex(text.as_bytes())
}

/// Pure planning, tested on fixtures: pacman keeps a cached file whose name and version are
/// installed and removes every other package file; APT's clean removes every archive.
pub fn plan_cache_clean(
    manager: CacheManager,
    listing: &[(String, u64)],
    installed: &std::collections::HashMap<String, String>,
    sync_files: &[String],
    configured_repos: &[String],
) -> CacheCleanPreview {
    let mut remove = Vec::new();
    let mut keep = 0;
    for (name, bytes) in listing {
        let removed = match manager {
            CacheManager::Pacman => match parse_pacman_cache_file(name) {
                Some((package, version)) => installed.get(&package) != Some(&version),
                // Not a package file: pacman leaves it alone.
                None => false,
            },
            // `apt-get clean` empties the archive directory except its lock file.
            CacheManager::Apt => name != "lock",
        };
        if removed {
            remove.push((name.clone(), *bytes));
        } else {
            keep += 1;
        }
    }
    let unused_sync_dbs = match manager {
        CacheManager::Pacman => sync_files
            .iter()
            .filter(|file| {
                let repo = file.split('.').next().unwrap_or("");
                !configured_repos.iter().any(|r| r == repo)
            })
            .cloned()
            .collect(),
        CacheManager::Apt => Vec::new(),
    };
    CacheCleanPreview {
        manager,
        listing_sha256: listing_fingerprint(listing, sync_files),
        remove,
        keep,
        unused_sync_dbs,
    }
}

/// The preview from the running system (as the user, read-only).
pub fn cache_clean_preview(manager: CacheManager) -> Result<CacheCleanPreview, String> {
    // The native command cleans every cache directory it is configured with; TuxMaid reviews
    // exactly one, so any other configuration is refused rather than cleaned unseen.
    let configured = provider::configured_cache_dirs(match manager {
        CacheManager::Pacman => Manager::Pacman,
        CacheManager::Apt => Manager::Dpkg,
    })?;
    let expected = manager.cache_dir();
    if configured.len() != 1 || configured[0].trim_end_matches('/') != expected {
        return Err(format!(
            "the package manager is configured with the cache directories {configured:?}; TuxMaid only cleans {expected} when it is the only one"
        ));
    }
    let listing = cache_listing(std::path::Path::new(manager.cache_dir()));
    match manager {
        CacheManager::Pacman => {
            let installed: std::collections::HashMap<String, String> =
                provider::installed(Manager::Pacman)?
                    .into_iter()
                    .map(|p| (p.name, p.version))
                    .collect();
            let mut sync: Vec<String> = std::fs::read_dir("/var/lib/pacman/sync")
                .map(|e| {
                    e.flatten()
                        .map(|f| f.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            sync.sort();
            let repos = provider::pacman_repositories()?;
            Ok(plan_cache_clean(
                manager, &listing, &installed, &sync, &repos,
            ))
        }
        CacheManager::Apt => Ok(plan_cache_clean(
            manager,
            &listing,
            &Default::default(),
            &[],
            &[],
        )),
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn pacman_cache_file_names_parse() {
        assert_eq!(
            parse_pacman_cache_file("which-2.25-1-x86_64.pkg.tar.zst"),
            Some(("which".into(), "2.25-1".into()))
        );
        assert_eq!(
            parse_pacman_cache_file("lib32-glibc-2.44+r3-1-x86_64.pkg.tar.zst.sig"),
            Some(("lib32-glibc".into(), "2.44+r3-1".into()))
        );
        assert_eq!(
            parse_pacman_cache_file("python-3.13.1-1.1-x86_64_v3.pkg.tar.zst"),
            Some(("python".into(), "3.13.1-1.1".into()))
        );
        assert_eq!(parse_pacman_cache_file("download-07qfcE"), None);
    }

    #[test]
    fn pacman_keeps_installed_versions_and_drops_unused_sync_dbs() {
        // The container check: nano downloaded only, which installed.
        let listing = vec![
            ("nano-9.3-1-x86_64.pkg.tar.zst".to_string(), 100),
            ("nano-9.3-1-x86_64.pkg.tar.zst.sig".to_string(), 1),
            ("which-2.25-1-x86_64.pkg.tar.zst".to_string(), 50),
            ("which-2.24-1-x86_64.pkg.tar.zst".to_string(), 49),
        ];
        let installed = [("which".to_string(), "2.25-1".to_string())].into();
        let sync = vec![
            "core.db".into(),
            "extra.db".into(),
            "gone.db".into(),
            "gone.db.sig".into(),
        ];
        let preview = plan_cache_clean(
            CacheManager::Pacman,
            &listing,
            &installed,
            &sync,
            &["core".into(), "extra".into()],
        );
        let removed: Vec<&str> = preview.remove.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            removed,
            [
                "nano-9.3-1-x86_64.pkg.tar.zst",
                "nano-9.3-1-x86_64.pkg.tar.zst.sig",
                "which-2.24-1-x86_64.pkg.tar.zst"
            ]
        );
        assert_eq!(preview.keep, 1);
        assert_eq!(preview.unused_sync_dbs, ["gone.db", "gone.db.sig"]);
        assert_eq!(preview.remove_bytes(), 150);
        // Any change to the cache changes the fingerprint.
        let mut changed = listing.clone();
        changed.push(("new-1-1-x86_64.pkg.tar.zst".into(), 5));
        let other = plan_cache_clean(CacheManager::Pacman, &changed, &installed, &sync, &[]);
        assert_ne!(preview.listing_sha256, other.listing_sha256);
    }

    #[test]
    fn apt_clean_removes_every_archive() {
        let listing = vec![
            ("lock".to_string(), 0),
            ("nano_7.2_amd64.deb".to_string(), 10),
            ("notes.txt".to_string(), 3),
        ];
        let preview = plan_cache_clean(CacheManager::Apt, &listing, &Default::default(), &[], &[]);
        assert_eq!(
            preview.remove,
            [
                ("nano_7.2_amd64.deb".to_string(), 10),
                ("notes.txt".to_string(), 3)
            ],
            "apt-get clean removes every file but the lock"
        );
        assert_eq!(preview.keep, 1);
    }
}

// ── Package removal ─────────────────────────────────────────────────────────────────────────────
//
// Removal never cascades: pacman -R, dpkg --remove and rpm -e remove exactly the named packages
// and refuse (without removing anything) when another installed package still needs one of them,
// which was verified in disposable containers. The review is the native simulation of that exact
// set; essential packages are refused before any simulation.

/// One package the review removes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovalTarget {
    pub name: String,
    pub version: String,
    pub bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovalPreview {
    pub manager: Manager,
    pub targets: Vec<RemovalTarget>,
}

/// Plan removing exactly `names`: each must be installed and not essential, and the manager's
/// own simulation must agree to remove exactly these packages and nothing else.
pub fn removal_preview(manager: Manager, names: &[String]) -> Result<RemovalPreview, String> {
    let mut names: Vec<String> = names.to_vec();
    names.sort();
    names.dedup();
    let inventory = build_inventory(
        manager,
        provider::installed(manager)?,
        &[],
        &if manager == Manager::Rpm {
            provider::dnf_protected()
        } else {
            Vec::new()
        },
    );
    let mut targets = Vec::new();
    for name in &names {
        let row = inventory
            .rows
            .iter()
            .find(|row| &row.name == name)
            .ok_or_else(|| format!("{name} is not installed"))?;
        if let Some(reason) = row.essential {
            return Err(format!(
                "{name} is {reason} and is never removed by TuxMaid"
            ));
        }
        targets.push(RemovalTarget {
            name: name.clone(),
            version: row.version.clone(),
            bytes: row.bytes,
        });
    }
    let simulated: Vec<String> = match manager {
        Manager::Pacman => provider::pacman_removal_preview(&names)?
            .into_iter()
            .map(|(name, _)| name)
            .collect(),
        Manager::Dpkg => provider::dpkg_removal_preview(&names)?,
        Manager::Rpm => {
            provider::rpm_removal_check(&names)?;
            names.clone()
        }
    };
    let mut simulated = simulated;
    simulated.sort();
    simulated.dedup();
    if simulated != names {
        return Err(format!(
            "the package manager would remove {} instead of exactly {}; nothing is offered",
            simulated.join(", "),
            names.join(", ")
        ));
    }
    Ok(RemovalPreview { manager, targets })
}
