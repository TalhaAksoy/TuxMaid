//! Software repositories each package manager is configured with, read through the manager's own
//! listing where it has one (`pacman-conf`, `dnf5 repo list --json`, `zypper -x lr -d`) and from
//! APT's source files otherwise. Read-only: nothing here downloads metadata or changes a file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::command::{run, CommandSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoManager {
    Pacman,
    Apt,
    Dnf,
    Zypper,
}

impl RepoManager {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Apt => "APT",
            Self::Dnf => "DNF",
            Self::Zypper => "Zypper",
        }
    }
}

/// Whether the manager checks signatures of what it downloads from a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureCheck {
    Required(String),
    Optional(String),
    Disabled(String),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub manager: RepoManager,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub urls: Vec<String>,
    pub signature: SignatureCheck,
    pub priority: Option<i64>,
    pub source_file: Option<PathBuf>,
    /// Shipped by the distribution itself (its own repository files).
    pub distribution: bool,
}

fn pacman_siglevel(text: &str) -> SignatureCheck {
    let text = text.trim();
    if text.is_empty() {
        SignatureCheck::Unknown
    } else if text.contains("Never") {
        SignatureCheck::Disabled(text.to_string())
    } else if text
        .split_whitespace()
        .any(|word| word == "Optional" || word == "PackageOptional")
    {
        // Package signatures optional. `DatabaseOptional` alone (pacman's default) still
        // requires package signatures.
        SignatureCheck::Optional(text.to_string())
    } else {
        SignatureCheck::Required(text.to_string())
    }
}

/// A repository ID TuxMaid passes to a package manager: no globs, no options, no URIs. Zypper
/// would read an all-digit alias as a repository number, so those are refused for it.
pub fn valid_repo_id(manager: RepoManager, id: &str) -> bool {
    let allowed = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '.' | '_' | '-' | '+')
            || (c == ':' && manager == RepoManager::Dnf)
    };
    !id.is_empty()
        && id.len() <= 200
        // `+N`/`-N` are positions to Zypper, and a leading dash is an option to everything.
        && !id.starts_with(['-', '.', '+'])
        && id.chars().all(allowed)
        && !(manager == RepoManager::Zypper && id.chars().all(|c| c.is_ascii_digit()))
}

/// The manager's own command that enables or disables one repository, as program and arguments.
/// DNF 5 records the change in `/etc/dnf/repos.override.d/99-config_manager.repo`; Zypper
/// rewrites the repository's file in `/etc/zypp/repos.d`. APT and pacman have no such command and
/// are left read-only.
pub fn set_enabled_command(
    manager: RepoManager,
    id: &str,
    enabled: bool,
) -> Result<(&'static str, Vec<String>), String> {
    if !valid_repo_id(manager, id) {
        return Err(format!(
            "{id:?} is not a repository ID TuxMaid will pass on"
        ));
    }
    match manager {
        RepoManager::Dnf => Ok((
            "dnf5",
            vec![
                "config-manager".into(),
                "setopt".into(),
                format!("{id}.enabled={}", u8::from(enabled)),
            ],
        )),
        RepoManager::Zypper => Ok((
            "zypper",
            vec![
                "--non-interactive".into(),
                "modifyrepo".into(),
                if enabled { "--enable" } else { "--disable" }.into(),
                id.into(),
            ],
        )),
        RepoManager::Apt | RepoManager::Pacman => Err(format!(
            "{} repositories are read-only in TuxMaid; change them in the distribution's own tool",
            manager.name()
        )),
    }
}

