//! Keyboard authorization of a Safety Review. Cancel holds the focus when a review opens; Tab
//! reaches "Authorize & Execute", which then shows a focus ring and keeps the focus. Enter never
//! authorizes. Space authorizes only as a fresh, deliberate press on the focused, armed and
//! enabled button: a key held from before, a key-repeat, a press on a disabled button or after the
//! token expired never does. Every way in ends in the same `ModalAction::Confirm`.

use eframe::egui::{self, accesskit, epaint, Event, Key, Modifiers, Pos2, Rect, Vec2};
use std::time::{Duration, Instant};
use tuxmaid_core::i18n::Language;
use tuxmaid_core::memory::ProcessInfo;
use tuxmaid_core::operations::OperationService;
use tuxmaid_core::review::DEFAULT_MAX_TOKEN_AGE_SECS;
use tuxmaid_gui::modals::review_modal::{
    render_review_modal, ModalAction, ReviewModalState, CONFIRM_ARM_DELAY,
};
use tuxmaid_gui::theme::ThemeMode;

const AUTHORIZE: &str = "Authorize & Execute";
const THEME: ThemeMode = ThemeMode::Light;

fn fixture_process() -> ProcessInfo {
    ProcessInfo {
        // Never a live process; nothing here executes anyway.
        pid: 4_000_002,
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
    }
}

/// A force-stop review (it needs the extra opt-in), armed and opted in unless a test says not.
fn armed_review() -> ReviewModalState {
    let staged = OperationService::default()
        .stage_process(fixture_process(), true)
        .expect("stage force stop review");
    ReviewModalState {
        staged: Some(staged),
        allow_extra_opt_in: true,
        is_executing: false,
        staged_at: Instant::now().checked_sub(CONFIRM_ARM_DELAY + Duration::from_millis(50)),
    }
}

fn key(key: Key, pressed: bool, repeat: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    }
}

fn tab() -> Vec<Event> {
    vec![key(Key::Tab, true, false), key(Key::Tab, false, false)]
}

struct Harness {
    ctx: egui::Context,
    state: ReviewModalState,
}

struct Frame {
    action: ModalAction,
    output: egui::FullOutput,
}

impl Harness {
    fn new(state: ReviewModalState) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        THEME.apply(&ctx);
        let mut harness = Self { ctx, state };
        harness.frame(vec![]);
        harness.frame(vec![]);
        harness
    }

    fn frame(&mut self, events: Vec<Event>) -> Frame {
        let mut action = ModalAction::None;
        let state = &mut self.state;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1180.0, 790.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |_| {});
                action = render_review_modal(root.ctx(), &THEME, state, Language::English);
            },
        );
        output.textures_delta.clear();
        Frame { action, output }
    }

    /// The accessible name of the control holding keyboard focus.
    fn focused(&mut self) -> Option<String> {
        let output = self.frame(vec![]).output;
        let update = output.platform_output.accesskit_update?;
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == update.focus)
            .and_then(|(_, node)| node.label().map(str::to_owned))
    }

    /// Presses Tab until "Authorize & Execute" has the focus.
    fn tab_to_authorize(&mut self) {
        for _ in 0..8 {
            if self.focused().as_deref() == Some(AUTHORIZE) {
                return;
            }
            self.frame(tab());
        }
        panic!("Tab never reached {AUTHORIZE}");
    }

    /// Sends `events` and reports whether any frame authorized.
    fn authorized_by(&mut self, frames: Vec<Vec<Event>>) -> bool {
        frames
            .into_iter()
            .map(|events| self.frame(events).action)
            .any(|action| matches!(action, ModalAction::Confirm { .. }))
    }
}

fn press_space() -> Vec<Vec<Event>> {
    vec![
        vec![key(Key::Space, true, false)],
        vec![key(Key::Space, false, false)],
    ]
}

#[test]
fn cancel_holds_the_focus_when_a_review_opens() {
    let mut harness = Harness::new(armed_review());
    assert_eq!(harness.focused().as_deref(), Some("Cancel"));
}

