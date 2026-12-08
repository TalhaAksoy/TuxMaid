//! Installed packages, read from the distribution's own package manager. Read-only: nothing here
//! installs, removes or changes a package, and no policy is applied (see `tuxmaid_core::packages`).
//!
//! Every query runs the native tool through [`crate::command`] with `LC_ALL=C`, so its output
//! format does not depend on the user's language:
//!
//! - pacman: `pacman -Qi` (every installed package) and `pacman -Qdtq` (orphaned dependencies);
//! - dpkg (Debian, Ubuntu, Mint): `dpkg-query -W` and APT's `extended_states` (auto-installed);
//! - rpm (Fedora, RHEL, openSUSE): `rpm -qa --queryformat`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::command::{run, CommandSpec};

/// A native package manager whose database TuxMaid can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Manager {
    Pacman,
    Dpkg,
    Rpm,
}

impl Manager {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Dpkg => "dpkg",
            Self::Rpm => "rpm",
        }
    }

    /// Where the manager keeps downloaded package files, when it has such a cache.
    pub fn cache_dir(self) -> Option<PathBuf> {
        let candidates: &[&str] = match self {
            Self::Pacman => &["/var/cache/pacman/pkg"],
            Self::Dpkg => &["/var/cache/apt/archives"],
            Self::Rpm => &[
                "/var/cache/libdnf5",
                "/var/cache/dnf",
                "/var/cache/zypp/packages",
            ],
        };
        candidates
            .iter()
            .map(PathBuf::from)
            .find(|path| path.is_dir())
    }

    fn database(self) -> &'static [&'static str] {
        match self {
            Self::Pacman => &["/var/lib/pacman/local"],
            Self::Dpkg => &["/var/lib/dpkg/status"],
            Self::Rpm => &["/usr/lib/sysimage/rpm", "/var/lib/rpm"],
        }
    }

    fn program(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Dpkg => "dpkg-query",
            Self::Rpm => "rpm",
        }
    }
}

/// The managers whose tool is installed and whose database exists. A Debian system with `rpm`
/// installed for other purposes has no rpm database, so only dpkg is reported.
pub fn detect() -> Vec<Manager> {
    [Manager::Pacman, Manager::Dpkg, Manager::Rpm]
        .into_iter()
        .filter(|manager| {
            crate::command::find_program(manager.program()).is_some()
                && manager
                    .database()
                    .iter()
                    .any(|path| Path::new(path).exists())
        })
        .collect()
}

/// One installed package as its manager describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledPackage {
    pub name: String,
    pub version: String,
    pub summary: String,
    /// Installed size as the manager reports it. pacman reports a rounded human-readable value,
    /// dpkg whole KiB, rpm bytes.
    pub installed_bytes: Option<u64>,
    /// `Some(true)` installed on request, `Some(false)` pulled in as a dependency, `None` when the
    /// manager does not record the difference.
    pub explicit: Option<bool>,
    /// dpkg's `Essential: yes` (the package manager itself refuses to remove these).
    pub essential_flag: bool,
    /// dpkg's priority (`required`, `important`, …), when known.
    pub priority: Option<String>,
    /// pacman's `Depends On`, without version constraints.
    pub depends_on: Vec<String>,
}

const QUERY_TIMEOUT: Duration = Duration::from_secs(60);
const QUERY_OUTPUT_LIMIT: usize = 128 * 1024 * 1024;

fn query(program: &str, args: &[&str]) -> Result<crate::command::CommandOutput, String> {
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(args)
        .timeout(QUERY_TIMEOUT)
        .output_limit(QUERY_OUTPUT_LIMIT);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if output.stdout_truncated {
        return Err(format!(
            "{program} printed more than TuxMaid reads; not listed"
        ));
    }
    Ok(output)
}

/// Every installed package of `manager`.
pub fn installed(manager: Manager) -> Result<Vec<InstalledPackage>, String> {
    match manager {
        Manager::Pacman => {
            let output = query("pacman", &["-Qi"])?;
            if !output.success() {
                return Err(output.stderr.trim().to_string());
            }
            Ok(parse_pacman_qi(&output.stdout))
        }
        Manager::Dpkg => {
            let output = query("dpkg-query", &["-W", "-f", DPKG_FORMAT])?;
            if !output.success() {
                return Err(output.stderr.trim().to_string());
            }
            let auto = std::fs::read_to_string("/var/lib/apt/extended_states")
                .map(|text| parse_extended_states(&text));
            Ok(parse_dpkg_query(&output.stdout, auto.as_ref().ok()))
        }
        Manager::Rpm => {
            let output = query("rpm", &["-qa", "--queryformat", RPM_FORMAT])?;
            if !output.success() {
                return Err(output.stderr.trim().to_string());
            }
            Ok(parse_rpm_query(&output.stdout))
        }
    }
}

