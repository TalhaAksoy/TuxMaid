//! Developer-only smoke test of the seven modules that use the scanning engine, in the real
//! application window with the application's own default backend.
//!
//! For each module it opens the page (Smart Clean, Developer Storage and Browser Privacy scan when
//! opened; the others get Ctrl+R, the application's refresh shortcut), waits until the scan has
//! finished, and records the time, the frame pacing and the handling of synthetic pointer input.
//! During the Duplicate Finder scan it switches to the Dashboard and back; a Treemap refresh is
//! cancelled by navigating into a folder. Afterwards every module's result is compared with the
//! sequential path computed in this process. It writes one JSON report and exits; it never stages
//! or confirms anything.
//!
//! ```sh
//! TUXMAID_SMOKE_OUT=build/smoke.json cargo run --release --example module_smoke
//! ```
//! Scans the user's real home read-only, as the application does: run it in a disposable VM or
//! against a test home (`HOME=...`).

use eframe::egui;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tuxmaid_gui::views::sidebar::NavTab;
use tuxmaid_gui::views::treemap::TreemapAction;
use tuxmaid_gui::TuxMaidGuiApp;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Module(NavTab),
    TreemapCancel,
    Done,
}

struct Smoke {
    inner: TuxMaidGuiApp,
    steps: Vec<Step>,
    index: usize,
    started: Instant,
    saw_scanning: bool,
    refresh_sent: bool,
    navigated_away: Option<Instant>,
    back: bool,
    cancel_sent: Option<f64>,
    frames: Vec<f64>,
    input: Vec<f64>,
    last: Option<Instant>,
    frame: u64,
    reports: Vec<serde_json::Value>,
    out: PathBuf,
    home: PathBuf,
}

