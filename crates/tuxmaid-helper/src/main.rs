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
];
/// Previous versions kept per file.
const KEEP_BACKUPS: usize = 10;

fn main() {
    let response = run().unwrap_or_else(|message| Response {
        ok: false,
        message,
        backup: None,
        removed: Vec::new(),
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
    }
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
    let backup = save_backup(backups, "hosts", &current)?;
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
    })
}

/// Write `bytes` as a new backup `<name>-<seconds>.bak` in `dir` (created 0755 if missing), and
/// keep only the newest [`KEEP_BACKUPS`].
fn save_backup(dir: &Path, name: &str, bytes: &[u8]) -> Result<String, String> {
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
    let mut path = dir.join(format!("{name}-{seconds}.bak"));
    let mut attempt = 1;
    while path.exists() {
        path = dir.join(format!("{name}-{seconds}-{attempt}.bak"));
        attempt += 1;
    }
    write_atomic(&path, bytes, 0o644, &Expected::Absent)
        .map_err(|e| format!("the backup could not be written, so nothing was changed: {e}"))?;
    prune_backups(dir, name);
    Ok(path.display().to_string())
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
