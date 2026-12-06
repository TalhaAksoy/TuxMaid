//! Btrfs subvolumes and Snapper snapshots.
//!
//! Listing them needs root on a default system (`btrfs subvolume list` is privileged and Snapper
//! only answers users its configuration allows), so the root helper reads them behind its own
//! polkit action. Snapshots are created and deleted only through Snapper; a Timeshift snapshot is
//! never touched; there is no rollback, balance or repair. Deletion refuses the running system,
//! the default (boot) snapshot and snapshots marked important.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub number: u64,
    pub kind: String,
    pub pre_number: Option<u64>,
    pub date: String,
    pub description: String,
    pub cleanup: String,
    pub important: bool,
    pub active: bool,
    pub default: bool,
}

impl Snapshot {
    /// Why this snapshot must never be deleted, if it must not.
    pub fn protected_reason(&self) -> Option<&'static str> {
        if self.number == 0 {
            Some("the current system")
        } else if self.active {
            Some("the running system")
        } else if self.default {
            Some("the default boot snapshot")
        } else if self.important {
            Some("marked important")
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapperConfig {
    pub name: String,
    pub subvolume: String,
    pub snapshots: Vec<Snapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subvolume {
    pub id: u64,
    pub top_level: u64,
    pub path: String,
    pub readonly: bool,
    pub default: bool,
    /// Where it is mounted, if it is.
    pub mounted_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtrfsSubvolumes {
    pub mount: String,
    pub subvolumes: Vec<Subvolume>,
}

/// Everything the helper reports.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotInventory {
    pub snapper: Vec<SnapperConfig>,
    pub filesystems: Vec<BtrfsSubvolumes>,
    /// Timeshift is installed: its snapshots are left to Timeshift.
    pub timeshift: bool,
    /// What could not be read.
    pub notes: Vec<String>,
}

/// Read everything through the root helper (polkit asks for an administrator password).
pub fn read_inventory() -> Result<SnapshotInventory, String> {
    let response = crate::privileged::run_helper(&crate::privileged::Request::SnapshotsList {})?;
    if !response.ok {
        return Err(response.message);
    }
    serde_json::from_value(
        response
            .payload
            .ok_or("the helper returned no snapshot data")?,
    )
    .map_err(|e| e.to_string())
}

/// `snapper --jsonout list-configs`.
pub fn parse_snapper_configs(json: &str) -> Vec<(String, String)> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| v.get("configs").cloned())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            Some((
                c.get("config")?.as_str()?.to_string(),
                c.get("subvolume")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// `snapper --jsonout -c <config> list`.
pub fn parse_snapper_list(json: &str, config: &str) -> Vec<Snapshot> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| v.get(config).cloned())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|s| {
            let text = |key: &str| {
                s.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            Some(Snapshot {
                number: s.get("number")?.as_u64()?,
                kind: text("type"),
                pre_number: s.get("pre-number").and_then(|v| v.as_u64()),
                date: text("date"),
                description: text("description"),
                cleanup: text("cleanup"),
                important: s
                    .get("userdata")
                    .and_then(|u| u.get("important"))
                    .and_then(|v| v.as_str())
                    == Some("yes"),
                active: s.get("active").and_then(|v| v.as_bool()).unwrap_or(false),
                default: s.get("default").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

/// `btrfs subvolume list <mount>` lines: `ID 257 gen 9 top level 256 path .snapshots/1/snapshot`.
pub fn parse_subvolume_list(text: &str) -> Vec<(u64, u64, String)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next()? == "ID").then_some(())?;
            let id = words.next()?.parse().ok()?;
            (words.next()? == "gen").then_some(())?;
            words.next()?;
            (words.next()? == "top").then_some(())?;
            (words.next()? == "level").then_some(())?;
            let top_level = words.next()?.parse().ok()?;
            (words.next()? == "path").then_some(())?;
            let path = words.collect::<Vec<_>>().join(" ");
            Some((id, top_level, path))
        })
        .collect()
}

/// `btrfs subvolume get-default <mount>`: `ID 256 gen … path @` or `ID 5 (FS_TREE)`.
pub fn parse_default_subvolume(text: &str) -> Option<u64> {
    text.split_whitespace().nth(1)?.parse().ok()
}

/// `btrfs subvolume show <path>`: the `Subvolume ID:` line.
pub fn parse_subvolume_show_id(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("Subvolume ID:"))
        .and_then(|id| id.trim().parse().ok())
}

/// A snapshot description as the user typed it: one line, printable, at most 200 characters.
pub fn valid_description(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 200 && !text.chars().any(|c| c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured from snapper and btrfs-progs on a disposable Btrfs image in a container.
    const LIST: &str = r#"{"test":[{"subvolume":"/mnt/b","number":0,"default":false,"active":false,"type":"single","pre-number":null,"date":"","user":"root","used-space":null,"cleanup":"","description":"current","userdata":null},{"subvolume":"/mnt/b","number":1,"default":false,"active":false,"type":"single","pre-number":null,"date":"2026-12-06 17:27:56","user":"root","used-space":null,"cleanup":"number","description":"first","userdata":null},{"subvolume":"/mnt/b","number":2,"default":false,"active":false,"type":"single","pre-number":null,"date":"2026-12-06 17:27:56","user":"root","used-space":null,"cleanup":"","description":"keep","userdata":{"important":"yes"}}]}"#;

    #[test]
    fn captured_snapper_output_parses_with_protection() {
        assert_eq!(
            parse_snapper_configs(r#"{"configs":[{"config":"test","subvolume":"/mnt/b"}]}"#),
            [("test".to_string(), "/mnt/b".to_string())]
        );
        let snapshots = parse_snapper_list(LIST, "test");
        assert_eq!(snapshots.len(), 3);
        assert_eq!(snapshots[0].protected_reason(), Some("the current system"));
        assert_eq!(snapshots[1].protected_reason(), None);
        assert_eq!(snapshots[1].cleanup, "number");
        assert_eq!(snapshots[2].protected_reason(), Some("marked important"));
        let running = Snapshot {
            active: true,
            ..snapshots[1].clone()
        };
        assert_eq!(running.protected_reason(), Some("the running system"));
    }

    #[test]
    fn captured_subvolume_listing_parses() {
        let list = "ID 256 gen 10 top level 5 path .snapshots\nID 257 gen 9 top level 256 path .snapshots/1/snapshot\n";
        assert_eq!(
            parse_subvolume_list(list),
            [
                (256, 5, ".snapshots".to_string()),
                (257, 256, ".snapshots/1/snapshot".to_string())
            ]
        );
        assert_eq!(parse_default_subvolume("ID 5 (FS_TREE)\n"), Some(5));
        assert_eq!(
            parse_default_subvolume("ID 256 gen 31 top level 5 path @\n"),
            Some(256)
        );
    }

    #[test]
    fn subvolume_show_id_parses() {
        let show = ".snapshots/1/snapshot\n\tName: \t\t\tsnapshot\n\tUUID: \t\t\t-\n\tSubvolume ID: \t\t258\n\tGeneration: \t\t12\n";
        assert_eq!(parse_subvolume_show_id(show), Some(258));
        assert_eq!(parse_subvolume_show_id("ERROR: not a subvolume"), None);
    }

    #[test]
    fn descriptions_are_single_printable_lines() {
        assert!(valid_description("before upgrade"));
        assert!(!valid_description(""));
        assert!(!valid_description("two\nlines"));
        assert!(!valid_description(&"x".repeat(201)));
    }
}
