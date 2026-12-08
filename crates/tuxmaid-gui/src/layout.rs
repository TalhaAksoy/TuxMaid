//! Window sizing for small and scaled screens.
//!
//! A laptop at 125–200 % scaling offers far fewer logical pixels than the 1180×790 the layout was
//! designed for (1366×768 at 150 % is 911×512 before the panel and the title bar). The window
//! therefore starts at a size that fits the monitor it opened on, accepts a small minimum, and the
//! page content keeps the layout of [`MIN_PAGE`]: below that it scrolls instead of squeezing or
//! clipping controls. Larger windows are unchanged.

use eframe::egui;
use std::time::{Duration, Instant};

/// The size the window opens at when the monitor has room for it.
pub const DEFAULT_WINDOW: egui::Vec2 = egui::vec2(1180.0, 790.0);
/// The smallest window the user can resize to. Every page and the review dialog stay usable at
/// this size: they scroll down, and the review's Cancel and Authorize buttons stay pinned. It is
/// wide enough for [`MIN_PAGE`] beside the compact sidebar, so nothing needs sideways scrolling,
/// and no wider than the narrowest verified screen (1280×720 at 200 %: 640 points).
pub const MIN_WINDOW: egui::Vec2 = egui::vec2(640.0, 290.0);
/// The smallest page the views lay out for. Narrower, the page scrolls sideways; lower, it
/// scrolls down. The width was checked on all 19 modules in Turkish, empty and with data
/// (`no_module_paints_beyond_a_narrow_window`); the height is the content area of the former
/// 960×640 minimum window.
pub const MIN_PAGE: egui::Vec2 = egui::vec2(MIN_PAGE_WIDTH, 532.0);
const MIN_PAGE_WIDTH: f32 = 540.0;

/// The page's padding: the reference 36×28 points, tighter on a narrow or short window so the
/// content keeps the room.
pub fn content_padding(window: egui::Vec2) -> egui::Vec2 {
    egui::vec2(
        if window.x < COMPACT_SIDEBAR_BELOW {
            16.0
        } else {
            crate::theme::metrics::CONTENT_PADDING_X
        },
        if window.y < 500.0 {
            16.0
        } else {
            crate::theme::metrics::CONTENT_PADDING_Y
        },
    )
}
/// Below this window width the sidebar shows icons only, unless the user expanded it.
pub const COMPACT_SIDEBAR_BELOW: f32 = 960.0;
/// Room kept free around a window fitted to the monitor: panels, docks, the title bar and the
/// offset at which the desktop places the window. The monitor size is all winit reports; neither
/// the work area nor (on Wayland) the window's position is available to the window. Ubuntu's dock
/// takes about 75 points on the left and GNOME places a new window right beside it, then grows it
/// to the right: 48 points of width were not enough at 125 % on 1280×800.
pub const MONITOR_MARGIN: egui::Vec2 = egui::vec2(160.0, 160.0);

/// The viewport the application opens with; `main` and the capture example share it.
pub fn viewport_builder() -> egui::ViewportBuilder {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(DEFAULT_WINDOW)
        .with_min_inner_size(MIN_WINDOW)
        // Wayland app id / X11 WM_CLASS; matches the desktop entry and AppStream id.
        .with_app_id("io.devopen.tuxmaid")
        .with_title("TuxMaid")
        .with_active(true)
        .with_resizable(true);
    match crate::branding::viewport_icon() {
        Some(icon) => viewport.with_icon(icon),
        None => viewport,
    }
}

/// The window size for a monitor of `monitor` logical pixels: the default where it fits, otherwise
/// the monitor less [`MONITOR_MARGIN`], never below [`MIN_WINDOW`].
pub fn fitted_window(monitor: egui::Vec2) -> egui::Vec2 {
    (monitor - MONITOR_MARGIN)
        .min(DEFAULT_WINDOW)
        .max(MIN_WINDOW)
}

/// Below this many points of room (the monitor less [`MONITOR_MARGIN`]) in either direction the
/// window opens maximised: the desktop then fits it to its work area exactly, whatever position
/// it would have given a free window. Wayland tells a window neither its position nor the work
/// area, so a free window that small could end up partly under a panel.
pub const MAXIMIZE_BELOW: egui::Vec2 = egui::vec2(760.0, 400.0);

