#[path = "support/redesigned_fixtures.rs"]
mod redesigned_fixtures;

use eframe::egui::{self, epaint, Pos2, Rect, Vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::memory::ProcessInfo;
use tuxmaid_core::operations::OperationService;
use tuxmaid_core::recovery::RestorableItem;
use tuxmaid_core::reporting::OperationRecord;
use tuxmaid_core::review::DEFAULT_MAX_TOKEN_AGE_SECS;
use tuxmaid_core::smart_downloads::{DownloadItem, SmartDownloadsReport};
use tuxmaid_gui::branding::BrandedLogo;
use tuxmaid_gui::modals::review_modal::{
    plan_recovery_label, plan_summary_line, render_review_modal, ModalAction, ReviewModalState,
    CONFIRM_ARM_DELAY,
};
use tuxmaid_gui::theme::ThemeMode;
use tuxmaid_gui::views::browser::render_browser_privacy_view;
use tuxmaid_gui::views::downloads::{
    render_smart_downloads_view, total_selected_download_bytes, DownloadTab,
    SmartDownloadsViewState,
};
use tuxmaid_gui::views::history::{render_history_view, HistoryViewState};
use tuxmaid_gui::views::memory::{render_memory_view, MemoryViewState};
use tuxmaid_gui::views::settings::{render_settings_view, SettingsViewState};
use tuxmaid_gui::views::sidebar::{
    render_sidebar_with_status, NavTab, SidebarDiskSummary, SIDEBAR_WIDTH,
};
use tuxmaid_gui::views::smart_clean::render_smart_clean_view;

const CENTRAL_MARGIN_X: f32 = 18.0;
const CENTRAL_MARGIN_Y: f32 = 16.0;

fn flatten<'a>(shape: &'a epaint::Shape, out: &mut Vec<&'a epaint::Shape>) {
    match shape {
        epaint::Shape::Vec(shapes) => {
            for child in shapes {
                flatten(child, out);
            }
        }
        other => out.push(other),
    }
}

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

fn card_rects(output: &egui::FullOutput, theme: ThemeMode) -> Vec<Rect> {
    let mut rects = Vec::new();
    for clipped in &output.shapes {
        let mut shapes = Vec::new();
        flatten(&clipped.shape, &mut shapes);
        for shape in shapes {
            if let epaint::Shape::Rect(rect_shape) = shape {
                if rect_shape.fill == theme.card_bg()
                    && rect_shape.corner_radius == theme.corner_radius_md()
                {
                    rects.push(rect_shape.rect);
                }
            }
        }
    }
    rects
}

/// A process that is never signalled: these tests only stage and render the review.
fn fixture_process() -> ProcessInfo {
    ProcessInfo {
        pid: 4_000_001,
        ppid: 1,
        name: "fixture-worker".into(),
        executable: "/usr/bin/fixture-worker".into(),
        application: None,
        rss_bytes: 64 * 1024 * 1024,
        cpu_percent: 1.0,
        category: "system".into(),
        is_protected: false,
        growth_bytes_per_sec: 0.0,
        start_time: 42,
        uid: Some(1000),
        bundle_path: None,
        command_line: "fixture-worker --serve".into(),
        state: 'S',
        threads: 2,
        growth_bytes: None,
        growing: false,
        history_ready: false,
        growth_window_seconds: 600,
        growth_elapsed_seconds: 0,
        growth_remaining_seconds: 600,
        memory_history: Vec::new(),
        cpu_history: Vec::new(),
    }
}

/// A force-stop review: it always needs the extra opt-in, like every high-risk operation.
fn stage_extra_opt_in_modal_state() -> ReviewModalState {
    let staged = OperationService::default()
        .stage_process(fixture_process(), true)
        .expect("stage force stop review");
    ReviewModalState {
        staged: Some(staged),
        allow_extra_opt_in: false,
        is_executing: false,
        // Past the arming delay, so a test click reaches the button the way a deliberate click
        // does. The arming delay itself has its own test.
        staged_at: Instant::now()
            .checked_sub(CONFIRM_ARM_DELAY + std::time::Duration::from_millis(50)),
    }
}

