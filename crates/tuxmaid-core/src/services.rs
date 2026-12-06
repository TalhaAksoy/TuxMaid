//! Policy for systemd service operations.
//!
//! Every start, stop, restart, enable or disable is a reviewed operation. Units that the session
//! or the system cannot run without are refused outright; units whose interruption can cut the
//! network, end the login or display session, detach storage or affect booting need an explicit
//! opt-in that names the consequence. Nothing is ever stopped or disabled automatically.

use tuxmaid_linux::systemd::{Scope, UnitAction, UnitDetails};

/// What interrupting a unit can disrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disruption {
    Networking,
    Login,
    Display,
    Storage,
    Boot,
}

impl Disruption {
    /// Catalogue key of the consequence sentence the user confirms.
    pub fn opt_in_key(self) -> &'static str {
        match self {
            Self::Networking => OPT_IN_NETWORKING,
            Self::Login => OPT_IN_LOGIN,
            Self::Display => OPT_IN_DISPLAY,
            Self::Storage => OPT_IN_STORAGE,
            Self::Boot => OPT_IN_BOOT,
        }
    }
}

pub const OPT_IN_NETWORKING: &str =
    "I understand this can disconnect the network, including remote sessions.";
pub const OPT_IN_LOGIN: &str = "I understand this can end logins or prevent new ones.";
pub const OPT_IN_DISPLAY: &str = "I understand this can end the graphical session immediately.";
pub const OPT_IN_STORAGE: &str = "I understand this can detach or stop managing disks and volumes.";
pub const OPT_IN_BOOT: &str = "I understand this can change how the system boots.";

/// How a unit is treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceProtection {
    /// Never stopped, restarted or disabled by TuxMaid.
    Essential(&'static str),
    /// Allowed after an explicit opt-in that names the consequence.
    Disruptive(Disruption),
    /// Ordinary unit.
    Normal,
}

fn base_name(unit: &str) -> &str {
    let stem = unit
        .strip_suffix(".service")
        .or_else(|| unit.strip_suffix(".timer"))
        .unwrap_or(unit);
    stem.split('@').next().unwrap_or(stem)
}

/// Classify a unit by name and scope.
pub fn protection(scope: Scope, unit: &str) -> ServiceProtection {
    let name = base_name(unit);
    let essential_reason = match scope {
        Scope::System => match name {
            "dbus" | "dbus-broker" => Some("system message bus"),
            "systemd-journald" | "systemd-udevd" | "systemd-logind" => Some("core systemd service"),
            "polkit" => Some("authorization service"),
            "user" | "user-runtime-dir" => Some("user session manager"),
            "systemd-tmpfiles-setup" | "systemd-remount-fs" | "systemd-fsck" => {
                Some("early boot service")
            }
            "emergency" | "rescue" => Some(RECOVERY_SERVICE),
            _ if name.starts_with("systemd-") && name.ends_with("-setup") => {
                Some("early boot service")
            }
            _ => None,
        },
        Scope::User => match name {
            "dbus" | "dbus-broker" => Some("session message bus"),
            "plasma-plasmashell"
            | "plasma-kwin_wayland"
            | "plasma-kwin_x11"
            | "plasma-ksmserver"
            | "gnome-shell-wayland"
            | "gnome-shell-x11"
            | "gnome-session-manager" => Some("desktop session"),
            "pipewire" | "pipewire-pulse" | "wireplumber" => Some("audio and screen sharing"),
            "xdg-desktop-portal" | "xdg-document-portal" | "xdg-permission-store" => {
                Some("desktop portal")
            }
            "gpg-agent" | "ssh-agent" | "gnome-keyring-daemon" => Some("credential agent"),
            // GNOME 40 and later, uwsm-managed compositors, and Plasma 6 session services.
            "org.gnome.Shell"
            | "wayland-wm"
            | "wayland-session-bindpid"
            | "plasma-kded6"
            | "plasma-kded" => Some("desktop session"),
            "at-spi-dbus-bus" => Some("accessibility bus"),
            _ if name.contains("polkit") => Some("authorization agent"),
            _ if name.contains("kwalletd") || name.contains("ksecretd") => Some("credential agent"),
            _ if name.starts_with("xdg-desktop-portal")
                || name.starts_with("plasma-xdg-desktop-portal") =>
            {
                Some("desktop portal")
            }
            _ => None,
        },
    };
    if let Some(reason) = essential_reason {
        return ServiceProtection::Essential(reason);
    }
    if scope == Scope::User {
        return ServiceProtection::Normal;
    }
    let disruption = match name {
        "NetworkManager" | "systemd-networkd" | "systemd-resolved" | "wpa_supplicant" | "iwd"
        | "connman" | "dhcpcd" | "sshd" | "ssh" | "firewalld" | "nftables" | "iptables" | "ufw"
        | "tailscaled" | "wg-quick" | "openvpn" | "avahi-daemon" => Some(Disruption::Networking),
        "sddm" | "gdm" | "gdm3" | "lightdm" | "display-manager" | "greetd" | "ly" => {
            Some(Disruption::Display)
        }
        "accounts-daemon" | "systemd-homed" | "getty" | "serial-getty" => Some(Disruption::Login),
        "udisks2" | "lvm2-monitor" | "mdmonitor" | "multipathd" | "iscsid" | "zfs-mount"
        | "zfs-import-cache" | "nfs-server" | "smb" | "nmb" | "rpcbind" | "snapper-cleanup"
        | "snapper-timeline" => Some(Disruption::Storage),
        "systemd-boot-update"
        | "grub-btrfsd"
        | "plymouth-quit"
        | "mkinitcpio-generate"
        | "dracut-shutdown" => Some(Disruption::Boot),
        _ => None,
    };
    match disruption {
        Some(d) => ServiceProtection::Disruptive(d),
        None => ServiceProtection::Normal,
    }
}

