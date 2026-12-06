use eframe::egui;
use tuxmaid_gui::TuxMaidGuiApp;

fn main() -> eframe::Result<()> {
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("tuxmaid: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();

    let native_options = eframe::NativeOptions {
        viewport: {
            let viewport = egui::ViewportBuilder::default()
                .with_inner_size([1180.0, 790.0])
                .with_min_inner_size([960.0, 640.0])
                // Wayland app id / X11 WM_CLASS; matches the desktop entry and AppStream id.
                .with_app_id("io.devopen.tuxmaid")
                .with_title("TuxMaid")
                .with_active(true)
                .with_resizable(true);
            match tuxmaid_gui::branding::viewport_icon() {
                Some(icon) => viewport.with_icon(icon),
                None => viewport,
            }
        },
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: tuxmaid_gui::renderer::wgpu_options(),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "TuxMaid",
        native_options,
        Box::new(|cc| {
            tuxmaid_gui::fonts::install_system_fonts(&cc.egui_ctx);
            Ok(Box::new(TuxMaidGuiApp::new()))
        }),
    )
}
