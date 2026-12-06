//! XDG Base Directory resolution.
//!
//! Each base directory comes from its `XDG_*` variable only when that value is an absolute path,
//! as the specification requires; a relative or empty value is ignored and the documented default
//! below `$HOME` is used instead. `HOME` itself is read from the environment, never from the
//! account database, so a test harness that points `HOME` (and every `XDG_*` variable) at a
//! disposable fixture keeps every derived path inside that fixture.

use std::ffi::OsString;
use std::path::PathBuf;

/// The user's home directory from `$HOME`, when it is set to an absolute path.
pub fn home() -> Option<PathBuf> {
    absolute(std::env::var_os("HOME"))
}

fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    let value = PathBuf::from(value?);
    if value.as_os_str().is_empty() || !value.is_absolute() {
        return None;
    }
    Some(value)
}

fn base(variable: &str, default_below_home: &str) -> Option<PathBuf> {
    absolute(std::env::var_os(variable)).or_else(|| home().map(|h| h.join(default_below_home)))
}

/// `$XDG_CONFIG_HOME`, default `~/.config`.
pub fn config_home() -> Option<PathBuf> {
    base("XDG_CONFIG_HOME", ".config")
}

/// `$XDG_DATA_HOME`, default `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    base("XDG_DATA_HOME", ".local/share")
}

/// `$XDG_STATE_HOME`, default `~/.local/state`.
pub fn state_home() -> Option<PathBuf> {
    base("XDG_STATE_HOME", ".local/state")
}

/// `$XDG_CACHE_HOME`, default `~/.cache`.
pub fn cache_home() -> Option<PathBuf> {
    base("XDG_CACHE_HOME", ".cache")
}

/// `$XDG_CONFIG_DIRS` (absolute entries only), default `/etc/xdg`.
pub fn config_dirs() -> Vec<PathBuf> {
    let parsed: Vec<PathBuf> = std::env::var_os("XDG_CONFIG_DIRS")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|path| path.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if parsed.is_empty() {
        vec![PathBuf::from("/etc/xdg")]
    } else {
        parsed
    }
}

/// `$XDG_DATA_DIRS` (absolute entries only), default `/usr/local/share:/usr/share`.
pub fn data_dirs() -> Vec<PathBuf> {
    let parsed: Vec<PathBuf> = std::env::var_os("XDG_DATA_DIRS")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|path| path.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if parsed.is_empty() {
        vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]
    } else {
        parsed
    }
}

/// The `XDG_*` variables that name per-user base directories. A test fixture that isolates `HOME`
/// must isolate each of these too.
pub const USER_BASE_VARIABLES: &[&str] = &[
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
];

/// The well-known user directories of `xdg-user-dirs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserDir {
    Desktop,
    Download,
    Documents,
    Music,
    Pictures,
    Videos,
    Templates,
    PublicShare,
}

impl UserDir {
    pub const ALL: [UserDir; 8] = [
        UserDir::Desktop,
        UserDir::Download,
        UserDir::Documents,
        UserDir::Music,
        UserDir::Pictures,
        UserDir::Videos,
        UserDir::Templates,
        UserDir::PublicShare,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Desktop => "XDG_DESKTOP_DIR",
            Self::Download => "XDG_DOWNLOAD_DIR",
            Self::Documents => "XDG_DOCUMENTS_DIR",
            Self::Music => "XDG_MUSIC_DIR",
            Self::Pictures => "XDG_PICTURES_DIR",
            Self::Videos => "XDG_VIDEOS_DIR",
            Self::Templates => "XDG_TEMPLATES_DIR",
            Self::PublicShare => "XDG_PUBLICSHARE_DIR",
        }
    }

    fn default_name(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Download => "Downloads",
            Self::Documents => "Documents",
            Self::Music => "Music",
            Self::Pictures => "Pictures",
            Self::Videos => "Videos",
            Self::Templates => "Templates",
            Self::PublicShare => "Public",
        }
    }
}