/// Parse `pacman-conf --repo=<name>` blocks joined as `[name]` + their lines, with the global
/// `SigLevel` for repositories that do not set their own.
pub fn parse_pacman_repos(text: &str, global_siglevel: &str) -> Vec<Repository> {
    let mut repos: Vec<Repository> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            repos.push(Repository {
                manager: RepoManager::Pacman,
                id: name.to_string(),
                name: name.to_string(),
                enabled: true,
                urls: Vec::new(),
                signature: pacman_siglevel(global_siglevel),
                priority: None,
                source_file: Some(PathBuf::from("/etc/pacman.conf")),
                distribution: matches!(name, "core" | "extra" | "multilib"),
            });
        } else if let (Some(repo), Some((key, value))) = (repos.last_mut(), line.split_once(" = "))
        {
            match key.trim() {
                "Server" => repo.urls.push(value.trim().to_string()),
                "SigLevel" => repo.signature = pacman_siglevel(value),
                _ => {}
            }
        }
    }
    repos
}

/// Parse APT's deb822 `.sources` stanzas.
pub fn parse_deb822(text: &str, file: &Path) -> Vec<Repository> {
    let mut repos = Vec::new();
    for stanza in text.split("\n\n") {
        let mut fields = std::collections::HashMap::new();
        for line in stanza.lines().filter(|l| !l.trim_start().starts_with('#')) {
            if let Some((key, value)) = line.split_once(':') {
                fields.insert(key.trim().to_lowercase(), value.trim().to_string());
            }
        }
        let Some(uris) = fields.get("uris") else {
            continue;
        };
        let suites = fields.get("suites").cloned().unwrap_or_default();
        let signature = if fields
            .get("trusted")
            .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
        {
            SignatureCheck::Disabled("Trusted: yes".into())
        } else if let Some(key) = fields.get("signed-by") {
            SignatureCheck::Required(format!("Signed-By: {key}"))
        } else {
            SignatureCheck::Required("system keyring".into())
        };
        repos.push(Repository {
            manager: RepoManager::Apt,
            id: format!("{uris} {suites}"),
            name: format!("{uris} {suites}"),
            enabled: !fields
                .get("enabled")
                .is_some_and(|v| v.eq_ignore_ascii_case("no")),
            urls: uris.split_whitespace().map(str::to_string).collect(),
            signature,
            priority: None,
            source_file: Some(file.to_path_buf()),
            distribution: file.ends_with("ubuntu.sources") || file.ends_with("debian.sources"),
        });
    }
    repos
}

/// Parse APT's one-line `sources.list` format. A commented `deb` line is a disabled source.
pub fn parse_one_line_sources(text: &str, file: &Path) -> Vec<Repository> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let (enabled, body) = match trimmed.strip_prefix('#') {
                Some(rest) => (false, rest.trim()),
                None => (true, trimmed),
            };
            let rest = body
                .strip_prefix("deb-src ")
                .or_else(|| body.strip_prefix("deb "))?;
            let (options, rest) = match rest.trim().strip_prefix('[') {
                Some(after) => {
                    let (options, rest) = after.split_once(']')?;
                    (options.to_string(), rest.trim())
                }
                None => (String::new(), rest.trim()),
            };
            let mut parts = rest.split_whitespace();
            let uri = parts.next()?.to_string();
            let suite = parts.next().unwrap_or("").to_string();
            let signature = if options.contains("trusted=yes") {
                SignatureCheck::Disabled("trusted=yes".into())
            } else if let Some(key) = options
                .split_whitespace()
                .find_map(|o| o.strip_prefix("signed-by="))
            {
                SignatureCheck::Required(format!("signed-by={key}"))
            } else {
                SignatureCheck::Required("system keyring".into())
            };
            Some(Repository {
                manager: RepoManager::Apt,
                id: format!("{uri} {suite}"),
                name: format!("{uri} {suite}"),
                enabled,
                urls: vec![uri],
                signature,
                priority: None,
                source_file: Some(file.to_path_buf()),
                distribution: file.ends_with("sources.list"),
            })
        })
        .collect()
}

