//! Btrfs space allocation from `/sys/fs/btrfs/<fsid>`. Readable without privileges; nothing is
//! changed. Subvolume and snapshot listings need administrator rights and are not read here.

use std::path::Path;

/// One block-group type of a Btrfs filesystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Data,
    Metadata,
    System,
}

impl GroupKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Data => "Data",
            Self::Metadata => "Metadata",
            Self::System => "System",
        }
    }

    fn dir(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Metadata => "metadata",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocationGroup {
    pub kind: GroupKind,
    /// RAID profile(s) in use (`single`, `dup`, `raid1`, …).
    pub profiles: Vec<String>,
    /// Space allocated to this type and how much of it is used, as data (`total_bytes`,
    /// `bytes_used`)…
    pub allocated: u64,
    pub used: u64,
    /// …and as raw device space, which counts every copy (`disk_total`, `disk_used`).
    pub disk_allocated: u64,
    pub disk_used: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtrfsAllocation {
    pub fsid: String,
    pub label: Option<String>,
    /// Member block devices (`nvme0n1p4`).
    pub devices: Vec<String>,
    /// Total size of the member devices, when every one reported it.
    pub device_bytes: Option<u64>,
    pub groups: Vec<AllocationGroup>,
    pub global_reserve: Option<u64>,
}

impl BtrfsAllocation {
    /// Raw device space not yet allocated to any block group.
    pub fn unallocated(&self) -> Option<u64> {
        let allocated: u64 = self.groups.iter().map(|g| g.disk_allocated).sum();
        self.device_bytes
            .map(|total| total.saturating_sub(allocated))
    }
}

fn read_u64(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_group(fs: &Path, kind: GroupKind) -> Option<AllocationGroup> {
    let dir = fs.join("allocation").join(kind.dir());
    let mut profiles: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    profiles.sort();
    Some(AllocationGroup {
        kind,
        profiles,
        allocated: read_u64(&dir.join("total_bytes"))?,
        used: read_u64(&dir.join("bytes_used"))?,
        disk_allocated: read_u64(&dir.join("disk_total"))?,
        disk_used: read_u64(&dir.join("disk_used"))?,
    })
}

/// Every mounted Btrfs filesystem below `root` (normally `/sys/fs/btrfs`).
pub fn read_allocations_in(root: &Path) -> Vec<BtrfsAllocation> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut filesystems: Vec<BtrfsAllocation> = entries
        .flatten()
        .filter(|entry| entry.file_name() != "features" && entry.path().join("allocation").is_dir())
        .filter_map(|entry| {
            let fs = entry.path();
            let groups: Vec<AllocationGroup> =
                [GroupKind::Data, GroupKind::Metadata, GroupKind::System]
                    .into_iter()
                    .filter_map(|kind| read_group(&fs, kind))
                    .collect();
            if groups.is_empty() {
                return None;
            }
            let mut devices: Vec<String> = std::fs::read_dir(fs.join("devices"))
                .map(|d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            devices.sort();
            // `devices/<name>` links to the block device, whose `size` counts 512-byte sectors.
            let sizes: Vec<Option<u64>> = devices
                .iter()
                .map(|name| read_u64(&fs.join("devices").join(name).join("size")).map(|s| s * 512))
                .collect();
            let device_bytes = (!sizes.is_empty() && sizes.iter().all(Option::is_some))
                .then(|| sizes.iter().flatten().sum());
            let label = std::fs::read_to_string(fs.join("label"))
                .ok()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty());
            Some(BtrfsAllocation {
                fsid: entry.file_name().to_string_lossy().to_string(),
                label,
                devices,
                device_bytes,
                groups,
                global_reserve: read_u64(&fs.join("allocation/global_rsv_size")),
            })
        })
        .collect();
    filesystems.sort_by(|a, b| a.fsid.cmp(&b.fsid));
    filesystems
}

pub fn read_allocations() -> Vec<BtrfsAllocation> {
    read_allocations_in(Path::new("/sys/fs/btrfs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_allocation_reads() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/btrfs");
        let all = read_allocations_in(&root);
        assert_eq!(all.len(), 1);
        let fs = &all[0];
        assert_eq!(fs.label, None);
        assert_eq!(fs.devices, ["nvme0n1p4"]);
        assert_eq!(fs.device_bytes, Some(1_883_088_271 * 512));
        let data = &fs.groups[0];
        assert_eq!(data.kind, GroupKind::Data);
        assert_eq!(data.profiles, ["single"]);
        assert_eq!(data.allocated, 496_077_111_296);
        assert_eq!(data.disk_allocated, data.allocated, "single keeps one copy");
        let metadata = &fs.groups[1];
        assert_eq!(metadata.profiles, ["dup"]);
        assert_eq!(
            metadata.disk_allocated,
            2 * metadata.allocated,
            "dup keeps two copies"
        );
        assert_eq!(
            fs.unallocated(),
            Some(1_883_088_271 * 512 - 496_077_111_296 - 21_474_836_480 - 16_777_216)
        );
        assert_eq!(fs.global_reserve, Some(536_870_912));
    }

    #[test]
    fn a_missing_tree_reads_as_no_filesystem() {
        assert!(read_allocations_in(Path::new("/nonexistent/btrfs")).is_empty());
    }
}