/// Parse `user-dirs.dirs`: `XDG_<NAME>_DIR="$HOME/relative"` or an absolute quoted path.
///
/// Only the two forms the format allows are accepted; anything else is ignored. A value that names
/// the home itself or one of its ancestors means the directory is disabled and is reported as
/// `None`, and a value with a `..` component is refused.
pub fn parse_user_dirs(contents: &str, home: &std::path::Path, dir: UserDir) -> Option<PathBuf> {
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != dir.key() {
            continue;
        }
        let value = value.trim();
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        if value.split('/').any(|component| component == "..") {
            return None;
        }
        let path = if let Some(rest) = value.strip_prefix("$HOME") {
            home.join(rest.trim_start_matches('/'))
        } else if value.starts_with('/') {
            PathBuf::from(value)
        } else {
            return None;
        };
        // `.` components and trailing slashes do not change the folder. A folder that is the
        // home itself, or `/` or another ancestor of it, means "disabled": treating it as, say,
        // the Downloads folder would offer the whole home for cleanup.
        let path: PathBuf = path
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .collect();
        if home.starts_with(&path) {
            return None;
        }
        return Some(path);
    }
    None
}

/// The location of one user directory, from `user-dirs.dirs` or its English default.
pub fn user_dir(dir: UserDir) -> Option<PathBuf> {
    let home = home()?;
    let configured = config_home()
        .and_then(|config| std::fs::read_to_string(config.join("user-dirs.dirs")).ok())
        .and_then(|contents| parse_user_dirs(&contents, &home, dir));
    Some(configured.unwrap_or_else(|| home.join(dir.default_name())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_dir_that_is_the_home_or_one_of_its_ancestors_is_disabled() {
        let home = std::path::Path::new("/home/u");
        for value in [
            "\"/home/u\"",
            "\"/home/u/\"",
            "\"$HOME/.\"",
            "\"$HOME/./\"",
            "\"/home/u/.\"",
            "\"/\"",
            "\"/home\"",
            "\"/home/./u\"",
        ] {
            let text = format!("XDG_DOWNLOAD_DIR={value}\n");
            assert_eq!(
                parse_user_dirs(&text, home, UserDir::Download),
                None,
                "{value} must not become the Downloads folder"
            );
        }
        let text = "XDG_DOWNLOAD_DIR=\"$HOME/./Downloads/\"\n";
        assert_eq!(
            parse_user_dirs(text, home, UserDir::Download),
            Some(PathBuf::from("/home/u/Downloads"))
        );
    }

    #[test]
    fn user_dirs_parse_home_relative_and_absolute_values() {
        let home = std::path::Path::new("/home/u");
        let text = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/İndirilenler\"\nXDG_DESKTOP_DIR=\"$HOME\"\nXDG_MUSIC_DIR=\"/data/music\"\nXDG_VIDEOS_DIR=\"$HOME/../etc\"\n";
        assert_eq!(
            parse_user_dirs(text, home, UserDir::Download),
            Some(PathBuf::from("/home/u/İndirilenler"))
        );
        assert_eq!(parse_user_dirs(text, home, UserDir::Desktop), None);
        assert_eq!(
            parse_user_dirs(text, home, UserDir::Music),
            Some(PathBuf::from("/data/music"))
        );
        assert_eq!(parse_user_dirs(text, home, UserDir::Videos), None);
        assert_eq!(parse_user_dirs(text, home, UserDir::Pictures), None);
    }

    #[test]
    fn relative_and_empty_values_are_not_absolute() {
        assert_eq!(absolute(Some(OsString::from("relative/dir"))), None);
        assert_eq!(absolute(Some(OsString::from(""))), None);
        assert_eq!(absolute(None), None);
        assert_eq!(
            absolute(Some(OsString::from("/abs/dir"))),
            Some(PathBuf::from("/abs/dir"))
        );
    }
}
