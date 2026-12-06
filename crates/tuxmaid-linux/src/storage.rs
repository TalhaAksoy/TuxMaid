//! Block devices, mounted filesystems and zram from sysfs, mountinfo and `statvfs`.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::procfs::{is_pseudo_filesystem, read_mountinfo, MountInfo};

/// How a disk is attached, from its sysfs path and driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskTransport {
    Nvme,
    Sata,
    Usb,
    Mmc,
    Virtio,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockDevice {
    /// Kernel name (`nvme0n1`, `sda`).
    pub name: String,
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub serial_known: bool,
    pub size_bytes: u64,
    /// `Some(true)` for spinning disks, `Some(false)` for SSDs, `None` when unknown.
    pub rotational: Option<bool>,
    pub removable: bool,
    pub transport: DiskTransport,
    pub firmware: Option<String>,
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Whether a `/sys/block` name is a physical disk worth listing.
pub fn is_physical_disk_name(name: &str) -> bool {
    !(name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("md")
        || name.starts_with("sr")
        || name.starts_with("fd")
        || name.starts_with("nbd"))
}

pub fn read_block_devices_in(root: &Path) -> Vec<BlockDevice> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut devices: Vec<BlockDevice> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_physical_disk_name(&name) {
                return None;
            }
            let dir = entry.path();
            let sectors: u64 = read_trimmed(&dir.join("size"))?.parse().ok()?;
            if sectors == 0 {
                return None;
            }
            let real = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            let real_text = real.to_string_lossy();
            let transport = if name.starts_with("nvme") {
                DiskTransport::Nvme
            } else if name.starts_with("mmcblk") {
                DiskTransport::Mmc
            } else if name.starts_with("vd") || real_text.contains("/virtio") {
                DiskTransport::Virtio
            } else if real_text.contains("/usb") {
                DiskTransport::Usb
            } else if real_text.contains("/ata") {
                DiskTransport::Sata
            } else {
                DiskTransport::Other
            };
            let device = dir.join("device");
            Some(BlockDevice {
                model: read_trimmed(&device.join("model")),
                vendor: read_trimmed(&device.join("vendor")),
                serial_known: read_trimmed(&device.join("serial")).is_some(),
                size_bytes: sectors.saturating_mul(512),
                rotational: read_trimmed(&dir.join("queue/rotational")).map(|r| r == "1"),
                removable: read_trimmed(&dir.join("removable")).as_deref() == Some("1"),
                firmware: read_trimmed(&device.join("firmware_rev"))
                    .or_else(|| read_trimmed(&device.join("rev"))),
                transport,
                name,
            })
        })
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices
}

pub fn read_block_devices() -> Vec<BlockDevice> {
    read_block_devices_in(Path::new("/sys/block"))
}

/// Capacity of one mounted filesystem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesystemUsage {
    pub mount_point: PathBuf,
    pub source: String,
    pub fs_type: String,
    pub total_bytes: u64,
    /// Space available to unprivileged users.
    pub available_bytes: u64,
    pub free_bytes: u64,
    pub read_only: bool,
}

impl FilesystemUsage {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    /// Used fraction as `df` reports it: used / (used + available).
    pub fn used_fraction(&self) -> f32 {
        let used = self.used_bytes();
        let denominator = used + self.available_bytes;
        if denominator == 0 {
            0.0
        } else {
            used as f32 / denominator as f32
        }
    }
}

pub fn statvfs(path: &Path) -> Option<(u64, u64, u64)> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: valid NUL-terminated path and out-pointer.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let fragment = stat.f_frsize as u64;
    Some((
        stat.f_blocks as u64 * fragment,
        stat.f_bavail as u64 * fragment,
        stat.f_bfree as u64 * fragment,
    ))
}

/// Real (non-pseudo) filesystems, one entry per source device (Btrfs subvolume mounts of the same
/// filesystem collapse into the first, shortest mount point).
pub fn filesystem_usage_from(mounts: &[MountInfo]) -> Vec<FilesystemUsage> {
    let mut seen_devices = std::collections::HashSet::new();
    let mut sorted: Vec<&MountInfo> = mounts
        .iter()
        .filter(|m| !is_pseudo_filesystem(&m.fs_type))
        .filter(|m| m.source.starts_with('/') || m.fs_type == "zfs")
        .collect();
    sorted.sort_by_key(|m| m.mount_point.components().count());
    let mut out = Vec::new();
    for mount in sorted {
        if !seen_devices.insert((mount.major, mount.minor)) {
            continue;
        }
        let Some((total, available, free)) = statvfs(&mount.mount_point) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        out.push(FilesystemUsage {
            mount_point: mount.mount_point.clone(),
            source: mount.source.clone(),
            fs_type: mount.fs_type.clone(),
            total_bytes: total,
            available_bytes: available,
            free_bytes: free,
            read_only: mount.is_read_only(),
        });
    }
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out
}

pub fn filesystem_usage() -> Vec<FilesystemUsage> {
    filesystem_usage_from(&read_mountinfo())
}

