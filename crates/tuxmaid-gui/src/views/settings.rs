use crate::icons::{icon, icon_badge, Icon};
use crate::theme::ThemeMode;
use crate::views::widgets::{badge_pill, card_frame, primary_button, selection_button};
use eframe::egui::{self, Color32, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_linux::host::{Capabilities, KernelIdentity, OsRelease, SessionInfo};

/// What TuxMaid detected about this host, shown so the user can see why a feature is offered or
/// not.
#[derive(Clone, Debug, Default)]
pub struct HostSummary {
    pub os: OsRelease,
    pub kernel: KernelIdentity,
    pub session: SessionInfo,
    pub capabilities: Capabilities,
}

impl HostSummary {
    pub fn detect() -> Self {
        Self {
            os: tuxmaid_linux::host::read_os_release(),
            kernel: tuxmaid_linux::host::kernel_identity(),
            session: SessionInfo::from_env(),
            capabilities: Capabilities::detect(),
        }
    }
}

pub struct SettingsViewState {
    pub new_rule_pattern: String,
    pub whitelist_rules: Vec<String>,
    pub whitelist_error: Option<String>,
    pub host: HostSummary,
}

impl Default for SettingsViewState {
    fn default() -> Self {
        let config = tuxmaid_core::config::Config::default();
        let whitelist_rules = config.patterns(false).unwrap_or_default();
        Self {
            new_rule_pattern: String::new(),
            whitelist_rules,
            whitelist_error: None,
            host: HostSummary::detect(),
        }
    }
}

pub enum SettingsAction {
    None,
    AddWhitelistRule(String),
    RemoveWhitelistRule(String),
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    theme: &mut ThemeMode,
    language: &mut Language,
    state: &mut SettingsViewState,
) -> SettingsAction {
    let mut action = SettingsAction::None;
    let initial_language = *language;
    let t = |key| translate(key, initial_language);
    let accent = theme.accent();

    ui.vertical(|ui| {
        ui.label(
            RichText::new(t("Settings"))
                .size(27.0)
                .color(theme.text_primary()),
        );
        ui.label(
            RichText::new(t("Appearance & Language"))
                .size(11.5)
                .color(theme.text_secondary()),
        );
    });
    ui.add_space(16.0);

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical().show(ui, |ui| {
        section(
            ui,
            *theme,
            Icon::Lock,
            theme.text_secondary(),
            t("Local Processing"),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(t("Scans and cleanup run locally on this computer."))
                            .size(11.5)
                            .color(theme.text_primary()),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(t(
                            "TuxMaid sends nothing over the network. Available updates are read from metadata your package manager already downloaded; TuxMaid never refreshes it.",
                        ))
                        .size(11.0)
                        .color(theme.text_secondary()),
                    )
                    .wrap(),
                );
            },
        );

        ui.add_space(10.0);
        section(
            ui,
            *theme,
            Icon::Sliders,
            theme.accent(),
            t("General"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{}:", t("Language"))).strong());
                    if selection_button(ui, theme, "English", *language == Language::English) {
                        *language = Language::English;
                    }
                    if selection_button(ui, theme, "Türkçe", *language == Language::Turkish) {
                        *language = Language::Turkish;
                    }
                    ui.separator();
                    ui.label(RichText::new(format!("{}:", t("Appearance"))).strong());
                    if selection_button(ui, theme, t("Dark"), *theme == ThemeMode::Dark) {
                        *theme = ThemeMode::Dark;
                    }
                    if selection_button(ui, theme, t("Light"), *theme == ThemeMode::Light) {
                        *theme = ThemeMode::Light;
                    }
                });
            },
        );

        ui.add_space(10.0);
        section(
            ui,
            *theme,
            Icon::HardDrive,
            theme.accent(),
            t("This System"),
            |ui| {
                let host = &state.host;
                let unknown = t("Unknown");
                let rows = [
                    (t("Distribution"), host.os.display_name().to_string()),
                    (
                        t("Kernel"),
                        format!("{} {}", host.kernel.release, host.kernel.machine),
                    ),
                    (
                        t("Desktop"),
                        host.session.desktop.clone().unwrap_or_else(|| unknown.into()),
                    ),
                    (
                        t("Session"),
                        host.session
                            .session_type
                            .clone()
                            .unwrap_or_else(|| unknown.into()),
                    ),
                ];
                egui::Grid::new("settings_host_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for (label, value) in rows {
                            ui.label(RichText::new(label).color(theme.text_secondary()));
                            ui.label(RichText::new(value).color(theme.text_primary()));
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                let caps = &host.capabilities;
                let detected: [(&str, bool); 12] = [
                    ("systemd", caps.systemd),
                    ("pacman", caps.pacman),
                    ("APT", caps.apt),
                    ("DNF", caps.dnf),
                    ("Zypper", caps.zypper),
                    ("Flatpak", caps.flatpak),
                    ("Snap", caps.snap),
                    ("smartctl", caps.smartctl),
                    ("Btrfs", caps.btrfs_tools),
                    ("Snapper", caps.snapper),
                    ("Timeshift", caps.timeshift),
                    ("pkexec", caps.pkexec),
                ];
                ui.horizontal_wrapped(|ui| {
                    for (name, present) in detected {
                        let (fill, color) = if present {
                            (theme.elevated_bg(), theme.text_primary())
                        } else {
                            (Color32::TRANSPARENT, theme.text_secondary())
                        };
                        let label = if present {
                            name.to_string()
                        } else {
                            format!("{name} · {}", t("not found"))
                        };
                        badge_pill(ui, fill, color, &label);
                    }
                });
                if caps.sandboxed {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t(
                            "TuxMaid runs in a sandbox: host package, service and disk management are unavailable.",
                        ))
                        .color(theme.warning()),
                    );
                }
            },
        );

        ui.add_space(10.0);
        section(
            ui,
            *theme,
            Icon::Shield,
            accent,
            t("Safety Whitelist"),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(t("Protected paths are excluded from every cleanup scan."))
                            .size(11.0)
                            .color(theme.text_secondary()),
                    )
                    .wrap(),
                );
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.new_rule_pattern)
                            .hint_text(t("Whitelist rule"))
                            .desired_width(340.0),
                    );
                    let can_add = !state.new_rule_pattern.trim().is_empty();
                    if primary_button(ui, theme, t("Add Rule"), can_add)
                    .clicked()
                    {
                        action =
                            SettingsAction::AddWhitelistRule(state.new_rule_pattern.trim().into());
                        state.new_rule_pattern.clear();
                    }
                });
                if let Some(error) = &state.whitelist_error {
                    ui.label(RichText::new(error).color(theme.danger()).size(10.5));
                }
                ui.add_space(6.0);
                if state.whitelist_rules.is_empty() {
                    ui.label(
                        RichText::new(t("No custom whitelist rules configured."))
                            .size(11.0)
                            .color(theme.text_secondary()),
                    );
                }
                for rule in &state.whitelist_rules {
                    egui::Frame::NONE
                        .fill(theme.elevated_bg())
                        .corner_radius(theme.corner_radius_sm())
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .button(
                                                RichText::new(t("Remove"))
                                                    .color(theme.danger())
                                                    .size(10.5),
                                            )
                                            .clicked()
                                        {
                                            action =
                                                SettingsAction::RemoveWhitelistRule(rule.clone());
                                        }
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                icon(ui, Icon::Shield, theme.success(), 13.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(rule).size(11.5),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(rule);
                                            },
                                        );
                                    },
                                );
                            });
                        });
                    ui.add_space(3.0);
                }
            },
        );
    });

    action
}

fn section(
    ui: &mut egui::Ui,
    theme: ThemeMode,
    icon_kind: Icon,
    tint: Color32,
    title: &str,
    content: impl FnOnce(&mut egui::Ui),
) {
    card_frame(&theme, 13).show(ui, |ui| {
        ui.horizontal(|ui| {
            icon_badge(ui, icon_kind, tint.gamma_multiply(0.16), tint, 24.0);
            ui.label(RichText::new(title).strong().size(14.0));
        });
        ui.add_space(8.0);
        content(ui);
    });
}
