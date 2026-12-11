//! Half-block art: the canon PNGs (vista, portrait, token) decoded
//! once at load and painted as `▀` truecolor cells — the top half
//! of a cell is the foreground, the bottom half the background.
//! Terminals without truecolor get a nearest xterm-256 mapping
//! instead of a failure. This is the degraded mirror of the GUI's
//! three art placements; image protocols are out of scope by
//! design (the TUI's home is Neovim's `:terminal`).

use std::collections::HashMap;
use std::path::PathBuf;

use image::RgbaImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

/// Which canon piece a placement asks for.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Piece {
    /// The title vista (canon N2b).
    Vista,
    /// The keeper portrait (canon N1a).
    Portrait,
    /// The delver token.
    Token,
    /// The Oathwarden's sheet, first frame (chamber battle
    /// programme v2.1): the keeper standing in the battle.
    Keeper,
    /// The Second Holder's sheet, first frame (v2.1).
    Holder,
    /// The Tallier's Echo's sheet, first frame (v2.1).
    Echo,
}

impl Piece {
    /// The bundled file's name under `assets/art/`.
    fn file_name(self) -> &'static str {
        match self {
            Piece::Vista => "vista.png",
            Piece::Portrait => "portrait.png",
            Piece::Token => "token.png",
            Piece::Keeper => "oathwarden-sheet.png",
            Piece::Holder => "holder-sheet.png",
            Piece::Echo => "echo-sheet.png",
        }
    }
}

/// The decoded canon set. A piece that fails to load is simply
/// absent — the shell falls back to text, never to a panic.
pub struct Art {
    images: HashMap<Piece, RgbaImage>,
    /// Resized pixel buffers, keyed by (piece, cell width, cell
    /// height): a resize is paid once per terminal size, not once
    /// per frame.
    cache: HashMap<(Piece, u16, u16), RgbaImage>,
    /// Whether the terminal takes 24-bit colour.
    pub truecolor: bool,
}

impl Art {
    /// Load every canon piece found under the art directory.
    /// Missing files and decode failures leave the piece absent.
    pub fn load(dir: &std::path::Path, truecolor: bool) -> Art {
        let mut images = HashMap::new();
        for piece in [
            Piece::Vista,
            Piece::Portrait,
            Piece::Token,
            Piece::Keeper,
            Piece::Holder,
            Piece::Echo,
        ] {
            let path = dir.join(piece.file_name());
            if let Ok(img) = image::open(&path) {
                let mut rgba = img.to_rgba8();
                // The sheets carry frames side by side; a
                // placement paints the first frame only.
                // The cell grids mirror `sprites` (GUI-gated,
                // so the constants are restated here): the
                // character cell 48x64, the monster cell
                // 96x128 (PROGRAMME.md §13).
                let cell = match piece {
                    Piece::Keeper => Some((48, 64)),
                    Piece::Holder | Piece::Echo => Some((96, 128)),
                    _ => None,
                };
                if let Some((w, h)) = cell {
                    rgba = image::imageops::crop_imm(&rgba, 0, 0, w, h).to_image();
                }
                images.insert(piece, rgba);
            }
        }
        Art {
            images,
            cache: HashMap::new(),
            truecolor,
        }
    }

    /// An empty set (no art directory): every placement falls back.
    pub fn none(truecolor: bool) -> Art {
        Art {
            images: HashMap::new(),
            cache: HashMap::new(),
            truecolor,
        }
    }

    /// Whether a piece decoded.
    pub fn has(&self, piece: Piece) -> bool {
        self.images.contains_key(&piece)
    }

    /// Drop the resized buffers (the terminal changed size).
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Paint `piece` into `area` as half-block cells. The image is
    /// resized to the area (one pixel per cell column, two per row)
    /// and composited over `backdrop` where it is transparent.
    pub fn paint(&mut self, buf: &mut Buffer, area: Rect, piece: Piece, backdrop: (u8, u8, u8)) {
        if area.width == 0 || area.height == 0 || !self.has(piece) {
            return;
        }
        let key = (piece, area.width, area.height);
        if !self.cache.contains_key(&key) {
            let source = &self.images[&piece];
            let resized = image::imageops::resize(
                source,
                u32::from(area.width),
                u32::from(area.height) * 2,
                image::imageops::FilterType::Triangle,
            );
            self.cache.insert(key, resized);
        }
        let img = &self.cache[&key];
        for row in 0..area.height {
            for col in 0..area.width {
                let top = composite(*img.get_pixel(u32::from(col), u32::from(row * 2)), backdrop);
                let bottom = composite(
                    *img.get_pixel(u32::from(col), u32::from(row * 2 + 1)),
                    backdrop,
                );
                let cell = &mut buf[(area.x + col, area.y + row)];
                cell.set_symbol("▀");
                cell.set_fg(to_color(top, self.truecolor));
                cell.set_bg(to_color(bottom, self.truecolor));
            }
        }
    }
}

/// Composite one RGBA pixel over an opaque backdrop colour.
fn composite(px: image::Rgba<u8>, backdrop: (u8, u8, u8)) -> (u8, u8, u8) {
    let [r, g, b, a] = px.0;
    if a == 255 {
        return (r, g, b);
    }
    let a = u32::from(a);
    let mix = |fg: u8, bg: u8| ((u32::from(fg) * a + u32::from(bg) * (255 - a)) / 255) as u8;
    (mix(r, backdrop.0), mix(g, backdrop.1), mix(b, backdrop.2))
}

