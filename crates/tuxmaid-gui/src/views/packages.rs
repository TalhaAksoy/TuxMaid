//! Packages: what the distribution's own package manager has installed. Read-only in this version.

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{card_frame, page_header, selection_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::packages::{PackageInventory, PackageRow, Reason};
use tuxmaid_core::system::human_bytes;
use tuxmaid_linux::packages::Manager;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackageFilter {
    #[default]
    All,
    Explicit,
    Dependencies,
    Orphans,
    Essential,
}

#[derive(Default)]
pub struct PackagesViewState {
    pub inventories: Vec<(Manager, Result<PackageInventory, String>)>,
    pub loading: bool,
    pub loaded: bool,
    pub selected: usize,
    pub filter: PackageFilter,
    pub search: String,
}

pub enum PackagesAction {
    None,
    Refresh,
    /// Review cleaning this manager's download cache with its own command.
    StageCacheClean(tuxmaid_core::packages::CacheManager),
    /// Review uninstalling exactly these packages.
    StageRemoval(Manager, Vec<String>),
}

fn matches(row: &PackageRow, filter: PackageFilter, search: &str) -> bool {
    let wanted = match filter {
        PackageFilter::All => true,
        PackageFilter::Explicit => row.reason == Reason::Explicit,
        PackageFilter::Dependencies => row.reason == Reason::Dependency,
        PackageFilter::Orphans => row.orphan,
        PackageFilter::Essential => row.essential.is_some(),
    };
    let search = search.trim().to_lowercase();
    wanted
        && (search.is_empty()
            || row.name.to_lowercase().contains(&search)
            || row.summary.to_lowercase().contains(&search))
}

pub fn render_packages_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &mut PackagesViewState,
    language: Language,
) -> PackagesAction {
    let mut action = PackagesAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Packages"),
        t("Installed packages, read from your distribution's own package manager. Read-only in this version: nothing is installed, removed or cleaned."),
        t("Refresh"),
        !state.loading,
    ) {
        action = PackagesAction::Refresh;
    }
    ui.add_space(space::SM);

    if state.loading && !state.loaded {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(t("Reading the package database…")).color(theme.text_secondary()),
            );
        });
        return action;
    }
    if state.inventories.is_empty() {
        ui.label(
            RichText::new(t(
                "No supported package manager was found (pacman, dpkg or rpm).",
            ))
            .color(theme.text_secondary()),
        );
        return action;
    }

    if state.inventories.len() > 1 {
        ui.horizontal(|ui| {
            for (index, (manager, _)) in state.inventories.iter().enumerate() {
                if selection_button(ui, theme, manager.name(), state.selected == index) {
                    state.selected = index;
                }
            }
        });
        ui.add_space(space::SM);
    }
    let selected = state.selected.min(state.inventories.len() - 1);
    let inventory = match &state.inventories[selected].1 {
        Ok(inventory) => inventory,
        Err(error) => {
            ui.label(
                RichText::new(format!(
                    "{}: {error}",
                    t("The package list could not be read")
                ))
                .color(theme.warning()),
            );
            return action;
        }
    };

    card_frame(theme, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            icon(ui, Icon::Package, theme.text_secondary(), 14.0);
            ui.label(
                RichText::new(format!(
                    "{} · {} {} · {} {} · {} {}",
                    inventory.manager.name(),
                    inventory.rows.len(),
                    t("packages"),
                    inventory.essential_count(),
                    t("essential"),
                    inventory.orphan_count(),
                    t("orphans"),
                ))
                .size(text::BODY),
            );
        });
        ui.label(
            RichText::new(format!(
                "{} {}",
                t("Installed size reported by the package manager:"),
                human_bytes(inventory.installed_bytes)
            ))
            .size(text::META)
            .color(theme.text_secondary()),
        );
        let cache = match (&inventory.cache_dir, inventory.cache_bytes) {
            (Some(dir), Some(bytes)) => format!(
                "{} {} · {}",
                t("Download cache:"),
                human_bytes(bytes),
                dir.display()
            ),
            _ => format!("{} {}", t("Download cache:"), t("unavailable")),
        };
        ui.label(
            RichText::new(cache)
                .size(text::META)
                .color(theme.text_secondary()),
        );
        if let Some(manager) = tuxmaid_core::packages::CacheManager::from_manager(inventory.manager)
        {
            if inventory.cache_bytes.unwrap_or(0) > 0
                && crate::views::widgets::quiet_button(ui, theme, t("Review cache cleaning"), true)
                    .clicked()
            {
                action = PackagesAction::StageCacheClean(manager);
            }
        }
        for note in &inventory.notes {
            ui.label(RichText::new(note).size(text::META).color(theme.warning()));
        }
    });
    ui.add_space(space::SM);

    ui.horizontal(|ui| {
        let mut filters = vec![
            (PackageFilter::All, "All"),
            (PackageFilter::Explicit, "Installed on request"),
            (PackageFilter::Dependencies, "Dependencies"),
        ];
        if inventory.manager == Manager::Pacman {
            filters.push((PackageFilter::Orphans, "Orphans"));
        }
        filters.push((PackageFilter::Essential, "Essential"));
        for (filter, label) in filters {
            if selection_button(ui, theme, t(label), state.filter == filter) {
                state.filter = filter;
            }
        }
        ui.separator();
        icon(ui, Icon::Search, theme.text_secondary(), 14.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.search)
                .hint_text(t("Search"))
                .desired_width(200.0),
        );
    });
    ui.add_space(space::SM);

    let visible: Vec<&PackageRow> = inventory
        .rows
        .iter()
        .filter(|row| matches(row, state.filter, &state.search))
        .collect();
    if visible.is_empty() {
        ui.label(RichText::new(t("No package matches.")).color(theme.text_secondary()));
        return action;
    }
    // Orphans are only ever removed by this explicit, reviewed choice.
    if state.filter == PackageFilter::Orphans {
        let orphans: Vec<String> = visible
            .iter()
            .filter(|row| row.essential.is_none())
            .map(|row| row.name.clone())
            .collect();
        let label = format!(
            "{} ({})",
            t("Review removal of these orphans"),
            orphans.len()
        );
        if !orphans.is_empty()
            && crate::views::widgets::quiet_button(ui, theme, &label, true).clicked()
        {
            action = PackagesAction::StageRemoval(inventory.manager, orphans);
        }
        ui.add_space(space::XS);
    }

    let row_height = 46.0;
    egui::ScrollArea::vertical()
        .id_salt("packages_list")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, visible.len(), |ui, range| {
            for row in &visible[range] {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_height(row_height - 8.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&row.name).size(text::BODY));
                                    if row.essential.is_some() {
                                        icon(ui, Icon::Lock, theme.text_secondary(), 11.0);
                                    }
                                    ui.label(
                                        RichText::new(&row.version)
                                            .size(text::META)
                                            .color(theme.text_secondary()),
                                    );
                                });
                                let mut detail = vec![match row.reason {
                                    Reason::Explicit => t("installed on request").to_string(),
                                    Reason::Dependency => t("dependency").to_string(),
                                    Reason::Unknown => t("install reason not recorded").to_string(),
                                }];
                                if row.orphan {
                                    detail.push(t("orphan: nothing requires it").to_string());
                                }
                                if let Some(reason) = row.essential {
                                    detail.push(format!("{}: {}", t("essential"), t(reason)));
                                }
                                if !row.summary.is_empty() {
                                    detail.push(row.summary.clone());
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(detail.join(" · "))
                                            .size(text::META)
                                            .color(theme.text_secondary()),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if row.essential.is_none()
                                        && crate::views::widgets::quiet_button(
                                            ui,
                                            theme,
                                            t("Remove…"),
                                            true,
                                        )
                                        .clicked()
                                    {
                                        action = PackagesAction::StageRemoval(
                                            inventory.manager,
                                            vec![row.name.clone()],
                                        );
                                    }
                                    ui.label(
                                        RichText::new(
                                            row.bytes
                                                .map(human_bytes)
                                                .unwrap_or_else(|| t("size unknown").to_string()),
                                        )
                                        .size(text::META)
                                        .color(theme.text_secondary()),
                                    );
                                },
                            );
                        });
                    });
            }
        });
    action
}
