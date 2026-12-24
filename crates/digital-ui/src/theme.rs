//! GPUI global theme state. `Theme::set` swaps the global and refreshes all
//! windows; the root view may interpolate tokens for the 260 ms transition.

use gpui::{App, Global};

use crate::tokens::{
    CanvasPattern, DesignTokens, Fonts, LayoutTokens, MotionTokens, Radii, Sizes, ThemeId,
    ThemeMeta, ThemeTokens, design, theme_spec,
};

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
}

impl Global for Theme {}

impl Theme {
    pub fn from_id(id: ThemeId) -> Self {
        let spec = theme_spec(id);
        Self::with_tokens(id, spec.tokens.clone())
    }

    /// Builds a theme for `id` while displaying interpolated `tokens` (used
    /// during the 260 ms cross-fade between two themes).
    pub fn with_tokens(id: ThemeId, tokens: ThemeTokens) -> Self {
        let spec = theme_spec(id);
        let d: &DesignTokens = design();
        Theme {
            id,
            meta: spec.meta.clone(),
            tokens,
            layout: d.layout,
            sizes: d.sizes,
            radii: d.radii,
            motion: d.motion,
            fonts: d.fonts.clone(),
        }
    }

    pub fn init(cx: &mut App, id: ThemeId) {
        cx.set_global(Self::from_id(id));
    }

    /// Switches the global theme immediately (no animation) and refreshes
    /// every open window.
    pub fn set(cx: &mut App, id: ThemeId) {
        cx.set_global(Self::from_id(id));
        cx.refresh_windows();
    }

    /// Replaces only the displayed color tokens (keeps id/meta of `id`).
    pub fn set_display_tokens(cx: &mut App, id: ThemeId, tokens: ThemeTokens) {
        cx.set_global(Self::with_tokens(id, tokens));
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
}
