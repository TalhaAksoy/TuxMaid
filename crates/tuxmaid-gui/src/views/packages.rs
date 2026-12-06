//! Packages: what the distribution's own package manager has installed. Read-only in this version.

use crate::icons::{icon, Icon};
use crate::theme::{space, text, ThemeMode};
use crate::views::widgets::{card_frame, page_header, quiet_button, selection_button};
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
    /// Repositories instead of installed packages.
    pub show_repositories: bool,
    pub repositories: Option<tuxmaid_linux::repos::RepositoryListing>,
    pub repositories_loading: bool,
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
    LoadRepositories,
    /// Review enabling (true) or disabling (false) one DNF or Zypper repository.
    StageRepositoryToggle(Box<tuxmaid_linux::repos::Repository>, bool),
}

fn render_repositories(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &PackagesViewState,
    language: Language,
) -> PackagesAction {
    use tuxmaid_linux::repos::{RepoManager, SignatureCheck};
    let t = |key| translate(key, language);
    let mut action = PackagesAction::None;
    let Some(all) = &state.repositories else {
        ui.spinner();
        return action;
    };
    egui::ScrollArea::vertical()
        .id_salt("repositories")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (manager, result) in all {
                ui.label(RichText::new(manager.name()).size(text::SECTION));
                let repos = match result {
                    Ok(repos) => repos,
                    Err(error) => {
                        ui.label(RichText::new(error).color(theme.warning()));
                        continue;
                    }
                };
                for repo in repos {
                    card_frame(theme, 8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&repo.name).size(text::BODY));
                            ui.label(
                                RichText::new(if repo.enabled {
                                    t("Enabled")
                                } else {
                                    t("Disabled")
                                })
                                .size(text::META)
                                .color(if repo.enabled {
                                    theme.success()
                                } else {
                                    theme.text_secondary()
                                }),
                            );
                            if repo.distribution {
                                ui.label(
                                    RichText::new(t("distribution repository"))
                                        .size(text::META)
                                        .color(theme.text_secondary()),
                                );
                            }
                            if matches!(repo.manager, RepoManager::Dnf | RepoManager::Zypper) {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let unsigned =
                                            matches!(repo.signature, SignatureCheck::Disabled(_));
                                        let (label, allowed) = if repo.enabled {
                                            (t("Disable…"), true)
                                        } else {
                                            (t("Enable…"), !unsigned)
                                        };
                                        let response = quiet_button(ui, theme, label, allowed);
                                        if !allowed {
                                            response.clone().on_disabled_hover_text(t(
                                                "Signature checking is off: TuxMaid never enables this repository",
                                            ));
                                        }
                                        if response.clicked() {
                                            action = PackagesAction::StageRepositoryToggle(
                                                Box::new(repo.clone()),
                                                !repo.enabled,
                                            );
                                        }
                                    },
                                );
                            }
                        });
                        let (signature, color) = match &repo.signature {
                            SignatureCheck::Required(detail) => (
                                format!("{} · {detail}", t("Signatures checked")),
                                theme.text_secondary(),
                            ),
                            SignatureCheck::Optional(detail) => (
                                format!("{} · {detail}", t("Signatures optional")),
                                theme.warning(),
                            ),
                            SignatureCheck::Disabled(detail) => (
                                format!(
                                    "{} · {detail}",
                                    t("Signature checking is OFF for this repository")
                                ),
                                theme.danger(),
                            ),
                            SignatureCheck::Unknown => (
                                t("Signature setting not reported").to_string(),
                                theme.text_secondary(),
                            ),
                        };
                        ui.label(RichText::new(signature).size(text::META).color(color));
                        let mut detail = Vec::new();
                        if let Some(url) = repo.urls.first() {
                            detail.push(if repo.urls.len() > 1 {
                                format!("{url} (+{})", repo.urls.len() - 1)
                            } else {
                                url.clone()
                            });
                        }
                        if let Some(priority) = repo.priority {
                            detail.push(format!("{} {priority}", t("priority")));
                        }
                        if let Some(file) = &repo.source_file {
                            detail.push(file.display().to_string());
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(detail.join(" · "))
                                    .monospace()
                                    .size(text::META)
                                    .color(theme.text_secondary()),
                            )
                            .truncate(),
                        );
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(space::SM);
            }
        });
    action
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
        t("Installed packages and repositories, read from your distribution's own package manager. Removal and cache cleaning are reviewed first and carried out by the package manager itself; nothing is installed."),
        t("Refresh"),
        !state.loading,
    ) {
        action = PackagesAction::Refresh;
    }
    ui.add_space(space::SM);

    ui.horizontal(|ui| {
        if selection_button(ui, theme, t("Installed packages"), !state.show_repositories) {
            state.show_repositories = false;
        }
        if selection_button(ui, theme, t("Repositories"), state.show_repositories) {
            state.show_repositories = true;
            if state.repositories.is_none() && !state.repositories_loading {
                action = PackagesAction::LoadRepositories;
            }
        }
    });
    ui.add_space(space::SM);
    if state.show_repositories {
        let toggle = render_repositories(ui, theme, state, language);
        if matches!(action, PackagesAction::None) {
            action = toggle;
        }
        return action;
    }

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
