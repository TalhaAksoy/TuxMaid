//! Disposable `HOME` fixture for the core integration tests that must scan a home directory.
//!
//! The scanners read `HOME` from the process environment, so every test in a binary that replaces
//! it serialises through [`lock`] and restores the previous value through [`HomeOverride`]. No test
//! ever points `HOME` at the account's real home folder.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

static HOME_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Serialises the tests of one binary that replace `HOME`.
pub fn lock() -> MutexGuard<'static, ()> {
    HOME_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `HOME` and every per-user XDG base variable. Core derives configuration, data, state, cache
/// and Trash locations from them, so all of them move into the fixture together.
const OVERRIDDEN: &[(&str, Option<&str>)] = &[
    ("HOME", None),
    ("XDG_CONFIG_HOME", Some(".config")),
    ("XDG_DATA_HOME", Some(".local/share")),
    ("XDG_STATE_HOME", Some(".local/state")),
    ("XDG_CACHE_HOME", Some(".cache")),
];

/// Restores the previous `HOME` and XDG values even when an assertion fails mid-test.
pub struct HomeOverride {
    previous: Vec<(&'static str, Option<OsString>)>,
}

impl HomeOverride {
    fn capture() -> Vec<(&'static str, Option<OsString>)> {
        OVERRIDDEN
            .iter()
            .map(|(key, _)| (*key, env::var_os(key)))
            .collect()
    }

    pub fn set(home: &Path) -> Self {
        let previous = Self::capture();
        for (key, relative) in OVERRIDDEN {
            match relative {
                None => env::set_var(key, home),
                Some(relative) => env::set_var(key, home.join(relative)),
            }
        }
        Self { previous }
    }

    pub fn clear() -> Self {
        let previous = Self::capture();
        for (key, _) in OVERRIDDEN {
            env::remove_var(key);
        }
        Self { previous }
    }
}

impl Drop for HomeOverride {
    fn drop(&mut self) {
        for (key, value) in &self.previous {
            match value {
                Some(previous) => env::set_var(key, previous),
                None => env::remove_var(key),
            }
        }
    }
}

/// Runs `body` with `HOME` pointing at a fresh, canonical fixture directory.
///
/// The fixture is canonicalised because `TMPDIR` may be reached through a symlink and a symlinked
/// ancestor is a rejected scan root.
pub fn with_fake_home<T>(body: impl FnOnce(&Path) -> T) -> T {
    let _guard = lock();
    let fixture = tempfile::Builder::new()
        .prefix("tuxmaid-home-")
        .tempdir()
        .expect("create fake home");
    let root = fs::canonicalize(fixture.path()).expect("canonicalize fake home");
    let _home = HomeOverride::set(&root);
    body(&root)
}
