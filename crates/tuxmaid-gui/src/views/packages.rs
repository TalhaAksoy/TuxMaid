//! Packages: what the distribution's own package manager has installed, the updates its metadata
//! already lists, Flatpak and Snap applications, and repositories. Reading never refreshes
//! metadata; removal, cache cleaning and repository changes are reviewed first.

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackagesMode {
    #[default]
    Installed,
    Updates,
    Apps,
    Repositories,
}

pub type UpdateListings = Vec<(
    Manager,
    Result<tuxmaid_linux::package_details::UpdateListing, String>,
)>;

/// Flatpak and Snap, each `None` when the tool is not installed.
#[derive(Clone, Debug, Default)]
pub struct AppInventories {
    pub flatpak: Option<Result<Vec<tuxmaid_linux::package_details::FlatpakRef>, String>>,
    pub snap: Option<Result<Vec<tuxmaid_linux::package_details::SnapPackage>, String>>,
}

#[derive(Default)]
pub struct PackagesViewState {
    pub mode: PackagesMode,
    pub updates: Option<UpdateListings>,
    pub updates_loading: bool,
    pub apps: Option<AppInventories>,
    pub apps_loading: bool,
    /// The package whose details are shown, and its details once read.
    pub details_for: Option<(Manager, String)>,
    pub details: Option<Result<tuxmaid_linux::package_details::PackageDetails, String>>,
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
    LoadUpdates,
    LoadApps,
    /// Read the details of one installed package.
    LoadDetails(Manager, String),
    CloseDetails,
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
    crate::layout::scroll_bar_beside_content(ui);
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
                                        let response = quiet_button(
                                            ui,
                                            theme,
                                            label,
                                            allowed && crate::views::widgets::can_change_system(),
                                        );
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

/// The details card of the selected package. Clicking a dependency opens its details.
fn render_details(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &PackagesViewState,
    name: &str,
    language: Language,
) -> Option<PackagesAction> {
    let t = |key| translate(key, language);
    let mut action = None;
    card_frame(theme, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(text::SECTION));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if quiet_button(ui, theme, t("Close"), true).clicked() {
                    action = Some(PackagesAction::CloseDetails);
                }
            });
        });
        let manager = match &state.details_for {
            Some((manager, _)) => *manager,
            None => return,
        };
        let details = match &state.details {
            None => {
                ui.spinner();
                return;
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).color(theme.warning()));
                return;
            }
            Some(Ok(details)) => details,
        };
        let facts: Vec<String> = details
            .fields
            .iter()
            .map(|(label, value)| format!("{}: {value}", t(label)))
            .collect();
        ui.add(
            egui::Label::new(
                RichText::new(facts.join(" · "))
                    .size(text::META)
                    .color(theme.text_secondary()),
            )
            .wrap(),
        );
        let mut names = |ui: &mut egui::Ui, label: &'static str, list: &[String]| {
            ui.add_space(space::XS);
            ui.label(RichText::new(format!("{} ({})", t(label), list.len())).size(text::BODY));
            if list.is_empty() {
                ui.label(
                    RichText::new(t("none"))
                        .size(text::META)
                        .color(theme.text_secondary()),
                );
                return;
            }
            crate::layout::scroll_bar_beside_content(ui);
            egui::ScrollArea::vertical()
                .id_salt(("package_details", label))
                .max_height(60.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for dependency in list {
                            if ui
                                .link(RichText::new(dependency).size(text::META))
                                .clicked()
                            {
                                action =
                                    Some(PackagesAction::LoadDetails(manager, dependency.clone()));
                            }
                        }
                    });
                });
        };
        names(ui, "Depends on", &details.depends);
        names(ui, "Needed by", &details.required_by);
        if !details.optional_for.is_empty() {
            names(ui, "Optional for", &details.optional_for);
        }
    });
    action
}

