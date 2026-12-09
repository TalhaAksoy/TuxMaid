//! Developer-only performance harness for the real Storage Treemap.
//!
//! Runs the production application window on the Treemap tab, pointed at one directory, and drives
//! it through the same typed actions a click produces: a first scan, an idle period, repeated
//! refreshes, a navigation into the largest child and back, and a refresh cancelled by navigating
//! away. Every frame is timed; the process's own RSS, threads, descriptors, CPU time and read bytes
//! are sampled from `/proc/self`. It writes one JSON object and exits. It never stages or confirms
//! anything.
//!
//! ```sh
//! TUXMAID_PERF_PATH=/path/to/dataset TUXMAID_PERF_OUT=build/perf/treemap.json \
//! TUXMAID_SCAN_ENGINE=parallel cargo run --release --example treemap_perf
//! ```
//!
//! What is measured, and what is not:
//! - `ui_ms`: time inside the application's frame function (layout, painting commands, polling
//!   workers). `interval_ms`: wall time between consecutive frames (includes rendering and vsync).
//! - `input_ms`: a synthetic pointer move and scroll are injected at the start of a frame; the value
//!   is the time until that frame's UI pass has handled them. It is not end-to-end latency through
//!   the compositor, which this harness cannot see.
//! - `startup_ms`: from `main` to the end of the first frame (excludes exec and dynamic loading).

use eframe::egui;
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tuxmaid_core::analyzer::MeasurementState;
use tuxmaid_gui::views::sidebar::NavTab;
use tuxmaid_gui::views::treemap::TreemapAction;
use tuxmaid_gui::TuxMaidGuiApp;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    FirstScan,
    Idle,
    Repeat(u32),
    IntoChild,
    BackToParent,
    CancelStart,
    CancelWait,
    Done,
}

#[derive(Default)]
struct Phase {
    name: String,
    started: Option<Instant>,
    ui_ms: Vec<f64>,
    interval_ms: Vec<f64>,
    input_ms: Vec<f64>,
    first_row_ms: Option<f64>,
    first_measured_ms: Option<f64>,
    final_ms: Option<f64>,
    cancelled_at_ms: Option<f64>,
    cpu_start: f64,
    read_start: Option<u64>,
    peak_rss_kib: u64,
    peak_threads: u64,
    peak_fds: u64,
    entries: usize,
    complete: bool,
}

