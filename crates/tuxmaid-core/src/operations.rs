use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::browser_storage::BrowserStorageInspector;
use crate::cancellation::CancellationToken;
use crate::cleaner::{reject_trash_emptying_with_trash_moves, require_normal_user, Cleaner};
use crate::developer::{DeveloperSection, DeveloperStorageCenter};
use crate::duplicates::{verify_duplicate_selection, DuplicateCheck, DuplicateGroup};
use crate::memory::{MemoryService, ProcessInfo};
use crate::models::{
    ActionType, CleanupAction, CleanupCategory, CleanupItem, OperationResult, RiskLevel,
};
use crate::purge::{ProjectArtifact, ProjectPurgeManager};
use crate::review::{
    analyzer_trash_plan, cleanup_plan, developer_plan, downloads_trash_plan, duplicate_trash_plan,
    large_files_trash_plan, process_plan, purge_plan, ReviewPlan, TrashPlanEntry,
    AUTHORIZATION_MANAGER,
};
use crate::safety::PathSafety;
use crate::scanner::revalidate_cleanup_items;
use crate::system::size_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashSource {
    Analyzer,
    Duplicate,
    LargeFile,
    Download,
}

impl TrashSource {
    fn validate(self, path: &std::path::Path) -> Result<PathBuf, String> {
        let validation = match self {
            Self::Analyzer => PathSafety::validate_analyzer_candidate(path),
            Self::Duplicate | Self::LargeFile => PathSafety::validate_user_file_candidate(path),
            Self::Download => PathSafety::validate_download_candidate(path),
        };
        validation.map_err(|error| error.to_string())
    }
}

#[derive(Debug, Clone)]
enum OperationKind {
    Cleanup(Vec<CleanupItem>),
    Purge(Vec<ProjectArtifact>),
    Developer(DeveloperSection),
    Trash {
        source: TrashSource,
        paths: Vec<PathBuf>,
        duplicate_groups: Vec<DuplicateGroup>,
    },
    Process {
        process: ProcessInfo,
        force: bool,
    },
    Restore {
        trash_path: PathBuf,
        original_path: PathBuf,
    },
    Startup {
        change: crate::startup::StartupChange,
        target: crate::startup::StartupTarget,
        user_dir: PathBuf,
    },
    Service {
        scope: tuxmaid_linux::systemd::Scope,
        unit: String,
        action: tuxmaid_linux::systemd::UnitAction,
        reviewed: tuxmaid_linux::systemd::UnitDetails,
    },
    BrowserCaches {
        items: Vec<CleanupItem>,
    },
    SmartSelftest {
        object_path: String,
        interface: tuxmaid_linux::udisks::SmartInterface,
        model: String,
    },
    Hosts {
        expected_sha256: String,
        contents: String,
    },
    PackageCacheClean(crate::packages::CacheCleanPreview),
    PackageRemove(crate::packages::RemovalPreview),
    JournalVacuum {
        max_bytes: u64,
    },
    DockerBuildCache,
    RepositoryToggle {
        manager: tuxmaid_linux::repos::RepoManager,
        id: String,
        enabled: bool,
    },
    SnapshotCreate {
        config: String,
        description: String,
    },
    SnapshotDelete {
        config: String,
        snapshot: crate::snapshots::Snapshot,
    },
}

#[derive(Debug, Clone)]
pub struct StagedOperation {
    plan: ReviewPlan,
    token: String,
    kind: OperationKind,
    /// The identity of every file-system target when it was reviewed. Execution acts on a target
    /// only while its path still reaches that object.
    identities: ReviewedIdentities,
}

/// Reviewed identities by target path, recorded when an operation is staged, and for every folder
/// a permanent removal will walk, the entries it held then.
#[derive(Debug, Clone, Default)]
struct ReviewedIdentities(
    std::collections::HashMap<PathBuf, String>,
    std::collections::HashMap<PathBuf, std::sync::Arc<crate::fs_ops::ReviewedTree>>,
);

/// The targets of `kind` that are removed permanently rather than moved to the Trash.
/// The error of a staging the user cancelled while it was being prepared.
pub const REVIEW_PREPARATION_CANCELLED: &str = "The review preparation was cancelled.";

fn permanent_targets(kind: &OperationKind) -> Vec<PathBuf> {
    match kind {
        OperationKind::Cleanup(items) => items
            .iter()
            .filter(|item| item.action.kind != ActionType::MoveToTrash)
            .filter_map(|item| item.path.clone())
            .collect(),
        OperationKind::BrowserCaches { items } => {
            items.iter().filter_map(|item| item.path.clone()).collect()
        }
        OperationKind::Developer(section) if section.action_type != "trash" => {
            section.path.iter().map(PathBuf::from).collect()
        }
        _ => Vec::new(),
    }
}

impl ReviewedIdentities {
    /// Measure every target of `kind`. A target that cannot be measured (other than one that does
    /// not exist) cannot be reviewed.
    fn measure(kind: &OperationKind) -> Result<Self, String> {
        let targets: Vec<PathBuf> = match kind {
            OperationKind::Cleanup(items) | OperationKind::BrowserCaches { items } => {
                items.iter().filter_map(|item| item.path.clone()).collect()
            }
            OperationKind::Purge(artifacts) => artifacts
                .iter()
                .map(|artifact| PathBuf::from(&artifact.path))
                .collect(),
            OperationKind::Developer(section) => section.path.iter().map(PathBuf::from).collect(),
            OperationKind::Trash { paths, .. } => paths.clone(),
            OperationKind::Process { .. }
            | OperationKind::Restore { .. }
            | OperationKind::Startup { .. }
            | OperationKind::Service { .. }
            | OperationKind::SmartSelftest { .. }
            | OperationKind::Hosts { .. }
            | OperationKind::PackageCacheClean(_)
            | OperationKind::PackageRemove(_)
            | OperationKind::JournalVacuum { .. }
            | OperationKind::DockerBuildCache
            | OperationKind::RepositoryToggle { .. }
            | OperationKind::SnapshotCreate { .. }
            | OperationKind::SnapshotDelete { .. } => Vec::new(),
        };
        let mut identities = std::collections::HashMap::with_capacity(targets.len());
        for target in targets {
            let identity = crate::fs_ops::reviewed_identity_of(&target)
                .map_err(|error| format!("{} cannot be reviewed: {error}", target.display()))?;
            identities.insert(target, identity);
        }
        Ok(Self(identities, std::collections::HashMap::new()))
    }

