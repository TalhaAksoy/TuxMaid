//! XDG Autostart (freedesktop.org Desktop Application Autostart Specification).
//!
//! Entries live in `$XDG_CONFIG_HOME/autostart` (user) and `$XDG_CONFIG_DIRS/autostart` (system,
//! default `/etc/xdg/autostart`). A user file with the same file name overrides the system file;
//! `Hidden=true` disables an entry, and so does `X-GNOME-Autostart-enabled=false` on GNOME-family
//! desktops. `OnlyShowIn`/`NotShowIn` restrict entries to desktops. This module only reads; the
//! reviewed changes are in `tuxmaid-core::startup`.

use std::path::{Path, PathBuf};

use crate::host::SessionInfo;

const MAX_ENTRY_BYTES: u64 = 64 * 1024;

/// The `[Desktop Entry]` keys TuxMaid uses, plus the raw text for faithful rewriting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: Option<String>,
    pub comment: Option<String>,
    pub exec: Option<String>,
    pub icon: Option<String>,
    pub hidden: bool,
    pub gnome_enabled: Option<bool>,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
    pub entry_type: Option<String>,
}

fn list(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn boolean(value: &str) -> Option<bool> {
    match value.trim() {
        "true" | "True" | "1" => Some(true),
        "false" | "False" | "0" => Some(false),
        _ => None,
    }
}

/// Parse the `[Desktop Entry]` group. Localized keys (`Name[tr]`) are ignored; the unlocalized
/// value is what the desktop falls back to.
pub fn parse_desktop_entry(contents: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_group = false;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Name" => entry.name = Some(value.to_string()),
            "Comment" => entry.comment = Some(value.to_string()),
            "Exec" => entry.exec = Some(value.to_string()),
            "Icon" => entry.icon = Some(value.to_string()),
            "Type" => entry.entry_type = Some(value.to_string()),
            "Hidden" => entry.hidden = boolean(value).unwrap_or(false),
            "X-GNOME-Autostart-enabled" => entry.gnome_enabled = boolean(value),
            "OnlyShowIn" => entry.only_show_in = list(value),
            "NotShowIn" => entry.not_show_in = list(value),
            _ => {}
        }
    }
    entry
}

/// Where the effective entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryOrigin {
    /// Only in the user directory.
    User,
    /// Only in a system directory.
    System,
    /// A user file overrides a system file with the same name.
    UserOverride,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartEntry {
    /// File name, e.g. `org.kde.kdeconnect.daemon.desktop`.
    pub id: String,
    pub origin: EntryOrigin,
    /// The file that takes effect.
    pub path: PathBuf,
    /// The system file, when one exists.
    pub system_path: Option<PathBuf>,
    pub entry: DesktopEntry,
    /// Whether the desktop will start it at login (hidden/disabled flags and desktop filters).
    pub enabled: bool,
    /// Whether the entry applies to the current desktop at all.
    pub applies_to_desktop: bool,
}

/// Whether `OnlyShowIn`/`NotShowIn` allow the entry on the current desktop.
pub fn applies_to(entry: &DesktopEntry, session: &SessionInfo) -> bool {
    let desktops: Vec<String> = session
        .desktop
        .as_deref()
        .map(|d| d.split(':').map(str::to_string).collect())
        .unwrap_or_default();
    let matches = |list: &[String]| {
        list.iter()
            .any(|item| desktops.iter().any(|d| d.eq_ignore_ascii_case(item)))
    };
    if !entry.only_show_in.is_empty() && !matches(&entry.only_show_in) {
        return false;
    }
    !matches(&entry.not_show_in)
}

fn read_dir_entries(dir: &Path) -> Vec<(String, PathBuf, DesktopEntry)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".desktop") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        // Symlinked entries are read through, as desktops do; oversized files are skipped.
        let meta = if meta.file_type().is_symlink() {
            match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            }
        } else {
            meta
        };
        if !meta.is_file() || meta.len() > MAX_ENTRY_BYTES {
            continue;
        }
        if let Ok(contents) = std::fs::read_to_string(&path) {
            out.push((name, path, parse_desktop_entry(&contents)));
        }
    }
    out
}

/// The user autostart directory.
pub fn user_dir() -> Option<PathBuf> {
    crate::xdg::config_home().map(|c| c.join("autostart"))
}

/// System autostart directories, most important first.
pub fn system_dirs() -> Vec<PathBuf> {
    crate::xdg::config_dirs()
        .into_iter()
        .map(|d| d.join("autostart"))
        .collect()
}