fn key(key: egui::Key, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Position of the painted confirm label after a few settle frames.
fn confirm_center(ctx: &egui::Context, theme: ThemeMode, state: &mut ReviewModalState) -> Pos2 {
    let _ = render_modal_frame(ctx, theme, Language::English, state, Vec::new());
    let _ = render_modal_frame(ctx, theme, Language::English, state, Vec::new());
    let (output, _) = render_modal_frame(ctx, theme, Language::English, state, Vec::new());
    painted_texts(&output)
        .into_iter()
        .find(|(text, _)| text == "Authorize & Execute")
        .expect("confirm button label")
        .1
        .center()
}

fn click(
    ctx: &egui::Context,
    theme: ThemeMode,
    state: &mut ReviewModalState,
    pos: Pos2,
) -> ModalAction {
    let _ = render_modal_frame(
        ctx,
        theme,
        Language::English,
        state,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (_, action) = render_modal_frame(
        ctx,
        theme,
        Language::English,
        state,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    action
}

fn render_modal_frame(
    ctx: &egui::Context,
    theme: ThemeMode,
    language: Language,
    state: &mut ReviewModalState,
    events: Vec<egui::Event>,
) -> (egui::FullOutput, ModalAction) {
    let mut action = ModalAction::None;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1180.0, 790.0))),
        events,
        ..Default::default()
    };
    let output = {
        let mut frame_output = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |_| {});
            action = render_review_modal(root.ctx(), &theme, state, language);
        });
        // Headless frames upload no textures; their deltas are dropped on purpose.
        frame_output.textures_delta.clear();
        frame_output
    };
    (output, action)
}

#[test]
fn enter_key_never_confirms_safety_review_modal() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();
    state.allow_extra_opt_in = true;
    let _ = confirm_center(&ctx, theme, &mut state);

    // Walk keyboard focus through every focusable widget of the modal — the checkbox, Cancel and
    // the confirm button — and press Enter and Space at each stop. A button that keeps focus
    // would be activated by either key, so this fails if the destructive button can be reached
    // and fired from the keyboard.
    let mut actions = Vec::new();
    for _ in 0..8 {
        let _ = render_modal_frame(
            &ctx,
            theme,
            Language::English,
            &mut state,
            vec![key(egui::Key::Tab, true), key(egui::Key::Tab, false)],
        );
        for activation in [egui::Key::Enter, egui::Key::Space] {
            let (_, action) = render_modal_frame(
                &ctx,
                theme,
                Language::English,
                &mut state,
                vec![key(activation, true)],
            );
            actions.push(action);
            let (_, action) = render_modal_frame(
                &ctx,
                theme,
                Language::English,
                &mut state,
                vec![key(activation, false)],
            );
            actions.push(action);
        }
    }
    assert!(
        actions
            .iter()
            .all(|action| !matches!(action, ModalAction::Confirm { .. })),
        "neither Enter nor Space may ever authorize a destructive action"
    );

    // Positive control: the same armed, opted-in modal is confirmable by an explicit click, so
    // the refusals above came from the keyboard guard and not from a disabled button.
    let pos = confirm_center(&ctx, theme, &mut state);
    assert!(matches!(
        click(&ctx, theme, &mut state, pos),
        ModalAction::Confirm { allow_extra: true }
    ));
}

#[test]
fn confirm_stays_disabled_right_after_a_review_opens() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();
    state.allow_extra_opt_in = true;
    // Opened just now, as after the click that staged it.
    state.staged_at = Some(Instant::now());
    let pos = confirm_center(&ctx, theme, &mut state);
    assert!(
        matches!(click(&ctx, theme, &mut state, pos), ModalAction::None),
        "a second click of a double click must not land on Authorize & Execute"
    );

    state.staged_at = Instant::now().checked_sub(CONFIRM_ARM_DELAY);
    let pos = confirm_center(&ctx, theme, &mut state);
    assert!(matches!(
        click(&ctx, theme, &mut state, pos),
        ModalAction::Confirm { allow_extra: true }
    ));
}

