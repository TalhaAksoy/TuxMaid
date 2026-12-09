//! Hosts: `/etc/hosts` with reviewed edits. Edits change a local draft; nothing is written until
//! the exact difference is reviewed and authorized (the root helper writes it, with a backup).

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{card_frame, page_header, primary_button, quiet_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::hosts::{apply, HostsEdit, HostsFile, HostsLine, HostsWarning};
use tuxmaid_core::i18n::{translate, Language};

#[derive(Default)]
pub struct HostsViewState {
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    /// The file as it was read.
    pub original: Option<HostsFile>,
    /// The user's edited copy.
    pub draft: Option<HostsFile>,
    pub search: String,
    pub address: String,
    pub names: String,
    pub comment: String,
    /// Line being edited, if any (its fields fill the form).
    pub editing: Option<usize>,
    pub form_error: Option<String>,
    /// Previous versions saved by the helper: (path, file name).
    pub backups: Vec<(String, String)>,
    /// Set when a hosts change did not complete (the password dialog was cancelled, the
    /// authorization was denied or the helper failed): the next reload keeps the draft, so the
    /// user can review it again against the file as it is then.
    pub keep_draft_on_reload: bool,
    /// The draft survived a change that did not complete.
    pub draft_kept: bool,
}

pub enum HostsAction {
    None,
    Refresh,
    /// Review replacing the file with this text.
    Review(String),
    /// Review restoring the backup at this path.
    RestoreBackup(String),
}

impl HostsViewState {
    pub fn set_loaded(&mut self, result: Result<String, String>, backups: Vec<(String, String)>) {
        self.loading = false;
        self.loaded = true;
        self.backups = backups;
        match result {
            Ok(text) => {
                let file = HostsFile::parse(&text);
                let unsaved = self
                    .draft
                    .as_ref()
                    .zip(self.original.as_ref())
                    .is_some_and(|(draft, original)| draft.render() != original.render());
                self.draft_kept = self.keep_draft_on_reload && unsaved;
                if !self.draft_kept {
                    self.draft = Some(file.clone());
                }
                self.original = Some(file);
                self.error = None;
            }
            Err(error) => {
                self.original = None;
                self.draft = None;
                self.error = Some(error);
            }
        }
        self.keep_draft_on_reload = false;
        if !self.draft_kept {
            self.editing = None;
            self.form_error = None;
        }
    }
}

fn names_of(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

pub fn render_hosts_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut HostsViewState,
    language: Language,
) -> HostsAction {
    let mut action = HostsAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Hosts"),
        t("Name-to-address entries in /etc/hosts. Edits change a draft; the exact difference is reviewed, then written with a backup after administrator authorization."),
        t("Refresh"),
        !state.loading,
    ) {
        action = HostsAction::Refresh;
    }
    ui.add_space(space::SM);
    crate::views::widgets::privileged_notice(ui, theme, language);
    if state.loading && !state.loaded {
        ui.spinner();
        return action;
    }
    if let Some(error) = &state.error {
        ui.label(RichText::new(error).color(theme.warning()));
        return action;
    }
    let (Some(original), Some(draft)) = (state.original.clone(), state.draft.clone()) else {
        return action;
    };

    // Warnings about the draft.
    for warning in draft.warnings() {
        let message = match warning {
            HostsWarning::Conflict { name, lines } => format!(
                "{} {name}: {}",
                t("Conflicting addresses for"),
                lines
                    .iter()
                    .map(|l| (l + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            HostsWarning::Duplicate { name, lines } => format!(
                "{} {name}: {}",
                t("Duplicate entry for"),
                lines
                    .iter()
                    .map(|l| (l + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            HostsWarning::Invalid { line } => {
                format!("{} {}", t("Line not understood (kept as is):"), line + 1)
            }
        };
        ui.horizontal(|ui| {
            icon(ui, Icon::AlertTriangle, theme.warning(), 12.0);
            ui.label(
                RichText::new(message)
                    .size(text::META)
                    .color(theme.warning()),
            );
        });
    }

    ui.horizontal(|ui| {
        icon(ui, Icon::Search, theme.text_secondary(), 14.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.search)
                .hint_text(t("Search"))
                .desired_width(220.0),
        );
    });
    ui.add_space(space::XS);

    let query = state.search.trim().to_lowercase();
    let mut next_draft: Option<HostsFile> = None;
    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("hosts_lines")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - 230.0).max(160.0))
        .show(ui, |ui| {
            for (index, line) in draft.lines.iter().enumerate() {
                if !query.is_empty() && !line.raw().to_lowercase().contains(&query) {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:>3}", index + 1))
                            .monospace()
                            .size(text::META)
                            .color(theme.text_secondary()),
                    );
                    let color = match line {
                        HostsLine::Entry { .. } => theme.text_primary(),
                        HostsLine::Invalid(_) => theme.warning(),
                        _ => theme.text_secondary(),
                    };
                    ui.label(
                        RichText::new(line.raw())
                            .monospace()
                            .size(text::META)
                            .color(color),
                    );
                    if line.is_protected() {
                        icon(ui, Icon::Lock, theme.text_secondary(), 11.0);
                    } else if let HostsLine::Entry {
                        address,
                        names,
                        comment,
                        ..
                    } = line
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quiet_button(ui, theme, t("Remove"), true).clicked() {
                                match apply(&draft, &HostsEdit::Remove { line: index }) {
                                    Ok(file) => next_draft = Some(file),
                                    Err(error) => state.form_error = Some(error),
                                }
                            }
                            if quiet_button(ui, theme, t("Edit"), true).clicked() {
                                state.editing = Some(index);
                                state.address = address.to_string();
                                state.names = names.join(" ");
                                state.comment = comment.clone().unwrap_or_default();
                            }
                        });
                    }
                });
            }
        });
    if let Some(file) = next_draft {
        state.draft = Some(file);
        state.editing = None;
        return action;
    }

    ui.add_space(space::SM);
    card_frame(theme, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(if state.editing.is_some() {
                t("Edit entry")
            } else {
                t("Add entry")
            })
            .size(text::SECTION),
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.address)
                    .hint_text(t("IPv4 or IPv6 address"))
                    .desired_width(170.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.names)
                    .hint_text(t("Host names, separated by spaces"))
                    .desired_width(240.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.comment)
                    .hint_text(t("Comment (optional)"))
                    .desired_width(180.0),
            );
            let label = if state.editing.is_some() {
                t("Apply to draft")
            } else {
                t("Add to draft")
            };
            if primary_button(ui, theme, label, true).clicked() {
                let comment = Some(state.comment.trim().to_string()).filter(|c| !c.is_empty());
                let edit = match state.editing {
                    Some(line) => HostsEdit::Replace {
                        line,
                        address: state.address.clone(),
                        names: names_of(&state.names),
                        comment,
                    },
                    None => HostsEdit::Add {
                        address: state.address.clone(),
                        names: names_of(&state.names),
                        comment,
                    },
                };
                match apply(&draft, &edit) {
                    Ok(file) => {
                        state.draft = Some(file);
                        state.editing = None;
                        state.address.clear();
                        state.names.clear();
                        state.comment.clear();
                        state.form_error = None;
                    }
                    Err(error) => state.form_error = Some(error),
                }
            }
            if state.editing.is_some() && quiet_button(ui, theme, t("Cancel"), true).clicked() {
                state.editing = None;
            }
        });
        if let Some(error) = &state.form_error {
            ui.label(RichText::new(error).size(text::META).color(theme.warning()));
        }
    });

    ui.add_space(space::SM);
    let changes = tuxmaid_core::hosts::diff(&original, state.draft.as_ref().unwrap_or(&original));
    ui.horizontal(|ui| {
        let ready = !changes.is_empty();
        let label = format!("{} ({})", t("Review changes"), changes.len());
        if primary_button(
            ui,
            theme,
            &label,
            ready && crate::views::widgets::can_change_system(),
        )
        .clicked()
        {
            if let Some(draft) = &state.draft {
                action = HostsAction::Review(draft.render());
            }
        }
        if ready && quiet_button(ui, theme, t("Discard draft"), true).clicked() {
            state.draft = Some(original.clone());
            state.editing = None;
            state.draft_kept = false;
        }
    });
    if state.draft_kept && !changes.is_empty() {
        ui.label(
            RichText::new(t(
                "The change was not made. Your edits are kept: review them again to retry.",
            ))
            .size(text::META)
            .color(theme.text_secondary()),
        );
    }

    if !state.backups.is_empty() {
        ui.add_space(space::SM);
        ui.label(
            RichText::new(t("Previous versions saved by TuxMaid"))
                .size(text::META)
                .color(theme.text_secondary()),
        );
        for (path, name) in state.backups.iter().rev().take(5) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).monospace().size(text::META));
                if quiet_button(
                    ui,
                    theme,
                    t("Review restore"),
                    crate::views::widgets::can_change_system(),
                )
                .clicked()
                {
                    action = HostsAction::RestoreBackup(path.clone());
                }
            });
        }
    }
    action
}
