//! Deterministic headless layout regressions for populated desktop views.
//!
//! Every test renders the production view functions inside the same sidebar/central-panel shell
//! the app uses, then inspects the painted `epaint` shapes. No window, GPU or filesystem scan is
//! involved, so a collapsed row, an overflowing column or an oversized scroll area is caught
//! before a human has to look at a screenshot.

#[path = "support/ui_fixture.rs"]
mod ui_fixture;

use eframe::egui::{self, epaint, Color32, Pos2, Rect, Vec2};
use std::path::PathBuf;
use std::sync::Arc;
use tuxmaid_core::analyzer::{DirectoryEntry, MeasurementState};
use tuxmaid_core::duplicates::DuplicatePhase;
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::system::human_bytes;
use tuxmaid_gui::branding::BrandedLogo;
use tuxmaid_gui::scan_progress::{duplicate_stage, ScanProgress, ScanProgressRegistry, ScanScope};
use tuxmaid_gui::theme::ThemeMode;
use tuxmaid_gui::treemap_cache::TreemapListing;
use tuxmaid_gui::views::developer::render_developer_storage_view;
use tuxmaid_gui::views::duplicates::render_duplicates_view;
use tuxmaid_gui::views::large_files::render_large_files_view;
use tuxmaid_gui::views::project_purge::render_project_purge_view;
use tuxmaid_gui::views::sidebar::{render_sidebar, NavTab, SIDEBAR_WIDTH};
use tuxmaid_gui::views::treemap::{render_treemap_view, TreemapAction, TreemapViewState};
use tuxmaid_gui::views::widgets::trailing_label;

const CENTRAL_MARGIN_X: f32 = 18.0;
const CENTRAL_MARGIN_Y: f32 = 16.0;

fn screen_rect(size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::ZERO, size)
}

fn content_rect(size: Vec2) -> Rect {
    Rect::from_min_max(
        Pos2::new(SIDEBAR_WIDTH + CENTRAL_MARGIN_X, CENTRAL_MARGIN_Y),
        Pos2::new(size.x - CENTRAL_MARGIN_X, size.y - CENTRAL_MARGIN_Y),
    )
}

fn render_shell(
    size: Vec2,
    theme: ThemeMode,
    language: Language,
    tab: NavTab,
    mut render: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let context = egui::Context::default();
    theme.apply(&context);
    let mut logo = BrandedLogo::default();
    logo.ensure_loaded(&context);
    let mut current_tab = tab;
    let mut theme_mode = theme;
    let input = egui::RawInput {
        screen_rect: Some(screen_rect(size)),
        ..Default::default()
    };
    {
        let mut frame_output = context.run_ui(input, |root| {
            egui::Panel::left("layout_test_sidebar")
                .resizable(false)
                .exact_size(SIDEBAR_WIDTH)
                .frame(
                    egui::Frame::NONE
                        .fill(theme_mode.sidebar_bg())
                        .inner_margin(egui::Margin::symmetric(12, 0)),
                )
                .show(root, |ui| {
                    render_sidebar(
                        ui,
                        &mut current_tab,
                        language,
                        &mut theme_mode,
                        logo.texture(),
                    );
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(theme_mode.bg()).inner_margin(
                    egui::Margin::symmetric(CENTRAL_MARGIN_X as i8, CENTRAL_MARGIN_Y as i8),
                ))
                .show(root, |ui| render(ui));
        });
        // Headless frames upload no textures; their deltas are dropped on purpose.
        frame_output.textures_delta.clear();
        frame_output
    }
}

fn flatten<'a>(shape: &'a epaint::Shape, out: &mut Vec<&'a epaint::Shape>) {
    match shape {
        epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                flatten(shape, out);
            }
        }
        other => out.push(other),
    }
}

/// Visible painted text with its screen-space rectangle.
fn painted_texts(output: &egui::FullOutput) -> Vec<(String, Rect)> {
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        let mut shapes = Vec::new();
        flatten(&clipped.shape, &mut shapes);
        for shape in shapes {
            if let epaint::Shape::Text(text) = shape {
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                if rect.width() > 0.5 && rect.intersects(clipped.clip_rect) {
                    texts.push((text.galley.text().to_owned(), rect));
                }
            }
        }
    }
    texts
}

/// Visible painted text with its screen-space rectangle and whether the row was clipped short of
/// the full string. A clipped row is the failure mode this file exists to catch.
fn painted_galleys(output: &egui::FullOutput) -> Vec<(String, Rect, bool)> {
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        let mut shapes = Vec::new();
        flatten(&clipped.shape, &mut shapes);
        for shape in shapes {
            if let epaint::Shape::Text(text) = shape {
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                if rect.width() > 0.5 && rect.intersects(clipped.clip_rect) {
                    texts.push((text.galley.text().to_owned(), rect, text.galley.elided));
                }
            }
        }
    }
    texts
}

