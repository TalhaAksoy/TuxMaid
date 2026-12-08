//! systemd units over D-Bus (`org.freedesktop.systemd1`), through `busctl --json`.
//!
//! Reads (unit lists, unit files, properties) need no authorization. The mutating calls here are
//! typed primitives — one unit, one verb — that `tuxmaid-core` wraps in its review, protection
//! and audit flow. For system units, systemd asks Polkit, which shows the desktop's own
//! authentication dialog (`--allow-interactive-authorization=yes`); TuxMaid never runs `sudo` or a
//! shell. Journal reading goes through `journalctl` with an argument vector.

use serde_json::Value;
use std::time::Duration;

use crate::command::{run, CommandSpec};

const SERVICE: &str = "org.freedesktop.systemd1";
const MANAGER_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Which systemd instance a unit belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    System,
    User,
}

impl Scope {
    fn bus_flag(self) -> &'static str {
        match self {
            Self::System => "--system",
            Self::User => "--user",
        }
    }
}

/// One row of `ListUnits`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitSummary {
    pub name: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub object_path: String,
}

impl UnitSummary {
    pub fn kind(&self) -> &str {
        self.name.rsplit('.').next().unwrap_or("")
    }
}

/// One row of `ListUnitFiles`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitFile {
    pub path: String,
    pub name: String,
    /// `enabled`, `disabled`, `static`, `masked`, `alias`, `indirect`, `generated`, …
    pub state: String,
}

/// Selected properties of one unit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitDetails {
    pub id: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
    pub fragment_path: String,
    pub requires: Vec<String>,
    pub wants: Vec<String>,
    pub after: Vec<String>,
    pub wanted_by: Vec<String>,
    pub required_by: Vec<String>,
    pub conflicts: Vec<String>,
    pub can_start: bool,
    pub can_stop: bool,
    pub refuse_manual_start: bool,
    pub refuse_manual_stop: bool,
    /// Every name of the unit: its id and its aliases.
    pub names: Vec<String>,
    /// What systemd does when the unit stops successfully (`none`, `exit-force`, `reboot`, …).
    pub success_action: String,
    /// What systemd does when the unit fails.
    pub failure_action: String,
    /// What systemd does when the unit hits its start rate limit.
    pub start_limit_action: String,
    /// What systemd does when a job for the unit times out.
    pub job_timeout_action: String,
}

fn unit_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '@' | '-' | '\\')
}

/// Whether a unit name is one systemd unit name and nothing else: no path separators, no shell
/// or option syntax, a known suffix.
pub fn valid_unit_name(name: &str) -> bool {
    const SUFFIXES: &[&str] = &[
        ".service",
        ".timer",
        ".socket",
        ".target",
        ".mount",
        ".path",
        ".slice",
        ".scope",
        ".swap",
        ".device",
        ".automount",
    ];
    if name == "-.mount" || name == "-.slice" {
        return true;
    }
    name.len() <= 255
        && !name.starts_with('-')
        && !name.starts_with('.')
        && SUFFIXES
            .iter()
            .any(|suffix| name.len() > suffix.len() && name.ends_with(suffix))
        && name.chars().all(unit_name_char)
}

/// Strict validation used before any mutating call.
pub fn valid_mutable_unit_name(name: &str) -> bool {
    name.len() <= 255
        && (name.ends_with(".service") || name.ends_with(".timer"))
        && !name.starts_with('-')
        && !name.starts_with('.')
        && name.len() > ".timer".len()
        && name.chars().all(unit_name_char)
}

fn parse_reply(json: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(json.trim()).ok()?;
    value.get("data")?.as_array()?.first().cloned()
}

/// Parse the `a(ssssssouso)` reply of `ListUnits`.
pub fn parse_list_units(json: &str) -> Vec<UnitSummary> {
    let Some(Value::Array(rows)) = parse_reply(json) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let r = row.as_array()?;
            let s = |i: usize| r.get(i).and_then(Value::as_str).map(str::to_string);
            Some(UnitSummary {
                name: s(0)?,
                description: s(1).unwrap_or_default(),
                load_state: s(2).unwrap_or_default(),
                active_state: s(3).unwrap_or_default(),
                sub_state: s(4).unwrap_or_default(),
                object_path: s(6).unwrap_or_default(),
            })
        })
        .collect()
}

/// Parse the `a(ss)` reply of `ListUnitFiles`.
pub fn parse_list_unit_files(json: &str) -> Vec<UnitFile> {
    let Some(Value::Array(rows)) = parse_reply(json) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let r = row.as_array()?;
            let path = r.first()?.as_str()?.to_string();
            let state = r.get(1)?.as_str()?.to_string();
            let name = path.rsplit('/').next()?.to_string();
            Some(UnitFile { path, name, state })
        })
        .collect()
}