/// Parse `.repo` INI files of DNF and Zypper.
pub fn parse_ini_repos(text: &str, file: &Path, manager: RepoManager) -> Vec<Repository> {
    let mut repos: Vec<Repository> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(id) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            repos.push(Repository {
                manager,
                id: id.to_string(),
                name: id.to_string(),
                enabled: true,
                urls: Vec::new(),
                signature: SignatureCheck::Required("gpgcheck default".into()),
                priority: None,
                source_file: Some(file.to_path_buf()),
                distribution: file.starts_with("/usr/share/dnf5/repos.d"),
            });
        } else if let (Some(repo), Some((key, value))) = (repos.last_mut(), line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "name" => repo.name = value.to_string(),
                "enabled" => repo.enabled = value == "1" || value.eq_ignore_ascii_case("true"),
                "baseurl" | "metalink" | "mirrorlist" => repo.urls.push(value.to_string()),
                "gpgcheck" | "pkg_gpgcheck"
                    if ["0", "false", "no", "off"]
                        .iter()
                        .any(|off| value.eq_ignore_ascii_case(off)) =>
                {
                    repo.signature = SignatureCheck::Disabled(format!("{}={value}", key.trim()));
                }
                "priority" => repo.priority = value.parse().ok(),
                _ => {}
            }
        }
    }
    repos
}

/// `dnf5 repo list --all --json`: the enabled state DNF actually uses (it applies overrides).
pub fn parse_dnf5_repo_list(json: &str) -> Vec<(String, bool)> {
    serde_json::from_str::<Vec<serde_json::Value>>(json)
        .unwrap_or_default()
        .iter()
        .filter_map(|repo| {
            Some((
                repo.get("id")?.as_str()?.to_string(),
                repo.get("is_enabled")?.as_bool()?,
            ))
        })
        .collect()
}

/// The value of attribute `name` in an XML start tag. The attribute must follow whitespace, so
/// `name` never matches inside `filename` or `edition-old`.
pub(crate) fn xml_attribute(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag
        .match_indices(&needle)
        .find(|(at, _)| *at == 0 || tag[..*at].ends_with(char::is_whitespace))?
        .0
        + needle.len();
    let end = start + tag[start..].find('"')?;
    Some(
        tag[start..end]
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">"),
    )
}

/// `zypper -x lr -d`: one `<repo …>` element per repository with its `<url>`.
pub fn parse_zypper_repos(xml: &str) -> Vec<Repository> {
    let mut repos = Vec::new();
    for chunk in xml.split("<repo ").skip(1) {
        let Some(tag_end) = chunk.find('>') else {
            continue;
        };
        let tag = &chunk[..tag_end];
        let Some(alias) = xml_attribute(tag, "alias") else {
            continue;
        };
        let url = chunk
            .split("<url>")
            .nth(1)
            .and_then(|rest| rest.split("</url>").next())
            .map(|u| u.replace("&amp;", "&"));
        // Zypper reports the effective values (`gpgcheck`, `pkg_gpgcheck`) and the file's own
        // (`raw_gpgcheck`, `raw_pkg_gpgcheck`). TuxMaid fails closed: if any of them turns
        // package signature checks off, the repository counts as unsigned, even where Zypper's
        // effective value still reads 1 (it was seen so only on a never-refreshed repository).
        let off = |attribute: &str| xml_attribute(tag, attribute).as_deref() == Some("0");
        let gpg = if off("gpgcheck") { "0" } else { "1" };
        let pkg_gpg = if off("pkg_gpgcheck") || off("raw_pkg_gpgcheck") || off("raw_gpgcheck") {
            "0"
        } else {
            "1"
        };
        repos.push(Repository {
            manager: RepoManager::Zypper,
            name: xml_attribute(tag, "name").unwrap_or_else(|| alias.clone()),
            enabled: xml_attribute(tag, "enabled").as_deref() == Some("1"),
            urls: url.into_iter().collect(),
            signature: if gpg == "0" {
                SignatureCheck::Disabled("gpgcheck=0".into())
            } else if pkg_gpg == "0" {
                SignatureCheck::Disabled("pkg_gpgcheck=0".into())
            } else {
                SignatureCheck::Required("gpgcheck=1".into())
            },
            priority: xml_attribute(tag, "priority").and_then(|p| p.parse().ok()),
            source_file: Some(PathBuf::from(format!("/etc/zypp/repos.d/{alias}.repo"))),
            distribution: alias.starts_with("repo-") || alias.starts_with("openSUSE"),
            id: alias,
        });
    }
    repos
}

