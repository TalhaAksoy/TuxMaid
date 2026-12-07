//! `tuxmaid-helper`: TuxMaid's root helper.
//!
//! It is not a command-line tool. It runs only when `pkexec` starts it as root on behalf of an
//! unprivileged user (polkit sets `PKEXEC_UID`), takes exactly one argument — the verb, which also
//! selects the polkit action — and reads one typed request as JSON from stdin. Each verb repeats,
//! as root, every check TuxMaid did when the user reviewed the change and refuses on any
//! difference. It runs no shell and no program chosen by the caller, and it answers with one JSON
//! object on stdout.

use std::io::Read;
use std::path::Path;

use tuxmaid_core::privileged::{Request, Response, BACKUP_DIR, MAX_REQUEST_BYTES};

const VERBS: &[&str] = &[
    "hosts-write",
    "package-cache-clean",
    "package-remove",
    "journal-vacuum",
    "snapshots-list",
    "snapshot-create",
    "snapshot-delete",
    "repo-set-enabled",
];
/// Previous versions kept per file.
const KEEP_BACKUPS: usize = 10;

fn main() {
    let response = run().unwrap_or_else(|message| Response {
        ok: false,
        message,
        backup: None,
        removed: Vec::new(),
        payload: None,
    });
    let ok = response.ok;
    println!(
        "{}",
        serde_json::to_string(&response).unwrap_or_else(|_| "{\"ok\":false}".into())
    );
    std::process::exit(if ok { 0 } else { 1 });
}

fn run() -> Result<Response, String> {
    // Only pkexec may start the helper: root, with the caller's uid in PKEXEC_UID.
    if unsafe { libc::geteuid() } != 0 {
        return Err("tuxmaid-helper must be started by pkexec".into());
    }
    let caller: u32 = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|uid| uid.parse().ok())
        .ok_or("tuxmaid-helper must be started by pkexec")?;
    if caller == 0 {
        return Err("TuxMaid never acts for root".into());
    }
    unsafe {
        libc::umask(0o022);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [verb] = args.as_slice() else {
        return Err("expected exactly one verb".into());
    };
    if !VERBS.contains(&verb.as_str()) {
        return Err(format!("unknown verb {verb:?}"));
    }
    let mut body = Vec::new();
    std::io::stdin()
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|e| e.to_string())?;
    if body.len() > MAX_REQUEST_BYTES {
        return Err("the request is too large".into());
    }
    let request: Request =
        serde_json::from_slice(&body).map_err(|e| format!("bad request: {e}"))?;
    if request.verb() != verb {
        return Err("the request does not match the authorized verb".into());
    }
    match request {
        Request::HostsWrite {
            expected_sha256,
            contents,
        } => hosts_write(
            Path::new(tuxmaid_core::hosts::HOSTS_PATH),
            Path::new(BACKUP_DIR),
            &expected_sha256,
            &contents,
        ),
        Request::PackageCacheClean {
            manager,
            expected_sha256,
        } => package_cache_clean(manager, &expected_sha256),
        Request::PackageRemove { manager, targets } => package_remove(manager, &targets),
        Request::JournalVacuum { max_bytes } => journal_vacuum(max_bytes),
        Request::SnapshotsList {} => snapshots_list(),
        Request::SnapshotCreate {
            config,
            description,
        } => snapshot_create(&config, &description),
        Request::SnapshotDelete {
            config,
            number,
            date,
            description,
        } => snapshot_delete(&config, number, &date, &description),
        Request::RepoSetEnabled {
            manager,
            id,
            enabled,
        } => repo_set_enabled(manager, &id, enabled),
    }
}

fn tool(program: &str, args: &[&str]) -> Result<String, String> {
    use tuxmaid_linux::command::{run, CommandSpec};
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(args)
        .timeout(std::time::Duration::from_secs(300))
        .output_limit(8 * 1024 * 1024);
    let output = run(&spec).map_err(|e| e.to_string())?;
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(format!("{program}: {}", output.stderr.trim()))
    }
}

/// Snapper is used directly (`--no-dbus`): it works the same with or without snapperd.
fn snapper(args: &[&str]) -> Result<String, String> {
    let mut all = vec!["--no-dbus"];
    all.extend_from_slice(args);
    tool("snapper", &all)
}

