//! Smart Clean discovery for Linux.
//!
//! Discovery is read-only. Every candidate carries its category, risk, size and action, and is
//! revalidated against the rule of the scanner that produced it both when the review is staged and
//! again right before execution ([`revalidate_cleanup_items`]).
//!
//! Rules:
//!
//! - **User caches** — direct children of `$XDG_CACHE_HOME`, except caches that hold state, caches
//!   cleaned through their own reviewed route (browsers, developer tools, thumbnails, AUR helpers)
//!   and TuxMaid's own data.
//! - **Thumbnails** — the contents of `$XDG_CACHE_HOME/thumbnails` (freedesktop thumbnail spec).
//! - **Package-manager caches** — user-level AUR helper build caches and developer-tool caches.
//!   System package caches (`/var/cache/pacman/pkg`, APT archives) are only reported, because
//!   cleaning them needs the package manager with administrator authorization.
//! - **Browser caches** — the disposable cache inventory of the browser inspector; the browser
//!   must be closed.
//! - **Installer files** — old `.deb`, `.rpm`, `.pkg.tar.*`, `.run`, `.iso`, … in Downloads and on
//!   the Desktop; moved to the Trash, never deleted.
//! - **Crash reports** — user-owned `.crash` files in `/var/crash` (Apport).
//! - **Temporary files** — user-owned entries in `/tmp` and `/var/tmp` that are older than three
//!   days and that no process of the user has open (file descriptor or working directory).
//! - **Trash** — each item of the home Trash, listed one by one in the review.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::browser_storage::BrowserStorageInspector;
use crate::cancellation::CancellationToken;
use crate::config::Config;
use crate::developer::DeveloperStorageCenter;
use crate::models::{
    CleanupAction, CleanupCategory, CleanupItem, CleanupProfile, RiskLevel, ScanResult,
};
use crate::safety::{dirs_home, PathSafety};
use crate::system::human_bytes;

const MIN_CACHE_BYTES: u64 = 1024;

/// A temporary entry younger than this may still belong to running work (a clone, a build or a
/// download), so the temporary-file sweep leaves it alone.
pub const TEMP_MIN_AGE: Duration = Duration::from_secs(3 * 86400);

/// Installers younger than this are probably still wanted.
pub const INSTALLER_MIN_AGE_DAYS: u64 = 30;

/// Apport's crash directory.
pub const CRASH_DIR: &str = "/var/crash";

/// `$XDG_CACHE_HOME` children the generic user-cache sweep never offers.
///
/// Some of them hold state that is not regenerable or is expensive to rebuild, some are cleaned
/// through their own reviewed route (browser inventory with the browser closed, developer
/// sections, thumbnails, AUR helpers), and some are TuxMaid's own. Matching is case-insensitive
/// so a differently cased name is excluded too.
const USER_CACHE_SWEEP_EXCLUDED: &[&str] = &[
    // Own route: browsers.
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "chromium",
    "bravesoftware",
    "microsoft-edge",
    "microsoft-edge-beta",
    "vivaldi",
    "opera",
    "mozilla",
    // Own route: developer sections and their managers.
    "pip",
    "pypoetry",
    "yarn",
    "go-build",
    "node-gyp",
    "electron",
    "sccache",
    "ccache",
    "uv",
    "pnpm",
    // Own route: thumbnails and AUR helpers.
    "thumbnails",
    "yay",
    "paru",
    "pikaur",
    "trizen",
    // Holds state, credentials-adjacent data or expensive downloads.
    "jetbrains",
    "deno",
    "huggingface",
    "keepassxc",
    "evolution",
    "geary",
    "thunderbird",
    "kdeconnect.daemon",
    "virtualenv",
    "nix",
    "tuxmaid",
];

/// AUR helper build caches below `$XDG_CACHE_HOME`.
pub const AUR_HELPER_CACHES: &[&str] = &["yay", "paru", "pikaur", "trizen"];

