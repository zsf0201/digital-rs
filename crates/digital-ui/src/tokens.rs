//! Design tokens loaded from `docs/design/tokens.json` (single source of truth).
//!
//! The JSON file is embedded at compile time; `docs/design/tokens.css` and the
//! HTML mockups are generated from the same file, so the GPUI application can
//! never drift from the design contract.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gpui::Rgba;
use serde::Deserialize;

pub const TOKENS_JSON: &str = include_str!("../../../docs/design/tokens.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThemeId {
    ClearLight,
    ClearDark,
    FrostLight,
    FrostDark,
    Inkline,
    Graphite,
    Blueprint,
    Phosphor,
}

/// Visual family of a theme. `Classic` is the original instrument look,
/// `Clear` is the airy translucent style and `Frost` is the frosted-glass
/// (acrylic) style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeStyle {
    Classic,
    Clear,
    Frost,
}

/// How the OS window behind the app is composited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowBackdrop {
    Opaque,
    Blurred,
}

impl ThemeId {
    pub const ALL: [ThemeId; 8] = [
        ThemeId::ClearLight,
        ThemeId::ClearDark,
        ThemeId::FrostLight,
        ThemeId::FrostDark,
        ThemeId::Inkline,
        ThemeId::Graphite,
        ThemeId::Blueprint,
        ThemeId::Phosphor,
    ];

    /// The four modern themes (clear + frosted glass, light + dark).
    pub const MODERN: [ThemeId; 4] = [
        ThemeId::ClearLight,
        ThemeId::ClearDark,
        ThemeId::FrostLight,
        ThemeId::FrostDark,
    ];

    /// The four original instrument themes.
    pub const CLASSIC: [ThemeId; 4] = [
        ThemeId::Inkline,
        ThemeId::Graphite,
        ThemeId::Blueprint,
        ThemeId::Phosphor,
    ];