fn snapper_configs() -> Result<Vec<(String, String)>, String> {
    Ok(tuxmaid_core::snapshots::parse_snapper_configs(&snapper(
        &["--jsonout", "list-configs"],
    )?))
}

fn snapper_snapshots(config: &str) -> Result<Vec<tuxmaid_core::snapshots::Snapshot>, String> {
    Ok(tuxmaid_core::snapshots::parse_snapper_list(
        &snapper(&["--jsonout", "-c", config, "list"])?,
        config,
    ))
}

fn snapshots_list() -> Result<Response, String> {
    use tuxmaid_core::snapshots::*;
    let mut inventory = SnapshotInventory {
        timeshift: tuxmaid_linux::command::find_program("timeshift").is_some(),
        ..SnapshotInventory::default()
    };
    if tuxmaid_linux::command::find_program("snapper").is_some() {
        match snapper_configs() {
            Ok(configs) => {
                for (name, subvolume) in configs {
                    match snapper_snapshots(&name) {
                        Ok(snapshots) => inventory.snapper.push(SnapperConfig {
                            name,
                            subvolume,
                            snapshots,
                        }),
                        Err(error) => inventory.notes.push(error),
                    }
                }
            }
            Err(error) => inventory.notes.push(error),
        }
    }
    // One listing per Btrfs filesystem, through its first mount.
    let mounts = tuxmaid_linux::procfs::read_mountinfo();
    let mut seen = std::collections::HashSet::new();
    for mount in mounts.iter().filter(|m| m.fs_type == "btrfs") {
        if !seen.insert(mount.source.clone()) {
            continue;
        }
        let point = mount.mount_point.display().to_string();
        let listing = match tool("btrfs", &["subvolume", "list", &point]) {
            Ok(listing) => listing,
            Err(error) => {
                inventory.notes.push(error);
                continue;
            }
        };
        let readonly: std::collections::HashSet<u64> =
            tool("btrfs", &["subvolume", "list", "-r", &point])
                .map(|t| {
                    parse_subvolume_list(&t)
                        .into_iter()
                        .map(|(id, _, _)| id)
                        .collect()
                })
                .unwrap_or_default();
        let default = tool("btrfs", &["subvolume", "get-default", &point])
            .ok()
            .and_then(|t| parse_default_subvolume(&t));
        let subvolumes = parse_subvolume_list(&listing)
            .into_iter()
            .map(|(id, top_level, path)| {
                let mounted_at = mounts
                    .iter()
                    .filter(|m| m.source == mount.source)
                    .find(|m| m.root.to_string_lossy().trim_start_matches('/') == path)
                    .map(|m| m.mount_point.display().to_string());
                Subvolume {
                    id,
                    top_level,
                    readonly: readonly.contains(&id),
                    default: default == Some(id),
                    mounted_at,
                    path,
                }
            })
            .collect();
        inventory.filesystems.push(BtrfsSubvolumes {
            mount: point,
            subvolumes,
        });
    }
    Ok(Response {
        ok: true,
        message: "snapshots read".into(),
        backup: None,
        removed: Vec::new(),
        payload: Some(serde_json::to_value(&inventory).map_err(|e| e.to_string())?),
    })
}

fn snapshot_create(config: &str, description: &str) -> Result<Response, String> {
    if !tuxmaid_core::snapshots::valid_description(description) {
        return Err("the description must be one printable line of at most 200 characters".into());
    }
    if !snapper_configs()?.iter().any(|(name, _)| name == config) {
        return Err(format!(
            "there is no Snapper configuration named {config:?}"
        ));
    }
    let number = snapper(&[
        "-c",
        config,
        "create",
        "--description",
        description,
        "--cleanup-algorithm",
        "number",
        "--print-number",
    ])?;
    Ok(Response {
        ok: true,
        message: format!("snapshot {} created in {config}", number.trim()),
        backup: None,
        removed: Vec::new(),
        payload: None,
    })
}