/// Whether `action` makes sense for the unit's current state. A plan is never built for an action
/// systemd would treat as a no-op or that the unit refuses.
pub fn action_applies(details: &UnitDetails, action: UnitAction) -> Result<(), String> {
    let active = matches!(
        details.active_state.as_str(),
        "active" | "activating" | "reloading"
    );
    match action {
        UnitAction::Start if active => Err("the unit is already running".into()),
        UnitAction::Start if details.refuse_manual_start => {
            Err("the unit refuses manual start".into())
        }
        UnitAction::Stop | UnitAction::Restart if details.refuse_manual_stop => {
            Err("the unit refuses manual stop".into())
        }
        UnitAction::Stop if !active => Err("the unit is not running".into()),
        UnitAction::Enable if details.unit_file_state != "disabled" => Err(format!(
            "only a disabled unit can be enabled (state: {})",
            details.unit_file_state
        )),
        UnitAction::Disable if details.unit_file_state != "enabled" => Err(format!(
            "only an enabled unit can be disabled (state: {})",
            details.unit_file_state
        )),
        _ if details.load_state != "loaded" => {
            Err(format!("the unit is not loaded ({})", details.load_state))
        }
        _ => Ok(()),
    }
}

/// Whether TuxMaid may perform `action` on the unit at all, before any state check.
pub fn action_allowed(
    scope: Scope,
    unit: &str,
    action: UnitAction,
) -> Result<ServiceProtection, String> {
    if !tuxmaid_linux::systemd::valid_mutable_unit_name(unit) {
        return Err(format!("{unit} is not a single service or timer unit"));
    }
    let protection = protection(scope, unit);
    if let ServiceProtection::Essential(reason) = protection {
        // Starting an essential unit that is down cannot disrupt anything; every other verb can.
        if action != UnitAction::Start && action != UnitAction::Enable {
            return Err(format!(
                "{unit} is protected ({reason}) and is never {}ed by TuxMaid",
                action.name()
            ));
        }
    }
    Ok(protection)
}

/// One service or timer as the Services view lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceRow {
    pub name: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    /// Enablement from the unit file (`enabled`, `disabled`, `static`, …), when there is one.
    pub file_state: Option<String>,
    pub protection: ServiceProtection,
}

impl ServiceRow {
    pub fn is_active(&self) -> bool {
        matches!(
            self.active_state.as_str(),
            "active" | "activating" | "reloading"
        )
    }
}

