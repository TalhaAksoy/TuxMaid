use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::safety::{dirs_home, PathSafety, PathSafetyError};

const CHROMIUM_CACHE_LEAVES: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "GrShaderCache",
    "ShaderCache",
    "Media Cache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
];

const CHROMIUM_PERSISTENT_LEAVES: &[&str] = &[
    "Cookies",
    "History",
    "Login Data",
    "Web Data",
    "Local Storage",
    "IndexedDB",
    "Session Storage",
    "Service Worker",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCachePath {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfileReport {
    pub browser: String,
    pub profile: String,
    pub cache_bytes: u64,
    pub persistent_bytes: u64,
    pub cache_paths: Vec<BrowserCachePath>,
    pub persistent_paths: Vec<String>,
    #[serde(default)]
    pub is_running: bool,
}

impl BrowserProfileReport {
    pub fn total_bytes(&self) -> u64 {
        self.cache_bytes.saturating_add(self.persistent_bytes)
    }
}

pub struct BrowserStorageInspector;

/// One Chromium-family browser: display name, the process names it runs under, its profile root
/// below `$XDG_CONFIG_HOME` and its cache root below `$XDG_CACHE_HOME`.
struct ChromiumBrowser {
    name: &'static str,
    processes: &'static [&'static str],
    config_root: &'static str,
    cache_root: &'static str,
}

const CHROMIUM_BROWSERS: &[ChromiumBrowser] = &[
    ChromiumBrowser {
        name: "Google Chrome",
        processes: &["chrome", "google-chrome"],
        config_root: "google-chrome",
        cache_root: "google-chrome",
    },
    ChromiumBrowser {
        name: "Chromium",
        processes: &["chromium", "chromium-browse"],
        config_root: "chromium",
        cache_root: "chromium",
    },
    ChromiumBrowser {
        name: "Brave",
        processes: &["brave", "brave-browser"],
        config_root: "BraveSoftware/Brave-Browser",
        cache_root: "BraveSoftware/Brave-Browser",
    },
    ChromiumBrowser {
        name: "Microsoft Edge",
        processes: &["msedge", "microsoft-edge"],
        config_root: "microsoft-edge",
        cache_root: "microsoft-edge",
    },
    ChromiumBrowser {
        name: "Vivaldi",
        processes: &["vivaldi-bin", "vivaldi"],
        config_root: "vivaldi",
        cache_root: "vivaldi",
    },
];

const FIREFOX_PROCESSES: &[&str] = &["firefox", "firefox-bin", "firefox-esr"];

fn any_running(processes: &[&str]) -> bool {
    processes
        .iter()
        .any(|name| crate::system::process_running(name))
}

impl BrowserStorageInspector {
    pub fn inspect() -> Vec<BrowserProfileReport> {
        let (Some(home), Some(config), Some(cache)) = (
            dirs_home(),
            tuxmaid_linux::xdg::config_home(),
            tuxmaid_linux::xdg::cache_home(),
        ) else {
            return Vec::new();
        };
        let mut reports = Vec::new();

        for browser in CHROMIUM_BROWSERS {
            let config_root = config.join(browser.config_root);
            let cache_root = cache.join(browser.cache_root);
            if config_root.is_dir() || cache_root.is_dir() {
                let running = any_running(browser.processes);
                reports.extend(inspect_chromium(
                    browser.name,
                    &config_root,
                    &cache_root,
                    running,
                ));
            }
        }

        let firefox_running = any_running(FIREFOX_PROCESSES);
        reports.extend(inspect_firefox(&home, &cache, firefox_running));

        reports.sort_by_key(|report| {
            std::cmp::Reverse(report.cache_bytes.saturating_add(report.persistent_bytes))
        });
        reports
    }

    /// The process name a browser cache belongs to, so the cleanup can require the browser to be
    /// closed first.
    pub fn browser_process_for_cache_path(path: &Path) -> Option<&'static str> {
        let config = tuxmaid_linux::xdg::config_home()?;
        let cache = tuxmaid_linux::xdg::cache_home()?;
        let norm = PathSafety::lexical(path).ok()?;
        for browser in CHROMIUM_BROWSERS {
            if norm.starts_with(config.join(browser.config_root))
                || norm.starts_with(cache.join(browser.cache_root))
            {
                return browser.processes.first().copied();
            }
        }
        if norm.starts_with(cache.join("mozilla/firefox")) {
            return Some("firefox");
        }
        None
    }

    pub fn validate_cache_path(raw: &Path) -> Result<PathBuf, PathSafetyError> {
        let mut paths = Self::validate_cache_paths(&[raw.to_path_buf()])?;
        paths
            .pop()
            .ok_or_else(|| PathSafetyError::TargetUnavailable(raw.to_path_buf()))
    }

    pub fn validate_cache_paths(raw_paths: &[PathBuf]) -> Result<Vec<PathBuf>, PathSafetyError> {
        Self::validate_cache_paths_against(&Self::known_cache_paths(), raw_paths)
    }

    /// Every disposable cache path the inspector currently reports. Building it reads every
    /// browser profile, so a caller validating several items builds it once.
    pub fn known_cache_paths() -> std::collections::HashSet<PathBuf> {
        Self::inspect()
            .into_iter()
            .flat_map(|report| report.cache_paths)
            .map(|entry| PathBuf::from(entry.path))
            .collect()
    }

    /// [`Self::validate_cache_paths`] against an inventory the caller already built.
    pub fn validate_cache_paths_against(
        known: &std::collections::HashSet<PathBuf>,
        raw_paths: &[PathBuf],
    ) -> Result<Vec<PathBuf>, PathSafetyError> {
        let uid = unsafe { libc::getuid() };
        let mut verified = Vec::with_capacity(raw_paths.len());
        for raw in raw_paths {
            let path = PathSafety::lexical(raw)?;
            if !known.contains(&path) {
                return Err(PathSafetyError::OutsideCleanupRoots(path));
            }
            let meta = fs::symlink_metadata(&path)
                .map_err(|_| PathSafetyError::TargetUnavailable(path.clone()))?;
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
                return Err(PathSafetyError::NotOwnedByCurrentUser(path));
            }
            PathSafety::reject_symlink_ancestors(&path)?;
            verified.push(path);
        }
        Ok(verified)
    }
}

