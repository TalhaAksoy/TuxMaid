use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::developer::DeveloperSection;
use crate::memory::ProcessInfo;
use crate::models::{ActionType, CleanupCategory, CleanupItem, RiskLevel};
use crate::purge::ProjectArtifact;

pub const DEFAULT_MAX_TOKEN_AGE_SECS: u64 = 300; // 5 minutes

/// Whether a reviewed action can be undone from the Trash.
///
/// The review modal decides its recovery wording from this value, never from the display text of
/// an action, so a new or renamed action cannot be presented as recoverable by accident.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reversibility {
    /// The item moves to the Trash and can be put back until the Trash is emptied.
    Recoverable,
    /// The item is deleted, a process is signalled or a tool removes data; nothing can be undone.
    Permanent,
}

/// How much of a plan can be undone, computed from every item rather than from any one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoverySummary {
    AllRecoverable,
    Mixed { permanent: usize },
    AllPermanent,
}

/// Opt-in sentences a plan may require. They are catalog keys rendered through `translate()`.
pub const OPT_IN_USER_DATA: &str =
    "I explicitly authorize deletion of the selected user data and preferences.";
pub const OPT_IN_USER_FILES_TO_TRASH: &str =
    "I authorize moving my selected personal files to the Trash.";
pub const OPT_IN_PERMANENT_DELETE: &str =
    "I understand the selected items are deleted permanently and cannot be restored.";
pub const OPT_IN_FORCE_KILL: &str =
    "I understand SIGKILL stops the process immediately and its unsaved work is lost.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub key: String,
    pub label: String,
    pub target: String,
    pub action: String,
    pub reversibility: Reversibility,
    pub risk: String,
    pub reason: String,
    pub estimated_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires_app_closed: Option<String>,
    pub user_data: bool,
    /// The identity of the target object when the plan was staged; part of the fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPlan {
    pub scope: String,
    pub title: String,
    pub items: Vec<ReviewItem>,
    pub impact: String,
    pub estimate_note: String,
    pub total_bytes: u64,
    pub requires_extra_opt_in: bool,
    /// The sentence the user confirms when `requires_extra_opt_in` is set.
    pub opt_in_label: String,
}

impl ReviewPlan {
    pub fn fingerprint(&self) -> String {
        // Canonical JSON payload for deterministic hashing
        #[derive(Serialize)]
        struct Canonical<'a> {
            scope: &'a str,
            title: &'a str,
            items: &'a [ReviewItem],
            total_bytes: u64,
            requires_extra_opt_in: bool,
            opt_in_label: &'a str,
        }
        let canonical = Canonical {
            scope: &self.scope,
            title: &self.title,
            items: &self.items,
            total_bytes: self.total_bytes,
            requires_extra_opt_in: self.requires_extra_opt_in,
            opt_in_label: &self.opt_in_label,
        };
        let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
        let hash = Sha256::digest(&bytes);
        format!("{:x}", hash)
    }

    /// Whether this plan frees disk space (a cleanup), as opposed to changing a setting, a unit,
    /// a package set or the system's files, where a size to reclaim means nothing.
    pub fn reclaims_space(&self) -> bool {
        scope_reclaims_space(&self.scope)
            || (self.scope == "packages" && self.title.starts_with("Clean the "))
    }

    /// Whether every item, some items or no item of this plan can be undone from the Trash.
    pub fn recovery_summary(&self) -> RecoverySummary {
        let permanent = self
            .items
            .iter()
            .filter(|item| item.reversibility == Reversibility::Permanent)
            .count();
        if permanent == 0 {
            RecoverySummary::AllRecoverable
        } else if permanent == self.items.len() {
            RecoverySummary::AllPermanent
        } else {
            RecoverySummary::Mixed { permanent }
        }
    }
}

/// The review scopes whose operations free disk space. Package cache cleaning also does; its plan
/// shares the "packages" scope with removals and is told apart by [`ReviewPlan::reclaims_space`].
pub fn scope_reclaims_space(scope: &str) -> bool {
    matches!(
        scope,
        "clean"
            | "purge"
            | "developer"
            | "analyzer"
            | "duplicates"
            | "large-files"
            | "downloads"
            | "browser"
            | "journal"
            | "docker"
    )
}

fn reversibility_of(kind: ActionType) -> Reversibility {
    match kind {
        ActionType::MoveToTrash => Reversibility::Recoverable,
        ActionType::RemovePath
        | ActionType::RemoveChildren
        | ActionType::Command
        | ActionType::ManualCacheFallback => Reversibility::Permanent,
    }
}

// ──────────────────────────────────────────────
// Plan Constructors
// ──────────────────────────────────────────────

