//! Hardware & Health: identity of the machine, CPU, memory, graphics, disks, battery and sensors.

use crate::icons::{icon, Icon};
use crate::monitoring::MonitorState;
use crate::theme::{space, text, ThemeMode};
use crate::views::charts::usage_bar;
use crate::views::widgets::{card_frame, page_header, quiet_button};
use eframe::egui::{self, RichText};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::system::human_bytes;
use tuxmaid_linux::gpu::GpuReading;
use tuxmaid_linux::storage::DiskTransport;

pub enum HardwareAction {
    None,
    Refresh,
    /// Review starting the short SMART self-test of the drive at this UDisks2 object path.
    StartSelftest(String),
}

fn section(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    kind: Icon,
    title: &str,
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
        });
        ui.add_space(space::SM);
        body(ui);
    });
    ui.add_space(space::MD);
}

fn rows(ui: &mut egui::Ui, theme: &ThemeMode, id: &str, rows: &[(&str, String)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            for (label, value) in rows {
                ui.label(
                    RichText::new(*label)
                        .size(text::DESCRIPTION)
                        .color(theme.text_secondary()),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(value)
                            .size(text::DESCRIPTION)
                            .color(theme.text_primary()),
                    )
                    .truncate(),
                );
                ui.end_row();
            }
        });
}

fn or_unknown(value: Option<&str>, unknown: &str) -> String {
    value
        .map(str::to_string)
        .unwrap_or_else(|| unknown.to_string())
}