/// Merge loaded units with installed unit files: a disabled, stopped service is not loaded and
/// appears only in the unit-file list, yet the user must still see (and be able to start) it.
pub fn merge_rows(
    scope: Scope,
    units: &[tuxmaid_linux::systemd::UnitSummary],
    files: &[tuxmaid_linux::systemd::UnitFile],
) -> Vec<ServiceRow> {
    use std::collections::BTreeMap;
    let relevant = |name: &str| name.ends_with(".service") || name.ends_with(".timer");
    let mut rows: BTreeMap<String, ServiceRow> = BTreeMap::new();
    for file in files.iter().filter(|f| relevant(&f.name)) {
        // Template files (`foo@.service`) are not runnable units themselves.
        if file.name.contains("@.") {
            continue;
        }
        rows.insert(
            file.name.clone(),
            ServiceRow {
                name: file.name.clone(),
                description: String::new(),
                load_state: "not-loaded".into(),
                active_state: "inactive".into(),
                sub_state: "dead".into(),
                file_state: Some(file.state.clone()),
                protection: protection(scope, &file.name),
            },
        );
    }
    for unit in units.iter().filter(|u| relevant(&u.name)) {
        let entry = rows.entry(unit.name.clone()).or_insert_with(|| ServiceRow {
            name: unit.name.clone(),
            description: String::new(),
            load_state: String::new(),
            active_state: String::new(),
            sub_state: String::new(),
            file_state: None,
            protection: protection(scope, &unit.name),
        });
        entry.description = unit.description.clone();
        entry.load_state = unit.load_state.clone();
        entry.active_state = unit.active_state.clone();
        entry.sub_state = unit.sub_state.clone();
    }
    rows.into_values().collect()
}

/// Every service and timer of one systemd instance.
pub fn list(scope: Scope) -> Result<Vec<ServiceRow>, String> {
    if !tuxmaid_linux::systemd::available() {
        return Err("systemd is not the running init system on this host".into());
    }
    let units = tuxmaid_linux::systemd::list_units(scope)?;
    let files = tuxmaid_linux::systemd::list_unit_files(scope)?;
    Ok(merge_rows(scope, &units, &files))
}

const RECOVERY_SERVICE: &str = "recovery service";

fn rank(protection: ServiceProtection) -> u8 {
    match protection {
        ServiceProtection::Essential(_) => 2,
        ServiceProtection::Disruptive(_) => 1,
        ServiceProtection::Normal => 0,
    }
}

/// The protection of the unit as systemd resolves it: the strongest over the requested name, the
/// unit's id and each of its aliases. Stopping `pipewire-session-manager.service` stops
/// `wireplumber.service`, so the alias is as protected as the unit.
pub fn resolved_protection(
    scope: Scope,
    requested: &str,
    details: &UnitDetails,
) -> ServiceProtection {
    std::iter::once(requested)
        .chain(std::iter::once(details.id.as_str()))
        .chain(details.names.iter().map(String::as_str))
        .filter(|name| !name.is_empty())
        .map(|name| protection(scope, name))
        .max_by_key(|protection| rank(*protection))
        .unwrap_or(ServiceProtection::Normal)
}

/// A unit that ends the user manager, reboots, powers off or halts when it stops, fails, hits its
/// start limit or times out (`systemd-exit`, `systemd-reboot`, `systemd-poweroff`, …). Starting
/// such a unit is the shutdown itself, and stopping it can trigger the same action. A value
/// systemd did not report is not assumed to be harmless.
pub fn terminating_action(details: &UnitDetails) -> Option<String> {
    [
        ("SuccessAction", &details.success_action),
        ("FailureAction", &details.failure_action),
        ("StartLimitAction", &details.start_limit_action),
        ("JobTimeoutAction", &details.job_timeout_action),
    ]
    .into_iter()
    .find(|(_, value)| value.as_str() != "none")
    .map(|(key, value)| {
        if value.is_empty() {
            format!("{key}= could not be read")
        } else {
            format!("{key}={value}")
        }
    })
}