#[test]
fn tab_reaches_authorize_and_it_keeps_the_focus_with_a_visible_ring() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    // It keeps the focus over several frames instead of giving it up again.
    for _ in 0..5 {
        harness.frame(vec![]);
    }
    assert_eq!(harness.focused().as_deref(), Some(AUTHORIZE));

    let output = harness.frame(vec![]).output;
    let ring = THEME.focus_ring();
    let mut shapes = Vec::new();
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    let label = shapes
        .iter()
        .find_map(|shape| match shape {
            epaint::Shape::Text(text) if text.galley.text() == AUTHORIZE => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .expect("the Authorize label is painted");
    assert!(
        shapes.iter().any(|shape| matches!(
            shape,
            epaint::Shape::Rect(rect)
                if rect.stroke.color == ring && rect.stroke.width > 0.0
                    && rect.rect.contains_rect(label)
        )),
        "the focused Authorize button draws a focus ring around itself"
    );
}

fn flatten<'a>(shape: &'a epaint::Shape, out: &mut Vec<&'a epaint::Shape>) {
    if let epaint::Shape::Vec(shapes) = shape {
        for shape in shapes {
            flatten(shape, out);
        }
    } else {
        out.push(shape);
    }
}

#[test]
fn a_fresh_space_on_the_focused_button_authorizes() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    let mut confirmed = None;
    for events in press_space() {
        if let ModalAction::Confirm { allow_extra } = harness.frame(events).action {
            confirmed = Some(allow_extra);
        }
    }
    assert_eq!(
        confirmed,
        Some(true),
        "Space on the focused button authorizes, carrying the opt-in like a click"
    );
}

#[test]
fn enter_never_authorizes_nor_cancels_from_the_focused_button() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    for _ in 0..3 {
        for events in [
            vec![key(Key::Enter, true, false)],
            vec![key(Key::Enter, true, true)],
            vec![key(Key::Enter, false, false)],
        ] {
            let action = harness.frame(events).action;
            assert!(
                matches!(action, ModalAction::None),
                "Enter on the focused Authorize button must do nothing"
            );
        }
    }
    // Space pressed while Enter is still held does not authorize either.
    assert!(!harness.authorized_by(vec![
        vec![key(Key::Enter, true, false)],
        vec![key(Key::Space, true, false)],
        vec![key(Key::Space, false, false), key(Key::Enter, false, false)],
    ]));
}

#[test]
fn a_space_held_before_the_button_had_focus_never_authorizes() {
    let mut harness = Harness::new(armed_review());
    assert!(!harness.authorized_by(vec![vec![key(Key::Space, true, false)]]));
    // Still holding Space: Tab to the button, then the key repeats.
    let mut frames = Vec::new();
    for _ in 0..4 {
        frames.push(tab());
    }
    assert!(!harness.authorized_by(frames));
    harness.tab_to_authorize();
    let repeats = (0..6)
        .map(|_| vec![key(Key::Space, true, true)])
        .collect::<Vec<_>>();
    assert!(
        !harness.authorized_by(repeats),
        "a held Space and its repeats must never authorize"
    );
    // Releasing it and pressing again is a deliberate activation.
    assert!(!harness.authorized_by(vec![vec![key(Key::Space, false, false)]]));
    assert!(harness.authorized_by(press_space()));
}

#[test]
fn a_space_held_through_the_arming_delay_never_authorizes() {
    let mut state = armed_review();
    // Arms 200 ms from now.
    state.staged_at = Instant::now().checked_sub(CONFIRM_ARM_DELAY - Duration::from_millis(200));
    let mut harness = Harness::new(state);
    assert!(!harness.authorized_by(vec![vec![key(Key::Space, true, false)], tab(), tab()]));
    std::thread::sleep(Duration::from_millis(300));
    harness.tab_to_authorize();
    let mut frames: Vec<Vec<Event>> = (0..4).map(|_| vec![key(Key::Space, true, true)]).collect();
    frames.push(vec![key(Key::Space, false, false)]);
    assert!(
        !harness.authorized_by(frames),
        "a key pressed before the button armed must never authorize"
    );
}

#[test]
fn holding_space_authorizes_once_and_its_repeats_never_again() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    assert!(harness.authorized_by(vec![vec![key(Key::Space, true, false)]]));
    // The key stays down and repeats (egui counts a press of a key already down as a repeat).
    let repeats = (0..6)
        .map(|_| vec![key(Key::Space, true, true)])
        .collect::<Vec<_>>();
    assert!(
        !harness.authorized_by(repeats),
        "key-repeat must never authorize a second time"
    );
}

#[test]
fn a_space_with_a_modifier_never_authorizes() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    let shifted = Event::Key {
        key: Key::Space,
        physical_key: Some(Key::Space),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    };
    assert!(!harness.authorized_by(vec![vec![shifted], vec![key(Key::Space, false, false)]]));
}