fn snapshot_delete(
    config: &str,
    number: u64,
    date: &str,
    description: &str,
) -> Result<Response, String> {
    // Only a configuration Snapper itself lists is ever passed to it as -c.
    if !snapper_configs()?.iter().any(|(name, _)| name == config) {
        return Err(format!(
            "there is no Snapper configuration named {config:?}"
        ));
    }
    let snapshots = snapper_snapshots(config)?;
    let snapshot = snapshots
        .iter()
        .find(|s| s.number == number)
        .ok_or_else(|| format!("snapshot {number} no longer exists in {config}"))?;
    if snapshot.date != date || snapshot.description != description {
        return Err(format!(
            "snapshot {number} is not the one that was reviewed; nothing was deleted"
        ));
    }
    if let Some(reason) = snapshot.protected_reason() {
        return Err(format!(
            "snapshot {number} is {reason} and is never deleted by TuxMaid"
        ));
    }
    // Snapper's own flags only know the booted system; ask the kernel too.
    let (_, subvolume) = snapper_configs()?
        .into_iter()
        .find(|(name, _)| name == config)
        .ok_or_else(|| format!("there is no Snapper configuration named {config:?}"))?;
    if let Some(reason) = snapshot_subvolume_in_use(&subvolume, number)? {
        return Err(format!(
            "snapshot {number} is {reason} and is never deleted by TuxMaid"
        ));
    }
    snapper(&["-c", config, "delete", &number.to_string()])?;
    if snapper_snapshots(config)?
        .iter()
        .any(|s| s.number == number)
    {
        return Err(format!(
            "snapper reported success but snapshot {number} is still there"
        ));
    }
    Ok(Response {
        ok: true,
        message: format!("snapshot {number} deleted from {config}"),
        backup: None,
        removed: vec![number.to_string()],
        payload: None,
    })
}

/// Whether the snapshot's subvolume is the filesystem's default (boot) subvolume, holds nested
/// subvolumes, or is mounted anywhere. Fails closed when any of that cannot be read.
fn snapshot_subvolume_in_use(subvolume: &str, number: u64) -> Result<Option<&'static str>, String> {
    let path = format!(
        "{}/.snapshots/{number}/snapshot",
        subvolume.trim_end_matches('/')
    );
    let id = tuxmaid_core::snapshots::parse_subvolume_show_id(&tool(
        "btrfs",
        &["subvolume", "show", &path],
    )?)
    .ok_or_else(|| format!("the subvolume ID of {path} could not be read; nothing was deleted"))?;
    let default = tool("btrfs", &["subvolume", "get-default", subvolume])
        .ok()
        .and_then(|t| tuxmaid_core::snapshots::parse_default_subvolume(&t))
        .ok_or_else(|| {
            format!("the default subvolume of {subvolume} could not be read; nothing was deleted")
        })?;
    if default == id {
        return Ok(Some("the default boot subvolume"));
    }
    // A subvolume created inside the snapshot would be lost with it.
    let nested = tuxmaid_core::snapshots::parse_subvolume_list(&tool(
        "btrfs",
        &["subvolume", "list", subvolume],
    )?)
    .iter()
    .any(|(_, top_level, _)| *top_level == id);
    if nested {
        return Ok(Some("holding other subvolumes inside it"));
    }
    // Subvolume IDs are per filesystem: only mounts of the snapshot's own filesystem count.
    let mounts = tuxmaid_linux::procfs::read_mountinfo();
    let filesystem = mounts
        .iter()
        .filter(|m| {
            m.fs_type == "btrfs" && std::path::Path::new(subvolume).starts_with(&m.mount_point)
        })
        .max_by_key(|m| m.mount_point.as_os_str().len())
        .map(|m| (m.major, m.minor))
        .ok_or_else(|| {
            format!("the Btrfs mount of {subvolume} was not found; nothing was deleted")
        })?;
    let wanted = format!("subvolid={id}");
    let mounted = mounts
        .iter()
        .filter(|m| m.fs_type == "btrfs" && (m.major, m.minor) == filesystem)
        .any(|m| m.super_options.split(',').any(|o| o == wanted));
    if mounted {
        return Ok(Some("mounted"));
    }
    Ok(None)
}

