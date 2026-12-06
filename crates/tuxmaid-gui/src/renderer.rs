//! Renderer setup shared by the application binary and the developer capture example.

/// The renderer setup: the low-power adapter unless the user overrides it with
/// `WGPU_POWER_PREF`. On a hybrid laptop the default high-performance preference would select (and
/// keep awake) the discrete GPU for a window that never needs it.
pub fn wgpu_options() -> egui_wgpu::WgpuConfiguration {
    let mut options = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(ref mut create) = options.wgpu_setup {
        create.power_preference =
            wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
    }
    options
}

/// Keep TuxMaid's own renderer off a sleeping discrete NVIDIA GPU.
///
/// On a hybrid laptop whose panel runs on another GPU, merely enumerating Vulkan adapters or
/// creating an EGL display loads the NVIDIA driver, which opens `/dev/nvidia0` and keeps the
/// discrete GPU awake for as long as the window is open. When the host is such a hybrid system,
/// the NVIDIA Vulkan driver and EGL vendor are hidden from this process only. A user who wants the
/// discrete GPU can set `TUXMAID_RENDER_ON_DGPU=1`, and any value the user already set for these
/// variables is left untouched. This runs before any thread exists.
pub fn confine_renderer_to_primary_gpu() {
    if std::env::var_os("TUXMAID_RENDER_ON_DGPU").is_some() {
        return;
    }
    let devices = tuxmaid_linux::gpu::enumerate();
    if !tuxmaid_linux::gpu::is_hybrid_with_offload_nvidia(&devices) {
        return;
    }
    if std::env::var_os("VK_LOADER_DRIVERS_DISABLE").is_none() {
        std::env::set_var("VK_LOADER_DRIVERS_DISABLE", "*nvidia*");
    }
    if std::env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_none() {
        let mesa_vendors: Vec<String> =
            ["/usr/share/glvnd/egl_vendor.d", "/etc/glvnd/egl_vendor.d"]
                .iter()
                .filter_map(|dir| std::fs::read_dir(dir).ok())
                .flat_map(|entries| entries.flatten())
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name.to_string_lossy().contains("mesa"))
                })
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
        if !mesa_vendors.is_empty() {
            std::env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", mesa_vendors.join(":"));
        }
    }
}
