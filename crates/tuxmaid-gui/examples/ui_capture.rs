//! Developer-only capture of the real TuxMaid window.
//!
//! Runs the production application (read-only scans of this machine, exactly as a user would
//! see them), waits, saves a screenshot of **its own viewport** as a PNG and exits. It never
//! captures the desktop or other windows, and it never confirms a review: destructive operations
//! need a click on the review dialog, which this harness does not send.
//!
//! ```sh
//! TUXMAID_CAPTURE_OUT=build/ui-captures/settings-dark-en.png \
//! TUXMAID_CAPTURE_TAB=settings TUXMAID_CAPTURE_THEME=dark TUXMAID_CAPTURE_LANGUAGE=en \
//! TUXMAID_CAPTURE_DELAY_MS=2500 cargo run --example ui_capture
//! ```
//!
//! `TUXMAID_CAPTURE_ZOOM=0.55` renders the same layout zoomed out, so content below the bottom of a
//! screen-sized window (long Hardware or Settings pages) appears in the capture.

use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tuxmaid_core::i18n::Language;
use tuxmaid_gui::theme::ThemeMode;
use tuxmaid_gui::views::sidebar::{navigation_tabs, NavTab};
use tuxmaid_gui::TuxMaidGuiApp;

struct Capture {
    inner: TuxMaidGuiApp,
    started: Instant,
    delay: Duration,
    out: PathBuf,
    requested: bool,
    /// Filled by the screenshot callback when the frame has been read back.
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    /// egui zoom factor; below 1.0 shows more of a page than the window height allows.
    zoom: f32,
}

impl eframe::App for Capture {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if (ctx.zoom_factor() - self.zoom).abs() > f32::EPSILON {
            ctx.set_zoom_factor(self.zoom);
        }
        eframe::App::ui(&mut self.inner, ui, frame);
        if !self.requested && self.started.elapsed() >= self.delay {
            let slot = Arc::clone(&self.shot);
            let wake = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    *slot.lock().expect("screenshot slot") = Some(image);
                    wake.request_repaint();
                }),
            ));
            self.requested = true;
        }
        let image = self.shot.lock().expect("screenshot slot").take();
        if let Some(image) = image {
            let [width, height] = image.resolution();
            let rgba: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
            match image::RgbaImage::from_raw(width as u32, height as u32, rgba) {
                Some(buffer) => {
                    if let Err(error) = buffer.save(&self.out) {
                        eprintln!("could not save {}: {error}", self.out.display());
                    } else {
                        println!("saved {}", self.out.display());
                    }
                }
                None => eprintln!("screenshot buffer size mismatch"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.started.elapsed() > self.delay + Duration::from_secs(20) {
            eprintln!("no screenshot arrived");
            std::process::exit(2);
        }
        // Wake when the screenshot is due, not on a fixed tick, so a long delay measures the
        // application's own repaint behaviour instead of the harness's.
        let wait = if self.requested {
            Duration::from_millis(50)
        } else {
            self.delay
                .saturating_sub(self.started.elapsed())
                .max(Duration::from_millis(50))
        };
        ctx.request_repaint_after(wait);
    }
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| fallback.to_string())
}

fn tab_slug(tab: NavTab) -> String {
    format!("{tab:?}").to_lowercase()
}