/// Every rule that decides whether `action` may be reviewed for `requested`, judged on the unit
/// systemd resolves it to. Used when the review is staged and again right before execution.
pub fn review_action(
    scope: Scope,
    requested: &str,
    action: UnitAction,
    details: &UnitDetails,
) -> Result<ServiceProtection, String> {
    if !tuxmaid_linux::systemd::valid_mutable_unit_name(requested) {
        return Err(format!("{requested} is not a single service or timer unit"));
    }
    let id = details.id.as_str();
    if !tuxmaid_linux::systemd::valid_mutable_unit_name(id) {
        return Err(format!(
            "{requested} resolves to {id:?}, which is not a single service or timer unit"
        ));
    }
    if let Some(effect) = terminating_action(details) {
        return Err(format!(
            "{id} has {effect}: starting, stopping or enabling it can end the session, reboot or power off the computer, and TuxMaid never does that"
        ));
    }
    let protection = resolved_protection(scope, requested, details);
    if let ServiceProtection::Essential(reason) = protection {
        // Starting an essential unit that is down cannot disrupt anything, except a recovery
        // unit, which takes over the console. Every other verb is refused.
        let start = action == UnitAction::Start || action == UnitAction::Enable;
        if !start || reason == RECOVERY_SERVICE {
            return Err(format!(
                "{id} is protected ({reason}) and is never {}ed by TuxMaid",
                action.name()
            ));
        }
    }
    action_applies(details, action)?;
    Ok(protection)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(active: &str, file_state: &str) -> UnitDetails {
        UnitDetails {
            id: "x.service".into(),
            load_state: "loaded".into(),
            active_state: active.into(),
            unit_file_state: file_state.into(),
            ..Default::default()
        }
    }

    #[test]
    fn essential_units_are_never_stopped_restarted_or_disabled() {
        for (scope, unit) in [
            (Scope::System, "dbus.service"),
            (Scope::System, "systemd-logind.service"),
            (Scope::System, "user@1000.service"),
            (Scope::System, "polkit.service"),
            (Scope::User, "pipewire.service"),
            (Scope::User, "plasma-plasmashell.service"),
            (Scope::User, "gpg-agent.service"),
        ] {
            for action in [UnitAction::Stop, UnitAction::Restart, UnitAction::Disable] {
                assert!(
                    action_allowed(scope, unit, action).is_err(),
                    "{unit} {action:?} must be refused"
                );
            }
        }
    }

    #[test]
    fn disruptive_units_are_allowed_only_as_disruptive() {
        assert_eq!(
            action_allowed(Scope::System, "NetworkManager.service", UnitAction::Stop),
            Ok(ServiceProtection::Disruptive(Disruption::Networking))
        );
        assert_eq!(
            action_allowed(Scope::System, "sddm.service", UnitAction::Restart),
            Ok(ServiceProtection::Disruptive(Disruption::Display))
        );
        assert_eq!(
            action_allowed(Scope::System, "getty@tty1.service", UnitAction::Stop),
            Ok(ServiceProtection::Disruptive(Disruption::Login))
        );
        assert_eq!(
            action_allowed(Scope::System, "cups.service", UnitAction::Stop),
            Ok(ServiceProtection::Normal)
        );
    }

    #[test]
    fn targets_mounts_and_odd_names_are_refused() {
        for unit in [
            "multi-user.target",
            "home.mount",
            "x.service; reboot",
            "-.mount",
        ] {
            assert!(
                action_allowed(Scope::System, unit, UnitAction::Stop).is_err(),
                "{unit}"
            );
        }
    }

    #[test]
    fn stopped_disabled_units_are_listed_and_templates_are_not() {
        use tuxmaid_linux::systemd::{UnitFile, UnitSummary};
        let files = vec![
            UnitFile {
                path: "/usr/lib/systemd/system/cups.service".into(),
                name: "cups.service".into(),
                state: "disabled".into(),
            },
            UnitFile {
                path: "/usr/lib/systemd/system/getty@.service".into(),
                name: "getty@.service".into(),
                state: "enabled".into(),
            },
            UnitFile {
                path: "/usr/lib/systemd/system/sshd.service".into(),
                name: "sshd.service".into(),
                state: "enabled".into(),
            },
            UnitFile {
                path: "/usr/lib/systemd/system/multi-user.target".into(),
                name: "multi-user.target".into(),
                state: "static".into(),
            },
        ];
        let units = vec![UnitSummary {
            name: "sshd.service".into(),
            description: "OpenSSH Daemon".into(),
            load_state: "loaded".into(),
            active_state: "active".into(),
            sub_state: "running".into(),
            object_path: "/org/freedesktop/systemd1/unit/sshd_2eservice".into(),
        }];
        let rows = merge_rows(Scope::System, &units, &files);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["cups.service", "sshd.service"]);
        assert!(!rows[0].is_active());
        assert_eq!(rows[0].file_state.as_deref(), Some("disabled"));
        assert!(rows[1].is_active());
        assert_eq!(
            rows[1].protection,
            ServiceProtection::Disruptive(Disruption::Networking)
        );
    }

    #[test]
    fn actions_must_match_the_current_state() {
        assert!(action_applies(&details("active", "enabled"), UnitAction::Start).is_err());
        assert!(action_applies(&details("inactive", "enabled"), UnitAction::Stop).is_err());
        assert!(action_applies(&details("inactive", "enabled"), UnitAction::Start).is_ok());
        assert!(action_applies(&details("active", "enabled"), UnitAction::Restart).is_ok());
        assert!(action_applies(&details("active", "static"), UnitAction::Disable).is_err());
        assert!(action_applies(&details("active", "masked"), UnitAction::Enable).is_err());
        assert!(action_applies(&details("active", "disabled"), UnitAction::Enable).is_ok());
        let mut not_loaded = details("inactive", "disabled");
        not_loaded.load_state = "not-found".into();
        assert!(action_applies(&not_loaded, UnitAction::Start).is_err());
    }
}
