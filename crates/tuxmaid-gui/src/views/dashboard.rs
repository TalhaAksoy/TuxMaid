//! Dashboard: a live overview of this system built only from measured values.

use crate::icons::{icon, Icon};
use crate::monitoring::{human_rate, human_uptime, GpuStatus, MonitorState};
use crate::theme::{space, text, ThemeMode};
use crate::views::charts::usage_bar;
use crate::views::sidebar::NavTab;
use crate::views::widgets::{card_frame, page_header, quiet_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::health::{warnings, HealthInputs, HealthWarning, Severity};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::system::human_bytes;
use tuxmaid_linux::gpu::GpuReading;

pub enum DashboardAction {
    None,
    Open(NavTab),
    StartCleanScan,
}

/// What the Dashboard knows about Smart Clean in this session.
pub struct ReclaimableSummary {
    pub scanned: bool,
    pub scanning: bool,
    pub bytes: u64,
    pub items: usize,
}

const CARD_HEIGHT: f32 = 132.0;

fn card(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    kind: Icon,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    card_frame(theme, 14).show(ui, |ui| {
        ui.set_min_height(CARD_HEIGHT);
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icon(ui, kind, theme.text_secondary(), 14.0);
            ui.label(
                RichText::new(title)
                    .size(text::META)
                    .color(theme.text_secondary()),
            );
        });
        ui.add_space(space::XS);
        body(ui);
    });
}

fn big(ui: &mut egui::Ui, theme: &ThemeMode, value: &str) {
    ui.add(
        egui::Label::new(RichText::new(value).size(24.0).color(theme.text_primary())).truncate(),
    );
}

fn line(ui: &mut egui::Ui, theme: &ThemeMode, value: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(value)
                .size(text::DESCRIPTION)
                .color(theme.text_secondary()),
        )
        .truncate(),
    );
}

fn gpu_lines(ui: &mut egui::Ui, theme: &ThemeMode, gpu: &GpuStatus, language: Language) {
    let t = |key| translate(key, language);
    let name = match &gpu.reading {
        GpuReading::Sample(sample) => sample.name.clone(),
        _ => None,
    }
    .unwrap_or_else(|| {
        format!(
            "{} · {}",
            gpu.device.vendor.name(),
            gpu.device.driver.as_deref().unwrap_or("?")
        )
    });
    ui.add(
        egui::Label::new(
            RichText::new(name)
                .size(text::BODY)
                .color(theme.text_primary()),
        )
        .truncate(),
    );
    match &gpu.reading {
        GpuReading::Asleep => line(ui, theme, t("Asleep — not queried, so it stays asleep")),
        GpuReading::Unavailable(reason) => line(
            ui,
            theme,
            &format!("{}: {reason}", t("Metrics unavailable")),
        ),
        GpuReading::Sample(sample) => {
            let mut parts = Vec::new();
            match sample.utilization_percent {
                Some(u) => parts.push(format!("{u:.0}%")),
                None => parts.push(t("utilization n/a").to_string()),
            }
            if let Some(temp) = sample.temperature_c {
                parts.push(format!("{temp:.0} °C"));
            }
            if let (Some(used), Some(total)) = (sample.vram_used_bytes, sample.vram_total_bytes) {
                parts.push(format!(
                    "{} {} / {}",
                    t("VRAM"),
                    human_bytes(used),
                    human_bytes(total)
                ));
            }
            if let Some(clock) = sample.core_clock_mhz {
                parts.push(format!("{clock} MHz"));
            }
            line(ui, theme, &parts.join(" · "));
        }
    }
}