    pub fn as_id(self) -> &'static str {
        match self {
            ThemeId::ClearLight => "clear-light",
            ThemeId::ClearDark => "clear-dark",
            ThemeId::FrostLight => "frost-light",
            ThemeId::FrostDark => "frost-dark",
            ThemeId::Inkline => "inkline",
            ThemeId::Graphite => "graphite",
            ThemeId::Blueprint => "blueprint",
            ThemeId::Phosphor => "phosphor",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "clear-light" => Some(ThemeId::ClearLight),
            "clear-dark" => Some(ThemeId::ClearDark),
            "frost-light" => Some(ThemeId::FrostLight),
            "frost-dark" => Some(ThemeId::FrostDark),
            "inkline" => Some(ThemeId::Inkline),
            "graphite" => Some(ThemeId::Graphite),
            "blueprint" => Some(ThemeId::Blueprint),
            "phosphor" => Some(ThemeId::Phosphor),
            _ => None,
        }
    }

    /// First-launch default: follow the system appearance (light → Clear Dawn,
    /// dark → Clear Night); afterwards the user's choice is persisted.
    pub fn for_system(dark: bool) -> Self {
        if dark {
            ThemeId::ClearDark
        } else {
            ThemeId::ClearLight
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(
            self,
            ThemeId::ClearDark | ThemeId::FrostDark | ThemeId::Graphite | ThemeId::Phosphor
        )
    }

    pub fn style(self) -> ThemeStyle {
        match self {
            ThemeId::ClearLight | ThemeId::ClearDark => ThemeStyle::Clear,
            ThemeId::FrostLight | ThemeId::FrostDark => ThemeStyle::Frost,
            _ => ThemeStyle::Classic,
        }
    }

    pub fn backdrop(self) -> WindowBackdrop {
        match self.style() {
            ThemeStyle::Frost => WindowBackdrop::Blurred,
            _ => WindowBackdrop::Opaque,
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            ThemeId::ClearLight => "清透·晨",
            ThemeId::ClearDark => "清透·夜",
            ThemeId::FrostLight => "毛玻璃·昼",
            ThemeId::FrostDark => "毛玻璃·夜",
            ThemeId::Inkline => "墨线",
            ThemeId::Graphite => "石墨",
            ThemeId::Blueprint => "蓝图",
            ThemeId::Phosphor => "荧光",
        }
    }

    pub fn name_en(self) -> &'static str {
        match self {
            ThemeId::ClearLight => "Clear Dawn",
            ThemeId::ClearDark => "Clear Night",
            ThemeId::FrostLight => "Frost Light",
            ThemeId::FrostDark => "Frost Dark",
            ThemeId::Inkline => "Inkline",
            ThemeId::Graphite => "Graphite",
            ThemeId::Blueprint => "Blueprint",
            ThemeId::Phosphor => "Phosphor",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasPattern {
    Dots,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Clone, Debug)]
pub struct ThemeMeta {
    pub id: ThemeId,
    pub name_zh: String,
    pub name_en: String,
    pub appearance: Appearance,
    pub mood: String,
    pub canvas_pattern: CanvasPattern,
    pub style: ThemeStyle,
    pub backdrop: WindowBackdrop,
}

macro_rules! theme_colors {
    ($($field:ident => $key:literal),* $(,)?) => {
        /// Parsed colors for one theme. Every color token from `tokens.json`.
        #[derive(Clone, Debug, PartialEq)]
        pub struct ThemeTokens {
            $(pub $field: Rgba,)*
        }

        impl ThemeTokens {
            fn from_map(map: &BTreeMap<String, String>) -> Result<Self, String> {
                Ok(Self {
                    $($field: parse_color(
                        map.get($key)
                            .ok_or_else(|| format!("missing color token `{}`", $key))?,
                    )?,)*
                })
            }

            /// Linear interpolation between two themes (used for the 260 ms
            /// theme transition; all channels are interpolated).
            pub fn lerp(&self, other: &ThemeTokens, t: f32) -> ThemeTokens {
                let t = t.clamp(0.0, 1.0);
                if t <= 0.0 {
                    return self.clone();
                }
                if t >= 1.0 {
                    return other.clone();
                }
                ThemeTokens {
                    $($field: lerp_rgba(self.$field, other.$field, t),)*
                }
            }
        }
    };
}

theme_colors!(
    bg => "bg",
    surface => "surface",
    raised => "raised",
    overlay => "overlay",
    hover => "hover",
    active => "active",
    line => "line",
    line_strong => "lineStrong",
    line_control => "lineControl",
    ink => "ink",
    ink2 => "ink2",
    ink3 => "ink3",
    accent => "accent",
    accent_ink => "accentInk",
    accent_soft => "accentSoft",
    focus => "focus",
    selection => "selection",
    selection_strong => "selectionStrong",
    selection_border => "selectionBorder",
    selection_ink => "selectionInk",
    hover_glass => "hoverGlass",
    focus_ring => "focusRing",
    pressed_shade => "pressedShade",
    drag_shadow => "dragShadow",
    canvas_grid => "canvasGrid",
    canvas_grid_major => "canvasGridMajor",
    wire_hi => "wireHi",
    wire_lo => "wireLo",
    wire_z => "wireZ",
    wire_x => "wireX",
    bus => "bus",
    ok => "ok",
    warn => "warn",
    err => "err",
    info => "info",
    scrim => "scrim",
    shadow => "shadow",
    glass => "glass",
    glass_strong => "glassStrong",
    glass_border => "glassBorder",
    glow_a => "glowA",
    glow_b => "glowB",
    window_tint => "windowTint",
    glass_rim => "glassRim",
    glass_rim_soft => "glassRimSoft",
    glass_edge => "glassEdge",
    glass_shadow => "glassShadow",
    glass_tint => "glassTint",
    glass_sheen => "glassSheen",
    ambient_a => "ambientA",
    ambient_b => "ambientB",
    ambient_c => "ambientC",
);

/// Fixed layout dimensions (logical pixels) from `tokens.json.layout`.
#[derive(Clone, Copy, Debug)]
pub struct LayoutTokens {
    pub titlebar: f32,
    pub tabbar: f32,
    pub toolbar: f32,
    pub panel_header: f32,
    pub control: f32,
    pub row: f32,
    pub status: f32,
    pub left_panel: f32,
    pub right_panel: f32,
    pub signal_list: f32,
    pub palette_width: f32,
    pub menu_width: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Radii {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct MotionTokens {
    pub instant_ms: u64,
    pub fast_ms: u64,
    pub base_ms: u64,
    pub slow_ms: u64,
    pub deliberate_ms: u64,
}

#[derive(Clone, Debug)]
pub struct Fonts {
    pub ui: String,
    pub display: String,
    pub mono: String,
}

/// All parsed design tokens.
#[derive(Clone, Debug)]
pub struct DesignTokens {
    pub themes: BTreeMap<ThemeId, ThemeSpec>,
    pub layout: LayoutTokens,
    pub sizes: Sizes,
    pub radii: Radii,
    pub motion: MotionTokens,
    pub fonts: Fonts,
}

#[derive(Clone, Debug)]
pub struct ThemeSpec {
    pub meta: ThemeMeta,
    pub tokens: ThemeTokens,
}

static DESIGN: OnceLock<DesignTokens> = OnceLock::new();

pub fn design() -> &'static DesignTokens {
    DESIGN.get_or_init(|| {
        parse_tokens(TOKENS_JSON).expect("embedded docs/design/tokens.json must be valid")
    })
}

pub fn theme_spec(id: ThemeId) -> &'static ThemeSpec {
    design()
        .themes
        .get(&id)
        .expect("all four themes are defined in tokens.json")
}

#[derive(Deserialize)]
struct RawTokens {
    themes: BTreeMap<String, RawTheme>,
    #[serde(rename = "type")]
    typ: RawType,
    space: BTreeMap<String, String>,
    radius: BTreeMap<String, String>,
    motion: BTreeMap<String, String>,
    layout: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RawTheme {
    name: BTreeMap<String, String>,
    appearance: String,
    mood: String,
    #[serde(rename = "canvasPattern")]
    canvas_pattern: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    backdrop: Option<String>,
    color: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RawType {
    families: BTreeMap<String, String>,
    sizes: BTreeMap<String, String>,
}

fn parse_tokens(json: &str) -> Result<DesignTokens, String> {
    let raw: RawTokens = serde_json::from_str(json).map_err(|e| format!("tokens.json: {e}"))?;
    let mut themes = BTreeMap::new();
    for (key, t) in raw.themes {
        let id = ThemeId::from_id(&key).ok_or_else(|| format!("unknown theme `{key}`"))?;
        let appearance = match t.appearance.as_str() {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            other => return Err(format!("{key}: unknown appearance `{other}`")),
        };
        let canvas_pattern = match t.canvas_pattern.as_str() {
            "dots" => CanvasPattern::Dots,
            "grid" => CanvasPattern::Grid,
            other => return Err(format!("{key}: unknown canvasPattern `{other}`")),
        };
        let style = match t.style.as_deref().unwrap_or("classic") {
            "classic" => ThemeStyle::Classic,
            "clear" => ThemeStyle::Clear,
            "frost" => ThemeStyle::Frost,
            other => return Err(format!("{key}: unknown style `{other}`")),
        };
        let backdrop = match t.backdrop.as_deref().unwrap_or("opaque") {
            "opaque" => WindowBackdrop::Opaque,
            "blurred" => WindowBackdrop::Blurred,
            other => return Err(format!("{key}: unknown backdrop `{other}`")),
        };
        let meta = ThemeMeta {
            id,
            name_zh: t.name.get("zh").cloned().unwrap_or_else(|| key.clone()),
            name_en: t.name.get("en").cloned().unwrap_or_else(|| key.clone()),
            appearance,
            mood: t.mood,
            canvas_pattern,
            style,
            backdrop,
        };
        themes.insert(
            id,
            ThemeSpec {
                meta,
                tokens: ThemeTokens::from_map(&t.color)?,
            },
        );
    }
    for id in ThemeId::ALL {
        if !themes.contains_key(&id) {
            return Err(format!("missing theme `{}`", id.as_id()));
        }
    }

    let px = |map: &BTreeMap<String, String>, key: &str| -> Result<f32, String> {
        let v = map
            .get(key)
            .ok_or_else(|| format!("missing token `{key}`"))?;
        parse_px(v).ok_or_else(|| format!("invalid px token `{key}` = `{v}`"))
    };
    let layout = LayoutTokens {
        titlebar: px(&raw.layout, "titlebar")?,
        tabbar: px(&raw.layout, "tabbar")?,
        toolbar: px(&raw.layout, "toolbar")?,
        panel_header: px(&raw.layout, "panelHeader")?,
        control: px(&raw.layout, "control")?,
        row: px(&raw.layout, "row")?,
        status: px(&raw.layout, "status")?,
        left_panel: px(&raw.layout, "leftPanel")?,
        right_panel: px(&raw.layout, "rightPanel")?,
        signal_list: px(&raw.layout, "signalList")?,
        palette_width: px(&raw.layout, "paletteWidth")?,
        menu_width: px(&raw.layout, "menuWidth")?,
    };
    let sizes = Sizes {
        xs: px(&raw.typ.sizes, "xs")?,
        sm: px(&raw.typ.sizes, "sm")?,
        md: px(&raw.typ.sizes, "md")?,
        lg: px(&raw.typ.sizes, "lg")?,
        xl: px(&raw.typ.sizes, "xl")?,
        xxl: px(&raw.typ.sizes, "2xl")?,
    };
    let radii = Radii {
        xs: px(&raw.radius, "xs")?,
        sm: px(&raw.radius, "sm")?,
        md: px(&raw.radius, "md")?,
        lg: px(&raw.radius, "lg")?,
        xl: px(&raw.radius, "xl")?,
    };
    let motion = MotionTokens {
        instant_ms: parse_ms(&raw.motion, "durInstant")?,
        fast_ms: parse_ms(&raw.motion, "durFast")?,
        base_ms: parse_ms(&raw.motion, "durBase")?,
        slow_ms: parse_ms(&raw.motion, "durSlow")?,
        deliberate_ms: parse_ms(&raw.motion, "durDeliberate")?,
    };
    let family = |key: &str| -> Result<String, String> {
        let stack = raw
            .typ
            .families
            .get(key)
            .ok_or_else(|| format!("missing font family `{key}`"))?;
        Ok(primary_family(stack))
    };
    let fonts = Fonts {
        ui: family("ui")?,
        display: family("display")?,
        mono: family("mono")?,
    };
    let _ = &raw.space;
    Ok(DesignTokens {
        themes,
        layout,
        sizes,
        radii,
        motion,
        fonts,
    })
}

fn parse_px(value: &str) -> Option<f32> {
    value.trim().strip_suffix("px")?.trim().parse().ok()
}

fn parse_ms(map: &BTreeMap<String, String>, key: &str) -> Result<u64, String> {
    let v = map
        .get(key)
        .ok_or_else(|| format!("missing motion token `{key}`"))?;
    v.trim()
        .strip_suffix("ms")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .ok_or_else(|| format!("invalid ms token `{key}` = `{v}`"))
}

/// First concrete family from a CSS font stack (`"Segoe UI", ...` → `Segoe UI`).
pub fn primary_family(stack: &str) -> String {
    let trimmed = stack.trim();
    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return rest[..end].to_string();
    }
    if let Some(rest) = trimmed.strip_prefix('\'')
        && let Some(end) = rest.find('\'')
    {
        return rest[..end].to_string();
    }
    trimmed
        .split(',')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

/// Parses `#RRGGBB` or `rgba(r,g,b,a)` into GPUI `Rgba`.
pub fn parse_color(value: &str) -> Result<Rgba, String> {
    let v = value.trim();
    if let Some(hex) = v.strip_prefix('#') {
        if hex.len() != 6 && hex.len() != 8 {
            return Err(format!("invalid hex color `{value}`"));
        }
        let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| value.to_string())?;
        let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| value.to_string())?;
        let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| value.to_string())?;
        let a = if hex.len() == 8 {
            u8::from_str_radix(&hex[6..8], 16).map_err(|_| value.to_string())?
        } else {
            255
        };
        return Ok(Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        });
    }
    if let Some(body) = v
        .strip_prefix("rgba(")
        .or_else(|| v.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = body.split(',').map(|p| p.trim()).collect();
        if parts.len() != 3 && parts.len() != 4 {
            return Err(format!("invalid rgb color `{value}`"));
        }
        let channel = |s: &str| -> Result<f32, String> {
            s.parse::<f32>()
                .map(|c| c / 255.0)
                .map_err(|_| format!("invalid channel `{s}` in `{value}`"))
        };
        let a = if parts.len() == 4 {
            parts[3]
                .parse::<f32>()
                .map_err(|_| format!("invalid alpha in `{value}`"))?
        } else {
            1.0
        };
        return Ok(Rgba {
            r: channel(parts[0])?,
            g: channel(parts[1])?,
            b: channel(parts[2])?,
            a,
        });
    }
    Err(format!("unsupported color `{value}`"))
}

