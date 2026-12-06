//! System typography shared by the desktop app and the developer capture harness.
//!
//! TuxMaid uses the desktop's configured sans-serif and monospace faces, resolved through
//! fontconfig (`fc-match`), so it reads like the rest of the session (Noto Sans on Plasma, Adwaita
//! Sans or Cantarell on GNOME). A short list of common font files is the fallback when `fc-match`
//! is unavailable. egui's bundled fonts always stay in the chain, so a missing glyph still renders.

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;

const PROPORTIONAL_FALLBACKS: &[&str] = &[
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/inter/InterVariable.ttf",
    "/usr/share/fonts/cantarell/Cantarell-VF.otf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];

const MONOSPACE_FALLBACKS: &[&str] = &[
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
];

/// The font file fontconfig picks for a pattern such as `sans-serif`.
fn fc_match(pattern: &str) -> Option<PathBuf> {
    let spec = tuxmaid_linux::command::CommandSpec::system("fc-match")?
        .args(["--format=%{file}", pattern])
        .timeout(Duration::from_secs(3))
        .output_limit(4096);
    let output = tuxmaid_linux::command::run(&spec).ok()?;
    if !output.success() {
        return None;
    }
    let path = PathBuf::from(output.stdout.trim());
    path.is_absolute().then_some(path)
}

fn readable_font(path: &Path) -> Option<Vec<u8>> {
    let lower = path.to_string_lossy().to_lowercase();
    if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FONT_BYTES {
        return None;
    }
    std::fs::read(path).ok()
}

fn resolve(pattern: &str, fallbacks: &[&str]) -> Option<(String, Vec<u8>)> {
    let candidates = fc_match(pattern)
        .into_iter()
        .chain(fallbacks.iter().map(PathBuf::from));
    for candidate in candidates {
        if let Some(bytes) = readable_font(&candidate) {
            return Some((candidate.to_string_lossy().into_owned(), bytes));
        }
    }
    None
}

/// Install the desktop's sans-serif and monospace faces in front of egui's bundled fonts.
pub fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Some((name, bytes)) = resolve("sans-serif", PROPORTIONAL_FALLBACKS) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    if let Some((name, bytes)) = resolve("monospace", MONOSPACE_FALLBACKS) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_font_files_are_read() {
        assert_eq!(readable_font(Path::new("/etc/passwd")), None);
        assert_eq!(readable_font(Path::new("/nonexistent/x.ttf")), None);
    }
}
