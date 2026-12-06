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

#[test]
#[ignore = "reads the host's package database; run with --ignored"]
fn the_c_library_has_dependents_and_the_shell_has_dependencies() {
    use tuxmaid_linux::package_details::details;
    for manager in tuxmaid_linux::packages::detect() {
        let installed = tuxmaid_linux::packages::installed(manager).expect("installed");
        let present = |name: &str| installed.iter().any(|p| p.name == name);
        let libc = ["glibc", "libc6"]
            .into_iter()
            .find(|n| present(n))
            .expect("a C library package");
        let libc_details = details(manager, libc).unwrap_or_else(|e| panic!("{libc}: {e}"));
        assert!(
            libc_details.required_by.len() > 3,
            "{}: {libc} required by only {:?}",
            manager.name(),
            libc_details.required_by
        );
        let bash = details(manager, "bash").unwrap_or_else(|e| panic!("bash: {e}"));
        assert!(
            bash.depends
                .iter()
                .any(|d| d == libc || d.starts_with("lib")),
            "{}: bash depends on {:?}",
            manager.name(),
            bash.depends
        );
        assert!(!bash.fields.is_empty(), "{}: no fields", manager.name());
        assert!(details(manager, "-x").is_err(), "an option is never a name");
        println!(
            "{}: {libc} required by {} packages; bash depends on {:?}",
            manager.name(),
            libc_details.required_by.len(),
            bash.depends
        );
    }
}

#[test]
#[ignore = "reads the host's package metadata; run with --ignored"]
fn updates_are_listed_from_metadata_already_on_disk() {
    for manager in tuxmaid_linux::packages::detect() {
        match tuxmaid_linux::package_details::available_updates(manager) {
            Ok(listing) => {
                assert!(listing
                    .updates
                    .iter()
                    .all(|u| !u.name.is_empty() && !u.available.is_empty()));
                println!(
                    "{}: {} lists {} updates; metadata from {:?}; notes {:?}",
                    manager.name(),
                    listing.tool,
                    listing.updates.len(),
                    listing.metadata_modified,
                    listing.notes
                );
            }
            // Every machine this runs on (workstation, test-distros containers) has metadata on
            // disk, so an error is a failure, not a skip.
            Err(error) => panic!("{}: updates unavailable: {error}", manager.name()),
        }
    }
}

#[test]
#[ignore = "reads the host's Flatpak and Snap installations; run with --ignored"]
fn flatpak_and_snap_inventories_read_when_installed() {
    use tuxmaid_linux::command::find_program;
    use tuxmaid_linux::package_details::{flatpak_list, snap_list};
    if find_program("flatpak").is_some() {
        let refs = flatpak_list().expect("flatpak list");
        assert!(refs.iter().all(|r| !r.application.is_empty()));
        println!(
            "flatpak: {} apps, {} runtimes, {} with a size",
            refs.iter().filter(|r| !r.runtime).count(),
            refs.iter().filter(|r| r.runtime).count(),
            refs.iter().filter(|r| r.bytes.is_some()).count()
        );
    } else {
        println!("SKIPPED flatpak: not installed here");
    }
    if find_program("snap").is_some() {
        match snap_list() {
            Ok(snaps) => println!("snap: {} snaps", snaps.len()),
            // snap without a running snapd (containers) reports an error, shown as such.
            Err(error) => println!("snap: unavailable: {error}"),
        }
    } else {
        println!("SKIPPED snap: not installed here");
    }
}
