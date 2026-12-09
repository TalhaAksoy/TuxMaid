use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::models::{CleanupItem, OperationResult};
use crate::safety::{dirs_home, PathSafety, PathSafetyError};
use crate::system::{human_bytes, statvfs_disk_info};

pub struct FreeSpaceProbe {
    /// Free bytes before the operation, once per filesystem, measured at a directory that still
    /// exists after the items inside it are removed.
    initial_free: HashMap<String, (PathBuf, u64)>,
}

/// One key per filesystem: its block device for disk filesystems (Btrfs subvolumes share the
/// device and one free-space pool, although each has its own `st_dev`), the mount's device
/// numbers otherwise.
fn filesystem_key(mounts: &[tuxmaid_linux::procfs::MountInfo], path: &Path) -> Option<String> {
    let mount = tuxmaid_linux::procfs::mount_containing(mounts, path)?;
    Some(if mount.source.starts_with('/') {
        format!("{}:{}", mount.fs_type, mount.source)
    } else {
        format!("{}:{}", mount.major, mount.minor)
    })
}

impl FreeSpaceProbe {
    pub fn capture<'a, I>(paths: I) -> Self
    where
        I: IntoIterator<Item = Option<&'a Path>>,
    {
        let mounts = tuxmaid_linux::procfs::read_mountinfo();
        let mut initial_free = HashMap::new();
        for path in paths.into_iter().flatten() {
            let anchor = path.parent().unwrap_or(path).to_path_buf();
            let Some(key) = filesystem_key(&mounts, &anchor) else {
                continue;
            };
            if let std::collections::hash_map::Entry::Vacant(entry) = initial_free.entry(key) {
                if let Some(stats) = statvfs_disk_info(&anchor) {
                    entry.insert((anchor, stats.free_bytes));
                }
            }
        }
        if initial_free.is_empty() {
            if let Some(home) = dirs_home() {
                if let (Some(key), Some(stats)) =
                    (filesystem_key(&mounts, &home), statvfs_disk_info(&home))
                {
                    initial_free.insert(key, (home, stats.free_bytes));
                }
            }
        }
        Self { initial_free }
    }

    /// How many filesystems are measured.
    pub fn filesystems(&self) -> usize {
        self.initial_free.len()
    }

