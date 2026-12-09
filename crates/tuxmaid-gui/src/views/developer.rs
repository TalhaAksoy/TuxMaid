use crate::icons::{icon_badge, Icon};
use crate::scan_progress::ActiveScan;
use crate::theme::ThemeMode;
use crate::views::sidebar::NavTab;
use crate::views::widgets::{
    badge_pill, card_frame, danger_button, page_header_with_icon, rich_empty_state,
    safety_assurance_strip, scan_progress_indicator, segmented_bar,
};
use eframe::egui::{self, RichText};
use tuxmaid_core::developer::DeveloperSection;
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::system::human_bytes;

#[derive(Default)]
pub struct DeveloperStorageViewState {
    pub is_scanning: bool,
    pub sections: Vec<DeveloperSection>,
    pub has_scanned: bool,
    /// Space that other tools own and clean themselves; shown, never cleaned by TuxMaid.
    pub managed: Option<ManagedStorage>,
}

/// What the Docker engine and the systemd journal report about their own disk use.
#[derive(Clone, Debug)]
pub struct ManagedStorage {
    pub docker: Result<Vec<tuxmaid_linux::managed_storage::EngineUsage>, String>,
    pub journal: Result<u64, String>,
}

impl ManagedStorage {
    pub fn read() -> Self {
        Self {
            docker: tuxmaid_linux::managed_storage::docker_disk_usage(),
            journal: tuxmaid_linux::managed_storage::journal_disk_usage(),
        }
    }
}

fn render_managed_storage(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    managed: &ManagedStorage,
    language: Language,
    action: &mut DeveloperStorageAction,
) {
    let t = |key| translate(key, language);
    card_frame(theme, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t("Managed by other tools (read-only)")).strong());
        ui.label(
            RichText::new(t("These tools clean their own storage. TuxMaid shows the figures and the command; it does not run it."))
                .size(10.5)
                .color(theme.text_secondary()),
        );
        ui.add_space(6.0);
        match &managed.docker {
            Ok(usage) => {
                for entry in usage {
                    ui.label(
                        RichText::new(format!(
                            "Docker · {} · {} / {} {} · {} · {} {}",
                            t(&entry.kind),
                            entry.active,
                            entry.total_count,
                            t("in use"),
                            human_bytes(entry.size_bytes),
                            human_bytes(entry.reclaimable_bytes),
                            t("reclaimable")
                        ))
                        .size(11.0),
                    );
                }
                ui.label(
                    RichText::new("docker image prune · docker builder prune")
                        .monospace()
                        .size(10.0)
                        .color(theme.text_secondary()),
                );
                let build_cache = usage
                    .iter()
                    .find(|u| u.kind == "Build Cache")
                    .map(|u| u.reclaimable_bytes)
                    .unwrap_or(0);
                if build_cache > 0
                    && crate::views::widgets::quiet_button(
                        ui,
                        theme,
                        t("Review build cache removal"),
                        true,
                    )
                    .clicked()
                {
                    *action = DeveloperStorageAction::StageDockerBuildCache;
                }
            }
            Err(error) => {
                ui.label(
                    RichText::new(format!("Docker · {}: {error}", t("unavailable")))
                        .size(10.5)
                        .color(theme.text_secondary()),
                );
            }
        }
        ui.add_space(6.0);
        match &managed.journal {
            Ok(bytes) => {
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        t("System journal (files this user can read)"),
                        human_bytes(*bytes)
                    ))
                    .size(11.0),
                );
                ui.label(
                    RichText::new(t("Its size limit is SystemMaxUse= in journald.conf; `journalctl --vacuum-size` needs an administrator."))
                        .size(10.0)
                        .color(theme.text_secondary()),
                );
                crate::views::widgets::privileged_notice(ui, theme, language);
                let current = *bytes;
                ui.horizontal(|ui| {
                    // Only targets below the current size are offered; journald never goes below
                    // what it is writing to.
                    for mebibytes in [256u64, 512, 1024] {
                        let target = mebibytes * 1024 * 1024;
                        if target >= current {
                            continue;
                        }
                        let label = format!("{} {}", t("Review shrinking to"), human_bytes(target));
                        if crate::views::widgets::quiet_button(
                            ui,
                            theme,
                            &label,
                            crate::views::widgets::can_change_system(),
                        )
                        .clicked()
                        {
                            *action = DeveloperStorageAction::StageJournalVacuum(target);
                        }
                    }
                });
            }
            Err(error) => {
                ui.label(
                    RichText::new(format!("{}: {error}", t("System journal unavailable")))
                        .size(10.5)
                        .color(theme.text_secondary()),
                );
            }
        }
    });
}

