//! GPUI global theme state. `Theme::set` swaps the global and refreshes all
//! windows; the root view may interpolate tokens for the 260 ms transition.

use gpui::{App, Global};

use crate::tokens::{
    CanvasPattern, DesignTokens, Fonts, LayoutTokens, MotionTokens, Radii, Sizes, ThemeId,
    ThemeMeta, ThemeTokens, design, theme_spec,
};

/// Lower bound of the font scaling setting (100%).
pub const FONT_SCALE_MIN: f32 = 1.0;
/// Upper bound of the font scaling setting (200%).
pub const FONT_SCALE_MAX: f32 = 2.0;
/// Minimum text size in logical pixels (design brief §5).
pub const MIN_FONT_PX: f32 = 12.0;

/// Clamps a font scale to `1.0..=2.0`, mapping non-finite values to `1.0`.
pub fn clamp_font_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(FONT_SCALE_MIN, FONT_SCALE_MAX)
    } else {
        1.0
    }
}

/// Scales the type scale by `scale`, never going below [`MIN_FONT_PX`].
pub fn scale_sizes(base: Sizes, scale: f32) -> Sizes {
    let s = clamp_font_scale(scale);
    let f = |v: f32| (v * s).max(MIN_FONT_PX);
    Sizes {
        xs: f(base.xs),
        sm: f(base.sm),
        md: f(base.md),
        lg: f(base.lg),
        xl: f(base.xl),
        xxl: f(base.xxl),
    }
}