/// pacman's orphans: dependencies no installed package requires any more (`pacman -Qdtq`).
/// pacman exits with status 1 and prints nothing when there are none.
pub fn pacman_orphans() -> Result<Vec<String>, String> {
    let output = query("pacman", &["-Qdtq"])?;
    match output.status {
        0 => Ok(output
            .stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()),
        1 if output.stdout.trim().is_empty() => Ok(Vec::new()),
        _ => Err(output.stderr.trim().to_string()),
    }
}

/// A package name as the managers spell them: letters, digits and `@._+-:`, not starting with
/// `-` (so it can never be read as an option).
pub fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_' | '+' | '-' | ':'))
}

fn require_names(names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Err("no package selected".into());
    }
    match names.iter().find(|name| !valid_package_name(name)) {
        Some(bad) => Err(format!("{bad:?} is not a package name")),
        None => Ok(()),
    }
}

/// What `pacman -R` (no cascade) would remove: exactly the targets, or pacman's own refusal
/// (for instance "removing X breaks dependency X required by Y"). Read-only.
pub fn pacman_removal_preview(names: &[String]) -> Result<Vec<(String, String)>, String> {
    require_names(names)?;
    let mut args = vec!["-Rp", "--print-format", "%n %v"];
    args.extend(names.iter().map(String::as_str));
    let output = query("pacman", &args)?;
    if !output.success() {
        // pacman prints the reason ("removing X breaks dependency X required by Y") on stdout.
        return Err(pacman_refusal(&output.stderr, &output.stdout));
    }
    Ok(parse_name_version_lines(&output.stdout))
}

/// pacman's refusal, without its "error: " prefixes: the interface adds its own.
fn pacman_refusal(stderr: &str, stdout: &str) -> String {
    format!("{}\n{}", stderr.trim(), stdout.trim())
        .lines()
        .map(|line| line.strip_prefix("error: ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn parse_name_version_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (name, version) = line.trim().split_once(' ')?;
            Some((name.to_string(), version.trim().to_string()))
        })
        .collect()
}

/// What `dpkg --remove` would remove (`--simulate`): the package names, or dpkg's refusal
/// ("dependency problems prevent removal"). Read-only.
pub fn dpkg_removal_preview(names: &[String]) -> Result<Vec<String>, String> {
    require_names(names)?;
    let mut args = vec!["--simulate", "--remove"];
    args.extend(names.iter().map(String::as_str));
    let output = query("dpkg", &args)?;
    let messages = dpkg_refusal(&output.stderr);
    if !output.success() {
        return Err(messages);
    }
    Ok(parse_dpkg_simulated_removals(&output.stdout))
}

/// dpkg's own refusal from `dpkg --simulate`'s error output. An unprivileged simulation cannot
/// open dpkg's log, and hooks the distribution installs (needrestart on Ubuntu) complain about
/// files only root may touch; those lines are noise, not the reason. dpkg's lines start with
/// "dpkg" and their details are indented. If nothing is left, the whole output is the reason.
fn dpkg_refusal(stderr: &str) -> String {
    let own: Vec<&str> = stderr
        .lines()
        .filter(|line| !line.contains("could not open log"))
        .filter(|line| line.starts_with("dpkg") || line.starts_with(' '))
        .collect();
    let text = if own.is_empty() {
        stderr.trim().to_string()
    } else {
        own.join("\n")
    };
    text.trim().to_string()
}

/// `Would remove or purge nano (7.2-2ubuntu0.2) ...` → `nano`.
pub fn parse_dpkg_simulated_removals(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("Would remove or purge "))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(|name| name.split(':').next().unwrap_or(name).to_string())
        .collect()
}

/// Whether `rpm -e` (no cascade) would succeed: `rpm -e --test`. Read-only.
pub fn rpm_removal_check(names: &[String]) -> Result<(), String> {
    require_names(names)?;
    let mut args = vec!["-e", "--test"];
    args.extend(names.iter().map(String::as_str));
    let output = query("rpm", &args)?;
    if output.success() {
        Ok(())
    } else {
        Err(output.stderr.trim().to_string())
    }
}