    /// S6: record every entry below each folder that a permanent removal will walk. The folder is
    /// later removed entry by entry, and only the entries recorded here, so nothing added or
    /// replaced after the review is removed with it.
    fn record_trees(
        &mut self,
        kind: &OperationKind,
        cancel: Option<&CancellationToken>,
    ) -> Result<(), String> {
        for target in permanent_targets(kind) {
            let is_folder = std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir());
            if !is_folder || self.1.contains_key(&target) {
                continue;
            }
            let tree = crate::fs_ops::ReviewedTree::measure_cancellable(&target, cancel).map_err(
                |error| {
                    if error.kind() == std::io::ErrorKind::Interrupted {
                        REVIEW_PREPARATION_CANCELLED.to_string()
                    } else {
                        format!("{} cannot be reviewed: {error}", target.display())
                    }
                },
            )?;
            self.1.insert(target, std::sync::Arc::new(tree));
        }
        Ok(())
    }

    /// The entries recorded below the folder `path` when it was reviewed.
    fn tree_of(
        &self,
        path: &std::path::Path,
    ) -> Option<std::sync::Arc<crate::fs_ops::ReviewedTree>> {
        self.1.get(path).cloned()
    }

    /// Refuse a permanent deletion whose target is on a filesystem that reports neither an inode
    /// generation nor a birth time (ramfs, some network and FUSE filesystems). There a file
    /// replaced after the review could reuse the inode number and be indistinguishable from the
    /// reviewed one. Moves to the Trash stay possible: they are recoverable.
    fn require_strong_for_permanent(&self, kind: &OperationKind) -> Result<(), String> {
        for path in permanent_targets(kind) {
            if let Some(identity) = self.0.get(&path) {
                if identity != crate::fs_ops::ABSENT_IDENTITY
                    && !crate::fs_ops::identity_is_strong(identity)
                {
                    return Err(format!(
                        "{} is on a filesystem that cannot tell a replaced file from the reviewed one; permanent deletion is refused there (moving to the Trash is still possible)",
                        path.display()
                    ));
                }
            }
        }
        Ok(())
    }

    /// The identity recorded for `path`. A target the review did not measure is refused.
    fn of(&self, path: &std::path::Path) -> Result<&str, String> {
        self.0.get(path).map(String::as_str).ok_or_else(|| {
            format!(
                "{} was not part of the review; nothing was changed",
                path.display()
            )
        })
    }
}

impl StagedOperation {
    pub fn plan(&self) -> &ReviewPlan {
        &self.plan
    }

