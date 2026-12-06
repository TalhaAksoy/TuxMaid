//! Machine, board and firmware identity from `/sys/class/dmi/id`.
//!
//! Only the world-readable attributes are read. Serial numbers and UUIDs are root-only by design
//! and are never requested. Placeholder strings that vendors leave in firmware ("To Be Filled By
//! O.E.M.", "Default string", …) are reported as unknown.

use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MachineIdentity {
    pub system_vendor: Option<String>,
    pub product_name: Option<String>,
    pub product_version: Option<String>,
    pub board_vendor: Option<String>,
    pub board_name: Option<String>,
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    pub bios_date: Option<String>,
    /// `chassis_type` mapped to a word (laptop, desktop, …) when it is a known SMBIOS code.
    pub chassis: Option<&'static str>,
}

const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "default string",
    "system product name",
    "system manufacturer",
    "not applicable",
    "none",
    "o.e.m.",
    "unknown",
    "type1productconfigid",
];

pub fn clean_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() || PLACEHOLDERS.contains(&value.to_lowercase().as_str()) {
        None
    } else {
        Some(value.to_string())
    }
}

/// SMBIOS chassis type codes (DMTF DSP0134, table 17) TuxMaid names.
pub fn chassis_name(code: u32) -> Option<&'static str> {
    Some(match code {
        3 | 4 | 6 | 7 | 13 | 35 | 36 => "Desktop",
        8..=10 | 14 | 31 | 32 => "Laptop",
        30 => "Tablet",
        17 | 23 | 28 | 29 => "Server",
        _ => return None,
    })
}

pub fn read_in(root: &Path) -> MachineIdentity {
    let read = |name: &str| {
        std::fs::read_to_string(root.join(name))
            .ok()
            .and_then(|raw| clean_value(&raw))
    };
    MachineIdentity {
        system_vendor: read("sys_vendor"),
        product_name: read("product_name"),
        product_version: read("product_version"),
        board_vendor: read("board_vendor"),
        board_name: read("board_name"),
        bios_vendor: read("bios_vendor"),
        bios_version: read("bios_version"),
        bios_date: read("bios_date"),
        chassis: read("chassis_type")
            .and_then(|v| v.parse().ok())
            .and_then(chassis_name),
    }
}

pub fn read() -> MachineIdentity {
    read_in(Path::new("/sys/class/dmi/id"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_placeholders_are_unknown() {
        assert_eq!(clean_value("To Be Filled By O.E.M.\n"), None);
        assert_eq!(clean_value("Default string"), None);
        assert_eq!(
            clean_value("  ASUSTeK COMPUTER INC.\n").as_deref(),
            Some("ASUSTeK COMPUTER INC.")
        );
    }

    #[test]
    fn chassis_codes_map_to_words() {
        assert_eq!(chassis_name(10), Some("Laptop"));
        assert_eq!(chassis_name(3), Some("Desktop"));
        assert_eq!(chassis_name(2), None);
    }

    #[test]
    fn identity_reads_world_readable_attributes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sys_vendor"), "LENOVO\n").unwrap();
        std::fs::write(dir.path().join("chassis_type"), "10\n").unwrap();
        std::fs::write(dir.path().join("bios_version"), "N3HET77W (1.56 )\n").unwrap();
        let identity = read_in(dir.path());
        assert_eq!(identity.system_vendor.as_deref(), Some("LENOVO"));
        assert_eq!(identity.chassis, Some("Laptop"));
        assert_eq!(identity.bios_version.as_deref(), Some("N3HET77W (1.56 )"));
        assert_eq!(identity.product_name, None);
    }
}
