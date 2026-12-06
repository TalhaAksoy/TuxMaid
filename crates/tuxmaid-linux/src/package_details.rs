//! One package in detail (dependencies, reverse dependencies, origin), the updates the package
//! manager already knows about, and the Flatpak and Snap inventories. Read-only and offline:
//! nothing here refreshes metadata, downloads, installs or removes anything.
//!
//! - details: `pacman -Qi`, `dpkg-query -W`, `rpm -q --requires/--provides/--whatrequires`;
//! - updates: `pacman -Qu`, `apt-get -s dist-upgrade`, `dnf5 -C check-upgrade --json`,
//!   `zypper -x --no-refresh list-updates`, each against the metadata already on disk, whose age
//!   is reported;
//! - `flatpak list` and `snap list`.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::command::{run, CommandOutput, CommandSpec};
use crate::packages::{valid_package_name, Manager};

const TIMEOUT: Duration = Duration::from_secs(120);
const OUTPUT_LIMIT: usize = 64 * 1024 * 1024;

fn query(program: &str, args: &[&str]) -> Result<CommandOutput, String> {
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(args)
        .timeout(TIMEOUT)
        .output_limit(OUTPUT_LIMIT);
    let output = run(&spec).map_err(|e| e.to_string())?;
    if output.stdout_truncated {
        return Err(format!("{program} printed more than TuxMaid reads"));
    }
    Ok(output)
}

fn succeeded(program: &str, output: CommandOutput) -> Result<String, String> {
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(format!("{program}: {}", output.stderr.trim()))
    }
}

/// A package's dependencies and dependents, as package names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageDetails {
    pub name: String,
    /// Labelled facts in the manager's own words: URL, license, packager, install date, ….
    pub fields: Vec<(&'static str, String)>,
    pub depends: Vec<String>,
    /// Installed packages that need this one.
    pub required_by: Vec<String>,
    /// Installed packages that can use this one but do not need it (pacman).
    pub optional_for: Vec<String>,
}

/// Details of the installed package `name`.
pub fn details(manager: Manager, name: &str) -> Result<PackageDetails, String> {
    if !valid_package_name(name) {
        return Err(format!("{name:?} is not a package name"));
    }
    match manager {
        Manager::Pacman => Ok(parse_pacman_details(&succeeded(
            "pacman",
            query("pacman", &["-Qi", "--", name])?,
        )?)),
        Manager::Dpkg => dpkg_details(name),
        Manager::Rpm => rpm_details(name),
    }
}

fn strip_constraint(dependency: &str) -> String {
    dependency
        .trim()
        .split(['<', '>', '=', ':', ' ', '('])
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn list(value: &str) -> Vec<String> {
    if value.trim() == "None" {
        return Vec::new();
    }
    value
        .split_whitespace()
        .map(strip_constraint)
        .filter(|name| !name.is_empty())
        .collect()
}

/// `pacman -Qi <name>`: `Key            : value` lines.
pub fn parse_pacman_details(text: &str) -> PackageDetails {
    let mut details = PackageDetails::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(" : ") else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => details.name = value.to_string(),
            "Depends On" => details.depends = list(value),
            "Required By" => details.required_by = list(value),
            "Optional For" => details.optional_for = list(value),
            _ if value == "None" => {}
            "URL" => details.fields.push(("URL", value.to_string())),
            "Licenses" => details.fields.push(("License", value.to_string())),
            "Packager" => details.fields.push(("Packager", value.to_string())),
            "Install Date" => details.fields.push(("Installed", value.to_string())),
            "Install Reason" => details.fields.push(("Install reason", value.to_string())),
            "Validated By" => details.fields.push(("Validated by", value.to_string())),
            _ => {}
        }
    }
    details
}

/// Package names in a dpkg relationship field (`a (>= 1), b | c, d:any`), alternatives included.
pub fn dpkg_relationship_names(field: &str) -> Vec<String> {
    field
        .split([',', '|'])
        .map(strip_constraint)
        .filter(|name| !name.is_empty())
        .collect()
}

fn dpkg_details(name: &str) -> Result<PackageDetails, String> {
    let own = succeeded(
        "dpkg-query",
        query(
            "dpkg-query",
            &[
                "-W",
                "-f",
                "${Depends}, ${Pre-Depends}\t${Provides}\t${Homepage}\t${Maintainer}\t${Section}\n",
                "--",
                name,
            ],
        )?,
    )?;
    let all = succeeded(
        "dpkg-query",
        query(
            "dpkg-query",
            &[
                "-W",
                "-f",
                "${db:Status-Abbrev}\t${Package}\t${Depends}, ${Pre-Depends}\n",
            ],
        )?,
    )?;
    Ok(parse_dpkg_details(name, &own, &all))
}