pub enum DeveloperStorageAction {
    None,
    TriggerScan,
    StageClean(DeveloperSection),
    /// Review shrinking the journal to this many bytes.
    StageJournalVacuum(u64),
    StageDockerBuildCache,
}

pub use render_developer_view as render_developer_storage_view;

pub fn render_developer_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut DeveloperStorageViewState,
    progress: Option<&ActiveScan>,
    language: Language,
) -> DeveloperStorageAction {
    let mut action = DeveloperStorageAction::None;
    let t = |key| translate(key, language);
    let accent = theme.accent();

    if page_header_with_icon(
        ui,
        theme,
        NavTab::DeveloperStorage,
        t("Developer Storage"),
        t("Reclaim rebuildable caches without deleting runtimes, tools or project sources."),
        t("Scan Developer Storage"),
        !state.is_scanning,
    ) {
        action = DeveloperStorageAction::TriggerScan;
    }
    scan_progress_indicator(ui, theme, progress, language);
    ui.add_space(8.0);
    safety_assurance_strip(
        ui,
        theme,
        &[
            (Icon::Folder, theme.success(), t("Source Code Untouched")),
            (Icon::CheckCircle, accent, t("Toolchain & Build Caches")),
            (
                Icon::Shield,
                theme.warning(),
                t("Always Verify Before Deleting"),
            ),
        ],
    );
    ui.add_space(10.0);

    if !state.sections.is_empty() {
        let total_bytes: u64 = state.sections.iter().map(|s| s.bytes).sum();
        let cleanable_bytes: u64 = state
            .sections
            .iter()
            .filter(|s| s.cleanable)
            .map(|s| s.bytes)
            .sum();
        let info_bytes = total_bytes.saturating_sub(cleanable_bytes);
        if total_bytes > 0 {
            let clean_tip = format!(
                "{}: {}",
                t("Toolchain & Build Caches"),
                human_bytes(cleanable_bytes)
            );
            let info_tip = format!("{}: {}", t("Information only"), human_bytes(info_bytes));
            segmented_bar(
                ui,
                theme,
                &[
                    (
                        cleanable_bytes as f32 / total_bytes as f32,
                        accent,
                        &clean_tip,
                    ),
                    (
                        info_bytes as f32 / total_bytes as f32,
                        theme.text_secondary(),
                        &info_tip,
                    ),
                ],
                7.0,
            );
            ui.add_space(8.0);
        }
    }

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical().show(ui, |ui| {
        if state.is_scanning {
            rich_empty_state(
                ui,
                theme,
                Icon::Developer,
                accent,
                t("Scanning developer caches..."),
                t("Reclaim rebuildable caches without deleting runtimes, tools or project sources."),
                progress.is_none(),
            );
            return;
        }
        if state.sections.is_empty() {
            rich_empty_state(
                ui,
                theme,
                Icon::Developer,
                accent,
                t("No developer caches found."),
                "",
                false,
            );
            return;
        }

        for section in &state.sections {
            card_frame(theme, 12).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_clean = section.cleanable && section.bytes > 0;
                        if danger_button(ui, theme, t("Clean"), can_clean)
                            .clicked()
                        {
                            action = DeveloperStorageAction::StageClean(section.clone());
                        }
                        if !section.cleanable {
                            badge_pill(
                                ui,
                                theme.surface_subtle(),
                                theme.text_secondary(),
                                t("Information only"),
                            );
                        }
                        badge_pill(
                            ui,
                            accent.gamma_multiply(0.16),
                            accent,
                            &human_bytes(section.bytes),
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            icon_badge(
                                ui,
                                Icon::Developer,
                                accent.gamma_multiply(0.16),
                                accent,
                                30.0,
                            );
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&section.name).strong().size(13.0),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&section.name);
                                if let Some(path) = &section.path {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path)
                                                .size(10.0)
                                                .color(theme.text_secondary()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(path);
                                }
                            });
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
        if let Some(managed) = &state.managed {
            ui.add_space(4.0);
            render_managed_storage(ui, theme, managed, language, &mut action);
        }
    });

    action
}