#[test]
fn a_disabled_authorize_button_is_skipped_and_never_authorizes() {
    let mut state = armed_review();
    state.allow_extra_opt_in = false;
    let mut harness = Harness::new(state);
    for _ in 0..8 {
        harness.frame(tab());
        assert_ne!(harness.focused().as_deref(), Some(AUTHORIZE));
        // Space on the opt-in checkbox ticks it; untick it again so the button stays disabled.
        let frames = press_space();
        assert!(!harness.authorized_by(frames));
        harness.state.allow_extra_opt_in = false;
    }

    // An assistive technology's click on the disabled button does nothing either.
    let output = harness.frame(vec![]).output;
    let update = output.platform_output.accesskit_update.expect("AccessKit");
    let authorize = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(AUTHORIZE))
        .map(|(id, _)| *id)
        .expect("the Authorize button is in the tree");
    assert!(
        !harness.authorized_by(vec![vec![Event::AccessKitActionRequest(
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: authorize,
                data: None,
            }
        )]])
    );
}

#[test]
fn space_after_the_token_expired_never_authorizes() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    harness.state.staged_at =
        Instant::now().checked_sub(Duration::from_secs(DEFAULT_MAX_TOKEN_AGE_SECS + 5));
    assert!(
        !harness.authorized_by(press_space()),
        "an expired review token disables every way to authorize"
    );
}

#[test]
fn escape_cancels_also_from_the_focused_authorize_button() {
    let mut harness = Harness::new(armed_review());
    harness.tab_to_authorize();
    let action = harness.frame(vec![key(Key::Escape, true, false)]).action;
    assert!(matches!(action, ModalAction::Cancel));
}

#[test]
fn a_space_in_the_frame_that_moves_focus_to_the_button_never_authorizes() {
    let mut harness = Harness::new(armed_review());
    // Tab stops until the next one is the Authorize button.
    for _ in 0..8 {
        harness.frame(tab());
        if harness.focused().as_deref() == Some(AUTHORIZE) {
            break;
        }
    }
    assert_eq!(harness.focused().as_deref(), Some(AUTHORIZE));
    // Back one stop with Shift+Tab; then Tab and Space arrive together in one frame.
    let back = Event::Key {
        key: Key::Tab,
        physical_key: Some(Key::Tab),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    };
    harness.frame(vec![back]);
    assert_ne!(harness.focused().as_deref(), Some(AUTHORIZE));
    assert!(
        !harness.authorized_by(vec![
            vec![
                key(Key::Tab, true, false),
                key(Key::Tab, false, false),
                key(Key::Space, true, false),
            ],
            vec![key(Key::Space, false, false)],
        ]),
        "a Space that arrives with the focus change is not yet a deliberate activation"
    );
}

#[test]
fn a_banner_dismiss_and_a_heading_link_show_a_focus_ring() {
    use tuxmaid_gui::views::widgets::{section_heading_action, status_banner};
    let ctx = egui::Context::default();
    THEME.apply(&ctx);
    let mut ringed = std::collections::HashSet::new();
    for step in 0..12 {
        let events = if step % 2 == 0 { tab() } else { Vec::new() };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    status_banner(
                        ui,
                        &THEME,
                        "Operation completed",
                        tuxmaid_gui::banners::BannerKind::Success,
                        "Dismiss",
                    );
                    section_heading_action(ui, &THEME, "Scan results", "Clear all", true);
                });
            },
        );
        output.textures_delta.clear();
        let mut shapes = Vec::new();
        for clipped in &output.shapes {
            flatten(&clipped.shape, &mut shapes);
        }
        for label in ["Dismiss", "Clear all"] {
            let Some(text) = shapes.iter().find_map(|shape| match shape {
                epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            }) else {
                continue;
            };
            let focused = ctx
                .memory(|memory| memory.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|response| response.rect.contains_rect(text));
            let ring = shapes.iter().any(|shape| {
                matches!(shape, epaint::Shape::Rect(rect)
                    if rect.stroke.color == THEME.focus_ring() && rect.rect.contains_rect(text))
            });
            if focused && step % 2 == 1 {
                assert!(ring, "the focused {label} shows no focus ring");
                ringed.insert(label);
            }
        }
    }
    assert_eq!(ringed.len(), 2, "Tab reached only {ringed:?}");
}
