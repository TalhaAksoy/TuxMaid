//! Accessibility through the AccessKit tree the real application frame produces (what a screen
//! reader sees): every interactive control has a name, and a destructive review can be
//! authorized by an assistive technology's "click", while Enter and an unfocused Space never confirm it.

#[path = "../../tuxmaid-core/tests/support/isolated_home.rs"]
mod isolated_home;

use eframe::egui::{self, accesskit, Event, Key, Pos2, Rect};
use std::time::{Duration, Instant};
use tuxmaid_core::i18n::Language;
use tuxmaid_core::memory::ProcessInfo;
use tuxmaid_core::operations::OperationService;
use tuxmaid_gui::views::sidebar::NavTab;
use tuxmaid_gui::TuxMaidGuiApp;

fn frame(ctx: &egui::Context, app: &mut TuxMaidGuiApp, events: Vec<Event>) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1180.0, 790.0))),
            events,
            ..Default::default()
        },
        |root| app.run_frame(root),
    );
    output.textures_delta.clear();
    output
}

fn tree(output: &egui::FullOutput) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    output
        .platform_output
        .accesskit_update
        .clone()
        .expect("AccessKit output")
        .nodes
}

const NAMED_ROLES: [accesskit::Role; 4] = [
    accesskit::Role::Button,
    accesskit::Role::CheckBox,
    accesskit::Role::RadioButton,
    accesskit::Role::Link,
];

fn unnamed(nodes: &[(accesskit::NodeId, accesskit::Node)]) -> Vec<String> {
    nodes
        .iter()
        .filter(|(_, n)| NAMED_ROLES.contains(&n.role()))
        .filter(|(_, n)| n.label().is_none_or(|l| l.trim().is_empty()))
        .map(|(_, n)| format!("{:?} at {:?}", n.role(), n.bounds()))
        .collect()
}

#[test]
fn every_control_on_every_screen_has_an_accessible_name() {
    const TEST_NAME: &str = "every_control_on_every_screen_has_an_accessible_name";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    for language in [Language::English, Language::Turkish] {
        for tab in tuxmaid_gui::views::sidebar::navigation_tabs() {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = TuxMaidGuiApp::new();
            app.language = language;
            app.current_tab = tab;
            frame(&ctx, &mut app, vec![]);
            let output = frame(&ctx, &mut app, vec![]);
            let missing = unnamed(&tree(&output));
            assert!(
                missing.is_empty(),
                "{tab:?} ({language:?}): controls without a name: {missing:?}"
            );
        }
    }
}

fn staged_review() -> TuxMaidGuiApp {
    let process = ProcessInfo {
        // Never a live process: the start time cannot match, so execution is refused safely.
        pid: 4_000_001,
        ppid: 1,
        name: "fixture-worker".into(),
        executable: "/usr/bin/fixture-worker".into(),
        application: None,
        rss_bytes: 64 << 20,
        cpu_percent: 1.0,
        category: "system".into(),
        is_protected: false,
        growth_bytes_per_sec: 0.0,
        start_time: 42,
        uid: Some(1000),
        bundle_path: None,
        command_line: "fixture".into(),
        state: 'S',
        threads: 1,
        growth_bytes: None,
        growing: false,
        history_ready: false,
        growth_window_seconds: 600,
        growth_elapsed_seconds: 0,
        growth_remaining_seconds: 600,
        memory_history: vec![],
        cpu_history: vec![],
    };
    let mut app = TuxMaidGuiApp::new();
    app.current_tab = NavTab::Settings;
    app.review_modal.staged = Some(
        OperationService::default()
            .stage_process(process, false)
            .unwrap(),
    );
    // Past the arming delay.
    app.review_modal.staged_at = Instant::now().checked_sub(Duration::from_secs(3));
    app
}

fn key(key: Key, pressed: bool) -> Vec<Event> {
    vec![Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

#[test]
fn a_screen_reader_can_authorize_but_enter_and_space_never_do() {
    const TEST_NAME: &str = "a_screen_reader_can_authorize_but_enter_and_space_never_do";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    // Execution writes its audit record into the disposable fixture home, never a real one.
    assert_eq!(
        std::env::var_os("HOME").map(std::path::PathBuf::from),
        Some(isolated_home::home())
    );
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = staged_review();
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    let nodes = tree(&output);
    assert!(
        unnamed(&nodes).is_empty(),
        "review modal: {:?}",
        unnamed(&nodes)
    );
    let (authorize, _) = nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Button && n.label() == Some("Authorize & Execute")
        })
        .cloned()
        .expect("the Authorize button is in the accessibility tree");

    for activation in [Key::Enter, Key::Space] {
        frame(&ctx, &mut app, key(activation, true));
        frame(&ctx, &mut app, key(activation, false));
        assert!(
            !app.review_modal.is_executing,
            "{activation:?} must never authorize while the button has no focus"
        );
    }

    frame(
        &ctx,
        &mut app,
        vec![Event::AccessKitActionRequest(accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: authorize,
            data: None,
        })],
    );
    frame(&ctx, &mut app, vec![]);
    assert!(
        app.review_modal.is_executing || app.review_modal.staged.is_none(),
        "an assistive technology's click authorizes the armed review"
    );
}
