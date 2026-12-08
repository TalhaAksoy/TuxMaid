use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::config::Config;
use crate::fs_ops::{remove_reviewed_path, RemovalOutcome, ReviewedTree};
use crate::models::{
    ActionType, CleanupAction, CleanupCategory, CleanupItem, OperationResult, RiskLevel,
};
use crate::reporting::{AuditLogger, FreeSpaceProbe};
use crate::safety::{manual_cache_allowed, require_utf8_trash_target, PathSafety, PathSafetyError};
use crate::system::{human_bytes, process_running, size_of};

/// What executing one item did.
#[derive(Debug, Default)]
pub struct ItemOutcome {
    /// Where a Trash move put the item.
    pub trash_destination: Option<PathBuf>,
    /// What a permanent folder removal kept because the review did not cover it.
    pub removal: RemovalOutcome,
    /// The change was made, but cleaning up its metadata afterwards failed.
    pub metadata_warning: Option<String>,
}

/// The report line for an item whose folder kept entries the review did not cover.
fn kept_message(removal: &RemovalOutcome) -> String {
    let mut message = format!(
        "partially completed: everything the review listed was removed, but {} entr{} added or replaced after the review {} kept, with the folders holding them",
        removal.kept_unreviewed,
        if removal.kept_unreviewed == 1 { "y" } else { "ies" },
        if removal.kept_unreviewed == 1 { "was" } else { "were" },
    );
    if !removal.kept_examples.is_empty() {
        message.push_str(&format!(" ({})", removal.kept_examples.join(", ")));
    }
    message
}

#[derive(Default)]
pub struct Cleaner {
    pub config: Config,
    pub safety: PathSafety,
    pub logger: AuditLogger,
    /// Things that happened but must be said: an item moved to the Trash whose History record
    /// could not be written. Drained by the caller into its report.
    pub warnings: std::sync::Mutex<Vec<String>>,
}