#[test]
fn a_plan_with_some_permanent_items_is_never_called_reversible() {
    use tuxmaid_core::models::{CleanupAction, CleanupCategory, CleanupItem, RiskLevel};
    use tuxmaid_core::review::cleanup_plan;

    let trash_move = CleanupItem::new(
        CleanupCategory::Installers,
        "old.dmg",
        Some(PathBuf::from("/home/tester/Downloads/old.dmg")),
        10,
        RiskLevel::Moderate,
        "fixture",
        CleanupAction::move_to_trash(),
    );
    let delete = CleanupItem::new(
        CleanupCategory::UserCaches,
        "cache",
        Some(PathBuf::from("/home/tester/Library/Caches/com.example")),
        10,
        RiskLevel::Safe,
        "fixture",
        CleanupAction::remove_path(),
    );
    let mixed = cleanup_plan("Smart Clean", &[trash_move.clone(), delete.clone()]);
    let label = plan_recovery_label(&mixed, Language::English);
    assert!(
        label.starts_with("Mixed") && label.contains("1 permanent"),
        "{label}"
    );
    assert_eq!(
        plan_recovery_label(
            &cleanup_plan("Smart Clean", &[trash_move]),
            Language::English
        ),
        "Reversible via Trash"
    );
    assert_eq!(
        plan_recovery_label(&cleanup_plan("Smart Clean", &[delete]), Language::English),
        "Permanent Action"
    );
    assert!(plan_recovery_label(&mixed, Language::Turkish).starts_with("Karışık"));
}

#[test]
fn the_opt_in_sentence_names_what_this_plan_does() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();
    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (output, _) = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let texts: Vec<String> = painted_texts(&output)
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    assert!(
        texts
            .iter()
            .any(|text| text == tuxmaid_core::review::OPT_IN_FORCE_KILL),
        "{texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|text| text == tuxmaid_core::review::OPT_IN_USER_DATA),
        "stopping a process is not user data deletion"
    );
}

#[test]
fn every_review_sentence_has_a_turkish_entry() {
    use tuxmaid_core::review::{
        OPT_IN_FORCE_KILL, OPT_IN_PERMANENT_DELETE, OPT_IN_USER_DATA, OPT_IN_USER_FILES_TO_TRASH,
    };
    for key in [
        OPT_IN_USER_DATA,
        OPT_IN_USER_FILES_TO_TRASH,
        OPT_IN_PERMANENT_DELETE,
        OPT_IN_FORCE_KILL,
    ] {
        assert_ne!(translate(key, Language::Turkish), key, "{key}");
    }
    let service = OperationService::default();
    let force = service
        .stage_process(fixture_process(), true)
        .expect("stage force stop");
    let graceful = service
        .stage_process(fixture_process(), false)
        .expect("stage graceful stop");
    for text in [
        force.plan().impact.as_str(),
        force.plan().estimate_note.as_str(),
        graceful.plan().impact.as_str(),
    ] {
        assert_ne!(translate(text, Language::Turkish), text, "{text}");
    }
}

#[test]
fn escape_key_cancels_safety_review_modal() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();

    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (_, action) = render_modal_frame(
        &ctx,
        theme,
        Language::English,
        &mut state,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        matches!(action, ModalAction::Cancel),
        "Escape key must cancel Safety Review"
    );
}