fn repositories_of(
    manager: tuxmaid_linux::repos::RepoManager,
) -> Result<Vec<tuxmaid_linux::repos::Repository>, String> {
    tuxmaid_linux::repos::read_repositories()
        .into_iter()
        .find(|(m, _)| *m == manager)
        .ok_or_else(|| format!("{} is not installed", manager.name()))?
        .1
}

/// Enable or disable one repository with the manager's own command, after checking it still is
/// in the reviewed state. The file the manager rewrites is backed up first, and afterwards
/// exactly that repository must have changed.
fn repo_set_enabled(
    manager: tuxmaid_linux::repos::RepoManager,
    id: &str,
    enabled: bool,
) -> Result<Response, String> {
    use tuxmaid_linux::repos::{set_enabled_command, RepoManager, SignatureCheck};
    let (program, args) = set_enabled_command(manager, id, enabled)?;
    let before = repositories_of(manager)?;
    let repo = before
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| format!("repository {id} no longer exists; nothing was changed"))?;
    if repo.enabled == enabled {
        return Err(format!(
            "repository {id} changed since it was reviewed; nothing was changed"
        ));
    }
    if enabled && matches!(repo.signature, SignatureCheck::Disabled(_)) {
        return Err(format!(
            "signature checking is off for repository {id}; TuxMaid never enables such a repository"
        ));
    }
    match manager {
        // The file alone does not decide: dnf.conf [main] and repos.override.d can turn package
        // signature checks off, so ask DNF for the effective value and fail closed without one.
        RepoManager::Dnf if enabled => {
            let dump = tool(
                "dnf5",
                &[&format!("--dump-repo-config={id}"), "repo", "list", "-C"],
            )?;
            let effective = dump
                .lines()
                .find_map(|line| line.trim().strip_prefix("pkg_gpgcheck = "))
                .map(str::trim);
            if effective != Some("1") {
                return Err(format!(
                    "DNF does not report package signature checking as on for repository {id} (pkg_gpgcheck = {}); TuxMaid never enables such a repository",
                    effective.unwrap_or("not reported")
                ));
            }
        }
        // Zypper also matches a repository by its name: an ID that is another repository's
        // name could select that one instead.
        RepoManager::Zypper
            if before
                .iter()
                .any(|r| r.id != id && (r.name == id || r.id.eq_ignore_ascii_case(id))) =>
        {
            return Err(format!(
                "another repository is also called {id:?}; Zypper could change that one, so nothing was changed"
            ));
        }
        _ => {}
    }
    let file = match manager {
        RepoManager::Dnf => {
            std::path::PathBuf::from("/etc/dnf/repos.override.d/99-config_manager.repo")
        }
        _ => repo
            .source_file
            .clone()
            .unwrap_or_else(|| Path::new("/etc/zypp/repos.d").join(format!("{id}.repo"))),
    };
    let backup = match std::fs::read(&file) {
        Ok(bytes) => Some(save_backup(
            Path::new(BACKUP_DIR),
            "repositories",
            &bytes,
            backup_mode(&file),
        )?),
        // DNF writes its override file on first use; Zypper's repository file must exist.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && manager == RepoManager::Dnf => None,
        Err(e) => {
            return Err(format!(
                "cannot read {}: {e}; nothing was changed",
                file.display()
            ))
        }
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    tool(program, &args)?;
    let after = repositories_of(manager)?;
    let state = |list: &[tuxmaid_linux::repos::Repository]| {
        list.iter()
            .map(|r| (r.id.clone(), r.enabled))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let mut expected = state(&before);
    expected.insert(id.to_string(), enabled);
    if state(&after) != expected {
        return Err(format!(
            "the repositories did not change as reviewed; the previous file is {}",
            backup.as_deref().unwrap_or("(there was none)")
        ));
    }
    Ok(Response {
        ok: true,
        message: format!(
            "repository {id} {}",
            if enabled { "enabled" } else { "disabled" }
        ),
        backup,
        removed: Vec::new(),
        payload: None,
    })
}

/// journald's own vacuum down to `max_bytes`; never below the floor TuxMaid offers.
fn journal_vacuum(max_bytes: u64) -> Result<Response, String> {
    use tuxmaid_linux::command::{run, CommandSpec};
    if max_bytes < tuxmaid_core::review::MIN_JOURNAL_BYTES {
        return Err("TuxMaid keeps at least 64 MiB of journal".into());
    }
    let spec = CommandSpec::system("journalctl")
        .ok_or("journalctl is not installed")?
        .arg(format!("--vacuum-size={max_bytes}"))
        .timeout(std::time::Duration::from_secs(300))
        .output_limit(1024 * 1024);
    let output = run(&spec).map_err(|e| e.to_string())?;
    if !output.success() {
        return Err(format!("journalctl failed: {}", output.stderr.trim()));
    }
    // journalctl reports what it removed on stderr ("Vacuuming done, freed … of archived journals").
    let summary = output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .find(|line| line.contains("Vacuuming done"))
        .unwrap_or("journal vacuumed")
        .trim()
        .to_string();
    Ok(Response {
        ok: true,
        message: summary,
        backup: None,
        removed: Vec::new(),
        payload: None,
    })
}

/// Remove exactly the reviewed packages: each still installed in the reviewed version, none
/// essential, the manager's simulation clean, then the manager's own non-cascading removal, and
/// afterwards exactly these packages gone.
fn package_remove(
    manager: tuxmaid_linux::packages::Manager,
    targets: &[tuxmaid_core::packages::RemovalTarget],
) -> Result<Response, String> {
    use tuxmaid_linux::command::{run, CommandSpec};
    use tuxmaid_linux::packages::Manager;
    let names: Vec<String> = targets.iter().map(|t| t.name.clone()).collect();
    // Recomputes, as root, everything the review showed: installed, not essential, and the
    // manager's own simulation removes exactly these.
    let preview = tuxmaid_core::packages::removal_preview(manager, &names)?;
    for target in targets {
        let current = preview
            .targets
            .iter()
            .find(|t| t.name == target.name)
            .ok_or_else(|| format!("{} is no longer part of the plan", target.name))?;
        if current.version != target.version {
            return Err(format!(
                "{} is now version {}, not the reviewed {}; nothing was removed",
                target.name, current.version, target.version
            ));
        }
    }
    let (program, mut args): (&str, Vec<&str>) = match manager {
        Manager::Pacman => {
            if Path::new("/var/lib/pacman/db.lck").exists() {
                return Err(
                    "pacman is running (its database is locked); nothing was removed".into(),
                );
            }
            ("pacman", vec!["-R", "--noconfirm"])
        }
        Manager::Dpkg => ("dpkg", vec!["--remove"]),
        Manager::Rpm => ("rpm", vec!["-e"]),
    };
    args.extend(names.iter().map(String::as_str));
    let before: std::collections::HashSet<String> = tuxmaid_linux::packages::installed(manager)?
        .into_iter()
        .map(|p| p.name)
        .collect();
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(&args)
        .timeout(std::time::Duration::from_secs(900))
        .output_limit(4 * 1024 * 1024);
    let output = run(&spec).map_err(|e| e.to_string())?;
    let after: std::collections::HashSet<String> = tuxmaid_linux::packages::installed(manager)?
        .into_iter()
        .map(|p| p.name)
        .collect();
    let mut removed: Vec<String> = before.difference(&after).cloned().collect();
    removed.sort();
    if !output.success() {
        return Err(format!(
            "{program} failed ({}); removed: {}",
            output.stderr.trim(),
            if removed.is_empty() {
                "nothing".to_string()
            } else {
                removed.join(", ")
            }
        ));
    }
    let mut expected = names.clone();
    expected.sort();
    Ok(Response {
        ok: removed == expected,
        message: if removed == expected {
            format!("{program} removed {}", removed.join(", "))
        } else {
            format!(
                "{program} removed {} but the review was {}",
                removed.join(", "),
                expected.join(", ")
            )
        },
        backup: None,
        removed,
        payload: None,
    })
}

/// Run the manager's own cache cleaning if the cache is exactly as reviewed and the manager is
/// not busy, and report what it removed.
fn package_cache_clean(
    manager: tuxmaid_core::packages::CacheManager,
    expected_sha256: &str,
) -> Result<Response, String> {
    use tuxmaid_core::packages::{cache_clean_preview, cache_listing, CacheManager};
    use tuxmaid_linux::command::{run, CommandSpec};
    let preview = cache_clean_preview(manager)?;
    if preview.listing_sha256 != expected_sha256 {
        return Err("the package cache changed since it was reviewed; nothing was removed".into());
    }
    let (program, args): (&str, &[&str]) = match manager {
        CacheManager::Pacman => {
            if Path::new("/var/lib/pacman/db.lck").exists() {
                return Err(
                    "pacman is running (its database is locked); nothing was removed".into(),
                );
            }
            ("pacman", &["-Sc", "--noconfirm"])
        }
        CacheManager::Apt => ("apt-get", &["clean"]),
    };
    let dir = Path::new(manager.cache_dir());
    let before = cache_listing(dir);
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(args)
        .timeout(std::time::Duration::from_secs(600))
        .output_limit(1024 * 1024);
    let output = run(&spec).map_err(|e| e.to_string())?;
    if !output.success() {
        return Err(format!("{program} failed: {}", output.stderr.trim()));
    }
    let after: std::collections::HashSet<String> = cache_listing(dir)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let removed: Vec<String> = before
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| !after.contains(name))
        .collect();
    Ok(Response {
        ok: true,
        message: format!(
            "{program} removed {} files from {}",
            removed.len(),
            dir.display()
        ),
        backup: None,
        removed,
        payload: None,
    })
}