    pub fn scope(&self) -> &str {
        &self.plan.scope
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedEntryRecord {
    pub path: PathBuf,
    pub bytes: u64,
    pub moved_to_trash: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationReport {
    pub scope: String,
    pub title: String,
    pub processed_bytes: u64,
    pub trashed_bytes: u64,
    pub reclaimed_bytes: u64,
    pub observed_free_bytes_delta: Option<i64>,
    pub failed: usize,
    pub skipped: usize,
    /// Items completed only in part: everything reviewed was removed, but entries added or
    /// replaced after the review were kept.
    #[serde(default)]
    pub partial: usize,
    /// Entries kept because the review did not cover them.
    #[serde(default)]
    pub kept_unreviewed: usize,
    pub details: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_entries: Vec<RemovedEntryRecord>,
}

impl OperationReport {
    pub fn succeeded(&self) -> bool {
        self.failed == 0
    }
}

#[derive(Default)]
pub struct OperationService {
    cleaner: Cleaner,
    /// Stops a staging that walks large folders (recording a reviewed tree, measuring browser
    /// caches) when the user cancels it. A cancelled staging issues no token and returns an error.
    cancel: Option<CancellationToken>,
}

impl OperationService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Staging through this service stops when `cancel` is cancelled.
    pub fn with_cancellation(mut self, cancel: CancellationToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn with_cleaner(cleaner: Cleaner) -> Self {
        Self {
            cleaner,
            cancel: None,
        }
    }

    pub fn audit_history(&self, limit: usize) -> Vec<crate::reporting::OperationRecord> {
        self.cleaner.logger.read_history(limit)
    }

    pub fn stage_clean(&self, items: Vec<CleanupItem>) -> Result<StagedOperation, String> {
        if items.is_empty() {
            return Err("No cleanup items were selected".into());
        }
        reject_trash_emptying_with_trash_moves(&items)?;
        let items = expand_trash_emptying(items)?;
        for item in &items {
            if item.action.kind == ActionType::MoveToTrash {
                let path = item
                    .path
                    .as_ref()
                    .ok_or_else(|| "Trash item has no path".to_string())?;
                require_utf8_trash_targets(std::slice::from_ref(path))?;
            }
        }
        for (item, verdict) in items.iter().zip(revalidate_cleanup_items(&items)) {
            verdict.map_err(|error| format!("{}: {error}", item.label))?;
        }
        self.stage(
            cleanup_plan("Smart Clean", &items),
            OperationKind::Cleanup(items),
        )
    }

    pub fn stage_purge(&self, artifacts: Vec<ProjectArtifact>) -> Result<StagedOperation, String> {
        if artifacts.is_empty() {
            return Err("No project artifacts were selected".into());
        }
        for artifact in &artifacts {
            ProjectPurgeManager::validate_project_artifact(std::path::Path::new(&artifact.path))
                .map_err(|error| error.to_string())?;
        }
        self.stage(purge_plan(&artifacts), OperationKind::Purge(artifacts))
    }

    pub fn stage_developer_clean(
        &self,
        section: DeveloperSection,
    ) -> Result<StagedOperation, String> {
        if !section.cleanable {
            return Err("This developer section is not directly cleanable".into());
        }
        DeveloperStorageCenter::validate_developer_path(std::path::Path::new(
            section.path.as_deref().unwrap_or_default(),
        ))
        .map_err(|error| error.to_string())?;
        self.stage(developer_plan(&section), OperationKind::Developer(section))
    }

    pub fn stage_trash(
        &self,
        source: TrashSource,
        paths: Vec<PathBuf>,
    ) -> Result<StagedOperation, String> {
        if paths.is_empty() {
            return Err("No files were selected".into());
        }
        require_utf8_trash_targets(&paths)?;
        let mut total = 0u64;
        let mut entries = Vec::with_capacity(paths.len());
        for path in &paths {
            source.validate(path)?;
            let bytes = size_of(path, None);
            total = total.saturating_add(bytes);
            entries.push(TrashPlanEntry {
                path: path.clone(),
                bytes,
            });
        }
        let plan = match source {
            TrashSource::Analyzer => analyzer_trash_plan(&entries, total),
            TrashSource::Duplicate => duplicate_trash_plan(&entries, total),
            TrashSource::LargeFile => large_files_trash_plan(&entries, total),
            TrashSource::Download => downloads_trash_plan(&entries, total),
        };
        self.stage(
            plan,
            OperationKind::Trash {
                source,
                paths,
                duplicate_groups: Vec::new(),
            },
        )
    }

    pub fn stage_duplicate_trash(
        &self,
        groups: &[DuplicateGroup],
        selected: Vec<PathBuf>,
    ) -> Result<StagedOperation, String> {
        if selected.is_empty() {
            return Err("No duplicate files were selected".into());
        }
        require_utf8_trash_targets(&selected)?;
        // Staging runs on the interface thread, so it proves the selection with metadata only;
        // execution re-reads every touched file before anything moves.
        verify_duplicate_selection(groups, &selected, DuplicateCheck::Metadata)?;
        let mut total = 0u64;
        let mut entries = Vec::with_capacity(selected.len());
        for path in &selected {
            TrashSource::Duplicate.validate(path)?;
            let path_string = path.to_string_lossy();
            let bytes = groups
                .iter()
                .find(|group| group.files.iter().any(|file| file == &path_string))
                .map(|group| group.size)
                .unwrap_or_default();
            total = total.saturating_add(bytes);
            entries.push(TrashPlanEntry {
                path: path.clone(),
                bytes,
            });
        }
        self.stage(
            duplicate_trash_plan(&entries, total),
            OperationKind::Trash {
                source: TrashSource::Duplicate,
                paths: selected,
                duplicate_groups: groups.to_vec(),
            },
        )
    }

    pub fn stage_process(
        &self,
        process: ProcessInfo,
        force: bool,
    ) -> Result<StagedOperation, String> {
        if process.is_protected {
            return Err("Protected processes cannot be terminated".into());
        }
        self.stage(
            process_plan(&process, force),
            OperationKind::Process { process, force },
        )
    }

    /// Review one autostart change. The exact file content to write is part of the staged
    /// operation, so execution can prove nothing changed since the review.
    pub fn stage_startup(
        &self,
        change: crate::startup::StartupChange,
    ) -> Result<StagedOperation, String> {
        let user_dir = tuxmaid_linux::autostart::user_dir()
            .ok_or_else(|| "XDG config home unavailable".to_string())?;
        let entries = tuxmaid_linux::autostart::read_entries();
        let target = crate::startup::plan_target(&change, &entries, &user_dir)?;
        let name = match &change {
            crate::startup::StartupChange::Add { name, .. } => name.clone(),
            crate::startup::StartupChange::Disable { id }
            | crate::startup::StartupChange::Enable { id }
            | crate::startup::StartupChange::Remove { id } => entries
                .iter()
                .find(|e| &e.id == id)
                .and_then(|e| e.entry.name.clone())
                .unwrap_or_else(|| id.clone()),
        };
        // The review shows the command the entry runs at login: the one being written, or for a
        // removal the one being removed.
        let exec = match &change {
            crate::startup::StartupChange::Add { exec, .. } => Some(exec.clone()),
            crate::startup::StartupChange::Disable { id }
            | crate::startup::StartupChange::Enable { id }
            | crate::startup::StartupChange::Remove { id } => entries
                .iter()
                .find(|e| &e.id == id)
                .and_then(|e| e.entry.exec.clone()),
        };
        let plan = crate::review::startup_plan(&change, &target.path, &name, exec.as_deref());
        self.stage(
            plan,
            OperationKind::Startup {
                change,
                target,
                user_dir,
            },
        )
    }

    /// Review one systemd verb on one unit. Essential units are refused before a plan exists;
    /// disruptive ones need the opt-in that names the consequence.
    pub fn stage_service(
        &self,
        scope: tuxmaid_linux::systemd::Scope,
        unit: &str,
        action: tuxmaid_linux::systemd::UnitAction,
    ) -> Result<StagedOperation, String> {
        // Refuse an obviously protected name before asking systemd anything.
        crate::services::action_allowed(scope, unit, action)?;
        let details = tuxmaid_linux::systemd::unit_details(scope, unit)?;
        // The review and the action are about the unit systemd resolves the name to.
        let protection = crate::services::review_action(scope, unit, action, &details)?;
        let plan = crate::review::service_plan(scope, unit, action, protection, &details);
        self.stage(
            plan,
            OperationKind::Service {
                scope,
                unit: details.id.clone(),
                action,
                reviewed: details,
            },
        )
    }

    /// Review a History restore. Moving an item out of the Trash changes the user's folders too,
    /// so it goes through the same single-use review as every other operation.
    pub fn stage_restore(
        &self,
        trash_path: PathBuf,
        original_path: PathBuf,
    ) -> Result<StagedOperation, String> {
        PathSafety::validate_restore_source(&trash_path).map_err(|error| error.to_string())?;
        PathSafety::validate_restore_destination(&original_path)
            .map_err(|error| error.to_string())?;
        if std::fs::symlink_metadata(&original_path).is_ok() {
            return Err(format!(
                "Original path already exists: {}",
                original_path.display()
            ));
        }
        self.stage(
            crate::review::restore_plan(&trash_path, &original_path),
            OperationKind::Restore {
                trash_path,
                original_path,
            },
        )
    }

    pub fn stage_browser_caches(&self, paths: Vec<PathBuf>) -> Result<StagedOperation, String> {
        if paths.is_empty() {
            return Err("No browser caches were selected".into());
        }
        let verified_paths = BrowserStorageInspector::validate_cache_paths(&paths)
            .map_err(|error| error.to_string())?;
        let mut items = Vec::with_capacity(verified_paths.len());
        for path in verified_paths {
            let bytes = size_of(&path, self.cancel.as_ref());
            let mut item = CleanupItem::new(
                CleanupCategory::BrowserCaches,
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                Some(path.clone()),
                bytes,
                RiskLevel::Safe,
                "Disposable browser cache; site data is excluded",
                CleanupAction::remove_children(),
            );
            if let Some(browser_app) =
                BrowserStorageInspector::browser_process_for_cache_path(&path)
            {
                item = item.with_app_closed(browser_app);
            }
            items.push(item);
        }
        let mut plan = cleanup_plan("Browser Cache Cleanup", &items);
        plan.scope = "browser".into();
        plan.impact =
            "Only disposable browser caches are removed. Cookies, sessions and site data stay untouched."
                .into();
        self.stage(plan, OperationKind::BrowserCaches { items })
    }

    /// Review replacing `/etc/hosts` with `contents`: the exact lines that change, computed from
    /// the file as it is now.
    pub fn stage_hosts_change(&self, contents: String) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        let current = std::fs::read_to_string(crate::hosts::HOSTS_PATH)
            .map_err(|e| format!("cannot read {}: {e}", crate::hosts::HOSTS_PATH))?;
        crate::hosts::validate_replacement(&current, &contents)?;
        let changes = crate::hosts::diff(
            &crate::hosts::HostsFile::parse(&current),
            &crate::hosts::HostsFile::parse(&contents),
        );
        if changes.is_empty() {
            return Err("there is no change to review".into());
        }
        let plan = crate::review::hosts_plan(&changes);
        self.stage(
            plan,
            OperationKind::Hosts {
                expected_sha256: crate::atomic::sha256_hex(current.as_bytes()),
                contents,
            },
        )
    }

    /// Review creating a Snapper snapshot in `config` (of `subvolume`).
    pub fn stage_snapshot_create(
        &self,
        config: &str,
        subvolume: &str,
        description: &str,
    ) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        if !crate::snapshots::valid_description(description) {
            return Err(
                "the description must be one printable line of at most 200 characters".into(),
            );
        }
        let plan = crate::review::snapshot_create_plan(config, subvolume, description);
        self.stage(
            plan,
            OperationKind::SnapshotCreate {
                config: config.to_string(),
                description: description.to_string(),
            },
        )
    }

    /// Review deleting one snapshot read from Snapper. Protected snapshots are refused here and
    /// again by the helper.
    pub fn stage_snapshot_delete(
        &self,
        config: &str,
        snapshot: crate::snapshots::Snapshot,
    ) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        if let Some(reason) = snapshot.protected_reason() {
            return Err(format!(
                "snapshot {} is {reason} and is never deleted by TuxMaid",
                snapshot.number
            ));
        }
        let plan = crate::review::snapshot_delete_plan(config, &snapshot);
        self.stage(
            plan,
            OperationKind::SnapshotDelete {
                config: config.to_string(),
                snapshot,
            },
        )
    }