impl Cleaner {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            safety: PathSafety::default(),
            logger: AuditLogger::default(),
            warnings: Default::default(),
        }
    }

    /// The warnings collected since the last call.
    pub fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub fn execute<F>(
        &self,
        items: &[CleanupItem],
        apply: bool,
        allow_manual_fallback: bool,
        mut progress: F,
    ) -> Result<OperationResult, String>
    where
        F: FnMut(usize, usize, &CleanupItem, &str),
    {
        let mut result = OperationResult {
            scanned_estimated_bytes: items.iter().map(|i| i.estimated_bytes).sum(),
            ..Default::default()
        };

        if !apply {
            result.skipped = items.len();
            result.details.push("DRY RUN: no files were changed".into());
            return Ok(result);
        }

        let euid = unsafe { libc::geteuid() };
        let uid = unsafe { libc::getuid() };
        if euid == 0 || uid == 0 {
            return Err("TuxMaid must run as your normal user, never with sudo/root".into());
        }

        reject_trash_emptying_with_trash_moves(items)?;
        self.logger.ensure_audit_safe().map_err(|e| e.to_string())?;

        let operation_id = Uuid::new_v4().to_string();
        let free_space = FreeSpaceProbe::capture(items.iter().map(|i| i.path.as_deref()));

        for (idx, item) in items.iter().enumerate() {
            let index = idx + 1;
            progress(index, items.len(), item, "running");

            if item.risk == RiskLevel::ManualOnly
                && !(allow_manual_fallback && item.action.kind == ActionType::ManualCacheFallback)
            {
                result.skipped += 1;
                let _ = self.logger.log_item(
                    item,
                    "skipped",
                    Some("Manual action requires explicit authorization"),
                    &operation_id,
                    None,
                    0,
                    0,
                    None,
                );
                progress(index, items.len(), item, "skipped");
                continue;
            }

            if let Some(app) = &item.requires_app_closed {
                if process_running(app) {
                    result.skipped += 1;
                    let msg = format!("Close {app} first");
                    result.details.push(format!("{}: {msg}", item.label));
                    let _ = self.logger.log_item(
                        item,
                        "skipped",
                        Some(&msg),
                        &operation_id,
                        None,
                        0,
                        0,
                        None,
                    );
                    progress(index, items.len(), item, "skipped");
                    continue;
                }
            }

            // A target that no longer exists was not cleaned by this operation; reporting it as
            // a success with its estimate would claim space that was never freed here.
            if let Some(path) = item.path.as_deref() {
                if matches!(
                    std::fs::symlink_metadata(path),
                    Err(ref error) if error.kind() == io::ErrorKind::NotFound
                ) {
                    result.skipped += 1;
                    let msg = "already gone before this operation; nothing was done";
                    result.details.push(format!("{}: {msg}", item.label));
                    let _ = self.logger.log_item(
                        item,
                        "skipped",
                        Some(msg),
                        &operation_id,
                        None,
                        0,
                        0,
                        None,
                    );
                    progress(index, items.len(), item, "skipped");
                    continue;
                }
            }

            let measured_path = if item.action.kind != ActionType::MoveToTrash {
                item.path.as_deref()
            } else {
                None
            };
            let before = measured_path.map(|p| size_of(p, None)).unwrap_or(0);

            match self.execute_item(item, allow_manual_fallback) {
                Ok(ItemOutcome {
                    trash_destination,
                    removal,
                    metadata_warning,
                }) => {
                    let after = measured_path.map(|p| size_of(p, None)).unwrap_or(0);
                    let mut reclaimed = 0;
                    result.processed_estimated_bytes += item.estimated_bytes;

                    let reclaim_status = if item.action.kind == ActionType::MoveToTrash {
                        result.trash_moved_estimated_bytes += item.estimated_bytes;
                        "moved_to_trash_not_reclaimed"
                    } else if item.action.kind == ActionType::Command {
                        if item.path.is_some() && before > 0 && after >= before {
                            result.failed += 1;
                            let msg = format!(
                                "command reported success but {} remains in path",
                                human_bytes(after)
                            );
                            result.details.push(format!("{}: {msg}", item.label));
                            let _ = self.logger.log_item(
                                item,
                                "failed",
                                Some(&msg),
                                &operation_id,
                                None,
                                0,
                                0,
                                None,
                            );
                            progress(index, items.len(), item, "failed");
                            continue;
                        }
                        reclaimed = before.saturating_sub(after);
                        if reclaimed > 0 {
                            result.freed += reclaimed;
                            "verified_reduction"
                        } else {
                            result.unknown_reclaim_count += 1;
                            "unknown_manager_effect"
                        }
                    } else {
                        reclaimed = before.saturating_sub(after);
                        // Entries kept because the review did not cover them can outweigh what
                        // was removed; the item is then reported as partial, not as failed.
                        if removal.kept_unreviewed == 0 && before > 0 && after >= before {
                            result.failed += 1;
                            let msg = format!(
                                "cleanup returned success but {} remains in path",
                                human_bytes(after)
                            );
                            result.details.push(format!("{}: {msg}", item.label));
                            let _ = self.logger.log_item(
                                item,
                                "failed",
                                Some(&msg),
                                &operation_id,
                                None,
                                0,
                                0,
                                None,
                            );
                            progress(index, items.len(), item, "failed");
                            continue;
                        }
                        result.freed += reclaimed;
                        "estimated_from_target_size"
                    };

                    let partial = removal.kept_unreviewed > 0 || metadata_warning.is_some();
                    let partial_note = if removal.kept_unreviewed > 0 {
                        Some(kept_message(&removal))
                    } else {
                        metadata_warning
                    };
                    if let Some(note) = &partial_note {
                        result.partial += 1;
                        result.kept_unreviewed += removal.kept_unreviewed;
                        result.details.push(format!("{}: {note}", item.label));
                    }
                    if let Err(error) = self.logger.log_item(
                        item,
                        if partial { "partial" } else { "success" },
                        partial_note.as_deref(),
                        &operation_id,
                        trash_destination.as_deref(),
                        item.estimated_bytes,
                        reclaimed,
                        Some(reclaim_status),
                    ) {
                        // The action happened, so it is not a failure; but without its record it
                        // is missing from History, and a Trash move cannot be restored from
                        // TuxMaid (the file manager still can). Say so instead of staying silent.
                        result.details.push(format!(
                            "{}: done, but its History record could not be written ({error}); restore it from the file manager if needed",
                            item.label
                        ));
                    }
                    progress(
                        index,
                        items.len(),
                        item,
                        if partial { "partial" } else { "success" },
                    );
                }
                Err(err_msg) => {
                    result.failed += 1;
                    result.details.push(format!("{}: {err_msg}", item.label));
                    let _ = self.logger.log_item(
                        item,
                        "failed",
                        Some(&err_msg),
                        &operation_id,
                        None,
                        0,
                        0,
                        None,
                    );
                    progress(index, items.len(), item, "failed");
                }
            }
        }

        let (delta, notes) = free_space.finish();
        result.observed_free_bytes_delta = delta;
        result.measurement_notes = notes;

        let _ = self.logger.log_summary(
            crate::reporting::ENGINE_SUMMARY_TITLE,
            &result,
            &operation_id,
        );
        Ok(result)
    }

    pub fn execute_authorized<F>(
        &self,
        scope: &str,
        token: &str,
        plan: &crate::review::ReviewPlan,
        items: &[CleanupItem],
        extra_opt_in: bool,
        progress: F,
    ) -> Result<OperationResult, String>
    where
        F: FnMut(usize, usize, &CleanupItem, &str),
    {
        crate::review::AUTHORIZATION_MANAGER
            .validate_and_consume(scope, token, plan, extra_opt_in)
            .map_err(|e| format!("Core authorization rejected: {e}"))?;

        self.execute(items, true, extra_opt_in, progress)
    }

    pub fn execute_item(
        &self,
        item: &CleanupItem,
        allow_manual_fallback: bool,
    ) -> Result<ItemOutcome, String> {
        require_normal_user()?;
        let expected = item.reviewed_identity.as_deref();
        let tree = item.reviewed_tree.as_deref();
        match item.action.kind {
            ActionType::RemovePath => {
                let path = item.path.as_ref().ok_or("missing path")?;
                let removal = self
                    .remove_path(path, expected, tree)
                    .map_err(|e| e.to_string())?;
                // A Trash folder that kept entries added after the review is still in the Trash, so
                // its `.trashinfo` stays with it.
                let mut metadata_warning = None;
                if item.category == CleanupCategory::Trash && removal.kept_unreviewed == 0 {
                    // A permanently deleted Trash item takes its `.trashinfo` with it, so the
                    // Trash never lists an entry whose file is gone. If that fails the item is
                    // gone anyway: the deletion completed and only the metadata cleanup did not,
                    // which is reported as such rather than as a failed deletion (F7b).
                    if let Err(e) = crate::trash::remove_info_for(path) {
                        metadata_warning = Some(format!(
                            "the item was permanently deleted, but its Trash information file could not be removed ({e}); the file manager may list a stale entry"
                        ));
                    }
                }
                Ok(ItemOutcome {
                    trash_destination: None,
                    removal,
                    metadata_warning,
                })
            }
            ActionType::RemoveChildren => {
                let path = item.path.as_ref().ok_or("missing path")?;
                require_reviewed_root(path, expected).map_err(|e| e.to_string())?;
                let removal = self
                    .remove_children_reviewed(path, expected, tree)
                    .map_err(|e| e.to_string())?;
                Ok(ItemOutcome {
                    trash_destination: None,
                    removal,
                    metadata_warning: None,
                })
            }
            ActionType::MoveToTrash => {
                let path = item.path.as_ref().ok_or("missing path")?;
                let dest = self
                    .move_to_trash(path, expected)
                    .map_err(|e| e.to_string())?;
                Ok(ItemOutcome {
                    trash_destination: Some(dest),
                    removal: RemovalOutcome::default(),
                    metadata_warning: None,
                })
            }
            ActionType::Command => {
                // Smart Clean runs no external commands on Linux. Package-manager work goes
                // through the Packages module and its own review; a command item reaching the
                // cleaner is refused rather than executed.
                Err("Smart Clean does not run manager commands; use the Packages module".into())
            }
            ActionType::ManualCacheFallback => {
                if !allow_manual_fallback {
                    return Err("manual recursive fallback requires explicit confirmation".into());
                }
                let path = item.path.as_ref().ok_or("missing path")?;
                let manager = item
                    .action
                    .fallback_manager
                    .as_ref()
                    .ok_or("missing manager")?;
                if !manual_cache_allowed(manager, path) {
                    return Err("manual cache fallback path rejected by strict allowlist".into());
                }
                require_reviewed_root(path, expected).map_err(|e| e.to_string())?;
                let removal = self
                    .remove_manual_children(path, expected, tree)
                    .map_err(|e| e.to_string())?;
                Ok(ItemOutcome {
                    trash_destination: None,
                    removal,
                    metadata_warning: None,
                })
            }
        }
    }

    fn remove_path(
        &self,
        raw: &Path,
        expected: Option<&str>,
        tree: Option<&ReviewedTree>,
    ) -> io::Result<RemovalOutcome> {
        let authorize = || -> Result<(), PathSafetyError> {
            let validated = self.safety.validate_deletion_path(raw)?;
            if self.safety.allowed_roots.contains(&validated) {
                return Err(PathSafetyError::ProtectedPath(validated));
            }
            self.config.require_unprotected(&validated)?;
            Ok(())
        };
        authorize().map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
        // A policy rule can protect only a nested descendant of a directory target, so the whole
        // tree is checked before the recursive removal starts. A file target has no descendants
        // and the check returns without walking it.
        self.require_no_protected_descendant(raw)?;
        remove_reviewed_path(raw, expected, tree, authorize)
    }

    fn require_no_protected_descendant(&self, root: &Path) -> io::Result<()> {
        self.config
            .require_no_protected_descendant(root)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))
    }

    pub fn remove_children(&self, raw: &Path) -> io::Result<()> {
        self.remove_children_reviewed(raw, None, None).map(|_| ())
    }

    /// [`Self::remove_children`] bound to the identity the review recorded for the root and to
    /// the entries it recorded below it.
    pub fn remove_children_reviewed(
        &self,
        raw: &Path,
        expected: Option<&str>,
        tree: Option<&ReviewedTree>,
    ) -> io::Result<RemovalOutcome> {
        let root = self
            .safety
            .validate_deletion_path(raw)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
        // Emptying the Trash wholesale would also delete items moved there after the review.
        // The Trash is emptied only through one reviewed item per entry.
        if crate::trash::is_trash_files_dir(&root)
            || crate::trash::home_trash_root().is_some_and(|trash| root.starts_with(trash))
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the Trash is emptied only through reviewed per-item deletions",
            ));
        }
        self.require_owned_directory(&root, "cleanup root", true)?;
        self.config
            .require_unprotected(&root)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;

        if !root.exists() {
            return Ok(RemovalOutcome::default());
        }

        self.remove_children_from_root(&self.safety, &root, expected, tree)
    }

    fn remove_manual_children(
        &self,
        raw: &Path,
        expected: Option<&str>,
        tree: Option<&ReviewedTree>,
    ) -> io::Result<RemovalOutcome> {
        let custom_safety = PathSafety::new(vec![raw.to_path_buf()]);
        let root = custom_safety
            .validate_deletion_path(raw)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
        self.require_owned_directory(&root, "cache root", false)?;
        self.config
            .require_unprotected(&root)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;

        self.remove_children_from_root(&custom_safety, &root, expected, tree)
    }

    fn remove_children_from_root(
        &self,
        safety: &PathSafety,
        root: &Path,
        expected: Option<&str>,
        tree: Option<&ReviewedTree>,
    ) -> io::Result<RemovalOutcome> {
        // Fail before the first removal when a live rule protects any descendant. Per-child
        // checks alone miss a glob that matches only a nested path, and deleting the direct child
        // would then remove the protected data inside it.
        self.require_no_protected_descendant(root)?;
        // The root is opened once and bound to its reviewed identity; the whole-tree check (a
        // mount, bind mount or foreign entry anywhere below refuses it whole), the listing and
        // every removal then go through that descriptor, never through the path again.
        let (failures, removal) =
            crate::fs_ops::remove_children_reviewed(root, expected, tree, |child| {
                safety
                    .validate_deletion_path(child)
                    .map(|_| ())
                    .map_err(|e| e.to_string())?;
                self.config
                    .require_unprotected(child)
                    .map_err(|e| e.to_string())
            })?;
        if failures.is_empty() {
            Ok(removal)
        } else {
            Err(io::Error::other(format!(
                "{} cache item(s) could not be removed: {}",
                failures.len(),
                failures.join("; ")
            )))
        }
    }

    fn move_to_trash(&self, raw: &Path, expected: Option<&str>) -> io::Result<PathBuf> {
        require_utf8_trash_target(raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let authorize = || -> Result<(), PathSafetyError> {
            let path = PathSafety::validate_trash_candidate(raw)?;
            if std::fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                return Err(PathSafetyError::SymlinkedAncestor(path));
            }
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|_| PathSafetyError::TargetUnavailable(path.clone()))?;
            let uid = unsafe { libc::getuid() };
            if meta.uid() != uid {
                return Err(PathSafetyError::NotOwnedByCurrentUser(path));
            }
            self.config.require_unprotected(&path)?;
            Ok(())
        };

        authorize().map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
        self.require_no_protected_descendant(raw)?;

        let trashed = crate::trash::move_reviewed_to_trash(raw, expected, authorize)?;
        Ok(trashed.files_path)
    }

    /// Move one reviewed path to the Trash and record it.
    ///
    /// This is the core Trash boundary for a native path, so it refuses a path the audit record
    /// cannot carry exactly before it authorizes anything or moves anything: a non-UTF-8 name would
    /// be stored lossily and could not be restored to its own name.
    pub fn move_reviewed_item_to_trash<V>(
        &self,
        raw: &Path,
        validate: V,
        estimated_bytes: Option<u64>,
    ) -> Result<PathBuf, String>
    where
        V: Fn(&Path) -> Result<PathBuf, PathSafetyError>,
    {
        self.move_bound_item_to_trash(raw, None, validate, estimated_bytes)
    }

    /// [`Self::move_reviewed_item_to_trash`] bound to the identity the review recorded: the move
    /// is refused unless `raw` still reaches that object.
    pub fn move_bound_item_to_trash<V>(
        &self,
        raw: &Path,
        expected: Option<&str>,
        validate: V,
        estimated_bytes: Option<u64>,
    ) -> Result<PathBuf, String>
    where
        V: Fn(&Path) -> Result<PathBuf, PathSafetyError>,
    {
        require_utf8_trash_target(raw)?;
        require_normal_user()?;
        self.logger.ensure_audit_safe().map_err(|e| e.to_string())?;

        let authorize = || -> Result<(), PathSafetyError> {
            let path = validate(raw)?;
            if std::fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                return Err(PathSafetyError::SymlinkedAncestor(path));
            }
            self.config.require_unprotected(&path)?;
            Ok(())
        };

        authorize().map_err(|e| e.to_string())?;
        self.config
            .require_no_protected_descendant(raw)
            .map_err(|e| e.to_string())?;
        let estimate = estimated_bytes.unwrap_or_else(|| size_of(raw, None));
        let destination = crate::trash::move_reviewed_to_trash(raw, expected, authorize)
            .map_err(|e| e.to_string())?
            .files_path;

        let item = CleanupItem::new(
            CleanupCategory::Trash,
            raw.file_name().unwrap_or_default().to_string_lossy(),
            Some(raw.to_path_buf()),
            estimate,
            RiskLevel::Aggressive,
            "Explicitly reviewed Trash target",
            CleanupAction::move_to_trash(),
        );

        let operation_id = Uuid::new_v4().to_string();
        if let Err(error) = self.logger.log_item(
            &item,
            "success",
            None,
            &operation_id,
            Some(&destination),
            estimate,
            0,
            Some("moved_to_trash_not_reclaimed"),
        ) {
            // The move happened: not a failure, but without its record it is missing from
            // History and cannot be restored from TuxMaid. Say so.
            self.warnings
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(format!(
                    "{}: moved to the Trash, but its History record could not be written ({error}); restore it from the file manager if needed",
                    raw.display()
                ));
        }

        Ok(destination)
    }

    pub fn move_analyzer_item_to_trash(
        &self,
        raw: &Path,
        estimated_bytes: Option<u64>,
    ) -> Result<PathBuf, String> {
        self.move_reviewed_item_to_trash(
            raw,
            |p| PathSafety::validate_analyzer_candidate(p),
            estimated_bytes,
        )
    }

    fn require_owned_directory(
        &self,
        path: &Path,
        label: &str,
        allow_missing: bool,
    ) -> io::Result<()> {
        let meta = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) => {
                if allow_missing && e.kind() == io::ErrorKind::NotFound {
                    return Ok(());
                }
                return Err(e);
            }
        };

        let uid = unsafe { libc::getuid() };
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{label} must be a user-owned directory: {}", path.display()),
            ));
        }

        Ok(())
    }
}

