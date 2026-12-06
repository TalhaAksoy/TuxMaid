//! Reviewed changes to XDG autostart entries.
//!
//! - Disabling a system entry writes a user override with `Hidden=true`; the system file is never
//!   edited.
//! - Enabling or disabling a user entry rewrites only the `Hidden` and
//!   `X-GNOME-Autostart-enabled` keys of that file, through [`crate::atomic::write_atomic`], and
//!   only if the file is still byte-for-byte the reviewed one.
//! - Removing applies only to entries that exist solely in the user directory, and moves the file
//!   to the Trash, where History can restore it.
//! - Adding creates a new user entry and never overwrites one.

use std::path::{Path, PathBuf};

use crate::atomic::{read_regular_file, sha256_hex, write_atomic, Expected};
use tuxmaid_linux::autostart::{AutostartEntry, EntryOrigin};

const ENTRY_LIMIT: u64 = 64 * 1024;

/// One reviewed change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupChange {
    Disable { id: String },
    Enable { id: String },
    Remove { id: String },
    Add { name: String, exec: String },
}

/// The file the change writes or moves, and what it must be at execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupTarget {
    pub path: PathBuf,
    pub expected: Expected,
    /// The new file contents (empty for a removal).
    pub contents: Vec<u8>,
}

/// Set (or insert) keys inside the `[Desktop Entry]` group, keeping every other line as it is.
pub fn set_desktop_keys(contents: &str, keys: &[(&str, &str)]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_group = false;
    let mut seen = vec![false; keys.len()];
    let mut group_found = false;
    let flush_missing = |out: &mut Vec<String>, seen: &mut Vec<bool>| {
        for (index, (key, value)) in keys.iter().enumerate() {
            if !seen[index] {
                out.push(format!("{key}={value}"));
                seen[index] = true;
            }
        }
    };
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_group {
                flush_missing(&mut out, &mut seen);
            }
            in_group = trimmed == "[Desktop Entry]";
            group_found |= in_group;
            out.push(line.to_string());
            continue;
        }
        if in_group {
            if let Some((key, _)) = trimmed.split_once('=') {
                if let Some(index) = keys.iter().position(|(k, _)| *k == key.trim()) {
                    out.push(format!("{}={}", keys[index].0, keys[index].1));
                    seen[index] = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if in_group {
        flush_missing(&mut out, &mut seen);
    }
    if !group_found {
        out.insert(0, "[Desktop Entry]".to_string());
        let mut rest = Vec::new();
        flush_missing(&mut rest, &mut seen);
        for (offset, line) in rest.into_iter().enumerate() {
            out.insert(1 + offset, line);
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// A desktop file id derived from a user-chosen name: lowercase ASCII letters, digits and `-`.
pub fn file_id_for(name: &str) -> Option<String> {
    let mut id = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.ends_with('-') && !id.is_empty() {
            id.push('-');
        }
    }
    let id = id.trim_end_matches('-').to_string();
    (!id.is_empty() && id.len() <= 64).then(|| format!("tuxmaid-{id}.desktop"))
}

/// Refuse values that would break the file format or hide extra keys.
fn single_line(value: &str, what: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    if value.contains(['\n', '\r', '\0']) || value.len() > 1024 {
        return Err(format!("{what} must be a single line"));
    }
    Ok(())
}

fn find<'a>(entries: &'a [AutostartEntry], id: &str) -> Result<&'a AutostartEntry, String> {
    entries
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("{id} is no longer an autostart entry"))
}

/// Compute the exact file change for one requested change, from the current entries.
pub fn plan_target(
    change: &StartupChange,
    entries: &[AutostartEntry],
    user_dir: &Path,
) -> Result<StartupTarget, String> {
    match change {
        StartupChange::Disable { id } | StartupChange::Enable { id } => {
            let entry = find(entries, id)?;
            let disable = matches!(change, StartupChange::Disable { .. });
            if disable && !entry.enabled {
                return Err(format!("{id} is already disabled"));
            }
            if !disable && entry.enabled {
                return Err(format!("{id} is already enabled"));
            }
            let keys: &[(&str, &str)] = if disable {
                &[("Hidden", "true")]
            } else {
                &[("Hidden", "false"), ("X-GNOME-Autostart-enabled", "true")]
            };
            match entry.origin {
                EntryOrigin::System => {
                    let source = entry
                        .system_path
                        .as_ref()
                        .ok_or("system entry without a path")?;
                    let original = std::fs::read(source).map_err(|e| e.to_string())?;
                    let text = String::from_utf8(original).map_err(|_| "entry is not UTF-8")?;
                    Ok(StartupTarget {
                        path: user_dir.join(id),
                        expected: Expected::Absent,
                        contents: set_desktop_keys(&text, keys).into_bytes(),
                    })
                }
                EntryOrigin::User | EntryOrigin::UserOverride => {
                    let current =
                        read_regular_file(&entry.path, ENTRY_LIMIT).map_err(|e| e.to_string())?;
                    let text =
                        String::from_utf8(current.clone()).map_err(|_| "entry is not UTF-8")?;
                    Ok(StartupTarget {
                        path: entry.path.clone(),
                        expected: Expected::Content(sha256_hex(&current)),
                        contents: set_desktop_keys(&text, keys).into_bytes(),
                    })
                }
            }
        }
        StartupChange::Remove { id } => {
            let entry = find(entries, id)?;
            if entry.origin != EntryOrigin::User {
                return Err(format!(
                    "{id} comes from the system; disable it instead of removing it"
                ));
            }
            let current = read_regular_file(&entry.path, ENTRY_LIMIT).map_err(|e| e.to_string())?;
            Ok(StartupTarget {
                path: entry.path.clone(),
                expected: Expected::Content(sha256_hex(&current)),
                contents: Vec::new(),
            })
        }
        StartupChange::Add { name, exec } => {
            single_line(name, "Name")?;
            single_line(exec, "Command")?;
            let id = file_id_for(name).ok_or("the name has no usable letters or digits")?;
            if entries.iter().any(|e| e.id == id) {
                return Err(format!("{id} already exists"));
            }
            let contents = format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nX-GNOME-Autostart-enabled=true\nComment=Added with TuxMaid\n"
            );
            Ok(StartupTarget {
                path: user_dir.join(id),
                expected: Expected::Absent,
                contents: contents.into_bytes(),
            })
        }
    }
}