fn summary(values: &[f64]) -> serde_json::Value {
    if values.is_empty() {
        return json!(null);
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    json!({"n": v.len(), "p50": at(0.5), "p95": at(0.95), "p99": at(0.99), "max": v[v.len() - 1],
           "over_33ms": v.iter().filter(|x| **x > 33.4).count(),
           "over_100ms": v.iter().filter(|x| **x > 100.0).count()})
}

impl Smoke {
    fn scanning(&self, tab: NavTab) -> bool {
        let app = &self.inner;
        match tab {
            NavTab::SmartClean => app.smart_clean_state.is_scanning,
            NavTab::ProjectPurge => app.project_purge_state.is_scanning,
            NavTab::DeveloperStorage => app.developer_state.is_scanning,
            NavTab::BrowserPrivacy => app.browser_state.is_scanning,
            NavTab::LargeFiles => app.large_files_state.is_scanning,
            NavTab::DuplicateFinder => app.duplicates_state.is_scanning,
            NavTab::StorageTreemap => app.treemap_state.is_scanning,
            _ => false,
        }
    }

    fn begin(&mut self) {
        self.started = Instant::now();
        self.saw_scanning = false;
        self.refresh_sent = false;
        self.navigated_away = None;
        self.back = false;
        self.cancel_sent = None;
        self.frames.clear();
        self.input.clear();
        match self.steps[self.index] {
            Step::Module(tab) => self.inner.current_tab = tab,
            Step::TreemapCancel => self.inner.current_tab = NavTab::StorageTreemap,
            Step::Done => {}
        }
    }

    fn finish(&mut self, name: &str, extra: serde_json::Value) {
        let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
        self.reports.push(json!({
            "step": name,
            "elapsed_ms": elapsed,
            "frames": summary(&self.frames),
            "input_ms": summary(&self.input),
            "detail": extra,
        }));
        self.index += 1;
        if self.index < self.steps.len() {
            self.begin();
        }
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
        match self.steps[self.index] {
            Step::Module(tab) => {
                let scanning = self.scanning(tab);
                self.saw_scanning |= scanning;
                if tab == NavTab::DuplicateFinder && self.saw_scanning {
                    // Navigation during the scan: away to the Dashboard and back.
                    if self.navigated_away.is_none() && elapsed > 50.0 {
                        self.inner.current_tab = NavTab::Dashboard;
                        self.navigated_away = Some(Instant::now());
                    } else if let Some(at) = self.navigated_away {
                        if !self.back && at.elapsed().as_millis() > 300 {
                            self.inner.current_tab = NavTab::DuplicateFinder;
                            self.back = true;
                        }
                    }
                }
                let navigation_done = tab != NavTab::DuplicateFinder || self.back;
                if self.saw_scanning && !scanning && navigation_done {
                    self.finish(&format!("{tab:?}"), json!({"scan_ms": elapsed}));
                } else if elapsed > 600_000.0 {
                    self.finish(&format!("{tab:?}"), json!({"timeout": true}));
                }
            }
            Step::TreemapCancel => {
                let state = &self.inner.treemap_state;
                if !self.refresh_sent {
                    self.refresh_sent = true;
                    let path = state.current_path.clone();
                    self.inner
                        .apply_treemap_action(TreemapAction::TriggerScan(path), ctx);
                    return;
                }
                if self.cancel_sent.is_none() && elapsed > 100.0 {
                    let child = state
                        .items
                        .iter()
                        .filter(|e| e.is_dir)
                        .max_by_key(|e| e.bytes)
                        .map(|e| e.path.clone());
                    self.cancel_sent = Some(elapsed);
                    if let Some(child) = child {
                        self.inner
                            .apply_treemap_action(TreemapAction::Navigate(child), ctx);
                    }
                    return;
                }
                if let Some(at) = self.cancel_sent {
                    if !self.inner.treemap_state.is_scanning {
                        self.finish(
                            "TreemapCancel",
                            json!({"settled_after_navigation_ms": elapsed - at}),
                        );
                    }
                }
            }
            Step::Done => {}
        }
    }

    /// Every module's result against the sequential path, computed now in this process.
    fn verify(&self) -> serde_json::Value {
        use tuxmaid_core::scan_engine::ScanBackend::Sequential;
        let app = &self.inner;
        let size = |p: &Path| tuxmaid_core::system::size_of(p, None);
        let count = |pairs: Vec<(u64, u64)>| {
            let equal = pairs.iter().filter(|(a, b)| a == b).count();
            json!({"equal": equal, "total": pairs.len()})
        };
        let smart = count(
            app.smart_clean_state
                .items
                .iter()
                .filter_map(|i| {
                    i.path
                        .as_ref()
                        .map(|p| (i.estimated_bytes, size(Path::new(p))))
                })
                .collect(),
        );
        let purge = count(
            app.project_purge_state
                .artifacts
                .iter()
                .map(|a| (a.bytes, size(Path::new(&a.path))))
                .collect(),
        );
        let developer = count(
            app.developer_state
                .sections
                .iter()
                .filter_map(|s| s.path.as_ref().map(|p| (s.bytes, size(Path::new(p)))))
                .collect(),
        );
        let browser = count(
            app.browser_state
                .reports
                .iter()
                .map(|r| {
                    (
                        r.cache_bytes,
                        r.cache_paths
                            .iter()
                            .map(|c| size(Path::new(&c.path)))
                            .sum::<u64>(),
                    )
                })
                .collect(),
        );
        let large = &app.large_files_state;
        let mut shown: Vec<_> = large
            .files
            .iter()
            .map(|f| (f.path.clone(), f.size))
            .collect();
        shown.sort();
        let mut expected: Vec<_> = tuxmaid_core::large_files::LargeOldFileScanner::scan_with(
            &large.search_paths,
            large.min_size_bytes,
            large.older_than_days,
            None,
            Sequential,
            |_, _| {},
        )
        .into_iter()
        .map(|f| (f.path, f.size))
        .collect();
        expected.sort();
        let dups = &app.duplicates_state;
        let key = |groups: &[tuxmaid_core::duplicates::DuplicateGroup]| {
            let mut k: Vec<_> = groups
                .iter()
                .map(|g| {
                    let mut f = g.files.clone();
                    f.sort();
                    (g.hash.clone(), f)
                })
                .collect();
            k.sort();
            k
        };
        let dup_expected = tuxmaid_core::duplicates::DuplicateFinder::find_duplicates_with(
            &dups.search_paths,
            dups.min_size_bytes,
            None,
            Sequential,
            |_, _, _| {},
        );
        let tree = &app.treemap_state;
        let listing =
            tuxmaid_core::analyzer::IncrementalAnalyzer::list_immediate(&tree.current_path, None);
        let treemap = listing.ok().and_then(|listing| {
            tuxmaid_core::analyzer::IncrementalAnalyzer::measure_sizes_with(
                &listing,
                None,
                tuxmaid_core::analyzer::MeasureBackend::Sequential,
                |_, _| {},
                |_| {},
            )
            .ok()
        });
        let treemap = treemap.map(|measured| {
            let pairs: Vec<(u64, u64)> = tree
                .items
                .iter()
                .filter_map(|shown| {
                    measured
                        .entries
                        .iter()
                        .find(|e| e.path == shown.path)
                        .map(|e| (shown.bytes, e.bytes))
                })
                .collect();
            count(pairs)
        });
        json!({
            "smart_clean_items": smart,
            "project_purge_artifacts": purge,
            "developer_sections": developer,
            "browser_profiles": browser,
            "large_files_equal": shown == expected, "large_files": shown.len(),
            "duplicates_equal": key(&dups.groups) == key(&dup_expected), "duplicate_groups": dups.groups.len(),
            "duplicates_skipped": dups.skipped_changed + dups.skipped_unreadable,
            "treemap_rows": treemap,
            "treemap_path": tree.current_path,
        })
    }
}

impl eframe::App for Smoke {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.events.push(egui::Event::PointerMoved(egui::pos2(
            640.0 + (self.frame % 20) as f32,
            300.0,
        )));
        // Pages that do not scan when opened get the application's refresh shortcut once.
        if let Some(Step::Module(tab)) = self.steps.get(self.index).copied() {
            let manual = matches!(
                tab,
                NavTab::ProjectPurge
                    | NavTab::LargeFiles
                    | NavTab::DuplicateFinder
                    | NavTab::StorageTreemap
            );
            if manual && !self.refresh_sent && self.started.elapsed().as_millis() > 300 {
                self.refresh_sent = true;
                for pressed in [true, false] {
                    raw.events.push(egui::Event::Key {
                        key: egui::Key::R,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    });
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let start = Instant::now();
        if let Some(last) = self.last {
            self.frames
                .push(start.duration_since(last).as_secs_f64() * 1000.0);
        }
        self.last = Some(start);
        self.inner.run_frame(ui);
        self.input.push(start.elapsed().as_secs_f64() * 1000.0);
        self.frame += 1;
        if self.index < self.steps.len() && self.steps[self.index] != Step::Done {
            self.advance(&ctx);
        }
        if self.index >= self.steps.len() || self.steps[self.index] == Step::Done {
            let report = json!({
                "backend": format!("{:?}", tuxmaid_core::scan_engine::ScanBackend::for_application(
                    tuxmaid_core::scan_engine::adaptive_backend())),
                "cpus": tuxmaid_core::scan_budget::available_cpus(),
                "home": self.home,
                "session": std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
                "desktop": std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
                "steps": self.reports,
                "accuracy": self.verify(),
            });
            if let Some(parent) = self.out.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(
                &self.out,
                serde_json::to_vec_pretty(&report).unwrap_or_default(),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
    }
}

fn main() -> eframe::Result<()> {
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("module_smoke: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();
    let out = std::env::var_os("TUXMAID_SMOKE_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("build/module-smoke.json"));
    let home = tuxmaid_core::safety::dirs_home().expect("a home folder");
    let mut inner = TuxMaidGuiApp::new();
    inner.window_fit = tuxmaid_gui::layout::WindowFit::disabled();
    // Small synthetic files count: the thresholds go down so the result has content.
    inner.large_files_state.min_size_bytes = 1024 * 1024;
    inner.duplicates_state.min_size_bytes = 1024;
    inner.treemap_state.current_path = home.clone();
    inner.treemap_state.breadcrumbs = vec![home.clone()];
    let steps = vec![
        Step::Module(NavTab::SmartClean),
        Step::Module(NavTab::DeveloperStorage),
        Step::Module(NavTab::BrowserPrivacy),
        Step::Module(NavTab::ProjectPurge),
        Step::Module(NavTab::LargeFiles),
        Step::Module(NavTab::DuplicateFinder),
        Step::Module(NavTab::StorageTreemap),
        Step::TreemapCancel,
        Step::Done,
    ];
    let options = eframe::NativeOptions {
        viewport: tuxmaid_gui::layout::viewport_builder()
            .with_inner_size([1280.0, 800.0])
            .with_app_id("io.devopen.tuxmaid.smoke")
            .with_title("TuxMaid module smoke test"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: tuxmaid_gui::renderer::wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "tuxmaid-smoke",
        options,
        Box::new(move |cc| {
            tuxmaid_gui::fonts::install_system_fonts(&cc.egui_ctx);
            let mut smoke = Smoke {
                inner,
                steps,
                index: 0,
                started: Instant::now(),
                saw_scanning: false,
                refresh_sent: false,
                navigated_away: None,
                back: false,
                cancel_sent: None,
                frames: Vec::new(),
                input: Vec::new(),
                last: None,
                frame: 0,
                reports: Vec::new(),
                out,
                home,
            };
            smoke.begin();
            Ok(Box::new(smoke))
        }),
    )
}