/// Card surfaces paint the window card colour at the shared medium corner radius.
fn card_surfaces(output: &egui::FullOutput, theme: ThemeMode) -> Vec<(Rect, epaint::Stroke)> {
    let mut surfaces = Vec::new();
    for clipped in &output.shapes {
        let mut shapes = Vec::new();
        flatten(&clipped.shape, &mut shapes);
        for shape in shapes {
            if let epaint::Shape::Rect(rect_shape) = shape {
                if rect_shape.fill == theme.card_bg()
                    && rect_shape.corner_radius == theme.corner_radius_md()
                {
                    surfaces.push((rect_shape.rect, rect_shape.stroke));
                }
            }
        }
    }
    surfaces.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
    surfaces.dedup_by(|a, b| a.0 == b.0);
    surfaces
}

fn card_rects(output: &egui::FullOutput, theme: ThemeMode) -> Vec<Rect> {
    card_surfaces(output, theme)
        .into_iter()
        .map(|(rect, _)| rect)
        .collect()
}

fn text_rect_for<'a>(texts: &'a [(String, Rect)], needle: &str) -> Option<&'a Rect> {
    texts
        .iter()
        .find(|(text, _)| text == needle)
        .map(|(_, rect)| rect)
}

fn format_rect(rect: &Rect) -> String {
    format!(
        "x[{:.1}..{:.1}] y[{:.1}..{:.1}] ({:.1}x{:.1})",
        rect.left(),
        rect.right(),
        rect.top(),
        rect.bottom(),
        rect.width(),
        rect.height()
    )
}

#[test]
fn trailing_labels_paint_inside_their_allocated_row() {
    let theme = ThemeMode::Dark;
    for language in [Language::English, Language::Turkish] {
        let context = egui::Context::default();
        theme.apply(&context);
        let size = Vec2::new(960.0, 640.0);
        let text = translate("Applications", language).to_string();
        let mut allocated = None;
        let input = egui::RawInput {
            screen_rect: Some(screen_rect(size)),
            ..Default::default()
        };
        let output = {
            let mut frame_output = context.run_ui(input, |root| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 16)))
                    .show(root, |ui| {
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    allocated =
                                        Some(trailing_label(ui, egui::RichText::new(&text)).rect);
                                },
                            );
                        });
                    });
            });
            // Headless frames upload no textures; their deltas are dropped on purpose.
            frame_output.textures_delta.clear();
            frame_output
        };
        let allocated = allocated.expect("trailing label must be allocated");
        let painted_texts = painted_texts(&output);
        let painted = text_rect_for(&painted_texts, &text).expect("trailing label must be painted");
        assert!(
            (painted.left() - allocated.left()).abs() <= 0.5,
            "trailing label paints at {:?} but was allocated {:?}",
            painted,
            allocated
        );
        assert!(
            painted.right() <= content_rect(size).right() + 0.5,
            "trailing label paints past the center column: {:?}",
            painted
        );
        assert!(painted.width() > 0.0);
    }
}

/// Premultiplied blending as egui performs it: `src + dst * (1 - alpha)`.
fn composite_over(foreground: Color32, background: Color32) -> [u8; 3] {
    let alpha = foreground.a() as f32 / 255.0;
    let blend = |source: u8, destination: u8| {
        (source as f32 + destination as f32 * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        blend(foreground.r(), background.r()),
        blend(foreground.g(), background.g()),
        blend(foreground.b(), background.b()),
    ]
}

#[test]
fn hairlines_stay_subtle_in_both_appearances() {
    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        let border = theme.hairline();
        let background = theme.card_bg();
        let composited = composite_over(border.color, background);
        let background = [background.r(), background.g(), background.b()];
        for (channel, (painted, base)) in composited.iter().zip(background.iter()).enumerate() {
            assert!(
                (*painted as i16 - *base as i16).abs() <= 26,
                "{theme:?} hairline channel {channel} paints at {painted} over {base}, \
                 which reads as an outlined card instead of a quiet surface"
            );
        }
        assert!(
            border.color.a() <= 48,
            "{theme:?} hairline alpha {} is too opaque",
            border.color.a()
        );
        assert!(
            border.width <= 1.0,
            "{theme:?} hairline is thicker than one pixel"
        );
    }
}