fn render_updates(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &PackagesViewState,
    language: Language,
) -> PackagesAction {
    let t = |key| translate(key, language);
    let mut action = PackagesAction::None;
    ui.label(
        RichText::new(t("Read from the package manager's metadata already on this computer; TuxMaid never refreshes it and never installs updates. Use your distribution's updater to upgrade."))
            .size(text::META)
            .color(theme.text_secondary()),
    );
    if quiet_button(ui, theme, t("Read again"), !state.updates_loading).clicked() {
        action = PackagesAction::LoadUpdates;
    }
    ui.add_space(space::SM);
    let Some(all) = &state.updates else {
        ui.spinner();
        return action;
    };
    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("updates")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (manager, listing) in all {
                let listing = match listing {
                    Ok(listing) => listing,
                    Err(error) => {
                        ui.label(
                            RichText::new(format!("{}: {error}", manager.name()))
                                .color(theme.warning()),
                        );
                        continue;
                    }
                };
                card_frame(theme, 12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!(
                            "{} · {} {}",
                            listing.tool,
                            listing.updates.len(),
                            t("updates listed")
                        ))
                        .size(text::SECTION),
                    );
                    let age = match listing.metadata_modified {
                        Some(time) => {
                            let old = time
                                .elapsed()
                                .is_ok_and(|age| age.as_secs() > 7 * 24 * 3600);
                            let text = format!(
                                "{} {}",
                                t("Metadata last refreshed:"),
                                tuxmaid_linux::timefmt::local_naive(time)
                            );
                            (text, if old { theme.warning() } else { theme.text_secondary() })
                        }
                        None => (
                            format!("{} {}", t("Metadata last refreshed:"), t("unavailable")),
                            theme.text_secondary(),
                        ),
                    };
                    ui.label(RichText::new(age.0).size(text::META).color(age.1));
                    for note in &listing.notes {
                        ui.label(RichText::new(note).size(text::META).color(theme.warning()));
                    }
                    if *manager == Manager::Pacman && !listing.updates.is_empty() {
                        ui.label(
                            RichText::new(t("Arch-based systems are upgraded as a whole (pacman -Syu); updating single packages is a partial upgrade and is not supported."))
                                .size(text::META)
                                .color(theme.text_secondary()),
                        );
                    }
                    ui.add_space(space::XS);
                    for update in &listing.updates {
                        ui.label(
                            RichText::new(format!(
                                "{:<32} {} → {}{}",
                                update.name,
                                update.installed.as_deref().unwrap_or(t("new")),
                                update.available,
                                update
                                    .repository
                                    .as_deref()
                                    .map(|r| format!("  ({r})"))
                                    .unwrap_or_default()
                            ))
                            .monospace()
                            .size(text::META),
                        );
                    }
                });
                ui.add_space(space::SM);
            }
        });
    action
}

