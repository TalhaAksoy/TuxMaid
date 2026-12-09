//! Snapshots: Btrfs subvolumes and Snapper snapshots, read through the root helper. Snapshots are
//! created and deleted only through Snapper; nothing is rolled back.

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{card_frame, page_header, primary_button, quiet_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::snapshots::{Snapshot, SnapshotInventory};

#[derive(Default)]
pub struct SnapshotsViewState {
    pub loading: bool,
    pub inventory: Option<Result<SnapshotInventory, String>>,
    /// Description typed for a new snapshot, per Snapper configuration.
    pub descriptions: std::collections::HashMap<String, String>,
}

pub enum SnapshotsAction {
    None,
    Read,
    StageCreate {
        config: String,
        subvolume: String,
        description: String,
    },
    StageDelete {
        config: String,
        snapshot: Snapshot,
    },
}

pub fn render_snapshots_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut SnapshotsViewState,
    language: Language,
) -> SnapshotsAction {
    let mut action = SnapshotsAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Snapshots"),
        t("Btrfs subvolumes and Snapper snapshots, created and deleted only through Snapper. Nothing is rolled back."),
        t("Read snapshots"),
        !state.loading && crate::views::widgets::can_change_system(),
    ) {
        action = SnapshotsAction::Read;
    }
    ui.add_space(space::SM);
    crate::views::widgets::privileged_notice(ui, theme, language);
    if state.loading {
        ui.spinner();
        return action;
    }
    let inventory = match &state.inventory {
        None => {
            ui.label(
                RichText::new(t("Nothing is read until you ask: your desktop will request an administrator password."))
                    .color(theme.text_secondary()),
            );
            return action;
        }
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(theme.warning()));
            return action;
        }
        Some(Ok(inventory)) => inventory.clone(),
    };
    if inventory.timeshift {
        ui.horizontal(|ui| {
            icon(ui, Icon::Info, theme.text_secondary(), 12.0);
            ui.label(
                RichText::new(t("Timeshift is installed: its snapshots are managed by Timeshift and are never changed here."))
                    .size(text::META)
                    .color(theme.text_secondary()),
            );
        });
    }
    for note in &inventory.notes {
        ui.label(RichText::new(note).size(text::META).color(theme.warning()));
    }

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("snapshots")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if inventory.snapper.is_empty() {
                ui.label(
                    RichText::new(t("No Snapper configuration was found."))
                        .color(theme.text_secondary()),
                );
            }
            for config in &inventory.snapper {
                card_frame(theme, 12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("Snapper · {} · {}", config.name, config.subvolume))
                            .size(text::SECTION),
                    );
                    ui.horizontal(|ui| {
                        let description =
                            state.descriptions.entry(config.name.clone()).or_default();
                        ui.add(
                            egui::TextEdit::singleline(description)
                                .hint_text(t("Description of the new snapshot"))
                                .desired_width(260.0),
                        );
                        let ready = !description.trim().is_empty();
                        if primary_button(
                            ui,
                            theme,
                            t("Review snapshot creation"),
                            ready && crate::views::widgets::can_change_system(),
                        )
                        .clicked()
                        {
                            action = SnapshotsAction::StageCreate {
                                config: config.name.clone(),
                                subvolume: config.subvolume.clone(),
                                description: description.trim().to_string(),
                            };
                        }
                    });
                    ui.add_space(space::XS);
                    for snapshot in config.snapshots.iter().rev() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "#{:<4} {:<6} {:<19} {}",
                                    snapshot.number,
                                    snapshot.kind,
                                    snapshot.date,
                                    snapshot.description
                                ))
                                .monospace()
                                .size(text::META),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| match snapshot.protected_reason() {
                                    Some(reason) => {
                                        ui.label(
                                            RichText::new(t(reason))
                                                .size(text::META)
                                                .color(theme.text_secondary()),
                                        );
                                        icon(ui, Icon::Lock, theme.text_secondary(), 11.0);
                                    }
                                    None => {
                                        if quiet_button(
                                            ui,
                                            theme,
                                            t("Delete…"),
                                            crate::views::widgets::can_change_system(),
                                        )
                                        .clicked()
                                        {
                                            action = SnapshotsAction::StageDelete {
                                                config: config.name.clone(),
                                                snapshot: snapshot.clone(),
                                            };
                                        }
                                        if !snapshot.cleanup.is_empty() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    t("cleanup:"),
                                                    snapshot.cleanup
                                                ))
                                                .size(text::META)
                                                .color(theme.text_secondary()),
                                            );
                                        }
                                    }
                                },
                            );
                        });
                    }
                });
                ui.add_space(space::SM);
            }
            for filesystem in &inventory.filesystems {
                ui.label(
                    RichText::new(format!("{} · {}", t("Btrfs subvolumes"), filesystem.mount))
                        .size(text::SECTION),
                );
                for subvolume in &filesystem.subvolumes {
                    let mut flags = Vec::new();
                    if subvolume.default {
                        flags.push(t("default").to_string());
                    }
                    if subvolume.readonly {
                        flags.push(t("read-only").to_string());
                    }
                    if let Some(at) = &subvolume.mounted_at {
                        flags.push(format!("{} {at}", t("mounted at")));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{:>5}  {}  {}",
                            subvolume.id,
                            subvolume.path,
                            flags.join(" · ")
                        ))
                        .monospace()
                        .size(text::META),
                    );
                }
                ui.add_space(space::SM);
            }
        });
    action
}
