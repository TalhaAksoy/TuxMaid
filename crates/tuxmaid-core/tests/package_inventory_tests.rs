//! The package inventory against the real package manager of the machine (or container) running
//! the tests. Read-only: it lists packages and never changes one. It is `#[ignore]`d because what
//! is installed differs everywhere; `scripts/test-distros.sh` and a workstation run it with
//! `--ignored`, and then a missing manager is a failure, not a skip.

#[test]
#[ignore = "reads the host's package database; run with --ignored"]
fn the_native_package_manager_lists_the_installed_system() {
    let inventories = tuxmaid_core::packages::load_all();
    assert!(
        !inventories.is_empty(),
        "no supported package manager detected"
    );
    for (manager, inventory) in inventories {
        let inventory = inventory.unwrap_or_else(|e| panic!("{}: {e}", manager.name()));
        assert!(
            inventory.rows.len() > 20,
            "{}: only {} packages",
            manager.name(),
            inventory.rows.len()
        );
        assert!(inventory
            .rows
            .iter()
            .all(|row| !row.name.is_empty() && !row.version.is_empty()));
        // Every distribution TuxMaid targets installs a shell and its C library as packages.
        let has = |names: &[&str]| {
            inventory
                .rows
                .iter()
                .any(|row| names.contains(&row.name.as_str()))
        };
        assert!(
            has(&["bash", "dash"]),
            "{}: no shell package",
            manager.name()
        );
        assert!(
            has(&["glibc", "libc6", "musl"]),
            "{}: no C library package",
            manager.name()
        );
        assert!(
            inventory.essential_count() > 0,
            "{}: nothing marked essential",
            manager.name()
        );
        println!(
            "{}: {} packages, {} essential, {} orphans, installed {} bytes, cache {:?} at {:?}",
            manager.name(),
            inventory.rows.len(),
            inventory.essential_count(),
            inventory.orphan_count(),
            inventory.installed_bytes,
            inventory.cache_bytes,
            inventory.cache_dir
        );
    }
}