fn render_apps(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &PackagesViewState,
    language: Language,
) -> PackagesAction {
    let t = |key| translate(key, language);
    let Some(apps) = &state.apps else {
        ui.spinner();
        return PackagesAction::None;
    };
    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("apps")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(RichText::new("Flatpak").size(text::SECTION));
            match &apps.flatpak {
                None => {
                    ui.label(
                        RichText::new(t("Flatpak is not installed."))
                            .color(theme.text_secondary()),
                    );
                }
                Some(Err(error)) => {
                    ui.label(RichText::new(error).color(theme.warning()));
                }
                Some(Ok(refs)) => {
                    let total: u64 = refs.iter().filter_map(|r| r.bytes).sum();
                    ui.label(
                        RichText::new(format!(
                            "{} {} · {} {} · {}",
                            refs.iter().filter(|r| !r.runtime).count(),
                            t("applications"),
                            refs.iter().filter(|r| r.runtime).count(),
                            t("runtimes"),
                            human_bytes(total)
                        ))
                        .size(text::META)
                        .color(theme.text_secondary()),
                    );
                    for r in refs {
                        ui.label(
                            RichText::new(format!(
                                "{:<44} {:<12} {:<10} {:<8} {:<7} {}{}",
                                r.application,
                                r.branch,
                                r.origin,
                                r.installation,
                                r.bytes.map(human_bytes).unwrap_or_default(),
                                r.name,
                                if r.runtime {
                                    format!(" · {}", t("runtime"))
                                } else {
                                    String::new()
                                }
                            ))
                            .monospace()
                            .size(text::META),
                        );
                    }
                }
            }
            ui.add_space(space::SM);
            ui.label(RichText::new("Snap").size(text::SECTION));
            match &apps.snap {
                None => {
                    ui.label(
                        RichText::new(t("Snap is not installed.")).color(theme.text_secondary()),
                    );
                }
                Some(Err(error)) => {
                    ui.label(RichText::new(error).color(theme.warning()));
                }
                Some(Ok(snaps)) => {
                    for s in snaps {
                        ui.label(
                            RichText::new(format!(
                                "{:<28} {:<16} {:<6} {:<18} {}",
                                s.name, s.version, s.revision, s.tracking, s.notes
                            ))
                            .monospace()
                            .size(text::META),
                        );
                    }
                }
            }
            ui.add_space(space::SM);
            ui.label(
                RichText::new(t("Flatpak and Snap applications are listed only; remove them with their own tools or your software center."))
                    .size(text::META)
                    .color(theme.text_secondary()),
            );
        });
    PackagesAction::None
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
        for (mode, label) in [
            (PackagesMode::Installed, "Installed packages"),
            (PackagesMode::Updates, "Updates"),
            (PackagesMode::Apps, "Flatpak and Snap"),
            (PackagesMode::Repositories, "Repositories"),
        ] {
            if selection_button(ui, theme, t(label), state.mode == mode) {
                state.mode = mode;
                match mode {
                    PackagesMode::Repositories
                        if state.repositories.is_none() && !state.repositories_loading =>
                    {
                        action = PackagesAction::LoadRepositories;
                    }
                    PackagesMode::Updates if state.updates.is_none() && !state.updates_loading => {
                        action = PackagesAction::LoadUpdates;
                    }
                    PackagesMode::Apps if state.apps.is_none() && !state.apps_loading => {
                        action = PackagesAction::LoadApps;
                    }
                    _ => {}
                }
            }
        }
    });
    ui.add_space(space::SM);
    crate::views::widgets::privileged_notice(ui, theme, language);
    let secondary = match state.mode {
        PackagesMode::Repositories => Some(render_repositories(ui, theme, state, language)),
        PackagesMode::Updates => Some(render_updates(ui, theme, state, language)),
        PackagesMode::Apps => Some(render_apps(ui, theme, state, language)),
        PackagesMode::Installed => None,
    };
    if let Some(secondary) = secondary {
        if matches!(action, PackagesAction::None) {
            action = secondary;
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
                && crate::views::widgets::quiet_button(
                    ui,
                    theme,
                    t("Review cache cleaning"),
                    crate::views::widgets::can_change_system(),
                )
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

    if let Some((manager, name)) = state.details_for.clone() {
        if manager == inventory.manager {
            if let Some(next) = render_details(ui, theme, state, &name, language) {
                action = next;
            }
            ui.add_space(space::SM);
        }
    }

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
            && crate::views::widgets::quiet_button(
                ui,
                theme,
                &label,
                crate::views::widgets::can_change_system(),
            )
            .clicked()
        {
            action = PackagesAction::StageRemoval(inventory.manager, orphans);
        }
        ui.add_space(space::XS);
    }

    let row_height = 46.0;
    crate::layout::scroll_bar_beside_content(ui);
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
                                    let name = ui.add(
                                        egui::Label::new(RichText::new(&row.name).size(text::BODY))
                                            .sense(egui::Sense::click()),
                                    );
                                    if name.clicked() {
                                        action = PackagesAction::LoadDetails(
                                            inventory.manager,
                                            row.name.clone(),
                                        );
                                    }
                                    name.on_hover_cursor(egui::CursorIcon::PointingHand);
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
                                            crate::views::widgets::can_change_system(),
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