fn warning_text(warning: &HealthWarning, language: Language) -> String {
    let t = |key| translate(key, language);
    match warning {
        HealthWarning::FilesystemNearlyFull {
            mount_point,
            used_fraction,
            ..
        } => format!(
            "{} {mount_point} · {:.0}%",
            t("Filesystem nearly full:"),
            used_fraction * 100.0
        ),
        HealthWarning::TemperatureAtThreshold {
            chip,
            label,
            celsius,
            threshold,
        } => format!(
            "{} {chip} {label} · {celsius:.0} °C ≥ {threshold:.0} °C",
            t("Temperature at the driver's limit:")
        ),
        HealthWarning::BatteryWorn {
            battery,
            health_percent,
        } => format!(
            "{} {battery} · {health_percent:.0}%",
            t("Battery holds less than 80% of its design capacity:")
        ),
        HealthWarning::DriveFailing { drive, reasons } => format!(
            "{} {drive} · {}",
            t("Drive reports a critical condition:"),
            reasons.join(", ")
        ),
        HealthWarning::DriveErrors { drive, count } => {
            format!(
                "{} {drive} · {count}",
                t("Drive recorded media errors or bad sectors:")
            )
        }
        HealthWarning::DriveSpareLow {
            drive,
            spare,
            threshold,
        } => format!(
            "{} {drive} · {spare}% ≤ {threshold}%",
            t("Drive spare capacity at its threshold:")
        ),
        HealthWarning::DriveWorn {
            drive,
            percent_used,
        } => format!(
            "{} {drive} · {percent_used}%",
            t("Drive endurance used (vendor estimate):")
        ),
        HealthWarning::MemoryPressure {
            available_fraction,
            swap_used_fraction,
        } => format!(
            "{} {:.0}% / {:.0}%",
            t("Memory pressure (available / swap used):"),
            available_fraction * 100.0,
            swap_used_fraction * 100.0
        ),
    }
}