/// How the window is fitted to a monitor of `monitor` logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Size(egui::Vec2),
    Maximize,
}

pub fn fit_for(monitor: egui::Vec2) -> Fit {
    let room = monitor - MONITOR_MARGIN;
    if room.x < MAXIMIZE_BELOW.x || room.y < MAXIMIZE_BELOW.y {
        Fit::Maximize
    } else {
        Fit::Size(fitted_window(monitor))
    }
}

/// After asking for a size, whether the desktop's answer means the window does not fit where it
/// was placed. A compositor that keeps a window inside its work area gives it less than it asked
/// for, but does not move it: the window then reaches the screen's edge, and maximising lets the
/// desktop fit it to the work area exactly. A size that has not changed yet is no answer.
pub fn clamped_by_desktop(before: egui::Vec2, wanted: egui::Vec2, now: egui::Vec2) -> bool {
    let answered = (now - before).abs().max_elem() > 2.0;
    answered && (wanted.x - now.x > CLAMP_TOLERANCE || wanted.y - now.y > CLAMP_TOLERANCE)
}

/// Less than this many points short of the requested size counts as rounding, not clamping.
const CLAMP_TOLERANCE: f32 = 8.0;

/// Fits the window to its monitor once, shortly after it opens. eframe clamps the first size to
/// the whole monitor (on Wayland with the output's integer scale), which leaves no room for panels
/// and, at fractional scales, can be smaller or larger than the screen really is.
#[derive(Default)]
pub struct WindowFit {
    first_frame: Option<Instant>,
    done: bool,
    /// The size asked for, the size before asking, and when.
    requested: Option<(egui::Vec2, egui::Vec2, Instant)>,
    last_logged: Option<String>,
}

/// How long the fit waits for the compositor to report the monitor.
const FIT_WINDOW: Duration = Duration::from_secs(3);
/// How long the fit watches the desktop's answer to the size it asked for.
const ANSWER_WINDOW: Duration = Duration::from_millis(1500);