    pub fn finish(self) -> (Option<i64>, Vec<String>) {
        let mut notes = Vec::new();
        let mut total_delta: i64 = 0;
        let mut measured = false;

        for (anchor, before) in self.initial_free.into_values() {
            if let Some(stats) = statvfs_disk_info(&anchor) {
                let delta = stats.free_bytes as i64 - before as i64;
                total_delta += delta;
                measured = true;
                let direction = if delta >= 0 { "increase" } else { "decrease" };
                notes.push(format!(
                    "Observed free space {direction} of {} on {}",
                    human_bytes(delta.unsigned_abs()),
                    anchor.display()
                ));
            }
        }

        if measured {
            (Some(total_delta), notes)
        } else {
            (None, notes)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationRecord {
    pub timestamp: String,
    pub operation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trash_path: Option<String>,
    /// `device:inode` of the item right after it was moved to the Trash. A restore compares it so
    /// that a different item that later took the same Trash name is never restored in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_identity: Option<String>,
    pub processed_estimated_bytes: u64,
    pub estimated_reclaimed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reclaim_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned_estimated_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trash_moved_estimated_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_free_bytes_delta: Option<i64>,
}

pub struct AuditLogger {
    pub log_dir: PathBuf,
    pub log_file: PathBuf,
}

impl Default for AuditLogger {
    fn default() -> Self {
        // Without a usable XDG state home the directory is a relative placeholder that
        // `ensure_audit_safe` refuses, so no operation can start without an audit trail.
        let log_dir = tuxmaid_linux::xdg::state_home()
            .map(|state| state.join("tuxmaid"))
            .unwrap_or_else(|| PathBuf::from("tuxmaid-state-unavailable"));
        let log_file = log_dir.join("operations.jsonl");
        Self { log_dir, log_file }
    }
}

impl AuditLogger {
    pub fn ensure_audit_safe(&self) -> Result<(), PathSafetyError> {
        use std::os::unix::fs::PermissionsExt;

        let uid = unsafe { libc::getuid() };
        if !self.log_dir.is_absolute() {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "audit log directory must be absolute (XDG state home unavailable)".into(),
            ));
        }
        PathSafety::reject_symlink_ancestors(&self.log_dir)?;
        match fs::symlink_metadata(&self.log_dir) {
            Ok(dir_meta) => {
                if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() || dir_meta.uid() != uid
                {
                    return Err(PathSafetyError::NotOwnedByCurrentUser(self.log_dir.clone()));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // `$XDG_STATE_HOME` may not exist yet; the specification asks for 0700 when a
                // base directory is created.
                let mut builder = fs::DirBuilder::new();
                std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
                builder
                    .recursive(true)
                    .create(&self.log_dir)
                    .map_err(|_| PathSafetyError::TargetUnavailable(self.log_dir.clone()))?;
                fs::set_permissions(&self.log_dir, fs::Permissions::from_mode(0o700))
                    .map_err(|_| PathSafetyError::TargetUnavailable(self.log_dir.clone()))?;
                let dir_meta = fs::symlink_metadata(&self.log_dir)
                    .map_err(|_| PathSafetyError::TargetUnavailable(self.log_dir.clone()))?;
                if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() || dir_meta.uid() != uid
                {
                    return Err(PathSafetyError::NotOwnedByCurrentUser(self.log_dir.clone()));
                }
            }
            Err(_) => {
                return Err(PathSafetyError::TargetUnavailable(self.log_dir.clone()));
            }
        }
        PathSafety::reject_symlink_ancestors(&self.log_dir)?;

        match fs::symlink_metadata(&self.log_file) {
            Ok(file_meta) => {
                if file_meta.file_type().is_symlink()
                    || !file_meta.is_file()
                    || file_meta.uid() != uid
                {
                    return Err(PathSafetyError::NotOwnedByCurrentUser(
                        self.log_file.clone(),
                    ));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(PathSafetyError::TargetUnavailable(self.log_file.clone()));
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn log_item(
        &self,
        item: &CleanupItem,
        status: &str,
        error: Option<&str>,
        operation_id: &str,
        trash_path: Option<&Path>,
        processed_estimated_bytes: u64,
        estimated_reclaimed_bytes: u64,
        reclaim_status: Option<&str>,
    ) -> io::Result<()> {
        let record = OperationRecord {
            timestamp: tuxmaid_linux::timefmt::now_rfc3339_utc(),
            operation_id: operation_id.to_string(),
            event_type: Some("item".into()),
            category: Some(item.category.as_str().to_string()),
            label: Some(item.label.clone()),
            path: item.path.as_ref().map(|p| p.to_string_lossy().to_string()),
            status: status.to_string(),
            error: error.map(String::from),
            trash_path: trash_path.map(|p| p.to_string_lossy().to_string()),
            trash_identity: trash_path.and_then(trash_identity_of),
            processed_estimated_bytes,
            estimated_reclaimed_bytes,
            reclaim_status: reclaim_status.map(String::from),
            details: None,
            freed: None,
            failed: None,
            skipped: None,
            scanned_estimated_bytes: None,
            trash_moved_estimated_bytes: None,
            observed_free_bytes_delta: None,
        };

        self.append_record(&record)
    }

    pub fn log_restore(
        &self,
        operation_id: &str,
        trash_path: &Path,
        restored_path: &Path,
    ) -> io::Result<()> {
        self.ensure_audit_safe()
            .map_err(|error| io::Error::new(io::ErrorKind::PermissionDenied, error.to_string()))?;
        let record = OperationRecord {
            timestamp: tuxmaid_linux::timefmt::now_rfc3339_utc(),
            operation_id: operation_id.to_string(),
            event_type: Some("restore".into()),
            category: Some("Trash recovery".into()),
            label: Some("Restored from Trash".into()),
            path: Some(restored_path.to_string_lossy().to_string()),
            status: "success".into(),
            error: None,
            trash_path: Some(trash_path.to_string_lossy().to_string()),
            trash_identity: None,
            processed_estimated_bytes: 0,
            estimated_reclaimed_bytes: 0,
            reclaim_status: Some("restored".into()),
            details: None,
            freed: None,
            failed: None,
            skipped: None,
            scanned_estimated_bytes: None,
            trash_moved_estimated_bytes: None,
            observed_free_bytes_delta: None,
        };
        self.append_record(&record)
    }

    pub fn log_summary(
        &self,
        title: &str,
        result: &OperationResult,
        operation_id: &str,
    ) -> io::Result<()> {
        let record = OperationRecord {
            timestamp: tuxmaid_linux::timefmt::now_rfc3339_utc(),
            operation_id: operation_id.to_string(),
            event_type: Some("operation_summary".into()),
            category: None,
            label: Some(title.to_string()),
            path: None,
            status: if result.failed > 0 {
                "completed_with_errors".into()
            } else if result.partial > 0 {
                "completed_partially".into()
            } else {
                "completed".into()
            },
            error: None,
            trash_path: None,
            trash_identity: None,
            processed_estimated_bytes: result.processed_estimated_bytes,
            estimated_reclaimed_bytes: result.freed,
            reclaim_status: None,
            details: if result.details.is_empty() {
                None
            } else {
                Some(result.details.clone())
            },
            freed: Some(result.freed),
            failed: Some(result.failed),
            skipped: Some(result.skipped),
            scanned_estimated_bytes: Some(result.scanned_estimated_bytes),
            trash_moved_estimated_bytes: Some(result.trash_moved_estimated_bytes),
            observed_free_bytes_delta: result.observed_free_bytes_delta,
        };

        self.append_record(&record)
    }

    fn append_record(&self, record: &OperationRecord) -> io::Result<()> {
        self.ensure_audit_safe()
            .map_err(|error| io::Error::new(io::ErrorKind::PermissionDenied, error.to_string()))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.log_file)?;
        let mut line = serde_json::to_vec(record)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        line.push(b'\n');
        // A previous writer that was killed mid-record leaves a tail without a newline. Starting
        // this record on a fresh line keeps it parseable instead of gluing it to the fragment.
        if ends_without_newline(&mut file)? {
            line.insert(0, b'\n');
        }
        // One `write` per record: with O_APPEND the kernel places it atomically at the end, so
        // records from two TuxMaid instances never interleave inside a line.
        file.write_all(&line)?;
        Ok(())
    }

    pub fn read_history(&self, limit: usize) -> Vec<OperationRecord> {
        let mut records = Vec::new();
        if let Ok(file) = fs::File::open(&self.log_file) {
            // Split on raw bytes: one damaged or non-UTF-8 line (an interrupted write) is skipped
            // on its own and never hides the records that follow it.
            let reader = BufReader::new(file);
            for line in reader.split(b'\n').map_while(Result::ok) {
                if let Ok(record) = serde_json::from_slice::<OperationRecord>(&line) {
                    records.push(record);
                }
            }
        }
        records.reverse();
        if records.len() > limit {
            records.truncate(limit);
        }
        records
    }
}

/// The summary title the cleanup engine writes for its own part of an operation. The operation
/// that ran it (`OperationService::execute`) always writes the summary the user reviewed as well,
/// so this one is not counted again.
pub const ENGINE_SUMMARY_TITLE: &str = "Cleanup operation";

/// How many operations `records` describe and how many bytes they reclaimed. Every reviewed
/// operation ends with one summary record (`OperationService`), whose `freed` is what it
/// reclaimed; item records, restore records and the cleanup engine's own summary are its details.
pub fn history_totals(records: &[OperationRecord]) -> (usize, u64) {
    let summaries = records.iter().filter(|record| {
        record.event_type.as_deref() == Some("operation_summary")
            && record.label.as_deref() != Some(ENGINE_SUMMARY_TITLE)
    });
    summaries.fold((0, 0u64), |(count, bytes), record| {
        (
            count + 1,
            bytes.saturating_add(record.freed.unwrap_or(record.estimated_reclaimed_bytes)),
        )
    })
}

/// The size a History row shows: what the record handled (a Trash move reclaims nothing until
/// the Trash is emptied, but it did move that much), or `None` for a record that handled no data.
pub fn record_size(record: &OperationRecord) -> Option<u64> {
    let size = record
        .processed_estimated_bytes
        .max(record.freed.unwrap_or(record.estimated_reclaimed_bytes));
    (size > 0).then_some(size)
}

/// Whether a non-empty file's last byte is not a newline.
fn ends_without_newline(file: &mut fs::File) -> io::Result<bool> {
    use std::io::{Seek, SeekFrom};
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(length - 1))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)?;
    Ok(last[0] != b'\n')
}

/// The identity of one object in the Trash, without following a final symbolic link.
///
/// `device:inode` alone is not enough: ext4 and other filesystems hand a freed inode number to the
/// next file immediately, so an unrelated item that later takes the same Trash name can carry the
/// same pair. The identity therefore also records the inode **generation** (`FS_IOC_GETVERSION`,
/// which changes whenever an inode number is reused, on ext4, XFS and Btrfs) and the **birth
/// time** (`statx`), each when the filesystem provides it. Two different objects can only match if
/// the filesystem offers neither and reuses the number.
pub fn trash_identity_of(path: &Path) -> Option<String> {
    crate::fs_ops::identity_of(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(operation: &str, event: &str, processed: u64, freed: Option<u64>) -> OperationRecord {
        serde_json::from_value(serde_json::json!({
            "timestamp": "2026-12-08T12:00:00Z",
            "operation_id": operation,
            "event_type": event,
            "status": "success",
            "processed_estimated_bytes": processed,
            "estimated_reclaimed_bytes": freed.unwrap_or(0),
            "freed": freed,
        }))
        .expect("record")
    }

    #[test]
    fn history_counts_each_operation_once() {
        let mut engine_summary = record("engine", "operation_summary", 3_000_000, Some(3_000_000));
        engine_summary.label = Some(ENGINE_SUMMARY_TITLE.into());
        let records = vec![
            // A permanent deletion of 3 MB: the engine's item and summary, the operation's summary.
            record("engine", "item", 3_000_000, Some(3_000_000)),
            engine_summary,
            record("delete", "operation_summary", 3_000_000, Some(3_000_000)),
            // A Trash move of 20 MB: reclaims nothing yet.
            record("move-item", "item", 20_000_000, None),
            record("trash", "operation_summary", 20_000_000, Some(0)),
            // A restore operation: its summary, and the restore record under an id of its own.
            record("restore-op", "operation_summary", 0, Some(0)),
            record("restore-record", "restore", 0, None),
        ];
        assert_eq!(history_totals(&records), (3, 3_000_000));
        assert_eq!(record_size(&records[3]), Some(20_000_000));
        assert_eq!(record_size(&records[6]), None);
    }
}
