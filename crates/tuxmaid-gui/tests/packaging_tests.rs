//! Packaging invariants: one desktop product, consistent identity, no publishing from CI.

use std::fs;
use std::path::PathBuf;

const APP_ID: &str = "io.devopen.tuxmaid";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    fs::read_to_string(root().join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"))
}

fn workspace_version() -> String {
    read("Cargo.toml")
        .lines()
        .find_map(|line| {
            let line = line.trim();
            line.strip_prefix("version = \"")
                .and_then(|value| value.strip_suffix('"'))
        })
        .expect("workspace version")
        .to_string()
}

#[test]
fn cargo_lock_matches_workspace_version() {
    let version = workspace_version();
    let lock = read("Cargo.lock");
    for package in ["tuxmaid-gui", "tuxmaid-core", "tuxmaid-linux"] {
        let section = lock
            .split("[[package]]")
            .find(|section| section.contains(&format!("name = \"{package}\"")))
            .unwrap_or_else(|| panic!("{package} in lockfile"));
        assert!(
            section.contains(&format!("version = \"{version}\"")),
            "Cargo.lock version of {package} must match Cargo.toml"
        );
    }
}

#[test]
fn the_build_ships_only_the_desktop_application() {
    let script = read("scripts/build-linux.sh");
    assert!(script.contains("cargo build --release --locked -p tuxmaid-gui"));
    for forbidden in ["crates/tuxmaid-cli", "crates/tuxmaid-tui", "src/tuxmaid"] {
        assert!(
            !root().join(forbidden).exists(),
            "{forbidden} must not exist"
        );
    }
}

#[test]
fn desktop_entry_metainfo_and_window_share_one_application_id() {
    let desktop = read("packaging/linux/io.devopen.tuxmaid.desktop");
    assert!(desktop.contains("Exec=tuxmaid\n"));
    assert!(desktop.contains(&format!("Icon={APP_ID}\n")));
    assert!(desktop.contains(&format!("StartupWMClass={APP_ID}\n")));
    let metainfo = read("packaging/linux/io.devopen.tuxmaid.metainfo.xml");
    assert!(metainfo.contains(&format!("<id>{APP_ID}</id>")));
    assert!(metainfo.contains(&format!("{APP_ID}.desktop")));
    // AppStream orders "0.2.0-beta.1" after "0.2.0"; with a tilde ("0.2.0~beta.1") the
    // prerelease sorts first, as in Debian and RPM, so the stable release reads as an upgrade.
    let appstream_version = workspace_version().replacen('-', "~", 1);
    assert!(metainfo.contains(&format!("<release version=\"{appstream_version}\"")));
    // The window's viewport is built in one place, used by `main`.
    let main = read("crates/tuxmaid-gui/src/main.rs");
    assert!(main.contains("viewport: tuxmaid_gui::layout::viewport_builder()"));
    let layout = read("crates/tuxmaid-gui/src/layout.rs");
    assert!(layout.contains(&format!(".with_app_id(\"{APP_ID}\")")));
}

#[test]
fn every_package_format_names_one_maintainer() {
    const MAINTAINER: &str = "DevOpen.io <contact@devopen.io>";
    assert!(read("Cargo.toml").contains(&format!("authors = [\"{MAINTAINER}\"]")));
    assert!(read("packaging/deb/control").contains(&format!("\nMaintainer: {MAINTAINER}\n")));
    assert!(
        read("packaging/deb/copyright").contains(&format!("\nUpstream-Contact: {MAINTAINER}\n"))
    );
    // makepkg writes the package's packager from PACKAGER, not from the PKGBUILD comment.
    assert!(read("scripts/build-packages.sh").contains(&format!("PACKAGER=\"{MAINTAINER}\"")));
    assert!(read("packaging/arch/PKGBUILD").starts_with(&format!("# Maintainer: {MAINTAINER}\n")));
    assert!(read("packaging/linux/io.devopen.tuxmaid.metainfo.xml")
        .contains("<update_contact>contact@devopen.io</update_contact>"));
    let changelog = read("packaging/deb/changelog");
    let signoffs: Vec<&str> = changelog
        .lines()
        .filter(|l| l.starts_with(" -- "))
        .collect();
    assert!(!signoffs.is_empty());
    for line in signoffs {
        assert!(line.starts_with(&format!(" -- {MAINTAINER}  ")), "{line}");
    }
    let spec = read("packaging/rpm/tuxmaid.spec");
    let entries: Vec<&str> = spec
        .split("%changelog")
        .nth(1)
        .expect("RPM changelog")
        .lines()
        .filter(|l| l.starts_with("* "))
        .collect();
    assert!(!entries.is_empty());
    for line in entries {
        assert!(line.contains(&format!(" {MAINTAINER} - ")), "{line}");
    }
    for file in [
        "packaging/deb/control",
        "packaging/deb/changelog",
        "packaging/README.md",
    ] {
        assert!(
            !read(file).contains(".invalid"),
            "{file} names a placeholder address"
        );
    }
}

#[test]
fn ci_never_publishes_releases_or_tags() {
    let workflow = read(".github/workflows/ci.yml");
    for forbidden in [
        "softprops/action-gh-release",
        "gh release",
        "git tag",
        "git push",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "CI must not publish: {forbidden}"
        );
    }
}

#[test]
fn per_user_install_refuses_root_and_uninstall_keeps_the_trash() {
    let install = read("install.sh");
    assert!(install.contains("id -u"));
    assert!(install.contains("$HOME/.local"));
    let uninstall = read("uninstall.sh");
    for line in uninstall.lines().map(str::trim) {
        if line.starts_with("rm ") || line.starts_with("rm -") {
            assert!(
                !line.contains("Trash"),
                "uninstall must never remove the Trash: {line}"
            );
        }
    }
    assert!(uninstall.contains("--purge-data"));
}