/// `own`: this package's `Depends, Pre-Depends \t Provides \t Homepage \t Maintainer \t Section`;
/// `all`: `status \t package \t Depends, Pre-Depends` of every package.
pub fn parse_dpkg_details(name: &str, own: &str, all: &str) -> PackageDetails {
    let line = own.lines().next().unwrap_or("");
    let mut columns = line.split('\t');
    let depends: BTreeSet<String> = dpkg_relationship_names(columns.next().unwrap_or(""))
        .into_iter()
        .collect();
    let mut provided: BTreeSet<String> = dpkg_relationship_names(columns.next().unwrap_or(""))
        .into_iter()
        .collect();
    provided.insert(name.to_string());
    let mut fields = Vec::new();
    for label in ["URL", "Maintainer", "Section"] {
        let value = columns.next().unwrap_or("").trim();
        if !value.is_empty() {
            fields.push((label, value.to_string()));
        }
    }
    let required_by: BTreeSet<String> = all
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let status = columns.next()?;
            let package = columns.next()?;
            let needs = dpkg_relationship_names(columns.next().unwrap_or(""));
            (status.starts_with("ii")
                && package != name
                && needs.iter().any(|n| provided.contains(n)))
            .then(|| package.to_string())
        })
        .collect();
    PackageDetails {
        name: name.to_string(),
        fields,
        depends: depends.into_iter().collect(),
        required_by: required_by.into_iter().collect(),
        optional_for: Vec::new(),
    }
}

/// rpm capabilities as printed by `--requires`/`--provides`, without versions and without rpm's
/// own `rpmlib(…)` and `config(…)` entries.
pub fn rpm_capabilities(text: &str) -> Vec<String> {
    let set: BTreeSet<String> = text
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|cap| !cap.starts_with("rpmlib(") && !cap.starts_with("config("))
        .map(str::to_string)
        .collect();
    set.into_iter().collect()
}

/// Package names printed one per line by `--queryformat '%{NAME}\n'`, without rpm's
/// `no package requires/provides …` lines and without `own`.
pub fn rpm_names(text: &str, own: &str) -> Vec<String> {
    let set: BTreeSet<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("no package ") && *line != own)
        .map(str::to_string)
        .collect();
    set.into_iter().collect()
}

fn rpm_details(name: &str) -> Result<PackageDetails, String> {
    let requires = rpm_capabilities(&succeeded(
        "rpm",
        query("rpm", &["-q", "--requires", "--", name])?,
    )?);
    let mut provides = rpm_capabilities(&succeeded(
        "rpm",
        query("rpm", &["-q", "--provides", "--", name])?,
    )?);
    provides.push(name.to_string());
    let lookup = |flag: &str, caps: &[String]| -> Result<Vec<String>, String> {
        if caps.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec!["-q", flag, "--queryformat", "%{NAME}\\n", "--"];
        args.extend(caps.iter().map(String::as_str));
        // rpm exits 1 when any one capability has no match; the names it found are still valid.
        Ok(rpm_names(&query("rpm", &args)?.stdout, name))
    };
    let info = succeeded(
        "rpm",
        query(
            "rpm",
            &[
                "-q",
                "--queryformat",
                "%{URL}\\t%{LICENSE}\\t%{VENDOR}\\t%{PACKAGER}\\t%{INSTALLTIME:date}\\n",
                "--",
                name,
            ],
        )?,
    )?;
    let mut fields = Vec::new();
    for (label, value) in ["URL", "License", "Vendor", "Packager", "Installed"]
        .into_iter()
        .zip(info.lines().next().unwrap_or("").split('\t'))
    {
        if !value.is_empty() && value != "(none)" {
            fields.push((label, value.to_string()));
        }
    }
    Ok(PackageDetails {
        name: name.to_string(),
        fields,
        depends: lookup("--whatprovides", &requires)?,
        required_by: lookup("--whatrequires", &provides)?,
        optional_for: Vec::new(),
    })
}

