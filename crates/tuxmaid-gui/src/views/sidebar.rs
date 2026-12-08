//! The Pure sidebar: flat monochrome navigation rows, uppercase group headings, a thin
//! selection indicator, the original logo and the real disk capacity at the bottom.

use crate::icons::Icon;
use crate::theme::{metrics, space, text, ThemeMode};
use eframe::egui::{
    self, Color32, CornerRadius, RichText, Sense, Stroke, StrokeKind, TextureHandle,
};
use tuxmaid_core::i18n::{translate, Language};

pub const SIDEBAR_WIDTH: f32 = 204.0;
/// The sidebar with icons only, on a narrow window or when the user collapsed it.
pub const SIDEBAR_COMPACT_WIDTH: f32 = 56.0;
/// The sidebar's horizontal padding, expanded and compact.
pub const SIDEBAR_PADDING_X: i8 = 14;
pub const SIDEBAR_COMPACT_PADDING_X: i8 = 8;
/// The width a module name has in the expanded sidebar.
pub const NAV_LABEL_WIDTH: f32 =
    SIDEBAR_WIDTH - 2.0 * SIDEBAR_PADDING_X as f32 - NAV_TEXT_INSET - space::SM;
const NAV_ICON_SIZE: f32 = 15.0;
const NAV_ICON_INSET: f32 = 9.0;
const NAV_TEXT_INSET: f32 = 32.0;
const BRAND_LOGO_SIZE: f32 = 28.0;
const SELECTION_BAR_WIDTH: f32 = 2.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarDiskSummary {
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum NavTab {
    Dashboard,
    SystemMonitor,
    Hardware,
    SmartClean,
    ProjectPurge,
    DeveloperStorage,
    MemoryManagement,
    StorageTreemap,
    DuplicateFinder,
    LargeFiles,
    SmartDownloads,
    BrowserPrivacy,
    History,
    Services,
    Startup,
    Packages,
    Hosts,
    Snapshots,
    Settings,
}

const OVERVIEW_TABS: &[NavTab] = &[
    NavTab::Dashboard,
    NavTab::SystemMonitor,
    NavTab::MemoryManagement,
    NavTab::Hardware,
];

const CLEANUP_TABS: &[NavTab] = &[
    NavTab::SmartClean,
    NavTab::ProjectPurge,
    NavTab::DeveloperStorage,
];

const ANALYSIS_TABS: &[NavTab] = &[
    NavTab::StorageTreemap,
    NavTab::DuplicateFinder,
    NavTab::LargeFiles,
    NavTab::SmartDownloads,
    NavTab::BrowserPrivacy,
    NavTab::Snapshots,
];

const SYSTEM_TABS: &[NavTab] = &[
    NavTab::Services,
    NavTab::Startup,
    NavTab::Packages,
    NavTab::Hosts,
    NavTab::History,
    NavTab::Settings,
];

impl NavTab {
    pub fn title(self, language: Language) -> &'static str {
        translate(
            match self {
                Self::Dashboard => "Dashboard",
                Self::SystemMonitor => "System Monitor",
                Self::Hardware => "Hardware & Health",
                Self::SmartClean => "Smart Clean",
                Self::ProjectPurge => "Project Purge",
                Self::DeveloperStorage => "Developer Storage",
                Self::MemoryManagement => "Processes",
                Self::StorageTreemap => "Storage Treemap",
                Self::DuplicateFinder => "Duplicate Finder",
                Self::LargeFiles => "Large & Old Files",
                Self::SmartDownloads => "Smart Downloads",
                Self::BrowserPrivacy => "Browser Privacy",
                Self::History => "History & Recovery",
                Self::Services => "Services",
                Self::Startup => "Startup Apps",
                Self::Packages => "Packages",
                Self::Hosts => "Hosts",
                Self::Snapshots => "Snapshots",
                Self::Settings => "Settings",
            },
            language,
        )
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Dashboard => Icon::Dashboard,
            Self::SystemMonitor => Icon::Activity,
            Self::Hardware => Icon::Chip,
            Self::SmartClean => Icon::Clean,
            Self::ProjectPurge => Icon::Purge,
            Self::DeveloperStorage => Icon::Developer,
            Self::MemoryManagement => Icon::Processes,
            Self::StorageTreemap => Icon::Treemap,
            Self::DuplicateFinder => Icon::Duplicates,
            Self::LargeFiles => Icon::LargeFiles,
            Self::SmartDownloads => Icon::Downloads,
            Self::BrowserPrivacy => Icon::Browser,
            Self::History => Icon::History,
            Self::Services => Icon::Service,
            Self::Startup => Icon::Startup,
            Self::Packages => Icon::Package,
            Self::Hosts => Icon::Network,
            Self::Snapshots => Icon::HardDrive,
            Self::Settings => Icon::Settings,
        }
    }
}

