//! The test infrastructure must never reach the developer's machine: no privileged containers,
//! no shared /dev or cgroup tree, no loop-device or mount operations run on the host, and no
//! broad cleanup of shared resources. Storage and system tests run in disposable virtual
//! machines (scripts/vm/run-test-vm.sh). See AGENTS.md, "Host protection".
//!
//! This scans every script in the repository and fails on a forbidden construct, so a change
//! that reintroduces one is caught before it ever runs.

use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scripts() -> Vec<PathBuf> {
    let root = repository();
    let mut files = Vec::new();
    let mut pending = vec![root.join("scripts"), root.join(".github")];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    for top in ["install.sh", "uninstall.sh"] {
        files.push(root.join(top));
    }
    files.sort();
    files
}

/// Files whose mount commands only ever run inside a disposable guest.
fn runs_only_in_a_guest(path: &Path) -> bool {
    let name = path.file_name().unwrap().to_string_lossy();
    name.starts_with("inner-") || name == "run-test-vm.sh" || name == "test-vm-desktop.sh"
}

#[test]
fn no_script_can_reach_host_devices_mounts_or_shared_resources() {
    let forbidden = [
        (
            "losetup",
            "loop devices are handled only by a guest kernel (mount -o loop in a VM)",
        ),
        (
            "--privileged",
            "privileged containers are not isolation; use scripts/vm/run-test-vm.sh",
        ),
        ("/dev:/dev", "the host's /dev is never shared with a test"),
        ("-v /dev", "the host's /dev is never shared with a test"),
        ("--device", "host devices are never passed to a container"),
        (
            "/sys/fs/cgroup",
            "the host's cgroup tree is never shared with a test",
        ),
        (
            "cgroupns=host",
            "the host's cgroup namespace is never shared",
        ),
        ("--pid=host", "the host's process namespace is never shared"),
        ("--net=host", "the host's network namespace is never shared"),
        (
            "--network=host",
            "the host's network namespace is never shared",
        ),
        ("--ipc=host", "the host's IPC namespace is never shared"),
        ("system prune", "broad cleanup of shared Docker resources"),
        ("volume prune", "broad cleanup of shared Docker resources"),
        (
            "container prune",
            "broad cleanup of shared Docker resources",
        ),
        (
            "xargs -r docker rm",
            "only containers a script started may be removed, by name",
        ),
        (
            "drop_caches",
            "the host's page cache is not the test's to drop",
        ),
    ];
    let mut violations = Vec::new();
    for file in scripts() {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let code = line.split('#').next().unwrap_or("");
            for (pattern, why) in forbidden {
                if code.contains(pattern) {
                    violations.push(format!(
                        "{}:{}: {pattern}: {why}",
                        file.display(),
                        number + 1
                    ));
                }
            }
            if !runs_only_in_a_guest(&file) {
                let words: Vec<&str> = code.split_whitespace().collect();
                if words.iter().any(|w| *w == "mount" || *w == "umount") {
                    violations.push(format!(
                        "{}:{}: mount/umount outside a disposable guest",
                        file.display(),
                        number + 1
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "host-reaching constructs:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_scan_sees_the_scripts_it_is_meant_to_guard() {
    let names: Vec<String> = scripts()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    for expected in [
        "test-filesystems.sh",
        "test-snapshots.sh",
        "test-system-services.sh",
        "run-test-vm.sh",
        "ci.yml",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} not scanned"
        );
    }
}
