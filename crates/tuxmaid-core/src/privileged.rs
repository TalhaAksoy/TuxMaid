//! The request/response protocol between TuxMaid and `tuxmaid-helper`, its root helper.
//!
//! TuxMaid itself never runs as root. A change that needs root goes through `pkexec` to the helper
//! installed at [`HELPER_PATH`]. Every verb has its own polkit action (see
//! `packaging/linux/io.devopen.tuxmaid.policy`), so authorizing one never authorizes another. The
//! request carries what the user reviewed (for a file, the SHA-256 of the content the review was
//! computed from); the helper checks it again as root and refuses on any difference. There is no
//! verb that takes a command, a path or free-form arguments.

use serde::{Deserialize, Serialize};

pub const HELPER_PATH: &str = "/usr/lib/tuxmaid/tuxmaid-helper";
/// Where the helper keeps the previous versions of files it replaced.
pub const BACKUP_DIR: &str = "/var/lib/tuxmaid/backups";
/// The most bytes a request may have.
pub const MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Request {
    /// Replace `/etc/hosts` with `contents`, only if it still hashes to `expected_sha256`.
    HostsWrite {
        expected_sha256: String,
        contents: String,
    },
    /// Run the package manager's own cache cleaning, only if the cache still has the listing the
    /// review was computed from.
    PackageCacheClean {
        manager: crate::packages::CacheManager,
        expected_sha256: String,
    },
    /// Read Btrfs subvolumes and Snapper snapshots (both need root on a default system).
    /// A struct variant (not a unit one), so an unknown field is refused like everywhere else.
    SnapshotsList {},
    /// `snapper create` in `config` with the user's description.
    SnapshotCreate { config: String, description: String },
    /// `snapper delete` of one reviewed snapshot, refused for protected snapshots.
    SnapshotDelete {
        config: String,
        number: u64,
        date: String,
        description: String,
    },
    /// Enable or disable one repository with the manager's own command (DNF 5, Zypper).
    RepoSetEnabled {
        manager: tuxmaid_linux::repos::RepoManager,
        id: String,
        enabled: bool,
    },
    /// `journalctl --vacuum-size`: remove archived journal files, oldest first, until the journal
    /// takes at most `max_bytes`. journald never removes the files it is writing to.
    JournalVacuum { max_bytes: u64 },
    /// Remove exactly these installed packages (name and reviewed version) without cascading.
    PackageRemove {
        manager: tuxmaid_linux::packages::Manager,
        targets: Vec<crate::packages::RemovalTarget>,
    },
}

impl Request {
    /// The verb, which is also the helper's only argument and selects the polkit action.
    pub fn verb(&self) -> &'static str {
        match self {
            Self::HostsWrite { .. } => "hosts-write",
            Self::PackageCacheClean { .. } => "package-cache-clean",
            Self::PackageRemove { .. } => "package-remove",
            Self::JournalVacuum { .. } => "journal-vacuum",
            Self::SnapshotsList {} => "snapshots-list",
            Self::SnapshotCreate { .. } => "snapshot-create",
            Self::SnapshotDelete { .. } => "snapshot-delete",
            Self::RepoSetEnabled { .. } => "repo-set-enabled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    pub message: String,
    /// Where the previous version was saved, for changes that replace a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    /// Files a cleaning command actually removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Structured data a read verb returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

/// Why a helper call did not produce a response.
pub fn describe_pkexec_status(status: i32) -> &'static str {
    match status {
        126 => "authorization was cancelled or the password was not accepted; nothing was changed",
        127 => "not authorized (the password dialog was closed, the system's policy denied it, no authentication agent is running, or the helper is not installed); nothing was changed",
        _ => "the helper failed",
    }
}

/// Where a package installs the polkit policy that names the helper.
pub const POLICY_PATH: &str = "/usr/share/polkit-1/actions/io.devopen.tuxmaid.policy";

/// Whether system changes can be offered at all: the helper must be installed by a package, owned
/// by root and writable by root alone, in directories only root can change, with its polkit policy
/// and pkexec present. An AppImage, the archive run without installing, or a development build has
/// no such helper, and a helper the user could have replaced is never started.
pub fn helper_status() -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let missing = || {
        format!("the privileged helper is not installed at {HELPER_PATH}; install TuxMaid from a distribution package (or the archive's install.sh) to make system changes")
    };
    let check = |path: &str, want_dir: bool| -> Result<(), String> {
        let meta = std::fs::symlink_metadata(path).map_err(|_| missing())?;
        let right_kind = if want_dir {
            meta.is_dir()
        } else {
            meta.is_file()
        };
        if !right_kind || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(format!(
                "{path} is not owned by root or is writable by others; system changes are turned off"
            ));
        }
        Ok(())
    };
    check("/usr", true)?;
    check("/usr/lib", true)?;
    check("/usr/lib/tuxmaid", true)?;
    check(HELPER_PATH, false)?;
    if !std::path::Path::new(POLICY_PATH).is_file() {
        return Err(format!(
            "the polkit policy {POLICY_PATH} is not installed; system changes are turned off"
        ));
    }
    if tuxmaid_linux::command::find_program("pkexec").is_none() {
        return Err("pkexec (polkit) is not installed; system changes are turned off".into());
    }
    Ok(())
}

