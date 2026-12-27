//! Mapping from design-system [`ThemeTokens`] to the UI-independent schematic
//! [`Palette`] used by `digital-scene`.

use digital_scence_palette::Palette;
use digital_ui::ThemeTokens;
use gpui::Rgba;

mod digital_scence_palette {
    pub use digital_scene::palette::Palette;
}

fn pack(c: Rgba) -> u32 {
    let ch = |v: f32| -> u32 { (v.clamp(0.0, 1.0) * 255.0).round() as u32 };
    (ch(c.r) << 24) | (ch(c.g) << 16) | (ch(c.b) << 8) | ch(c.a)
}

fn with_alpha(c: Rgba, alpha: f32) -> u32 {
    pack(Rgba { a: alpha, ..c })
}

/// Converts the (optionally cross-fading) theme tokens into a canvas palette.
pub fn palette_from_tokens(t: &ThemeTokens) -> Palette {
    Palette {
        canvas_bg: pack(t.window_tint),
        grid_minor: pack(t.canvas_grid),
        grid_major: pack(t.canvas_grid_major),
        wire_high: pack(t.wire_hi),
        wire_low: pack(t.wire_lo),
        wire_z: pack(t.wire_z),
        wire_x: pack(t.wire_x),
        bus: pack(t.bus),
        body_fill: pack(t.surface),
        body_fill_selected: pack(t.surface),
        body_stroke: pack(t.ink),
        body_stroke_selected: pack(t.selection_border),
        pin: pack(t.ink),
        pin_selected: pack(t.selection_border),
        pin_text: pack(t.ink2),
        label: pack(t.ink),
        label_muted: pack(t.ink3),
        accent: pack(t.accent),
        accent_soft: pack(t.accent_soft),
        hover: with_alpha(t.selection_border, 0.55),
        rubber_fill: with_alpha(t.selection_border, 0.14),
        rubber_stroke: pack(t.selection_border),
        handle_fill: pack(t.selection_strong),
        raised: pack(t.raised),
        dot: pack(t.wire_lo),
        led_on: pack(t.wire_x),
        led_on_soft: with_alpha(t.wire_x, 0.28),
        led_glyph_on: 0xFFFFFFFF,
        input_high: with_alpha(t.wire_hi, 0.22),
        dangling: pack(t.wire_x),
        drag_shadow: pack(t.drag_shadow),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_ui::{ThemeId, theme_spec};

    #[test]
    fn palette_tracks_theme_tokens() {
        let ink = theme_spec(ThemeId::Inkline).tokens.clone();
        let graph = theme_spec(ThemeId::Graphite).tokens.clone();
        let p_ink = palette_from_tokens(&ink);
        let p_graph = palette_from_tokens(&graph);
        assert_ne!(p_ink.canvas_bg, p_graph.canvas_bg);
        assert_ne!(p_ink.wire_high, p_graph.wire_high);
        assert_eq!(p_ink.accent, pack(ink.accent));
    }
}