#[test]
fn extra_opt_in_blocks_confirm_until_checked() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();

    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (output, _) = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (_, confirm_rect) = painted_texts(&output)
        .into_iter()
        .find(|(text, _)| text == "Authorize & Execute")
        .expect("confirm button label");

    let click_at = |state: &mut ReviewModalState, pos: Pos2| {
        let _ = render_modal_frame(
            &ctx,
            theme,
            Language::English,
            state,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let (_, action) = render_modal_frame(
            &ctx,
            theme,
            Language::English,
            state,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        action
    };

    // Blocked while allow_extra_opt_in is false.
    let blocked = click_at(&mut state, confirm_rect.center());
    assert!(
        matches!(blocked, ModalAction::None),
        "extra opt-in gate must block confirmation when unchecked"
    );

    // Allowed once explicitly checked.
    state.allow_extra_opt_in = true;
    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (out2, _) = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (_, rect2) = painted_texts(&out2)
        .into_iter()
        .find(|(text, _)| text == "Authorize & Execute")
        .expect("confirm button label after opt-in");
    let confirmed = click_at(&mut state, rect2.center());
    assert!(
        matches!(confirmed, ModalAction::Confirm { allow_extra: true }),
        "checked extra opt-in must permit explicit click confirmation"
    );
}

#[test]
fn expired_review_token_disables_confirm_and_shows_expiry_banner() {
    let ctx = egui::Context::default();
    let theme = ThemeMode::Dark;
    theme.apply(&ctx);
    let mut state = stage_extra_opt_in_modal_state();
    state.allow_extra_opt_in = true;
    state.staged_at =
        Instant::now().checked_sub(Duration::from_secs(DEFAULT_MAX_TOKEN_AGE_SECS + 5));

    let _ = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let (output, _) = render_modal_frame(&ctx, theme, Language::English, &mut state, Vec::new());
    let texts = painted_texts(&output);
    assert!(
        texts
            .iter()
            .any(|(text, _)| text.contains("Token expired — stage again")),
        "expired token must clearly inform the user to stage again"
    );

    let (_, confirm_rect) = texts
        .into_iter()
        .find(|(text, _)| text == "Authorize & Execute")
        .expect("confirm button");
    let _ = render_modal_frame(
        &ctx,
        theme,
        Language::English,
        &mut state,
        vec![
            egui::Event::PointerMoved(confirm_rect.center()),
            egui::Event::PointerButton {
                pos: confirm_rect.center(),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let (_, action) = render_modal_frame(
        &ctx,
        theme,
        Language::English,
        &mut state,
        vec![egui::Event::PointerButton {
            pos: confirm_rect.center(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        matches!(action, ModalAction::None),
        "expired token must disable Authorize & Execute"
    );
}

#[test]
fn smart_downloads_selected_bytes_sums_across_all_subtabs() {
    let inst_path = "/home/tester/Downloads/Installer.deb".to_string();
    let inc_path = "/home/tester/Downloads/pending.crdownload".to_string();
    let report = SmartDownloadsReport {
        total_bytes: 350_000_000,
        installers: vec![DownloadItem {
            name: "Installer.deb".into(),
            path: inst_path.clone(),
            size: 200_000_000,
            category: "installers".into(),
            age_days: 45,
        }],
        archives: Vec::new(),
        incomplete: vec![DownloadItem {
            name: "pending.crdownload".into(),
            path: inc_path.clone(),
            size: 150_000_000,
            category: "incomplete".into(),
            age_days: 60,
        }],
        duplicates: Vec::new(),
    };
    let mut selected = HashSet::new();
    selected.insert(inst_path);
    selected.insert(inc_path);

    let state = SmartDownloadsViewState {
        current_subtab: DownloadTab::Archives,
        report: Some(report.clone()),
        selected_paths: selected.clone(),
        is_scanning: false,
        min_age_days: 30,
    };
    assert_eq!(state.current_subtab, DownloadTab::Archives);
    assert_eq!(
        total_selected_download_bytes(&report, &selected),
        350_000_000,
        "selected byte total must include installers + incomplete even when viewing Archives"
    );
}

fn populated_downloads_state() -> SmartDownloadsViewState {
    let path = "/home/tester/Downloads/Xcode_Command_Line_Tools_16.dmg".to_string();
    let mut selected = HashSet::new();
    selected.insert(path.clone());
    SmartDownloadsViewState {
        current_subtab: DownloadTab::Installers,
        report: Some(SmartDownloadsReport {
            total_bytes: 1_250_000_000,
            installers: vec![DownloadItem {
                name: "Xcode_Command_Line_Tools_16.dmg".into(),
                path,
                size: 850_000_000,
                category: "installers".into(),
                age_days: 42,
            }],
            archives: vec![DownloadItem {
                name: "release-backup-long-archive-name.tar.gz".into(),
                path: "/home/tester/Downloads/release-backup-long-archive-name.tar.gz".into(),
                size: 400_000_000,
                category: "archives".into(),
                age_days: 90,
            }],
            incomplete: Vec::new(),
            duplicates: Vec::new(),
        }),
        selected_paths: selected,
        is_scanning: false,
        min_age_days: 30,
    }
}

fn populated_memory_state() -> MemoryViewState {
    MemoryViewState {
        processes: vec![
            ProcessInfo {
                pid: 412,
                ppid: 1,
                name: "baloo_file".into(),
                executable: "/usr/bin/baloo_file".into(),
                application: None,
                rss_bytes: 540_000_000,
                cpu_percent: 4.2,
                category: "protected".into(),
                is_protected: true,
                growth_bytes_per_sec: 0.0,
                start_time: 100,
                uid: Some(501),
                bundle_path: None,
                command_line: "/usr/bin/baloo_file".into(),
                state: 'S',
                threads: 4,
                growth_bytes: None,
                growing: false,
                history_ready: false,
                growth_window_seconds: 600,
                growth_elapsed_seconds: 0,
                growth_remaining_seconds: 600,
                memory_history: Vec::new(),
                cpu_history: Vec::new(),
            },
            ProcessInfo {
                pid: 2814,
                ppid: 1,
                name: "firefox".into(),
                executable: "/usr/lib/firefox/firefox".into(),
                application: Some("org.mozilla.firefox".into()),
                rss_bytes: 980_000_000,
                cpu_percent: 6.5,
                category: "applications".into(),
                is_protected: false,
                growth_bytes_per_sec: 340.0,
                start_time: 200,
                uid: Some(501),
                bundle_path: Some("org.mozilla.firefox".into()),
                command_line: "/usr/lib/firefox/firefox".into(),
                state: 'S',
                threads: 96,
                growth_bytes: Some(340 * 1024 * 1024),
                growing: true,
                history_ready: true,
                growth_window_seconds: 600,
                growth_elapsed_seconds: 600,
                growth_remaining_seconds: 0,
                memory_history: (0..12).map(|i| 700_000_000 + i * 30_000_000).collect(),
                cpu_history: Vec::new(),
            },
        ],
        search_query: String::new(),
        group_by_app: true,
        tree_view: false,
        is_refreshing: false,
        has_loaded: true,
        selected: None,
        icons: Default::default(),
        requested_icons: Default::default(),
    }
}

fn populated_history_state() -> HistoryViewState {
    HistoryViewState {
        is_loading: false,
        show_only_restorable: false,
        operations: vec![OperationRecord {
            timestamp: "2026-11-19T12:00:00Z".into(),
            operation_id: "op-1".into(),
            event_type: Some("cleanup".into()),
            category: Some("User caches".into()),
            label: Some("Xcode DerivedData Cache".into()),
            path: Some("/home/tester/Library/Caches/com.apple.dt.Xcode".into()),
            status: "completed".into(),
            error: None,
            trash_path: None,
            trash_identity: None,
            processed_estimated_bytes: 1_200_000_000,
            estimated_reclaimed_bytes: 1_200_000_000,
            reclaim_status: Some("estimated".into()),
            details: None,
            freed: Some(1_200_000_000),
            failed: Some(0),
            skipped: Some(0),
            scanned_estimated_bytes: Some(1_200_000_000),
            trash_moved_estimated_bytes: None,
            observed_free_bytes_delta: None,
        }],
        restorable: vec![RestorableItem {
            operation_id: "op-2".into(),
            timestamp: "2026-11-19T12:05:00Z".into(),
            original_path: "/home/tester/Downloads/Installer.deb".into(),
            trash_path: "/home/tester/.Trash/Installer.deb".into(),
            label: "Installer.deb".into(),
            bytes: 200_000_000,
            exists_in_trash: true,
            restored: false,
        }],
    }
}

#[test]
fn redesigned_views_stay_inside_center_column_bounds() {
    let disk_summary = SidebarDiskSummary {
        used_bytes: 315_000_000_000,
        total_bytes: 500_000_000_000,
        available_bytes: 185_000_000_000,
    };

    for size in [Vec2::new(960.0, 640.0), Vec2::new(1180.0, 790.0)] {
        let content = Rect::from_min_max(
            Pos2::new(SIDEBAR_WIDTH + CENTRAL_MARGIN_X, CENTRAL_MARGIN_Y),
            Pos2::new(size.x - CENTRAL_MARGIN_X, size.y - CENTRAL_MARGIN_Y),
        );
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            for language in [Language::English, Language::Turkish] {
                type ViewCase = (&'static str, NavTab, Box<dyn FnMut(&mut egui::Ui)>);
                let cases: [ViewCase; 6] = [
                    ("Smart Clean", NavTab::SmartClean, {
                        let mut state = redesigned_fixtures::populated_smart_clean_state();
                        Box::new(move |ui| {
                            let _ = render_smart_clean_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                    ("Browser Privacy", NavTab::BrowserPrivacy, {
                        let mut state = redesigned_fixtures::populated_browser_state();
                        Box::new(move |ui| {
                            let _ =
                                render_browser_privacy_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                    ("Smart Downloads", NavTab::SmartDownloads, {
                        let mut state = populated_downloads_state();
                        Box::new(move |ui| {
                            let _ =
                                render_smart_downloads_view(ui, &theme, &mut state, None, language);
                        })
                    }),
                    ("Memory & CPU", NavTab::MemoryManagement, {
                        let mut state = populated_memory_state();
                        Box::new(move |ui| {
                            let _ = render_memory_view(ui, &theme, &mut state, language);
                        })
                    }),
                    ("History & Recovery", NavTab::History, {
                        let mut state = populated_history_state();
                        Box::new(move |ui| {
                            let _ = render_history_view(ui, &theme, &mut state, language);
                        })
                    }),
                    ("Settings", NavTab::Settings, {
                        let mut state = SettingsViewState::default();
                        let mut lang = language;
                        let mut mode = theme;
                        Box::new(move |ui| {
                            let _ = render_settings_view(ui, &mut mode, &mut lang, &mut state);
                        })
                    }),
                ];

                for (name, tab, mut render) in cases {
                    let ctx = egui::Context::default();
                    theme.apply(&ctx);
                    let mut logo = BrandedLogo::default();
                    logo.ensure_loaded(&ctx);
                    let mut cur_tab = tab;
                    let mut mode = theme;
                    let output = {
                        let mut frame_output = ctx.run_ui(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                                ..Default::default()
                            },
                            |root| {
                                egui::Panel::left("test_sidebar")
                                    .resizable(false)
                                    .exact_size(SIDEBAR_WIDTH)
                                    .frame(
                                        egui::Frame::NONE
                                            .fill(mode.sidebar_bg())
                                            .inner_margin(egui::Margin::symmetric(12, 0)),
                                    )
                                    .show(root, |ui| {
                                        render_sidebar_with_status(
                                            ui,
                                            &mut cur_tab,
                                            language,
                                            &mut mode,
                                            logo.texture(),
                                            Some(&disk_summary),
                                            false,
                                        );
                                    });
                                egui::CentralPanel::default()
                                    .frame(egui::Frame::NONE.fill(mode.bg()).inner_margin(
                                        egui::Margin::symmetric(
                                            CENTRAL_MARGIN_X as i8,
                                            CENTRAL_MARGIN_Y as i8,
                                        ),
                                    ))
                                    .show(root, |ui| render(ui));
                            },
                        );
                        // Headless frames upload no textures; their deltas are dropped on purpose.
                        frame_output.textures_delta.clear();
                        frame_output
                    };

                    for rect in card_rects(&output, theme) {
                        assert!(
                            rect.left() >= content.left() - 1.0
                                && rect.right() <= content.right() + 1.0,
                            "{name} ({size:?}, {theme:?}, {language:?}) card leaves center column: {:?}",
                            rect
                        );
                    }
                    for (text, rect) in painted_texts(&output) {
                        if rect.left() < content.left() - 1.0 {
                            continue;
                        }
                        assert!(
                            rect.right() <= content.right() + 1.0,
                            "{name} ({size:?}, {theme:?}, {language:?}) text '{text}' clips window edge: {:?}",
                            rect
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_gui_translation_key_has_turkish_entry() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_root = manifest.join("src");
    let mut stack = vec![src_root];
    let mut keys = HashSet::new();

    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = std::fs::read_to_string(&path).expect("read rs file");
                extract_call_literals(&text, "t(", &mut keys);
                extract_call_literals(&text, "translate(", &mut keys);
            }
        }
    }

    assert!(!keys.is_empty(), "expected extracted GUI translation keys");
    let identical_terms: HashSet<&'static str> = [
        "CPU",
        "PID",
        "RSS",
        "Flutter / Dart",
        "Model",
        "VRAM",
        "SMART",
    ]
    .into_iter()
    .collect();
    let mut missing: Vec<String> = keys
        .into_iter()
        .filter(|key| !identical_terms.contains(key.as_str()))
        .filter(|key| translate(key, Language::Turkish) == key.as_str())
        .collect();
    missing.sort();
    assert!(
        missing.is_empty(),
        "GUI keys missing Turkish translations in i18n.rs: {missing:?}"
    );
}

fn extract_call_literals(source: &str, marker: &str, out: &mut HashSet<String>) {
    let mut offset = 0usize;
    while let Some(rel) = source[offset..].find(marker) {
        let idx = offset + rel;
        let boundary_ok = idx == 0
            || !source[..idx]
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        let after_marker = &source[idx + marker.len()..];
        if boundary_ok {
            let trimmed = after_marker.trim_start();
            if let Some(quoted) = trimmed.strip_prefix('"') {
                if let Some(end) = quoted.find('"') {
                    let candidate = &quoted[..end];
                    if !candidate.is_empty() && !candidate.contains('\\') {
                        out.insert(candidate.to_string());
                    }
                }
            }
        }
        offset = idx + marker.len();
    }
}

#[test]
fn a_review_that_handles_no_data_shows_no_size() {
    let plan = |scope: &str, total_bytes: u64| -> tuxmaid_core::review::ReviewPlan {
        serde_json::from_value(serde_json::json!({
            "scope": scope,
            "title": "fixture",
            "items": [],
            "impact": "",
            "estimateNote": "",
            "totalBytes": total_bytes,
            "requiresExtraOptIn": false,
            "optInLabel": "",
        }))
        .expect("plan")
    };
    for scope in ["hosts", "services", "startup"] {
        let line = plan_summary_line(&plan(scope, 0), Language::English);
        assert!(
            !line.contains(" B ·") && !line.contains("0 B"),
            "{scope}: {line}"
        );
    }
    assert_eq!(
        plan_summary_line(&plan("hosts", 0), Language::Turkish),
        "0 öğe · Yedek tutulur"
    );
    let cleanup = plan_summary_line(&plan("clean", 0), Language::English);
    assert!(
        cleanup.contains("0 B"),
        "a cleanup always states its size: {cleanup}"
    );
}

#[test]
fn a_new_review_of_the_same_plan_opens_at_its_top() {
    // A window lower than the review, so the review's body scrolls.
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 200.0));
    let ctx = egui::Context::default();
    ThemeMode::Dark.apply(&ctx);
    let mut time = 0.0;
    let mut frame = |state: &mut ReviewModalState, events: Vec<egui::Event>| {
        time += 0.1;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                render_review_modal(ui.ctx(), &ThemeMode::Dark, state, Language::English);
            },
        );
        output.textures_delta.clear();
        output
    };
    let intro = "Review the proposed change before authorizing it.";
    let intro_y = |output: &egui::FullOutput| {
        painted_texts(output)
            .into_iter()
            .find(|(text, _)| text == intro)
            .map(|(_, rect)| rect.min.y)
    };

    let mut first = stage_extra_opt_in_modal_state();
    let mut settled = None;
    for _ in 0..20 {
        settled = intro_y(&frame(&mut first, Vec::new()));
    }
    let top = settled.expect("the review shows its introduction");
    // Over the review's body.
    let centre = Pos2::new(200.0, 80.0);
    for _ in 0..6 {
        frame(
            &mut first,
            vec![
                egui::Event::PointerMoved(centre),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::default(),
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
    }
    // Let the wheel's smooth scrolling finish on this review.
    let mut scrolled = None;
    for _ in 0..20 {
        scrolled = intro_y(&frame(&mut first, Vec::new()));
    }
    assert!(
        scrolled.is_none_or(|y| y < top - 1.0),
        "the fixture must scroll: {top} then {scrolled:?}"
    );

    // Cancelled, then the same plan is reviewed again: a fresh review starts at the top.
    let mut second = stage_extra_opt_in_modal_state();
    second.staged_at = first
        .staged_at
        .map(|at| at + std::time::Duration::from_millis(5));
    let mut reopened = None;
    for _ in 0..20 {
        reopened = intro_y(&frame(&mut second, Vec::new()));
    }
    let reopened = reopened.expect("the new review shows its introduction");
    assert!(
        (reopened - top).abs() < 1.0,
        "a new review opened at {reopened}, its top is {top}"
    );
}