/// Refuse one batch that both moves items to the Trash and deletes items in the Trash.
///
/// Running them together would destroy, seconds later, an item the review presented as
/// recoverable, together with anything else moved to the Trash before. Emptying the Trash must be
/// reviewed and run on its own.
pub fn reject_trash_emptying_with_trash_moves(items: &[CleanupItem]) -> Result<(), String> {
    let moves_to_trash = items
        .iter()
        .any(|item| item.action.kind == ActionType::MoveToTrash);
    let deletes_from_trash = items.iter().any(|item| {
        item.category == CleanupCategory::Trash && item.action.kind != ActionType::MoveToTrash
    });
    if moves_to_trash && deletes_from_trash {
        return Err(
            "Emptying the Trash must be reviewed on its own; it cannot run in the same operation that moves items to the Trash"
                .into(),
        );
    }
    Ok(())
}

pub fn require_normal_user() -> Result<(), String> {
    let euid = unsafe { libc::geteuid() };
    let uid = unsafe { libc::getuid() };
    if euid == 0 || uid == 0 {
        Err("TuxMaid must run as your normal user, never with sudo/root".into())
    } else {
        Ok(())
    }
}

/// Refuse to empty a directory that is not the one its review recorded. Only the root is bound:
/// its contents are what the review offered to remove, and each child is removed through the
/// descriptor-anchored walk.
fn require_reviewed_root(root: &Path, expected: Option<&str>) -> io::Result<()> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let found = crate::fs_ops::reviewed_identity_of(root)?;
    if found == crate::fs_ops::ABSENT_IDENTITY && expected == crate::fs_ops::ABSENT_IDENTITY {
        return Ok(());
    }
    if found != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} is no longer the folder that was reviewed; nothing was changed",
                root.display()
            ),
        ));
    }
    Ok(())
}