/// Sidebar sections in presentation order. Every [`NavTab`] appears exactly once.
pub fn navigation_groups() -> [(&'static str, &'static [NavTab]); 4] {
    [
        ("Overview", OVERVIEW_TABS),
        ("Cleanup", CLEANUP_TABS),
        ("Storage", ANALYSIS_TABS),
        ("System", SYSTEM_TABS),
    ]
}

pub fn navigation_tabs() -> impl Iterator<Item = NavTab> {
    navigation_groups()
        .into_iter()
        .flat_map(|(_, tabs)| tabs.iter().copied())
}

/// Stable id so keyboard focus and arrows can target a sidebar row.
pub fn nav_row_id(tab: NavTab) -> egui::Id {
    egui::Id::unique(("tuxmaid_sidebar_nav", tab as usize))
}

pub fn render_sidebar(
    ui: &mut egui::Ui,
    current_tab: &mut NavTab,
    language: Language,
    theme_mode: &mut ThemeMode,
    logo: Option<&TextureHandle>,
) {
    render_sidebar_with_status(ui, current_tab, language, theme_mode, logo, None, false);
}

pub fn render_sidebar_with_status(
    ui: &mut egui::Ui,
    current_tab: &mut NavTab,
    language: Language,
    theme_mode: &mut ThemeMode,
    logo: Option<&TextureHandle>,
    disk_summary: Option<&SidebarDiskSummary>,
    compact: bool,
) {
    ui.add_space(space::MD);
    if compact {
        // Icons only: the logo, every module as an icon with its name as tooltip and accessible
        // label, and the theme switch. The disk summary needs the width and is left out.
        ui.vertical_centered(|ui| brand_mark(ui, theme_mode, logo));
    } else {
        ui.horizontal(|ui| {
            brand_mark(ui, theme_mode, logo);
            ui.add_space(space::SM);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("TuxMaid")
                        .size(17.0)
                        .strong()
                        .color(theme_mode.text_primary()),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(translate("Local system utility", language))
                            .size(text::META)
                            .color(theme_mode.text_secondary()),
                    )
                    .truncate(),
                );
            });
        });
    }

    ui.add_space(space::MD);

    // The navigation scrolls inside the space above a pinned footer. Splitting the panel first
    // means the footer can never overlap the last row; a window too short for all 13 modules
    // shows a permanent scrollbar instead of hiding an entry or clipping it under the footer.
    let (content_rect, footer_rect) = crate::views::widgets::split_footer(ui, 64.0);
    // A short window tightens the rows so all 13 modules stay on screen; a normal window keeps
    // the reference row height.
    let row_height = if ui.ctx().content_rect().height() < 700.0 {
        28.0
    } else {
        metrics::NAV_ROW_HEIGHT
    };

    ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
        crate::layout::show_scroll_handles(ui);
        egui::ScrollArea::vertical()
            .id_salt("sidebar_navigation")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .auto_shrink([false, false])
            .max_height(content_rect.height())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (group, tabs) in navigation_groups() {
                    if group != "Overview" {
                        ui.add_space(4.0);
                    }
                    if compact {
                        // A thin rule separates the groups where their names do not fit.
                        if group != "Overview" {
                            separator_rule(ui, theme_mode);
                            ui.add_space(4.0);
                        }
                        for tab in tabs {
                            nav_row(
                                ui,
                                current_tab,
                                *tab,
                                language,
                                theme_mode,
                                row_height,
                                true,
                            );
                        }
                        continue;
                    }
                    ui.add_space(1.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(translate(group, language).to_uppercase())
                                .size(10.0)
                                .strong()
                                .color(theme_mode.text_secondary()),
                        )
                        .truncate(),
                    );
                    ui.add_space(1.0);
                    for tab in tabs {
                        nav_row(
                            ui,
                            current_tab,
                            *tab,
                            language,
                            theme_mode,
                            row_height,
                            false,
                        );
                    }
                }
                if let (Some(disk), false) = (disk_summary, compact) {
                    ui.add_space(space::MD);
                    separator_rule(ui, theme_mode);
                    ui.add_space(space::MD);
                    disk_summary_widget(ui, theme_mode, language, disk);
                    ui.add_space(space::SM);
                }
            });
    });

    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
            separator_rule(ui, theme_mode);
            ui.add_space(space::SM);
            appearance_toggle(ui, language, theme_mode, compact);
        });
    });
}