impl WindowFit {
    /// A fit that never resizes (the capture example opens at an exact size); geometry logging
    /// still works.
    pub fn disabled() -> Self {
        Self {
            done: true,
            ..Self::default()
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        let (monitor, inner, outer, native_ppp, maximized, fullscreen) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.monitor_size,
                viewport.inner_rect,
                viewport.outer_rect,
                viewport.native_pixels_per_point,
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        });
        // The window's size in points. Wayland gives a window no position, so egui reports no
        // inner rectangle there; the size of the area egui lays out is the inner size.
        let size = ctx.content_rect().size();
        self.log_geometry(ctx, size, monitor, inner, outer, native_ppp);
        if let Some((wanted, before, at)) = self.requested {
            if clamped_by_desktop(before, wanted, size) {
                self.requested = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            } else if (size - wanted).abs().max_elem() <= 2.0 || at.elapsed() > ANSWER_WINDOW {
                self.requested = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            return;
        }
        if self.done {
            return;
        }
        let started = *self.first_frame.get_or_insert_with(Instant::now);
        let Some(monitor) = monitor else {
            if started.elapsed() > FIT_WINDOW {
                self.done = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        };
        self.done = true;
        if maximized || fullscreen || monitor.x <= 0.0 || monitor.y <= 0.0 {
            return;
        }
        match fit_for(monitor) {
            Fit::Maximize => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
            Fit::Size(wanted) => {
                if (size - wanted).abs().max_elem() > 2.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(wanted));
                    self.requested = Some((wanted, size, Instant::now()));
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
    }

    /// With `TUXMAID_LOG_GEOMETRY=1` set, print the window's geometry whenever it changes, so a
    /// test run can record what the compositor actually gave the window.
    fn log_geometry(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
        monitor: Option<egui::Vec2>,
        inner: Option<egui::Rect>,
        outer: Option<egui::Rect>,
        native_ppp: Option<f32>,
    ) {
        if std::env::var_os("TUXMAID_LOG_GEOMETRY").is_none() {
            return;
        }
        let describe_rect = |rect: Option<egui::Rect>| match rect {
            Some(rect) => format!(
                "{:.0}x{:.0}+{:.0}+{:.0}",
                rect.width(),
                rect.height(),
                rect.left(),
                rect.top()
            ),
            None => "unknown".to_string(),
        };
        let line = format!(
            "tuxmaid-geometry size={:.0}x{:.0} inner={} outer={} monitor={} native_scale={} points_per_pixel={:.3}",
            size.x,
            size.y,
            describe_rect(inner),
            describe_rect(outer),
            monitor.map_or("unknown".to_string(), |m| format!("{:.0}x{:.0}", m.x, m.y)),
            native_ppp.map_or("unknown".to_string(), |p| format!("{p:.3}")),
            ctx.pixels_per_point(),
        );
        if self.last_logged.as_ref() != Some(&line) {
            eprintln!("{line}");
            self.last_logged = Some(line);
        }
    }
}

/// Whether the sidebar shows icons only: the user's choice if they made one, otherwise whether the
/// window is narrower than [`COMPACT_SIDEBAR_BELOW`].
pub fn sidebar_is_compact(user_choice: Option<bool>, window_width: f32) -> bool {
    user_choice.unwrap_or(window_width < COMPACT_SIDEBAR_BELOW)
}

/// Lay out `content` in a page of at least [`MIN_PAGE`]; a smaller area scrolls in both directions.
/// A larger area is used as it is, so a normal window looks exactly as before.
pub fn scrollable_page(
    ui: &mut egui::Ui,
    page_id: impl std::hash::Hash + std::fmt::Debug,
    content: impl FnOnce(&mut egui::Ui),
) {
    let available = ui.available_size();
    if available.x >= MIN_PAGE.x && available.y >= MIN_PAGE.y {
        content(ui);
        return;
    }
    // The floating bars get a gutter of their own, so they never cover a button at the edge.
    let gutter = ui.spacing().scroll.bar_width + 2.0;
    let page = egui::vec2(
        if available.y < MIN_PAGE.y {
            (available.x - gutter).max(MIN_PAGE.x)
        } else {
            available.x.max(MIN_PAGE.x)
        },
        if available.x < MIN_PAGE.x {
            (available.y - gutter).max(MIN_PAGE.y)
        } else {
            available.y.max(MIN_PAGE.y)
        },
    );
    show_scroll_handles(ui);
    egui::ScrollArea::new([available.x < MIN_PAGE.x, available.y < MIN_PAGE.y])
        .id_salt(("tuxmaid_page", page_id))
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            let rect = egui::Rect::from_min_size(ui.cursor().min, page);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), content);
            ui.allocate_rect(rect, egui::Sense::hover());
        });
}

