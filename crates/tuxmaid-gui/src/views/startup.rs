//! Startup Apps: XDG autostart entries with reviewed enable/disable/remove/add.

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{
    card_frame, page_header, primary_button, quiet_button, selection_button,
};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::startup::StartupChange;
use tuxmaid_linux::autostart::{AutostartEntry, EntryOrigin};

#[derive(Default)]
pub struct StartupViewState {
    pub entries: Vec<AutostartEntry>,
    pub loading: bool,
    pub loaded: bool,
    pub show_other_desktops: bool,
    pub new_name: String,
    pub new_exec: String,
}

pub enum StartupAction {
    None,
    Refresh,
    Stage(StartupChange),
}

pub fn render_startup_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut StartupViewState,
    language: Language,
) -> StartupAction {
    let mut action = StartupAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Startup Apps"),
        t("Programs your desktop starts at login (XDG autostart). System entries are disabled with a personal override, never edited."),
        t("Refresh"),
        !state.loading,
    ) {
        action = StartupAction::Refresh;
    }
    ui.add_space(space::SM);
    ui.horizontal(|ui| {
        if selection_button(ui, theme, t("This desktop"), !state.show_other_desktops) {
            state.show_other_desktops = false;
        }
        if selection_button(ui, theme, t("All entries"), state.show_other_desktops) {
            state.show_other_desktops = true;
        }
    });
    ui.add_space(space::SM);

    if state.loading && !state.loaded {
        ui.spinner();
        return action;
    }

    let visible: Vec<&AutostartEntry> = state
        .entries
        .iter()
        .filter(|e| state.show_other_desktops || e.applies_to_desktop)
        .collect();

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("startup_scroll")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - 140.0).max(160.0))
        .show(ui, |ui| {
            if visible.is_empty() {
                ui.label(RichText::new(t("No autostart entries.")).color(theme.text_secondary()));
            }
            for entry in visible {
                card_frame(theme, 10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icon(
                            ui,
                            Icon::Startup,
                            if entry.enabled {
                                theme.accent()
                            } else {
                                theme.text_secondary()
                            },
                            16.0,
                        );
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(entry.entry.name.as_deref().unwrap_or(&entry.id))
                                        .size(text::BODY)
                                        .color(theme.text_primary()),
                                );
                                let origin = match entry.origin {
                                    EntryOrigin::User => t("Yours"),
                                    EntryOrigin::System => t("System"),
                                    EntryOrigin::UserOverride => t("System, overridden by you"),
                                };
                                ui.label(
                                    RichText::new(origin)
                                        .size(text::META)
                                        .color(theme.text_secondary()),
                                );
                                let status = if !entry.applies_to_desktop {
                                    t("Other desktops only")
                                } else if entry.enabled {
                                    t("Enabled")
                                } else {
                                    t("Disabled")
                                };
                                ui.label(RichText::new(status).size(text::META).color(
                                    if entry.enabled {
                                        theme.success()
                                    } else {
                                        theme.text_secondary()
                                    },
                                ));
                            });
                            if let Some(exec) = &entry.entry.exec {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(exec)
                                            .monospace()
                                            .size(text::META)
                                            .color(theme.text_secondary()),
                                    )
                                    .truncate(),
                                );
                            }
                            if let Some(comment) = &entry.entry.comment {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(comment)
                                            .size(text::META)
                                            .color(theme.text_secondary()),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if entry.origin == EntryOrigin::User
                                && quiet_button(ui, theme, t("Remove"), true).clicked()
                            {
                                action = StartupAction::Stage(StartupChange::Remove {
                                    id: entry.id.clone(),
                                });
                            }
                            if entry.enabled {
                                if quiet_button(ui, theme, t("Disable"), true).clicked() {
                                    action = StartupAction::Stage(StartupChange::Disable {
                                        id: entry.id.clone(),
                                    });
                                }
                            } else if quiet_button(ui, theme, t("Enable"), true).clicked() {
                                action = StartupAction::Stage(StartupChange::Enable {
                                    id: entry.id.clone(),
                                });
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });

    ui.add_space(space::MD);
    card_frame(theme, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t("Add a program")).size(text::SECTION));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.new_name)
                    .hint_text(t("Name"))
                    .desired_width(180.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_exec)
                    .hint_text(t("Command"))
                    .desired_width(280.0),
            );
            let ready = !state.new_name.trim().is_empty() && !state.new_exec.trim().is_empty();
            if primary_button(ui, theme, t("Review"), ready).clicked() {
                action = StartupAction::Stage(StartupChange::Add {
                    name: state.new_name.trim().to_string(),
                    exec: state.new_exec.trim().to_string(),
                });
            }
        });
    });
    action
}