fn separator_rule(ui: &mut egui::Ui, theme: &ThemeMode) {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(0), theme.separator_color());
}

fn appearance_toggle(
    ui: &mut egui::Ui,
    language: Language,
    theme_mode: &mut ThemeMode,
    compact: bool,
) {
    let (icon_kind, label, next) = match theme_mode {
        ThemeMode::Dark => (Icon::Sun, "Light", ThemeMode::Light),
        ThemeMode::Light => (Icon::Moon, "Dark", ThemeMode::Dark),
    };
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, metrics::NAV_ROW_HEIGHT), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme_mode.hover_fill());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(icon_center_x(rect, compact), rect.center().y),
        egui::vec2(NAV_ICON_SIZE, NAV_ICON_SIZE),
    );
    crate::icons::paint_icon(
        ui.painter(),
        icon_rect,
        icon_kind,
        theme_mode.text_secondary(),
    );
    let response = if compact {
        response.on_hover_text(translate(label, language))
    } else {
        ui.painter().text(
            egui::pos2(rect.left() + NAV_TEXT_INSET, rect.center().y),
            egui::Align2::LEFT_CENTER,
            translate(label, language),
            egui::FontId::proportional(text::NAV),
            theme_mode.text_secondary(),
        );
        response
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, translate(label, language))
    });
    crate::views::widgets::follow_focus(&response);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            egui::Stroke::new(1.5_f32, theme_mode.focus_ring()),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        *theme_mode = next;
    }
}

fn disk_summary_widget(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    language: Language,
    disk: &SidebarDiskSummary,
) {
    let frac = if disk.total_bytes > 0 {
        (disk.used_bytes as f32 / disk.total_bytes as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new(translate("Home Storage", language))
                    .size(text::META)
                    .strong()
                    .color(theme.text_primary()),
            )
            .truncate(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}%", (frac * 100.0).round() as u32))
                    .size(text::META)
                    .color(theme.text_secondary()),
            );
        });
    });
    ui.add_space(6.0);
    let width = ui.available_width().max(24.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), theme.separator_color());
    let fill_width = (rect.width() * frac).max(3.0).min(rect.width());
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, egui::vec2(fill_width, rect.height())),
        CornerRadius::same(3),
        if frac >= 0.9 {
            theme.danger()
        } else {
            theme.accent()
        },
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "{} {}",
                    tuxmaid_core::system::human_bytes(disk.used_bytes),
                    translate("used", language)
                ))
                .size(10.0)
                .color(theme.text_secondary()),
            )
            .truncate(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(tuxmaid_core::system::human_bytes(disk.total_bytes))
                    .size(10.0)
                    .color(theme.text_secondary()),
            );
        });
    });
}

fn brand_mark(ui: &mut egui::Ui, theme: &ThemeMode, logo: Option<&TextureHandle>) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(BRAND_LOGO_SIZE, BRAND_LOGO_SIZE), Sense::hover());
    match logo {
        Some(texture) => {
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            crate::icons::paint_icon(ui.painter(), rect, Icon::Clean, theme.text_primary());
        }
    }
}