/// Replace the hosts file at `hosts` with `contents` if it still hashes to `expected_sha256`,
/// keeping its permissions and owner and saving the previous version in `backups`.
fn hosts_write(
    hosts: &Path,
    backups: &Path,
    expected_sha256: &str,
    contents: &str,
) -> Result<Response, String> {
    use tuxmaid_core::atomic::{sha256_hex, write_atomic, Expected};
    let current =
        std::fs::read(hosts).map_err(|e| format!("cannot read {}: {e}", hosts.display()))?;
    if sha256_hex(&current) != expected_sha256 {
        return Err(format!(
            "{} changed since it was reviewed; nothing was written",
            hosts.display()
        ));
    }
    let current_text = String::from_utf8(current.clone())
        .map_err(|_| format!("{} is not UTF-8 text; nothing was written", hosts.display()))?;
    tuxmaid_core::hosts::validate_replacement(&current_text, contents)?;
    let backup = save_backup(backups, "hosts", &current, backup_mode(hosts))?;
    write_atomic(
        hosts,
        contents.as_bytes(),
        0o644,
        &Expected::Content(expected_sha256.to_string()),
    )
    .map_err(|e| format!("{} was not changed: {e}", hosts.display()))?;
    Ok(Response {
        ok: true,
        message: format!("{} updated", hosts.display()),
        backup: Some(backup),
        removed: Vec::new(),
        payload: None,
    })
}