/// The download cache directories the manager is configured with: `pacman-conf CacheDir`, or
/// APT's `Dir::Cache::archives` (`apt-config shell`).
pub fn configured_cache_dirs(manager: Manager) -> Result<Vec<String>, String> {
    match manager {
        Manager::Pacman => {
            let output = query("pacman-conf", &["CacheDir"])?;
            if !output.success() {
                return Err(format!("pacman-conf: {}", output.stderr.trim()));
            }
            Ok(output
                .stdout
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect())
        }
        Manager::Dpkg => {
            let output = query("apt-config", &["shell", "DIR", "Dir::Cache::archives/d"])?;
            if !output.success() {
                return Err(format!("apt-config: {}", output.stderr.trim()));
            }
            parse_apt_config_shell(&output.stdout)
                .map(|dir| vec![dir])
                .ok_or_else(|| "apt-config did not report the archive directory".into())
        }
        Manager::Rpm => Ok(Vec::new()),
    }
}

/// `apt-config shell DIR Dir::Cache::archives/d` prints `DIR='/var/cache/apt/archives/'`.
pub fn parse_apt_config_shell(text: &str) -> Option<String> {
    let value = text.lines().find_map(|l| l.trim().strip_prefix("DIR="))?;
    Some(value.trim_matches('\'').to_string()).filter(|v| !v.is_empty())
}

/// The repositories pacman is configured to use (`pacman-conf --repo-list`).
pub fn pacman_repositories() -> Result<Vec<String>, String> {
    let output = query("pacman-conf", &["--repo-list"])?;
    if !output.success() {
        return Err(output.stderr.trim().to_string());
    }
    Ok(output
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// Package names DNF refuses to remove (`/etc/dnf/protected.d/*.conf`, one name per line).
pub fn dnf_protected() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/etc/dnf/protected.d") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "conf") {
            if let Ok(text) = std::fs::read_to_string(&path) {
                names.extend(parse_protected_list(&text));
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

pub fn parse_protected_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// A size as pacman prints it (`9.68 MiB`, `512.00 KiB`, `0.00 B`).
pub fn parse_pacman_size(text: &str) -> Option<u64> {
    let mut parts = text.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let unit = match parts.next()? {
        "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    (value >= 0.0).then(|| (value * unit).round() as u64)
}

/// A dependency entry without its version constraint (`glibc>=2.39` → `glibc`).
fn dependency_name(entry: &str) -> &str {
    entry.split(['<', '>', '=']).next().unwrap_or(entry).trim()
}

/// Parse `LC_ALL=C pacman -Qi`: blocks of `Key : value` lines separated by blank lines. Unknown keys
/// (forks add some, e.g. `Installed From`) are ignored.
pub fn parse_pacman_qi(text: &str) -> Vec<InstalledPackage> {
    let mut packages = Vec::new();
    let mut current = InstalledPackage::default();
    let mut flush = |current: &mut InstalledPackage| {
        if !current.name.is_empty() {
            packages.push(std::mem::take(current));
        } else {
            *current = InstalledPackage::default();
        }
    };
    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut current);
            continue;
        }
        let Some((key, value)) = line.split_once(" : ") else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => current.name = value.to_string(),
            "Version" => current.version = value.to_string(),
            "Description" => current.summary = value.to_string(),
            "Installed Size" => current.installed_bytes = parse_pacman_size(value),
            "Install Reason" => {
                current.explicit = if value.starts_with("Explicitly installed") {
                    Some(true)
                } else if value.starts_with("Installed as a dependency") {
                    Some(false)
                } else {
                    None
                }
            }
            "Depends On" if value != "None" => {
                current.depends_on = value
                    .split_whitespace()
                    .map(|entry| dependency_name(entry).to_string())
                    .filter(|name| !name.is_empty())
                    .collect();
            }
            _ => {}
        }
    }
    flush(&mut current);
    packages
}

/// The fields TuxMaid asks `dpkg-query` for, tab separated.
pub const DPKG_FORMAT: &str =
    "${Package}\t${Version}\t${Installed-Size}\t${Essential}\t${Priority}\t${db:Status-Abbrev}\t${binary:Summary}\n";

/// Package names APT marks `Auto-Installed: 1` in `/var/lib/apt/extended_states`.
pub fn parse_extended_states(text: &str) -> HashSet<String> {
    let mut auto = HashSet::new();
    let mut name: Option<String> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            name = None;
        } else if let Some(value) = line.strip_prefix("Package:") {
            name = Some(value.trim().to_string());
        } else if line.trim() == "Auto-Installed: 1" {
            if let Some(name) = &name {
                auto.insert(name.clone());
            }
        }
    }
    auto
}