/// One update the package manager's metadata already offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub name: String,
    /// `None` for a package the upgrade would newly install.
    pub installed: Option<String>,
    pub available: String,
    pub repository: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateListing {
    pub tool: &'static str,
    pub updates: Vec<AvailableUpdate>,
    /// When the metadata the list comes from was last refreshed, if it could be read.
    pub metadata_modified: Option<SystemTime>,
    pub notes: Vec<String>,
}

fn newest_mtime(dir: &Path, wanted: impl Fn(&Path) -> bool) -> Option<SystemTime> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| wanted(&entry.path()))
        .filter_map(|entry| entry.metadata().ok()?.modified().ok())
        .max()
}

/// The updates `manager`'s tool lists from metadata already on disk. Nothing is refreshed.
pub fn available_updates(manager: Manager) -> Result<UpdateListing, String> {
    match manager {
        Manager::Pacman => {
            let output = query("pacman", &["-Qu"])?;
            // pacman exits 1 with no output when nothing is out of date.
            if !output.success() && !(output.status == 1 && output.stdout.trim().is_empty()) {
                return Err(format!("pacman: {}", output.stderr.trim()));
            }
            Ok(UpdateListing {
                tool: "pacman -Qu",
                updates: parse_pacman_qu(&output.stdout),
                metadata_modified: newest_mtime(Path::new("/var/lib/pacman/sync"), |p| {
                    p.extension().is_some_and(|e| e == "db")
                }),
                notes: Vec::new(),
            })
        }
        Manager::Dpkg => {
            let text = succeeded("apt-get", query("apt-get", &["-s", "-q", "dist-upgrade"])?)?;
            let (updates, removals) = parse_apt_simulation(&text);
            let mut notes = Vec::new();
            if removals > 0 {
                notes.push(format!(
                    "the full upgrade would also remove {removals} package(s)"
                ));
            }
            Ok(UpdateListing {
                tool: "apt-get -s dist-upgrade",
                updates,
                metadata_modified: newest_mtime(Path::new("/var/lib/apt/lists"), |p| p.is_file()),
                notes,
            })
        }
        Manager::Rpm if crate::command::find_program("dnf5").is_some() => {
            let output = query("dnf5", &["-C", "check-upgrade", "--json"])?;
            // 100 means updates are available, 0 none.
            if output.status != 0 && output.status != 100 {
                return Err(format!("dnf5: {}", output.stderr.trim()));
            }
            let mut updates = parse_dnf5_check_upgrade(&output.stdout);
            fill_rpm_installed(&mut updates);
            let cache = Path::new("/var/cache/libdnf5");
            let metadata_modified = std::fs::read_dir(cache).ok().and_then(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| {
                        std::fs::metadata(e.path().join("repodata"))
                            .ok()?
                            .modified()
                            .ok()
                    })
                    .max()
            });
            Ok(UpdateListing {
                tool: "dnf5 check-upgrade",
                updates,
                metadata_modified,
                notes: Vec::new(),
            })
        }
        Manager::Rpm if crate::command::find_program("zypper").is_some() => {
            let text = succeeded(
                "zypper",
                query("zypper", &["-x", "--no-refresh", "list-updates"])?,
            )?;
            Ok(UpdateListing {
                tool: "zypper list-updates",
                updates: parse_zypper_updates(&text),
                metadata_modified: newest_mtime(Path::new("/var/cache/zypp/raw"), |p| p.is_dir()),
                notes: Vec::new(),
            })
        }
        Manager::Rpm => Err("listing updates needs dnf5 or zypper".into()),
    }
}

/// `pacman -Qu`: `name old -> new`, optionally followed by `[ignored]`.
pub fn parse_pacman_qu(text: &str) -> Vec<AvailableUpdate> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            (words.len() >= 4 && words[2] == "->").then(|| AvailableUpdate {
                name: words[0].to_string(),
                installed: Some(words[1].to_string()),
                available: words[3].to_string(),
                repository: None,
            })
        })
        .collect()
}

