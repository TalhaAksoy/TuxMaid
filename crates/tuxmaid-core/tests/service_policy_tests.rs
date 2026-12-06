//! Service policy against unit properties captured read-only from a real systemd (see
//! `crates/tuxmaid-linux/tests/fixtures/systemd`). Nothing here talks to systemd: the fixtures are
//! what `GetAll(org.freedesktop.systemd1.Unit)` returned, so the rules are checked against the
//! unit systemd actually resolves a name to, without starting or stopping anything.

use tuxmaid_core::services::{review_action, ServiceProtection};
use tuxmaid_linux::systemd::{parse_unit_details, Scope, UnitAction, UnitDetails};

fn fixture(name: &str) -> UnitDetails {
    let path = format!(
        "{}/../tuxmaid-linux/tests/fixtures/systemd/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    parse_unit_details(&std::fs::read_to_string(path).expect("fixture")).expect("unit properties")
}

#[test]
fn an_alias_is_judged_as_the_unit_it_resolves_to() {
    // `pipewire-session-manager.service` is an alias of the essential `wireplumber.service`.
    let details = fixture("unit_user_wireplumber_alias.json");
    for action in [UnitAction::Stop, UnitAction::Restart, UnitAction::Disable] {
        let error = review_action(
            Scope::User,
            "pipewire-session-manager.service",
            action,
            &details,
        )
        .expect_err("stopping the alias stops wireplumber");
        assert!(error.contains("wireplumber.service"), "{error}");
    }
}

#[test]
fn a_unit_that_ends_the_session_or_reboots_is_never_touched() {
    for (scope, file, unit) in [
        (
            Scope::User,
            "unit_user_systemd_exit.json",
            "systemd-exit.service",
        ),
        (
            Scope::System,
            "unit_systemd_reboot.json",
            "systemd-reboot.service",
        ),
    ] {
        let mut details = fixture(file);
        for action in [
            UnitAction::Start,
            UnitAction::Stop,
            UnitAction::Restart,
            UnitAction::Enable,
            UnitAction::Disable,
        ] {
            // Whatever state the unit is in, the verb is refused for what the unit does.
            for (active, file_state) in [("inactive", "disabled"), ("active", "enabled")] {
                details.active_state = active.into();
                details.unit_file_state = file_state.into();
                let error = review_action(scope, unit, action, &details)
                    .expect_err("a terminating unit is refused");
                assert!(error.contains("Action="), "{unit} {action:?}: {error}");
            }
        }
    }
}

#[test]
fn unreadable_terminating_actions_fail_closed() {
    let mut details = fixture("unit_user_wireplumber_alias.json");
    details.names = vec!["fixture-app.service".into()];
    details.id = "fixture-app.service".into();
    details.active_state = "active".into();
    assert!(matches!(
        review_action(
            Scope::User,
            "fixture-app.service",
            UnitAction::Stop,
            &details
        ),
        Ok(ServiceProtection::Normal)
    ));
    details.success_action = String::new();
    review_action(
        Scope::User,
        "fixture-app.service",
        UnitAction::Stop,
        &details,
    )
    .expect_err("an action systemd did not report is not assumed to be none");
}

#[test]
fn recovery_units_are_never_started() {
    let mut details = fixture("unit_user_wireplumber_alias.json");
    for unit in ["emergency.service", "rescue.service"] {
        details.id = unit.into();
        details.names = vec![unit.into()];
        details.active_state = "inactive".into();
        review_action(Scope::System, unit, UnitAction::Start, &details)
            .expect_err("starting a recovery unit takes over the console");
    }
}

#[test]
fn current_desktop_session_units_are_essential() {
    let mut details = fixture("unit_user_wireplumber_alias.json");
    details.active_state = "active".into();
    for unit in [
        "org.gnome.Shell@wayland.service",
        "wayland-wm@hyprland.desktop.service",
        "plasma-polkit-agent.service",
        "at-spi-dbus-bus.service",
        "xdg-desktop-portal-gnome.service",
        "plasma-xdg-desktop-portal-kde.service",
        "plasma-kded6.service",
        "dbus-:1.2-org.kde.kwalletd6@0.service",
    ] {
        details.id = unit.into();
        details.names = vec![unit.into()];
        review_action(Scope::User, unit, UnitAction::Stop, &details)
            .expect_err("stopping this ends part of the desktop session");
    }
}