/// Keep a scroll area's handle visible while the pointer is elsewhere, so a page or a sidebar that
/// continues below the window shows that it does. The bars stay thin and float over the content.
pub fn show_scroll_handles(ui: &mut egui::Ui) {
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.dormant_handle_opacity = scroll.dormant_handle_opacity.max(0.5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fits_common_scaled_laptop_screens() {
        // 1366×768 at 150 % and 1280×720 at 150 %: the window fits with room for panels.
        for monitor in [egui::vec2(910.7, 512.0), egui::vec2(853.3, 480.0)] {
            let window = fitted_window(monitor);
            assert!(window.x <= monitor.x - MONITOR_MARGIN.x + 0.5, "{window:?}");
            assert!(window.y <= monitor.y - MONITOR_MARGIN.y + 0.5, "{window:?}");
        }
        // A large monitor keeps the designed default size.
        assert_eq!(fitted_window(egui::vec2(2560.0, 1440.0)), DEFAULT_WINDOW);
        // A tiny one never goes below the minimum.
        assert_eq!(fitted_window(egui::vec2(500.0, 300.0)), MIN_WINDOW);
    }

    #[test]
    fn a_window_beside_ubuntus_dock_stays_on_a_scaled_screen() {
        // 1280×800 at 125 % is 1024×640 points. GNOME puts a new window right of Ubuntu's dock
        // (about 75 points) and grows it to the right; the window, its frame and its shadow must
        // end inside the screen.
        let monitor = egui::vec2(1024.0, 640.0);
        let Fit::Size(window) = fit_for(monitor) else {
            panic!("1024×640 has room for a free window");
        };
        const DOCK_AND_PLACEMENT: f32 = 80.0;
        const FRAME: f32 = 30.0;
        assert!(
            DOCK_AND_PLACEMENT + window.x + FRAME <= monitor.x,
            "{window:?}"
        );
    }

    #[test]
    fn a_window_the_desktop_shrinks_is_maximised() {
        let before = egui::vec2(640.0, 400.0);
        let wanted = egui::vec2(976.0, 480.0);
        // The answer observed on GNOME: 26 points narrower than asked, not moved.
        assert!(clamped_by_desktop(before, wanted, egui::vec2(950.0, 480.0)));
        // Granted, rounded, or not answered yet: nothing to do.
        assert!(!clamped_by_desktop(before, wanted, wanted));
        assert!(!clamped_by_desktop(
            before,
            wanted,
            egui::vec2(973.0, 478.0)
        ));
        assert!(!clamped_by_desktop(before, wanted, before));
    }

    #[test]
    fn the_minimum_window_lays_out_the_page_without_sideways_scrolling() {
        // The compact sidebar, the narrow window's padding and a vertical scroll bar's gutter.
        let gutter = egui::Style::default().spacing.scroll.bar_width + 2.0;
        let page = MIN_WINDOW.x
            - crate::views::sidebar::SIDEBAR_COMPACT_WIDTH
            - 2.0 * content_padding(MIN_WINDOW).x
            - gutter;
        assert!(
            page >= MIN_PAGE.x,
            "{page} points for a {} point page",
            MIN_PAGE.x
        );
    }

    #[test]
    fn the_minimum_window_fits_every_offered_scale_of_the_supported_resolutions() {
        // The smallest logical screens the verified resolutions offer at the scales GNOME and
        // KDE list for them (GNOME needs at least 800×480 logical pixels for a scale).
        for monitor in [
            egui::vec2(853.3, 480.0),  // 1280×720 at 150 %
            egui::vec2(853.3, 533.3),  // 1280×800 at 150 %
            egui::vec2(780.6, 438.9),  // 1366×768 at 175 % (KDE)
            egui::vec2(683.0, 384.0),  // 1366×768 at 200 % (KDE)
            egui::vec2(960.0, 540.0),  // 1920×1080 at 200 %
            egui::vec2(1280.0, 720.0), // 2560×1440 at 200 %
        ] {
            assert!(MIN_WINDOW.x <= monitor.x && MIN_WINDOW.y + 70.0 <= monitor.y);
        }
    }

    #[test]
    fn a_small_screen_opens_the_window_maximised() {
        // 1366×768 at 100 % and 125 %, 1920×1080 at 150 %: a free window that fits.
        for monitor in [
            egui::vec2(1366.0, 768.0),
            egui::vec2(1092.8, 614.4),
            egui::vec2(1280.0, 720.0),
        ] {
            assert!(matches!(fit_for(monitor), Fit::Size(_)), "{monitor:?}");
        }
        // 1366×768 at 150 %, 175 % and 200 %, 1280×720 at 150 %: maximised.
        for monitor in [
            egui::vec2(910.7, 512.0),
            egui::vec2(780.6, 438.9),
            egui::vec2(683.0, 384.0),
            egui::vec2(853.3, 480.0),
        ] {
            assert_eq!(fit_for(monitor), Fit::Maximize, "{monitor:?}");
        }
    }

    #[test]
    fn the_sidebar_is_compact_only_on_narrow_windows_unless_the_user_chose() {
        assert!(!sidebar_is_compact(None, 1180.0));
        assert!(sidebar_is_compact(None, 900.0));
        assert!(!sidebar_is_compact(Some(false), 700.0));
        assert!(sidebar_is_compact(Some(true), 1600.0));
    }
}