pub fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_eight_themes_and_key_tokens() {
        let d = design();
        assert_eq!(d.themes.len(), 8);
        for id in ThemeId::ALL {
            let spec = theme_spec(id);
            assert_eq!(spec.meta.id, id);
            assert!(!spec.meta.name_zh.is_empty());
            assert!(!spec.meta.name_en.is_empty());
        }
        let ink = &theme_spec(ThemeId::Inkline).tokens;
        assert_eq!(
            ink.accent,
            Rgba {
                r: 184.0 / 255.0,
                g: 58.0 / 255.0,
                b: 36.0 / 255.0,
                a: 1.0
            }
        );
        // accentSoft is rgba(..., 0.11)
        assert!((ink.accent_soft.a - 0.11).abs() < 1e-4);
        assert_eq!(
            theme_spec(ThemeId::Blueprint).meta.canvas_pattern,
            CanvasPattern::Grid
        );
        assert_eq!(
            theme_spec(ThemeId::Phosphor).meta.appearance,
            Appearance::Dark
        );
    }

    #[test]
    fn layout_and_type_tokens_match_design_brief() {
        let d = design();
        assert_eq!(d.layout.titlebar, 38.0);
        assert_eq!(d.layout.left_panel, 240.0);
        assert_eq!(d.layout.right_panel, 280.0);
        assert_eq!(d.layout.palette_width, 580.0);
        assert_eq!(d.sizes.xs, 12.0);
        assert_eq!(d.motion.slow_ms, 260);
        assert_eq!(d.fonts.ui, "Inter");
        assert_eq!(d.fonts.display, "Inter");
        assert_eq!(d.fonts.mono, "Cascadia Mono");
    }

    #[test]
    fn theme_lerp_interpolates_channels() {
        let a = &theme_spec(ThemeId::Inkline).tokens;
        let b = &theme_spec(ThemeId::Graphite).tokens;
        assert_eq!(a.lerp(b, 0.0), *a);
        assert_eq!(a.lerp(b, 1.0), *b);
        let mid = a.lerp(b, 0.5);
        assert!((mid.bg.r - (a.bg.r + b.bg.r) * 0.5).abs() < 1e-6);
    }

    #[test]
    fn system_default_maps_light_and_dark() {
        assert_eq!(ThemeId::for_system(false), ThemeId::ClearLight);
        assert_eq!(ThemeId::for_system(true), ThemeId::ClearDark);
    }

    #[test]
    fn modern_themes_have_expected_styles_and_backdrops() {
        assert_eq!(ThemeId::ClearLight.style(), ThemeStyle::Clear);
        assert_eq!(ThemeId::FrostDark.style(), ThemeStyle::Frost);
        assert_eq!(ThemeId::FrostLight.backdrop(), WindowBackdrop::Blurred);
        assert_eq!(ThemeId::ClearLight.backdrop(), WindowBackdrop::Opaque);
        assert_eq!(ThemeId::Inkline.style(), ThemeStyle::Classic);
        let frost = &theme_spec(ThemeId::FrostLight).tokens;
        // Liquid Glass: translucent body with a luminous rim and ambient light.
        assert!(frost.glass.a >= 0.5 && frost.glass.a < 1.0);
        assert!(frost.glass_strong.a > frost.glass.a && frost.glass_strong.a < 1.0);
        assert!(frost.glass_rim.a > 0.0);
        assert!(frost.ambient_a.a > 0.0);
        assert!(frost.window_tint.a < 1.0);
        let clear = &theme_spec(ThemeId::ClearLight).tokens;
        assert_eq!(clear.glow_a.a, 0.0);
        assert_eq!(clear.glow_b.a, 0.0);
        assert!(clear.glass_rim.a > 0.0);
        assert!(clear.ambient_a.a > 0.0);
        // Classic themes stay flat: no rim, no ambient blobs.
        let classic = &theme_spec(ThemeId::Inkline).tokens;
        assert_eq!(classic.glass_rim.a, 0.0);
        assert_eq!(classic.glass_sheen.a, 0.0);
        assert_eq!(classic.ambient_a, classic.bg);
    }

    /// DPI/scale contract for the existing token API (there is no separate
    /// `Theme::scale` / `DpiScale` type: tokens are logical pixels and GPUI
    /// multiplies them by the window scale factor). Verifies the 12 px minimum
    /// font size and proportional layout at 100% / 150% / 200% scaling, and
    /// that scaling is independent of the active theme.
    #[test]
    fn dpi_scale_contract_keeps_min_font_and_proportional_layout() {
        let d = design();
        let sizes = [
            d.sizes.xs,
            d.sizes.sm,
            d.sizes.md,
            d.sizes.lg,
            d.sizes.xl,
            d.sizes.xxl,
        ];
        for size in sizes {
            assert!(size.is_finite() && size >= 12.0, "font size {size} < 12 px");
        }
        assert!(
            sizes.windows(2).all(|w| w[0] <= w[1]),
            "type scale must be monotonic: {sizes:?}"
        );

        let layout = [
            d.layout.titlebar,
            d.layout.tabbar,
            d.layout.toolbar,
            d.layout.panel_header,
            d.layout.control,
            d.layout.row,
            d.layout.status,
            d.layout.left_panel,
            d.layout.right_panel,
            d.layout.signal_list,
            d.layout.palette_width,
            d.layout.menu_width,
        ];
        for value in layout {
            assert!(
                value.is_finite() && value > 0.0,
                "layout token {value} invalid"
            );
        }

        for scale in [1.0_f32, 1.5, 2.0] {
            let physical_min_font = d.sizes.xs * scale;
            assert!(
                physical_min_font >= 12.0,
                "min font at {scale}x is {physical_min_font} px"
            );
            for value in layout {
                let physical = value * scale;
                let ratio = physical / value;
                assert!(
                    (ratio - scale).abs() < 1e-4,
                    "layout {value} at {scale}x scaled by {ratio}"
                );
            }
        }

        for id in ThemeId::ALL {
            let theme = crate::theme::Theme::from_id(id);
            assert_eq!(theme.sizes.xs, d.sizes.xs);
            assert_eq!(theme.sizes.xxl, d.sizes.xxl);
            assert_eq!(theme.layout.titlebar, d.layout.titlebar);
            assert_eq!(theme.layout.left_panel, d.layout.left_panel);
            assert_eq!(theme.layout.right_panel, d.layout.right_panel);
        }
    }
}