    /// Review removing Docker's unused build cache.
    pub fn stage_docker_build_cache(&self) -> Result<StagedOperation, String> {
        let reclaimable = tuxmaid_linux::managed_storage::docker_disk_usage()?
            .into_iter()
            .find(|usage| usage.kind == "Build Cache")
            .map(|usage| usage.reclaimable_bytes)
            .unwrap_or(0);
        if reclaimable == 0 {
            return Err("Docker reports no reclaimable build cache".into());
        }
        let plan = crate::review::docker_build_cache_plan(reclaimable);
        self.stage(plan, OperationKind::DockerBuildCache)
    }

    /// Review enabling or disabling one DNF or Zypper repository. Enabling a repository whose
    /// signature checking is off is refused.
    pub fn stage_repository_toggle(
        &self,
        repo: &tuxmaid_linux::repos::Repository,
        enabled: bool,
    ) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        tuxmaid_linux::repos::set_enabled_command(repo.manager, &repo.id, enabled)?;
        if repo.enabled == enabled {
            return Err("the repository is already in that state".into());
        }
        if enabled
            && matches!(
                repo.signature,
                tuxmaid_linux::repos::SignatureCheck::Disabled(_)
            )
        {
            return Err(
                "signature checking is off for this repository; TuxMaid never enables such a repository"
                    .into(),
            );
        }
        let plan = crate::review::repository_toggle_plan(repo, enabled);
        self.stage(
            plan,
            OperationKind::RepositoryToggle {
                manager: repo.manager,
                id: repo.id.clone(),
                enabled,
            },
        )
    }

    /// Review shrinking the systemd journal to `max_bytes` (journald's own vacuum).
    pub fn stage_journal_vacuum(&self, max_bytes: u64) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        if max_bytes < crate::review::MIN_JOURNAL_BYTES {
            return Err("TuxMaid keeps at least 64 MiB of journal".into());
        }
        let current = tuxmaid_linux::managed_storage::journal_disk_usage()?;
        if current <= max_bytes {
            return Err("the journal is already within that size".into());
        }
        let plan = crate::review::journal_vacuum_plan(current, max_bytes);
        self.stage(plan, OperationKind::JournalVacuum { max_bytes })
    }

    /// Review uninstalling exactly `names` with the native manager (never cascading).
    pub fn stage_package_removal(
        &self,
        manager: tuxmaid_linux::packages::Manager,
        names: &[String],
    ) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        let preview = crate::packages::removal_preview(manager, names)?;
        let plan = crate::review::package_removal_plan(&preview);
        self.stage(plan, OperationKind::PackageRemove(preview))
    }

    /// Review cleaning a package manager's download cache with its own command.
    pub fn stage_package_cache_clean(
        &self,
        manager: crate::packages::CacheManager,
    ) -> Result<StagedOperation, String> {
        crate::privileged::helper_status()?;
        let preview = crate::packages::cache_clean_preview(manager)?;
        if preview.remove.is_empty() && preview.unused_sync_dbs.is_empty() {
            return Err(
                "the download cache holds only installed versions; nothing to clean".into(),
            );
        }
        let plan = crate::review::package_cache_plan(&preview);
        self.stage(plan, OperationKind::PackageCacheClean(preview))
    }

    /// Review starting the short SMART self-test of one drive UDisks2 lists now.
    pub fn stage_smart_selftest(&self, object_path: &str) -> Result<StagedOperation, String> {
        let (interface, model) = smart_drive(object_path)?;
        let state = tuxmaid_linux::udisks::selftest_state(object_path, interface)?;
        if state.running() {
            return Err(format!("{model} is already running a self-test"));
        }
        let plan = crate::review::smart_selftest_plan(&model, object_path);
        self.stage(
            plan,
            OperationKind::SmartSelftest {
                object_path: object_path.to_string(),
                interface,
                model,
            },
        )
    }

    fn stage(&self, mut plan: ReviewPlan, kind: OperationKind) -> Result<StagedOperation, String> {
        require_normal_user()?;
        if plan.items.is_empty() {
            return Err("The reviewed operation has no items".into());
        }
        let mut identities = ReviewedIdentities::measure(&kind)?;
        identities.require_strong_for_permanent(&kind)?;
        identities.record_trees(&kind, self.cancel.as_ref())?;
        if self
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.is_cancelled())
        {
            return Err(REVIEW_PREPARATION_CANCELLED.into());
        }
        // The identities are part of the plan, so they are part of what the token authorizes.
        for item in &mut plan.items {
            item.identity = identities.0.get(&PathBuf::from(&item.target)).cloned();
        }
        let token = AUTHORIZATION_MANAGER.issue_token(&plan.scope, &plan);
        Ok(StagedOperation {
            plan,
            token,
            kind,
            identities,
        })
    }

    pub fn execute(
        &self,
        staged: StagedOperation,
        extra_opt_in: bool,
    ) -> Result<OperationReport, String> {
        require_normal_user()?;
        AUTHORIZATION_MANAGER
            .validate_and_consume(
                &staged.plan.scope,
                &staged.token,
                &staged.plan,
                extra_opt_in,
            )
            .map_err(|error| error.to_string())?;

        let identities = staged.identities.clone();
        let operation_id = uuid::Uuid::new_v4().to_string();
        let clean_already_logs_summary = matches!(
            &staged.kind,
            OperationKind::Cleanup(_)
                | OperationKind::Developer(_)
                | OperationKind::BrowserCaches { .. }
        );
        let mut report = OperationReport {
            scope: staged.plan.scope.clone(),
            title: staged.plan.title.clone(),
            ..OperationReport::default()
        };

        let execution: Result<(), String> = (|| {
            match staged.kind {
                OperationKind::Cleanup(mut items) => {
                    for item in &mut items {
                        if let Some(path) = &item.path {
                            item.reviewed_identity = Some(identities.of(path)?.to_string());
                            item.reviewed_tree = identities.tree_of(path);
                        }
                    }
                    // Every item is checked again against what its scanner would offer now; an
                    // item that no longer qualifies is reported as failed and never executed.
                    reject_trash_emptying_with_trash_moves(&items)?;
                    let verdicts = revalidate_cleanup_items(&items);
                    let mut current = Vec::with_capacity(items.len());
                    let mut refused = Vec::new();
                    for (item, verdict) in items.into_iter().zip(verdicts) {
                        match verdict {
                            Ok(()) => current.push(item),
                            Err(error) => {
                                // A refused item is a failure and is audited like one.
                                self.cleaner
                                    .logger
                                    .ensure_audit_safe()
                                    .map_err(|error| error.to_string())?;
                                self.cleaner
                                    .logger
                                    .log_item(
                                        &item,
                                        "failed",
                                        Some(&error),
                                        &operation_id,
                                        None,
                                        0,
                                        0,
                                        None,
                                    )
                                    .map_err(|error| error.to_string())?;
                                refused.push(format!("{}: {error}", item.label));
                            }
                        }
                    }
                    let nothing_ran = current.is_empty();
                    let result = if nothing_ran {
                        crate::models::OperationResult::default()
                    } else {
                        self.cleaner
                            .execute(&current, true, extra_opt_in, |_, _, _, _| {})?
                    };
                    report = report_from_clean_result(staged.plan.title, result);
                    report.failed += refused.len();
                    report.details.extend(refused);
                    report.scope = "clean".into();
                    if nothing_ran {
                        // The cleaner did not run, so it wrote no summary; write one here.
                        self.log_operation_summary(&report, &operation_id)?;
                    }
                }
                OperationKind::Purge(artifacts) => {
                    for artifact in artifacts {
                        let expected = identities.of(std::path::Path::new(&artifact.path))?;
                        match ProjectPurgeManager::purge_artifact(
                            &artifact,
                            Some(expected),
                            &self.cleaner,
                        ) {
                            Ok(bytes) => {
                                report.processed_bytes =
                                    report.processed_bytes.saturating_add(bytes);
                                report.trashed_bytes = report.trashed_bytes.saturating_add(bytes);
                                report.removed_entries.push(RemovedEntryRecord {
                                    path: PathBuf::from(&artifact.path),
                                    bytes,
                                    moved_to_trash: true,
                                });
                            }
                            Err(error) => {
                                report.failed += 1;
                                report.details.push(format!("{}: {error}", artifact.path));
                            }
                        }
                    }
                }
                OperationKind::Developer(section) => {
                    let path = section
                        .path
                        .as_deref()
                        .ok_or_else(|| "Developer section has no path".to_string())?;
                    let expected = identities.of(std::path::Path::new(path))?;
                    let tree = identities.tree_of(std::path::Path::new(path));
                    let result = DeveloperStorageCenter::clean_section(
                        &section,
                        Some(expected),
                        tree,
                        &self.cleaner,
                    )?;
                    // A partial removal (entries added after the review were kept) is reported
                    // as such, with its reason, never as a plain completion.
                    report.processed_bytes = result.freed;
                    report.reclaimed_bytes = result.freed;
                    report.partial = result.partial;
                    report.kept_unreviewed = result.kept_unreviewed;
                    report.details.extend(result.details);
                }
                OperationKind::Trash {
                    source,
                    paths,
                    duplicate_groups,
                } => {
                    if source == TrashSource::Duplicate {
                        // Re-read every selected copy and a kept copy of each touched group. A
                        // copy edited, replaced or swapped for a link since the scan stops the
                        // whole operation before the first move.
                        verify_duplicate_selection(
                            &duplicate_groups,
                            &paths,
                            DuplicateCheck::Content,
                        )?;
                    }
                    for path in paths {
                        if let Err(error) = source.validate(&path) {
                            report.failed += 1;
                            report.details.push(format!("{}: {error}", path.display()));
                            continue;
                        }
                        let bytes = size_of(&path, None);
                        let expected = identities.of(&path)?;
                        match self.cleaner.move_bound_item_to_trash(
                            &path,
                            Some(expected),
                            |candidate| match source {
                                TrashSource::Analyzer => {
                                    PathSafety::validate_analyzer_candidate(candidate)
                                }
                                TrashSource::Duplicate | TrashSource::LargeFile => {
                                    PathSafety::validate_user_file_candidate(candidate)
                                }
                                TrashSource::Download => {
                                    PathSafety::validate_download_candidate(candidate)
                                }
                            },
                            Some(bytes),
                        ) {
                            Ok(_) => {
                                report.processed_bytes =
                                    report.processed_bytes.saturating_add(bytes);
                                report.trashed_bytes = report.trashed_bytes.saturating_add(bytes);
                                report.removed_entries.push(RemovedEntryRecord {
                                    path,
                                    bytes,
                                    moved_to_trash: true,
                                });
                            }
                            Err(error) => {
                                report.failed += 1;
                                report.details.push(format!("{}: {error}", path.display()));
                            }
                        }
                    }
                }
                OperationKind::Process { process, force } => {
                    MemoryService::default().terminate_process_checked(
                        process.pid,
                        Some(process.start_time),
                        Some(&process.executable),
                        force,
                    )?;
                    report.details.push(format!(
                        "{} signal sent to {} (PID {})",
                        if force { "SIGKILL" } else { "SIGTERM" },
                        process.name,
                        process.pid
                    ));
                }
                OperationKind::Startup {
                    change,
                    target,
                    user_dir,
                } => {
                    let entries = tuxmaid_linux::autostart::read_entries();
                    let current = crate::startup::plan_target(&change, &entries, &user_dir)?;
                    if current != target {
                        return Err(
                            "the autostart entry changed since review; nothing was written".into(),
                        );
                    }
                    if let crate::startup::StartupChange::Remove { .. } = change {
                        let dir = user_dir.clone();
                        let validate = move |path: &std::path::Path| {
                            let lexical = PathSafety::lexical(path)?;
                            if lexical.parent() != Some(dir.as_path())
                                || lexical.extension().is_none_or(|e| e != "desktop")
                            {
                                return Err(crate::safety::PathSafetyError::OutsideCleanupRoots(
                                    lexical,
                                ));
                            }
                            PathSafety::reject_symlink_ancestors(&lexical)?;
                            Ok(lexical)
                        };
                        let destination = self.cleaner.move_reviewed_item_to_trash(
                            &target.path,
                            validate,
                            Some(0),
                        )?;
                        report.removed_entries.push(RemovedEntryRecord {
                            path: target.path.clone(),
                            bytes: 0,
                            moved_to_trash: true,
                        });
                        report
                            .details
                            .push(format!("moved to {}", destination.display()));
                    } else {
                        let detail = crate::startup::apply_target(&change, &target, &user_dir)?;
                        report.details.push(detail);
                    }
                }
                OperationKind::Service {
                    scope,
                    unit,
                    action,
                    reviewed,
                } => {
                    let current = tuxmaid_linux::systemd::unit_details(scope, &unit)?;
                    if current.id != reviewed.id {
                        return Err(format!(
                            "{unit} now resolves to {}; nothing was done",
                            current.id
                        ));
                    }
                    // The unit must still be in the state the user reviewed; a unit that started,
                    // stopped or changed its enablement since then gets a fresh review instead.
                    if current.active_state != reviewed.active_state
                        || current.unit_file_state != reviewed.unit_file_state
                        || current.load_state != reviewed.load_state
                    {
                        return Err(format!(
                            "{unit} changed since review ({} / {} -> {} / {}); nothing was done",
                            reviewed.active_state,
                            reviewed.unit_file_state,
                            current.active_state,
                            current.unit_file_state
                        ));
                    }
                    crate::services::review_action(scope, &unit, action, &current)?;
                    // systemd's reply (a job path, the unit file changes) is not for people; the
                    // state read back below is what the change did.
                    if let Some(note) = tuxmaid_linux::systemd::apply(scope, &unit, action)? {
                        report
                            .details
                            .push(format!("{} {unit}: {note}", action.name()));
                    }
                    // One line names what was done and the state it left the unit in.
                    report
                        .details
                        .push(match tuxmaid_linux::systemd::unit_details(scope, &unit) {
                            Ok(after) => format!(
                                "{} {unit}: now {} / {}",
                                action.name(),
                                after.active_state,
                                after.unit_file_state
                            ),
                            Err(_) => format!("{} {unit}: done", action.name()),
                        });
                }
                OperationKind::Restore {
                    trash_path,
                    original_path,
                } => {
                    let restored =
                        crate::recovery::RecoveryCenter::restore(&trash_path, &original_path)?;
                    report
                        .details
                        .push(format!("Restored: {}", restored.display()));
                }
                OperationKind::SnapshotCreate {
                    config,
                    description,
                } => {
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::SnapshotCreate {
                            config,
                            description,
                        },
                    )?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                }
                OperationKind::SnapshotDelete { config, snapshot } => {
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::SnapshotDelete {
                            config,
                            number: snapshot.number,
                            date: snapshot.date,
                            description: snapshot.description,
                        },
                    )?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                }
                OperationKind::DockerBuildCache => {
                    report
                        .details
                        .push(tuxmaid_linux::managed_storage::docker_prune_build_cache()?);
                }
                OperationKind::RepositoryToggle {
                    manager,
                    id,
                    enabled,
                } => {
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::RepoSetEnabled {
                            manager,
                            id: id.clone(),
                            enabled,
                        },
                    )?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                    if let Some(backup) = response.backup {
                        report.details.push(backup);
                    }
                }
                OperationKind::JournalVacuum { max_bytes } => {
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::JournalVacuum { max_bytes },
                    )?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                }
                OperationKind::PackageRemove(preview) => {
                    let names: Vec<String> =
                        preview.targets.iter().map(|t| t.name.clone()).collect();
                    let current = crate::packages::removal_preview(preview.manager, &names)?;
                    if current.targets != preview.targets {
                        return Err(
                            "the packages changed since they were reviewed; nothing was removed"
                                .into(),
                        );
                    }
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::PackageRemove {
                            manager: preview.manager,
                            targets: preview.targets.clone(),
                        },
                    )?;
                    report.details.push(response.message.clone());
                    if !response.ok {
                        return Err(response.message);
                    }
                }
                OperationKind::PackageCacheClean(preview) => {
                    let current = crate::packages::cache_clean_preview(preview.manager)?;
                    if current.listing_sha256 != preview.listing_sha256 {
                        return Err(
                            "the package cache changed since it was reviewed; nothing was removed"
                                .into(),
                        );
                    }
                    let response = crate::privileged::run_helper(
                        &crate::privileged::Request::PackageCacheClean {
                            manager: preview.manager,
                            expected_sha256: preview.listing_sha256.clone(),
                        },
                    )?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                    // What the manager removed must be what was reviewed; say so if it is not.
                    let reviewed: std::collections::BTreeSet<&str> =
                        preview.remove.iter().map(|(n, _)| n.as_str()).collect();
                    let removed: std::collections::BTreeSet<&str> =
                        response.removed.iter().map(String::as_str).collect();
                    let unexpected: Vec<&&str> = removed.difference(&reviewed).collect();
                    let kept: Vec<&&str> = reviewed.difference(&removed).collect();
                    if !unexpected.is_empty() {
                        report.failed += 1;
                        report.details.push(format!(
                            "removed but not in the review: {}",
                            unexpected
                                .iter()
                                .map(|s| **s)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    if !kept.is_empty() {
                        report.details.push(format!(
                            "reviewed but still present: {}",
                            kept.iter().map(|s| **s).collect::<Vec<_>>().join(", ")
                        ));
                    }
                    report.processed_bytes = preview
                        .remove
                        .iter()
                        .filter(|(n, _)| removed.contains(n.as_str()))
                        .map(|(_, b)| *b)
                        .sum();
                    report.reclaimed_bytes = report.processed_bytes;
                }
                OperationKind::Hosts {
                    expected_sha256,
                    contents,
                } => {
                    let current = std::fs::read(crate::hosts::HOSTS_PATH)
                        .map_err(|e| format!("cannot read {}: {e}", crate::hosts::HOSTS_PATH))?;
                    if crate::atomic::sha256_hex(&current) != expected_sha256 {
                        return Err(format!(
                            "{} changed since it was reviewed; nothing was written",
                            crate::hosts::HOSTS_PATH
                        ));
                    }
                    let response =
                        crate::privileged::run_helper(&crate::privileged::Request::HostsWrite {
                            expected_sha256,
                            contents,
                        })?;
                    if !response.ok {
                        return Err(response.message);
                    }
                    report.details.push(response.message);
                    if let Some(backup) = response.backup {
                        report
                            .details
                            .push(format!("previous version saved as {backup}"));
                    }
                }
                OperationKind::SmartSelftest {
                    object_path,
                    interface,
                    model,
                } => {
                    // The path must still name the same drive through the same interface, and no
                    // test may have started since the review.
                    let (current_interface, current_model) = smart_drive(&object_path)?;
                    if current_interface != interface || current_model != model {
                        return Err(format!(
                            "{object_path} is no longer the reviewed drive; nothing was started"
                        ));
                    }
                    if tuxmaid_linux::udisks::selftest_state(&object_path, interface)?.running() {
                        return Err(format!("{model} is already running a self-test"));
                    }
                    tuxmaid_linux::udisks::start_short_selftest(&object_path, interface)?;
                    let state = tuxmaid_linux::udisks::selftest_state(&object_path, interface)?;
                    report.details.push(format!(
                        "{model}: short self-test started (status {}{})",
                        state.status,
                        state
                            .percent_remaining
                            .map(|p| format!(", {p}% remaining"))
                            .unwrap_or_default()
                    ));
                }
                OperationKind::BrowserCaches { items } => {
                    let requested_paths = items
                        .iter()
                        .map(|item| {
                            item.path
                                .clone()
                                .ok_or_else(|| "Browser cache item has no path".to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let verified_paths =
                        BrowserStorageInspector::validate_cache_paths(&requested_paths)
                            .map_err(|error| error.to_string())?;
                    let mut verified_items = Vec::with_capacity(items.len());
                    for (mut item, verified) in items.into_iter().zip(verified_paths) {
                        let reviewed = item
                            .path
                            .as_deref()
                            .ok_or("Browser cache item has no path")?;
                        item.reviewed_identity = Some(identities.of(reviewed)?.to_string());
                        item.reviewed_tree = identities.tree_of(reviewed);
                        item.path = Some(verified);
                        verified_items.push(item);
                    }
                    let result =
                        self.cleaner
                            .execute(&verified_items, true, false, |_, _, _, _| {})?;
                    report = report_from_clean_result(staged.plan.title, result);
                    report.scope = "browser".into();
                }
            }
            Ok(())
        })();

        report.details.extend(self.cleaner.take_warnings());
        if let Err(error) = execution {
            report.failed += 1;
            report.details.push(error.clone());
            self.log_operation_summary(&report, &operation_id)?;
            return Err(error);
        }

        if !clean_already_logs_summary {
            self.log_operation_summary(&report, &operation_id)?;
        }

        Ok(report)
    }
}

impl OperationService {
    fn log_operation_summary(
        &self,
        report: &OperationReport,
        operation_id: &str,
    ) -> Result<(), String> {
        self.cleaner
            .logger
            .ensure_audit_safe()
            .map_err(|error| error.to_string())?;
        let summary = OperationResult {
            freed: report.reclaimed_bytes,
            failed: report.failed,
            skipped: report.skipped,
            partial: report.partial,
            kept_unreviewed: report.kept_unreviewed,
            details: report.details.clone(),
            scanned_estimated_bytes: report.processed_bytes,
            processed_estimated_bytes: report.processed_bytes,
            trash_moved_estimated_bytes: report.trashed_bytes,
            observed_free_bytes_delta: report.observed_free_bytes_delta,
            unknown_reclaim_count: 0,
            measurement_notes: Vec::new(),
        };
        self.cleaner
            .logger
            .log_summary(&report.title, &summary, operation_id)
            .map_err(|error| error.to_string())
    }
}

/// Replace a reviewed "empty Trash" item with one permanent-delete item per entry now in Trash.
///
/// Emptying the Trash must never remove whatever the Trash holds at execution time, including
/// items moved there after the review. Each entry of the home Trash `files/` directory is listed
/// in the plan by name, and execution can only delete those exact entries (and their
/// `.trashinfo`); anything trashed later stays recoverable.
fn expand_trash_emptying(items: Vec<CleanupItem>) -> Result<Vec<CleanupItem>, String> {
    use std::os::unix::fs::MetadataExt;

    let mut expanded = Vec::with_capacity(items.len());
    for item in items {
        let empties_trash_root = item.category == CleanupCategory::Trash
            && item.action.kind == ActionType::RemoveChildren;
        if !empties_trash_root {
            expanded.push(item);
            continue;
        }
        let files = crate::trash::home_trash_root()
            .map(|root| root.join("files"))
            .ok_or_else(|| "Trash location unavailable".to_string())?;
        if item.path.as_deref() != Some(files.as_path()) {
            return Err("Only the home Trash can be emptied".into());
        }
        let uid = unsafe { libc::getuid() };
        let mut children = Vec::new();
        for entry in std::fs::read_dir(&files).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.uid() != uid {
                continue;
            }
            let bytes = if meta.file_type().is_symlink() {
                0
            } else {
                size_of(&path, None)
            };
            children.push(CleanupItem::new(
                CleanupCategory::Trash,
                entry.file_name().to_string_lossy().to_string(),
                Some(path),
                bytes,
                RiskLevel::Aggressive,
                "Item in Trash; deleted permanently",
                CleanupAction::remove_path(),
            ));
        }
        if children.is_empty() {
            return Err("Trash has no items to delete".into());
        }
        children.sort_by(|a, b| a.path.cmp(&b.path));
        expanded.extend(children);
    }
    Ok(expanded)
}

