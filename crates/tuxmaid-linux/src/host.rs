//! Host identity and capability detection.
//!
//! TuxMaid decides what to offer from what the host can actually do — a running systemd, an
//! installed package manager, a tool binary, a sandbox — and never from the distribution name
//! alone. The distribution identity is shown to the user and used only as a hint.

use std::collections::HashMap;
use std::ffi::CStr;
use std::path::Path;

use crate::command::find_program;

/// The fields of `os-release(5)` TuxMaid uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OsRelease {
    pub id: String,
    pub id_like: Vec<String>,
    pub name: String,
    pub pretty_name: String,
    pub version_id: Option<String>,
}

impl OsRelease {
    /// Whether this distribution is `id` or declares itself like it.
    pub fn is_like(&self, id: &str) -> bool {
        self.id == id || self.id_like.iter().any(|like| like == id)
    }

    pub fn display_name(&self) -> &str {
        if !self.pretty_name.is_empty() {
            &self.pretty_name
        } else if !self.name.is_empty() {
            &self.name
        } else {
            "Linux"
        }
    }
}

/// Parse an `os-release` file: `KEY=value` lines with optional shell-style quoting.
pub fn parse_os_release(contents: &str) -> OsRelease {
    let mut values: HashMap<String, String> = HashMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        values.insert(key.trim().to_string(), unquote(raw.trim()));
    }
    let get = |k: &str| values.get(k).cloned().unwrap_or_default();
    OsRelease {
        id: get("ID"),
        id_like: get("ID_LIKE")
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        name: get("NAME"),
        pretty_name: get("PRETTY_NAME"),
        version_id: values.get("VERSION_ID").cloned(),
    }
}

fn unquote(raw: &str) -> String {
    let stripped = if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        &raw[1..raw.len() - 1]
    } else {
        raw
    };
    let mut out = String::with_capacity(stripped.len());
    let mut chars = stripped.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn read_os_release() -> OsRelease {
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(contents) = std::fs::read_to_string(path) {
            return parse_os_release(&contents);
        }
    }
    OsRelease::default()
}

/// Kernel and host names from `uname(2)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KernelIdentity {
    pub sysname: String,
    pub release: String,
    pub machine: String,
    pub hostname: String,
}

pub fn kernel_identity() -> KernelIdentity {
    // SAFETY: uname fills a zeroed struct it is given.
    let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut uts) } != 0 {
        return KernelIdentity::default();
    }
    let field = |raw: &[libc::c_char]| {
        // SAFETY: uname NUL-terminates every field.
        unsafe { CStr::from_ptr(raw.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    KernelIdentity {
        sysname: field(&uts.sysname),
        release: field(&uts.release),
        machine: field(&uts.machine),
        hostname: field(&uts.nodename),
    }
}

/// Graphical session as reported by the session environment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfo {
    /// `XDG_CURRENT_DESKTOP`, e.g. `KDE`, `GNOME`, `ubuntu:GNOME`.
    pub desktop: Option<String>,
    /// `wayland`, `x11`, `tty` or unknown.
    pub session_type: Option<String>,
}

impl SessionInfo {
    pub fn from_env() -> Self {
        let non_empty = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
        let session_type = non_empty("XDG_SESSION_TYPE").or_else(|| {
            if non_empty("WAYLAND_DISPLAY").is_some() {
                Some("wayland".into())
            } else if non_empty("DISPLAY").is_some() {
                Some("x11".into())
            } else {
                None
            }
        });
        Self {
            desktop: non_empty("XDG_CURRENT_DESKTOP").or_else(|| non_empty("DESKTOP_SESSION")),
            session_type,
        }
    }

    pub fn is_kde(&self) -> bool {
        self.desktop
            .as_deref()
            .is_some_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("KDE")))
    }

    pub fn is_gnome(&self) -> bool {
        self.desktop
            .as_deref()
            .is_some_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("GNOME")))
    }
}

/// The sandbox TuxMaid runs in, if any. A sandboxed build cannot manage the host and must say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sandbox {
    None,
    Flatpak,
    Snap,
}

pub fn detect_sandbox() -> Sandbox {
    if Path::new("/.flatpak-info").exists() {
        Sandbox::Flatpak
    } else if std::env::var_os("SNAP").is_some() && std::env::var_os("SNAP_NAME").is_some() {
        Sandbox::Snap
    } else {
        Sandbox::None
    }
}

/// What this host can do, detected from running services and installed tools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// systemd is the running init (`/run/systemd/system` exists).
    pub systemd: bool,
    pub pacman: bool,
    pub apt: bool,
    pub dnf: bool,
    pub zypper: bool,
    pub flatpak: bool,
    pub snap: bool,
    pub smartctl: bool,
    pub nvidia_smi: bool,
    pub btrfs_tools: bool,
    pub snapper: bool,
    pub timeshift: bool,
    pub journalctl: bool,
    pub pkexec: bool,
    pub sandboxed: bool,
}

impl Capabilities {
    pub fn detect() -> Self {
        let has = |name: &str| find_program(name).is_some();
        Self {
            systemd: Path::new("/run/systemd/system").is_dir(),
            pacman: has("pacman"),
            apt: has("apt-get") && has("dpkg-query"),
            dnf: has("dnf") || has("dnf5"),
            zypper: has("zypper"),
            flatpak: has("flatpak"),
            snap: has("snap"),
            smartctl: has("smartctl"),
            nvidia_smi: has("nvidia-smi"),
            btrfs_tools: has("btrfs"),
            snapper: has("snapper"),
            timeshift: has("timeshift"),
            journalctl: has("journalctl"),
            pkexec: has("pkexec"),
            sandboxed: detect_sandbox() != Sandbox::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_parses_quotes_and_id_like() {
        let text = "NAME=\"CachyOS Linux\"\nPRETTY_NAME=\"CachyOS\"\nID=cachyos\nID_LIKE=arch\n# comment\nVERSION_ID='1.0'\n";
        let release = parse_os_release(text);
        assert_eq!(release.id, "cachyos");
        assert!(release.is_like("arch"));
        assert!(!release.is_like("debian"));
        assert_eq!(release.display_name(), "CachyOS");
        assert_eq!(release.version_id.as_deref(), Some("1.0"));
    }

    #[test]
    fn ubuntu_is_like_debian() {
        let text = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\nID_LIKE=debian\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n";
        let release = parse_os_release(text);
        assert!(release.is_like("debian"));
        assert_eq!(release.display_name(), "Ubuntu 24.04.1 LTS");
    }

    #[test]
    fn opensuse_id_like_lists_several_bases() {
        let text =
            "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
        let release = parse_os_release(text);
        assert!(release.is_like("suse"));
        assert!(release.is_like("opensuse"));
    }

    #[test]
    fn kernel_identity_is_linux() {
        let kernel = kernel_identity();
        assert_eq!(kernel.sysname, "Linux");
        assert!(!kernel.release.is_empty());
    }

    #[test]
    fn session_desktop_matching_handles_colon_lists() {
        let session = SessionInfo {
            desktop: Some("ubuntu:GNOME".into()),
            session_type: Some("wayland".into()),
        };
        assert!(session.is_gnome());
        assert!(!session.is_kde());
    }
}