fn main() -> eframe::Result<()> {
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("ui_capture: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();
    let wanted = env_or("TUXMAID_CAPTURE_TAB", "smartclean").to_lowercase();
    let Some(tab) = navigation_tabs().find(|tab| tab_slug(*tab) == wanted) else {
        let names: Vec<String> = navigation_tabs().map(tab_slug).collect();
        eprintln!(
            "unknown TUXMAID_CAPTURE_TAB '{wanted}'; expected one of {}",
            names.join(", ")
        );
        std::process::exit(2);
    };
    let width: f32 = env_or("TUXMAID_CAPTURE_WIDTH", "1180")
        .parse()
        .unwrap_or(1180.0);
    let height: f32 = env_or("TUXMAID_CAPTURE_HEIGHT", "790")
        .parse()
        .unwrap_or(790.0);
    let delay = Duration::from_millis(
        env_or("TUXMAID_CAPTURE_DELAY_MS", "2500")
            .parse()
            .unwrap_or(2500),
    );
    let out = PathBuf::from(env_or(
        "TUXMAID_CAPTURE_OUT",
        "build/ui-captures/capture.png",
    ));
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut inner = TuxMaidGuiApp::new();
    inner.current_tab = tab;
    // The capture opens at exactly the requested size.
    inner.window_fit = tuxmaid_gui::layout::WindowFit::disabled();
    inner.theme_mode = if env_or("TUXMAID_CAPTURE_THEME", "dark") == "light" {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    // `TUXMAID_CAPTURE_SERVICE=<unit>` shows that system unit's detail panel (a read, as a click
    // on the row does).
    if let Ok(unit) = std::env::var("TUXMAID_CAPTURE_SERVICE") {
        inner.services_state.details =
            tuxmaid_linux::systemd::unit_details(tuxmaid_linux::systemd::Scope::System, &unit).ok();
        inner.services_state.selected = Some(unit);
    }
    // `TUXMAID_CAPTURE_PACKAGES=repos|updates|apps|details:<name>` opens that part of Packages.
    let packages = env_or("TUXMAID_CAPTURE_PACKAGES", "");
    {
        use tuxmaid_gui::views::packages::{AppInventories, PackagesMode};
        use tuxmaid_linux::package_details as pd;
        let state = &mut inner.packages_state;
        match packages.as_str() {
            "repos" => {
                state.mode = PackagesMode::Repositories;
                state.repositories = Some(tuxmaid_linux::repos::read_repositories());
            }
            "updates" => {
                state.mode = PackagesMode::Updates;
                state.updates = Some(
                    tuxmaid_linux::packages::detect()
                        .into_iter()
                        .map(|m| (m, pd::available_updates(m)))
                        .collect(),
                );
            }
            "apps" => {
                state.mode = PackagesMode::Apps;
                let has = |p| tuxmaid_linux::command::find_program(p).is_some();
                state.apps = Some(AppInventories {
                    flatpak: has("flatpak").then(pd::flatpak_list),
                    snap: has("snap").then(pd::snap_list),
                });
            }
            other => {
                if let Some(name) = other.strip_prefix("details:") {
                    if let Some(manager) = tuxmaid_linux::packages::detect().first().copied() {
                        state.details_for = Some((manager, name.to_string()));
                        state.details = Some(pd::details(manager, name));
                    }
                }
            }
        }
    }
    // `TUXMAID_CAPTURE_PROCESSES=tree|list` selects the Processes view mode.
    match env_or("TUXMAID_CAPTURE_PROCESSES", "app").as_str() {
        "tree" => {
            inner.memory_state.group_by_app = false;
            inner.memory_state.tree_view = true;
        }
        "list" => inner.memory_state.group_by_app = false,
        _ => {}
    }
    inner.language = if env_or("TUXMAID_CAPTURE_LANGUAGE", "en") == "tr" {
        Language::Turkish
    } else {
        Language::English
    };

    let options = eframe::NativeOptions {
        // The application's own viewport (minimum size included), at the requested size.
        viewport: tuxmaid_gui::layout::viewport_builder()
            .with_inner_size([width, height])
            .with_app_id("io.devopen.tuxmaid.capture")
            .with_title("TuxMaid capture"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: tuxmaid_gui::renderer::wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "tuxmaid-capture",
        options,
        Box::new(move |cc| {
            tuxmaid_gui::fonts::install_system_fonts(&cc.egui_ctx);
            Ok(Box::new(Capture {
                inner,
                started: Instant::now(),
                delay,
                out,
                requested: false,
                shot: Arc::new(Mutex::new(None)),
                zoom: env_or("TUXMAID_CAPTURE_ZOOM", "1.0")
                    .parse::<f32>()
                    .ok()
                    .filter(|zoom| (0.3..=2.0).contains(zoom))
                    .unwrap_or(1.0),
            }))
        }),
    )
}
