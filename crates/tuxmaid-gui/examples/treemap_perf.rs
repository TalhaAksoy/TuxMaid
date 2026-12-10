//! Developer-only performance harness for the real Storage Treemap (version 2).
//!
//! Runs the production application window on the Treemap tab, pointed at one directory, and drives
//! it through the typed actions a click produces. Every phase is observed for the same fixed window
//! (`TUXMAID_PERF_WINDOW_MS`, default 2500 ms, extended only if a scan is still running), so a short
//! parallel scan and a long sequential one are compared over the same span of frames. It writes one
//! JSON object and exits; it never stages or confirms anything.
//!
//! Phases: `first-scan` (until settled), `idle` (no forced repaint, no input), `refresh-N`,
//! `scroll` (a refresh of a directory with more entries than the canvas draws, with the wheel over
//! its list), `resize` (a refresh while the window is resized every 200 ms), `navigate-during-scan`
//! (into the largest child 50 ms after a refresh starts) and `cancel` (a refresh cancelled by
//! navigating to a cached directory after 100 ms) and `background-modules` (Duplicate Finder and
//! Large & Old Files over the dataset, with the application's defaults, while the Treemap is in
//! use; `final_ms` is when both finished).
//!
//! ```sh
//! TUXMAID_PERF_PATH=/path/to/dataset TUXMAID_PERF_OUT=build/perf/treemap.json \
//! TUXMAID_SCAN_ENGINE=parallel cargo run --release --example treemap_perf
//! ```
//!
//! What is measured, and what is not:
//! - `interval_ms`: wall time between consecutive frames (frame pacing: rendering, vsync and
//!   scheduling included). Percentiles are given with the number of frames they come from.
//! - `ui_ms`: time inside the application's frame function.
//! - `input_ms`: pointer, wheel and keyboard events injected at the start of a frame, until that
//!   frame's UI pass has handled them. It is not compositor-to-display latency, which no client can
//!   see.
//! - `scroll_consumed`: wheel events whose delta a scroll area under the pointer took.
//! - CPU, RSS, threads and descriptors come from `/proc/self`.

use eframe::egui;
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tuxmaid_core::analyzer::MeasurementState;
use tuxmaid_gui::views::sidebar::NavTab;
use tuxmaid_gui::views::treemap::TreemapAction;
use tuxmaid_gui::TuxMaidGuiApp;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    FirstScan,
    Idle,
    Refresh,
    Scroll,
    Resize,
    NavigateDuringScan,
    Cancel,
    BackgroundModules,
}

#[derive(Default)]
struct Phase {
    name: String,
    started: Option<Instant>,
    ui_ms: Vec<f64>,
    interval_ms: Vec<f64>,
    input_ms: Vec<f64>,
    first_row_ms: Option<f64>,
    final_ms: Option<f64>,
    action_at_ms: Option<f64>,
    shutdown_ms: Option<f64>,
    cpu_start: f64,
    peak_rss_kib: u64,
    peak_threads: u64,
    peak_fds: u64,
    wheel_events: u64,
    scroll_consumed: u64,
    entries: usize,
    complete: bool,
}

struct Perf {
    inner: TuxMaidGuiApp,
    main_started: Instant,
    startup_ms: Option<f64>,
    root: PathBuf,
    wide: Option<PathBuf>,
    child: Option<PathBuf>,
    plan: Vec<(Kind, String)>,
    step: usize,
    phase: Phase,
    kind: Kind,
    target: PathBuf,
    done: Vec<serde_json::Value>,
    last_frame: Option<Instant>,
    window: Duration,
    idle: Duration,
    out: PathBuf,
    idle_threads: u64,
    adapter: Option<String>,
    frame_index: u64,
    injected: bool,
    wheel_injected: f32,
    pointer: egui::Pos2,
    resize_flip: bool,
    last_resize: Option<Instant>,
    background: Option<std::thread::JoinHandle<()>>,
}

fn proc_status(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with(field))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
        .unwrap_or(0)
}

