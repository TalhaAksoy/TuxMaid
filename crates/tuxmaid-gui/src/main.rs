use tuxmaid_gui::TuxMaidGuiApp;

fn main() -> eframe::Result<()> {
    if let Err(error) = tuxmaid_core::cleaner::require_normal_user() {
        eprintln!("tuxmaid: {error}");
        std::process::exit(2);
    }
    tuxmaid_gui::renderer::confine_renderer_to_primary_gpu();

    let native_options = eframe::NativeOptions {
        viewport: tuxmaid_gui::layout::viewport_builder(),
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