/// One zram device (`/sys/block/zramN`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZramDevice {
    pub name: String,
    pub disk_size_bytes: u64,
    /// Uncompressed data stored.
    pub original_bytes: u64,
    /// Compressed size.
    pub compressed_bytes: u64,
    /// RAM consumed including allocator overhead.
    pub memory_used_bytes: u64,
    pub algorithm: Option<String>,
}

/// Parse `mm_stat`: orig_data_size compr_data_size mem_used_total …
pub fn parse_mm_stat(contents: &str) -> Option<(u64, u64, u64)> {
    let mut fields = contents.split_whitespace().map(|v| v.parse::<u64>().ok());
    Some((fields.next()??, fields.next()??, fields.next()??))
}

/// The selected algorithm is the bracketed entry of `comp_algorithm`.
pub fn selected_algorithm(contents: &str) -> Option<String> {
    contents
        .split_whitespace()
        .find(|w| w.starts_with('[') && w.ends_with(']'))
        .map(|w| w.trim_matches(|c| c == '[' || c == ']').to_string())
}

pub fn read_zram_in(root: &Path) -> Vec<ZramDevice> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut devices: Vec<ZramDevice> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("zram") {
                return None;
            }
            let dir = entry.path();
            let disk_size_bytes = read_trimmed(&dir.join("disksize"))?.parse().ok()?;
            if disk_size_bytes == 0 {
                return None;
            }
            let (original_bytes, compressed_bytes, memory_used_bytes) =
                read_trimmed(&dir.join("mm_stat"))
                    .and_then(|s| parse_mm_stat(&s))
                    .unwrap_or((0, 0, 0));
            Some(ZramDevice {
                algorithm: read_trimmed(&dir.join("comp_algorithm"))
                    .and_then(|s| selected_algorithm(&s)),
                name,
                disk_size_bytes,
                original_bytes,
                compressed_bytes,
                memory_used_bytes,
            })
        })
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices
}

pub fn read_zram() -> Vec<ZramDevice> {
    read_zram_in(Path::new("/sys/block"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn virtual_devices_are_not_physical_disks() {
        for name in ["loop0", "zram0", "dm-1", "sr0", "ram0", "md127"] {
            assert!(!is_physical_disk_name(name), "{name}");
        }
        for name in ["nvme0n1", "sda", "mmcblk0", "vda"] {
            assert!(is_physical_disk_name(name), "{name}");
        }
    }

    #[test]
    fn block_devices_report_size_and_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().join("nvme0n1");
        fs::create_dir_all(disk.join("queue")).unwrap();
        fs::create_dir_all(disk.join("device")).unwrap();
        fs::write(disk.join("size"), "1953525168\n").unwrap();
        fs::write(disk.join("queue/rotational"), "0\n").unwrap();
        fs::write(disk.join("device/model"), "Samsung SSD 990 PRO 1TB   \n").unwrap();
        fs::write(disk.join("device/firmware_rev"), "4B2QJXD7\n").unwrap();
        let loopdev = dir.path().join("loop0");
        fs::create_dir_all(&loopdev).unwrap();
        fs::write(loopdev.join("size"), "100\n").unwrap();
        let devices = read_block_devices_in(dir.path());
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].size_bytes, 1_953_525_168 * 512);
        assert_eq!(devices[0].rotational, Some(false));
        assert_eq!(devices[0].transport, DiskTransport::Nvme);
        assert_eq!(devices[0].model.as_deref(), Some("Samsung SSD 990 PRO 1TB"));
        assert_eq!(devices[0].firmware.as_deref(), Some("4B2QJXD7"));
    }

    #[test]
    fn zram_stats_and_algorithm_parse() {
        assert_eq!(
            parse_mm_stat("  4096000  1024000  1200000 0 1300000 10 0 0 0\n"),
            Some((4_096_000, 1_024_000, 1_200_000))
        );
        assert_eq!(
            selected_algorithm("lzo lzo-rle lz4 [zstd]\n").as_deref(),
            Some("zstd")
        );
    }

    #[test]
    fn df_style_used_fraction_excludes_reserved_blocks() {
        let usage = FilesystemUsage {
            mount_point: "/".into(),
            source: "/dev/x".into(),
            fs_type: "ext4".into(),
            total_bytes: 100,
            available_bytes: 45,
            free_bytes: 50,
            read_only: false,
        };
        assert_eq!(usage.used_bytes(), 50);
        assert!((usage.used_fraction() - 50.0 / 95.0).abs() < 1e-6);
    }

    #[test]
    fn a_real_root_filesystem_is_measured() {
        // In a container "/" is an overlay, which is deliberately not a reported filesystem.
        let mounts = read_mountinfo();
        let root_is_real = mounts
            .iter()
            .any(|m| m.mount_point == Path::new("/") && !is_pseudo_filesystem(&m.fs_type));
        let usage = filesystem_usage_from(&mounts);
        assert_eq!(
            usage.iter().any(|fs| fs.mount_point == Path::new("/")),
            root_is_real
        );
    }
}