fn fd_count() -> u64 {
    std::fs::read_dir("/proc/self/fd").map_or(0, |dir| dir.count() as u64)
}

/// User + system CPU seconds of the whole process.
fn cpu_seconds() -> f64 {
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|stat| {
            let rest = &stat[stat.rfind(')')? + 2..];
            let fields: Vec<&str> = rest.split_whitespace().collect();
            let user: f64 = fields.get(11)?.parse().ok()?;
            let system: f64 = fields.get(12)?.parse().ok()?;
            Some((user + system) / ticks)
        })
        .unwrap_or(0.0)
}

fn summary(values: &[f64]) -> serde_json::Value {
    if values.is_empty() {
        return json!(null);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    let over = |limit: f64| sorted.iter().filter(|v| **v > limit).count();
    json!({
        "n": sorted.len(),
        "p50": at(0.5),
        "p95": at(0.95),
        "p99": at(0.99),
        "max": sorted[sorted.len() - 1],
        "over_33ms": over(33.4),
        "over_33ms_pct": over(33.4) as f64 * 100.0 / sorted.len() as f64,
        "over_100ms": over(100.0),
    })
}

impl Perf {
    fn begin(&mut self, ctx: &egui::Context) {
        let (kind, name) = self.plan[self.step].clone();
        self.kind = kind;
        self.phase = Phase {
            name,
            started: Some(Instant::now()),
            cpu_start: cpu_seconds(),
            ..Phase::default()
        };
        self.target = self.root.clone();
        match kind {
            Kind::FirstScan
            | Kind::Refresh
            | Kind::Resize
            | Kind::NavigateDuringScan
            | Kind::Cancel => {
                self.inner
                    .apply_treemap_action(TreemapAction::TriggerScan(self.root.clone()), ctx);
            }
            Kind::Scroll => {
                let wide = self.wide.clone().unwrap_or_else(|| self.root.clone());
                self.target = wide.clone();
                self.inner
                    .apply_treemap_action(TreemapAction::TriggerScan(wide), ctx);
            }
            Kind::BackgroundModules => {
                // Duplicate Finder and Large & Old Files over the dataset with the application's
                // defaults (1 MiB, 500 MiB), on the backend the application would use, while the
                // Treemap stays in use.
                let root = vec![self.root.clone()];
                self.background = Some(std::thread::spawn(move || {
                    let _ = tuxmaid_core::duplicates::DuplicateFinder::search(
                        &root,
                        1024 * 1024,
                        None,
                        |_, _, _| {},
                    );
                    let _ = tuxmaid_core::large_files::LargeOldFileScanner::scan(
                        &root,
                        500 * 1024 * 1024,
                        None,
                        None,
                        |_, _| {},
                    );
                }));
            }
            Kind::Idle => {}
        }
    }

    fn since(&self) -> f64 {
        self.phase
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0)
    }

    fn settled(&self) -> bool {
        let state = &self.inner.treemap_state;
        state.has_scanned && !state.is_scanning && state.current_path == self.target
    }

    fn finish(&mut self) {
        let phase = std::mem::take(&mut self.phase);
        let elapsed = phase
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0);
        let cpu = (cpu_seconds() - phase.cpu_start) * 1000.0;
        self.done.push(json!({
            "phase": phase.name,
            "window_ms": elapsed,
            "cpu_ms": cpu,
            "cpu_utilization": if elapsed > 0.0 { cpu / elapsed } else { 0.0 },
            "first_row_ms": phase.first_row_ms,
            "final_ms": phase.final_ms,
            "action_at_ms": phase.action_at_ms,
            "shutdown_ms": phase.shutdown_ms,
            "interval_ms": summary(&phase.interval_ms),
            "ui_ms": summary(&phase.ui_ms),
            "input_ms": summary(&phase.input_ms),
            "wheel_events": phase.wheel_events,
            "scroll_consumed": phase.scroll_consumed,
            "peak_rss_kib": phase.peak_rss_kib,
            "rss_end_kib": proc_status("VmRSS:"),
            "peak_threads": phase.peak_threads,
            "peak_fds": phase.peak_fds,
            "entries": phase.entries,
            "complete": phase.complete,
        }));
    }

    fn observe(&mut self) {
        let since = self.since();
        let state = &self.inner.treemap_state;
        if self.phase.first_row_ms.is_none()
            && state.current_path == self.target
            && !state.items.is_empty()
            && state
                .items
                .iter()
                .any(|entry| entry.state != MeasurementState::Pending || !entry.is_dir)
        {
            self.phase.first_row_ms = Some(since);
        }
        if self.phase.final_ms.is_none()
            && !matches!(self.kind, Kind::Idle | Kind::BackgroundModules)
            && self.settled()
        {
            self.phase.final_ms = Some(since);
        }
        self.phase.entries = state.items.len();
        self.phase.complete = state.items.complete && !state.items.walk_failed;
        self.phase.peak_rss_kib = self.phase.peak_rss_kib.max(proc_status("VmRSS:"));
        self.phase.peak_threads = self.phase.peak_threads.max(proc_status("Threads:"));
        self.phase.peak_fds = self.phase.peak_fds.max(fd_count());
    }

    /// Whether the current phase is over; also performs the phase's timed actions.
    fn phase_over(&mut self, ctx: &egui::Context) -> bool {
        let since = self.since();
        let window = self.window.as_secs_f64() * 1000.0;
        match self.kind {
            Kind::FirstScan => self.phase.final_ms.is_some(),
            Kind::Idle => since >= self.idle.as_secs_f64() * 1000.0,
            Kind::Refresh | Kind::Scroll => since >= window && self.phase.final_ms.is_some(),
            Kind::Resize => {
                if self
                    .last_resize
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(200))
                {
                    self.resize_flip = !self.resize_flip;
                    let size = if self.resize_flip {
                        egui::vec2(1100.0, 700.0)
                    } else {
                        egui::vec2(1280.0, 800.0)
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    self.last_resize = Some(Instant::now());
                }
                let over = since >= window && self.phase.final_ms.is_some();
                if over {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        1280.0, 800.0,
                    )));
                }
                over
            }
            Kind::NavigateDuringScan => {
                if self.phase.action_at_ms.is_none() && since >= 50.0 {
                    self.phase.action_at_ms = Some(since);
                    if let Some(child) = self.child.clone() {
                        self.target = child.clone();
                        self.phase.final_ms = None;
                        self.inner
                            .apply_treemap_action(TreemapAction::Navigate(child), ctx);
                    }
                }
                since >= window
                    && self.phase.action_at_ms.is_some()
                    && self.phase.final_ms.is_some()
            }
            Kind::BackgroundModules => {
                if self.phase.final_ms.is_none()
                    && self.background.as_ref().is_some_and(|b| b.is_finished())
                {
                    self.phase.final_ms = Some(since);
                    if let Some(handle) = self.background.take() {
                        let _ = handle.join();
                    }
                }
                since >= window && self.phase.final_ms.is_some()
            }
            Kind::Cancel => {
                if self.phase.action_at_ms.is_none() && since >= 100.0 {
                    self.phase.action_at_ms = Some(since);
                    // A cached directory: the canvas paints at once; the walk must stop.
                    let away = self.child.clone().unwrap_or_else(|| self.root.clone());
                    self.target = away.clone();
                    self.inner
                        .apply_treemap_action(TreemapAction::Navigate(away), ctx);
                }
                if let Some(at) = self.phase.action_at_ms {
                    let stopped = !self.inner.treemap_state.is_scanning
                        && proc_status("Threads:") <= self.idle_threads;
                    if self.phase.shutdown_ms.is_none() && stopped {
                        self.phase.shutdown_ms = Some(since - at);
                    }
                    return (self.phase.shutdown_ms.is_some() && since >= window)
                        || since - at > 60_000.0;
                }
                false
            }
        }
    }

    fn advance(&mut self, ctx: &egui::Context) {
        if !self.phase_over(ctx) {
            return;
        }
        if self.kind == Kind::Idle {
            // Every thread of the scans so far has exited: the count a cancelled walk must
            // come back to.
            self.idle_threads = proc_status("Threads:");
        }
        if self.kind == Kind::FirstScan {
            // The largest child directory, for navigation; a directory too wide to draw, for
            // scrolling.
            self.child = self
                .inner
                .treemap_state
                .items
                .iter()
                .filter(|entry| entry.is_dir)
                .max_by_key(|entry| entry.bytes)
                .map(|entry| entry.path.clone());
        }
        self.finish();
        self.step += 1;
        if self.step < self.plan.len() {
            self.begin(ctx);
        }
    }

    fn write(&self) {
        let report = json!({
            "version": 2,
            "path": self.root,
            "backend": std::env::var("TUXMAID_SCAN_ENGINE").unwrap_or_else(|_| "default".into()),
            "workers": std::env::var("TUXMAID_SCAN_WORKERS").unwrap_or_else(|_| "default".into()),
            "nice": std::env::var("TUXMAID_SCAN_NICE").unwrap_or_else(|_| "0".into()),
            "ioprio": std::env::var("TUXMAID_SCAN_IOPRIO").unwrap_or_else(|_| "default".into()),
            "cpus": std::thread::available_parallelism().map_or(0, |n| n.get()),
            "window_ms": self.window.as_millis() as u64,
            "startup_ms": self.startup_ms,
            "adapter": self.adapter,
            "idle_threads": self.idle_threads,
            "session": std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            "desktop": std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            "phases": self.done,
        });
        if let Some(parent) = self.out.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &self.out,
            serde_json::to_vec_pretty(&report).unwrap_or_default(),
        );
    }
}