/// Parse the `a{sv}` reply of `GetAll(org.freedesktop.systemd1.Unit)`.
pub fn parse_unit_details(json: &str) -> Option<UnitDetails> {
    let map = parse_reply(json)?;
    let map = map.as_object()?;
    let get = |key: &str| map.get(key).and_then(|v| v.get("data"));
    let text = |key: &str| get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let list = |key: &str| {
        get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let flag = |key: &str| get(key).and_then(Value::as_bool).unwrap_or(false);
    Some(UnitDetails {
        id: text("Id"),
        description: text("Description"),
        load_state: text("LoadState"),
        active_state: text("ActiveState"),
        sub_state: text("SubState"),
        unit_file_state: text("UnitFileState"),
        fragment_path: text("FragmentPath"),
        requires: list("Requires"),
        wants: list("Wants"),
        after: list("After"),
        wanted_by: list("WantedBy"),
        required_by: list("RequiredBy"),
        conflicts: list("Conflicts"),
        can_start: flag("CanStart"),
        can_stop: flag("CanStop"),
        refuse_manual_start: flag("RefuseManualStart"),
        refuse_manual_stop: flag("RefuseManualStop"),
        names: list("Names"),
        success_action: text("SuccessAction"),
        failure_action: text("FailureAction"),
        start_limit_action: text("StartLimitAction"),
        job_timeout_action: text("JobTimeoutAction"),
    })
}

/// The two variables a user-bus client needs. The command runner clears the environment, so
/// they are forwarded explicitly — and only when they have the expected shape.
fn user_bus_environment(spec: CommandSpec) -> CommandSpec {
    let mut spec = spec;
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        if std::path::Path::new(&runtime).is_absolute() {
            spec = spec.env("XDG_RUNTIME_DIR", runtime);
        }
    }
    if let Ok(address) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        if address.starts_with("unix:") {
            spec = spec.env("DBUS_SESSION_BUS_ADDRESS", address);
        }
    }
    spec
}

fn busctl(args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut spec = CommandSpec::system("busctl")
        .ok_or_else(|| "busctl is not installed".to_string())?
        .args(args)
        .timeout(timeout)
        .output_limit(8 * 1024 * 1024);
    if args.contains(&"--user") {
        spec = user_bus_environment(spec);
    }
    let output = run(&spec).map_err(|error| error.to_string())?;
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(output.stderr.trim().to_string())
    }
}

fn manager_call(
    scope: Scope,
    method: &str,
    signature: Option<&str>,
    args: &[&str],
) -> Result<String, String> {
    let mut all = vec![
        scope.bus_flag(),
        "--json=short",
        "--allow-interactive-authorization=yes",
        "--timeout=120",
        "call",
        SERVICE,
        MANAGER_PATH,
        MANAGER,
        method,
    ];
    if let Some(signature) = signature {
        all.push(signature);
    }
    all.extend_from_slice(args);
    busctl(&all, Duration::from_secs(130))
}

/// Whether systemd is the running init (and its D-Bus API is the right tool).
pub fn available() -> bool {
    std::path::Path::new("/run/systemd/system").is_dir()
        && crate::command::find_program("busctl").is_some()
}

pub fn list_units(scope: Scope) -> Result<Vec<UnitSummary>, String> {
    manager_call(scope, "ListUnits", None, &[]).map(|json| parse_list_units(&json))
}

pub fn list_unit_files(scope: Scope) -> Result<Vec<UnitFile>, String> {
    manager_call(scope, "ListUnitFiles", None, &[]).map(|json| parse_list_unit_files(&json))
}

pub fn unit_details(scope: Scope, name: &str) -> Result<UnitDetails, String> {
    if !valid_unit_name(name) {
        return Err(format!("not a unit name: {name}"));
    }
    let reply = manager_call(scope, "LoadUnit", Some("s"), &[name])?;
    let path = parse_reply(&reply)
        .and_then(|v| v.as_str().map(str::to_string))
        .ok_or_else(|| "unexpected LoadUnit reply".to_string())?;
    let json = busctl(
        &[
            scope.bus_flag(),
            "--json=short",
            "call",
            SERVICE,
            &path,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            "s",
            "org.freedesktop.systemd1.Unit",
        ],
        Duration::from_secs(10),
    )?;
    parse_unit_details(&json).ok_or_else(|| "unexpected unit properties".to_string())
}

/// The verbs TuxMaid may send to systemd. There is no generic method call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitAction {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

impl UnitAction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