/// `apt-get -s dist-upgrade`: `Inst name [old] (new origin, origin [arch])`, plus how many
/// `Remv` lines the simulated upgrade has.
pub fn parse_apt_simulation(text: &str) -> (Vec<AvailableUpdate>, usize) {
    let mut removals = 0;
    let mut updates = Vec::new();
    for line in text.lines() {
        if line.starts_with("Remv ") {
            removals += 1;
            continue;
        }
        let Some(rest) = line.strip_prefix("Inst ") else {
            continue;
        };
        let Some((name, rest)) = rest.split_once(' ') else {
            continue;
        };
        let (installed, rest) = match rest.strip_prefix('[') {
            Some(rest) => match rest.split_once("] ") {
                Some((old, rest)) => (Some(old.to_string()), rest),
                None => continue,
            },
            None => (None, rest),
        };
        let Some(inner) = rest
            .strip_prefix('(')
            .and_then(|r| r.rsplit_once(')'))
            .map(|(inner, _)| inner)
        else {
            continue;
        };
        let inner = inner.rsplit_once(" [").map_or(inner, |(head, _)| head);
        let (available, origin) = inner.split_once(' ').unwrap_or((inner, ""));
        updates.push(AvailableUpdate {
            name: name.to_string(),
            installed,
            available: available.to_string(),
            repository: (!origin.trim().is_empty()).then(|| origin.trim().to_string()),
        });
    }
    (updates, removals)
}

/// `dnf5 check-upgrade --json`: `{"upgrades":[{"name","arch","evr","repository"}]}`.
pub fn parse_dnf5_check_upgrade(json: &str) -> Vec<AvailableUpdate> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| v.get("upgrades").and_then(|u| u.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|u| {
            Some(AvailableUpdate {
                name: u.get("name")?.as_str()?.to_string(),
                installed: None,
                available: u.get("evr")?.as_str()?.to_string(),
                repository: u
                    .get("repository")
                    .and_then(|r| r.as_str())
                    .map(str::to_string),
            })
        })
        .collect()
}

fn fill_rpm_installed(updates: &mut [AvailableUpdate]) {
    let names: Vec<&str> = updates
        .iter()
        .map(|u| u.name.as_str())
        .filter(|n| valid_package_name(n))
        .collect();
    if names.is_empty() {
        return;
    }
    let mut args = vec![
        "-q",
        "--queryformat",
        "%{NAME}\\t%|EPOCH?{%{EPOCH}:}:{}|%{VERSION}-%{RELEASE}\\n",
        "--",
    ];
    args.extend(names);
    let Ok(output) = query("rpm", &args) else {
        return;
    };
    for line in output.stdout.lines() {
        if let Some((name, version)) = line.split_once('\t') {
            for update in updates.iter_mut().filter(|u| u.name == name) {
                update.installed.get_or_insert_with(|| version.to_string());
            }
        }
    }
}

/// `zypper -x list-updates`: `<update kind="package" name="…" edition="…" edition-old="…">`
/// elements, each with a `<source … alias="…"/>`.
pub fn parse_zypper_updates(xml: &str) -> Vec<AvailableUpdate> {
    xml.split("<update ")
        .skip(1)
        .filter_map(|element| {
            let tag = &element[..element.find('>')?];
            if crate::repos::xml_attribute(tag, "kind").as_deref() != Some("package") {
                return None;
            }
            let source = element
                .find("<source ")
                .map(|start| &element[start..])
                .and_then(|s| s.find('>').map(|end| &s[..end]));
            Some(AvailableUpdate {
                name: crate::repos::xml_attribute(tag, "name")?,
                installed: crate::repos::xml_attribute(tag, "edition-old"),
                available: crate::repos::xml_attribute(tag, "edition")?,
                repository: source.and_then(|s| crate::repos::xml_attribute(s, "alias")),
            })
        })
        .collect()
}

/// One installed Flatpak application or runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatpakRef {
    pub application: String,
    pub name: String,
    pub version: String,
    pub branch: String,
    pub origin: String,
    /// `user` or `system`.
    pub installation: String,
    pub bytes: Option<u64>,
    pub runtime: bool,
}

const FLATPAK_COLUMNS: &str = "--columns=application,name,version,branch,origin,installation,size";

/// Installed Flatpak applications and runtimes (`flatpak list`), both installations.
pub fn flatpak_list() -> Result<Vec<FlatpakRef>, String> {
    let apps = succeeded(
        "flatpak",
        query("flatpak", &["list", "--app", FLATPAK_COLUMNS])?,
    )?;
    let runtimes = succeeded(
        "flatpak",
        query("flatpak", &["list", "--runtime", FLATPAK_COLUMNS])?,
    )?;
    let mut refs = parse_flatpak_list(&apps, false);
    refs.extend(parse_flatpak_list(&runtimes, true));
    Ok(refs)
}