pub fn cleanup_plan(title: &str, items: &[CleanupItem]) -> ReviewPlan {
    let mut review_items = Vec::with_capacity(items.len());
    let mut total_bytes = 0u64;
    let mut requires_extra = false;
    let mut has_user_data = false;
    let mut empties_trash = false;

    for item in items {
        total_bytes += item.estimated_bytes;
        let risk_str = match item.risk {
            RiskLevel::Safe => "SAFE",
            RiskLevel::Moderate => "MODERATE",
            RiskLevel::Aggressive => "AGGRESSIVE",
            RiskLevel::ManualOnly => "MANUAL",
        };
        let is_user_data = item.risk == RiskLevel::ManualOnly;
        has_user_data |= is_user_data;
        if is_user_data || item.risk == RiskLevel::Aggressive {
            requires_extra = true;
        }
        if item.category == CleanupCategory::Trash && item.action.kind != ActionType::MoveToTrash {
            empties_trash = true;
            requires_extra = true;
        }

        let action_str = match item.action.kind {
            ActionType::RemovePath => "Permanent delete",
            ActionType::RemoveChildren => "Permanent delete contents",
            ActionType::MoveToTrash => "Move to Trash (recoverable)",
            ActionType::Command => "Manager command",
            ActionType::ManualCacheFallback => "Manual cache fallback",
        };

        let target = if let Some(p) = &item.path {
            p.to_string_lossy().to_string()
        } else if let Some(exec) = &item.action.executable {
            format!("{exec} {}", item.action.arguments.join(" "))
        } else {
            action_str.to_string()
        };

        review_items.push(ReviewItem {
            key: item.id.clone(),
            label: item.label.clone(),
            target,
            action: action_str.to_string(),
            reversibility: reversibility_of(item.action.kind),
            risk: risk_str.to_string(),
            reason: item.reason.clone(),
            estimated_bytes: item.estimated_bytes,
            requires_app_closed: item.requires_app_closed.clone(),
            user_data: is_user_data,
            identity: None,
        });
    }

    let opt_in_label = if has_user_data {
        OPT_IN_USER_DATA
    } else {
        OPT_IN_PERMANENT_DELETE
    };
    ReviewPlan {
        scope: "clean".into(),
        title: title.into(),
        items: review_items,
        impact: if empties_trash {
            "The listed Trash items are deleted permanently. Items moved to Trash later are not touched."
        } else {
            "Only the exact reviewed cleanup actions below will be requested."
        }
        .into(),
        estimate_note: "Estimated sizes are not guaranteed reclaimed space: hard links, reflinks, Btrfs shared extents and snapshots can keep data allocated.".into(),
        total_bytes,
        requires_extra_opt_in: requires_extra,
        opt_in_label: opt_in_label.into(),
    }
}

