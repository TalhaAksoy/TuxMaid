use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::fs_ops::rename_exclusive;
use crate::reporting::AuditLogger;
use crate::safety::PathSafety;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorableItem {
    pub operation_id: String,
    pub timestamp: String,
    pub original_path: String,
    pub trash_path: String,
    pub label: String,
    pub bytes: u64,
    pub exists_in_trash: bool,
    /// TuxMaid restored this very move: a restore of its Trash path was recorded after it and
    /// before any later move reused that path.
    #[serde(default)]
    pub restored: bool,
}

pub struct RecoveryCenter;

impl RecoveryCenter {
    pub fn list_restorable(limit: usize) -> Vec<RestorableItem> {
        let records = AuditLogger::default().read_history(limit * 3);
        restorable_from(records, limit, |trash_path, identity| {
            // Only the item TuxMaid moved there counts: a later item that reused the same Trash
            // name is not offered for restore to this record's original location.
            trash_path.exists() && identity_matches(identity, trash_path)
        })
    }

    pub fn restore(trash_path: &Path, original_path: &Path) -> Result<PathBuf, String> {
        let verified_trash =
            PathSafety::validate_restore_source(trash_path).map_err(|e| e.to_string())?;
        let destination =
            PathSafety::validate_restore_destination(original_path).map_err(|e| e.to_string())?;

        if std::fs::symlink_metadata(&destination).is_ok() {
            return Err(format!(
                "Original path already exists: {}",
                destination.display()
            ));
        }
        // TuxMaid restores only what it moved itself, to the place it came from, while the Trash
        // still holds that very object. Anything else is left to the file manager.
        let record = AuditLogger::default()
            .read_history(usize::MAX)
            .into_iter()
            .find(|record| {
                record.event_type.as_deref() == Some("item")
                    && record.status == "success"
                    && record.trash_path.as_deref() == verified_trash.to_str()
            })
            .ok_or_else(|| {
                format!(
                    "TuxMaid has no record of moving {} to the Trash; restore it from your file manager",
                    verified_trash.display()
                )
            })?;
        if record.path.as_deref() != destination.to_str() {
            return Err(format!(
                "{} can only be restored to the location it was moved from",
                verified_trash.display()
            ));
        }
        let recorded_identity = record.trash_identity;
        if !identity_matches(recorded_identity.as_deref(), &verified_trash) {
            return Err(format!(
                "The item in Trash is no longer the one TuxMaid moved there: {}",
                verified_trash.display()
            ));
        }

        let authorize = || -> Result<(), crate::safety::PathSafetyError> {
            PathSafety::validate_restore_source(&verified_trash)?;
            PathSafety::validate_restore_destination(&destination)?;
            if !identity_matches(recorded_identity.as_deref(), &verified_trash) {
                return Err(crate::safety::PathSafetyError::TargetUnavailable(
                    verified_trash.clone(),
                ));
            }
            Ok(())
        };
        rename_exclusive(
            &verified_trash,
            &destination,
            recorded_identity.as_deref(),
            authorize,
        )
        .map_err(|e| e.to_string())?;
        // The restored item no longer belongs to the Trash, so its `.trashinfo` goes too. A
        // failure here leaves a stale info entry, never a lost file, and is reported.
        let info_cleanup = crate::trash::remove_info_for(&verified_trash);
        AuditLogger::default()
            .log_restore(
                &uuid::Uuid::new_v4().to_string(),
                &verified_trash,
                &destination,
            )
            .map_err(|error| error.to_string())?;
        info_cleanup.map_err(|error| {
            format!(
                "Restored {}, but its Trash info file could not be removed: {error}",
                destination.display()
            )
        })?;
        Ok(destination)
    }
}

/// The Trash moves among `records` (newest first, as [`AuditLogger::read_history`] returns them),
/// with whether each is still in the Trash (`in_trash`) and whether TuxMaid restored it.
pub fn restorable_from(
    records: Vec<crate::reporting::OperationRecord>,
    limit: usize,
    in_trash: impl Fn(&Path, Option<&str>) -> bool,
) -> Vec<RestorableItem> {
    let mut restorable = Vec::new();
    // Trash paths restored by a record newer than the one being read. A move takes the newest
    // restore of its path that came after it, so a path reused by a later move is never
    // mistaken for restored.
    let mut restored_later = std::collections::HashSet::new();
    for record in records {
        if record.event_type.as_deref() == Some("restore") && record.status == "success" {
            if let Some(trash) = &record.trash_path {
                restored_later.insert(trash.clone());
            }
            continue;
        }
        if record.event_type.as_deref() != Some("item") || record.status != "success" {
            continue;
        }
        let (Some(trash_str), Some(orig_str)) = (&record.trash_path, &record.path) else {
            continue;
        };
        let trash_path = PathBuf::from(trash_str);
        let restored = restored_later.remove(trash_str);
        restorable.push(RestorableItem {
            operation_id: record.operation_id,
            timestamp: record.timestamp,
            original_path: orig_str.clone(),
            trash_path: trash_str.clone(),
            label: record.label.unwrap_or_else(|| {
                trash_path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            }),
            bytes: record.processed_estimated_bytes,
            exists_in_trash: in_trash(&trash_path, record.trash_identity.as_deref()),
            restored,
        });
        if restorable.len() >= limit {
            break;
        }
    }
    restorable
}

/// Whether the item at `trash_path` is the one an audit record describes. A record without an
/// identity proves nothing about the item and never matches.
fn identity_matches(recorded: Option<&str>, trash_path: &Path) -> bool {
    match recorded {
        None => false,
        Some(expected) => {
            crate::reporting::trash_identity_of(trash_path).as_deref() == Some(expected)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reporting::OperationRecord;

    fn record(event: &str, trash: &str) -> OperationRecord {
        serde_json::from_value(serde_json::json!({
            "timestamp": "2026-12-08T12:00:00Z",
            "operation_id": "op",
            "event_type": event,
            "path": "/home/u/file",
            "status": "success",
            "trash_path": trash,
            "processed_estimated_bytes": 10,
            "estimated_reclaimed_bytes": 0,
        }))
        .expect("record")
    }

    #[test]
    fn a_restored_move_reads_restored_and_a_later_reuse_of_its_path_does_not() {
        // Oldest first: move A to t1, restore t1, move B to t1 again (the name was free), and a
        // move to t2 that nobody restored.
        let mut records = vec![
            record("item", "/t/t1"),
            record("restore", "/t/t1"),
            record("item", "/t/t1"),
            record("item", "/t/t2"),
        ];
        records.reverse();
        let items = restorable_from(records, 10, |_, _| false);
        let flags: Vec<bool> = items.iter().map(|item| item.restored).collect();
        // Newest first: t2 (not restored), B at t1 (not restored), A at t1 (restored).
        assert_eq!(flags, vec![false, false, true]);
    }
}