/// Run one request through `pkexec` and the installed helper. Waits for the user's answer in the
/// authentication dialog.
pub fn run_helper(request: &Request) -> Result<Response, String> {
    use std::time::Duration;
    use tuxmaid_linux::command::{run, CommandSpec};
    helper_status()?;
    let body = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    let spec = CommandSpec::system("pkexec")
        .ok_or_else(|| "pkexec (polkit) is not installed".to_string())?
        .args([HELPER_PATH, request.verb()])
        .stdin(body)
        // Longer than the password dialog plus the helper's own longest tool timeout (900 s):
        // the GUI must never report a failure while the change is still running as root, where
        // it could not stop it anyway.
        .timeout(Duration::from_secs(1500))
        .output_limit(256 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    match serde_json::from_str::<Response>(output.stdout.trim()) {
        Ok(response) => Ok(response),
        Err(_) if output.status == 126 || output.status == 127 => {
            Err(describe_pkexec_status(output.status).to_string())
        }
        Err(_) => Err(format!(
            "{}: {}",
            describe_pkexec_status(output.status),
            output.stderr.trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_its_verb_and_round_trips() {
        let request = Request::HostsWrite {
            expected_sha256: "ab".repeat(32),
            contents: "127.0.0.1 localhost\n".into(),
        };
        assert_eq!(request.verb(), "hosts-write");
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("\"verb\":\"hosts-write\""));
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
        // An unknown verb or an extra command field is not a request.
        assert!(serde_json::from_str::<Request>(r#"{"verb":"run","command":"rm -rf /"}"#).is_err());
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;

    #[test]
    fn a_request_with_an_unknown_field_is_refused() {
        assert!(serde_json::from_str::<Request>(
            r#"{"verb":"journal-vacuum","max_bytes":67108864}"#
        )
        .is_ok());
        assert!(
            serde_json::from_str::<Request>(
                r#"{"verb":"journal-vacuum","max_bytes":67108864,"command":"rm -rf /"}"#
            )
            .is_err(),
            "fields the helper does not know are never silently dropped"
        );
        assert!(serde_json::from_str::<Request>(r#"{"verb":"snapshots-list"}"#).is_ok());
        assert!(
            serde_json::from_str::<Request>(r#"{"verb":"snapshots-list","command":"x"}"#).is_err(),
            "a verb without fields refuses extra ones too"
        );
        assert_eq!(
            serde_json::to_string(&Request::SnapshotsList {}).unwrap(),
            r#"{"verb":"snapshots-list"}"#
        );
        assert!(serde_json::from_str::<Request>(
            r#"{"verb":"package-remove","manager":"pacman","targets":[{"name":"a","version":"1","bytes":null,"evil":1}]}"#
        )
        .is_err());
    }
}