/// Send one verb for one unit. systemd's reply (a job path, or the list of unit file changes) is
/// machine data, not a message; what the caller reports is the unit's state afterwards. Returns a
/// note only when the change happened but systemd's configuration reload after it failed.
///
/// The caller (core) owns authorization and protection policy; this function only refuses names
/// that are not a single `.service`/`.timer` unit.
pub fn apply(scope: Scope, unit: &str, action: UnitAction) -> Result<Option<String>, String> {
    if !valid_mutable_unit_name(unit) {
        return Err(format!(
            "refusing to act on {unit:?}: not a single service or timer unit"
        ));
    }
    match action {
        UnitAction::Start => manager_call(scope, "StartUnit", Some("ss"), &[unit, "replace"])?,
        UnitAction::Stop => manager_call(scope, "StopUnit", Some("ss"), &[unit, "replace"])?,
        UnitAction::Restart => manager_call(scope, "RestartUnit", Some("ss"), &[unit, "replace"])?,
        UnitAction::Enable => {
            manager_call(
                scope,
                "EnableUnitFiles",
                Some("asbb"),
                &["1", unit, "false", "false"],
            )?;
            return Ok(reload_after_unit_file_change(scope));
        }
        UnitAction::Disable => {
            manager_call(
                scope,
                "DisableUnitFiles",
                Some("asb"),
                &["1", unit, "false"],
            )?;
            return Ok(reload_after_unit_file_change(scope));
        }
    };
    Ok(None)
}

/// Ask systemd to reload after its unit files changed. The change has already happened when this
/// runs, so a failed reload (a second polkit prompt that was cancelled, for instance) is reported
/// alongside the change instead of turning it into a failure the user would try to repeat.
fn reload_after_unit_file_change(scope: Scope) -> Option<String> {
    manager_call(scope, "Reload", None, &[]).err().map(|error| {
        format!(
            "unit files changed; systemd's configuration reload failed: {error}; it applies at the next reload or reboot"
        )
    })
}

/// The last `lines` journal entries of one unit, oldest first.
pub fn journal(scope: Scope, unit: &str, lines: u32) -> Result<String, String> {
    if !valid_unit_name(unit) || unit.starts_with('-') {
        return Err(format!("not a unit name: {unit}"));
    }
    let unit_flag = match scope {
        Scope::System => "--unit",
        Scope::User => "--user-unit",
    };
    let spec = CommandSpec::system("journalctl")
        .ok_or_else(|| "journalctl is not installed".to_string())?
        .arg(unit_flag)
        .arg(unit)
        .args(["--no-pager", "--output=short-iso", "--lines"])
        .arg(lines.min(2000).to_string())
        .timeout(Duration::from_secs(15))
        .output_limit(4 * 1024 * 1024);
    let spec = if scope == Scope::User {
        user_bus_environment(spec)
    } else {
        spec
    };
    let output = run(&spec).map_err(|error| error.to_string())?;
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(output.stderr.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/systemd/");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}{name}")).expect("fixture")
    }

    #[test]
    fn captured_list_units_parse() {
        let units = parse_list_units(&fixture("list_units.json"));
        assert_eq!(units.len(), 8);
        let sshd = units
            .iter()
            .find(|u| u.name == "sshd.service")
            .expect("sshd");
        assert_eq!(sshd.load_state, "loaded");
        assert_eq!(sshd.kind(), "service");
        assert!(sshd
            .object_path
            .starts_with("/org/freedesktop/systemd1/unit/"));
    }

    #[test]
    fn captured_unit_files_parse() {
        let files = parse_list_unit_files(&fixture("list_unit_files.json"));
        assert!(!files.is_empty());
        assert!(files
            .iter()
            .all(|f| !f.name.contains('/') && !f.state.is_empty()));
    }

    #[test]
    fn captured_unit_properties_parse() {
        let details = parse_unit_details(&fixture("unit_sshd.json")).expect("details");
        assert_eq!(details.id, "sshd.service");
        assert!(!details.load_state.is_empty());
        assert!(details.can_start);
    }

    #[test]
    fn captured_aliases_and_terminating_actions_parse() {
        let alias = parse_unit_details(&fixture("unit_user_wireplumber_alias.json")).unwrap();
        assert_eq!(alias.id, "wireplumber.service");
        assert!(alias
            .names
            .iter()
            .any(|n| n == "pipewire-session-manager.service"));
        assert_eq!(alias.success_action, "none");
        let exit = parse_unit_details(&fixture("unit_user_systemd_exit.json")).unwrap();
        assert_eq!(exit.success_action, "exit-force");
        let reboot = parse_unit_details(&fixture("unit_systemd_reboot.json")).unwrap();
        assert_eq!(reboot.success_action, "reboot-force");
        assert_eq!(reboot.failure_action, "none");
    }

    #[test]
    fn mutable_unit_names_are_strict() {
        for good in [
            "sshd.service",
            "getty@tty1.service",
            "fstrim.timer",
            "app-foo\\x2dbar.service",
        ] {
            assert!(valid_mutable_unit_name(good), "{good}");
        }
        for bad in [
            "",
            "-.mount",
            "foo.mount",
            "multi-user.target",
            "--user.service",
            "a b.service",
            "../x.service",
            "x.service;reboot",
            ".service",
        ] {
            assert!(!valid_mutable_unit_name(bad), "{bad}");
        }
    }

    #[test]
    fn apply_refuses_targets_and_odd_names_before_any_call() {
        let error = apply(Scope::User, "default.target", UnitAction::Stop).unwrap_err();
        assert!(error.contains("refusing"));
    }
}