impl eframe::App for Perf {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.injected = false;
        self.wheel_injected = 0.0;
        if self.kind == Kind::Idle || self.step >= self.plan.len() {
            return;
        }
        // A hand on the mouse: a small move every frame, the wheel every other frame, and Tab
        // every tenth frame (focus moves through the controls; Enter is never sent).
        self.injected = true;
        let jitter = (self.frame_index % 20) as f32;
        let pointer = self.pointer + egui::vec2(jitter, 0.0);
        raw.events.push(egui::Event::PointerMoved(pointer));
        if self.frame_index.is_multiple_of(2) {
            let delta = if self.frame_index % 8 < 4 {
                -24.0
            } else {
                24.0
            };
            self.wheel_injected = delta;
            raw.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, delta),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
        }
        if self.frame_index.is_multiple_of(10) {
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.adapter.is_none() {
            self.adapter = frame.wgpu_render_state().map(|state| {
                let info = state.adapter.get_info();
                format!(
                    "{} ({:?}, {:?}, {})",
                    info.name, info.device_type, info.backend, info.driver
                )
            });
        }
        let start = Instant::now();
        if let Some(last) = self.last_frame {
            self.phase
                .interval_ms
                .push(start.duration_since(last).as_secs_f64() * 1000.0);
        }
        self.last_frame = Some(start);
        let wheel_before = ctx.input(|input| input.smooth_scroll_delta.y);
        self.inner.run_frame(ui);
        let ui_ms = start.elapsed().as_secs_f64() * 1000.0;
        self.phase.ui_ms.push(ui_ms);
        if self.injected {
            self.phase.input_ms.push(ui_ms);
        }
        if self.wheel_injected != 0.0 {
            self.phase.wheel_events += 1;
            // A scroll area under the pointer subtracts what it uses from the frame's delta.
            let wheel_after = ctx.input(|input| input.smooth_scroll_delta.y);
            if wheel_before != 0.0 && wheel_after.abs() < wheel_before.abs() {
                self.phase.scroll_consumed += 1;
            }
        }
        if self.startup_ms.is_none() {
            self.startup_ms = Some(self.main_started.elapsed().as_secs_f64() * 1000.0);
        }
        if self.step < self.plan.len() {
            self.observe();
            self.advance(&ctx);
        }
        self.frame_index += 1;
        if self.step >= self.plan.len() {
            self.write();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.kind == Kind::Idle {
            // Idle: frames only from the application's own repaint requests, plus one wake-up
            // at the end of the phase, so its CPU is the application's idle cost.
            let left = self
                .phase
                .started
                .map_or(self.idle, |s| self.idle.saturating_sub(s.elapsed()));
            ctx.request_repaint_after(left + Duration::from_millis(5));
        } else {
            ctx.request_repaint();
        }
    }
}

fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() -> eframe::Result<()> {
    let main_started = Instant::now();
    // The same start-up as the application: never as root, renderer on the primary GPU.
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("treemap_perf: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();
    let root = std::env::var_os("TUXMAID_PERF_PATH")
        .map(PathBuf::from)
        .and_then(|path| std::fs::canonicalize(path).ok())
        .expect("TUXMAID_PERF_PATH must name an existing directory");
    let out = std::env::var_os("TUXMAID_PERF_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("build/perf/treemap.json"));
    let repeats = env_number("TUXMAID_PERF_REPEATS", 3);
    let window = Duration::from_millis(env_number("TUXMAID_PERF_WINDOW_MS", 2500));
    let idle = Duration::from_millis(env_number("TUXMAID_PERF_IDLE_MS", 3000));
    // The directory too wide for the canvas (its list scrolls): the dataset's `wide` folder.
    let wide = Some(root.join("wide")).filter(|path| path.is_dir());
    let pointer = egui::pos2(
        env_number("TUXMAID_PERF_POINTER_X", 640) as f32,
        env_number("TUXMAID_PERF_POINTER_Y", 300) as f32,
    );

    let mut plan = vec![
        (Kind::FirstScan, "first-scan".to_string()),
        (Kind::Idle, "idle".to_string()),
    ];
    for n in 1..=repeats {
        plan.push((Kind::Refresh, format!("refresh-{n}")));
    }
    if wide.is_some() {
        plan.push((Kind::Scroll, "scroll".to_string()));
    }
    plan.push((Kind::Resize, "resize".to_string()));
    plan.push((Kind::NavigateDuringScan, "navigate-during-scan".to_string()));
    // Back at the root before the cancellation case, so its refresh is a full walk.
    plan.push((Kind::Refresh, "refresh-before-cancel".to_string()));
    plan.push((Kind::Cancel, "cancel".to_string()));
    plan.push((Kind::BackgroundModules, "background-modules".to_string()));

    let mut inner = TuxMaidGuiApp::new();
    inner.current_tab = NavTab::StorageTreemap;
    inner.window_fit = tuxmaid_gui::layout::WindowFit::disabled();
    inner.treemap_state.current_path = root.clone();
    inner.treemap_state.breadcrumbs = vec![root.clone()];

    let options = eframe::NativeOptions {
        viewport: tuxmaid_gui::layout::viewport_builder()
            .with_inner_size([1280.0, 800.0])
            .with_app_id("io.devopen.tuxmaid.perf")
            .with_title("TuxMaid Treemap performance"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: tuxmaid_gui::renderer::wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "tuxmaid-perf",
        options,
        Box::new(move |cc| {
            tuxmaid_gui::fonts::install_system_fonts(&cc.egui_ctx);
            let mut perf = Perf {
                inner,
                main_started,
                startup_ms: None,
                target: root.clone(),
                root,
                wide,
                child: None,
                plan,
                step: 0,
                phase: Phase::default(),
                kind: Kind::FirstScan,
                done: Vec::new(),
                last_frame: None,
                window,
                idle,
                out,
                idle_threads: 0,
                adapter: None,
                frame_index: 0,
                injected: false,
                wheel_injected: 0.0,
                pointer,
                resize_flip: false,
                last_resize: None,
                background: None,
            };
            perf.begin(&cc.egui_ctx);
            Ok(Box::new(perf))
        }),
    )
}
