//! Linux platform providers for TuxMaid.
//!
//! This crate reads the host — procfs, sysfs, systemd, package managers — and returns typed data.
//! It owns no policy: what may be changed, and how it is reviewed and authorized, lives in
//! `tuxmaid-core`. The only mutating entry points here are low-level primitives (such as the
//! pidfd signal) that core wraps in its review and revalidation flow.

pub mod autostart;
pub mod btrfs;
pub mod command;
pub mod cpu;
pub mod dmi;
pub mod gpu;
pub mod host;
pub mod managed_storage;
pub mod monitor;
pub mod package_details;
pub mod packages;
pub mod power;
pub mod process;
pub mod procfs;
pub mod repos;
pub mod sensors;
pub mod storage;
pub mod systemd;
pub mod timefmt;
pub mod udisks;
pub mod xdg;
