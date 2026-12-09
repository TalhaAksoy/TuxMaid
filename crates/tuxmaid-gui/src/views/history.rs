use crate::icons::Icon;
use crate::theme::ThemeMode;
use crate::views::sidebar::NavTab;
use crate::views::widgets::{
    badge_pill, card_frame, metric_card, page_header_with_icon, rich_empty_state, selection_button,
};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::recovery::RestorableItem;
use tuxmaid_core::reporting::OperationRecord;
use tuxmaid_core::system::human_bytes;

#[derive(Default)]
pub struct HistoryViewState {
    pub is_loading: bool,
    pub show_only_restorable: bool,
    pub operations: Vec<OperationRecord>,
    pub restorable: Vec<RestorableItem>,
}

pub enum HistoryAction {
    None,
    Refresh,
    Restore {
        trash_path: PathBuf,
        original_path: PathBuf,
    },
}

pub fn render_history_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut HistoryViewState,
    language: Language,
) -> HistoryAction {
    let mut action = HistoryAction::None;
    let t = |key| translate(key, language);
    let accent = theme.accent();

    if page_header_with_icon(
        ui,
        theme,
        NavTab::History,
        t("History & Recovery"),
        t("Review every operation and restore items that are still in Trash."),
        t("Refresh"),
        !state.is_loading,
    ) {
        action = HistoryAction::Refresh;
    }
    ui.add_space(8.0);

    let (operation_count, total_reclaimed) =
        tuxmaid_core::reporting::history_totals(&state.operations);
    let active_restorable = state
        .restorable
        .iter()
        .filter(|item| item.exists_in_trash)
        .count();

    if !state.operations.is_empty() || !state.restorable.is_empty() {
        ui.columns(2, |cols| {
            metric_card(
                &mut cols[0],
                theme,
                Icon::History,
                accent,
                t("Recent Operations"),
                &operation_count.to_string(),
                &format!("{} {}", human_bytes(total_reclaimed), t("reclaimed")),
            );
            metric_card(
                &mut cols[1],
                theme,
                Icon::Undo,
                theme.success(),
                t("Restorable Trash only"),
                &active_restorable.to_string(),
                t("Restore to Original Path"),
            );
        });
        ui.add_space(8.0);
    }

    // Two views side by side, so restoring is one visible click away rather than behind a filter.
    ui.horizontal(|ui| {
        if selection_button(ui, theme, t("Operations"), !state.show_only_restorable) {
            state.show_only_restorable = false;
        }
        let restore = format!("{} ({active_restorable})", t("Restore from Trash"));
        if selection_button(ui, theme, &restore, state.show_only_restorable) {
            state.show_only_restorable = true;
        }
    });
    ui.add_space(7.0);

    if state.is_loading {
        rich_empty_state(ui, theme, Icon::History, accent, t("Loading..."), "", true);
        return action;
    }

    if state.show_only_restorable {
        if state.restorable.is_empty() {
            rich_empty_state(
                ui,
                theme,
                Icon::Trash,
                accent,
                t("No restorable items found."),
                "",
                false,
            );
        } else {
            card_frame(theme, 10).show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(180.0).resizable(true))
                    .column(Column::remainder().clip(true))
                    .column(Column::initial(90.0))
                    .column(Column::initial(95.0))
                    .header(24.0, |mut header| {
                        for label in [t("Date"), t("Original Location"), t("Size"), t("Action")] {
                            header.col(|ui| {
                                ui.label(RichText::new(label).strong().size(11.0));
                            });
                        }
                    })
                    .body(|mut body| {
                        for item in &state.restorable {
                            body.row(30.0, |mut row| {
                                row.col(|ui| {
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&item.label).strong().size(11.5),
                                            )
                                            .truncate(),
                                        );
                                        ui.label(
                                            RichText::new(
                                                &item.timestamp[..19.min(item.timestamp.len())],
                                            )
                                            .size(9.5)
                                            .color(theme.text_secondary()),
                                        );
                                    });
                                });
                                row.col(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&item.original_path).size(10.5),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&item.original_path);
                                });
                                row.col(|ui| {
                                    ui.label(human_bytes(item.bytes));
                                });
                                row.col(|ui| {
                                    if item.exists_in_trash {
                                        if ui.button(t("Restore")).clicked() {
                                            action = HistoryAction::Restore {
                                                trash_path: PathBuf::from(&item.trash_path),
                                                original_path: PathBuf::from(&item.original_path),
                                            };
                                        }
                                    } else if item.restored {
                                        badge_pill(
                                            ui,
                                            theme.success().gamma_multiply(0.16),
                                            theme.success(),
                                            t("Restored"),
                                        );
                                    } else {
                                        badge_pill(
                                            ui,
                                            theme.surface_subtle(),
                                            theme.text_secondary(),
                                            t("No longer in Trash"),
                                        );
                                    }
                                });
                            });
                        }
                    });
            });
        }
    } else if state.operations.is_empty() {
        rich_empty_state(
            ui,
            theme,
            Icon::History,
            accent,
            t("No recorded history."),
            "",
            false,
        );
    } else {
        card_frame(theme, 10).show(ui, |ui| {
            // The status column fits its widest badge in this language ("Partially completed"
            // overflowed a fixed width into the size column).
            let status_width = [
                t("Status"),
                t("Completed"),
                t("Partially completed"),
                t("Failed"),
                t("Skipped"),
            ]
            .into_iter()
            .map(|label| crate::views::widgets::badge_pill_width(ui, label))
            .fold(92.0_f32, f32::max)
                + 4.0;
            TableBuilder::new(ui)
                .striped(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::initial(145.0))
                .column(Column::initial(160.0).resizable(true))
                .column(Column::remainder().clip(true))
                .column(Column::exact(status_width))
                .column(Column::initial(88.0))
                .header(24.0, |mut header| {
                    for label in [t("Date"), t("Name"), t("Path"), t("Status"), t("Size")] {
                        header.col(|ui| {
                            ui.label(RichText::new(label).strong().size(11.0));
                        });
                    }
                })
                .body(|mut body| {
                    // The cleanup engine's own summary repeats the operation's summary row.
                    let shown = state.operations.iter().filter(|operation| {
                        !(operation.event_type.as_deref() == Some("operation_summary")
                            && operation.label.as_deref()
                                == Some(tuxmaid_core::reporting::ENGINE_SUMMARY_TITLE))
                    });
                    for operation in shown {
                        body.row(28.0, |mut row| {
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(
                                        &operation.timestamp[..19.min(operation.timestamp.len())],
                                    )
                                    .size(10.5)
                                    .color(theme.text_secondary()),
                                );
                            });
                            row.col(|ui| {
                                // Recorded in English; shown in the window's language. An
                                // operation's summary carries its plan's title; any other
                                // record names an item, which is never rewritten.
                                let summary =
                                    operation.event_type.as_deref() == Some("operation_summary");
                                let name = match (operation.label.as_deref(), summary) {
                                    (Some(label), true) => {
                                        crate::localize::localized_operation_name(label, language)
                                    }
                                    (Some(label), false) => {
                                        crate::localize::localized_label(label, language)
                                    }
                                    (None, _) => operation.category.as_deref().map_or_else(
                                        || t("Operation").to_string(),
                                        |category| {
                                            crate::localize::localized_label(category, language)
                                        },
                                    ),
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(name).size(11.0).strong())
                                        .truncate(),
                                );
                            });
                            row.col(|ui| {
                                let path_text = operation.path.as_deref().unwrap_or("—");
                                ui.add(
                                    egui::Label::new(RichText::new(path_text).size(10.0))
                                        .truncate(),
                                )
                                .on_hover_text(path_text);
                            });
                            row.col(|ui| {
                                let (text, color) = match operation.status.as_str() {
                                    "success" | "completed" => (t("Completed"), theme.success()),
                                    "partial" | "completed_partially" => {
                                        (t("Partially completed"), theme.warning())
                                    }
                                    "failed" | "completed_with_errors" => {
                                        (t("Failed"), theme.danger())
                                    }
                                    _ => (t("Skipped"), theme.warning()),
                                };
                                badge_pill(ui, color.gamma_multiply(0.16), color, text);
                            });
                            row.col(|ui| {
                                let size = tuxmaid_core::reporting::record_size(operation)
                                    .map_or_else(|| "—".to_string(), human_bytes);
                                ui.label(RichText::new(size).size(10.5).strong());
                            });
                        });
                    }
                });
        });
    }

    action
}