/// Map an RGB triple to a terminal colour: exact under truecolor,
/// the nearest xterm-256 palette entry otherwise.
pub fn to_color(rgb: (u8, u8, u8), truecolor: bool) -> Color {
    if truecolor {
        Color::Rgb(rgb.0, rgb.1, rgb.2)
    } else {
        Color::Indexed(quantize_256(rgb))
    }
}

/// The xterm 6×6×6 cube levels.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// Nearest xterm-256 index for an RGB triple: the colour cube for
/// saturated colours, the grey ramp for near-greys.
pub fn quantize_256(rgb: (u8, u8, u8)) -> u8 {
    let (r, g, b) = (i32::from(rgb.0), i32::from(rgb.1), i32::from(rgb.2));
    let spread = (r.max(g).max(b) - r.min(g).min(b)).abs();
    if spread <= 10 {
        // Grey ramp: indices 232–255 span 8–238 in steps of 10.
        let grey = (r + g + b) / 3;
        if grey < 8 {
            return 16;
        }
        if grey > 238 {
            return 231;
        }
        return 232 + ((grey - 8) / 10) as u8;
    }
    let nearest = |v: i32| -> u8 {
        let mut best = 0_usize;
        let mut best_dist = i32::MAX;
        for (i, level) in CUBE_LEVELS.iter().enumerate() {
            let d = (v - i32::from(*level)).abs();
            if d < best_dist {
                best_dist = d;
                best = i;
            }
        }
        best as u8
    };
    16 + 36 * nearest(r) + 6 * nearest(g) + nearest(b)
}

/// Whether the environment advertises 24-bit colour.
pub fn detect_truecolor() -> bool {
    match std::env::var("COLORTERM") {
        Ok(v) => v == "truecolor" || v == "24bit",
        Err(_) => false,
    }
}

/// Where the bundled art lives, in lookup order: the explicit
/// override, beside the executable, then the working directory.
/// Returns the first directory that exists.
pub fn art_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("NIFLHEIM_TUI_ART_DIR") {
        candidates.push(PathBuf::from(dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        candidates.push(parent.join("assets").join("art"));
    }
    candidates.push(PathBuf::from("assets").join("art"));
    candidates.push(PathBuf::from("assets-tui").join("art"));
    candidates.into_iter().find(|dir| dir.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation: pure colours map to their exact cube corners.
    #[test]
    fn quantize_hits_cube_corners() {
        assert_eq!(quantize_256((255, 0, 0)), 16 + 36 * 5);
        assert_eq!(quantize_256((0, 255, 0)), 16 + 6 * 5);
        assert_eq!(quantize_256((0, 0, 255)), 16 + 5);
        assert_eq!(quantize_256((255, 255, 255)), 231);
        assert_eq!(quantize_256((0, 0, 0)), 16);
    }

    /// Validation: greys ride the ramp, not the cube.
    #[test]
    fn quantize_greys_use_the_ramp() {
        let mid = quantize_256((128, 128, 128));
        assert!((232..=255).contains(&mid), "mid grey → ramp, got {mid}");
    }

    /// Validation: compositing is exact at the alpha extremes and
    /// a true blend between them.
    #[test]
    fn composite_blends_by_alpha() {
        let backdrop = (10, 20, 30);
        assert_eq!(
            composite(image::Rgba([200, 100, 50, 255]), backdrop),
            (200, 100, 50)
        );
        assert_eq!(
            composite(image::Rgba([200, 100, 50, 0]), backdrop),
            backdrop
        );
        let half = composite(image::Rgba([200, 100, 50, 128]), backdrop);
        assert!(half.0 > 100 && half.0 < 200, "half alpha blends: {half:?}");
    }

    /// Validation: a decoded piece paints half-block cells into a
    /// buffer at the requested size, and a missing piece paints
    /// nothing.
    #[test]
    fn paint_fills_the_area_with_half_blocks() {
        let mut art = Art::none(true);
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([120, 60, 200, 255]));
        art.images.insert(Piece::Token, img);
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 5));
        art.paint(&mut buf, Rect::new(1, 1, 6, 3), Piece::Token, (0, 0, 0));
        assert_eq!(buf[(1, 1)].symbol(), "▀");
        assert_eq!(buf[(6, 3)].symbol(), "▀");
        // A missing piece is a no-op, not a panic.
        art.paint(&mut buf, Rect::new(0, 0, 4, 2), Piece::Vista, (0, 0, 0));
        assert_eq!(buf[(0, 0)].symbol(), " ");
    }

    /// Adversarial: painting into a zero-size area is a no-op.
    #[test]
    fn paint_handles_zero_area() {
        let mut art = Art::none(false);
        art.images.insert(
            Piece::Vista,
            RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])),
        );
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 4));
        art.paint(&mut buf, Rect::new(0, 0, 0, 0), Piece::Vista, (0, 0, 0));
        assert_eq!(buf[(0, 0)].symbol(), " ");
    }
}