/// Scales the row/control metrics that must grow with the text so labels are
/// never clipped; fixed chrome (titlebar, toolbar, panel widths) stays put.
pub fn scale_layout(base: LayoutTokens, scale: f32) -> LayoutTokens {
    let s = clamp_font_scale(scale);
    let f = |v: f32| (v * s).round();
    LayoutTokens {
        row: f(base.row),
        control: f(base.control),
        panel_header: f(base.panel_header),
        status: f(base.status),
        signal_list: f(base.signal_list),
        ..base
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub id: ThemeId,
    pub meta: ThemeMeta,
    pub tokens: ThemeTokens,
    pub layout: LayoutTokens,
    pub sizes: Sizes,
    pub radii: Radii,
    pub motion: MotionTokens,
    pub fonts: Fonts,
    /// Font scaling factor in `1.0..=2.0` (I18N-05).
    pub font_scale: f32,
}

impl Global for Theme {}

impl Theme {
    pub fn from_id(id: ThemeId) -> Self {
        Self::from_id_with_scale(id, 1.0)
    }

    /// Builds a theme for `id` with the given font scaling factor.
    pub fn from_id_with_scale(id: ThemeId, scale: f32) -> Self {
        let spec = theme_spec(id);
        Self::with_tokens_and_scale(id, spec.tokens.clone(), scale)
    }

    /// Builds a theme for `id` while displaying interpolated `tokens` (used
    /// during the 260 ms cross-fade between two themes).
    pub fn with_tokens(id: ThemeId, tokens: ThemeTokens) -> Self {
        Self::with_tokens_and_scale(id, tokens, 1.0)
    }

    /// Builds a theme with interpolated tokens and an explicit font scale.
    pub fn with_tokens_and_scale(id: ThemeId, tokens: ThemeTokens, scale: f32) -> Self {
        let spec = theme_spec(id);
        let d: &DesignTokens = design();
        let scale = clamp_font_scale(scale);
        Theme {
            id,
            meta: spec.meta.clone(),
            tokens,
            layout: scale_layout(d.layout, scale),
            sizes: scale_sizes(d.sizes, scale),
            radii: d.radii,
            motion: d.motion,
            fonts: d.fonts.clone(),
            font_scale: scale,
        }
    }

    pub fn init(cx: &mut App, id: ThemeId) {
        cx.set_global(Self::from_id(id));
    }

    /// Switches the global theme immediately (no animation) and refreshes
    /// every open window. Keeps the current font scale.
    pub fn set(cx: &mut App, id: ThemeId) {
        let scale = cx.try_global::<Theme>().map_or(1.0, |t| t.font_scale);
        cx.set_global(Self::from_id_with_scale(id, scale));
        cx.refresh_windows();
    }

    /// Replaces only the displayed color tokens (keeps id/meta and font scale).
    pub fn set_display_tokens(cx: &mut App, id: ThemeId, tokens: ThemeTokens) {
        let scale = cx.try_global::<Theme>().map_or(1.0, |t| t.font_scale);
        cx.set_global(Self::with_tokens_and_scale(id, tokens, scale));
    }

    /// Applies a new font scaling factor (100%–200%) immediately.
    pub fn set_font_scale(cx: &mut App, scale: f32) {
        let Some(cur) = cx.try_global::<Theme>().cloned() else {
            return;
        };
        cx.set_global(Self::with_tokens_and_scale(cur.id, cur.tokens, scale));
        cx.refresh_windows();
    }

    pub fn of(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn is_dark(&self) -> bool {
        self.meta.appearance == crate::tokens::Appearance::Dark
    }

    pub fn canvas_pattern(&self) -> CanvasPattern {
        self.meta.canvas_pattern
    }

    /// Current font scaling factor (`1.0..=2.0`).
    pub fn font_scale(&self) -> f32 {
        self.font_scale
    }

    /// Scales a length by the current font scale.
    pub fn scaled(&self, base: f32) -> f32 {
        base * self.font_scale
    }

    /// Scales a text size by the current font scale, never below 12 px.
    pub fn font_px(&self, base: f32) -> f32 {
        (base * self.font_scale).max(MIN_FONT_PX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_scale_is_clamped_to_supported_range() {
        assert_eq!(clamp_font_scale(1.0), 1.0);
        assert_eq!(clamp_font_scale(1.25), 1.25);
        assert_eq!(clamp_font_scale(2.0), 2.0);
        assert_eq!(clamp_font_scale(0.5), FONT_SCALE_MIN);
        assert_eq!(clamp_font_scale(3.0), FONT_SCALE_MAX);
        assert_eq!(clamp_font_scale(f32::NAN), 1.0);
        assert_eq!(clamp_font_scale(f32::INFINITY), 1.0);
    }

    #[test]
    fn sizes_scale_and_never_drop_below_minimum() {
        let base = design().sizes;
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let scaled = scale_sizes(base, scale);
            assert!(scaled.xs >= MIN_FONT_PX);
            assert!(scaled.sm >= MIN_FONT_PX);
            assert!(scaled.md >= MIN_FONT_PX);
            assert!(scaled.lg >= MIN_FONT_PX);
            assert!(scaled.xl >= MIN_FONT_PX);
            assert!(scaled.xxl >= MIN_FONT_PX);
            assert!((scaled.sm - (base.sm * scale).max(MIN_FONT_PX)).abs() < 1e-4);
            assert!(scaled.xs <= scaled.sm && scaled.sm <= scaled.md);
            assert!(scaled.md <= scaled.lg && scaled.lg <= scaled.xl && scaled.xl <= scaled.xxl);
        }
    }

    #[test]
    fn layout_rows_grow_with_font_scale() {
        let base = design().layout;
        let scaled = scale_layout(base, 2.0);
        assert_eq!(scaled.row, (base.row * 2.0).round());
        assert_eq!(scaled.control, (base.control * 2.0).round());
        assert_eq!(scaled.status, (base.status * 2.0).round());
        assert_eq!(scaled.signal_list, (base.signal_list * 2.0).round());
        assert_eq!(scaled.titlebar, base.titlebar);
        assert_eq!(scaled.toolbar, base.toolbar);
        assert_eq!(scaled.left_panel, base.left_panel);
    }

    #[test]
    fn theme_carries_font_scale_and_helpers() {
        let base = design().sizes;
        let t = Theme::from_id_with_scale(ThemeId::Inkline, 1.5);
        assert_eq!(t.font_scale(), 1.5);
        assert!((t.sizes.sm - (base.sm * 1.5).max(MIN_FONT_PX)).abs() < 1e-4);
        assert_eq!(t.font_px(4.0), MIN_FONT_PX);
        assert!((t.scaled(10.0) - 15.0).abs() < 1e-4);
        let clamped = Theme::from_id_with_scale(ThemeId::Inkline, 9.0);
        assert_eq!(clamped.font_scale(), FONT_SCALE_MAX);
        let default = Theme::from_id(ThemeId::Inkline);
        assert_eq!(default.font_scale(), 1.0);
        assert_eq!(default.sizes.sm, base.sm);
    }
}
