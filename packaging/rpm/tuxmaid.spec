# Built by `scripts/build-packages.sh rpm` in a disposable Fedora container from a `git archive`
# tarball of one commit. No release has been published, so Source0 is that local tarball.
Name:           tuxmaid
# Upstream (Cargo) version 0.2.0-beta.1. The tilde sorts it before 0.2.0 (and after
# 0.1.0~beta.2), so it upgrades the previous beta and the stable release upgrades it.
%global upstream_version 0.2.0-beta.1
Version:        0.2.0~beta.1
Release:        1%{?dist}
Summary:        Native Linux system manager: reviewed cleanup, monitoring and administration
License:        MIT
URL:            https://github.com/TalhaAksoy/TuxMaid
Source0:        %{name}-%{upstream_version}.tar.gz
ExclusiveArch:  x86_64

BuildRequires:  cargo >= 1.95
BuildRequires:  rust >= 1.95
BuildRequires:  gcc
# Loaded at run time by winit and wgpu (Wayland or X11, Vulkan or EGL); the binary itself links
# only glibc and libgcc.
# These are dlopen()ed, so rpm cannot see them; they are required by soname.
Requires:       hicolor-icon-theme
Requires:       polkit
# pkexec starts the helper. Fedora ships it in polkit; openSUSE in a separate package, which a
# dependency on polkit alone does not bring in (found in the openSUSE VM).
Requires:       /usr/bin/pkexec
Requires:       libwayland-client.so.0()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libwayland-egl.so.1()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libXrandr.so.2()(64bit)
Requires:       libvulkan.so.1()(64bit)
Requires:       libEGL.so.1()(64bit)
Recommends:     udisks2
Recommends:     fontconfig
Suggests:       xdg-utils

%description
TuxMaid manages a Linux desktop without surprises: every cleanup, Trash
move, restore, process signal and service change is shown as an exact
review first and runs only after the user authorizes it. It also monitors
CPU, memory, GPUs, disks, sensors and batteries, lists systemd services,
autostart entries and installed packages, and never runs as root.

%prep
%autosetup -n %{name}-%{upstream_version}

%build
cargo build --release --locked -p tuxmaid-gui -p tuxmaid-helper

%check
cargo test --locked --workspace

%install
install -Dm755 target/release/tuxmaid %{buildroot}%{_bindir}/tuxmaid
install -Dm755 target/release/tuxmaid-helper %{buildroot}%{_prefix}/lib/tuxmaid/tuxmaid-helper
install -Dm644 packaging/linux/io.devopen.tuxmaid.policy \
    %{buildroot}%{_datadir}/polkit-1/actions/io.devopen.tuxmaid.policy
install -Dm644 packaging/linux/io.devopen.tuxmaid.desktop \
    %{buildroot}%{_datadir}/applications/io.devopen.tuxmaid.desktop
install -Dm644 packaging/linux/io.devopen.tuxmaid.metainfo.xml \
    %{buildroot}%{_metainfodir}/io.devopen.tuxmaid.metainfo.xml
install -Dm644 packaging/icons/io.devopen.tuxmaid.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg
for size in 32 48 64 128 256 512; do
    install -Dm644 packaging/icons/io.devopen.tuxmaid-$size.png \
        %{buildroot}%{_datadir}/icons/hicolor/${size}x${size}/apps/io.devopen.tuxmaid.png
done

%files
%license LICENSE
%doc THIRD_PARTY_NOTICES.md README.md
%{_bindir}/tuxmaid
%dir %{_prefix}/lib/tuxmaid
%{_prefix}/lib/tuxmaid/tuxmaid-helper
%{_datadir}/polkit-1/actions/io.devopen.tuxmaid.policy
%{_datadir}/applications/io.devopen.tuxmaid.desktop
%{_metainfodir}/io.devopen.tuxmaid.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.devopen.tuxmaid.*

%changelog
* Thu Dec 10 2026 DevOpen.io <contact@devopen.io> - 0.2.0~beta.1-1
- Native parallel scanning engine (adaptive, sequential fallback); safer duplicate hashing;
  not a published release.

* Tue Dec 08 2026 DevOpen.io <contact@devopen.io> - 0.1.0~beta.2-1
- Second beta candidate: fixes from the first acceptance pass; not a published release.

* Mon Dec 07 2026 DevOpen.io <contact@devopen.io> - 0.1.0~beta.1-1
- First beta candidate; not a published release.

* Sun Dec 06 2026 DevOpen.io <contact@devopen.io> - 0.1.0-1
- Developer preview; not a published release.