fn nav_row(
    ui: &mut egui::Ui,
    current_tab: &mut NavTab,
    tab: NavTab,
    language: Language,
    theme_mode: &ThemeMode,
    row_height: f32,
    compact: bool,
) {
    let selected = *current_tab == tab;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, row_height), Sense::hover());
    let response = ui.interact(rect, nav_row_id(tab), Sense::click());
    let title = tab.title(language);
    // In the compact sidebar the name is the tooltip; the accessible label is the same as always.
    let response = if compact {
        response.on_hover_text(title)
    } else {
        response
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, title)
    });

    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(0), theme_mode.selected_surface());
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(SELECTION_BAR_WIDTH, rect.height())),
            CornerRadius::same(0),
            theme_mode.accent(),
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme_mode.hover_fill());
    }
    crate::views::widgets::follow_focus(&response);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, theme_mode.accent()),
            StrokeKind::Inside,
        );
    }

    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(icon_center_x(rect, compact), rect.center().y),
        egui::vec2(NAV_ICON_SIZE, NAV_ICON_SIZE),
    );
    crate::icons::paint_icon(
        ui.painter(),
        icon_rect,
        tab.icon(),
        if selected {
            theme_mode.text_primary()
        } else {
            theme_mode.text_secondary()
        },
    );

    if compact {
        if response.clicked() {
            *current_tab = tab;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        return;
    }
    let text_color = if selected {
        theme_mode.text_primary()
    } else {
        theme_mode.text_secondary()
    };
    let mut font = egui::FontId::proportional(text::NAV);
    if selected {
        font.size += 0.2;
    }
    let galley = egui::WidgetText::from(RichText::new(title).font(font).color(text_color))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (rect.right() - space::SM - (rect.left() + NAV_TEXT_INSET)).max(0.0),
            egui::TextStyle::Body,
        );
    ui.painter().galley(
        egui::pos2(
            rect.left() + NAV_TEXT_INSET,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );

    if response.clicked() {
        *current_tab = tab;
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// Where a row's icon sits: at the text inset normally, centred in the compact sidebar.
fn icon_center_x(rect: egui::Rect, compact: bool) -> f32 {
    if compact {
        rect.center().x
    } else {
        rect.left() + NAV_ICON_INSET + NAV_ICON_SIZE / 2.0
    }
}

/// The top bar's button that shows or hides the module names in the sidebar. Returns true when
/// clicked.
pub fn sidebar_toggle(
    ui: &mut egui::Ui,
    theme_mode: &ThemeMode,
    compact: bool,
    language: Language,
) -> bool {
    let label = translate(
        if compact {
            "Show module names"
        } else {
            "Hide module names"
        },
        language,
    );
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme_mode.hover_fill());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    crate::views::widgets::follow_focus(&response);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.5_f32, theme_mode.focus_ring()),
            StrokeKind::Inside,
        );
    }
    crate::icons::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
        Icon::Sidebar,
        theme_mode.text_secondary(),
    );
    response.on_hover_text(label).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module, in sidebar order.
    const ALL: [NavTab; 19] = [
        NavTab::Dashboard,
        NavTab::SystemMonitor,
        NavTab::Hardware,
        NavTab::SmartClean,
        NavTab::ProjectPurge,
        NavTab::DeveloperStorage,
        NavTab::MemoryManagement,
        NavTab::StorageTreemap,
        NavTab::DuplicateFinder,
        NavTab::LargeFiles,
        NavTab::SmartDownloads,
        NavTab::BrowserPrivacy,
        NavTab::History,
        NavTab::Services,
        NavTab::Startup,
        NavTab::Packages,
        NavTab::Hosts,
        NavTab::Snapshots,
        NavTab::Settings,
    ];

    #[test]
    fn every_module_name_fits_the_sidebar_in_both_languages() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        // egui's bundled face; desktop faces such as Noto Sans run up to about 8 % wider, so the
        // name must leave that much room. The selected row is drawn 0.2 points larger.
        let room = NAV_LABEL_WIDTH / 1.1;
        for language in [Language::English, Language::Turkish] {
            for tab in ALL {
                let title = tab.title(language);
                let width = ctx.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(
                            title.to_string(),
                            egui::FontId::proportional(text::NAV + 0.2),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                });
                assert!(
                    width <= room,
                    "{title:?} is {width:.0} points; room {room:.0}"
                );
            }
        }
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
    }
}