/// Parse `dpkg-query -W -f DPKG_FORMAT`. Only packages whose status is `ii` (installed) are kept.
/// Without APT's `extended_states`, whether a package was installed on request is unknown.
pub fn parse_dpkg_query(text: &str, auto: Option<&HashSet<String>>) -> Vec<InstalledPackage> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 7 || fields[5].trim() != "ii" {
                return None;
            }
            let name = fields[0].trim().to_string();
            Some(InstalledPackage {
                explicit: auto.map(|auto| !auto.contains(&name)),
                version: fields[1].trim().to_string(),
                installed_bytes: fields[2].trim().parse::<u64>().ok().map(|kib| kib * 1024),
                essential_flag: fields[3].trim() == "yes",
                priority: Some(fields[4].trim().to_string()).filter(|p| !p.is_empty()),
                summary: fields[6].trim().to_string(),
                depends_on: Vec::new(),
                name,
            })
        })
        .collect()
}

/// The fields TuxMaid asks `rpm` for, tab separated.
pub const RPM_FORMAT: &str =
    "%{NAME}\\t%{EPOCH}\\t%{VERSION}-%{RELEASE}\\t%{ARCH}\\t%{SIZE}\\t%{INSTALLTIME}\\t%{SUMMARY}\\n";

/// Parse `rpm -qa --queryformat RPM_FORMAT`. rpm does not record whether a package was installed on
/// request, so `explicit` stays unknown.
pub fn parse_rpm_query(text: &str) -> Vec<InstalledPackage> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 7 || fields[0].trim().is_empty() {
                return None;
            }
            let epoch = fields[1].trim();
            let version = if epoch.is_empty() || epoch == "(none)" {
                fields[2].trim().to_string()
            } else {
                format!("{epoch}:{}", fields[2].trim())
            };
            Some(InstalledPackage {
                name: fields[0].trim().to_string(),
                version,
                installed_bytes: fields[4].trim().parse().ok(),
                summary: fields[6].trim().to_string(),
                ..InstalledPackage::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod cache_dir_tests {
    use super::*;

    #[test]
    fn apt_config_shell_output_parses() {
        assert_eq!(
            parse_apt_config_shell("DIR='/var/cache/apt/archives/'\n").as_deref(),
            Some("/var/cache/apt/archives/")
        );
        assert_eq!(parse_apt_config_shell(""), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/packages/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("fixture")
    }

    #[test]
    fn package_names_never_look_like_options() {
        for good in [
            "nano",
            "lib32-glibc",
            "gtk+3",
            "python3.12",
            "libc6:amd64",
            "g++",
        ] {
            assert!(valid_package_name(good), "{good}");
        }
        for bad in ["", "-Rns", "--noconfirm", "a b", "a;b", "a/b", "$(x)"] {
            assert!(!valid_package_name(bad), "{bad}");
        }
    }

    #[test]
    fn captured_removal_previews_parse() {
        // Captured in disposable Arch and Ubuntu containers.
        assert_eq!(
            parse_name_version_lines("nano 9.3-1\n"),
            [("nano".to_string(), "9.3-1".to_string())]
        );
        assert_eq!(
            parse_dpkg_simulated_removals(
                "(Reading database ... 4454 files and directories currently installed.)\nWould remove or purge nano (7.2-2ubuntu0.2) ...\n"
            ),
            ["nano"]
        );
        assert_eq!(
            dpkg_refusal("dpkg: could not open log '/var/log/dpkg.log': Permission denied\ndpkg: dependency problems prevent removal of libtinfo6:amd64:"),
            "dpkg: dependency problems prevent removal of libtinfo6:amd64:"
        );
    }

    #[test]
    fn a_package_refusal_keeps_the_managers_reason_and_drops_hook_noise() {
        // Ubuntu 24.04 in the acceptance VM: needrestart's hook complains during the simulation.
        let ubuntu = "touch: cannot touch '/run/needrestart/errored': Permission denied\n\
dpkg: dependency problems prevent removal of tuxmaid-vm-leaf:\n \
tuxmaid-vm-dependent depends on tuxmaid-vm-leaf.\n\n\
dpkg: error processing package tuxmaid-vm-leaf (--remove):\n \
dependency problems - not removing\n";
        let reason = dpkg_refusal(ubuntu);
        assert!(!reason.contains("needrestart"), "{reason}");
        assert!(reason.starts_with("dpkg: dependency problems prevent removal of tuxmaid-vm-leaf:"));
        assert!(reason.contains("tuxmaid-vm-dependent depends on tuxmaid-vm-leaf."));
        // Output without dpkg's own lines is never reduced to nothing.
        assert_eq!(
            dpkg_refusal("something else failed\n"),
            "something else failed"
        );
        // pacman (Arch acceptance VM): the interface adds "Error: " itself.
        let pacman = pacman_refusal(
            "error: failed to prepare transaction (could not satisfy dependencies)\n",
            ":: removing acl breaks dependency 'acl' required by coreutils\n",
        );
        assert!(
            pacman.starts_with("failed to prepare transaction"),
            "{pacman}"
        );
        assert!(pacman.contains("required by coreutils"), "{pacman}");
    }

    #[test]
    fn captured_pacman_output_parses() {
        let packages = parse_pacman_qi(&fixture("pacman_qi.txt"));
        let names: Vec<&str> = packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["bash", "pacman", "linux-api-headers", "base"]);
        let bash = &packages[0];
        assert_eq!(bash.version, "5.3.20-2");
        assert_eq!(bash.summary, "The GNU Bourne Again shell");
        assert_eq!(bash.explicit, Some(false));
        assert_eq!(
            bash.installed_bytes,
            Some((9.68 * 1024.0 * 1024.0_f64).round() as u64)
        );
        let base = &packages[3];
        assert_eq!(base.explicit, Some(true));
        assert!(base.depends_on.iter().any(|d| d == "glibc"));
        assert!(base.depends_on.iter().any(|d| d == "pacman"));
    }

    #[test]
    fn pacman_sizes_and_constraints_parse() {
        assert_eq!(parse_pacman_size("0.00 B"), Some(0));
        assert_eq!(parse_pacman_size("512.00 KiB"), Some(512 * 1024));
        assert_eq!(parse_pacman_size("1.50 GiB"), Some(1_610_612_736));
        assert_eq!(parse_pacman_size("lots"), None);
        assert_eq!(dependency_name("glibc>=2.39"), "glibc");
        assert_eq!(dependency_name("libreadline.so=8-64"), "libreadline.so");
    }

    #[test]
    fn captured_dpkg_output_parses_with_auto_installed_marks() {
        let text = fixture("dpkg_query.txt");
        let (query, states) = text.split_once("---\n").expect("two parts");
        let auto = parse_extended_states(states);
        assert!(auto.contains("libdb5.3t64"));
        let packages = parse_dpkg_query(query, Some(&auto));
        assert_eq!(packages.len(), 5);
        let bash = packages.iter().find(|p| p.name == "bash").unwrap();
        assert!(bash.essential_flag);
        assert_eq!(bash.priority.as_deref(), Some("required"));
        assert_eq!(bash.installed_bytes, Some(1900 * 1024));
        assert_eq!(bash.explicit, Some(true));
        let libc = packages.iter().find(|p| p.name == "libc6").unwrap();
        assert!(!libc.essential_flag);
        // Without extended_states the reason is unknown, not guessed.
        assert!(parse_dpkg_query(query, None)
            .iter()
            .all(|p| p.explicit.is_none()));
    }

    #[test]
    fn dpkg_lines_not_installed_are_skipped() {
        let text = "gone\t1.0\t10\tno\toptional\trc \tremoved, config kept\n";
        assert!(parse_dpkg_query(text, None).is_empty());
    }

    #[test]
    fn captured_rpm_output_and_protected_list_parse() {
        let text = fixture("rpm_query.txt");
        let (query, protected) = text.split_once("---\n").expect("two parts");
        let packages = parse_rpm_query(query);
        assert_eq!(packages.len(), 6);
        let glibc = packages.iter().find(|p| p.name == "glibc").unwrap();
        assert_eq!(glibc.version, "2.44-2.fc45");
        assert_eq!(glibc.installed_bytes, Some(7_486_751));
        assert_eq!(glibc.explicit, None);
        assert_eq!(parse_protected_list(protected), ["setup", "sudo"]);
        let with_epoch = parse_rpm_query("perl\t4\t5.40.0-1\tx86_64\t10\t1\tPerl\n");
        assert_eq!(with_epoch[0].version, "4:5.40.0-1");
    }
}
