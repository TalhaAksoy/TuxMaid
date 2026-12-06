//! Application icons for process rows, resolved the freedesktop way.
//!
//! A process is grouped under the desktop application id systemd assigned to its unit
//! (`app-<id>-….scope`). The icon is found from that id: the `<id>.desktop` entry in the XDG data
//! directories names an `Icon=`, which is looked up as a PNG in the `hicolor` theme or in
//! `pixmaps`. SVG-only icons are not rasterized; such rows keep the shared glyph. Reads happen on a
//! worker thread; the render thread only uploads decoded pixels once.

use crate::icons::{paint_icon, Icon};
use eframe::egui::{
    self, Color32, Pos2, Rect, Response, Sense, TextureHandle, TextureOptions, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const ICON_TEXTURE_EDGE: u32 = 64;
pub const LIST_ICON_SIZE: f32 = 34.0;
pub const DETAIL_ICON_SIZE: f32 = 32.0;
const MAX_SOURCE_PIXELS: u64 = 1024 * 1024;
const MAX_ICON_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DESKTOP_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleIconPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl BundleIconPixels {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        (expected > 0 && rgba.len() == expected).then_some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Whether a desktop application id is safe to use as a file-name stem.
fn valid_app_id(app_id: &str) -> bool {
    !app_id.is_empty()
        && app_id.len() <= 255
        && !app_id.starts_with('.')
        && app_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// The `Icon=` value of the `[Desktop Entry]` group.
pub fn desktop_entry_icon(contents: &str) -> Option<String> {
    let mut in_entry = false;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(value) = line.strip_prefix("Icon=") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = tuxmaid_linux::xdg::data_home() {
        dirs.push(home);
    }
    dirs.extend(tuxmaid_linux::xdg::data_dirs());
    dirs
}

fn read_small(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    std::fs::read(path).ok()
}

fn find_icon_file(icon: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let as_path = Path::new(icon);
    if as_path.is_absolute() {
        return (icon.ends_with(".png") && as_path.is_file()).then(|| as_path.to_path_buf());
    }
    if icon.contains('/') || icon.starts_with('.') {
        return None;
    }
    for size in ["64x64", "48x48", "128x128", "96x96", "256x256", "32x32"] {
        for dir in dirs {
            let candidate = dir
                .join("icons/hicolor")
                .join(size)
                .join("apps")
                .join(format!("{icon}.png"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for dir in dirs {
        let candidate = dir.join("pixmaps").join(format!("{icon}.png"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Read and decode the icon of a desktop application id. Returns `None` when there is no desktop
/// entry, no PNG icon, or the file is too large or not a PNG.
pub fn read_bundle_icon(app_id: &str) -> Option<BundleIconPixels> {
    if !valid_app_id(app_id) {
        return None;
    }
    let dirs = data_dirs();
    let desktop = dirs
        .iter()
        .map(|dir| dir.join("applications").join(format!("{app_id}.desktop")))
        .find(|path| path.is_file())?;
    let contents = String::from_utf8(read_small(&desktop, MAX_DESKTOP_FILE_BYTES)?).ok()?;
    let icon = desktop_entry_icon(&contents)?;
    let file = find_icon_file(&icon, &dirs)?;
    decode_icon_bytes(&read_small(&file, MAX_ICON_FILE_BYTES)?)
}

fn decode_icon_bytes(bytes: &[u8]) -> Option<BundleIconPixels> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let (width, height) = (u64::from(decoded.width()), u64::from(decoded.height()));
    if width == 0 || height == 0 || width * height > MAX_SOURCE_PIXELS {
        return None;
    }
    let rgba = decoded.to_rgba8();
    BundleIconPixels::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// One icon slot: waiting for the worker, holding its pixels, uploaded, or unreadable.
enum IconEntry {
    AwaitingPixels,
    Pixels(BundleIconPixels),
    Ready(TextureHandle),
    Unreadable,
}

/// Id-keyed presentation cache for application icons.
#[derive(Default)]
pub struct AppIconCache {
    entries: HashMap<String, IconEntry>,
}

impl AppIconCache {
    /// Align the cache with the current inventory: icons that disappeared are dropped, which frees
    /// their textures, and ids seen for the first time wait for the worker read.
    pub fn sync_inventory<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        let wanted: HashSet<&str> = ids.into_iter().collect();
        self.entries.retain(|id, _| wanted.contains(id.as_str()));
        for id in wanted {
            self.entries
                .entry(id.to_owned())
                .or_insert(IconEntry::AwaitingPixels);
        }
    }

    /// Record the worker's read for one id. `None` marks the icon as unreadable.
    pub fn store(&mut self, id: &str, pixels: Option<BundleIconPixels>) {
        let entry = match pixels {
            Some(pixels) => IconEntry::Pixels(pixels),
            None => IconEntry::Unreadable,
        };
        self.entries.insert(id.to_owned(), entry);
    }

    /// Whether the id has an icon slot at all, including one still waiting for pixels.
    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Whether an uploaded texture is available for the id.
    pub fn is_ready(&self, id: &str) -> bool {
        matches!(self.entries.get(id), Some(IconEntry::Ready(_)))
    }

    /// Cached texture id, uploading the worker's pixels on the calling thread once.
    pub fn texture_id(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureId> {
        self.texture(ctx, id).map(|handle| handle.id())
    }

    fn texture(&mut self, ctx: &egui::Context, id: &str) -> Option<&TextureHandle> {
        let entry = self.entries.get_mut(id)?;
        if let IconEntry::Pixels(pixels) = entry {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width as usize, pixels.height as usize],
                &pixels.rgba,
            );
            let handle = ctx.load_texture(format!("app_icon::{id}"), image, TextureOptions::LINEAR);
            *entry = IconEntry::Ready(handle);
        }
        match entry {
            IconEntry::Ready(handle) => Some(handle),
            _ => None,
        }
    }
}

/// Draw one application icon inside a square footprint, falling back to the shared application
/// glyph when the icon is missing or unreadable.
pub fn app_icon(
    ui: &mut egui::Ui,
    cache: &mut AppIconCache,
    id: &str,
    size: f32,
    fallback_color: Color32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    match cache.texture(ui.ctx(), id) {
        Some(handle) => {
            let texture_size = handle.resolution_vec2();
            let scale = (rect.width() / texture_size.x).min(rect.height() / texture_size.y);
            let display = Rect::from_center_size(rect.center(), texture_size * scale);
            ui.painter().image(
                handle.id(),
                display,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => paint_icon(ui.painter(), rect, Icon::Uninstall, fallback_color),
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_key_is_read_only_from_the_desktop_entry_group() {
        let text = "[Desktop Action new]\nIcon=wrong\n[Desktop Entry]\nName=Konsole\nIcon=utilities-terminal\n";
        assert_eq!(
            desktop_entry_icon(text).as_deref(),
            Some("utilities-terminal")
        );
        assert_eq!(desktop_entry_icon("[Desktop Entry]\nName=x\n"), None);
    }

    #[test]
    fn app_ids_that_could_escape_the_applications_directory_are_refused() {
        assert!(valid_app_id("org.kde.konsole"));
        assert!(!valid_app_id("../../etc/passwd"));
        assert!(!valid_app_id("a/b"));
        assert!(!valid_app_id(".hidden"));
        assert!(!valid_app_id(""));
        assert_eq!(read_bundle_icon("../x"), None);
    }

    #[test]
    fn icon_names_with_paths_are_not_searched() {
        assert_eq!(
            find_icon_file("../secret", &[PathBuf::from("/usr/share")]),
            None
        );
        assert_eq!(find_icon_file("/etc/passwd", &[]), None);
    }
}