type PopulatedView = (&'static str, NavTab, Box<dyn FnMut(&mut egui::Ui)>);

#[test]
fn populated_lists_stay_inside_the_center_column() {
    for size in [Vec2::new(960.0, 640.0), Vec2::new(1180.0, 790.0)] {
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            for language in [Language::English, Language::Turkish] {
                let content = content_rect(size);
                let cases: [PopulatedView; 4] = [
                    ("Developer Storage", NavTab::DeveloperStorage, {
                        let mut state = ui_fixture::populated_developer_state();
                        Box::new(move |ui: &mut egui::Ui| {
                            let _ = render_developer_storage_view(
                                ui, &theme, &mut state, None, language,
                            );
                        })
                    }),
                    ("Project Purge", NavTab::ProjectPurge, {
                        let mut state = ui_fixture::populated_project_purge_state();
                        Box::new(move |ui: &mut egui::Ui| {
                            let _ =
                                render_project_purge_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                    ("Large & Old Files", NavTab::LargeFiles, {
                        let mut state = ui_fixture::populated_large_files_state();
                        Box::new(move |ui: &mut egui::Ui| {
                            let _ = render_large_files_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                    ("Duplicate Finder", NavTab::DuplicateFinder, {
                        let mut state = ui_fixture::populated_duplicates_state();
                        Box::new(move |ui: &mut egui::Ui| {
                            let _ = render_duplicates_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                ];

                for (view, tab, mut render) in cases {
                    let output = render_shell(size, theme, language, tab, |ui| render(ui));
                    let texts = painted_texts(&output);
                    let mut problems = Vec::new();
                    for rect in card_rects(&output, theme) {
                        if rect.left() < content.left() - 1.0
                            || rect.right() > content.right() + 1.0
                        {
                            problems
                                .push(format!("card leaves the column: {}", format_rect(&rect)));
                        }
                    }
                    for (text, rect) in &texts {
                        if rect.left() < content.left() - 1.0 {
                            continue;
                        }
                        if rect.right() > content.right() + 1.0 {
                            problems.push(format!(
                                "text is clipped by the window edge: '{}' {}",
                                text,
                                format_rect(rect)
                            ));
                        }
                    }
                    assert!(
                        problems.is_empty(),
                        "{view} at {}x{}, {theme:?}, {language:?}:\n{}",
                        size.x,
                        size.y,
                        problems.join("\n")
                    );
                }
            }
        }
    }
}

/// A path far longer than the strip can paint, of the kind a build tree produces.
fn deep_scan_path() -> String {
    let mut path = String::from("/home/tester/Library/Developer/Xcode/DerivedData/");
    for _ in 0..12 {
        path.push_str("TuxMaidProjectName-abcdefghijklmnop/Build/Intermediates.noindex/");
    }
    path.push_str("Release/DSC_0001.HEIC");
    path
}

#[test]
fn the_progress_strip_keeps_the_identifying_tail_of_a_long_path() {
    let path = deep_scan_path();
    let file_name = "DSC_0001.HEIC";
    let mut problems = Vec::new();

    for size in [Vec2::new(1180.0, 790.0), Vec2::new(960.0, 640.0)] {
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            for language in [Language::English, Language::Turkish] {
                let mut registry = ScanProgressRegistry::default();
                let scan = registry.begin(ScanScope::LargeFiles);
                scan.report(ScanProgress::new(
                    "Scanning large files...",
                    Some(&path),
                    Some(4_096),
                ));
                assert!(registry.take(ScanScope::LargeFiles));
                let active = registry.active(ScanScope::LargeFiles);
                let mut state = ui_fixture::populated_large_files_state();
                let output = render_shell(size, theme, language, NavTab::LargeFiles, |ui| {
                    let _ = render_large_files_view(ui, &theme, &mut state, active, language);
                });
                let content = content_rect(size);
                let texts = painted_galleys(&output);

                let Some((shown, rect, elided)) = texts
                    .iter()
                    .find(|(text, _, _)| text.contains("DSC_0001"))
                    .cloned()
                else {
                    problems.push(format!(
                        "{}x{}: the strip did not paint the scanned path",
                        size.x, size.y
                    ));
                    continue;
                };
                if !shown.ends_with(file_name) || elided {
                    problems.push(format!(
                        "{}x{} ({language:?}): the visible path hides the file name or is cut \
                         short: {shown}",
                        size.x, size.y
                    ));
                }
                if rect.left() < content.left() - 1.0 || rect.right() > content.right() + 1.0 {
                    problems.push(format!(
                        "{}x{} ({language:?}): the path leaves the center column: {}",
                        size.x,
                        size.y,
                        format_rect(&rect)
                    ));
                }
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_duplicate_prefix_strip_fits_the_center_column_at_the_minimum_window() {
    let path = deep_scan_path();
    let size = Vec2::new(960.0, 640.0);
    let content = content_rect(size);
    let mut problems = Vec::new();

    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let mut registry = ScanProgressRegistry::default();
            let scan = registry.begin(ScanScope::Duplicates);
            scan.report(ScanProgress::new(
                duplicate_stage(DuplicatePhase::PrefixHashing),
                Some(&path),
                None,
            ));
            assert!(registry.take(ScanScope::Duplicates));
            let active = registry.active(ScanScope::Duplicates);
            let mut state = ui_fixture::populated_duplicates_state();
            let output = render_shell(size, theme, language, NavTab::DuplicateFinder, |ui| {
                let _ = render_duplicates_view(ui, &theme, &mut state, active, language);
            });
            let texts = painted_galleys(&output);

            let stage = translate("Reading duplicate candidates...", language);
            if !texts.iter().any(|(text, _, _)| text == stage) {
                problems.push(format!(
                    "{theme:?} ({language:?}) did not paint the prefix stage: {texts:?}"
                ));
            }

            let Some((shown, rect, elided)) = texts
                .iter()
                .find(|(text, _, _)| text.contains("DSC_0001"))
                .cloned()
            else {
                problems.push(format!(
                    "{theme:?} ({language:?}) did not paint the candidate being read"
                ));
                continue;
            };
            if !shown.ends_with("DSC_0001.HEIC") || elided {
                problems.push(format!(
                    "{theme:?} ({language:?}) hides the candidate name or is cut short: {shown}"
                ));
            }
            if rect.left() < content.left() - 1.0 || rect.right() > content.right() + 1.0 {
                problems.push(format!(
                    "{theme:?} ({language:?}) catalog path leaves the center column: {}",
                    format_rect(&rect)
                ));
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The Storage Treemap canvas driven headlessly, so the tiles the production view paints can be
/// inspected shape by shape instead of by eye.
struct TreemapHarness {
    context: egui::Context,
    state: TreemapViewState,
    size: Vec2,
    theme: ThemeMode,
    language: Language,
    time: f64,
}

impl TreemapHarness {
    fn new(state: TreemapViewState, size: Vec2, theme: ThemeMode, language: Language) -> Self {
        let context = egui::Context::default();
        theme.apply(&context);
        Self {
            context,
            state,
            size,
            theme,
            language,
            time: 0.0,
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> (egui::FullOutput, TreemapAction) {
        // Frames are 30 Hz. The step has to stay well inside egui's 100 ms pointer-history window:
        // the pointer only counts as moved — and a click only counts as a click — while egui holds
        // three positions of it.
        self.time += FRAME_SECONDS;
        let input = egui::RawInput {
            screen_rect: Some(screen_rect(self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut action = TreemapAction::None;
        let output = {
            let mut frame_output = self.context.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    ui.set_min_height(self.size.y);
                    action =
                        render_treemap_view(ui, &self.theme, &mut self.state, None, self.language);
                });
            });
            // Headless frames upload no textures; their deltas are dropped on purpose.
            frame_output.textures_delta.clear();
            frame_output
        };
        (output, action)
    }

    /// Press and release the primary button at `position`, the way a user selects a tile.
    fn click_at(&mut self, position: egui::Pos2) -> TreemapAction {
        self.frame(vec![
            egui::Event::PointerMoved(position),
            egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ]);
        let (_, action) = self.frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
        action
    }
}

/// The entry rectangles the canvas painted. A treemap tile is the only shape in these views that
/// fills a small rounded rectangle, so the corner radius is what tells a tile from a card.
fn treemap_tiles(output: &egui::FullOutput) -> Vec<Rect> {
    let mut tiles = Vec::new();
    for clipped in &output.shapes {
        let mut shapes = Vec::new();
        flatten(&clipped.shape, &mut shapes);
        for shape in shapes {
            if let epaint::Shape::Rect(tile) = shape {
                if tile.corner_radius == egui::CornerRadius::same(3) && tile.rect.width() > 0.0 {
                    tiles.push(tile.rect);
                }
            }
        }
    }
    tiles
}

/// Every label the canvas painted for a tile: its text, the rectangle it covers and the tile it
/// was painted into. Text that starts outside every tile belongs to the cards below the canvas and
/// is not a tile label.
fn treemap_tile_labels(output: &egui::FullOutput) -> Vec<(String, Rect, Rect)> {
    let tiles = treemap_tiles(output);
    painted_texts(output)
        .into_iter()
        .filter_map(|(text, rect)| {
            let tile = *tiles.iter().find(|tile| tile.contains(rect.min))?;
            Some((text, rect, tile))
        })
        .collect()
}

/// A listing whose names are far wider than the tiles they are drawn in.
fn narrow_treemap_listing() -> TreemapViewState {
    let root = "/home/test/Downloads";
    let entries = (0..24)
        .map(|index| {
            let name = format!("an-entry-name-far-wider-than-any-single-tile-{index:02}");
            DirectoryEntry {
                path: PathBuf::from(format!("{root}/{name}")),
                name,
                bytes: 4_096 + index as u64 * 64,
                is_dir: index % 3 == 0,
                state: MeasurementState::Complete,
            }
        })
        .collect::<Vec<_>>();
    TreemapViewState {
        items: TreemapListing {
            entries: Arc::new(entries),
            ..TreemapListing::default()
        },
        has_scanned: true,
        ..TreemapViewState::default()
    }
}

/// A listing dominated by a folder whose direct contents could not be read completely, so its tile
/// carries the partial marker.
fn partial_treemap_listing() -> (TreemapViewState, PathBuf) {
    let root = "/home/test/Downloads";
    let folder = PathBuf::from(format!("{root}/Unreadable-Folder-With-A-Long-Name"));
    let mut entries = vec![DirectoryEntry {
        name: "Unreadable-Folder-With-A-Long-Name".into(),
        path: PathBuf::from(folder.to_string_lossy().to_string()),
        bytes: 800_000_000,
        is_dir: true,
        state: MeasurementState::Partial,
    }];
    entries.extend((0..3).map(|index| DirectoryEntry {
        name: format!("file-{index}.bin"),
        path: PathBuf::from(format!("{root}/file-{index}.bin")),
        bytes: 40_000_000,
        is_dir: false,
        state: MeasurementState::Complete,
    }));
    let state = TreemapViewState {
        items: TreemapListing {
            entries: Arc::new(entries),
            issues: Arc::new(Vec::new()),
            complete: true,
            walk_failed: false,
            path_index: Default::default(),
        },
        has_scanned: true,
        ..TreemapViewState::default()
    };
    (state, folder)
}

#[test]
fn narrow_treemap_tiles_keep_their_labels_inside_their_own_rectangle() {
    let mut problems = Vec::new();

    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let mut harness = TreemapHarness::new(
                narrow_treemap_listing(),
                Vec2::new(900.0, 700.0),
                theme,
                language,
            );
            let (output, _) = harness.frame(Vec::new());
            let labels = treemap_tile_labels(&output);

            if labels.is_empty() {
                problems.push(format!(
                    "{theme:?} ({language:?}) painted no tile label at all"
                ));
                continue;
            }
            if !labels.iter().any(|(text, _, _)| text.contains('…')) {
                problems.push(format!(
                    "{theme:?} ({language:?}) painted no shortened label, so the fixture no longer \
                     covers a name wider than its tile"
                ));
            }
            for (text, label, tile) in labels {
                if !tile.contains_rect(label) {
                    problems.push(format!(
                        "{theme:?} ({language:?}) paints {text:?} outside its own tile: label {} \
                         tile {}",
                        format_rect(&label),
                        format_rect(&tile)
                    ));
                }
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_partial_tile_shows_the_compact_marker_and_the_hover_card_the_full_wording() {
    let mut problems = Vec::new();

    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let (state, folder) = partial_treemap_listing();
            let full_wording = translate("Partial total", language);
            let compact_marker = translate("Partial", language);
            let folder_name = folder
                .file_name()
                .expect("fixture folder name")
                .to_string_lossy()
                .to_string();
            let mut harness = TreemapHarness::new(state, Vec2::new(900.0, 700.0), theme, language);
            let (output, _) = harness.frame(Vec::new());
            let tiles = treemap_tiles(&output);
            let Some((label, _, tile)) = treemap_tile_labels(&output)
                .into_iter()
                .find(|(text, _, _)| text.contains(compact_marker))
            else {
                problems.push(format!(
                    "{theme:?} ({language:?}) painted no tile label carrying the compact partial \
                     marker {compact_marker:?}"
                ));
                continue;
            };
            if label.contains(full_wording) {
                problems.push(format!(
                    "{theme:?} ({language:?}) puts the hover wording {full_wording:?} on a tile: \
                     {label:?}"
                ));
            }
            let dominant = tiles
                .iter()
                .copied()
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .expect("a canvas with tiles paints at least one");
            if dominant != tile {
                problems.push(format!(
                    "{theme:?} ({language:?}) gives the unreadable folder a smaller tile than \
                     another entry: {} vs {}",
                    format_rect(&tile),
                    format_rect(&dominant)
                ));
            }

            // The pointer has to be over the tile on one frame before the canvas reports it as
            // hovered, so the hover card is read from the frame after the pointer arrived.
            harness.frame(vec![egui::Event::PointerMoved(dominant.center())]);
            let (hover_output, _) =
                harness.frame(vec![egui::Event::PointerMoved(dominant.center())]);
            let hovered_path = harness
                .state
                .hovered_item
                .as_ref()
                .map(|item| item.path.clone());
            if hovered_path != Some(folder.clone()) {
                problems.push(format!(
                    "{theme:?} ({language:?}) does not hover the unreadable folder: {hovered_path:?}"
                ));
                continue;
            }
            let hover_texts = painted_texts(&hover_output);
            if !hover_texts
                .iter()
                .any(|(text, _)| text.contains(full_wording))
            {
                problems.push(format!(
                    "{theme:?} ({language:?}) never states the full partial wording {full_wording:?} \
                     in the hover card"
                ));
            }
            if !hover_texts.iter().any(|(text, _)| text == &folder_name) {
                problems.push(format!(
                    "{theme:?} ({language:?}) never states the full name {folder_name:?} in the \
                     hover card"
                ));
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A listing whose unreadable folder lands in a tile that holds a name line but is too narrow for
/// its bytes and the partial marker beside them.
///
/// The entries are deliberately comparable in size: a squarified layout then gives each of them a
/// compact tile, instead of folding one dominant entry and one sliver into the canvas.
const CRAMPED_FOLDER_BYTES: u64 = 1_000_000_000;
const CRAMPED_NEIGHBOUR_BYTES: u64 = 900_000_000;

fn cramped_partial_treemap_listing() -> (TreemapViewState, PathBuf) {
    let root = "/home/test/Downloads";
    let folder = PathBuf::from(format!("{root}/Unreadable-Folder-With-A-Long-Name"));
    let mut entries = vec![DirectoryEntry {
        name: "Unreadable-Folder-With-A-Long-Name".into(),
        path: PathBuf::from(folder.to_string_lossy().to_string()),
        bytes: CRAMPED_FOLDER_BYTES,
        is_dir: true,
        state: MeasurementState::Partial,
    }];
    entries.extend((0..92).map(|index| DirectoryEntry {
        name: format!("item-{index:02}.bin"),
        path: PathBuf::from(format!("{root}/item-{index:02}.bin")),
        bytes: CRAMPED_NEIGHBOUR_BYTES,
        is_dir: false,
        state: MeasurementState::Complete,
    }));
    let state = TreemapViewState {
        items: TreemapListing {
            entries: Arc::new(entries),
            issues: Arc::new(Vec::new()),
            complete: true,
            walk_failed: false,
            path_index: Default::default(),
        },
        has_scanned: true,
        ..TreemapViewState::default()
    };
    (state, folder)
}

#[test]
fn a_cramped_partial_tile_never_paints_partial_bytes_without_the_marker() {
    // The tile label font and its side inset, as `views::treemap` paints them.
    const LABEL_FONT_SIZE: f32 = 10.0;
    const LABEL_SIDE_INSET: f32 = 6.0;

    let mut problems = Vec::new();
    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let (state, folder) = cramped_partial_treemap_listing();
            let marker = translate("Partial", language);
            let bytes = human_bytes(CRAMPED_FOLDER_BYTES);
            let measured = human_bytes(CRAMPED_NEIGHBOUR_BYTES);
            let folder_name = folder
                .file_name()
                .expect("fixture folder name")
                .to_string_lossy()
                .to_string();
            let mut harness = TreemapHarness::new(state, Vec2::new(900.0, 700.0), theme, language);
            let (output, _) = harness.frame(Vec::new());
            let labels = treemap_tile_labels(&output);

            // The folder's tile is the one whose first label line is a prefix of its name.
            let folder_label = labels.iter().find(|(text, _, _)| {
                text.lines().next().is_some_and(|line| {
                    let kept = line.trim_end_matches('…');
                    !kept.is_empty() && folder_name.starts_with(kept)
                })
            });
            let Some((label, _, tile)) = folder_label else {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints no name line for the unreadable folder, so the \
                     fixture no longer covers a tile too narrow for its size line"
                ));
                continue;
            };
            if label.contains(&bytes) {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints the partial bytes {bytes:?} without the \
                     marker beside them: {label:?}"
                ));
            }
            if label.chars().any(|character| character.is_ascii_digit()) {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints a number into a tile that is not wide enough \
                     for the partial marker: {label:?}"
                ));
            }
            if !labels.iter().any(|(text, _, _)| text.contains(&measured)) {
                problems.push(format!(
                    "{theme:?} ({language:?}) hides the measured entries' size {measured:?} as \
                     well, so the fixture no longer separates the two cases"
                ));
            }

            // The fixture is only meaningful while the tile really is too narrow for the whole
            // "bytes · marker" line at that font.
            let full_line = format!("{bytes} · {marker}");
            let line_width = harness.context.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        full_line.clone(),
                        egui::FontId::proportional(LABEL_FONT_SIZE),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            });
            let label_width = tile.width() - LABEL_SIDE_INSET * 2.0;
            if line_width <= label_width {
                problems.push(format!(
                    "{theme:?} ({language:?}) gives the partial tile {:.1} points of label width, \
                     which is enough for the {line_width:.1} point line {full_line:?}: the fixture \
                     no longer covers a cramped tile",
                    label_width
                ));
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The inner window size the app allows at its smallest, from `main.rs`.
const MINIMUM_WINDOW_SIZE: Vec2 = Vec2::new(960.0, 640.0);

/// Wall clock a harness frame covers, at 30 Hz.
const FRAME_SECONDS: f64 = 1.0 / 30.0;

/// Frames the pointer is left resting so the tooltip delay of half a second has passed.
const TOOLTIP_REST_FRAMES: usize = 24;

/// The size of the center column a window of `window_size` leaves for a view.
fn center_column_size(window_size: Vec2) -> Vec2 {
    Vec2::new(
        window_size.x - SIDEBAR_WIDTH - CENTRAL_MARGIN_X * 2.0,
        window_size.y - CENTRAL_MARGIN_Y * 2.0,
    )
}

/// A deep build path of the kind an Xcode derived-data tree produces, far wider than the center
/// column at the minimum window size.
fn long_card_entry() -> PathBuf {
    let mut path = String::from("/home/tester/Library/Developer/Xcode/DerivedData");
    for index in 0..4 {
        path.push_str(&format!(
            "/TuxMaidProjectName-abcdefghijklmnop{index}/Build/Intermediates.noindex"
        ));
    }
    path.push_str(
        "/Uzun Dosya Adı Taşıyan Üretim Çıktısı 2025 Bütünleşik Derleme ve Hata Ayıklama \
         Sembolleri Arşivi için Ayrıntılı Tanılama Paketi.dSYM",
    );
    PathBuf::from(path)
}

/// A listing whose dominant entry carries that long path, plus a zero-byte folder that keeps the
/// compact fallback list on screen. The action card therefore has to fit under a shorter canvas at
/// the narrowest window the app allows.
fn long_path_card_listing() -> (TreemapViewState, PathBuf) {
    let root = "/home/tester/Downloads";
    let entry = long_card_entry();
    let mut entries = vec![DirectoryEntry {
        name: entry
            .file_name()
            .expect("fixture entry name")
            .to_string_lossy()
            .to_string(),
        path: PathBuf::from(entry.to_string_lossy().to_string()),
        bytes: 900_000_000,
        is_dir: false,
        state: MeasurementState::Complete,
    }];
    entries.extend((0..3).map(|index| DirectoryEntry {
        name: format!("installer-{index}.dmg"),
        path: PathBuf::from(format!("{root}/installer-{index}.dmg")),
        bytes: 40_000_000,
        is_dir: false,
        state: MeasurementState::Complete,
    }));
    entries.push(DirectoryEntry {
        name: "empty-folder".into(),
        path: PathBuf::from(format!("{root}/empty-folder")),
        bytes: 0,
        is_dir: true,
        state: MeasurementState::Complete,
    });
    let state = TreemapViewState {
        current_path: PathBuf::from(root),
        items: TreemapListing {
            entries: Arc::new(entries),
            ..TreemapListing::default()
        },
        has_scanned: true,
        ..TreemapViewState::default()
    };
    (state, entry)
}

#[test]
fn a_pinned_long_path_card_keeps_both_actions_inside_the_minimum_center_column() {
    let column = center_column_size(MINIMUM_WINDOW_SIZE);
    let mut problems = Vec::new();

    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let (state, entry) = long_path_card_listing();
            let name = entry
                .file_name()
                .expect("fixture entry name")
                .to_string_lossy()
                .to_string();
            let full_path = entry.to_string_lossy().to_string();
            let mut harness = TreemapHarness::new(state, column, theme, language);

            let (output, _) = harness.frame(Vec::new());
            let Some(dominant) = treemap_tiles(&output)
                .into_iter()
                .max_by(|a, b| a.area().total_cmp(&b.area()))
            else {
                problems.push(format!("{theme:?} ({language:?}) paints no tile at all"));
                continue;
            };
            // Only a click pins an entry, so the fixture reaches the actions the way a user does.
            let action = harness.click_at(dominant.center());
            if action != TreemapAction::None {
                problems.push(format!(
                    "{theme:?} ({language:?}) stages {action:?} just because a tile was selected"
                ));
            }
            if harness
                .state
                .pinned_item
                .as_ref()
                .map(|item| item.path.clone())
                != Some(entry.clone())
            {
                problems.push(format!(
                    "{theme:?} ({language:?}) pinned the wrong entry, so the card cannot be \
                     inspected: {:?}",
                    harness.state.pinned_item.as_ref().map(|item| &item.path)
                ));
                continue;
            }

            let (output, action) = harness.frame(Vec::new());
            if action != TreemapAction::None {
                problems.push(format!(
                    "{theme:?} ({language:?}) reports {action:?} while it only paints the card"
                ));
            }
            let texts = painted_galleys(&output);

            // The fixture's zero-byte folder is what keeps the compact fallback list on screen. The
            // taller pinned card must not take the room that list needs.
            if !texts.iter().any(|(text, _, _)| text == "empty-folder/") {
                problems.push(format!(
                    "{theme:?} ({language:?}) squeezes the compact fallback list out of the window"
                ));
            }

            let name_row = texts.iter().find(|(text, _, _)| text == &name);
            if !matches!(name_row, Some((_, _, true))) {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints the long name {name:?} without shortening it"
                ));
            }
            let Some((_, path_rect, path_elided)) =
                texts.iter().find(|(text, _, _)| text == &full_path)
            else {
                problems.push(format!(
                    "{theme:?} ({language:?}) never paints the selected entry's path"
                ));
                continue;
            };
            if !path_elided {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints the whole {} point path instead of \
                     shortening it",
                    path_rect.width()
                ));
            }
            if path_rect.left() < -1.0 || path_rect.right() > column.x + 1.0 {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints the path outside the center column: {}",
                    format_rect(path_rect)
                ));
            }

            let mut buttons = Vec::new();
            for label in [
                translate("Show in Folder", language),
                translate("Move to Trash", language),
            ] {
                let Some((_, rect, elided)) =
                    texts.iter().find(|(text, _, _)| text == label).cloned()
                else {
                    problems.push(format!(
                        "{theme:?} ({language:?}) offers no {label:?} button on a pinned card"
                    ));
                    continue;
                };
                if elided {
                    problems.push(format!(
                        "{theme:?} ({language:?}) clips the {label:?} button: {}",
                        format_rect(&rect)
                    ));
                }
                if rect.left() < -1.0
                    || rect.right() > column.x + 1.0
                    || rect.top() < -1.0
                    || rect.bottom() > column.y + 1.0
                {
                    problems.push(format!(
                        "{theme:?} ({language:?}) puts the {label:?} button outside the center \
                         column: {}",
                        format_rect(&rect)
                    ));
                }
                if rect.top() <= path_rect.bottom() {
                    problems.push(format!(
                        "{theme:?} ({language:?}) keeps the {label:?} button on the text row \
                         instead of a row of its own: button {} path {}",
                        format_rect(&rect),
                        format_rect(path_rect)
                    ));
                }
                buttons.push((label, rect));
            }
            if let [(first_label, first), (second_label, second)] = buttons.as_slice() {
                if first.intersects(*second) {
                    problems.push(format!(
                        "{theme:?} ({language:?}) overlaps {first_label:?} {} and {second_label:?} \
                         {}",
                        format_rect(first),
                        format_rect(second)
                    ));
                }
            }

            // Nothing the card paints may be cut off by the bottom of the window either: the card
            // grew taller, so the canvas above it has to give up the room.
            for (text, rect, _) in &texts {
                if rect.bottom() > column.y + 1.0 {
                    problems.push(format!(
                        "{theme:?} ({language:?}) clips {text:?} at the bottom of the window: {}",
                        format_rect(rect)
                    ));
                }
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_shortened_card_path_keeps_the_full_path_one_hover_away() {
    let column = center_column_size(MINIMUM_WINDOW_SIZE);
    let mut problems = Vec::new();

    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        for language in [Language::English, Language::Turkish] {
            let (state, entry) = long_path_card_listing();
            let full_path = entry.to_string_lossy().to_string();
            let mut harness = TreemapHarness::new(state, column, theme, language);

            let (output, _) = harness.frame(Vec::new());
            let Some(dominant) = treemap_tiles(&output)
                .into_iter()
                .max_by(|a, b| a.area().total_cmp(&b.area()))
            else {
                problems.push(format!("{theme:?} ({language:?}) paints no tile at all"));
                continue;
            };
            harness.click_at(dominant.center());
            let (output, _) = harness.frame(Vec::new());
            let Some(path_rect) = painted_galleys(&output)
                .into_iter()
                .find(|(text, _, elided)| text == &full_path && *elided)
                .map(|(_, rect, _)| rect)
            else {
                problems.push(format!(
                    "{theme:?} ({language:?}) paints no shortened path row to hover"
                ));
                continue;
            };

            // Hovering the shortened row has to state the whole path: the tooltip only opens once
            // the pointer has come to rest for longer than the tooltip delay.
            harness.frame(vec![egui::Event::PointerMoved(path_rect.center())]);
            let mut tooltips = Vec::new();
            for _ in 0..TOOLTIP_REST_FRAMES {
                let (output, _) = harness.frame(Vec::new());
                tooltips = painted_galleys(&output)
                    .into_iter()
                    .filter(|(text, rect, elided)| {
                        text == &full_path && !*elided && *rect != path_rect
                    })
                    .map(|(_, rect, _)| rect)
                    .collect();
            }
            if tooltips.is_empty() {
                problems.push(format!(
                    "{theme:?} ({language:?}) never shows the full path {full_path:?} in a tooltip"
                ));
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every list a page or a review scrolls gives its scroll bar a lane of its own, so the bar never
/// covers a size, a badge or a button at the right edge (the hosts list's Remove buttons were
/// covered). Only the sidebar keeps a floating bar.
#[test]
fn every_page_list_keeps_its_scroll_bar_beside_the_content() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![root.join("modals/review_modal.rs")];
    for entry in std::fs::read_dir(root.join("views")).expect("views") {
        files.push(entry.expect("entry").path());
    }
    for file in files {
        if file.ends_with("sidebar.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("source");
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if line.trim_start().starts_with("egui::ScrollArea::") {
                let before = lines[..index]
                    .iter()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .copied()
                    .unwrap_or("");
                assert!(
                    before.contains("scroll_bar_beside_content(ui)"),
                    "{}:{}: a scroll area without its own bar lane",
                    file.display(),
                    index + 1
                );
            }
        }
    }
}