/// Temporary names that belong to live session infrastructure or hold credentials.
const TEMP_EXCLUDED_PREFIXES: &[&str] = &[
    ".X11-unix",
    ".ICE-unix",
    ".XIM-unix",
    ".font-unix",
    ".Test-unix",
    ".X",
    "systemd-private-",
    "snap-private-tmp",
    "tmux-",
    "ssh-",
    "krb5cc",
    "pulse-",
    "dbus-",
    "sddm-",
    "lost+found",
    "tuxmaid",
];

/// File-name suffixes of downloaded package installers and disk images.
pub const INSTALLER_SUFFIXES: &[&str] = &[
    ".deb",
    ".rpm",
    ".pkg.tar.zst",
    ".pkg.tar.xz",
    ".pkg.tar.gz",
    ".flatpakref",
    ".flatpakrepo",
    ".snap",
    ".run",
    ".iso",
];

#[derive(Default)]
pub struct Scanner {
    pub config: Config,
    pub safety: PathSafety,
}

fn cancelled(cancellation: Option<&CancellationToken>) -> bool {
    cancellation.is_some_and(CancellationToken::is_cancelled)
}

fn cancelled_result(
    items: Vec<CleanupItem>,
    notes: Vec<String>,
    issues: Vec<String>,
) -> ScanResult {
    ScanResult {
        items,
        notes,
        status: "cancelled".into(),
        issues,
    }
}