/// Write `bytes` as a new backup `<name>-<seconds>.bak` in `dir` (created 0755 if missing), and
/// keep only the newest [`KEEP_BACKUPS`].
/// A backup is never easier to read than the file it copies: the source's permission bits, at
/// most 0644. A source whose mode cannot be read is backed up readable by root only.
fn backup_mode(source: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(source)
        .map(|meta| meta.mode() & 0o644)
        .unwrap_or(0o600)
}

fn save_backup(dir: &Path, name: &str, bytes: &[u8], mode: u32) -> Result<String, String> {
    use tuxmaid_core::atomic::{write_atomic, Expected};
    if !dir.exists() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    let meta = std::fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    // Two helpers started in the same second (found with two requests at once in the openSUSE VM)
    // must not make the second one fail: the name is claimed atomically (never over an existing
    // backup), and a taken name moves on to the next free one.
    for attempt in 0..1000 {
        let path = if attempt == 0 {
            dir.join(format!("{name}-{seconds}.bak"))
        } else {
            dir.join(format!("{name}-{seconds}-{attempt}.bak"))
        };
        match write_atomic(&path, bytes, mode, &Expected::Absent) {
            Ok(()) => {
                prune_backups(dir, name);
                return Ok(path.display().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "the backup could not be written, so nothing was changed: {e}"
                ))
            }
        }
    }
    Err("the backup could not be written, so nothing was changed: no free backup name".into())
}