/// Flatpak prints sizes in SI units (`464.6 MB`).
pub fn parse_si_size(text: &str) -> Option<u64> {
    let (number, unit) = text.trim().split_once(|c: char| c.is_whitespace())?;
    let number: f64 = number.replace(',', ".").parse().ok()?;
    let factor = match unit.trim() {
        "bytes" | "B" => 1.0,
        "kB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((number * factor).round() as u64)
}

pub fn parse_flatpak_list(text: &str, runtime: bool) -> Vec<FlatpakRef> {
    text.lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            (c.len() >= 7 && !c[0].is_empty()).then(|| FlatpakRef {
                application: c[0].to_string(),
                name: c[1].to_string(),
                version: c[2].to_string(),
                branch: c[3].to_string(),
                origin: c[4].to_string(),
                installation: c[5].to_string(),
                bytes: parse_si_size(c[6]),
                runtime,
            })
        })
        .collect()
}

/// One installed snap (`snap list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapPackage {
    pub name: String,
    pub version: String,
    pub revision: String,
    pub tracking: String,
    pub publisher: String,
    pub notes: String,
}

pub fn snap_list() -> Result<Vec<SnapPackage>, String> {
    Ok(parse_snap_list(&succeeded(
        "snap",
        query("snap", &["list", "--color=never", "--unicode=never"])?,
    )?))
}