impl Scanner {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            safety: PathSafety::default(),
        }
    }

    pub fn scan<F>(
        &self,
        profile: CleanupProfile,
        include_trash: bool,
        include_system_temp: bool,
        cancellation: Option<&CancellationToken>,
        mut progress: F,
    ) -> ScanResult
    where
        F: FnMut(usize, &str, &str),
    {
        let mut items = Vec::new();
        let mut notes = Vec::new();
        let mut issues = Vec::new();
        let (Some(_home), Some(cache_home)) = (dirs_home(), tuxmaid_linux::xdg::cache_home())
        else {
            return ScanResult {
                items: Vec::new(),
                notes: vec!["Home directory not found".into()],
                status: "failed".into(),
                issues: vec!["Home directory unavailable".into()],
            };
        };

        let max_risk = profile.maximum_risk();
        let uid = unsafe { libc::getuid() };

        // 1. User caches.
        progress(10, "Scanning User Caches", "~/.cache");
        if cache_home.exists() {
            match fs::read_dir(&cache_home) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        if cancelled(cancellation) {
                            return cancelled_result(items, notes, issues);
                        }
                        let path = entry.path();
                        let Ok(meta) = fs::symlink_metadata(&path) else {
                            continue;
                        };
                        if meta.file_type().is_symlink() || meta.uid() != uid {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().to_string();
                        if !is_user_cache_sweep_candidate(&name) {
                            continue;
                        }
                        if self.config.is_protected(&path).unwrap_or(true)
                            || self.safety.validate_deletion_path(&path).is_err()
                            || self.safety.allowed_roots.contains(&path)
                        {
                            continue;
                        }
                        let bytes = crate::system::size_of_for_scan(&path, cancellation);
                        if bytes > MIN_CACHE_BYTES {
                            items.push(CleanupItem::new(
                                CleanupCategory::UserCaches,
                                name,
                                Some(path),
                                bytes,
                                RiskLevel::Safe,
                                "User application cache",
                                CleanupAction::remove_path(),
                            ));
                        }
                    }
                }
                Err(error) => {
                    issues.push(format!("Could not read {}: {error}", cache_home.display()));
                }
            }
        }

        // 2. Thumbnails.
        progress(25, "Scanning Thumbnails", "~/.cache/thumbnails");
        let thumbnails = cache_home.join("thumbnails");
        if let Ok(meta) = fs::symlink_metadata(&thumbnails) {
            if meta.is_dir()
                && !meta.file_type().is_symlink()
                && meta.uid() == uid
                && !self.config.is_protected(&thumbnails).unwrap_or(true)
            {
                let bytes = crate::system::size_of_for_scan(&thumbnails, cancellation);
                if bytes > MIN_CACHE_BYTES {
                    items.push(CleanupItem::new(
                        CleanupCategory::Thumbnails,
                        "Thumbnail cache",
                        Some(thumbnails),
                        bytes,
                        RiskLevel::Safe,
                        "Image previews that file managers regenerate on demand",
                        CleanupAction::remove_children(),
                    ));
                }
            }
        }

        // 3. AUR helper build caches.
        progress(35, "Scanning Package Caches", "~/.cache");
        for helper in AUR_HELPER_CACHES {
            if cancelled(cancellation) {
                return cancelled_result(items, notes, issues);
            }
            let path = cache_home.join(helper);
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
                continue;
            }
            if self.config.is_protected(&path).unwrap_or(true) {
                continue;
            }
            let bytes = crate::system::size_of_for_scan(&path, cancellation);
            if bytes > MIN_CACHE_BYTES {
                items.push(CleanupItem::new(
                    CleanupCategory::PackageManagers,
                    format!("AUR helper cache · {helper}"),
                    Some(path),
                    bytes,
                    // Moderate, not Safe: users sometimes edit PKGBUILDs inside these clones.
                    RiskLevel::Moderate,
                    "Cloned PKGBUILDs and built packages of an AUR helper; installed packages are not affected",
                    CleanupAction::remove_children(),
                ));
            }
        }
        if let Some(note) = system_package_cache_note() {
            notes.push(note);
        }

        // 4. Browser caches.
        progress(50, "Scanning Browser Caches", "Browsers");
        self.scan_browser_caches(&mut items, cancellation);

        // 5. Old installers are recoverable through Trash and only appear in profiles that
        // explicitly allow moderate-risk cleanup.
        if max_risk >= RiskLevel::Moderate {
            progress(60, "Scanning Installer Files", "Downloads and Desktop");
            for item in scan_installers(INSTALLER_MIN_AGE_DAYS) {
                if cancelled(cancellation) {
                    return cancelled_result(items, notes, issues);
                }
                if !self
                    .config
                    .is_protected(item.path.as_deref().unwrap_or(Path::new("")))
                    .unwrap_or(true)
                {
                    items.push(item);
                }
            }
        }

        // 6. Developer storage.
        if profile.includes_developer() {
            progress(
                70,
                "Scanning Developer Tools",
                "Cargo, npm, pip, Go, Gradle and more",
            );
            self.scan_developer_caches(&mut items, cancellation);
        }

        // 7. Crash reports.
        progress(78, "Scanning Crash Reports", CRASH_DIR);
        items.extend(scan_crash_reports().into_iter().filter(|item| {
            !self
                .config
                .is_protected(item.path.as_deref().unwrap_or(Path::new("")))
                .unwrap_or(true)
        }));

        // 8. Trash.
        if include_trash || profile == CleanupProfile::Aggressive {
            progress(85, "Scanning Trash", "~/.local/share/Trash");
            if let Some(files) = crate::trash::home_trash_root().map(|root| root.join("files")) {
                if let Ok(meta) = fs::symlink_metadata(&files) {
                    if meta.is_dir() && !meta.file_type().is_symlink() && meta.uid() == uid {
                        let bytes = crate::system::size_of_for_scan(&files, cancellation);
                        if bytes > 0 && !self.config.is_protected(&files).unwrap_or(true) {
                            items.push(CleanupItem::new(
                                CleanupCategory::Trash,
                                "Trash",
                                Some(files),
                                bytes,
                                RiskLevel::Aggressive,
                                "Permanently deletes the items in Trash; each item is listed for review",
                                CleanupAction::remove_children(),
                            ));
                        }
                    }
                }
            }
        }

        // 9. Temporary files.
        if include_system_temp {
            progress(92, "Scanning Temporary Files", "/tmp, /var/tmp");
            let in_use = temp_entries_in_use();
            let uninspected = uninspectable_own_processes();
            let reason = if uninspected.is_empty() {
                "Old temporary item that no running process uses".to_string()
            } else {
                format!(
                    "Old temporary item that no inspectable process uses · Not inspectable · {}",
                    uninspected.join(", ")
                )
            };
            for root in crate::safety::SHARED_TEMP_ROOTS {
                let root = Path::new(root);
                let Ok(entries) = fs::read_dir(root) else {
                    continue;
                };
                for entry in entries.flatten() {
                    if cancelled(cancellation) {
                        return cancelled_result(items, notes, issues);
                    }
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if meta.file_type().is_symlink()
                        || (!meta.is_file() && !meta.is_dir())
                        || meta.uid() != uid
                    {
                        continue;
                    }
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if !is_temp_sweep_candidate(&file_name)
                        || !temp_entry_is_old(&path, &meta)
                        || in_use.contains(&path)
                        || self.config.is_protected(&path).unwrap_or(true)
                        || self.safety.validate_deletion_path(&path).is_err()
                    {
                        continue;
                    }
                    let bytes = crate::system::size_of_for_scan(&path, cancellation);
                    if bytes > 1024 * 1024 {
                        items.push(CleanupItem::new(
                            CleanupCategory::Temporary,
                            file_name,
                            Some(path),
                            bytes,
                            RiskLevel::Moderate,
                            reason.clone(),
                            CleanupAction::remove_path(),
                        ));
                    }
                }
            }
        }

        // Explicit Trash/temp inclusion is itself a deliberate scope decision.
        items.retain(|item| {
            item.risk <= max_risk
                || (include_trash && item.category == CleanupCategory::Trash)
                || (include_system_temp && item.category == CleanupCategory::Temporary)
        });

        progress(100, "Scan Complete", "");
        if !issues.is_empty() {
            notes
                .push("Some cleanup locations could not be read. Review the listed issues.".into());
        }

        ScanResult {
            status: if issues.is_empty() {
                "complete".into()
            } else {
                "partial".into()
            },
            items,
            notes,
            issues,
        }
    }

    pub fn scan_browser_caches(
        &self,
        items: &mut Vec<CleanupItem>,
        cancellation: Option<&CancellationToken>,
    ) {
        for report in BrowserStorageInspector::inspect() {
            for cache_entry in &report.cache_paths {
                if cancelled(cancellation) {
                    return;
                }
                let path = PathBuf::from(&cache_entry.path);
                if self.config.is_protected(&path).unwrap_or(true)
                    || self.safety.validate_deletion_path(&path).is_err()
                {
                    continue;
                }
                let bytes = cache_entry.bytes;
                if bytes >= MIN_CACHE_BYTES {
                    let mut item = CleanupItem::new(
                        CleanupCategory::BrowserCaches,
                        format!(
                            "{} · {} · {}",
                            report.browser,
                            report.profile,
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        Some(path.clone()),
                        bytes,
                        RiskLevel::Safe,
                        "Disposable browser cache; cookies, sessions and site data are excluded",
                        CleanupAction::remove_children(),
                    );
                    if let Some(browser_app) =
                        BrowserStorageInspector::browser_process_for_cache_path(&path)
                    {
                        item = item.with_app_closed(browser_app);
                    }
                    items.push(item);
                }
            }
        }
    }

    fn scan_developer_caches(
        &self,
        items: &mut Vec<CleanupItem>,
        cancellation: Option<&CancellationToken>,
    ) {
        for section in DeveloperStorageCenter::scan_storage(cancellation) {
            let Some(path_string) = section.path else {
                continue;
            };
            if !section.cleanable || section.bytes < MIN_CACHE_BYTES {
                continue;
            }
            let path = PathBuf::from(path_string);
            if self.config.is_protected(&path).unwrap_or(true)
                || DeveloperStorageCenter::validate_developer_path(&path).is_err()
            {
                continue;
            }
            items.push(CleanupItem::new(
                CleanupCategory::Developer,
                section.name,
                Some(path),
                section.bytes,
                RiskLevel::Moderate,
                section.description,
                CleanupAction::remove_children(),
            ));
        }
    }
}