fn prune_backups(dir: &Path, name: &str) {
    let prefix = format!("{name}-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            let file = entry.file_name().to_string_lossy().to_string();
            file.starts_with(&prefix) && file.ends_with(".bak")
        })
        .filter_map(|entry| {
            let meta = std::fs::symlink_metadata(entry.path()).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((meta.modified().ok()?, entry.path()))
        })
        .collect();
    backups.sort();
    while backups.len() > KEEP_BACKUPS {
        let (_, oldest) = backups.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuxmaid_core::atomic::sha256_hex;

    const HOSTS: &str = "127.0.0.1 localhost\n::1 localhost\n127.0.1.1 workstation\n";

    fn fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let hosts = root.join("hosts");
        std::fs::write(&hosts, HOSTS).unwrap();
        (dir, hosts, root.join("backups"))
    }

    #[test]
    fn backups_made_in_the_same_second_never_collide() {
        let (_dir, _hosts, backups) = fixture();
        std::fs::create_dir_all(&backups).unwrap();
        // Every name this second (and the next) would start with is already taken, as when
        // another helper wrote its backup a moment ago.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        for second in [now, now + 1] {
            std::fs::write(backups.join(format!("repositories-{second}.bak")), b"other").unwrap();
        }
        let first = save_backup(&backups, "repositories", b"one", 0o644).unwrap();
        let second = save_backup(&backups, "repositories", b"two", 0o644).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        for second in [now, now + 1] {
            let taken = backups.join(format!("repositories-{second}.bak"));
            assert_eq!(std::fs::read(taken).unwrap(), b"other", "never overwritten");
        }
    }

    #[test]
    fn a_reviewed_change_is_written_with_a_backup() {
        let (_dir, hosts, backups) = fixture();
        let new = format!("{HOSTS}10.0.0.5\tnas\n");
        let response = hosts_write(&hosts, &backups, &sha256_hex(HOSTS.as_bytes()), &new).unwrap();
        assert!(response.ok);
        assert_eq!(std::fs::read_to_string(&hosts).unwrap(), new);
        let backup = response.backup.unwrap();
        assert_eq!(std::fs::read_to_string(backup).unwrap(), HOSTS);
    }

    #[test]
    fn a_backup_is_never_easier_to_read_than_its_source() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, hosts, backups) = fixture();
        std::fs::set_permissions(&hosts, std::fs::Permissions::from_mode(0o600)).unwrap();
        let new = format!("{HOSTS}10.0.0.5\tnas\n");
        let response = hosts_write(&hosts, &backups, &sha256_hex(HOSTS.as_bytes()), &new).unwrap();
        let mode = std::fs::metadata(response.backup.unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "a private file gets a private backup");
    }

    #[test]
    fn a_file_changed_since_review_is_not_written() {
        let (_dir, hosts, backups) = fixture();
        std::fs::write(&hosts, format!("{HOSTS}10.9.9.9 other\n")).unwrap();
        let error = hosts_write(
            &hosts,
            &backups,
            &sha256_hex(HOSTS.as_bytes()),
            &format!("{HOSTS}10.0.0.5 nas\n"),
        )
        .unwrap_err();
        assert!(error.contains("changed since it was reviewed"), "{error}");
        assert!(std::fs::read_to_string(&hosts).unwrap().contains("other"));
        assert!(!backups.exists(), "nothing is written, not even a backup");
    }

    #[test]
    fn the_localhost_entries_cannot_be_dropped() {
        let (_dir, hosts, backups) = fixture();
        let error = hosts_write(
            &hosts,
            &backups,
            &sha256_hex(HOSTS.as_bytes()),
            "127.0.1.1 workstation\n",
        )
        .unwrap_err();
        assert!(error.contains("protected"), "{error}");
        assert_eq!(std::fs::read_to_string(&hosts).unwrap(), HOSTS);
    }

    #[test]
    fn only_the_newest_backups_are_kept() {
        let (_dir, hosts, backups) = fixture();
        let mut current = HOSTS.to_string();
        for i in 0..(KEEP_BACKUPS + 3) {
            let next = format!("{current}10.0.0.{i} host{i}\n");
            hosts_write(&hosts, &backups, &sha256_hex(current.as_bytes()), &next).unwrap();
            current = next;
        }
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), KEEP_BACKUPS);
    }
}