struct Perf {
    inner: TuxMaidGuiApp,
    main_started: Instant,
    startup_ms: Option<f64>,
    target: PathBuf,
    step: Step,
    phase: Phase,
    done: Vec<serde_json::Value>,
    last_frame: Option<Instant>,
    repeats: u32,
    idle: Duration,
    out: PathBuf,
    child: Option<PathBuf>,
    baseline_threads: u64,
    adapter: Option<String>,
    frame_index: u64,
    inject: bool,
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

/// Bytes the process caused to be read from storage; `None` when `/proc/self/io` is not readable.
fn read_bytes() -> Option<u64> {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|io| {
            io.lines()
                .find(|line| line.starts_with("read_bytes:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
}

fn summary(values: &[f64]) -> serde_json::Value {
    if values.is_empty() {
        return json!(null);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    // Frames longer than two refreshes at 60 Hz, which a user sees as a stutter.
    let over_33 = sorted.iter().filter(|v| **v > 33.4).count();
    json!({ "n": sorted.len(), "median": at(0.5), "p95": at(0.95), "max": sorted[sorted.len() - 1], "over_33ms": over_33 })
}

impl Perf {
    fn begin(&mut self, name: &str) {
        self.phase = Phase {
            name: name.into(),
            started: Some(Instant::now()),
            cpu_start: cpu_seconds(),
            read_start: read_bytes(),
            ..Phase::default()
        };
    }

    fn finish(&mut self) {
        let phase = std::mem::take(&mut self.phase);
        let elapsed = phase
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0);
        let cpu = cpu_seconds() - phase.cpu_start;
        let read = match (phase.read_start, read_bytes()) {
            (Some(start), Some(end)) => json!(end.saturating_sub(start)),
            _ => json!("unavailable"),
        };
        self.done.push(json!({
            "phase": phase.name,
            "elapsed_ms": elapsed,
            "cpu_ms": cpu * 1000.0,
            "cpu_utilization": if elapsed > 0.0 { cpu * 1000.0 / elapsed } else { 0.0 },
            "read_bytes": read,
            "first_row_ms": phase.first_row_ms,
            "first_measured_ms": phase.first_measured_ms,
            "final_ms": phase.final_ms,
            "cancelled_at_ms": phase.cancelled_at_ms,
            "ui_ms": summary(&phase.ui_ms),
            "interval_ms": summary(&phase.interval_ms),
            "input_ms": summary(&phase.input_ms),
            "peak_rss_kib": phase.peak_rss_kib,
            "rss_end_kib": proc_status("VmRSS:"),
            "peak_threads": phase.peak_threads,
            "peak_fds": phase.peak_fds,
            "entries": phase.entries,
            "complete": phase.complete,
        }));
    }

    fn since_phase(&self) -> f64 {
        self.phase
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0)
    }

    /// The listing on screen is the final answer for `path`.
    fn settled(&self) -> bool {
        let state = &self.inner.treemap_state;
        state.has_scanned && !state.is_scanning && state.current_path == self.target_path()
    }

    fn target_path(&self) -> PathBuf {
        match self.step {
            Step::IntoChild => self.child.clone().unwrap_or_else(|| self.target.clone()),
            _ => self.target.clone(),
        }
    }

    fn observe(&mut self) {
        let since = self.since_phase();
        let state = &self.inner.treemap_state;
        if self.phase.first_row_ms.is_none() && !state.items.is_empty() {
            self.phase.first_row_ms = Some(since);
        }
        if self.phase.first_measured_ms.is_none()
            && state
                .items
                .iter()
                .any(|entry| entry.is_dir && entry.state == MeasurementState::Complete)
        {
            self.phase.first_measured_ms = Some(since);
        }
        self.phase.entries = state.items.len();
        self.phase.complete = state.items.complete && !state.items.walk_failed;
        self.phase.peak_rss_kib = self.phase.peak_rss_kib.max(proc_status("VmRSS:"));
        self.phase.peak_threads = self.phase.peak_threads.max(proc_status("Threads:"));
        self.phase.peak_fds = self.phase.peak_fds.max(fd_count());
    }

    fn advance(&mut self, ctx: &egui::Context) {
        match self.step {
            Step::FirstScan | Step::Repeat(_) | Step::IntoChild | Step::BackToParent => {
                if !self.settled() {
                    return;
                }
                self.phase.final_ms = Some(self.since_phase());
                self.finish();
                self.step = match self.step {
                    Step::FirstScan => {
                        self.begin("idle");
                        Step::Idle
                    }
                    Step::Repeat(n) if n < self.repeats => {
                        self.begin(&format!("refresh-{}", n + 1));
                        self.inner.apply_treemap_action(
                            TreemapAction::TriggerScan(self.target.clone()),
                            ctx,
                        );
                        Step::Repeat(n + 1)
                    }
                    Step::Repeat(_) => {
                        // The largest child directory of the final listing.
                        self.child = self
                            .inner
                            .treemap_state
                            .items
                            .iter()
                            .filter(|entry| entry.is_dir)
                            .max_by_key(|entry| entry.bytes)
                            .map(|entry| entry.path.clone());
                        match self.child.clone() {
                            Some(child) => {
                                self.begin("navigate-into-child");
                                self.inner
                                    .apply_treemap_action(TreemapAction::Navigate(child), ctx);
                                Step::IntoChild
                            }
                            None => Step::CancelStart,
                        }
                    }
                    Step::IntoChild => {
                        self.begin("navigate-back-to-parent");
                        self.inner.apply_treemap_action(
                            TreemapAction::Navigate(self.target.clone()),
                            ctx,
                        );
                        Step::BackToParent
                    }
                    _ => Step::CancelStart,
                };
            }
            Step::Idle => {
                if self.phase.started.is_some_and(|s| s.elapsed() >= self.idle) {
                    // After seconds of idling every thread of the first scan has exited: the
                    // count the cancelled walk must come back to.
                    self.baseline_threads = proc_status("Threads:");
                    self.finish();
                    if self.repeats == 0 {
                        // Nothing to repeat: go straight on to navigation.
                        self.step = Step::Repeat(0);
                        self.begin("noop");
                        self.phase.final_ms = Some(0.0);
                    } else {
                        self.begin("refresh-1");
                        self.inner.apply_treemap_action(
                            TreemapAction::TriggerScan(self.target.clone()),
                            ctx,
                        );
                        self.step = Step::Repeat(1);
                    }
                }
            }
            Step::CancelStart => {
                // A refresh, cancelled 100 ms later by navigating to the (cached) child: the time
                // until the cancelled walk's threads are gone and the child is on screen.
                self.begin("cancel-refresh");
                self.inner
                    .apply_treemap_action(TreemapAction::TriggerScan(self.target.clone()), ctx);
                self.step = Step::CancelWait;
            }
            Step::CancelWait => {
                let since = self.since_phase();
                if self.phase.cancelled_at_ms.is_none() && since >= 100.0 {
                    self.phase.cancelled_at_ms = Some(since);
                    let away = self.child.clone().unwrap_or_else(|| self.target.clone());
                    self.inner
                        .apply_treemap_action(TreemapAction::Navigate(away), ctx);
                    return;
                }
                if let Some(cancelled_at) = self.phase.cancelled_at_ms {
                    let state = &self.inner.treemap_state;
                    let threads = proc_status("Threads:");
                    if !state.is_scanning && threads <= self.baseline_threads {
                        self.phase.final_ms = Some(since - cancelled_at);
                        self.finish();
                        self.step = Step::Done;
                    } else if since - cancelled_at > 60_000.0 {
                        self.phase.final_ms = None;
                        self.finish();
                        self.step = Step::Done;
                    }
                }
            }
            Step::Done => {}
        }
    }

    fn write(&self) {
        let report = json!({
            "path": self.target,
            "backend": std::env::var("TUXMAID_SCAN_ENGINE").unwrap_or_else(|_| "default".into()),
            "startup_ms": self.startup_ms,
            "adapter": self.adapter,
            "idle_threads": self.baseline_threads,
            "cpus": std::thread::available_parallelism().map_or(0, |n| n.get()),
            "phases": self.done,
            "notes": [
                "ui_ms: time inside the application's frame function",
                "interval_ms: wall time between frames, including rendering and vsync",
                "input_ms: synthetic pointer and scroll events, injection to end of the UI pass",
                "outside the idle phase the harness requests a repaint every frame (continuous rendering), so CPU there includes rendering; the idle phase has no forced repaint and no input",
                "cancel-refresh: navigates to the cached child 100 ms after a refresh starts; final_ms is from then until scanning stopped and the thread count returned to its idle value",
                "startup_ms: from main to the end of the first frame",
            ],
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
        // A small pointer move and scroll on every other frame, as a user's hand would produce.
        // No input while idle: the idle phase measures the application left alone.
        self.inject = self.step != Step::Idle && self.frame_index.is_multiple_of(2);
        if self.inject {
            let x = 400.0 + (self.frame_index % 40) as f32;
            raw.events
                .push(egui::Event::PointerMoved(egui::pos2(x, 360.0)));
            raw.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(
                    0.0,
                    if self.frame_index.is_multiple_of(4) {
                        -20.0
                    } else {
                        20.0
                    },
                ),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.adapter.is_none() {
            // Which GPU (or software rasterizer) drew the frames.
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
        self.inner.run_frame(ui);
        let ui_ms = start.elapsed().as_secs_f64() * 1000.0;
        self.phase.ui_ms.push(ui_ms);
        if self.inject {
            self.phase.input_ms.push(ui_ms);
        }
        if self.startup_ms.is_none() {
            self.startup_ms = Some(self.main_started.elapsed().as_secs_f64() * 1000.0);
        }
        self.observe();
        self.advance(&ctx);
        self.frame_index += 1;
        if self.step == Step::Done {
            self.write();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.step == Step::Idle {
            // Idle: frames come only from the application's own repaint requests, plus one wake-up
            // at the end of the phase, so its CPU is the application's idle cost.
            let left = self
                .phase
                .started
                .map_or(self.idle, |s| self.idle.saturating_sub(s.elapsed()));
            ctx.request_repaint_after(left + Duration::from_millis(5));
        } else {
            // Elsewhere every frame is drawn, so frame times and input handling are sampled.
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result<()> {
    let main_started = Instant::now();
    // The same start-up as the application: never as root, renderer on the primary GPU.
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("treemap_perf: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();
    let target = std::env::var_os("TUXMAID_PERF_PATH")
        .map(PathBuf::from)
        .and_then(|path| std::fs::canonicalize(path).ok())
        .expect("TUXMAID_PERF_PATH must name an existing directory");
    let out = std::env::var_os("TUXMAID_PERF_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("build/perf/treemap.json"));
    let repeats = std::env::var("TUXMAID_PERF_REPEATS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let idle = Duration::from_millis(
        std::env::var("TUXMAID_PERF_IDLE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3000),
    );

    let mut inner = TuxMaidGuiApp::new();
    inner.current_tab = NavTab::StorageTreemap;
    inner.window_fit = tuxmaid_gui::layout::WindowFit::disabled();
    inner.treemap_state.current_path = target.clone();
    inner.treemap_state.breadcrumbs = vec![target.clone()];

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
                target,
                step: Step::FirstScan,
                phase: Phase::default(),
                done: Vec::new(),
                last_frame: None,
                repeats,
                idle,
                out,
                child: None,
                baseline_threads: 0,
                adapter: None,
                frame_index: 0,
                inject: false,
            };
            perf.begin("first-scan");
            // The first scan starts the way the tab's own refresh does.
            perf.inner.apply_treemap_action(
                TreemapAction::TriggerScan(perf.target.clone()),
                &cc.egui_ctx,
            );
            Ok(Box::new(perf))
        }),
    )
}