/// A read-only report of the system package cache, which only the package manager may clean.
fn system_package_cache_note() -> Option<String> {
    for (path, manager) in [
        ("/var/cache/pacman/pkg", "pacman"),
        ("/var/cache/apt/archives", "APT"),
        ("/var/cache/dnf", "DNF"),
        ("/var/cache/zypp/packages", "Zypper"),
    ] {
        let path = Path::new(path);
        if path.is_dir() {
            let bytes = crate::system::size_of_for_scan(path, None);
            if bytes > 0 {
                return Some(format!(
                    "System package cache ({manager}): {} at {} — clean it from Packages, which uses {manager} with administrator authorization.",
                    human_bytes(bytes),
                    path.display()
                ));
            }
        }
    }
    None
}

fn is_installer_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    INSTALLER_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

fn installer_roots() -> Vec<PathBuf> {
    [
        tuxmaid_linux::xdg::UserDir::Download,
        tuxmaid_linux::xdg::UserDir::Desktop,
    ]
    .into_iter()
    .filter_map(tuxmaid_linux::xdg::user_dir)
    .collect()
}

pub fn scan_installers(older_than_days: u64) -> Vec<CleanupItem> {
    let mut items = Vec::new();
    let cutoff = SystemTime::now() - Duration::from_secs(older_than_days * 86400);
    let downloads = tuxmaid_linux::xdg::user_dir(tuxmaid_linux::xdg::UserDir::Download);

    for dir in installer_roots() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_installer_name(&name) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let allowed = if downloads.as_deref() == Some(dir.as_path()) {
                PathSafety::validate_download_candidate(&path).is_ok()
            } else {
                PathSafety::validate_trash_candidate(&path).is_ok()
            };
            if !allowed {
                continue;
            }
            if meta.modified().is_ok_and(|mtime| mtime <= cutoff) {
                items.push(CleanupItem::new(
                    CleanupCategory::Installers,
                    name,
                    Some(path),
                    meta.len(),
                    RiskLevel::Moderate,
                    "Older installer package or disk image (reversible Trash move)",
                    CleanupAction::move_to_trash(),
                ));
            }
        }
    }
    items
}