/// Merge user and system entries the way the specification describes.
pub fn read_entries_from(
    user: Option<&Path>,
    system: &[PathBuf],
    session: &SessionInfo,
) -> Vec<AutostartEntry> {
    use std::collections::BTreeMap;
    let mut merged: BTreeMap<String, AutostartEntry> = BTreeMap::new();
    // Earlier system directories take precedence, so insert in reverse.
    for dir in system.iter().rev() {
        for (id, path, entry) in read_dir_entries(dir) {
            merged.insert(
                id.clone(),
                AutostartEntry {
                    id,
                    origin: EntryOrigin::System,
                    system_path: Some(path.clone()),
                    path,
                    entry,
                    enabled: false,
                    applies_to_desktop: false,
                },
            );
        }
    }
    if let Some(user) = user {
        for (id, path, entry) in read_dir_entries(user) {
            let system_path = merged.get(&id).and_then(|e| e.system_path.clone());
            merged.insert(
                id.clone(),
                AutostartEntry {
                    origin: if system_path.is_some() {
                        EntryOrigin::UserOverride
                    } else {
                        EntryOrigin::User
                    },
                    id,
                    system_path,
                    path,
                    entry,
                    enabled: false,
                    applies_to_desktop: false,
                },
            );
        }
    }
    merged
        .into_values()
        .map(|mut e| {
            e.applies_to_desktop = applies_to(&e.entry, session);
            e.enabled = !e.entry.hidden && e.entry.gnome_enabled != Some(false);
            e
        })
        .collect()
}

pub fn read_entries() -> Vec<AutostartEntry> {
    read_entries_from(
        user_dir().as_deref(),
        &system_dirs(),
        &SessionInfo::from_env(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn session(desktop: &str) -> SessionInfo {
        SessionInfo {
            desktop: Some(desktop.into()),
            session_type: Some("wayland".into()),
        }
    }

    #[test]
    fn desktop_entry_keys_parse_from_the_right_group() {
        let text = "[Desktop Entry]\nType=Application\nName=KDE Connect\nName[tr]=KDE Bağlan\nExec=/usr/bin/kdeconnectd\nOnlyShowIn=KDE;GNOME;\nX-GNOME-Autostart-enabled=false\n[Desktop Action x]\nHidden=true\n";
        let entry = parse_desktop_entry(text);
        assert_eq!(entry.name.as_deref(), Some("KDE Connect"));
        assert_eq!(entry.exec.as_deref(), Some("/usr/bin/kdeconnectd"));
        assert_eq!(entry.only_show_in, vec!["KDE", "GNOME"]);
        assert_eq!(entry.gnome_enabled, Some(false));
        assert!(!entry.hidden, "a key outside [Desktop Entry] is ignored");
    }

    #[test]
    fn user_files_override_system_files_and_hidden_disables() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("xdg/autostart");
        let user = dir.path().join("config/autostart");
        fs::create_dir_all(&system).unwrap();
        fs::create_dir_all(&user).unwrap();
        fs::write(
            system.join("a.desktop"),
            "[Desktop Entry]\nName=A\nExec=a\n",
        )
        .unwrap();
        fs::write(
            system.join("b.desktop"),
            "[Desktop Entry]\nName=B\nExec=b\nOnlyShowIn=GNOME;\n",
        )
        .unwrap();
        fs::write(
            user.join("a.desktop"),
            "[Desktop Entry]\nName=A\nExec=a\nHidden=true\n",
        )
        .unwrap();
        fs::write(
            user.join("mine.desktop"),
            "[Desktop Entry]\nName=Mine\nExec=mine\n",
        )
        .unwrap();
        let entries =
            read_entries_from(Some(&user), std::slice::from_ref(&system), &session("KDE"));
        let by_id = |id: &str| entries.iter().find(|e| e.id == id).unwrap();
        assert_eq!(by_id("a.desktop").origin, EntryOrigin::UserOverride);
        assert!(!by_id("a.desktop").enabled);
        assert_eq!(
            by_id("a.desktop").system_path.as_deref(),
            Some(system.join("a.desktop").as_path())
        );
        assert!(by_id("b.desktop").enabled);
        assert!(
            !by_id("b.desktop").applies_to_desktop,
            "OnlyShowIn=GNOME on KDE"
        );
        assert_eq!(by_id("mine.desktop").origin, EntryOrigin::User);
    }

    #[test]
    fn not_show_in_excludes_a_colon_listed_desktop() {
        let entry = parse_desktop_entry("[Desktop Entry]\nNotShowIn=GNOME;\n");
        assert!(!applies_to(&entry, &session("ubuntu:GNOME")));
        assert!(applies_to(&entry, &session("KDE")));
    }
}