fn inspect_chromium(
    browser: &str,
    config_root: &Path,
    cache_root: &Path,
    is_running: bool,
) -> Vec<BrowserProfileReport> {
    let mut profiles: Vec<String> = Vec::new();
    for root in [config_root, cache_root] {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if valid_chromium_profile(&name) && !profiles.contains(&name) {
                    profiles.push(name);
                }
            }
        }
    }
    profiles.sort();

    let mut reports = Vec::new();
    for profile in profiles {
        let config_profile = config_root.join(&profile);
        let cache_profile = cache_root.join(&profile);
        let mut cache_paths = Vec::new();
        for base in [&cache_profile, &config_profile] {
            if base.is_dir() && !is_symlink(base) {
                cache_paths.extend(
                    CHROMIUM_CACHE_LEAVES
                        .iter()
                        .map(|leaf| base.join(leaf))
                        .filter(|path| path.is_dir() && !is_symlink(path)),
                );
            }
        }
        let persistent_paths = if config_profile.is_dir() && !is_symlink(&config_profile) {
            CHROMIUM_PERSISTENT_LEAVES
                .iter()
                .map(|leaf| config_profile.join(leaf))
                .filter(|path| path.exists() && !is_symlink(path))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };

        let cache_entries = to_cache_entries(cache_paths);
        let cache_bytes = cache_entries.iter().map(|entry| entry.bytes).sum();
        let persistent_bytes = persistent_paths
            .iter()
            .map(|path| crate::system::size_of_for_scan(path, None))
            .sum();
        if cache_bytes == 0 && persistent_bytes == 0 {
            continue;
        }
        reports.push(BrowserProfileReport {
            browser: browser.into(),
            profile,
            cache_bytes,
            persistent_bytes,
            cache_paths: cache_entries,
            persistent_paths: to_strings(persistent_paths),
            is_running,
        });
    }
    reports
}

fn inspect_firefox(home: &Path, cache: &Path, is_running: bool) -> Vec<BrowserProfileReport> {
    let root = cache.join("mozilla/firefox");
    let support_root = home.join(".mozilla/firefox");
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    const FIREFOX_PERSISTENT_LEAVES: &[&str] = &[
        "cookies.sqlite",
        "places.sqlite",
        "logins.json",
        "key4.db",
        "formhistory.sqlite",
        "storage",
        "sessionstore-backups",
        "sessionstore.jsonlz4",
    ];
    let mut reports = Vec::new();
    for entry in entries.flatten() {
        let profile_dir = entry.path();
        if !profile_dir.is_dir() || is_symlink(&profile_dir) {
            continue;
        }
        let profile_name = entry.file_name().to_string_lossy().to_string();
        let caches = ["cache2", "startupCache", "shader-cache", "thumbnails"]
            .into_iter()
            .map(|leaf| profile_dir.join(leaf))
            .filter(|path| path.is_dir() && !is_symlink(path))
            .collect::<Vec<_>>();
        let support_profile = support_root.join(&profile_name);
        let persistent = if support_profile.is_dir() && !is_symlink(&support_profile) {
            FIREFOX_PERSISTENT_LEAVES
                .iter()
                .map(|leaf| support_profile.join(leaf))
                .filter(|path| {
                    fs::symlink_metadata(path)
                        .map(|m| !m.file_type().is_symlink())
                        .unwrap_or(false)
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if caches.is_empty() && persistent.is_empty() {
            continue;
        }
        reports.push(BrowserProfileReport {
            browser: "Firefox".into(),
            profile: profile_name,
            cache_bytes: caches
                .iter()
                .map(|path| crate::system::size_of_for_scan(path, None))
                .sum(),
            persistent_bytes: persistent
                .iter()
                .map(|path| crate::system::size_of_for_scan(path, None))
                .sum(),
            cache_paths: to_cache_entries(caches),
            persistent_paths: to_strings(persistent),
            is_running,
        });
    }
    reports
}

fn valid_chromium_profile(name: &str) -> bool {
    matches!(name, "Default" | "Guest Profile" | "System Profile")
        || name
            .strip_prefix("Profile ")
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(true)
}

fn to_strings(paths: Vec<PathBuf>) -> Vec<String> {
    paths
        .into_iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect()
}

fn to_cache_entries(paths: Vec<PathBuf>) -> Vec<BrowserCachePath> {
    paths
        .into_iter()
        .map(|path| BrowserCachePath {
            bytes: crate::system::size_of_for_scan(&path, None),
            path: path.to_string_lossy().to_string(),
        })
        .collect()
}