pub fn render_dashboard_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &MonitorState,
    reclaimable: &ReclaimableSummary,
    language: Language,
) -> DashboardAction {
    let mut action = DashboardAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("Dashboard"),
        t("A live overview of this system. Values the hardware does not report are shown as unavailable."),
        t("Open System Monitor"),
        true,
    ) {
        action = DashboardAction::Open(NavTab::SystemMonitor);
    }
    ui.add_space(space::SM);

    if let Some(hardware) = &state.hardware {
        let uptime = state
            .live
            .as_ref()
            .and_then(|live| live.sample.uptime_seconds)
            .map(human_uptime)
            .unwrap_or_else(|| "—".into());
        let session = match (&hardware.session.desktop, &hardware.session.session_type) {
            (Some(desktop), Some(kind)) => format!("{desktop} ({kind})"),
            (Some(desktop), None) => desktop.clone(),
            (None, Some(kind)) => kind.clone(),
            (None, None) => t("Unknown").to_string(),
        };
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "{} · Linux {} · {} · {} · {} {}",
                    hardware.os.display_name(),
                    hardware.kernel.release,
                    session,
                    hardware.kernel.hostname,
                    t("up"),
                    uptime
                ))
                .size(text::BODY)
                .color(theme.text_secondary()),
            )
            .truncate(),
        );
        ui.add_space(space::MD);
    }

    let Some(live) = &state.live else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(t("Reading system state…")).color(theme.text_secondary()));
        });
        return action;
    };
    let sample = &live.sample;

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("dashboard_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.columns(3, |columns| {
                // CPU
                card(&mut columns[0], theme, Icon::Chip, t("Processor"), |ui| {
                    big(
                        ui,
                        theme,
                        &sample
                            .cpu_total
                            .map(|c| format!("{:.0}%", c * 100.0))
                            .unwrap_or_else(|| "—".into()),
                    );
                    usage_bar(ui, theme, sample.cpu_total, 0.9);
                    ui.add_space(space::XS);
                    let freqs: Vec<u32> = sample
                        .cpu_frequencies_mhz
                        .iter()
                        .flatten()
                        .copied()
                        .collect();
                    if !freqs.is_empty() {
                        let average =
                            freqs.iter().map(|f| *f as u64).sum::<u64>() / freqs.len() as u64;
                        line(
                            ui,
                            theme,
                            &format!("{} {:.2} GHz", t("Average clock"), average as f32 / 1000.0),
                        );
                    }
                    match live.sensors.cpu_package() {
                        Some(temp) => line(
                            ui,
                            theme,
                            &format!("{} {:.0} °C", t("Package"), temp.celsius),
                        ),
                        None => line(ui, theme, t("Temperature unavailable")),
                    }
                    if let Some(load) = sample.load_average {
                        line(
                            ui,
                            theme,
                            &format!(
                                "{} {:.2} · {:.2} · {:.2}",
                                t("Load"),
                                load[0],
                                load[1],
                                load[2]
                            ),
                        );
                    }
                });
                // Memory
                card(
                    &mut columns[1],
                    theme,
                    Icon::Memory,
                    t("Memory"),
                    |ui| match &sample.memory {
                        Some(memory) => {
                            big(
                                ui,
                                theme,
                                &format!(
                                    "{} / {}",
                                    human_bytes(memory.used()),
                                    human_bytes(memory.total)
                                ),
                            );
                            usage_bar(
                                ui,
                                theme,
                                (memory.total > 0)
                                    .then(|| memory.used() as f32 / memory.total as f32),
                                0.9,
                            );
                            ui.add_space(space::XS);
                            if let Some(available) = memory.available {
                                line(
                                    ui,
                                    theme,
                                    &format!("{} {}", t("Available"), human_bytes(available)),
                                );
                            }
                            if memory.swap_total > 0 {
                                line(
                                    ui,
                                    theme,
                                    &format!(
                                        "{} {} / {}",
                                        t("Swap"),
                                        human_bytes(memory.swap_used()),
                                        human_bytes(memory.swap_total)
                                    ),
                                );
                            } else {
                                line(ui, theme, t("No swap configured"));
                            }
                            for zram in &live.sample.zram {
                                line(
                                    ui,
                                    theme,
                                    &format!(
                                        "{}: {} {} · {} {} ({})",
                                        zram.name,
                                        human_bytes(zram.original_bytes),
                                        t("data"),
                                        human_bytes(zram.memory_used_bytes),
                                        t("RAM"),
                                        zram.algorithm.as_deref().unwrap_or("?")
                                    ),
                                );
                            }
                        }
                        None => big(ui, theme, "—"),
                    },
                );
                // GPU
                card(
                    &mut columns[2],
                    theme,
                    Icon::Activity,
                    t("Graphics"),
                    |ui| {
                        if state.gpus.is_empty() {
                            line(ui, theme, t("No GPU found through DRM"));
                        }
                        for gpu in &state.gpus {
                            gpu_lines(ui, theme, gpu, language);
                            ui.add_space(space::XS);
                        }
                    },
                );
            });
            ui.add_space(space::MD);
            ui.columns(3, |columns| {
                // Storage
                card(
                    &mut columns[0],
                    theme,
                    Icon::HardDrive,
                    t("Storage"),
                    |ui| {
                        for fs in live.filesystems.iter().take(4) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(fs.mount_point.to_string_lossy())
                                        .size(text::BODY)
                                        .color(theme.text_primary()),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} / {}",
                                                human_bytes(fs.used_bytes()),
                                                human_bytes(fs.total_bytes)
                                            ))
                                            .size(text::META)
                                            .color(theme.text_secondary()),
                                        );
                                    },
                                );
                            });
                            usage_bar(ui, theme, Some(fs.used_fraction()), 0.9);
                            ui.add_space(2.0);
                        }
                        if live.filesystems.len() > 4 {
                            line(
                                ui,
                                theme,
                                &format!(
                                    "+{} {}",
                                    live.filesystems.len() - 4,
                                    t("more in Hardware & Health")
                                ),
                            );
                        }
                    },
                );
                // Network
                card(&mut columns[1], theme, Icon::Network, t("Network"), |ui| {
                    let physical: Vec<_> =
                        sample.network.iter().filter(|n| !n.is_virtual).collect();
                    let rx: Option<f64> = physical.iter().map(|n| n.rx_bytes_per_sec).sum();
                    let tx: Option<f64> = physical.iter().map(|n| n.tx_bytes_per_sec).sum();
                    big(ui, theme, &rx.map(human_rate).unwrap_or_else(|| "—".into()));
                    line(ui, theme, t("Download"));
                    line(
                        ui,
                        theme,
                        &format!(
                            "{} {}",
                            t("Upload"),
                            tx.map(human_rate).unwrap_or_else(|| "—".into())
                        ),
                    );
                    let names: Vec<&str> = physical.iter().map(|n| n.interface.as_str()).collect();
                    if !names.is_empty() {
                        line(ui, theme, &names.join(", "));
                    }
                });
                // Battery
                card(&mut columns[2], theme, Icon::Battery, t("Battery"), |ui| {
                    if live.power.batteries.is_empty() {
                        big(ui, theme, "—");
                        line(ui, theme, t("No system battery"));
                        if live.power.on_ac == Some(true) {
                            line(ui, theme, t("On AC power"));
                        }
                    }
                    for battery in &live.power.batteries {
                        big(
                            ui,
                            theme,
                            &battery
                                .capacity_percent
                                .map(|c| format!("{c}%"))
                                .unwrap_or_else(|| "—".into()),
                        );
                        usage_bar(
                            ui,
                            theme,
                            battery.capacity_percent.map(|c| c as f32 / 100.0),
                            2.0,
                        );
                        ui.add_space(space::XS);
                        if let Some(status) = &battery.status {
                            line(ui, theme, &format!("{} · {}", battery.name, t(status)));
                        }
                        match battery.health_percent {
                            Some(health) => line(
                                ui,
                                theme,
                                &format!("{} {health:.0}%", t("Health (full / design)")),
                            ),
                            None => line(ui, theme, t("Health not reported by the firmware")),
                        }
                        if let Some(watts) = battery.power_watts {
                            line(ui, theme, &format!("{watts:.1} W"));
                        }
                    }
                });
            });
            ui.add_space(space::MD);
            ui.columns(2, |columns| {
                card(
                    &mut columns[0],
                    theme,
                    Icon::Clean,
                    t("Reclaimable storage"),
                    |ui| {
                        if reclaimable.scanned {
                            big(ui, theme, &human_bytes(reclaimable.bytes));
                            line(
                                ui,
                                theme,
                                &format!(
                                    "{} {}",
                                    reclaimable.items,
                                    t("items found by Smart Clean in this session")
                                ),
                            );
                            ui.horizontal(|ui| {
                                if quiet_button(ui, theme, t("Review in Smart Clean"), true)
                                    .clicked()
                                {
                                    action = DashboardAction::Open(NavTab::SmartClean);
                                }
                            });
                        } else if reclaimable.scanning {
                            ui.spinner();
                            line(ui, theme, t("Smart Clean is scanning…"));
                        } else {
                            big(ui, theme, "—");
                            line(
                                ui,
                                theme,
                                t("Not scanned yet. Scanning only reads; nothing is deleted."),
                            );
                            ui.horizontal(|ui| {
                                if quiet_button(ui, theme, t("Scan with Smart Clean"), true)
                                    .clicked()
                                {
                                    action = DashboardAction::StartCleanScan;
                                }
                            });
                        }
                    },
                );
                card(&mut columns[1], theme, Icon::Shield, t("Health"), |ui| {
                    let found = warnings(HealthInputs {
                        filesystems: &live.filesystems,
                        sensors: Some(&live.sensors),
                        power: Some(&live.power),
                        memory: sample.memory.as_ref(),
                        drives: state
                            .hardware
                            .as_ref()
                            .map(|h| h.drives.as_slice())
                            .unwrap_or(&[]),
                    });
                    if found.is_empty() {
                        ui.horizontal(|ui| {
                            icon(ui, Icon::CheckCircle, theme.success(), 14.0);
                            ui.label(
                                RichText::new(t("No warnings from the available sensors"))
                                    .color(theme.text_primary()),
                            );
                        });
                    }
                    for warning in found.iter().take(5) {
                        let color = match warning.severity() {
                            Severity::Critical => theme.danger(),
                            Severity::Warning => theme.warning(),
                            Severity::Info => theme.text_secondary(),
                        };
                        ui.horizontal(|ui| {
                            icon(ui, Icon::AlertTriangle, color, 13.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(warning_text(warning, language))
                                        .size(text::DESCRIPTION)
                                        .color(theme.text_primary()),
                                )
                                .truncate(),
                            );
                        });
                    }
                    ui.add_space(space::XS);
                    line(ui, theme, t("Disk SMART details are in Hardware & Health."));
                });
            });
            ui.add_space(space::LG);
        });
    action
}
