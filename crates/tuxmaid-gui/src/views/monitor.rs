//! System Monitor: per-core CPU, memory, network, disk I/O and GPU with bounded history graphs.

use crate::icons::{icon, Icon};
use crate::monitoring::{human_rate, MonitorState, RefreshRate};
use crate::theme::{space, text, ThemeMode};
use crate::views::charts::{core_bars, legend, line_chart, Series};
use crate::views::widgets::{card_frame, page_header, selection_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::system::human_bytes;
use tuxmaid_linux::gpu::GpuReading;

pub enum MonitorAction {
    None,
    SetRefresh(RefreshRate),
    TogglePause,
}

fn section(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    kind: Icon,
    title: &str,
    trailing: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    card_frame(theme, 14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icon(ui, kind, theme.text_secondary(), 14.0);
            ui.label(
                RichText::new(title)
                    .size(text::SECTION)
                    .color(theme.text_primary()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(trailing)
                        .size(text::DESCRIPTION)
                        .color(theme.text_secondary()),
                );
            });
        });
        ui.add_space(space::SM);
        body(ui);
    });
    ui.add_space(space::MD);
}

pub fn render_monitor_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &MonitorState,
    language: Language,
) -> MonitorAction {
    let mut action = MonitorAction::None;
    let t = |key| translate(key, language);

    if page_header(
        ui,
        theme,
        t("System Monitor"),
        t("Live CPU, memory, network, disk and GPU activity. History is kept in memory only."),
        if state.paused {
            t("Resume")
        } else {
            t("Pause")
        },
        true,
    ) {
        action = MonitorAction::TogglePause;
    }
    ui.add_space(space::SM);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t("Refresh"))
                .size(text::DESCRIPTION)
                .color(theme.text_secondary()),
        );
        for rate in RefreshRate::ALL {
            if selection_button(ui, theme, t(rate.label_key()), state.refresh == rate) {
                action = MonitorAction::SetRefresh(rate);
            }
        }
        if state.paused {
            ui.label(
                RichText::new(t("Paused"))
                    .size(text::DESCRIPTION)
                    .color(theme.warning()),
            );
        }
    });
    ui.add_space(space::MD);

    let Some(live) = &state.live else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(t("Reading system state…")).color(theme.text_secondary()));
        });
        return action;
    };
    let sample = &live.sample;
    let capacity = state.cpu.capacity();

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("monitor_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let cpu_now = sample
                .cpu_total
                .map(|c| format!("{:.0}%", c * 100.0))
                .unwrap_or_else(|| "—".into());
            section(ui, theme, Icon::Chip, t("Processor"), &cpu_now, |ui| {
                line_chart(
                    ui,
                    theme,
                    &[Series {
                        values: state.cpu.values().collect(),
                        color: theme.accent(),
                        label: "cpu",
                    }],
                    capacity,
                    Some(100.0),
                    90.0,
                );
                ui.add_space(space::SM);
                ui.label(
                    RichText::new(t("Per core"))
                        .size(text::META)
                        .color(theme.text_secondary()),
                );
                core_bars(ui, theme, &sample.cpu_cores, 48.0);
            });

            let memory_now = sample
                .memory
                .as_ref()
                .map(|m| format!("{} / {}", human_bytes(m.used()), human_bytes(m.total)))
                .unwrap_or_else(|| "—".into());
            section(ui, theme, Icon::Memory, t("Memory"), &memory_now, |ui| {
                line_chart(
                    ui,
                    theme,
                    &[
                        Series {
                            values: state.memory.values().collect(),
                            color: theme.accent(),
                            label: "ram",
                        },
                        Series {
                            values: state.swap.values().collect(),
                            color: theme.warning(),
                            label: "swap",
                        },
                    ],
                    capacity,
                    Some(100.0),
                    80.0,
                );
                legend(
                    ui,
                    theme,
                    &[
                        (theme.accent(), t("RAM used %").to_string()),
                        (theme.warning(), t("Swap used %").to_string()),
                    ],
                );
            });

            let rx_now = state.net_rx.latest().map(|v| human_rate(v as f64)).unwrap_or_else(|| "—".into());
            let tx_now = state.net_tx.latest().map(|v| human_rate(v as f64)).unwrap_or_else(|| "—".into());
            section(
                ui,
                theme,
                Icon::Network,
                t("Network"),
                &format!("{} {rx_now} · {} {tx_now}", t("Download"), t("Upload")),
                |ui| {
                    line_chart(
                        ui,
                        theme,
                        &[
                            Series {
                                values: state.net_rx.values().collect(),
                                color: theme.accent(),
                                label: "rx",
                            },
                            Series {
                                values: state.net_tx.values().collect(),
                                color: theme.text_secondary(),
                                label: "tx",
                            },
                        ],
                        capacity,
                        None,
                        80.0,
                    );
                    legend(
                        ui,
                        theme,
                        &[
                            (theme.accent(), t("Download").to_string()),
                            (theme.text_secondary(), t("Upload").to_string()),
                        ],
                    );
                    ui.add_space(space::XS);
                    egui::Grid::new("net_table").num_columns(4).spacing([18.0, 3.0]).show(ui, |ui| {
                        for header in [t("Interface"), t("Download"), t("Upload"), t("Total received")] {
                            ui.label(RichText::new(header).size(text::META).color(theme.text_secondary()));
                        }
                        ui.end_row();
                        for net in &sample.network {
                            let name = if net.is_virtual {
                                format!("{} ({})", net.interface, t("virtual"))
                            } else {
                                net.interface.clone()
                            };
                            ui.label(RichText::new(name).size(text::DESCRIPTION));
                            ui.label(RichText::new(net.rx_bytes_per_sec.map(human_rate).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.label(RichText::new(net.tx_bytes_per_sec.map(human_rate).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.label(RichText::new(human_bytes(net.rx_total)).size(text::DESCRIPTION));
                            ui.end_row();
                        }
                    });
                },
            );

            let read_now = state.disk_read.latest().map(|v| human_rate(v as f64)).unwrap_or_else(|| "—".into());
            let write_now = state.disk_write.latest().map(|v| human_rate(v as f64)).unwrap_or_else(|| "—".into());
            section(
                ui,
                theme,
                Icon::HardDrive,
                t("Disk I/O"),
                &format!("{} {read_now}  {} {write_now}", t("R"), t("W")),
                |ui| {
                    line_chart(
                        ui,
                        theme,
                        &[
                            Series {
                                values: state.disk_read.values().collect(),
                                color: theme.accent(),
                                label: "read",
                            },
                            Series {
                                values: state.disk_write.values().collect(),
                                color: theme.warning(),
                                label: "write",
                            },
                        ],
                        capacity,
                        None,
                        80.0,
                    );
                    legend(
                        ui,
                        theme,
                        &[
                            (theme.accent(), t("Read").to_string()),
                            (theme.warning(), t("Write").to_string()),
                        ],
                    );
                    ui.add_space(space::XS);
                    egui::Grid::new("disk_table").num_columns(4).spacing([18.0, 3.0]).show(ui, |ui| {
                        for header in [t("Device"), t("Read"), t("Write"), t("Busy")] {
                            ui.label(RichText::new(header).size(text::META).color(theme.text_secondary()));
                        }
                        ui.end_row();
                        for disk in &sample.disks {
                            ui.label(RichText::new(&disk.name).size(text::DESCRIPTION));
                            ui.label(RichText::new(disk.read_bytes_per_sec.map(human_rate).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.label(RichText::new(disk.write_bytes_per_sec.map(human_rate).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.label(RichText::new(disk.busy_fraction.map(|b| format!("{:.0}%", b * 100.0)).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.end_row();
                        }
                    });
                },
            );

            section(ui, theme, Icon::Activity, t("Graphics"), "", |ui| {
                if state.gpus.is_empty() {
                    ui.label(RichText::new(t("No GPU found through DRM")).color(theme.text_secondary()));
                }
                egui::Grid::new("gpu_table").num_columns(5).spacing([18.0, 3.0]).show(ui, |ui| {
                    for header in [t("Device"), t("State"), t("Utilization"), t("Temperature"), t("VRAM")] {
                        ui.label(RichText::new(header).size(text::META).color(theme.text_secondary()));
                    }
                    ui.end_row();
                    for gpu in &state.gpus {
                        ui.label(RichText::new(format!(
                            "{} {} ({})",
                            gpu.device.card,
                            gpu.device.vendor.name(),
                            gpu.device.driver.as_deref().unwrap_or("?")
                        )).size(text::DESCRIPTION));
                        match &gpu.reading {
                            GpuReading::Asleep => {
                                ui.label(RichText::new(t("Asleep")).size(text::DESCRIPTION).color(theme.text_secondary()));
                                for _ in 0..3 {
                                    ui.label("—");
                                }
                            }
                            GpuReading::Unavailable(reason) => {
                                ui.label(RichText::new(t("Unavailable")).size(text::DESCRIPTION).color(theme.text_secondary()))
                                    .on_hover_text(reason);
                                for _ in 0..3 {
                                    ui.label("—");
                                }
                            }
                            GpuReading::Sample(s) => {
                                ui.label(RichText::new(t("Active")).size(text::DESCRIPTION));
                                ui.label(RichText::new(s.utilization_percent.map(|u| format!("{u:.0}%")).unwrap_or_else(|| t("n/a").into())).size(text::DESCRIPTION));
                                ui.label(RichText::new(s.temperature_c.map(|c| format!("{c:.0} °C")).unwrap_or_else(|| t("n/a").into())).size(text::DESCRIPTION));
                                ui.label(RichText::new(match (s.vram_used_bytes, s.vram_total_bytes) {
                                    (Some(u), Some(total)) => format!("{} / {}", human_bytes(u), human_bytes(total)),
                                    _ => t("n/a").into(),
                                }).size(text::DESCRIPTION));
                            }
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(space::XS);
                ui.label(
                    RichText::new(t("A sleeping GPU is never queried, so monitoring does not wake it. Intel utilization needs the i915 PMU and is not shown."))
                        .size(text::META)
                        .color(theme.text_secondary()),
                );
            });
        });
    action
}