/// User-owned Apport crash files in `/var/crash`.
pub fn scan_crash_reports() -> Vec<CleanupItem> {
    let uid = unsafe { libc::getuid() };
    let Ok(entries) = fs::read_dir(CRASH_DIR) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_crash_report_name(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.uid() != uid {
            continue;
        }
        items.push(CleanupItem::new(
            CleanupCategory::CrashReports,
            name,
            Some(path),
            meta.len(),
            RiskLevel::Safe,
            "Crash report written by Apport for one of your programs",
            CleanupAction::remove_path(),
        ));
    }
    items
}

fn is_crash_report_name(name: &str) -> bool {
    name.ends_with(".crash") && !name.starts_with('.') && !name.contains('/')
}

/// Whether a direct child of `$XDG_CACHE_HOME` may be offered by the generic user-cache sweep.
pub fn is_user_cache_sweep_candidate(name: &str) -> bool {
    let lower = name.to_lowercase();
    !lower.starts_with("ksycoca") && !USER_CACHE_SWEEP_EXCLUDED.contains(&lower.as_str())
}

/// Whether a temporary entry's name allows it to be considered at all.
pub fn is_temp_sweep_candidate(name: &str) -> bool {
    !TEMP_EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && !name.ends_with(".lock")
        && !name.ends_with(".pid")
        && !name.ends_with(".sock")
}

/// Whether a temporary entry is old enough that no running work is likely to own it. The newer
/// of the modification and status-change times counts: unpacking an archive or `cp -a` sets an
/// old modification time, but the status-change time is when the entry was really written.
fn is_old_enough_for_temp_cleanup(meta: &fs::Metadata) -> bool {
    let changed = std::time::UNIX_EPOCH
        + Duration::new(
            u64::try_from(meta.ctime()).unwrap_or(0),
            u32::try_from(meta.ctime_nsec()).unwrap_or(0),
        );
    let newest = meta
        .modified()
        .map_or(changed, |modified| modified.max(changed));
    SystemTime::now()
        .duration_since(newest)
        .is_ok_and(|age| age >= TEMP_MIN_AGE)
}

