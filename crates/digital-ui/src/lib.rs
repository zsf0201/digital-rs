//! `digital-ui` — shared design system for the Digital-RS GPUI application:
//! design tokens (`tokens.json`), GPUI theme global, Chinese-first i18n and
//! atomic JSON configuration.

pub mod config;

/// Serializes tests that bind loopback TCP ports so a port released by one
/// test cannot be handed to another test while it asserts the port is closed.
#[cfg(test)]
pub(crate) static PORT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub mod help;
pub mod i18n;
pub mod icons;
pub mod remote;
pub mod theme;
pub mod tokens;
pub mod update;
pub mod value_format;
pub mod views;
pub mod widgets;

pub use config::{AppConfig, ConfigLoadReport, ThemeChoice};
pub use help::{
    HelpContext, HelpData, HelpEntry, HelpKind, HelpPin, SearchHit, component, context_help,
    help_data, help_for_cli_exit, help_for_dialog, help_for_error, help_for_key, help_for_shortcut,
    help_for_view, search, search_first, search_limit,
};
pub use i18n::{
    LangCode, Language, STRINGS, format_placeholders, has_lang_key, lang_key_count, lang_keys,
    lang_table_lookup, lang_table_raw, t, t_lang, t_lang_fmt,
};
pub use icons::{icon, icon_count, icon_svg};
pub use theme::Theme;
pub use tokens::{
    CanvasPattern, DesignTokens, LayoutTokens, MotionTokens, Radii, Sizes, ThemeId, ThemeMeta,
    ThemeStyle, ThemeTokens, WindowBackdrop, design, theme_spec,
};
pub use value_format::{
    DEFAULT_FORMATTER, FormatOptions, Formatter, HEX_FORMATTER, IntFormat, ValueFormatter,
    java_double_to_long_bits, java_double_to_string, java_float_to_int_bits, java_float_to_string,
    to_short_hex,
};