pub fn purge_plan(artifacts: &[ProjectArtifact]) -> ReviewPlan {
    let mut review_items = Vec::with_capacity(artifacts.len());
    let mut total_bytes = 0u64;

    for art in artifacts {
        total_bytes += art.bytes;
        review_items.push(ReviewItem {
            key: art.path.clone(),
            label: format!("{} · {}", art.project_name, art.name),
            target: art.path.clone(),
            action: "Move to Trash (recoverable)".into(),
            reversibility: Reversibility::Recoverable,
            risk: "MODERATE".into(),
            reason: format!("Rebuildable {} project artifact", art.artifact_type),
            estimated_bytes: art.bytes,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        });
    }

    ReviewPlan {
        scope: "purge".into(),
        title: "Project Artifact Purge".into(),
        items: review_items,
        impact: "Project source is never touched; only proven generated artifacts move to Trash."
            .into(),
        estimate_note: "Rebuildable output will be moved safely to Trash.".into(),
        total_bytes,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

pub fn developer_plan(section: &DeveloperSection) -> ReviewPlan {
    let target = section.path.clone().unwrap_or_else(|| section.name.clone());
    let (action_str, reversibility) = match section.action_type.as_str() {
        "delete_children" => ("Permanent delete contents", Reversibility::Permanent),
        "command" => ("Owning manager command", Reversibility::Permanent),
        _ => ("Move to Trash (recoverable)", Reversibility::Recoverable),
    };

    let item = ReviewItem {
        key: section.name.clone(),
        label: section.name.clone(),
        target,
        action: action_str.into(),
        reversibility,
        risk: "MODERATE".into(),
        reason: section.description.clone(),
        estimated_bytes: section.bytes,
        requires_app_closed: None,
        user_data: false,
        identity: None,
    };

    ReviewPlan {
        scope: "developer".into(),
        title: format!("Clean {}", section.name),
        items: vec![item],
        impact: "Manager-safe cache deletion; tool binaries and runtimes will not be deleted."
            .into(),
        estimate_note: "Developer caches will be reclaimed.".into(),
        total_bytes: section.bytes,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

pub fn process_plan(proc: &ProcessInfo, force: bool) -> ReviewPlan {
    let action_str = if force {
        "Send SIGKILL"
    } else {
        "Send SIGTERM"
    };
    let item = ReviewItem {
        key: format!("{}:{}", proc.pid, proc.start_time),
        label: format!("Process: {} (PID {})", proc.name, proc.pid),
        target: proc.executable.clone(),
        action: action_str.into(),
        reversibility: Reversibility::Permanent,
        risk: if force {
            "AGGRESSIVE".into()
        } else {
            "MODERATE".into()
        },
        reason: format!(
            "Resident memory: {} bytes · CPU: {:.1}%",
            proc.rss_bytes, proc.cpu_percent
        ),
        estimated_bytes: proc.rss_bytes,
        requires_app_closed: None,
        user_data: false,
        identity: None,
    };

    ReviewPlan {
        scope: "memory".into(),
        title: format!("Terminate Process {}", proc.name),
        items: vec![item],
        impact: if force {
            "SIGKILL immediately halts process execution. Unsaved work may be lost."
        } else {
            "SIGTERM requests graceful process shutdown. Applications may lose unsaved work."
        }
        .into(),
        estimate_note: "Process termination authorization is single-use and PID-bound.".into(),
        total_bytes: proc.rss_bytes,
        requires_extra_opt_in: force,
        opt_in_label: if force {
            OPT_IN_FORCE_KILL.into()
        } else {
            String::new()
        },
    }
}

/// Review of one systemd verb on one unit.
pub fn service_plan(
    scope: tuxmaid_linux::systemd::Scope,
    unit: &str,
    action: tuxmaid_linux::systemd::UnitAction,
    protection: crate::services::ServiceProtection,
    details: &tuxmaid_linux::systemd::UnitDetails,
) -> ReviewPlan {
    use crate::services::ServiceProtection;
    use tuxmaid_linux::systemd::{Scope, UnitAction};
    let (scope_label, impact) = match scope {
        Scope::System => (
            "System",
            "systemd asks for administrator authorization in your desktop's own dialog. TuxMaid never uses sudo.",
        ),
        Scope::User => (
            "User",
            "Runs in your user session; no administrator authorization is needed.",
        ),
    };
    let action_label = match action {
        UnitAction::Start => "Start service",
        UnitAction::Stop => "Stop service",
        UnitAction::Restart => "Restart service",
        UnitAction::Enable => "Enable at startup",
        UnitAction::Disable => "Disable at startup",
    };
    let disruptive = matches!(protection, ServiceProtection::Disruptive(_));
    let opt_in_label = match protection {
        ServiceProtection::Disruptive(disruption) => disruption.opt_in_key().to_string(),
        _ => String::new(),
    };
    // An alias is reviewed as the unit it names, and the plan says so.
    let id = if details.id.is_empty() {
        unit
    } else {
        details.id.as_str()
    };
    let shown = if id == unit {
        unit.to_string()
    } else {
        format!("{unit} → {id}")
    };
    let item = ReviewItem {
        key: format!("{scope_label}:{id}:{}", action.name()),
        label: shown.clone(),
        target: format!("{scope_label} · {id}"),
        action: action_label.into(),
        reversibility: Reversibility::Permanent,
        risk: if disruptive { "AGGRESSIVE" } else { "MODERATE" }.into(),
        reason: format!(
            "{} · {} / {} · {}",
            details.description, details.active_state, details.sub_state, details.unit_file_state
        ),
        estimated_bytes: 0,
        requires_app_closed: None,
        user_data: false,
        identity: None,
    };
    ReviewPlan {
        scope: "services".into(),
        title: format!("{action_label}: {shown}"),
        items: vec![item],
        impact: impact.into(),
        estimate_note: "Nothing is deleted. The opposite action restores the previous state."
            .into(),
        total_bytes: 0,
        requires_extra_opt_in: disruptive,
        opt_in_label,
    }
}

/// Review of a change to `/etc/hosts`: one item per added or removed line.
pub fn hosts_plan(changes: &[String]) -> ReviewPlan {
    let items = changes
        .iter()
        .enumerate()
        .map(|(index, change)| {
            let (action, line) = match change.split_at(2) {
                ("+ ", line) => ("Add line", line),
                (_, line) => ("Remove line", line),
            };
            ReviewItem {
                key: format!("hosts:{index}"),
                label: line.to_string(),
                target: crate::hosts::HOSTS_PATH.to_string(),
                action: action.into(),
                reversibility: Reversibility::Permanent,
                risk: "MODERATE".into(),
                reason: "Name resolution changes for every program on this computer".into(),
                estimated_bytes: 0,
                requires_app_closed: None,
                user_data: false,
                identity: None,
            }
        })
        .collect();
    ReviewPlan {
        scope: "hosts".into(),
        title: "Change /etc/hosts".into(),
        items,
        impact: "Your desktop asks for an administrator password. The file is written only if it is still exactly the one you reviewed.".into(),
        estimate_note: "The previous version is saved in /var/lib/tuxmaid/backups and can be restored from Hosts.".into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

pub const OPT_IN_PACKAGE_REMOVAL: &str =
    "I understand these packages are uninstalled and programs that use them may stop working.";

/// Review of removing exactly these packages with the native manager (no cascade).
pub fn package_removal_plan(preview: &crate::packages::RemovalPreview) -> ReviewPlan {
    use tuxmaid_linux::packages::Manager;
    let command = match preview.manager {
        Manager::Pacman => "pacman -R",
        Manager::Dpkg => "dpkg --remove",
        Manager::Rpm => "rpm -e",
    };
    let items = preview
        .targets
        .iter()
        .map(|target| ReviewItem {
            key: format!("package:{}", target.name),
            label: format!("{} {}", target.name, target.version),
            target: target.name.clone(),
            action: "Uninstall package".into(),
            reversibility: Reversibility::Permanent,
            risk: "AGGRESSIVE".into(),
            reason: "No other installed package needs it (checked by the package manager)".into(),
            estimated_bytes: target.bytes.unwrap_or(0),
            requires_app_closed: None,
            user_data: false,
            identity: None,
        })
        .collect();
    ReviewPlan {
        scope: "packages".into(),
        title: "Uninstall packages".into(),
        items,
        impact: format!("{command} removes exactly these packages, with administrator authorization. Nothing else is removed: the package manager refuses instead if another package needs one of them."),
        estimate_note: "Reinstalling restores the programs; configuration changes you made may be kept or removed depending on the package manager.".into(),
        total_bytes: preview.targets.iter().filter_map(|t| t.bytes).sum(),
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_PACKAGE_REMOVAL.into(),
    }
}

pub const OPT_IN_SNAPSHOT_DELETE: &str =
    "I understand this snapshot is deleted for good and cannot be used to go back to this state.";

/// Review of creating one Snapper snapshot.
pub fn snapshot_create_plan(config: &str, subvolume: &str, description: &str) -> ReviewPlan {
    ReviewPlan {
        scope: "snapshots".into(),
        title: format!("Create a snapshot of {subvolume}"),
        items: vec![ReviewItem {
            key: format!("snapshot-create:{config}"),
            label: description.to_string(),
            target: format!("{config} · {subvolume}"),
            action: "Create snapshot".into(),
            reversibility: Reversibility::Permanent,
            risk: "SAFE".into(),
            reason: "Snapper creates it and removes it later by its number cleanup rule".into(),
            estimated_bytes: 0,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact: "snapper create runs with administrator authorization. A new snapshot shares data with the subvolume and grows as files change.".into(),
        estimate_note: "Nothing is deleted or changed.".into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// Review of deleting one Snapper snapshot.
pub fn snapshot_delete_plan(config: &str, snapshot: &crate::snapshots::Snapshot) -> ReviewPlan {
    ReviewPlan {
        scope: "snapshots".into(),
        title: format!("Delete snapshot {}", snapshot.number),
        items: vec![ReviewItem {
            key: format!("snapshot-delete:{config}:{}", snapshot.number),
            label: format!("#{} · {} · {}", snapshot.number, snapshot.date, snapshot.description),
            target: config.to_string(),
            action: "Delete snapshot".into(),
            reversibility: Reversibility::Permanent,
            risk: "AGGRESSIVE".into(),
            reason: "Snapper deletes it; the running system, the default boot snapshot and important snapshots are refused".into(),
            estimated_bytes: 0,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact: "snapper delete runs with administrator authorization, only if the snapshot still has the reviewed date and description.".into(),
        estimate_note: "Space is released when no other snapshot shares the data.".into(),
        total_bytes: 0,
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_SNAPSHOT_DELETE.into(),
    }
}

/// Review of enabling or disabling one repository with the manager's own command.
pub fn repository_toggle_plan(
    repo: &tuxmaid_linux::repos::Repository,
    enabled: bool,
) -> ReviewPlan {
    let unknown_signature = matches!(
        repo.signature,
        tuxmaid_linux::repos::SignatureCheck::Unknown
    );
    ReviewPlan {
        scope: "repositories".into(),
        title: if enabled {
            format!("Enable repository {}", repo.id)
        } else {
            format!("Disable repository {}", repo.id)
        },
        items: vec![ReviewItem {
            key: format!("repository:{}:{}", repo.manager.name(), repo.id),
            label: repo.name.clone(),
            target: repo.urls.first().cloned().unwrap_or_else(|| repo.id.clone()),
            action: if enabled { "Enable repository" } else { "Disable repository" }.into(),
            reversibility: Reversibility::Permanent,
            risk: if enabled { "MODERATE" } else { "SAFE" }.into(),
            reason: if enabled {
                "Packages from it can be installed and updated afterwards; its signing key is not imported or trusted by TuxMaid"
            } else {
                "Nothing is uninstalled; packages from it stop receiving updates until it is enabled again"
            }
            .into(),
            estimated_bytes: 0,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact: "The package manager's own command runs with administrator authorization. The previous configuration file is kept in /var/lib/tuxmaid/backups.".into(),
        estimate_note: if enabled && unknown_signature {
            "This repository's file does not say whether signatures are checked; the manager's global setting applies."
        } else {
            "No package is installed, removed or downloaded."
        }
        .into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// Review of removing Docker's unused build cache with `docker builder prune`.
pub fn docker_build_cache_plan(reclaimable_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "docker".into(),
        title: "Remove Docker build cache".into(),
        items: vec![ReviewItem {
            key: "docker:build-cache".into(),
            label: "Build Cache".into(),
            target: "docker builder prune".into(),
            action: "Remove unused build cache".into(),
            reversibility: Reversibility::Permanent,
            risk: "SAFE".into(),
            reason: "Docker keeps cache that a running build uses; images, containers and volumes are not touched".into(),
            estimated_bytes: reclaimable_bytes,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact: "Docker's own command removes the build cache it reports as unused. The next build may take longer.".into(),
        estimate_note: "The size is what Docker reported as reclaimable when this review was made.".into(),
        total_bytes: reclaimable_bytes,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// The smallest journal size TuxMaid offers to vacuum down to.
pub const MIN_JOURNAL_BYTES: u64 = 64 * 1024 * 1024;

/// Review of shrinking the systemd journal to `max_bytes` with journald's own vacuum.
pub fn journal_vacuum_plan(current_bytes: u64, max_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "journal".into(),
        title: "Shrink the system journal".into(),
        items: vec![ReviewItem {
            key: format!("journal:{max_bytes}"),
            label: format!(
                "{} → {}",
                crate::system::human_bytes(current_bytes),
                crate::system::human_bytes(max_bytes)
            ),
            target: "/var/log/journal".into(),
            action: "Vacuum archived journal files".into(),
            reversibility: Reversibility::Permanent,
            risk: "MODERATE".into(),
            reason: "Oldest archived log files go first; the files journald is writing to are never removed".into(),
            estimated_bytes: current_bytes.saturating_sub(max_bytes),
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact: "journalctl --vacuum-size runs with administrator authorization. Older log entries can no longer be read afterwards.".into(),
        estimate_note: "The size shown is what this user can read; the system total can be larger, and journald decides which archived files reach the target.".into(),
        total_bytes: current_bytes.saturating_sub(max_bytes),
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// Review of cleaning a package manager's download cache: one item per file the manager's own
/// command will remove.
pub fn package_cache_plan(preview: &crate::packages::CacheCleanPreview) -> ReviewPlan {
    use crate::packages::CacheManager;
    let (tool, command) = match preview.manager {
        CacheManager::Pacman => ("pacman", "pacman -Sc"),
        CacheManager::Apt => ("APT", "apt-get clean"),
    };
    let mut items: Vec<ReviewItem> = preview
        .remove
        .iter()
        .map(|(name, bytes)| ReviewItem {
            key: format!("cache:{name}"),
            label: name.clone(),
            target: format!("{}/{name}", preview.manager.cache_dir()),
            action: "Remove from cache".into(),
            reversibility: Reversibility::Permanent,
            risk: "SAFE".into(),
            reason: "Downloaded package file that is not the installed version".into(),
            estimated_bytes: *bytes,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        })
        .collect();
    for db in &preview.unused_sync_dbs {
        items.push(ReviewItem {
            key: format!("sync:{db}"),
            label: db.clone(),
            target: format!("/var/lib/pacman/sync/{db}"),
            action: "Remove from cache".into(),
            reversibility: Reversibility::Permanent,
            risk: "SAFE".into(),
            reason: "Database of a repository that is no longer configured".into(),
            estimated_bytes: 0,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        });
    }
    ReviewPlan {
        scope: "packages".into(),
        title: format!("Clean the {tool} download cache"),
        items,
        impact: format!("{command} runs with administrator authorization. Installed packages and their cached files stay; the files are downloaded again if a downgrade or reinstall needs them."),
        estimate_note: match preview.manager {
            crate::packages::CacheManager::Apt => "The list is the manager's own rule applied to the cache as it is now; nothing runs if the cache changes before you authorize. APT also removes unfinished downloads in partial/ and its package-list caches (pkgcache.bin, srcpkgcache.bin), which it rebuilds.",
            crate::packages::CacheManager::Pacman => "The list is the manager's own rule applied to the cache as it is now; nothing runs if the cache changes before you authorize.",
        }
        .into(),
        total_bytes: preview.remove_bytes(),
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// Review of starting a drive's short SMART self-test.
pub fn smart_selftest_plan(model: &str, object_path: &str) -> ReviewPlan {
    let item = ReviewItem {
        key: format!("smart:{object_path}"),
        label: model.to_string(),
        target: object_path.to_string(),
        action: "Start short self-test".into(),
        reversibility: Reversibility::Permanent,
        risk: "SAFE".into(),
        reason: "The drive tests itself for about two minutes; it reads but never writes your data"
            .into(),
        estimated_bytes: 0,
        requires_app_closed: None,
        user_data: false,
        identity: None,
    };
    ReviewPlan {
        scope: "smart".into(),
        title: format!("Short self-test: {model}"),
        items: vec![item],
        impact: "UDisks2 asks for administrator authorization in your desktop's own dialog. The drive stays usable while the test runs; its result appears in Hardware & Health.".into(),
        estimate_note: "Nothing is deleted or changed.".into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// Review of one autostart change.
pub fn startup_plan(
    change: &crate::startup::StartupChange,
    path: &Path,
    entry_name: &str,
    exec: Option<&str>,
) -> ReviewPlan {
    use crate::startup::StartupChange;
    let (action, reversibility, reason) = match change {
        StartupChange::Disable { .. } => (
            "Disable at login",
            Reversibility::Permanent,
            "Sets Hidden=true in your own autostart directory; system files are never edited",
        ),
        StartupChange::Enable { .. } => (
            "Enable at login",
            Reversibility::Permanent,
            "Clears Hidden and X-GNOME-Autostart-enabled in your autostart entry",
        ),
        StartupChange::Remove { .. } => (
            "Move to Trash (recoverable)",
            Reversibility::Recoverable,
            "Your own autostart entry moves to the Trash",
        ),
        StartupChange::Add { .. } => (
            "Add to startup",
            Reversibility::Permanent,
            "Creates a new entry in your autostart directory",
        ),
    };
    ReviewPlan {
        scope: "startup".into(),
        title: format!("{action}: {entry_name}"),
        items: vec![ReviewItem {
            key: path.to_string_lossy().to_string(),
            label: entry_name.to_string(),
            target: path.to_string_lossy().to_string(),
            action: action.into(),
            reversibility,
            risk: "MODERATE".into(),
            reason: match exec {
                Some(exec) => format!("{reason} · Exec={exec}"),
                None => format!("{reason} · Exec= (none)"),
            },
            estimated_bytes: 0,
            requires_app_closed: None,
            user_data: false,
            identity: None,
        }],
        impact:
            "Takes effect at your next login. Nothing outside your autostart directory is changed."
                .into(),
        estimate_note:
            "The file is written atomically and only if it is still the one you reviewed.".into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

/// One file or folder a Trash plan moves, with the size measured when it was staged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashPlanEntry {
    pub path: PathBuf,
    pub bytes: u64,
}

fn trash_items(
    entries: &[TrashPlanEntry],
    risk: &str,
    reason: &str,
    user_data: bool,
) -> Vec<ReviewItem> {
    let mut items: Vec<ReviewItem> = entries
        .iter()
        .map(|entry| ReviewItem {
            key: entry.path.to_string_lossy().to_string(),
            label: entry
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| entry.path.to_string_lossy().to_string()),
            target: entry.path.to_string_lossy().to_string(),
            action: "Move to Trash (recoverable)".into(),
            reversibility: Reversibility::Recoverable,
            risk: risk.into(),
            reason: reason.into(),
            estimated_bytes: entry.bytes,
            requires_app_closed: None,
            user_data,
            identity: None,
        })
        .collect();
    // Selections come from hash sets; a stable order keeps the review readable and the
    // fingerprint independent of set iteration order.
    items.sort_by(|a, b| a.target.cmp(&b.target));
    items
}

pub fn analyzer_trash_plan(entries: &[TrashPlanEntry], estimated_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "analyzer".into(),
        title: "Move Selection to Trash".into(),
        items: trash_items(
            entries,
            "AGGRESSIVE",
            "User-selected disk analyzer item",
            true,
        ),
        impact: "Selected files will move to the Trash. They remain recoverable until the Trash is emptied."
            .into(),
        estimate_note: "User files and folders are moved to Trash.".into(),
        total_bytes: estimated_bytes,
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_USER_FILES_TO_TRASH.into(),
    }
}

pub fn duplicate_trash_plan(entries: &[TrashPlanEntry], estimated_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "duplicates".into(),
        title: "Clean Duplicate Files".into(),
        items: trash_items(
            entries,
            "MODERATE",
            "Redundant duplicate copy; a byte-identical copy is verified to remain",
            true,
        ),
        impact: "Selected copies move to the Trash. Before each move TuxMaid re-reads the file and a kept copy and stops if they are no longer identical.".into(),
        estimate_note: "Recoverable from the Trash. Reflinked or hard-linked copies may free less space than shown.".into(),
        total_bytes: estimated_bytes,
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_USER_FILES_TO_TRASH.into(),
    }
}

pub fn large_files_trash_plan(entries: &[TrashPlanEntry], estimated_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "large-files".into(),
        title: "Move Large & Old Files to Trash".into(),
        items: trash_items(
            entries,
            "MODERATE",
            "User-selected large/old file candidate",
            true,
        ),
        impact: "Selected files will move to the Trash. They remain recoverable until the Trash is emptied."
            .into(),
        estimate_note: "Recoverable from the Trash.".into(),
        total_bytes: estimated_bytes,
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_USER_FILES_TO_TRASH.into(),
    }
}

pub fn downloads_trash_plan(entries: &[TrashPlanEntry], estimated_bytes: u64) -> ReviewPlan {
    ReviewPlan {
        scope: "downloads".into(),
        title: "Clean Categorized Downloads".into(),
        items: trash_items(
            entries,
            "MODERATE",
            "Categorized download item (installer, archive, stale partial download or verified copy)",
            true,
        ),
        impact: "Selected downloads will move to the Trash.".into(),
        estimate_note: "Recoverable from the Trash.".into(),
        total_bytes: estimated_bytes,
        requires_extra_opt_in: true,
        opt_in_label: OPT_IN_USER_FILES_TO_TRASH.into(),
    }
}

pub fn restore_plan(trash_path: &Path, original_path: &Path) -> ReviewPlan {
    let item = ReviewItem {
        key: trash_path.to_string_lossy().to_string(),
        label: original_path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| original_path.to_string_lossy().to_string()),
        target: original_path.to_string_lossy().to_string(),
        action: "Restore from Trash".into(),
        reversibility: Reversibility::Recoverable,
        risk: "SAFE".into(),
        reason: format!(
            "Moves {} back to its original location",
            trash_path.display()
        ),
        estimated_bytes: 0,
        requires_app_closed: None,
        user_data: false,
        identity: None,
    };
    ReviewPlan {
        scope: "restore".into(),
        title: "Restore from Trash".into(),
        items: vec![item],
        impact: "The item moves back to its original location. An existing file there is never replaced.".into(),
        estimate_note: "Only the exact item TuxMaid moved to Trash is restored.".into(),
        total_bytes: 0,
        requires_extra_opt_in: false,
        opt_in_label: String::new(),
    }
}

// ──────────────────────────────────────────────
// Authorization Error & Manager
// ──────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizationError {
    MissingToken,
    InvalidTokenFormat,
    ExpiredToken { age_secs: u64, max_age: u64 },
    FutureToken,
    StaleGeneration { token_gen: u64, current_gen: u64 },
    FingerprintMismatch,
    InvalidSignature,
    TokenAlreadyConsumed,
    ExtraOptInRequired,
    TargetIdentityChanged(String),
}

impl fmt::Display for AuthorizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingToken => write!(f, "A review token is required for this operation"),
            Self::InvalidTokenFormat => write!(f, "Invalid review token format"),
            Self::ExpiredToken { age_secs, max_age } => write!(
                f,
                "Review token expired (age {age_secs}s > max {max_age}s); fresh review required"
            ),
            Self::FutureToken => write!(f, "Review token timestamp is in the future"),
            Self::StaleGeneration { token_gen, current_gen } => write!(
                f,
                "Review is stale (generation {token_gen} != {current_gen}); rules or configuration changed"
            ),
            Self::FingerprintMismatch => write!(
                f,
                "Review plan fingerprint mismatch; selection or target items changed"
            ),
            Self::InvalidSignature => write!(f, "Invalid review token cryptographic signature"),
            Self::TokenAlreadyConsumed => write!(
                f,
                "Review token was already consumed; single-use tokens cannot be reused"
            ),
            Self::ExtraOptInRequired => write!(
                f,
                "Explicit user-data/aggressive opt-in is required for this operation"
            ),
            Self::TargetIdentityChanged(msg) => {
                write!(f, "Target identity changed since review: {msg}")
            }
        }
    }
}

impl std::error::Error for AuthorizationError {}

#[derive(Debug, Clone)]
struct ActiveToken {
    scope: String,
    generation: u64,
    fingerprint: String,
    created_at: u64,
}

pub struct AuthorizationManager {
    secret: [u8; 32],
    generations: Mutex<HashMap<String, u64>>,
    active_tokens: Mutex<HashMap<String, ActiveToken>>,
}

impl Default for AuthorizationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthorizationManager {
    pub fn new() -> Self {
        let mut secret = [0u8; 32];
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        secret[..16].copy_from_slice(uuid1.as_bytes());
        secret[16..].copy_from_slice(uuid2.as_bytes());

        Self {
            secret,
            generations: Mutex::new(HashMap::new()),
            active_tokens: Mutex::new(HashMap::new()),
        }
    }

    pub fn bump_generation(&self, scope: &str) {
        let mut gens = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = gens.entry(scope.to_string()).or_insert(0);
        *entry += 1;
    }

    pub fn bump_all_generations(&self) {
        for scope in [
            "clean",
            "whitelist",
            "apps",
            "purge",
            "developer",
            "memory",
            "analyzer",
            "duplicates",
            "large-files",
            "downloads",
            "browser",
            "restore",
            "packages",
            "services",
            "startup",
            "hosts",
            "snapshots",
            "repositories",
            "smart",
            "journal",
            "docker",
        ] {
            self.bump_generation(scope);
        }
    }

    pub fn generation(&self, scope: &str) -> u64 {
        let gens = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        gens.get(scope).copied().unwrap_or(0)
    }

    pub fn issue_token(&self, scope: &str, plan: &ReviewPlan) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let generation = self.generation(scope);
        let fingerprint = plan.fingerprint();
        let nonce = Uuid::new_v4().simple().to_string();

        let payload = format!("{now}:{generation}:{fingerprint}:{nonce}");
        let sig = self.compute_signature(scope, &payload);
        let full_token = format!("{payload}:{sig}");

        let mut tokens = self
            .active_tokens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Prune old tokens if exceeding capacity
        if tokens.len() >= 256 {
            tokens.retain(|_, t| now.saturating_sub(t.created_at) < DEFAULT_MAX_TOKEN_AGE_SECS);
        }

        tokens.insert(
            full_token.clone(),
            ActiveToken {
                scope: scope.to_string(),
                generation,
                fingerprint,
                created_at: now,
            },
        );

        full_token
    }

    pub fn validate_and_consume(
        &self,
        scope: &str,
        token: &str,
        plan: &ReviewPlan,
        extra_opt_in: bool,
    ) -> Result<(), AuthorizationError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.validate_and_consume_at(scope, token, plan, extra_opt_in, now)
    }

    /// [`Self::validate_and_consume`] with the clock passed in. Private, so only this module's
    /// own tests can move time; the public API always uses the real clock.
    fn validate_and_consume_at(
        &self,
        scope: &str,
        token: &str,
        plan: &ReviewPlan,
        extra_opt_in: bool,
        now: u64,
    ) -> Result<(), AuthorizationError> {
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() != 5 {
            return Err(AuthorizationError::InvalidTokenFormat);
        }

        let timestamp: u64 = parts[0]
            .parse()
            .map_err(|_| AuthorizationError::InvalidTokenFormat)?;
        let token_gen: u64 = parts[1]
            .parse()
            .map_err(|_| AuthorizationError::InvalidTokenFormat)?;
        let fingerprint = parts[2];
        let _nonce = parts[3];
        let signature = parts[4];

        // 1. Check timestamp
        if timestamp > now + 5 {
            return Err(AuthorizationError::FutureToken);
        }
        let age = now.saturating_sub(timestamp);
        if age > DEFAULT_MAX_TOKEN_AGE_SECS {
            return Err(AuthorizationError::ExpiredToken {
                age_secs: age,
                max_age: DEFAULT_MAX_TOKEN_AGE_SECS,
            });
        }

        // 2. Check generation
        let current_gen = self.generation(scope);
        if token_gen != current_gen {
            return Err(AuthorizationError::StaleGeneration {
                token_gen,
                current_gen,
            });
        }

        // 3. Check fingerprint
        let plan_fingerprint = plan.fingerprint();
        if fingerprint != plan_fingerprint {
            return Err(AuthorizationError::FingerprintMismatch);
        }

        // 4. Verify cryptographic signature
        let payload = format!("{timestamp}:{token_gen}:{fingerprint}:{_nonce}");
        let expected_sig = self.compute_signature(scope, &payload);
        if !constant_time_eq_str(signature, &expected_sig) {
            return Err(AuthorizationError::InvalidSignature);
        }

        // 5. Extra opt-in check for aggressive/user-data operations
        if plan.requires_extra_opt_in && !extra_opt_in {
            return Err(AuthorizationError::ExtraOptInRequired);
        }

        // 6. Check active tokens map and consume (SINGLE-USE!)
        let mut tokens = self
            .active_tokens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match tokens.remove(token) {
            Some(record) => {
                if record.scope != scope
                    || record.generation != current_gen
                    || record.fingerprint != plan_fingerprint
                {
                    return Err(AuthorizationError::FingerprintMismatch);
                }
            }
            None => {
                return Err(AuthorizationError::TokenAlreadyConsumed);
            }
        }

        Ok(())
    }

    fn compute_signature(&self, scope: &str, payload: &str) -> String {
        let message = format!("{scope}:{payload}");
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC accepts keys of any length");
        mac.update(message.as_bytes());
        format!("{:x}", mac.finalize().into_bytes())
    }
}

pub static AUTHORIZATION_MANAGER: LazyLock<AuthorizationManager> =
    LazyLock::new(AuthorizationManager::new);

// ──────────────────────────────────────────────
// Crypto Helper Functions
// ──────────────────────────────────────────────

fn constant_time_eq_str(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod token_clock_tests {
    use super::*;

    fn plan() -> ReviewPlan {
        restore_plan(
            Path::new("/home/x/.local/share/Trash/files/a.txt"),
            Path::new("/home/x/a.txt"),
        )
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    #[test]
    fn a_token_older_than_the_maximum_age_is_refused_and_not_consumed() {
        let manager = AuthorizationManager::new();
        let plan = plan();
        let token = manager.issue_token("restore", &plan);
        let later = now() + DEFAULT_MAX_TOKEN_AGE_SECS + 2;

        match manager.validate_and_consume_at("restore", &token, &plan, false, later) {
            Err(AuthorizationError::ExpiredToken { max_age, .. }) => {
                assert_eq!(max_age, DEFAULT_MAX_TOKEN_AGE_SECS)
            }
            other => panic!("an expired token must be refused, got {other:?}"),
        }
        // The refusal did not consume the token, and inside the window it is still accepted once.
        manager
            .validate_and_consume_at("restore", &token, &plan, false, now())
            .expect("a fresh token is accepted");
        assert_eq!(
            manager.validate_and_consume_at("restore", &token, &plan, false, now()),
            Err(AuthorizationError::TokenAlreadyConsumed)
        );
    }

    #[test]
    fn a_token_from_the_future_is_refused() {
        let manager = AuthorizationManager::new();
        let plan = plan();
        let token = manager.issue_token("restore", &plan);
        let earlier = now().saturating_sub(60);
        assert_eq!(
            manager.validate_and_consume_at("restore", &token, &plan, false, earlier),
            Err(AuthorizationError::FutureToken)
        );
    }
}
