//! `digital-ui` — shared design system for the Digital-RS GPUI application:
//! design tokens (`tokens.json`), GPUI theme global, Chinese-first i18n and
//! atomic JSON configuration.

pub mod config;
pub mod i18n;
pub mod theme;
pub mod tokens;

pub use config::{AppConfig, ThemeChoice};
pub use i18n::{Language, STRINGS, t};
pub use theme::Theme;
pub use tokens::{
    CanvasPattern, DesignTokens, LayoutTokens, MotionTokens, Radii, Sizes, ThemeId, ThemeMeta,
    ThemeTokens, design, theme_spec,
};