/// The most entries a temporary directory may hold for its age to be judged; a bigger one is kept.
const TEMP_AGE_WALK_LIMIT: usize = 100_000;

/// Whether a temporary entry is old as a whole: for a directory, every entry below it (on the same
/// filesystem) must be old enough too, so a project still being edited below an old top-level
/// folder is never offered. A walk that fails or exceeds its limit keeps the entry.
fn temp_entry_is_old(path: &Path, meta: &fs::Metadata) -> bool {
    temp_entry_is_old_by(path, meta, &is_old_enough_for_temp_cleanup)
}

fn temp_entry_is_old_by(
    path: &Path,
    meta: &fs::Metadata,
    is_old_enough_for_temp_cleanup: &dyn Fn(&fs::Metadata) -> bool,
) -> bool {
    if !is_old_enough_for_temp_cleanup(meta) {
        return false;
    }
    if !meta.is_dir() {
        return true;
    }
    let mut seen = 0usize;
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .same_file_system(true)
        .min_depth(1)
    {
        seen += 1;
        let Ok(entry) = entry else { return false };
        let Ok(meta) = entry.metadata() else {
            return false;
        };
        if seen > TEMP_AGE_WALK_LIMIT || !is_old_enough_for_temp_cleanup(&meta) {
            return false;
        }
    }
    true
}

