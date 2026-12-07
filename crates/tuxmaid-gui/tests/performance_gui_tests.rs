//! Headless GUI timings for docs/PERFORMANCE.md (ignored; run explicitly in release mode):
//! frame time of a large package table and memory growth over repeated navigation. Frames are
//! built by the real application code without a window or GPU, so this measures layout and
//! painting-list work, not the renderer.
//!
//!   cargo test --release -p tuxmaid-gui --test performance_gui_tests -- --ignored --nocapture --test-threads=1

#[path = "../../tuxmaid-core/tests/support/isolated_home.rs"]
mod isolated_home;

use eframe::egui::{self, Pos2, Rect};
use std::time::Instant;
use tuxmaid_core::packages::build_inventory;
use tuxmaid_gui::views::sidebar::{navigation_tabs, NavTab};
use tuxmaid_gui::TuxMaidGuiApp;
use tuxmaid_linux::packages::{InstalledPackage, Manager};

fn frame(ctx: &egui::Context, app: &mut TuxMaidGuiApp) {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1180.0, 790.0))),
            ..Default::default()
        },
        |root| app.run_frame(root),
    );
    output.textures_delta.clear();
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

#[test]
#[ignore = "timing measurement; run explicitly"]
fn package_table_frames_and_memory_over_repeated_navigation() {
    const TEST_NAME: &str = "package_table_frames_and_memory_over_repeated_navigation";
    let report = std::env::temp_dir().join(format!("tuxmaid-gui-perf-{}.txt", std::process::id()));
    if !isolated_home::is_isolated_child() {
        // The isolated child inherits this and writes what it measured there.
        std::env::set_var("TUXMAID_PERF_REPORT", &report);
    }
    if !isolated_home::run_in_child(TEST_NAME) {
        print!("{}", std::fs::read_to_string(&report).unwrap_or_default());
        let _ = std::fs::remove_file(&report);
        return;
    }
    let report = std::path::PathBuf::from(std::env::var_os("TUXMAID_PERF_REPORT").unwrap());
    let say = |line: String| {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&report)
            .unwrap();
        writeln!(f, "{line}").unwrap();
    };
    // Views may start their own (read-only) scans when visited: only the fixture home is seen.
    assert_eq!(
        std::env::var_os("HOME").map(std::path::PathBuf::from),
        Some(isolated_home::home())
    );
    let packages: Vec<InstalledPackage> = (0..20_000)
        .map(|i| InstalledPackage {
            name: format!("package-{i:05}"),
            version: "1.0-1".into(),
            summary: "A synthetic package for the frame-time measurement".into(),
            installed_bytes: Some(1 << 20),
            explicit: Some(i % 3 == 0),
            ..Default::default()
        })
        .collect();
    let inventory = build_inventory(Manager::Pacman, packages, &[], &[]);
    let ctx = egui::Context::default();
    let mut app = TuxMaidGuiApp::new();
    app.current_tab = NavTab::Packages;
    app.packages_state.inventories = vec![(Manager::Pacman, Ok(inventory))];
    app.packages_state.loaded = true;
    for _ in 0..3 {
        frame(&ctx, &mut app);
    }
    let start = Instant::now();
    for _ in 0..60 {
        frame(&ctx, &mut app);
    }
    let per_frame = start.elapsed().as_secs_f64() * 1000.0 / 60.0;
    say(format!(
        "packages table with 20 000 rows: {per_frame:.2} ms per frame (60 frames)"
    ));

    let tabs: Vec<NavTab> = navigation_tabs().collect();
    let mut worst = (NavTab::Dashboard, 0.0f64);
    for tab in &tabs {
        app.current_tab = *tab;
        let t = Instant::now();
        frame(&ctx, &mut app);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms > worst.1 {
            worst = (*tab, ms);
        }
    }
    say(format!(
        "slowest first frame of a view: {:?} {:.2} ms",
        worst.0, worst.1
    ));

    // One warm-up round fills caches (fonts, galleys, textures) that are not growth.
    for tab in &tabs {
        app.current_tab = *tab;
        frame(&ctx, &mut app);
    }
    let before = rss_kib();
    let mut samples = Vec::new();
    for round in 1..=60 {
        for tab in &tabs {
            app.current_tab = *tab;
            frame(&ctx, &mut app);
        }
        if round % 10 == 0 {
            samples.push(format!("{round}:{}", rss_kib()));
        }
    }
    say(format!("RSS KiB every 10 rounds: {}", samples.join(" ")));
    let after = rss_kib();
    say(format!(
        "memory over 60 rounds through all {} views: {before} KiB -> {after} KiB ({:+} KiB)",
        tabs.len(),
        after as i64 - before as i64
    ));
}
