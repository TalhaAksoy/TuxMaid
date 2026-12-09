//! Services: systemd system and user services and timers, their dependencies and logs, with
//! reviewed start/stop/restart/enable/disable.

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{card_frame, page_header, quiet_button, selection_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::services::{action_allowed, action_applies, ServiceProtection, ServiceRow};
use tuxmaid_linux::systemd::{Scope, UnitAction, UnitDetails};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceFilter {
    Running,
    All,
    Timers,
    Failed,
}

pub struct ServicesViewState {
    pub scope: Scope,
    pub rows: Vec<ServiceRow>,
    pub loading: bool,
    pub error: Option<String>,
    pub search: String,
    pub filter: ServiceFilter,
    pub selected: Option<String>,
    pub details: Option<UnitDetails>,
    pub details_loading: bool,
    pub journal: Option<String>,
    pub journal_loading: bool,
}

impl Default for ServicesViewState {
    fn default() -> Self {
        Self {
            scope: Scope::System,
            rows: Vec::new(),
            loading: false,
            error: None,
            search: String::new(),
            filter: ServiceFilter::Running,
            selected: None,
            details: None,
            details_loading: false,
            journal: None,
            journal_loading: false,
        }
    }
}

pub enum ServicesAction {
    None,
    Refresh,
    SetScope(Scope),
    Select(String),
    LoadJournal(String),
    Stage(String, UnitAction),
}

fn matches_filter(row: &ServiceRow, filter: ServiceFilter, search: &str) -> bool {
    let by_filter = match filter {
        ServiceFilter::Running => row.is_active(),
        ServiceFilter::All => true,
        ServiceFilter::Timers => row.name.ends_with(".timer"),
        ServiceFilter::Failed => row.active_state == "failed",
    };
    let needle = search.trim().to_lowercase();
    by_filter
        && (needle.is_empty()
            || row.name.to_lowercase().contains(&needle)
            || row.description.to_lowercase().contains(&needle))
}

fn protection_text(protection: ServiceProtection, language: Language) -> Option<String> {
    let t = |key| translate(key, language);
    match protection {
        ServiceProtection::Essential(reason) => Some(format!("{} ({})", t("Protected"), t(reason))),
        ServiceProtection::Disruptive(d) => Some(
            t(match d {
                tuxmaid_core::services::Disruption::Networking => "Can disrupt networking",
                tuxmaid_core::services::Disruption::Login => "Can disrupt logins",
                tuxmaid_core::services::Disruption::Display => "Can end the graphical session",
                tuxmaid_core::services::Disruption::Storage => "Can disrupt storage",
                tuxmaid_core::services::Disruption::Boot => "Can change booting",
            })
            .to_string(),
        ),
        ServiceProtection::Normal => None,
    }
}

fn dependency_list(ui: &mut egui::Ui, theme: &ThemeMode, label: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    ui.label(
        RichText::new(label)
            .size(text::META)
            .color(theme.text_secondary()),
    );
    let shown: Vec<&str> = items.iter().take(12).map(String::as_str).collect();
    let mut joined = shown.join(", ");
    if items.len() > shown.len() {
        joined.push_str(&format!(" +{}", items.len() - shown.len()));
    }
    ui.add(egui::Label::new(RichText::new(joined).size(text::DESCRIPTION)).wrap());
    ui.add_space(4.0);
}

pub fn render_services_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut ServicesViewState,
    language: Language,
) -> ServicesAction {
    let mut action = ServicesAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Services"),
        t("systemd services and timers. Every change is reviewed; essential services cannot be stopped."),
        t("Refresh"),
        !state.loading,
    ) {
        action = ServicesAction::Refresh;
    }
    ui.add_space(space::SM);
    ui.horizontal_wrapped(|ui| {
        if selection_button(ui, theme, t("System"), state.scope == Scope::System) {
            action = ServicesAction::SetScope(Scope::System);
        }
        if selection_button(ui, theme, t("User"), state.scope == Scope::User) {
            action = ServicesAction::SetScope(Scope::User);
        }
        ui.separator();
        for (filter, label) in [
            (ServiceFilter::Running, "Running"),
            (ServiceFilter::All, "All"),
            (ServiceFilter::Timers, "Timers"),
            (ServiceFilter::Failed, "Failed"),
        ] {
            if selection_button(ui, theme, t(label), state.filter == filter) {
                state.filter = filter;
            }
        }
        ui.separator();
        icon(ui, Icon::Search, theme.text_secondary(), 14.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.search)
                .hint_text(t("Search"))
                .desired_width(180.0),
        );
    });
    ui.add_space(space::SM);

    if let Some(error) = &state.error {
        ui.label(
            RichText::new(format!("{}: {error}", t("Services are unavailable")))
                .color(theme.warning()),
        );
        return action;
    }
    if state.loading && state.rows.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(t("Reading systemd units…")).color(theme.text_secondary()));
        });
        return action;
    }

    let visible: Vec<&ServiceRow> = state
        .rows
        .iter()
        .filter(|row| matches_filter(row, state.filter, &state.search))
        .collect();

    let available = ui.available_size();
    let list_width = (available.x * 0.52).max(300.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(list_width, available.y),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(
                    RichText::new(crate::views::widgets::count_label(
                        visible.len(),
                        "unit",
                        "units",
                        language,
                    ))
                    .size(text::META)
                    .color(theme.text_secondary()),
                );
                let row_height = 50.0;
                crate::layout::scroll_bar_beside_content(ui);
                egui::ScrollArea::vertical()
                    .id_salt("services_list")
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, visible.len(), |ui, range| {
                        for row in &visible[range] {
                            let selected = state.selected.as_deref() == Some(row.name.as_str());
                            let fill = if selected {
                                theme.selected_surface()
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let response = egui::Frame::NONE
                                .fill(fill)
                                .corner_radius(theme.corner_radius_sm())
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_height(row_height - 8.0);
                                    ui.horizontal(|ui| {
                                        let dot = match row.active_state.as_str() {
                                            "active" => theme.success(),
                                            "failed" => theme.danger(),
                                            "activating" | "deactivating" | "reloading" => {
                                                theme.warning()
                                            }
                                            _ => theme.text_secondary(),
                                        };
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(8.0, 8.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(rect.center(), 3.5, dot);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&row.name).size(text::BODY),
                                                    )
                                                    .truncate(),
                                                );
                                                if matches!(
                                                    row.protection,
                                                    ServiceProtection::Essential(_)
                                                ) {
                                                    icon(
                                                        ui,
                                                        Icon::Lock,
                                                        theme.text_secondary(),
                                                        11.0,
                                                    );
                                                }
                                            });
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{} · {}{}",
                                                        row.active_state,
                                                        row.sub_state,
                                                        row.file_state
                                                            .as_deref()
                                                            .map(|f| format!(" · {f}"))
                                                            .unwrap_or_default()
                                                    ))
                                                    .size(text::META)
                                                    .color(theme.text_secondary()),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if response.clicked() {
                                action = ServicesAction::Select(row.name.clone());
                            }
                        }
                    });
            },
        );
        ui.add_space(space::MD);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), available.y),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                card_frame(theme, 14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let Some(name) = state.selected.clone() else {
                        ui.label(
                            RichText::new(t(
                                "Select a unit to see its state, dependencies and logs.",
                            ))
                            .color(theme.text_secondary()),
                        );
                        return;
                    };
                    ui.label(
                        RichText::new(&name)
                            .size(text::SECTION)
                            .color(theme.text_primary()),
                    );
                    if state.details_loading {
                        ui.spinner();
                        return;
                    }
                    let Some(details) = state.details.clone() else {
                        return;
                    };
                    if !details.description.is_empty() {
                        ui.label(
                            RichText::new(&details.description)
                                .size(text::DESCRIPTION)
                                .color(theme.text_secondary()),
                        );
                    }
                    ui.add_space(space::SM);
                    ui.label(
                        RichText::new(format!(
                            "{}: {} / {} · {}: {}",
                            t("State"),
                            details.active_state,
                            details.sub_state,
                            t("Startup"),
                            if details.unit_file_state.is_empty() {
                                "—"
                            } else {
                                &details.unit_file_state
                            }
                        ))
                        .size(text::DESCRIPTION),
                    );
                    if !details.fragment_path.is_empty() {
                        ui.label(
                            RichText::new(&details.fragment_path)
                                .size(text::META)
                                .color(theme.text_secondary()),
                        );
                    }
                    let protection = tuxmaid_core::services::protection(state.scope, &name);
                    if let Some(note) = protection_text(protection, language) {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            icon(ui, Icon::AlertTriangle, theme.warning(), 13.0);
                            ui.label(
                                RichText::new(note)
                                    .size(text::DESCRIPTION)
                                    .color(theme.warning()),
                            );
                        });
                    }
                    ui.add_space(space::SM);
                    ui.horizontal_wrapped(|ui| {
                        for (verb, label) in [
                            (UnitAction::Start, "Start"),
                            (UnitAction::Stop, "Stop"),
                            (UnitAction::Restart, "Restart"),
                            (UnitAction::Enable, "Enable"),
                            (UnitAction::Disable, "Disable"),
                        ] {
                            let allowed = action_allowed(state.scope, &name, verb).is_ok()
                                && action_applies(&details, verb).is_ok();
                            if quiet_button(ui, theme, t(label), allowed).clicked() {
                                action = ServicesAction::Stage(name.clone(), verb);
                            }
                        }
                    });
                    ui.add_space(space::SM);
                    dependency_list(ui, theme, t("Requires"), &details.requires);
                    dependency_list(ui, theme, t("Wants"), &details.wants);
                    dependency_list(ui, theme, t("Wanted by"), &details.wanted_by);
                    dependency_list(ui, theme, t("Required by"), &details.required_by);
                    dependency_list(ui, theme, t("Conflicts with"), &details.conflicts);
                    ui.add_space(space::SM);
                    if quiet_button(ui, theme, t("Show recent logs"), !state.journal_loading)
                        .clicked()
                    {
                        action = ServicesAction::LoadJournal(name.clone());
                    }
                    if state.journal_loading {
                        ui.spinner();
                    }
                    if let Some(journal) = &state.journal {
                        crate::layout::scroll_bar_beside_content(ui);
                        egui::ScrollArea::vertical()
                            .id_salt("service_journal")
                            .max_height(220.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(if journal.trim().is_empty() {
                                            t("No journal entries visible to you.")
                                        } else {
                                            journal.as_str()
                                        })
                                        .monospace()
                                        .size(text::META),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                });
            },
        );
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, active: &str) -> ServiceRow {
        ServiceRow {
            name: name.into(),
            description: "Desc".into(),
            load_state: "loaded".into(),
            active_state: active.into(),
            sub_state: "running".into(),
            file_state: None,
            protection: ServiceProtection::Normal,
        }
    }

    #[test]
    fn filters_and_search_select_the_expected_rows() {
        let running = row("cups.service", "active");
        let failed = row("bad.service", "failed");
        let timer = row("fstrim.timer", "active");
        assert!(matches_filter(&running, ServiceFilter::Running, ""));
        assert!(!matches_filter(&failed, ServiceFilter::Running, ""));
        assert!(matches_filter(&failed, ServiceFilter::Failed, ""));
        assert!(matches_filter(&timer, ServiceFilter::Timers, ""));
        assert!(!matches_filter(&running, ServiceFilter::Timers, ""));
        assert!(matches_filter(&running, ServiceFilter::All, "CUPS"));
        assert!(!matches_filter(&running, ServiceFilter::All, "ssh"));
    }
}