pub fn render_hardware_view(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    state: &MonitorState,
    language: Language,
) -> HardwareAction {
    let mut action = HardwareAction::None;
    let t = |key| translate(key, language);
    let unknown = t("Not reported");

    if page_header(
        ui,
        theme,
        t("Hardware & Health"),
        t("What the kernel and firmware report about this machine. Nothing here requires administrator access."),
        t("Refresh"),
        !state.hardware_loading,
    ) {
        action = HardwareAction::Refresh;
    }
    ui.add_space(space::MD);

    let Some(hardware) = &state.hardware else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(t("Reading hardware information…")).color(theme.text_secondary()),
            );
        });
        return action;
    };

    crate::layout::scroll_bar_beside_content(ui);
    egui::ScrollArea::vertical()
        .id_salt("hardware_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let m = &hardware.machine;
            section(ui, theme, Icon::HardDrive, t("System"), |ui| {
                rows(ui, theme, "hw_system", &[
                    (t("Manufacturer"), or_unknown(m.system_vendor.as_deref(), unknown)),
                    (t("Model"), match (&m.product_name, &m.product_version) {
                        (Some(name), Some(version)) => format!("{name} ({version})"),
                        (Some(name), None) => name.clone(),
                        _ => unknown.to_string(),
                    }),
                    (t("Form factor"), m.chassis.map(|c| t(c).to_string()).unwrap_or_else(|| unknown.to_string())),
                    (t("Motherboard"), match (&m.board_vendor, &m.board_name) {
                        (Some(v), Some(n)) => format!("{v} {n}"),
                        (None, Some(n)) => n.clone(),
                        _ => unknown.to_string(),
                    }),
                    (t("Firmware"), match (&m.bios_vendor, &m.bios_version, &m.bios_date) {
                        (Some(v), Some(ver), Some(d)) => format!("{v} {ver} ({d})"),
                        (_, Some(ver), _) => ver.clone(),
                        _ => unknown.to_string(),
                    }),
                    (t("Distribution"), hardware.os.display_name().to_string()),
                    (t("Kernel"), format!("{} {}", hardware.kernel.release, hardware.kernel.machine)),
                ]);
            });

            let cpu = &hardware.cpu;
            section(ui, theme, Icon::Chip, t("Processor"), |ui| {
                let topology = match cpu.physical_cores {
                    Some(cores) => format!("{cores} {} · {} {}", t("cores"), cpu.logical, t("threads")),
                    None => format!("{} {}", cpu.logical, t("threads")),
                };
                let freqs: Vec<u32> = state
                    .live
                    .as_ref()
                    .map(|l| l.sample.cpu_frequencies_mhz.iter().flatten().copied().collect())
                    .unwrap_or_default();
                let clock = match (freqs.iter().min(), freqs.iter().max()) {
                    (Some(min), Some(max)) => format!("{min}–{max} MHz"),
                    _ => unknown.to_string(),
                };
                rows(ui, theme, "hw_cpu", &[
                    (t("Model"), or_unknown(cpu.model.as_deref(), unknown)),
                    (t("Topology"), topology),
                    (t("Current clocks"), clock),
                    (t("Frequency governor"), or_unknown(hardware.governor.as_deref(), unknown)),
                ]);
            });

            section(ui, theme, Icon::Memory, t("Memory"), |ui| {
                let memory = state.live.as_ref().and_then(|l| l.sample.memory.clone());
                let mut list = vec![
                    (t("Installed (usable)"), memory.as_ref().map(|m| human_bytes(m.total)).unwrap_or_else(|| unknown.to_string())),
                    (t("Swap"), memory.as_ref().map(|m| if m.swap_total > 0 { human_bytes(m.swap_total) } else { t("None").to_string() }).unwrap_or_else(|| unknown.to_string())),
                ];
                if let Some(live) = &state.live {
                    for zram in &live.sample.zram {
                        list.push((t("zram device"), format!(
                            "{} · {} {} · {}",
                            zram.name,
                            human_bytes(zram.disk_size_bytes),
                            t("max"),
                            zram.algorithm.as_deref().unwrap_or("?")
                        )));
                    }
                }
                list.push((t("Memory modules"), t("Module details need administrator access (SMBIOS); not read").to_string()));
                rows(ui, theme, "hw_mem", &list);
            });

            section(ui, theme, Icon::Activity, t("Graphics"), |ui| {
                if hardware.gpus.is_empty() {
                    ui.label(RichText::new(t("No GPU found through DRM")).color(theme.text_secondary()));
                }
                for (index, device) in hardware.gpus.iter().enumerate() {
                    let reading = state.gpus.iter().find(|g| g.device.card == device.card).map(|g| &g.reading);
                    let power = match state
                        .gpus
                        .iter()
                        .find(|g| g.device.card == device.card)
                        .map(|g| g.power)
                    {
                        Some(tuxmaid_linux::gpu::RuntimePower::Suspended) => t("Asleep"),
                        Some(
                            tuxmaid_linux::gpu::RuntimePower::Active
                            | tuxmaid_linux::gpu::RuntimePower::Unsupported,
                        ) => t("Active"),
                        Some(_) => t("Changing"),
                        None => t("Not reported"),
                    };
                    let name = match reading {
                        Some(GpuReading::Sample(s)) => s.name.clone(),
                        _ => None,
                    }
                    .unwrap_or_else(|| format!("{} {:04x}", device.vendor.name(), device.device_id.unwrap_or(0)));
                    rows(ui, theme, &format!("hw_gpu_{index}"), &[
                        (t("Device"), name),
                        (t("Driver"), or_unknown(device.driver.as_deref(), unknown)),
                        (t("PCI address"), or_unknown(device.pci_address.as_deref(), unknown)),
                        (t("Primary display GPU"), if device.boot_vga { t("Yes") } else { t("No") }.to_string()),
                        (t("Power state"), power.to_string()),
                    ]);
                    ui.add_space(space::SM);
                }
            });

            section(ui, theme, Icon::HardDrive, t("Disks"), |ui| {
                if hardware.disks.is_empty() {
                    ui.label(RichText::new(t("No physical disks found")).color(theme.text_secondary()));
                }
                egui::Grid::new("hw_disks").num_columns(5).spacing([18.0, 4.0]).show(ui, |ui| {
                    for header in [t("Device"), t("Model"), t("Capacity"), t("Type"), t("Firmware")] {
                        ui.label(RichText::new(header).size(text::META).color(theme.text_secondary()));
                    }
                    ui.end_row();
                    for disk in &hardware.disks {
                        let kind = match (disk.transport, disk.rotational) {
                            (DiskTransport::Nvme, _) => "NVMe SSD".to_string(),
                            (DiskTransport::Usb, _) => t("USB storage").to_string(),
                            (DiskTransport::Mmc, _) => "MMC/SD".to_string(),
                            (DiskTransport::Virtio, _) => t("Virtual disk").to_string(),
                            (_, Some(true)) => "HDD".to_string(),
                            (_, Some(false)) => "SSD".to_string(),
                            (_, None) => unknown.to_string(),
                        };
                        ui.label(RichText::new(&disk.name).size(text::DESCRIPTION));
                        ui.label(RichText::new(or_unknown(disk.model.as_deref(), unknown)).size(text::DESCRIPTION));
                        ui.label(RichText::new(human_bytes(disk.size_bytes)).size(text::DESCRIPTION));
                        ui.label(RichText::new(kind).size(text::DESCRIPTION));
                        ui.label(RichText::new(or_unknown(disk.firmware.as_deref(), unknown)).size(text::DESCRIPTION));
                        ui.end_row();
                    }
                });
                if let Some(live) = &state.live {
                    ui.add_space(space::SM);
                    for fs in &live.filesystems {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{} · {} · {}", fs.mount_point.display(), fs.fs_type, fs.source)).size(text::DESCRIPTION));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} / {}", human_bytes(fs.used_bytes()), human_bytes(fs.total_bytes))).size(text::META).color(theme.text_secondary()));
                            });
                        });
                        usage_bar(ui, theme, Some(fs.used_fraction()), 0.9);
                    }
                }
                for (index, fs) in hardware.btrfs.iter().enumerate() {
                    ui.add_space(space::SM);
                    let name = fs.label.clone().unwrap_or_else(|| fs.fsid.chars().take(8).collect());
                    ui.label(RichText::new(format!("{} · {} · {}", t("Btrfs allocation"), name, fs.devices.join(", "))).size(text::BODY).color(theme.text_primary()));
                    let mut list: Vec<(&str, String)> = fs
                        .groups
                        .iter()
                        .map(|group| {
                            let mut value = format!(
                                "{} {} {} {} · {}",
                                human_bytes(group.used),
                                t("used of"),
                                human_bytes(group.allocated),
                                t("allocated"),
                                group.profiles.join(", ")
                            );
                            if group.disk_allocated != group.allocated {
                                value.push_str(&format!(" ({} {})", human_bytes(group.disk_allocated), t("on disk")));
                            }
                            (t(group.kind.name()), value)
                        })
                        .collect();
                    list.push((t("Unallocated"), fs.unallocated().map(human_bytes).unwrap_or_else(|| unknown.to_string())));
                    list.push((t("Global reserve"), fs.global_reserve.map(human_bytes).unwrap_or_else(|| unknown.to_string())));
                    rows(ui, theme, &format!("hw_btrfs_{index}"), &list);
                }
                ui.add_space(space::XS);
                ui.add_space(space::SM);
                ui.label(RichText::new(t("SMART health (UDisks2)")).size(text::BODY).color(theme.text_primary()));
                if let Some(error) = &hardware.drives_error {
                    ui.label(RichText::new(format!("{}: {error}", t("Drive health unavailable"))).size(text::META).color(theme.text_secondary()));
                }
                for (index, drive) in hardware.drives.iter().enumerate() {
                    let name = drive.model.clone().unwrap_or_else(|| unknown.to_string());
                    let mut list: Vec<(&str, String)> = vec![(t("Model"), name)];
                    if let Some(revision) = &drive.revision {
                        list.push((t("Firmware"), revision.clone()));
                    }
                    match &drive.smart {
                        tuxmaid_linux::udisks::DriveSmart::Nvme(nvme) => {
                            list.push((t("Critical warnings"), if nvme.critical_warnings.is_empty() { t("None").to_string() } else { nvme.critical_warnings.join(", ") }));
                            list.push((t("Temperature"), nvme.temperature_c.map(|c| format!("{c:.0} °C")).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Power-on hours"), nvme.power_on_hours.map(|h| h.to_string()).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Percentage used (vendor estimate)"), nvme.percent_used.map(|p| format!("{p}%")).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Remaining endurance (derived estimate)"), nvme.remaining_endurance_estimate().map(|p| format!("{p}%")).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Available spare"), match (nvme.available_spare, nvme.spare_threshold) {
                                (Some(s), Some(th)) => format!("{s}% ({} {th}%)", t("threshold")),
                                (Some(s), None) => format!("{s}%"),
                                _ => unknown.to_string(),
                            }));
                            list.push((t("Data read / written"), match (nvme.data_read_bytes, nvme.data_written_bytes) {
                                (Some(r), Some(w)) => format!("{} / {}", human_bytes(r), human_bytes(w)),
                                _ => unknown.to_string(),
                            }));
                            list.push((t("Media and data integrity errors"), nvme.media_errors.map(|e| e.to_string()).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Power cycles / unsafe shutdowns"), match (nvme.power_cycles, nvme.unsafe_shutdowns) {
                                (Some(c), Some(u)) => format!("{c} / {u}"),
                                _ => unknown.to_string(),
                            }));
                            list.push((t("Last self-test"), nvme.selftest_status.clone().unwrap_or_else(|| unknown.to_string())));
                        }
                        tuxmaid_linux::udisks::DriveSmart::Ata(ata) => {
                            list.push((t("SMART overall assessment"), match ata.failing {
                                Some(true) => t("Failing").to_string(),
                                Some(false) => t("Passed").to_string(),
                                None if !ata.smart_supported => t("SMART not supported").to_string(),
                                None => t("Not read yet").to_string(),
                            }));
                            list.push((t("Temperature"), ata.temperature_c.map(|c| format!("{c:.0} °C")).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Power-on hours"), ata.power_on_hours.map(|h| h.to_string()).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Bad sectors"), ata.bad_sectors.map(|b| b.to_string()).unwrap_or_else(|| unknown.to_string())));
                            list.push((t("Last self-test"), ata.selftest_status.clone().unwrap_or_else(|| unknown.to_string())));
                        }
                        tuxmaid_linux::udisks::DriveSmart::None => {
                            list.push((t("SMART"), t("Not available for this drive (USB bridge or virtual disk)").to_string()));
                        }
                    }
                    rows(ui, theme, &format!("hw_smart_{index}"), &list);
                    let (testable, running) = match &drive.smart {
                        tuxmaid_linux::udisks::DriveSmart::Nvme(nvme) => (true, nvme.selftest_status.as_deref() == Some("inprogress")),
                        tuxmaid_linux::udisks::DriveSmart::Ata(ata) => (ata.smart_supported && ata.smart_enabled, ata.selftest_status.as_deref() == Some("inprogress")),
                        tuxmaid_linux::udisks::DriveSmart::None => (false, false),
                    };
                    if testable {
                        if running {
                            ui.label(RichText::new(t("A self-test is running; refresh to see its result.")).size(text::META).color(theme.text_secondary()));
                        } else if quiet_button(ui, theme, t("Run short self-test"), true).clicked() {
                            action = HardwareAction::StartSelftest(drive.object_path.clone());
                        }
                    }
                    ui.add_space(space::SM);
                }
                ui.label(RichText::new(t("No single health percentage is shown: drives do not report one. A short self-test is started only after you review it; it reads but never writes your data.")).size(text::META).color(theme.text_secondary()));
            });

            if let Some(live) = &state.live {
                section(ui, theme, Icon::Battery, t("Battery"), |ui| {
                    if live.power.batteries.is_empty() {
                        ui.label(RichText::new(t("No system battery")).color(theme.text_secondary()));
                    }
                    for (index, battery) in live.power.batteries.iter().enumerate() {
                        rows(ui, theme, &format!("hw_bat_{index}"), &[
                            (t("Battery"), battery.name.clone()),
                            (t("Manufacturer"), or_unknown(battery.manufacturer.as_deref(), unknown)),
                            (t("Model"), or_unknown(battery.model.as_deref(), unknown)),
                            (t("Technology"), or_unknown(battery.technology.as_deref(), unknown)),
                            (t("Charge"), battery.capacity_percent.map(|c| format!("{c}%")).unwrap_or_else(|| unknown.to_string())),
                            (t("Health (full / design)"), battery.health_percent.map(|h| format!("{h:.1}%")).unwrap_or_else(|| unknown.to_string())),
                            (t("Charge cycles"), battery.cycle_count.map(|c| c.to_string()).unwrap_or_else(|| unknown.to_string())),
                        ]);
                    }
                });

                section(ui, theme, Icon::Thermometer, t("Sensors"), |ui| {
                    if live.sensors.temperatures.is_empty() && live.sensors.fans.is_empty() {
                        ui.label(RichText::new(t("No hwmon sensors exposed")).color(theme.text_secondary()));
                    }
                    egui::Grid::new("hw_sensors").num_columns(4).spacing([18.0, 3.0]).show(ui, |ui| {
                        for header in [t("Chip"), t("Sensor"), t("Value"), t("Limit")] {
                            ui.label(RichText::new(header).size(text::META).color(theme.text_secondary()));
                        }
                        ui.end_row();
                        for reading in &live.sensors.temperatures {
                            let color = if reading.is_alarming() { theme.danger() } else { theme.text_primary() };
                            ui.label(RichText::new(&reading.chip).size(text::DESCRIPTION));
                            ui.label(RichText::new(&reading.label).size(text::DESCRIPTION));
                            ui.label(RichText::new(format!("{:.1} °C", reading.celsius)).size(text::DESCRIPTION).color(color));
                            ui.label(RichText::new(reading.critical.or(reading.high).map(|c| format!("{c:.0} °C")).unwrap_or_else(|| "—".into())).size(text::DESCRIPTION));
                            ui.end_row();
                        }
                        for fan in &live.sensors.fans {
                            ui.label(RichText::new(&fan.chip).size(text::DESCRIPTION));
                            ui.label(RichText::new(&fan.label).size(text::DESCRIPTION));
                            ui.label(RichText::new(format!("{} RPM", fan.rpm)).size(text::DESCRIPTION));
                            ui.label("—");
                            ui.end_row();
                        }
                    });
                });
            }
        });
    action
}