fn command_output(program: &str, args: &[&str]) -> Result<String, String> {
    let spec = CommandSpec::system(program)
        .ok_or_else(|| format!("{program} is not installed"))?
        .args(args)
        .timeout(Duration::from_secs(60))
        .output_limit(8 * 1024 * 1024);
    let output = run(&spec).map_err(|e| e.to_string())?;
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(output.stderr.trim().to_string())
    }
}

fn files_in(dir: &str, extension: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == extension))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Each detected manager with its repositories, or why they could not be read.
pub type RepositoryListing = Vec<(RepoManager, Result<Vec<Repository>, String>)>;

/// Every repository of the package managers present, read without network access.
pub fn read_repositories() -> RepositoryListing {
    let mut out = Vec::new();
    if crate::command::find_program("pacman-conf").is_some() {
        let result = command_output("pacman-conf", &["--repo-list"]).and_then(|list| {
            let global = command_output("pacman-conf", &["SigLevel"]).unwrap_or_default();
            let mut text = String::new();
            for repo in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
                text.push_str(&format!("[{repo}]\n"));
                text.push_str(&command_output(
                    "pacman-conf",
                    &[&format!("--repo={repo}")],
                )?);
            }
            Ok(parse_pacman_repos(&text, &global.replace('\n', " ")))
        });
        out.push((RepoManager::Pacman, result));
    }
    if Path::new("/etc/apt").is_dir() && crate::command::find_program("apt-get").is_some() {
        let mut repos = Vec::new();
        if let Ok(text) = std::fs::read_to_string("/etc/apt/sources.list") {
            repos.extend(parse_one_line_sources(
                &text,
                Path::new("/etc/apt/sources.list"),
            ));
        }
        for file in files_in("/etc/apt/sources.list.d", "list") {
            if let Ok(text) = std::fs::read_to_string(&file) {
                repos.extend(parse_one_line_sources(&text, &file));
            }
        }
        for file in files_in("/etc/apt/sources.list.d", "sources") {
            if let Ok(text) = std::fs::read_to_string(&file) {
                repos.extend(parse_deb822(&text, &file));
            }
        }
        out.push((RepoManager::Apt, Ok(repos)));
    }
    if crate::command::find_program("dnf5").is_some() {
        let mut repos = Vec::new();
        for dir in [
            "/etc/yum.repos.d",
            "/etc/distro.repos.d",
            "/usr/share/dnf5/repos.d",
        ] {
            for file in files_in(dir, "repo") {
                if let Ok(text) = std::fs::read_to_string(&file) {
                    repos.extend(parse_ini_repos(&text, &file, RepoManager::Dnf));
                }
            }
        }
        // DNF applies overrides on top of the files; its own listing has the final state.
        if let Ok(json) = command_output("dnf5", &["repo", "list", "--all", "--json", "-C"]) {
            for (id, enabled) in parse_dnf5_repo_list(&json) {
                if let Some(repo) = repos.iter_mut().find(|r| r.id == id) {
                    repo.enabled = enabled;
                }
            }
        }
        out.push((RepoManager::Dnf, Ok(repos)));
    }
    if crate::command::find_program("zypper").is_some() {
        out.push((
            RepoManager::Zypper,
            command_output("zypper", &["-x", "lr", "-d"]).map(|xml| parse_zypper_repos(&xml)),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/repos/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn repository_ids_never_carry_globs_options_or_uris() {
        assert!(valid_repo_id(RepoManager::Dnf, "updates-testing"));
        assert!(valid_repo_id(
            RepoManager::Dnf,
            "copr:copr.fedorainfracloud.org:owner:project"
        ));
        assert!(valid_repo_id(RepoManager::Zypper, "repo-oss"));
        for bad in [
            "", "-y", "updates*", "fedora?", "[a]", "a b", "a/b", "http://x", ".hidden",
        ] {
            assert!(!valid_repo_id(RepoManager::Dnf, bad), "{bad:?}");
            assert!(!valid_repo_id(RepoManager::Zypper, bad), "{bad:?}");
        }
        assert!(
            !valid_repo_id(RepoManager::Zypper, "3"),
            "a number selects by position"
        );
        assert!(!valid_repo_id(RepoManager::Zypper, "cd:x"));
        assert!(
            !valid_repo_id(RepoManager::Zypper, "+1"),
            "+N is a position too"
        );
        assert!(matches!(
            parse_ini_repos(
                "[tno]\nenabled=0\ngpgcheck=no\n",
                Path::new("/x.repo"),
                RepoManager::Dnf
            )[0]
            .signature,
            SignatureCheck::Disabled(_)
        ));
        assert_eq!(
            set_enabled_command(RepoManager::Dnf, "copr:a.b:c:d", false).unwrap(),
            (
                "dnf5",
                vec![
                    "config-manager".to_string(),
                    "setopt".to_string(),
                    "copr:a.b:c:d.enabled=0".to_string()
                ]
            )
        );
        assert_eq!(
            set_enabled_command(RepoManager::Zypper, "repo-oss", true)
                .unwrap()
                .1,
            ["--non-interactive", "modifyrepo", "--enable", "repo-oss"]
        );
        assert!(set_enabled_command(RepoManager::Apt, "x", true).is_err());
        assert!(set_enabled_command(RepoManager::Pacman, "core", false).is_err());
    }

    #[test]
    fn captured_pacman_configuration_parses() {
        let global = "PackageRequired PackageTrustedOnly DatabaseOptional DatabaseTrustedOnly";
        let repos = parse_pacman_repos(&fixture("pacman_conf.txt"), global);
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].id, "core");
        assert_eq!(repos[0].urls.len(), 2);
        assert!(matches!(repos[0].signature, SignatureCheck::Required(_)));
        assert!(repos[0].distribution);
        assert!(matches!(
            pacman_siglevel("Never"),
            SignatureCheck::Disabled(_)
        ));
        assert!(matches!(
            pacman_siglevel("Optional TrustAll"),
            SignatureCheck::Optional(_)
        ));
        assert!(matches!(
            pacman_siglevel("PackageOptional DatabaseOptional"),
            SignatureCheck::Optional(_)
        ));
        assert!(matches!(
            pacman_siglevel("PackageRequired DatabaseOptional"),
            SignatureCheck::Required(_)
        ));
    }

    #[test]
    fn captured_ubuntu_sources_parse() {
        let repos = parse_deb822(
            &fixture("ubuntu.sources"),
            Path::new("/etc/apt/sources.list.d/ubuntu.sources"),
        );
        assert_eq!(repos.len(), 2);
        assert!(repos.iter().all(|r| r.enabled && r.distribution));
        assert!(
            matches!(&repos[0].signature, SignatureCheck::Required(k) if k.contains("ubuntu-archive-keyring"))
        );
        let trusted = parse_deb822(
            "Types: deb\nURIs: http://x/\nSuites: s\nTrusted: yes\nEnabled: no\n",
            Path::new("/etc/apt/sources.list.d/x.sources"),
        );
        assert!(matches!(trusted[0].signature, SignatureCheck::Disabled(_)));
        assert!(!trusted[0].enabled);
    }

    #[test]
    fn one_line_sources_parse_including_disabled_and_trusted() {
        let text = "deb [signed-by=/k.gpg] http://a/ stable main\n# deb http://b/ old main\ndeb [trusted=yes] http://c/ x main\n";
        let repos = parse_one_line_sources(text, Path::new("/etc/apt/sources.list.d/x.list"));
        assert_eq!(repos.len(), 3);
        assert!(repos[0].enabled && !repos[1].enabled);
        assert!(matches!(repos[2].signature, SignatureCheck::Disabled(_)));
    }

    #[test]
    fn captured_fedora_repo_and_dnf5_listing_parse() {
        let repos = parse_ini_repos(
            &fixture("fedora.repo"),
            Path::new("/usr/share/dnf5/repos.d/fedora.repo"),
            RepoManager::Dnf,
        );
        let fedora = repos.iter().find(|r| r.id == "fedora").unwrap();
        assert!(fedora.enabled && fedora.distribution);
        assert!(fedora.urls[0].starts_with("https://mirrors.fedoraproject.org/metalink"));
        assert!(matches!(fedora.signature, SignatureCheck::Required(_)));
        let listing = parse_dnf5_repo_list(&fixture("dnf5_repo_list.json"));
        assert!(listing.contains(&("updates".to_string(), true)));
        assert!(listing
            .iter()
            .any(|(id, enabled)| id.ends_with("-source") && !enabled));
    }

    #[test]
    fn captured_zypper_listing_parses() {
        let repos = parse_zypper_repos(&fixture("zypper_lr.xml"));
        assert_eq!(repos.len(), 6);
        let oss = repos.iter().find(|r| r.id == "repo-oss").unwrap();
        assert!(oss.enabled && oss.distribution);
        assert_eq!(oss.priority, Some(99));
        assert!(oss.urls[0].starts_with("http://download.opensuse.org/tumbleweed/repo/oss"));
        assert!(!repos.iter().find(|r| r.id == "repo-debug").unwrap().enabled);
    }

    /// Lines as `zypper -x lr -d` printed them in the openSUSE Tumbleweed VM (zypper 1.14.102):
    /// the effective values, and the file's own as `raw_*`.
    #[test]
    fn effective_package_signature_checks_decide() {
        let xml = r#"<repo-list>
<repo alias="signed" name="S" priority="99" enabled="0" autorefresh="0" gpgcheck="1" repo_gpgcheck="1" pkg_gpgcheck="1" raw_gpgcheck="1"><url>file:///x</url></repo>
<repo alias="raw-pkg-off" name="P" priority="99" enabled="0" autorefresh="0" gpgcheck="1" repo_gpgcheck="1" pkg_gpgcheck="1" raw_gpgcheck="1" raw_pkg_gpgcheck="0"><url>file:///x</url></repo>
<repo alias="unsigned" name="U" priority="99" enabled="0" autorefresh="0" gpgcheck="0" repo_gpgcheck="0" pkg_gpgcheck="0" raw_gpgcheck="0"><url>file:///x</url></repo>
<repo alias="pkg-off" name="Q" priority="99" enabled="0" autorefresh="0" gpgcheck="1" repo_gpgcheck="1" pkg_gpgcheck="0"><url>file:///x</url></repo>
</repo-list>"#;
        let repos = parse_zypper_repos(xml);
        let check = |id: &str| repos.iter().find(|r| r.id == id).unwrap().signature.clone();
        assert!(matches!(check("signed"), SignatureCheck::Required(_)));
        // Zypper reported effective pkg_gpgcheck=1 here, but the file turns it off: refused.
        assert!(matches!(check("raw-pkg-off"), SignatureCheck::Disabled(_)));
        assert!(matches!(check("unsigned"), SignatureCheck::Disabled(_)));
        assert!(matches!(check("pkg-off"), SignatureCheck::Disabled(_)));
    }
}

#[cfg(test)]
mod host_tests {
    #[test]
    #[ignore = "reads the host's repository configuration; run with --ignored"]
    fn the_hosts_repositories_are_listed() {
        let all = super::read_repositories();
        assert!(!all.is_empty(), "no package manager found");
        for (manager, result) in all {
            let repos = result.unwrap_or_else(|e| panic!("{}: {e}", manager.name()));
            assert!(!repos.is_empty());
            for repo in &repos {
                println!(
                    "{} {} enabled={} urls={} signature={:?}",
                    manager.name(),
                    repo.id,
                    repo.enabled,
                    repo.urls.len(),
                    repo.signature
                );
            }
        }
    }
}