/// `snap list`: a header line, then `Name Version Rev Tracking Publisher Notes` columns.
pub fn parse_snap_list(text: &str) -> Vec<SnapPackage> {
    text.lines()
        .skip_while(|line| !line.starts_with("Name"))
        .skip(1)
        .filter_map(|line| {
            let c: Vec<&str> = line.split_whitespace().collect();
            (c.len() >= 5).then(|| SnapPackage {
                name: c[0].to_string(),
                version: c[1].to_string(),
                revision: c[2].to_string(),
                tracking: c[3].to_string(),
                publisher: c[4].to_string(),
                notes: c.get(5).map(|s| s.to_string()).unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_pacman_details_parse() {
        // `pacman -Qi bash` on CachyOS, trimmed.
        let text = "Name            : bash\nVersion         : 5.3.20-2\nURL             : https://www.gnu.org/software/bash/bash.html\nLicenses        : GPL-3.0-or-later\nProvides        : sh\nDepends On      : readline  libreadline.so=8-64  glibc  ncurses\nOptional Deps   : bash-completion: for tab completion [installed]\nRequired By     : base  pacman  systemd\nOptional For    : mdadm  openssh\nConflicts With  : None\nPackager        : CachyOS <admin@cachyos.org>\nInstall Date    : Wed Oct 28 16:55:06 2026\nInstall Reason  : Installed as a dependency for another package\n";
        let d = parse_pacman_details(text);
        assert_eq!(d.name, "bash");
        assert_eq!(
            d.depends,
            ["readline", "libreadline.so", "glibc", "ncurses"]
        );
        assert_eq!(d.required_by, ["base", "pacman", "systemd"]);
        assert_eq!(d.optional_for, ["mdadm", "openssh"]);
        assert!(d
            .fields
            .contains(&("Packager", "CachyOS <admin@cachyos.org>".into())));
        assert!(d.fields.contains(&("License", "GPL-3.0-or-later".into())));
        assert!(parse_pacman_details("Required By     : None\n")
            .required_by
            .is_empty());
    }

    #[test]
    fn captured_dpkg_details_parse() {
        // dpkg-query output from an Ubuntu 24.04 container, trimmed.
        let own = "base-files (>= 2.1.12), debianutils (>= 5.6-0.1), libc6 (>= 2.38), libtinfo6 (>= 6)\t\thttp://tiswww.case.edu/php/chet/bash/bashtop.html\tUbuntu Developers <ubuntu-devel-discuss@lists.ubuntu.com>\tshells\n";
        let all = "ii \tbash\tbase-files (>= 2.1.12), debianutils (>= 5.6-0.1), libc6 (>= 2.38)\nii \tman-db\tbsdextrautils, libc6, bash | dash\nrc \tgone\tbash\nii \tpython3\tpython3.12:any (>= 3.12)\n";
        let d = parse_dpkg_details("bash", own, all);
        assert_eq!(
            d.depends,
            ["base-files", "debianutils", "libc6", "libtinfo6"]
        );
        assert_eq!(
            d.required_by,
            ["man-db"],
            "removed (rc) packages do not count"
        );
        assert_eq!(d.fields[0].0, "URL");
        assert_eq!(
            dpkg_relationship_names("python3.12:any (>= 3.12)"),
            ["python3.12"]
        );
    }

    #[test]
    fn captured_rpm_queries_parse() {
        let requires = "/usr/bin/sh\nconfig(bash) = 5.3.15-2.fc45\nfilesystem >= 3\nlibc.so.6()(64bit)\nrpmlib(PayloadIsZstd) <= 5.4.18-1\nrtld(GNU_HASH)\n";
        assert_eq!(
            rpm_capabilities(requires),
            [
                "/usr/bin/sh",
                "filesystem",
                "libc.so.6()(64bit)",
                "rtld(GNU_HASH)"
            ]
        );
        let whatrequires = "ca-certificates\ngnupg2-keyboxd\ngnupg2-keyboxd\nbash\nno package requires nosuchcap\n";
        assert_eq!(
            rpm_names(whatrequires, "bash"),
            ["ca-certificates", "gnupg2-keyboxd"]
        );
    }

    #[test]
    fn captured_update_listings_parse() {
        let pacman = "aurorae 6.8.3-1.1 -> 6.8.4-1.1\nbash 5.3.20-2 -> 5.3.20-3 [ignored]\n";
        let p = parse_pacman_qu(pacman);
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].installed.as_deref(), Some("5.3.20-2"));
        assert_eq!(p[1].available, "5.3.20-3");

        let apt = "NOTE: This is only a simulation!\nInst bsdutils [1:2.39.3-9ubuntu6.6] (1:2.39.3-9ubuntu6.7 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [amd64])\nConf bsdutils (1:2.39.3-9ubuntu6.7 Ubuntu:24.04/noble-updates [amd64])\nInst newdep (2.0 Ubuntu:24.04/noble-updates [amd64])\nRemv oldthing [1.0]\n";
        let (a, removals) = parse_apt_simulation(apt);
        assert_eq!(removals, 1);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].name, "bsdutils");
        assert_eq!(a[0].installed.as_deref(), Some("1:2.39.3-9ubuntu6.6"));
        assert_eq!(a[0].available, "1:2.39.3-9ubuntu6.7");
        assert_eq!(
            a[0].repository.as_deref(),
            Some("Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security")
        );
        assert_eq!(a[1].installed, None, "a newly pulled-in package");

        let dnf = r#"{"upgrades":[{"name":"audit-libs","arch":"x86_64","evr":"4.2.2-2.fc45","repository":"updates"}]}"#;
        let d = parse_dnf5_check_upgrade(dnf);
        assert_eq!(d[0].name, "audit-libs");
        assert_eq!(d[0].available, "4.2.2-2.fc45");
        assert_eq!(d[0].repository.as_deref(), Some("updates"));

        let zypper = r#"<?xml version='1.0'?><stream><update-status version="0.6"><update-list><update kind="package" name="openSUSE-build-key" edition="1.0-69.1" arch="x86_64" edition-old="1.0-68.1"><summary>keys</summary><source url="http://download.opensuse.org/update/tumbleweed/" alias="repo-update"/></update><update kind="patch" name="p" edition="1"></update></update-list></update-status></stream>"#;
        let z = parse_zypper_updates(zypper);
        assert_eq!(z.len(), 1, "patches are not packages");
        assert_eq!(z[0].installed.as_deref(), Some("1.0-68.1"));
        assert_eq!(z[0].repository.as_deref(), Some("repo-update"));
    }

    #[test]
    fn captured_flatpak_and_snap_listings_parse() {
        let flatpak = "org.freedesktop.Platform.GL.default\tMesa\t26.1.8\t24.08\tflathub\tuser\t464.6 MB\norg.freedesktop.Platform.VAAPI.nvidia\tNvidia VAAPI driver\t\t25.08\tflathub\tuser\t163.3 kB\n";
        let refs = parse_flatpak_list(flatpak, true);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].bytes, Some(464_600_000));
        assert_eq!(refs[1].bytes, Some(163_300));
        assert_eq!(refs[1].version, "");
        assert_eq!(parse_si_size("1.0 GB"), Some(1_000_000_000));
        assert_eq!(parse_si_size("12 bytes"), Some(12));
        assert_eq!(parse_si_size("weird"), None);

        let snap = "Name    Version   Rev    Tracking       Publisher   Notes\ncore22  20240111  1122   latest/stable  canonical**  base\nfirefox 124.0-2   3941   latest/stable  mozilla**   -\n";
        let snaps = parse_snap_list(snap);
        assert_eq!(snaps.len(), 2);
        assert_eq!(snaps[0].notes, "base");
        assert_eq!(snaps[1].revision, "3941");
    }
}
