//! The test infrastructure must never reach the developer's machine: no privileged containers,
//! no shared /dev, /sys or cgroup tree, no host namespaces, no loop-device or mount operations run
//! on the host, and no broad cleanup of shared resources. Storage and system tests run in
//! disposable virtual machines (scripts/vm/run-test-vm.sh). See AGENTS.md, "Host protection".
//!
//! Every script, CI file, Makefile and packaging script is tokenized (comments are stripped only
//! where a word starts with `#`, so `${var#x}` never hides the rest of a line) and checked for
//! the forbidden constructs in any spelling (`--network host` and `--network=host`, `-v`,
//! `--volume` and `--mount` sources, absolute program paths).

use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "__pycache__") {
                files_below(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

fn scanned_files() -> Vec<PathBuf> {
    let root = repository();
    let mut files = Vec::new();
    for dir in ["scripts", ".github", "packaging"] {
        files_below(&root.join(dir), &mut files);
    }
    for top in ["install.sh", "uninstall.sh", "Makefile"] {
        files.push(root.join(top));
    }
    files.retain(|p| {
        let name = p.file_name().unwrap().to_string_lossy();
        !name.ends_with(".png") && !name.ends_with(".svg") && !name.ends_with(".xml")
    });
    files.sort();
    files
}

/// Scripts whose every line runs inside a disposable guest, never on the host.
fn guest_only(path: &Path) -> bool {
    let name = path.file_name().unwrap().to_string_lossy();
    name.starts_with("inner-") || name == "vm-check.sh" || name == "vm-prepare.sh"
}

fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Every forbidden construct on one line of shell (already split into words).
fn violations(words: &[&str], line: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    let namespaces = [
        "--pid",
        "--net",
        "--network",
        "--ipc",
        "--uts",
        "--userns",
        "--cgroupns",
    ];
    let sensitive_source = |value: &str| {
        let value = value.trim_matches(|c| c == '"' || c == '\'');
        let source = value
            .split(',')
            .find_map(|part| {
                part.strip_prefix("src=")
                    .or_else(|| part.strip_prefix("source="))
            })
            .unwrap_or(value);
        source.starts_with("/dev") || source.starts_with("/sys") || source.starts_with("/run/udev")
    };
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        let program = base(word);
        if program == "losetup" {
            found.push("losetup: loop devices are handled only by a guest kernel");
        }
        if program == "pkill" || program == "killall" {
            found.push("pkill/killall: only processes a script started may be stopped, by PID");
        }
        if *word == "--privileged" {
            found.push("--privileged: privileged containers are not isolation");
        }
        for prefix in ["--cap-add", "--security-opt", "--device"] {
            if word.starts_with(prefix) {
                found.push("container capabilities, security options or host devices");
            }
        }
        for ns in namespaces {
            if *word == format!("{ns}=host") || (*word == ns && next == "host") {
                found.push("a host namespace is never shared with a container");
            }
        }
        if (*word == "-v" || *word == "--volume" || *word == "--mount") && sensitive_source(next)
            || ["--volume=", "--mount="]
                .iter()
                .any(|p| word.strip_prefix(p).is_some_and(sensitive_source))
        {
            found.push("the host's /dev, /sys or udev is never mounted into a container");
        }
        if *word == "prune" && line.contains("docker") {
            found.push("broad cleanup of shared Docker resources");
        }
        if *word == "rm"
            && i > 0
            && words[i - 1] == "docker"
            && words[i + 1..].iter().any(|w| w.starts_with("$("))
        {
            found.push("docker rm of containers the script did not name");
        }
    }
    if line.contains("drop_caches") {
        found.push("drop_caches: the host's page cache is not a test's to drop");
    }
    found
}

#[test]
fn no_script_can_reach_host_devices_mounts_or_shared_resources() {
    let mut problems = Vec::new();
    for file in scanned_files() {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let mut heredoc_end: Option<String> = None;
        for (number, line) in text.lines().enumerate() {
            let in_heredoc = heredoc_end.is_some();
            if let Some(end) = &heredoc_end {
                if line.trim() == end {
                    heredoc_end = None;
                }
            }
            let words: Vec<&str> = line
                .split_whitespace()
                .take_while(|w| !w.starts_with('#'))
                .collect();
            let code = words.join(" ");
            for why in violations(&words, &code) {
                problems.push(format!("{}:{}: {why}", file.display(), number + 1));
            }
            // mount/umount are allowed only where the line runs in a guest: guest-only scripts and
            // heredoc bodies (cloud-init configuration handed to a VM).
            if !guest_only(&file)
                && !in_heredoc
                && words.iter().any(|w| matches!(base(w), "mount" | "umount"))
            {
                problems.push(format!(
                    "{}:{}: mount/umount outside a disposable guest",
                    file.display(),
                    number + 1
                ));
            }
            if heredoc_end.is_none() && !in_heredoc {
                if let Some(at) = code.find("<<") {
                    let marker = code[at + 2..]
                        .trim_start_matches('-')
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c| c == '\'' || c == '"');
                    if !marker.is_empty()
                        && marker
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        heredoc_end = Some(marker.to_string());
                    }
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "host-reaching constructs:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_check_catches_every_spelling_the_review_found() {
    let caught = |line: &str| {
        let words: Vec<&str> = line
            .split_whitespace()
            .take_while(|w| !w.starts_with('#'))
            .collect();
        !violations(&words, &words.join(" ")).is_empty()
    };
    for bad in [
        "docker run --network host img",
        "docker run --pid host img",
        "docker run --ipc=host img",
        "docker run --cap-add=ALL img",
        "docker run --security-opt seccomp=unconfined img",
        "docker run --mount type=bind,src=/dev,dst=/dev img",
        "docker run --volume=/dev/loop0:/dev/loop0 img",
        "docker run -v /sys/fs/cgroup:/sys/fs/cgroup img",
        "docker image prune -f",
        "docker rm -f $(docker ps -aq)",
        "pkill -f qemu",
        "/usr/bin/killall qemu",
        "/usr/sbin/losetup -D",
        "x=\"${v#a}\"; docker run --privileged img",
        "echo 3 > /proc/sys/vm/drop_caches",
    ] {
        assert!(caught(bad), "not caught: {bad}");
    }
    for fine in [
        "docker run --rm --init --name tuxmaid-build-$$ -v \"$work:/work\" img",
        "rm -rf \"$stage\" # never losetup here",
    ] {
        assert!(!caught(fine), "false alarm: {fine}");
    }
}

#[test]
fn the_scan_sees_the_files_it_is_meant_to_guard() {
    let names: Vec<String> = scanned_files()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    for expected in [
        "test-filesystems.sh",
        "test-snapshots.sh",
        "test-system-services.sh",
        "run-test-vm.sh",
        "ci.yml",
        "PKGBUILD",
        "tuxmaid.spec",
        "install.sh",
        "Makefile",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} not scanned"
        );
    }
}
