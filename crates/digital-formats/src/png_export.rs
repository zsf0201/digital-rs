//! PNG export: rasterizes an SVG document with `resvg` / `tiny-skia`.
//!
//! The SVG exporter in `digital-cli` produces the same drawing as the CLI
//! `svg` command; this module turns it into a 1x or 2x PNG bitmap.

use std::fmt;
use std::path::Path;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngExportError {
    pub message: String,
}

impl PngExportError {
    pub fn new(message: impl Into<String>) -> Self {
        PngExportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for PngExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PngExportError {}

pub(crate) fn font_db() -> Arc<resvg::usvg::fontdb::Database> {
    static DB: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// Rasterizes `svg` at `scale` (1.0 = small, 2.0 = large) and returns PNG bytes.
pub fn render_svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, PngExportError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(PngExportError::new("Invalid PNG scale."));
    }
    let opt = resvg::usvg::Options {
        fontdb: font_db(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &opt)
        .map_err(|e| PngExportError::new(format!("Invalid SVG: {e}")))?;
    let size = tree.size();
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| PngExportError::new("Invalid PNG dimensions."))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| PngExportError::new(format!("PNG encoding failed: {e}")))
}

/// Renders `svg` and writes the PNG to `path`.
pub fn write_png(path: &Path, svg: &str, scale: f32) -> Result<(), PngExportError> {
    let bytes = render_svg_to_png(svg, scale)?;
    std::fs::write(path, bytes)
        .map_err(|e| PngExportError::new(format!("Error writing file {}.: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect x="0" y="0" width="20" height="10" fill="#ff0000"/></svg>"##;

    fn png_size(bytes: &[u8]) -> (u32, u32) {
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        (w, h)
    }

    #[test]
    fn renders_1x_and_2x_png() {
        let one = render_svg_to_png(RECT_SVG, 1.0).unwrap();
        assert_eq!(png_size(&one), (20, 10));
        let two = render_svg_to_png(RECT_SVG, 2.0).unwrap();
        assert_eq!(png_size(&two), (40, 20));
        let pixmap = resvg::tiny_skia::Pixmap::decode_png(&one).unwrap();
        let px = pixmap.pixel(0, 0).unwrap();
        assert_eq!(
            (px.red(), px.green(), px.blue(), px.alpha()),
            (255, 0, 0, 255)
        );
    }

    #[test]
    fn rejects_invalid_input() {
        assert!(render_svg_to_png("<not-svg", 1.0).is_err());
        assert!(render_svg_to_png(RECT_SVG, 0.0).is_err());
        assert!(render_svg_to_png(RECT_SVG, f32::NAN).is_err());
    }

    #[test]
    fn writes_png_file() {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_png_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.png");
        write_png(&out, RECT_SVG, 2.0).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(png_size(&bytes), (40, 20));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