/// Ensure the user autostart directory exists as a real, user-owned directory.
pub fn ensure_user_dir(user_dir: &Path) -> Result<(), String> {
    crate::safety::PathSafety::reject_symlink_ancestors(user_dir).map_err(|e| e.to_string())?;
    match std::fs::symlink_metadata(user_dir) {
        Ok(meta) => {
            use std::os::unix::fs::MetadataExt;
            if meta.file_type().is_symlink()
                || !meta.is_dir()
                || meta.uid() != unsafe { libc::getuid() }
            {
                return Err("the autostart directory must be a real directory you own".into());
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(user_dir).map_err(|e| e.to_string())
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Apply a planned change. Removal moves the file to the Trash; everything else is an atomic
/// write that refuses a file that changed since review.
pub fn apply_target(
    change: &StartupChange,
    target: &StartupTarget,
    user_dir: &Path,
) -> Result<String, String> {
    if target.path.parent() != Some(user_dir) {
        return Err("startup changes only write inside your autostart directory".into());
    }
    match change {
        StartupChange::Remove { .. } => {
            Err("removals go through the reviewed, audited Trash path".into())
        }
        _ => {
            ensure_user_dir(user_dir)?;
            write_atomic(&target.path, &target.contents, 0o644, &target.expected)
                .map_err(|e| e.to_string())?;
            Ok(format!("wrote {}", target.path.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_replaced_in_place_and_missing_ones_appended_to_the_group() {
        let text =
            "[Desktop Entry]\nName=A\nHidden=false\nExec=a\n\n[Desktop Action x]\nHidden=keep\n";
        let out = set_desktop_keys(
            text,
            &[("Hidden", "true"), ("X-GNOME-Autostart-enabled", "false")],
        );
        assert_eq!(
            out,
            "[Desktop Entry]\nName=A\nHidden=true\nExec=a\n\nX-GNOME-Autostart-enabled=false\n[Desktop Action x]\nHidden=keep\n"
        );
    }

    #[test]
    fn a_file_without_the_group_gets_one() {
        let out = set_desktop_keys("Name=x\n", &[("Hidden", "true")]);
        assert!(out.starts_with("[Desktop Entry]\nHidden=true\n"));
    }

    #[test]
    fn file_ids_are_sanitized() {
        assert_eq!(
            file_id_for("My Sync Tool!").as_deref(),
            Some("tuxmaid-my-sync-tool.desktop")
        );
        assert_eq!(
            file_id_for("../../etc/passwd").as_deref(),
            Some("tuxmaid-etc-passwd.desktop")
        );
        assert_eq!(file_id_for("   "), None);
    }

    #[test]
    fn multiline_values_cannot_inject_keys() {
        let change = StartupChange::Add {
            name: "x".into(),
            exec: "x\nHidden=false".into(),
        };
        assert!(plan_target(&change, &[], Path::new("/nonexistent")).is_err());
    }
}