/// Refuse a Trash target whose native path cannot be written back losslessly.
///
/// The review plan, the audit record and the History restore path all carry strings, so a
/// non-UTF-8 name would be flattened into a path the user never reviewed. Staging fails closed
/// for every target before a review plan exists; the Cleaner enforces the same rule at the
/// execution boundary.
fn require_utf8_trash_targets(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        crate::safety::require_utf8_trash_target(path)?;
    }
    Ok(())
}

fn report_from_clean_result(title: String, result: OperationResult) -> OperationReport {
    OperationReport {
        scope: String::new(),
        title,
        processed_bytes: result.processed_estimated_bytes,
        trashed_bytes: result.trash_moved_estimated_bytes,
        reclaimed_bytes: result.freed,
        observed_free_bytes_delta: result.observed_free_bytes_delta,
        failed: result.failed,
        skipped: result.skipped,
        partial: result.partial,
        kept_unreviewed: result.kept_unreviewed,
        details: result.details,
        removed_entries: Vec::new(),
    }
}

/// The SMART interface and model of the drive UDisks2 lists at `object_path` now.
fn smart_drive(
    object_path: &str,
) -> Result<(tuxmaid_linux::udisks::SmartInterface, String), String> {
    use tuxmaid_linux::udisks::{DriveSmart, SmartInterface};
    if !tuxmaid_linux::udisks::valid_drive_path(object_path) {
        return Err(format!("not a UDisks2 drive path: {object_path}"));
    }
    let drive = tuxmaid_linux::udisks::read_drives()?
        .into_iter()
        .find(|drive| drive.object_path == object_path)
        .ok_or_else(|| format!("{object_path} is no longer present"))?;
    let interface = match drive.smart {
        DriveSmart::Nvme(_) => SmartInterface::Nvme,
        DriveSmart::Ata(ata) if ata.smart_supported && ata.smart_enabled => SmartInterface::Ata,
        _ => return Err("this drive offers no SMART self-test through UDisks2".into()),
    };
    Ok((
        interface,
        drive.model.unwrap_or_else(|| object_path.to_string()),
    ))
}