/// Names of the current user's processes whose open files TuxMaid cannot read (non-dumpable
/// programs such as the compositor or the authentication agent). The in-use check cannot see what
/// they use, so the review says which ones were not inspected.
pub fn uninspectable_own_processes() -> Vec<String> {
    let uid = unsafe { libc::getuid() };
    let mut names: Vec<String> = tuxmaid_linux::procfs::list_pids()
        .into_iter()
        .filter(|pid| {
            tuxmaid_linux::procfs::read_status(*pid)
                .map(|s| s.real_uid)
                .ok()
                == Some(uid)
        })
        .filter(|pid| fs::read_dir(format!("/proc/{pid}/fd")).is_err())
        .filter_map(|pid| {
            tuxmaid_linux::procfs::read_stat(pid)
                .ok()
                .map(|stat| stat.comm)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The top-level `/tmp` and `/var/tmp` entries a process of the current user still uses: an open
/// file descriptor or a working directory inside the entry.
///
/// Other users' processes are not readable and cannot use the current user's private entries
/// unless the user shared them; the age threshold covers that remaining case.
pub fn temp_entries_in_use() -> HashSet<PathBuf> {
    let uid = unsafe { libc::getuid() };
    let mut in_use = HashSet::new();
    let roots: Vec<&Path> = crate::safety::SHARED_TEMP_ROOTS
        .iter()
        .map(Path::new)
        .collect();
    let mut record = |target: &Path| {
        for root in &roots {
            if let Ok(rest) = target.strip_prefix(root) {
                if let Some(first) = rest.components().next() {
                    in_use.insert(root.join(first.as_os_str()));
                }
            }
        }
    };
    for pid in tuxmaid_linux::procfs::list_pids() {
        if tuxmaid_linux::procfs::read_status(pid)
            .map(|s| s.real_uid)
            .ok()
            != Some(uid)
        {
            continue;
        }
        if let Ok(cwd) = fs::read_link(format!("/proc/{pid}/cwd")) {
            record(&cwd);
        }
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if let Ok(target) = fs::read_link(fd.path()) {
                record(&target);
            }
        }
    }
    in_use
}

/// Check one Smart Clean item against the rule of the scanner that produced it.
///
/// Execution and staging both run this, so an item that was forged, edited or became stale
/// (another location, another action, a cache that is now excluded) is refused instead of being
/// handed to the generic cleaner, whose allowlist is wider than any single scanner.
pub fn revalidate_cleanup_item(item: &CleanupItem) -> Result<(), String> {
    revalidate_cleanup_items(std::slice::from_ref(item))
        .pop()
        .unwrap_or_else(|| Err("no item to revalidate".into()))
}

/// [`revalidate_cleanup_item`] for a whole batch, reading the browser inventory and the temporary
/// in-use set at most once.
pub fn revalidate_cleanup_items(items: &[CleanupItem]) -> Vec<Result<(), String>> {
    let mut browser_inventory = None;
    let mut temp_in_use = None;
    items
        .iter()
        .map(|item| revalidate_with(item, &mut browser_inventory, &mut temp_in_use))
        .collect()
}

fn revalidate_with(
    item: &CleanupItem,
    browser_inventory: &mut Option<HashSet<PathBuf>>,
    temp_in_use: &mut Option<HashSet<PathBuf>>,
) -> Result<(), String> {
    use crate::models::ActionType;

    let cache_home = tuxmaid_linux::xdg::cache_home()
        .and_then(|cache| PathSafety::lexical(cache).ok())
        .ok_or("Cache directory unavailable")?;
    let path = match &item.path {
        Some(path) => Some(PathSafety::lexical(path).map_err(|error| error.to_string())?),
        None => None,
    };
    let kind = item.action.kind;
    let parent_is = |root: &Path| path.as_deref().and_then(Path::parent) == Some(root);
    let name = path
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();

    let accepted = match item.category {
        CleanupCategory::UserCaches => {
            kind == ActionType::RemovePath
                && parent_is(&cache_home)
                && is_user_cache_sweep_candidate(&name)
        }
        CleanupCategory::Thumbnails => {
            kind == ActionType::RemoveChildren
                && path.as_deref() == Some(cache_home.join("thumbnails").as_path())
        }
        CleanupCategory::PackageManagers => {
            kind == ActionType::RemoveChildren
                && parent_is(&cache_home)
                && AUR_HELPER_CACHES.contains(&name.as_str())
        }
        CleanupCategory::Logs | CleanupCategory::AppCaches => false,
        CleanupCategory::BrowserCaches => {
            kind == ActionType::RemoveChildren
                && path.as_ref().is_some_and(|path| {
                    let known = browser_inventory
                        .get_or_insert_with(BrowserStorageInspector::known_cache_paths);
                    BrowserStorageInspector::validate_cache_paths_against(
                        known,
                        std::slice::from_ref(path),
                    )
                    .is_ok()
                })
        }
        CleanupCategory::Installers => {
            kind == ActionType::MoveToTrash
                && installer_roots().iter().any(|root| parent_is(root))
                && is_installer_name(&name)
        }
        CleanupCategory::Developer => {
            kind == ActionType::RemoveChildren
                && path.as_ref().is_some_and(|path| {
                    DeveloperStorageCenter::cleanable_section_paths().contains(path)
                        && DeveloperStorageCenter::validate_developer_path(path).is_ok()
                })
        }
        CleanupCategory::CrashReports => {
            kind == ActionType::RemovePath
                && parent_is(Path::new(CRASH_DIR))
                && is_crash_report_name(&name)
                && path
                    .as_deref()
                    .and_then(|path| fs::symlink_metadata(path).ok())
                    .is_some_and(|meta| meta.is_file() && meta.uid() == unsafe { libc::getuid() })
        }
        CleanupCategory::Trash => {
            kind == ActionType::RemovePath
                && path
                    .as_deref()
                    .and_then(Path::parent)
                    .is_some_and(|parent| {
                        crate::trash::home_trash_root()
                            .is_some_and(|root| parent == root.join("files"))
                    })
        }
        CleanupCategory::Temporary => {
            kind == ActionType::RemovePath
                && crate::safety::SHARED_TEMP_ROOTS
                    .iter()
                    .any(|root| parent_is(Path::new(root)))
                && is_temp_sweep_candidate(&name)
                && path
                    .as_deref()
                    .and_then(|path| fs::symlink_metadata(path).ok().map(|meta| (path, meta)))
                    .is_some_and(|(path, meta)| temp_entry_is_old(path, &meta))
                && path.as_ref().is_some_and(|path| {
                    !temp_in_use
                        .get_or_insert_with(temp_entries_in_use)
                        .contains(path)
                })
        }
    };
    if accepted {
        Ok(())
    } else {
        Err("item no longer matches what its scan would offer; rescan and review again".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_with_their_own_route_or_state_are_not_swept() {
        for name in [
            "mozilla",
            "google-chrome",
            "pip",
            "thumbnails",
            "yay",
            "JetBrains",
            "huggingface",
            "ksycoca6_en_abcdef",
            "tuxmaid",
        ] {
            assert!(
                !is_user_cache_sweep_candidate(name),
                "{name} must be excluded"
            );
        }
        for name in [
            "mesa_shader_cache",
            "fontconfig",
            "spotify",
            "qtshadercache-x86_64",
        ] {
            assert!(
                is_user_cache_sweep_candidate(name),
                "{name} is a plain cache"
            );
        }
    }

    #[test]
    fn session_and_credential_temp_entries_are_never_candidates() {
        for name in [
            ".X11-unix",
            ".ICE-unix",
            "systemd-private-abc",
            "ssh-XXXXabc",
            "krb5cc_1000",
            "tmux-1000",
            "something.lock",
            "app.sock",
        ] {
            assert!(!is_temp_sweep_candidate(name), "{name} must be excluded");
        }
        assert!(is_temp_sweep_candidate("rust-build-cache-1"));
    }

    #[test]
    fn installer_suffixes_cover_linux_packages_but_not_appimages() {
        for name in [
            "a.deb",
            "b.rpm",
            "c-1.0-1-x86_64.pkg.tar.zst",
            "NVIDIA.run",
            "disk.ISO",
        ] {
            assert!(is_installer_name(name), "{name}");
        }
        for name in ["Tool.AppImage", "notes.txt", "archive.tar.zst"] {
            assert!(!is_installer_name(name), "{name}");
        }
    }

    #[test]
    fn a_folder_with_fresh_files_below_it_is_not_old_enough() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        fs::create_dir_all(work.join("sub")).unwrap();
        fs::write(work.join("sub/old.txt"), b"old").unwrap();
        fs::write(work.join("sub/fresh.txt"), b"being edited").unwrap();
        let fresh = fs::symlink_metadata(work.join("sub/fresh.txt"))
            .unwrap()
            .ino();
        let meta = fs::symlink_metadata(&work).unwrap();
        // Everything counts as old except the one fresh file deep below.
        let all_old_but_fresh = |m: &fs::Metadata| m.ino() != fresh;
        assert!(
            !temp_entry_is_old_by(&work, &meta, &all_old_but_fresh),
            "one fresh descendant keeps the whole folder"
        );
        assert!(temp_entry_is_old_by(&work, &meta, &|_: &fs::Metadata| true));
    }

    #[test]
    fn an_unpacked_entry_with_an_old_modification_time_is_not_old_enough() {
        // `tar x` / `cp -a` keep the archived modification time; the status-change time is now.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unpacked");
        fs::write(&path, b"x").unwrap();
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(30 * 86400))
            .unwrap();
        drop(file);
        let meta = fs::symlink_metadata(&path).unwrap();
        assert!(
            !is_old_enough_for_temp_cleanup(&meta),
            "a just-written entry is not old because its mtime says so"
        );
    }

    #[test]
    fn this_process_working_directory_is_reported_in_use_when_below_tmp() {
        let dir = tempfile::Builder::new()
            .prefix("tuxmaid-inuse-test")
            .tempdir_in("/tmp")
            .expect("tmp dir");
        let file = std::fs::File::create(dir.path().join("held")).expect("file");
        let in_use = temp_entries_in_use();
        let canonical = std::fs::canonicalize(dir.path()).expect("canonical");
        assert!(
            in_use.contains(&canonical) || in_use.contains(dir.path()),
            "an entry with an open descriptor must be in use"
        );
        drop(file);
    }
}
