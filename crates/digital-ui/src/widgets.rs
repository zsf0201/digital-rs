//! Modern GPUI widget primitives for Digital-RS.
//!
//! Every colour, radius, size and motion duration comes from [`Theme`] (the
//! global design tokens in `docs/design/tokens.json`). Spacing values mirror
//! the `space` scale of `tokens.json` (which is not exposed through
//! [`crate::tokens::DesignTokens`]) as named constants so no view contains
//! inline magic numbers.
//!
//! Widgets are stateless builders: they return a [`gpui::Stateful<Div>`] (or
//! [`Div`]) with hover / active / focus / disabled styling already applied.
//! Callers attach behaviour with the usual GPUI handlers, e.g.
//! `widgets::button(...).on_click(cx.listener(...))`.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, BoxShadow, ClickEvent, Context, Div,
    ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Render, Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled, Toggled, Window, div,
    prelude::*, px, relative,
};

use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::tokens::{ThemeStyle, ThemeTokens, lerp_rgba};

/// Spacing scale from `docs/design/tokens.json` (`space`).
pub mod space {
    /// `space.px` — 1 px hairline.
    pub const PX: f32 = 1.0;
    /// `space.0` — 2 px.
    pub const S0: f32 = 2.0;
    /// `space.1` — 4 px.
    pub const S1: f32 = 4.0;
    /// `space.2` — 8 px.
    pub const S2: f32 = 8.0;
    /// `space.3` — 12 px.
    pub const S3: f32 = 12.0;
    /// `space.4` — 16 px.
    pub const S4: f32 = 16.0;
    /// `space.5` — 24 px.
    pub const S5: f32 = 24.0;
    /// `space.6` — 32 px.
    pub const S6: f32 = 32.0;
    /// `space.7` — 48 px.
    pub const S7: f32 = 48.0;
    /// `space.8` — 64 px.
    pub const S8: f32 = 64.0;
}

/// A 1 px border / hairline width (design brief §4: 1 px separators).
pub const HAIRLINE: f32 = 1.0;
/// A 2 px accent / focus width (design brief §4/§7: 2 px accent bar, 2 px ring).
pub const ACCENT_STROKE: f32 = 2.0;
/// Disabled controls are drawn at 40 % opacity (design brief §6/§7).
pub const DISABLED_OPACITY: f32 = 0.4;
/// Primary buttons lift by 8 % toward `accentInk` on hover (design brief §7).
pub const HOVER_LIFT: f32 = 0.08;
/// Primary buttons lift by 14 % toward `accentInk` while pressed (design brief §7).
pub const ACTIVE_LIFT: f32 = 0.14;
/// Switch track aspect ratio (width = height × 2).
pub const SWITCH_ASPECT: f32 = 2.0;

/// Semantic status tone shared by badges, toasts, test rows and plugin rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
    Ok,
    Warn,
    Err,
}

impl Tone {
    /// Resolves the tone to a theme colour. Status colours are only used
    /// together with an icon or text (design brief §6).
    pub fn color(self, tokens: &ThemeTokens) -> Rgba {
        match self {
            Tone::Neutral => tokens.ink3,
            Tone::Info => tokens.info,
            Tone::Ok => tokens.ok,
            Tone::Warn => tokens.warn,
            Tone::Err => tokens.err,
        }
    }
}

/// Returns `color` with its alpha channel replaced.
pub fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: alpha.clamp(0.0, 1.0),
        ..color
    }
}

/// Returns a fully transparent version of `color` (keeps the token RGB so no
/// raw colour literal is introduced).
pub fn transparent(color: Rgba) -> Rgba {
    with_alpha(color, 0.0)
}

/// Linear blend between two token colours (`t` clamped to `0..=1`).
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    lerp_rgba(a, b, t.clamp(0.0, 1.0))
}

/// `cubic-bezier(0.2, 0, 0, 1)` (`easeStandard` from `tokens.json.motion`).
pub fn ease_standard(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let x1 = 0.2f64;
    let x2 = 0.0f64;
    let y1 = 0.0f64;
    let y2 = 1.0f64;
    let bx = |s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * x1 + 3.0 * u * s * s * x2 + s * s * s
    };
    let by = |s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * y1 + 3.0 * u * s * s * y2 + s * s * s
    };
    let target = t as f64;
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..28 {
        let mid = 0.5 * (lo + hi);
        if bx(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    by(0.5 * (lo + hi)) as f32
}

/// Duration helper for the motion tokens.
pub fn motion_duration(_theme: &Theme, ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Base control state shared by interactive widgets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    pub disabled: bool,
    pub selected: bool,
}

impl ControlState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn disabled() -> Self {
        Self {
            disabled: true,
            selected: false,
        }
    }

    pub fn selected() -> Self {
        Self {
            disabled: false,
            selected: true,
        }
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

// ---------------------------------------------------------------------------
// Panels (glass / card / overlay)
// ---------------------------------------------------------------------------

/// Surface treatment for [`panel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelVariant {
    /// Frosted translucent surface (`glass` + `glassBorder` + soft shadow).
    Glass,
    /// Stronger frosted surface for dialogs and popovers (`glassStrong`).
    GlassStrong,
    /// Opaque card (`raised` + `line` + soft shadow).
    Card,
    /// Floating overlay surface (`overlay` + `line` + soft shadow).
    Overlay,
}

/// Resolved colours and radius for a panel variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelColors {
    pub bg: Rgba,
    pub border: Rgba,
    pub radius: f32,
}

/// Pure panel colour resolution (unit tested).
pub fn panel_colors(theme: &Theme, variant: PanelVariant) -> PanelColors {
    let tokens = &theme.tokens;
    match variant {
        PanelVariant::Glass => PanelColors {
            bg: tokens.glass,
            border: tokens.glass_border,
            radius: theme.radii.lg,
        },
        PanelVariant::GlassStrong => PanelColors {
            bg: tokens.glass_strong,
            border: tokens.glass_border,
            radius: theme.radii.lg,
        },
        PanelVariant::Card => PanelColors {
            bg: tokens.raised,
            border: tokens.line,
            radius: theme.radii.md,
        },
        PanelVariant::Overlay => PanelColors {
            bg: tokens.overlay,
            border: tokens.line,
            radius: theme.radii.lg,
        },
    }
}

/// True for the Liquid Glass themes (Clear / Frost); classic themes stay flat.
pub fn is_liquid_glass(theme: &Theme) -> bool {
    !matches!(theme.meta.style, ThemeStyle::Classic)
}

/// Liquid Glass lensing shadow: deep soft outer shadow plus inset specular
/// rim (top light), refraction edge (bottom) and a 1 px inner rim.
pub fn glass_shadow(theme: &Theme) -> Vec<BoxShadow> {
    if !is_liquid_glass(theme) {
        return Vec::new();
    }
    let t = &theme.tokens;
    let s = t.glass_shadow;
    vec![
        BoxShadow::new(px(0.), px(10.), s.into())
            .blur_radius(px(28.))
            .spread_radius(px(-8.)),
        BoxShadow::new(px(0.), px(2.), alpha_rgba(s, s.a * 0.35).into())
            .blur_radius(px(6.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(1.), alpha_rgba(t.glass_rim, 0.85).into())
            .blur_radius(px(1.))
            .inset(),
        BoxShadow::new(px(0.), px(-1.), alpha_rgba(t.glass_edge, 0.75).into())
            .blur_radius(px(2.))
            .inset(),
        BoxShadow::new(px(0.), px(0.), alpha_rgba(t.glass_rim_soft, 0.55).into())
            .blur_radius(px(0.))
            .spread_radius(px(1.))
            .inset(),
    ]
}

fn alpha_rgba(c: gpui::Rgba, a: f32) -> gpui::Rgba {
    gpui::Rgba {
        a: a.clamp(0.0, 1.0),
        ..c
    }
}

/// Soft, token-coloured elevation shadow used by panels, menus and toasts.
pub fn panel_shadow(theme: &Theme) -> Vec<BoxShadow> {
    if is_liquid_glass(theme) {
        return glass_shadow(theme);
    }
    let shadow: Hsla = theme.tokens.shadow.into();
    vec![
        BoxShadow::new(px(0.), px(space::S1), shadow)
            .blur_radius(px(space::S4))
            .spread_radius(px(-space::S0)),
        BoxShadow::new(px(0.), px(space::S0), shadow).blur_radius(px(space::S2)),
    ]
}

/// Soft silver focus ring with a gentle outer glow (no blue halo).
pub fn focus_ring_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(0.), t.focus_ring.into()).spread_radius(px(space::S0)),
        BoxShadow::new(px(0.), px(0.), with_alpha(t.focus_ring, 0.30).into())
            .blur_radius(px(space::S3))
            .spread_radius(px(space::S0)),
    ]
}

/// Soft silver ring for text inputs and parameter editors.
pub fn soft_focus_ring(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(0.), t.focus_ring.into()).spread_radius(px(space::S0)),
        BoxShadow::new(px(0.), px(0.), with_alpha(t.focus_ring, 0.26).into())
            .blur_radius(px(space::S3))
            .spread_radius(px(space::S0)),
    ]
}

/// Pearl-glass selection elevation: soft floating shadow + inner top
/// highlight + bottom refraction edge.
pub fn selection_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    let s = t.glass_shadow;
    vec![
        BoxShadow::new(px(0.), px(2.), with_alpha(s, s.a * 0.42).into())
            .blur_radius(px(7.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(1.), with_alpha(t.glass_rim, 0.85).into())
            .blur_radius(px(1.))
            .inset(),
        BoxShadow::new(px(0.), px(-1.), with_alpha(t.glass_edge, 0.55).into())
            .blur_radius(px(2.))
            .inset(),
    ]
}

/// Inner press shadow for pressed controls.
pub fn press_shadow(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(1.), theme.tokens.pressed_shade.into())
            .blur_radius(px(2.))
            .inset(),
    ]
}

/// Builds a glass / card / overlay panel container.
pub fn panel(theme: &Theme, id: impl Into<ElementId>, variant: PanelVariant) -> Stateful<Div> {
    let colors = panel_colors(theme, variant);
    div()
        .id(id)
        .flex()
        .flex_col()
        .bg(colors.bg)
        .border_1()
        .border_color(colors.border)
        .rounded(px(colors.radius))
        .shadow(panel_shadow(theme))
}

/// Frosted translucent panel (`glass` surface + `glassBorder` + soft shadow).
pub fn glass_panel(theme: &Theme, id: impl Into<ElementId>) -> Stateful<Div> {
    panel(theme, id, PanelVariant::Glass)
}

/// Stronger frosted panel for dialogs and popovers.
pub fn glass_panel_strong(theme: &Theme, id: impl Into<ElementId>) -> Stateful<Div> {
    panel(theme, id, PanelVariant::GlassStrong)
}

/// Opaque card panel (`raised` surface + hairline border + soft shadow).
pub fn card(theme: &Theme, id: impl Into<ElementId>) -> Stateful<Div> {
    panel(theme, id, PanelVariant::Card)
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

/// Visual button variants from design brief §7.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Accent fill + `accentInk` text.
    Primary,
    /// `raised` fill + `lineControl` border + `ink` text.
    #[default]
    Secondary,
    /// No fill or border; `ink2` text/icon.
    Ghost,
    /// Fully rounded pill button (filter chips, compact actions).
    Pill,
}

/// Button size steps derived from `layout.control`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    /// 24 px (panel secondary actions).
    Sm,
    /// 28 px (`layout.control`).
    #[default]
    Md,
    /// 36 px (prominent actions).
    Lg,
}

/// Resolved colours for a button variant/state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonColors {
    pub bg: Rgba,
    pub fg: Rgba,
    pub border: Rgba,
    pub hover_bg: Rgba,
    pub hover_fg: Rgba,
    pub hover_border: Rgba,
    pub active_bg: Rgba,
    pub active_fg: Rgba,
    pub focus_ring: Rgba,
    pub opacity: f32,
}

/// Pure button colour resolution (unit tested).
pub fn button_colors(theme: &Theme, variant: ButtonVariant, state: ControlState) -> ButtonColors {
    let tokens = &theme.tokens;
    let opacity = if state.disabled {
        DISABLED_OPACITY
    } else {
        1.0
    };
    let focus_ring = tokens.focus_ring;
    match variant {
        ButtonVariant::Primary => {
            let hover = mix(tokens.accent, tokens.accent_ink, HOVER_LIFT);
            let active = mix(tokens.accent, tokens.accent_ink, ACTIVE_LIFT);
            ButtonColors {
                bg: tokens.accent,
                fg: tokens.accent_ink,
                border: tokens.accent,
                hover_bg: hover,
                hover_fg: tokens.accent_ink,
                hover_border: hover,
                active_bg: active,
                active_fg: tokens.accent_ink,
                focus_ring,
                opacity,
            }
        }
        ButtonVariant::Secondary => {
            if state.selected {
                let hover = mix(tokens.selection, tokens.glass_rim, 0.35);
                let active = mix(tokens.selection, tokens.pressed_shade, 0.35);
                ButtonColors {
                    bg: tokens.selection,
                    fg: tokens.selection_ink,
                    border: tokens.selection_border,
                    hover_bg: hover,
                    hover_fg: tokens.selection_ink,
                    hover_border: tokens.selection_border,
                    active_bg: active,
                    active_fg: tokens.selection_ink,
                    focus_ring,
                    opacity,
                }
            } else if is_liquid_glass(theme) {
                ButtonColors {
                    bg: tokens.glass,
                    fg: tokens.ink,
                    border: tokens.glass_border,
                    hover_bg: mix(tokens.glass, tokens.glass_rim, 0.35),
                    hover_fg: tokens.ink,
                    hover_border: tokens.glass_rim,
                    active_bg: mix(tokens.glass, tokens.pressed_shade, 0.35),
                    active_fg: tokens.ink,
                    focus_ring,
                    opacity,
                }
            } else {
                ButtonColors {
                    bg: tokens.raised,
                    fg: tokens.ink,
                    border: tokens.line_control,
                    hover_bg: tokens.hover,
                    hover_fg: tokens.ink,
                    hover_border: tokens.line_strong,
                    active_bg: tokens.active,
                    active_fg: tokens.ink,
                    focus_ring,
                    opacity,
                }
            }
        }
        ButtonVariant::Ghost => {
            let clear = transparent(tokens.surface);
            let hover_bg = if is_liquid_glass(theme) {
                tokens.hover_glass
            } else {
                tokens.hover
            };
            if state.selected {
                let hover = mix(tokens.selection, tokens.glass_rim, 0.35);
                let active = mix(tokens.selection, tokens.pressed_shade, 0.35);
                ButtonColors {
                    bg: tokens.selection,
                    fg: tokens.selection_ink,
                    border: tokens.selection_border,
                    hover_bg: hover,
                    hover_fg: tokens.selection_ink,
                    hover_border: tokens.selection_border,
                    active_bg: active,
                    active_fg: tokens.selection_ink,
                    focus_ring,
                    opacity,
                }
            } else {
                ButtonColors {
                    bg: clear,
                    fg: tokens.ink2,
                    border: clear,
                    hover_bg,
                    hover_fg: tokens.ink,
                    hover_border: clear,
                    active_bg: if is_liquid_glass(theme) {
                        mix(tokens.hover_glass, tokens.pressed_shade, 0.40)
                    } else {
                        tokens.active
                    },
                    active_fg: tokens.ink,
                    focus_ring,
                    opacity,
                }
            }
        }
        ButtonVariant::Pill => {
            if state.selected {
                let hover = mix(tokens.selection, tokens.glass_rim, 0.35);
                let active = mix(tokens.selection, tokens.pressed_shade, 0.35);
                ButtonColors {
                    bg: tokens.selection,
                    fg: tokens.selection_ink,
                    border: tokens.selection_border,
                    hover_bg: hover,
                    hover_fg: tokens.selection_ink,
                    hover_border: tokens.selection_border,
                    active_bg: active,
                    active_fg: tokens.selection_ink,
                    focus_ring,
                    opacity,
                }
            } else if is_liquid_glass(theme) {
                ButtonColors {
                    bg: tokens.glass,
                    fg: tokens.ink,
                    border: tokens.glass_border,
                    hover_bg: mix(tokens.glass, tokens.glass_rim, 0.35),
                    hover_fg: tokens.ink,
                    hover_border: tokens.glass_rim,
                    active_bg: mix(tokens.glass, tokens.pressed_shade, 0.35),
                    active_fg: tokens.ink,
                    focus_ring,
                    opacity,
                }
            } else {
                ButtonColors {
                    bg: tokens.raised,
                    fg: tokens.ink,
                    border: tokens.line_control,
                    hover_bg: tokens.hover,
                    hover_fg: tokens.ink,
                    hover_border: tokens.line_strong,
                    active_bg: tokens.active,
                    active_fg: tokens.ink,
                    focus_ring,
                    opacity,
                }
            }
        }
    }
}

/// Height of a button in logical pixels.
pub fn button_height(theme: &Theme, size: ButtonSize) -> f32 {
    match size {
        ButtonSize::Sm => theme.layout.control - space::S1,
        ButtonSize::Md => theme.layout.control,
        ButtonSize::Lg => theme.layout.control + space::S2,
    }
}

/// Horizontal padding of a button.
pub fn button_padding_x(_theme: &Theme, size: ButtonSize) -> f32 {
    match size {
        ButtonSize::Sm => space::S2,
        ButtonSize::Md => space::S3,
        ButtonSize::Lg => space::S4,
    }
}

/// Font size of a button label.
pub fn button_font_size(theme: &Theme, size: ButtonSize) -> f32 {
    match size {
        ButtonSize::Sm => theme.sizes.xs,
        ButtonSize::Md | ButtonSize::Lg => theme.sizes.sm,
    }
}

/// Corner radius of a button variant.
pub fn button_radius(theme: &Theme, variant: ButtonVariant) -> f32 {
    match variant {
        ButtonVariant::Pill => theme.radii.xl,
        _ if is_liquid_glass(theme) => theme.radii.xl,
        _ => theme.radii.sm,
    }
}

/// Elevation for a button: glass lensing for secondary/pill, accent glow for
/// primary, none for ghost or classic themes.
fn button_shadow(theme: &Theme, variant: ButtonVariant, state: ControlState) -> Vec<BoxShadow> {
    if !is_liquid_glass(theme) || state.disabled {
        return Vec::new();
    }
    match variant {
        ButtonVariant::Primary => {
            let a = theme.tokens.accent;
            vec![
                BoxShadow::new(px(0.), px(2.), alpha_rgba(a, 0.35).into())
                    .blur_radius(px(8.))
                    .spread_radius(px(-2.)),
                BoxShadow::new(
                    px(0.),
                    px(1.),
                    alpha_rgba(theme.tokens.glass_rim, 0.55).into(),
                )
                .blur_radius(px(1.))
                .inset(),
            ]
        }
        ButtonVariant::Secondary | ButtonVariant::Pill => glass_shadow(theme),
        ButtonVariant::Ghost => Vec::new(),
    }
}

fn apply_button_interaction(
    el: Stateful<Div>,
    theme: &Theme,
    colors: ButtonColors,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    if state.disabled {
        return el.opacity(colors.opacity).cursor_not_allowed();
    }
    let mut el = el
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(colors.hover_bg)
                .text_color(colors.hover_fg)
                .border_color(colors.hover_border)
        })
        .active(|style| {
            style
                .bg(colors.active_bg)
                .text_color(colors.active_fg)
                .border_color(colors.hover_border)
                .shadow(press_shadow(theme))
        });
    if let Some(handle) = focus {
        el = el.track_focus(handle).focus(|style| {
            style
                .border_color(colors.focus_ring)
                .shadow(focus_ring_shadow(theme))
        });
    }
    el
}

/// Text button with hover / active / focus / disabled states.
pub fn button(
    theme: &Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let colors = button_colors(theme, variant, state);
    let weight = if matches!(variant, ButtonVariant::Primary) || state.selected {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    };
    let el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(space::S1))
        .h(px(button_height(theme, size)))
        .px(px(button_padding_x(theme, size)))
        .rounded(px(button_radius(theme, variant)))
        .border_1()
        .border_color(colors.border)
        .bg(colors.bg)
        .text_size(px(button_font_size(theme, size)))
        .font_weight(weight)
        .text_color(colors.fg)
        .whitespace_nowrap()
        .shadow(button_shadow(theme, variant, state))
        .child(label.into());
    apply_button_interaction(el, theme, colors, state, focus)
}

/// Square icon button (28×28 at `Md`) with hover / active / focus / disabled.
pub fn icon_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    variant: ButtonVariant,
    size: ButtonSize,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let colors = button_colors(theme, variant, state);
    let side = button_height(theme, size);
    let el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(button_radius(theme, variant)))
        .border_1()
        .border_color(colors.border)
        .bg(colors.bg)
        .text_size(px(button_font_size(theme, size)))
        .text_color(colors.fg)
        .shadow(button_shadow(theme, variant, state))
        .child(icon);
    apply_button_interaction(el, theme, colors, state, focus)
}

/// Convenience wrapper around [`icon_button`] for a text glyph icon.
pub fn icon_button_glyph(
    theme: &Theme,
    id: impl Into<ElementId>,
    glyph: impl Into<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    icon_button(
        theme,
        id,
        div().child(glyph.into()),
        variant,
        size,
        state,
        focus,
    )
}

// ---------------------------------------------------------------------------
// Segmented control
// ---------------------------------------------------------------------------

/// Emitted when a segment is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentSelected(pub usize);

/// Height of a segment inside a 28 px segmented control.
pub fn segment_height(theme: &Theme) -> f32 {
    theme.layout.control - 2.0 * space::S0 - 2.0 * HAIRLINE
}

/// One segment of a segmented control.
pub fn segment(
    theme: &Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let clear = transparent(tokens.surface);
    let glass = is_liquid_glass(theme);
    let bg = if selected { tokens.selection } else { clear };
    let fg = if selected {
        tokens.selection_ink
    } else {
        tokens.ink2
    };
    let border = if selected {
        tokens.selection_border
    } else {
        clear
    };
    let weight = if selected {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    };
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(segment_height(theme)))
        .px(px(space::S3))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(theme.sizes.sm))
        .font_weight(weight)
        .text_color(fg)
        .whitespace_nowrap()
        .shadow(if selected {
            selection_shadow(theme)
        } else {
            Vec::new()
        })
        .child(label.into());
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el.cursor_pointer().hover(|style| {
            style
                .bg(if selected {
                    mix(tokens.selection, tokens.glass_rim, 0.35)
                } else if glass {
                    tokens.hover_glass
                } else {
                    tokens.hover
                })
                .text_color(if selected {
                    tokens.selection_ink
                } else {
                    tokens.ink
                })
        });
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

/// Grouped segmented control with a shared focus ring.
pub fn segmented_control(
    theme: &Theme,
    id: impl Into<ElementId>,
    labels: &[SharedString],
    selected: usize,
    state: ControlState,
    focus: Option<&FocusHandle>,
    on_select: impl Fn(&SegmentSelected, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let base: ElementId = id.into();
    let tokens = &theme.tokens;
    let on_select = Rc::new(on_select);
    let mut group = div()
        .id(base.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S0))
        .p(px(space::S0))
        .bg(if is_liquid_glass(theme) {
            tokens.glass
        } else {
            tokens.surface
        })
        .border_1()
        .border_color(if is_liquid_glass(theme) {
            tokens.glass_border
        } else {
            tokens.line_control
        })
        .rounded(px(if is_liquid_glass(theme) {
            theme.radii.xl
        } else {
            theme.radii.md
        }))
        .opacity(if state.disabled {
            DISABLED_OPACITY
        } else {
            1.0
        });
    if let Some(handle) = focus {
        group = group.track_focus(handle).focus(|style| {
            style
                .border_color(tokens.focus)
                .shadow(focus_ring_shadow(theme))
        });
    }
    for (index, label) in labels.iter().enumerate() {
        let is_selected = index == selected;
        let mut item = segment(
            theme,
            ElementId::NamedChild(Arc::new(base.clone()), format!("segment-{index}").into()),
            label.clone(),
            is_selected,
            ControlState {
                disabled: state.disabled,
                selected: is_selected,
            },
            None,
        );
        if !state.disabled {
            let callback = on_select.clone();
            item = item.on_click(move |_, window, cx| {
                callback(&SegmentSelected(index), window, cx);
            });
        }
        group = group.child(item);
    }
    group
}

// ---------------------------------------------------------------------------
// Switch & checkbox
// ---------------------------------------------------------------------------

/// Emitted when a switch is toggled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchToggled(pub bool);

/// Emitted when a checkbox is toggled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckboxToggled(pub bool);

/// Switch dimensions derived from `layout.control`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchMetrics {
    pub width: f32,
    pub height: f32,
    pub knob: f32,
    pub padding: f32,
}

pub fn switch_metrics(theme: &Theme) -> SwitchMetrics {
    let height = theme.layout.control - space::S1;
    let width = height * SWITCH_ASPECT;
    let knob = height - space::S1;
    let padding = (height - knob) / 2.0;
    SwitchMetrics {
        width,
        height,
        knob,
        padding,
    }
}

/// Toggle switch with an 80 ms knob transition (`durInstant`).
pub fn switch(
    theme: &Theme,
    id: impl Into<ElementId>,
    checked: bool,
    state: ControlState,
    focus: Option<&FocusHandle>,
    on_toggle: impl Fn(&SwitchToggled, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let base: ElementId = id.into();
    let tokens = &theme.tokens;
    let metrics = switch_metrics(theme);
    let track_bg = if checked {
        tokens.accent
    } else if is_liquid_glass(theme) {
        tokens.glass
    } else {
        tokens.line_control
    };
    let track_hover = if checked {
        mix(tokens.accent, tokens.accent_ink, HOVER_LIFT)
    } else if is_liquid_glass(theme) {
        mix(tokens.glass, tokens.glass_rim, 0.35)
    } else {
        tokens.line_strong
    };
    let knob_bg = if checked {
        tokens.accent_ink
    } else {
        tokens.raised
    };
    let start = metrics.padding;
    let end = metrics.width - metrics.knob - metrics.padding;
    let knob_left = if checked { end } else { start };
    let duration = motion_duration(theme, theme.motion.instant_ms);
    let knob = div()
        .absolute()
        .top(px(metrics.padding))
        .left(px(knob_left))
        .size(px(metrics.knob))
        .rounded(px(metrics.knob / 2.0))
        .bg(knob_bg)
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                px(1.),
                with_alpha(tokens.shadow, tokens.shadow.a * 0.55).into(),
            )
            .blur_radius(px(2.)),
        ])
        .with_animation(
            ElementId::NamedChild(Arc::new(base.clone()), "knob".into()),
            Animation::new(duration).with_easing(ease_standard),
            move |el, t| {
                let x = if checked {
                    start + (end - start) * t
                } else {
                    end + (start - end) * t
                };
                el.left(px(x))
            },
        );
    let mut el = div()
        .id(base)
        .relative()
        .w(px(metrics.width))
        .h(px(metrics.height))
        .rounded(px(metrics.height / 2.0))
        .bg(track_bg)
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                px(1.),
                with_alpha(tokens.pressed_shade, 0.55).into(),
            )
            .blur_radius(px(2.))
            .inset(),
        ])
        .child(knob)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        });
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el
            .cursor_pointer()
            .hover(|style| style.bg(track_hover))
            .on_click(move |_, window, cx| {
                on_toggle(&SwitchToggled(!checked), window, cx);
            });
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

fn checkbox_visual(theme: &Theme, checked: bool, indeterminate: bool, disabled: bool) -> Div {
    let tokens = &theme.tokens;
    let side = theme.sizes.xs + space::S0;
    let active = checked || indeterminate;
    let bg = if active {
        tokens.accent
    } else if is_liquid_glass(theme) {
        tokens.glass
    } else {
        tokens.raised
    };
    let border = if active {
        tokens.accent
    } else if is_liquid_glass(theme) {
        tokens.glass_border
    } else {
        tokens.line_control
    };
    let glyph = if indeterminate {
        "\u{2212}"
    } else if checked {
        "\u{2713}"
    } else {
        ""
    };
    let mut el = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .size(px(side))
        .flex_shrink_0()
        .rounded(px(theme.radii.xs))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(theme.sizes.xs))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.accent_ink)
        .child(glyph.to_owned());
    if disabled {
        el = el.opacity(DISABLED_OPACITY);
    }
    el
}

/// Checkbox (14×14) with hover / active / focus / disabled states.
pub fn checkbox(
    theme: &Theme,
    id: impl Into<ElementId>,
    checked: bool,
    indeterminate: bool,
    state: ControlState,
    focus: Option<&FocusHandle>,
    on_toggle: impl Fn(&CheckboxToggled, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(theme.radii.xs))
        .cursor_pointer()
        .child(checkbox_visual(
            theme,
            checked,
            indeterminate,
            state.disabled,
        ))
        .aria_toggled(if checked {
            Toggled::True
        } else if indeterminate {
            Toggled::Mixed
        } else {
            Toggled::False
        });
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el
            .hover(|style| style.border_color(tokens.ink3))
            .on_click(move |_, window, cx| {
                on_toggle(&CheckboxToggled(!checked), window, cx);
            });
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

/// Checkbox with an inline label; the whole row is clickable.
#[allow(clippy::too_many_arguments)]
pub fn checkbox_row(
    theme: &Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    indeterminate: bool,
    state: ControlState,
    focus: Option<&FocusHandle>,
    on_toggle: impl Fn(&CheckboxToggled, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .cursor_pointer()
        .child(checkbox_visual(
            theme,
            checked,
            indeterminate,
            state.disabled,
        ))
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .text_color(if state.disabled {
                    tokens.ink3
                } else {
                    tokens.ink
                })
                .child(label.into()),
        )
        .aria_toggled(if checked {
            Toggled::True
        } else if indeterminate {
            Toggled::Mixed
        } else {
            Toggled::False
        });
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el
            .hover(|style| style.text_color(tokens.ink))
            .on_click(move |_, window, cx| {
                on_toggle(&CheckboxToggled(!checked), window, cx);
            });
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

// ---------------------------------------------------------------------------
// Input container & form helpers
// ---------------------------------------------------------------------------

/// State flags for [`input_container`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputState {
    pub disabled: bool,
    pub error: bool,
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn error() -> Self {
        Self {
            disabled: false,
            error: true,
        }
    }

    pub fn disabled() -> Self {
        Self {
            disabled: true,
            error: false,
        }
    }
}

/// Styled container for a text input. Put the actual input element (for
/// example the application's IME-aware `TextInput`) inside as a child.
pub fn input_container(
    theme: &Theme,
    id: impl Into<ElementId>,
    state: InputState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let glass = is_liquid_glass(theme);
    let border = if state.error {
        tokens.err
    } else if glass {
        tokens.glass_border
    } else {
        tokens.line_control
    };
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .h(px(theme.layout.control))
        .px(px(space::S2))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(border)
        .bg(if state.disabled {
            tokens.surface
        } else if glass {
            tokens.glass
        } else {
            tokens.raised
        })
        .text_size(px(theme.sizes.sm))
        .text_color(if state.disabled {
            tokens.ink3
        } else {
            tokens.ink
        })
        .overflow_hidden();
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el.hover(|style| {
            style.border_color(if state.error {
                tokens.err
            } else if glass {
                tokens.glass_rim
            } else {
                tokens.ink3
            })
        });
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(if state.error {
                        tokens.err
                    } else {
                        tokens.focus_ring
                    })
                    .shadow(soft_focus_ring(theme))
            });
        }
    }
    el
}

/// Placeholder text for an input container.
pub fn input_placeholder(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme.sizes.sm))
        .text_color(theme.tokens.ink3)
        .child(text.into())
}

/// Form field label (12 px `ink2`).
pub fn field_label(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme.sizes.xs))
        .text_color(theme.tokens.ink2)
        .child(text.into())
}

/// Form field error text (12 px `err`).
pub fn field_error(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme.sizes.xs))
        .text_color(theme.tokens.err)
        .child(text.into())
}

/// Form field hint text (12 px `ink3`).
pub fn field_help(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme.sizes.xs))
        .text_color(theme.tokens.ink3)
        .child(text.into())
}

// ---------------------------------------------------------------------------
// Keyboard caps & tooltips
// ---------------------------------------------------------------------------

/// Height of a `kbd` cap (18 px per design brief §7).
pub fn kbd_height(theme: &Theme) -> f32 {
    theme.sizes.xs + space::S1 + space::S0
}

/// Keyboard shortcut cap (`kbd`).
pub fn kbd(theme: &Theme, keys: impl Into<SharedString>) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(kbd_height(theme)))
        .px(px(space::S1))
        .rounded(px(theme.radii.xs))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .shadow(vec![
            BoxShadow::new(px(0.), px(space::PX), tokens.line_strong.into()).inset(),
        ])
        .font_family(theme.fonts.mono.clone())
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2)
        .whitespace_nowrap()
        .child(keys.into())
}

/// A sequence of keyboard caps joined by `+`.
pub fn kbd_combo(theme: &Theme, keys: &[&str]) -> Div {
    let mut row = div().flex().flex_row().items_center().gap(px(space::S1));
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            row = row.child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(theme.tokens.ink3)
                    .child("+"),
            );
        }
        row = row.child(kbd(theme, (*key).to_owned()));
    }
    row
}

/// Tooltip bubble view used by GPUI's `.tooltip(...)` builder.
pub struct TooltipView {
    theme: Theme,
    text: SharedString,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        tooltip_bubble(&self.theme, self.text.clone())
    }
}

/// Standalone tooltip bubble element.
pub fn tooltip_bubble(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let tokens = &theme.tokens;
    div()
        .max_w(px(theme.layout.menu_width))
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(theme.radii.sm))
        .bg(tokens.overlay)
        .border_1()
        .border_color(tokens.line)
        .shadow(panel_shadow(theme))
        .text_size(px(theme.sizes.xs))
        .line_height(relative(1.35))
        .text_color(tokens.ink)
        .child(text.into())
}

/// Builds a GPUI tooltip callback for `.tooltip(widgets::tooltip(&theme, "…"))`.
pub fn tooltip(
    theme: &Theme,
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let theme = theme.clone();
    let text = text.into();
    move |_window, cx| {
        let theme = theme.clone();
        let text = text.clone();
        cx.new(|_cx| TooltipView { theme, text }).into()
    }
}

// ---------------------------------------------------------------------------
// Modal scrim & panel
// ---------------------------------------------------------------------------

/// Full-window modal scrim (`scrim` token) that blocks pointer events behind it.
pub fn scrim(theme: &Theme, id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .bg(theme.tokens.scrim)
        .occlude()
}

/// Modal dialog surface (`overlay` + hairline border + soft shadow).
pub fn modal_panel(theme: &Theme, id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .bg(theme.tokens.overlay)
        .border_1()
        .border_color(theme.tokens.line)
        .rounded(px(theme.radii.lg))
        .shadow(panel_shadow(theme))
        .overflow_hidden()
}

/// Modal header with title and optional subtitle.
pub fn modal_header(theme: &Theme, title: impl Into<SharedString>, subtitle: Option<&str>) -> Div {
    let tokens = &theme.tokens;
    let mut text = div().flex().flex_col().gap(px(space::S0)).child(
        div()
            .text_size(px(theme.sizes.md))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens.ink)
            .child(title.into()),
    );
    if let Some(subtitle) = subtitle {
        text = text.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(subtitle.to_owned()),
        );
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .px(px(space::S4))
        .py(px(space::S3))
        .border_b_1()
        .border_color(tokens.line)
        .child(text)
}

/// Modal footer row (right-aligned actions).
pub fn modal_footer(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(space::S2))
        .px(px(space::S4))
        .py(px(space::S3))
        .border_t_1()
        .border_color(theme.tokens.line)
        .bg(theme.tokens.surface)
}

// ---------------------------------------------------------------------------
// Toast
// ---------------------------------------------------------------------------

/// Toast status tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Ok,
    Warn,
    Err,
}

impl ToastTone {
    pub fn tone(self) -> Tone {
        match self {
            ToastTone::Info => Tone::Info,
            ToastTone::Ok => Tone::Ok,
            ToastTone::Warn => Tone::Warn,
            ToastTone::Err => Tone::Err,
        }
    }

    pub fn color(self, tokens: &ThemeTokens) -> Rgba {
        self.tone().color(tokens)
    }
}

fn toast_base(
    theme: &Theme,
    id: ElementId,
    message: SharedString,
    tone: ToastTone,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .min_h(px(theme.layout.control))
        .px(px(space::S3))
        .py(px(space::S2))
        .rounded(px(theme.radii.md))
        .bg(tokens.overlay)
        .border_1()
        .border_color(tokens.line)
        .shadow(panel_shadow(theme))
        .child(status_dot(theme, tone.tone(), space::S2))
        .child(
            div()
                .flex_1()
                .text_size(px(theme.sizes.sm))
                .text_color(tokens.ink)
                .child(message),
        )
}

fn animate_toast(theme: &Theme, id: ElementId, el: Stateful<Div>) -> impl IntoElement {
    let duration = motion_duration(theme, theme.motion.base_ms);
    let anim_id = ElementId::NamedChild(Arc::new(id), "enter".into());
    el.with_animation(
        anim_id,
        Animation::new(duration).with_easing(ease_standard),
        |el, t| el.opacity(t).mt(px(space::S1 * (1.0 - t))),
    )
}

/// Toast with status dot and message (no action button).
pub fn toast(
    theme: &Theme,
    id: impl Into<ElementId>,
    message: impl Into<SharedString>,
    tone: ToastTone,
) -> impl IntoElement {
    let id = id.into();
    let el = toast_base(theme, id.clone(), message.into(), tone);
    animate_toast(theme, id, el)
}

/// Toast with an optional action (e.g. Undo) and a dismiss button.
pub fn toast_with_action(
    theme: &Theme,
    id: impl Into<ElementId>,
    message: impl Into<SharedString>,
    tone: ToastTone,
    action_label: impl Into<SharedString>,
    on_action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let tokens = &theme.tokens;
    let action = button(
        theme,
        ElementId::NamedChild(Arc::new(id.clone()), "action".into()),
        action_label,
        ButtonVariant::Ghost,
        ButtonSize::Sm,
        ControlState::new(),
        None,
    )
    .on_click(on_action);
    let dismiss = icon_button_glyph(
        theme,
        ElementId::NamedChild(Arc::new(id.clone()), "dismiss".into()),
        "\u{00d7}",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
        ControlState::new(),
        None,
    )
    .text_color(tokens.ink3)
    .on_click(on_dismiss);
    let el = toast_base(theme, id.clone(), message.into(), tone)
        .child(action)
        .child(dismiss);
    animate_toast(theme, id, el)
}

/// Toast with only a dismiss button.
pub fn toast_with_dismiss(
    theme: &Theme,
    id: impl Into<ElementId>,
    message: impl Into<SharedString>,
    tone: ToastTone,
    on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let tokens = &theme.tokens;
    let dismiss = icon_button_glyph(
        theme,
        ElementId::NamedChild(Arc::new(id.clone()), "dismiss".into()),
        "\u{00d7}",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
        ControlState::new(),
        None,
    )
    .text_color(tokens.ink3)
    .on_click(on_dismiss);
    let el = toast_base(theme, id.clone(), message.into(), tone).child(dismiss);
    animate_toast(theme, id, el)
}

// ---------------------------------------------------------------------------
// Tabs
// ---------------------------------------------------------------------------

/// One tab descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabItem {
    pub label: SharedString,
    pub dirty: bool,
}

impl TabItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            dirty: false,
        }
    }

    pub fn dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }
}

/// Emitted when a tab is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabSelected(pub usize);

/// Single tab (34 px high, 2 px accent top bar when active, dirty dot).
pub fn tab(
    theme: &Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    dirty: bool,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let clear = transparent(tokens.surface);
    let bg = if active { tokens.selection } else { clear };
    let fg = if active {
        tokens.selection_ink
    } else {
        tokens.ink2
    };
    let top = if active { tokens.accent } else { clear };
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .h(px(theme.layout.tabbar))
        .px(px(space::S3))
        .bg(bg)
        .border_t_2()
        .border_color(top)
        .text_size(px(theme.sizes.sm))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(fg)
        .whitespace_nowrap()
        .child(label.into());
    if dirty {
        el = el.child(
            div()
                .size(px(space::S1 + space::S0))
                .rounded(px(space::S1))
                .bg(tokens.accent),
        );
    }
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(if active {
                        mix(tokens.selection, tokens.glass_rim, 0.35)
                    } else if is_liquid_glass(theme) {
                        tokens.hover_glass
                    } else {
                        tokens.hover
                    })
                    .text_color(if active {
                        tokens.selection_ink
                    } else {
                        tokens.ink
                    })
            })
            .active(|style| style.bg(mix(tokens.selection, tokens.pressed_shade, 0.35)));
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

/// Tab strip with click selection.
pub fn tabs(
    theme: &Theme,
    id: impl Into<ElementId>,
    items: &[TabItem],
    active: usize,
    state: ControlState,
    on_select: impl Fn(&TabSelected, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let base: ElementId = id.into();
    let tokens = &theme.tokens;
    let on_select = Rc::new(on_select);
    let mut strip = div()
        .id(base.clone())
        .flex()
        .flex_row()
        .items_end()
        .h(px(theme.layout.tabbar))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line);
    for (index, item) in items.iter().enumerate() {
        let is_active = index == active;
        let mut el = tab(
            theme,
            ElementId::named_usize("tab", index),
            item.label.clone(),
            is_active,
            item.dirty,
            ControlState {
                disabled: state.disabled,
                selected: is_active,
            },
            None,
        );
        if !state.disabled {
            let callback = on_select.clone();
            el = el.on_click(move |_, window, cx| {
                callback(&TabSelected(index), window, cx);
            });
        }
        strip = strip.child(el);
    }
    strip
}

// ---------------------------------------------------------------------------
// List rows, badges, empty states
// ---------------------------------------------------------------------------

/// List row (28 px high) with selected accent bar and hover/active/focus states.
pub fn list_row(
    theme: &Theme,
    id: impl Into<ElementId>,
    state: ControlState,
    focus: Option<&FocusHandle>,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let clear = transparent(tokens.surface);
    let mut el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .h(px(theme.layout.row))
        .px(px(space::S3))
        .bg(if state.selected {
            tokens.selection
        } else {
            clear
        })
        .border_l_2()
        .border_color(if state.selected {
            tokens.selection_border
        } else {
            clear
        })
        .text_size(px(theme.sizes.sm))
        .text_color(if state.disabled {
            tokens.ink3
        } else if state.selected {
            tokens.selection_ink
        } else {
            tokens.ink
        });
    if state.disabled {
        el = el.opacity(DISABLED_OPACITY).cursor_not_allowed();
    } else {
        el = el
            .cursor_pointer()
            .hover(|style| {
                style.bg(if state.selected {
                    mix(tokens.selection, tokens.glass_rim, 0.35)
                } else if is_liquid_glass(theme) {
                    tokens.hover_glass
                } else {
                    tokens.hover
                })
            })
            .active(|style| style.bg(mix(tokens.selection, tokens.pressed_shade, 0.35)));
        if let Some(handle) = focus {
            el = el.track_focus(handle).focus(|style| {
                style
                    .border_color(tokens.focus)
                    .shadow(focus_ring_shadow(theme))
            });
        }
    }
    el
}

/// Small neutral tag (22 px high, `raised` + `line` border + `ink2`).
pub fn badge(theme: &Theme, label: impl Into<SharedString>) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(theme.layout.control - space::S1 - space::S0))
        .px(px(space::S2))
        .rounded(px(theme.radii.xs))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2)
        .whitespace_nowrap()
        .child(label.into())
}

/// Status tag: coloured dot + `ink` text on `surface` (never colour alone).
pub fn status_badge(theme: &Theme, label: impl Into<SharedString>, tone: Tone) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .h(px(theme.layout.control - space::S1 - space::S0))
        .px(px(space::S2))
        .rounded(px(theme.radii.xs))
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink)
        .whitespace_nowrap()
        .child(status_dot(theme, tone, space::S1 + space::S0))
        .child(label.into())
}

/// Small filled status dot.
pub fn status_dot(theme: &Theme, tone: Tone, size: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(size / 2.0))
        .bg(tone.color(&theme.tokens))
}

/// Hairline divider.
pub fn divider(theme: &Theme) -> Div {
    div().w_full().h(px(HAIRLINE)).bg(theme.tokens.line)
}

/// Panel / section header (32 px high) with title and optional mono meta.
pub fn section_header(theme: &Theme, title: impl Into<SharedString>, meta: Option<&str>) -> Div {
    let tokens = &theme.tokens;
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .h(px(theme.layout.panel_header))
        .px(px(space::S3))
        .border_b_1()
        .border_color(tokens.line)
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .truncate()
                .child(title.into()),
        );
    if let Some(meta) = meta {
        row = row.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .whitespace_nowrap()
                .child(meta.to_owned()),
        );
    }
    row
}

/// Centered empty state with optional icon and hint.
pub fn empty_state(theme: &Theme, title: impl Into<SharedString>, hint: Option<&str>) -> Div {
    let tokens = &theme.tokens;
    let mut el = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S2))
        .p(px(space::S6))
        .text_center()
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.ink2)
                .child(title.into()),
        );
    if let Some(hint) = hint {
        el = el.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(hint.to_owned()),
        );
    }
    el
}

/// Empty state with a leading icon element.
pub fn empty_state_with_icon(
    theme: &Theme,
    icon: impl IntoElement,
    title: impl Into<SharedString>,
    hint: Option<&str>,
) -> Div {
    let tokens = &theme.tokens;
    let mut el = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S2))
        .p(px(space::S6))
        .text_center()
        .child(div().text_color(tokens.ink3).child(icon))
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.ink2)
                .child(title.into()),
        );
    if let Some(hint) = hint {
        el = el.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(hint.to_owned()),
        );
    }
    el
}

/// Convenience: an empty state whose icon is a text glyph.
pub fn empty_state_glyph(
    theme: &Theme,
    glyph: impl Into<SharedString>,
    title: impl Into<SharedString>,
    hint: Option<&str>,
) -> Div {
    empty_state_with_icon(
        theme,
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.lg))
            .child(glyph.into()),
        title,
        hint,
    )
}

/// Default labels for widgets that need text (all from the i18n table).
pub fn default_dismiss_label(lang: Language) -> &'static str {
    t(lang, "toast.dismiss")
}

/// Optional icon element helper so callers can pass `None` without type hints.
pub fn optional_icon(icon: Option<impl IntoElement>) -> Option<AnyElement> {
    icon.map(IntoElement::into_any_element)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{ThemeId, theme_spec};

    fn theme(id: ThemeId) -> Theme {
        Theme::from_id(id)
    }

    #[test]
    fn button_colors_follow_theme_tokens() {
        let t = theme(ThemeId::Inkline);
        let primary = button_colors(&t, ButtonVariant::Primary, ControlState::new());
        assert_eq!(primary.bg, t.tokens.accent);
        assert_eq!(primary.fg, t.tokens.accent_ink);
        assert_eq!(primary.border, t.tokens.accent);
        assert_eq!(primary.opacity, 1.0);
        assert_ne!(primary.hover_bg, primary.bg);
        assert_ne!(primary.active_bg, primary.hover_bg);

        let secondary = button_colors(&t, ButtonVariant::Secondary, ControlState::new());
        assert_eq!(secondary.bg, t.tokens.raised);
        assert_eq!(secondary.fg, t.tokens.ink);
        assert_eq!(secondary.border, t.tokens.line_control);
        assert_eq!(secondary.hover_bg, t.tokens.hover);
        assert_eq!(secondary.active_bg, t.tokens.active);

        let ghost = button_colors(&t, ButtonVariant::Ghost, ControlState::new());
        assert_eq!(ghost.bg.a, 0.0);
        assert_eq!(ghost.fg, t.tokens.ink2);
        assert_eq!(ghost.hover_bg, t.tokens.hover);

        let pill = button_colors(&t, ButtonVariant::Pill, ControlState::selected());
        assert_eq!(pill.bg, t.tokens.selection);
        assert_eq!(pill.fg, t.tokens.selection_ink);
        assert_eq!(pill.border, t.tokens.selection_border);

        let disabled = button_colors(&t, ButtonVariant::Primary, ControlState::disabled());
        assert_eq!(disabled.opacity, DISABLED_OPACITY);
        assert_eq!(disabled.bg, t.tokens.accent);
    }

    #[test]
    fn button_sizes_derive_from_control_token() {
        let t = theme(ThemeId::ClearLight);
        assert_eq!(button_height(&t, ButtonSize::Md), t.layout.control);
        assert_eq!(
            button_height(&t, ButtonSize::Sm),
            t.layout.control - space::S1
        );
        assert_eq!(
            button_height(&t, ButtonSize::Lg),
            t.layout.control + space::S2
        );
        assert!(button_padding_x(&t, ButtonSize::Sm) < button_padding_x(&t, ButtonSize::Lg));
        assert_eq!(button_radius(&t, ButtonVariant::Pill), t.radii.xl);
        assert_eq!(button_radius(&t, ButtonVariant::Primary), t.radii.xl);
        let classic = theme(ThemeId::Inkline);
        assert_eq!(
            button_radius(&classic, ButtonVariant::Primary),
            classic.radii.sm
        );
    }

    #[test]
    fn panel_variants_use_glass_and_surface_tokens() {
        for id in ThemeId::ALL {
            let t = theme(id);
            let glass = panel_colors(&t, PanelVariant::Glass);
            assert_eq!(glass.bg, t.tokens.glass);
            assert_eq!(glass.border, t.tokens.glass_border);
            let strong = panel_colors(&t, PanelVariant::GlassStrong);
            assert_eq!(strong.bg, t.tokens.glass_strong);
            let card = panel_colors(&t, PanelVariant::Card);
            assert_eq!(card.bg, t.tokens.raised);
            assert_eq!(card.border, t.tokens.line);
            let overlay = panel_colors(&t, PanelVariant::Overlay);
            assert_eq!(overlay.bg, t.tokens.overlay);
        }
    }

    #[test]
    fn tone_colors_map_to_status_tokens() {
        let t = theme(ThemeId::Graphite);
        assert_eq!(Tone::Neutral.color(&t.tokens), t.tokens.ink3);
        assert_eq!(Tone::Info.color(&t.tokens), t.tokens.info);
        assert_eq!(Tone::Ok.color(&t.tokens), t.tokens.ok);
        assert_eq!(Tone::Warn.color(&t.tokens), t.tokens.warn);
        assert_eq!(Tone::Err.color(&t.tokens), t.tokens.err);
        assert_eq!(ToastTone::Warn.color(&t.tokens), t.tokens.warn);
    }

    #[test]
    fn color_helpers_are_token_preserving() {
        let t = theme(ThemeId::Blueprint);
        let c = t.tokens.accent;
        let half = with_alpha(c, 0.5);
        assert_eq!(half.r, c.r);
        assert_eq!(half.g, c.g);
        assert_eq!(half.b, c.b);
        assert_eq!(half.a, 0.5);
        assert_eq!(transparent(c).a, 0.0);
        assert_eq!(mix(c, c, 0.5), c);
        let mid = mix(c, t.tokens.accent_ink, 0.5);
        assert!((mid.r - (c.r + t.tokens.accent_ink.r) * 0.5).abs() < 1e-6);
    }

    #[test]
    fn ease_standard_is_bounded_and_monotonic() {
        assert_eq!(ease_standard(0.0), 0.0);
        assert_eq!(ease_standard(1.0), 1.0);
        assert_eq!(ease_standard(-1.0), 0.0);
        assert_eq!(ease_standard(2.0), 1.0);
        let mut prev = 0.0;
        for step in 1..=20 {
            let v = ease_standard(step as f32 / 20.0);
            assert!(v >= prev, "ease_standard must be monotonic");
            assert!((0.0..=1.0).contains(&v));
            prev = v;
        }
        // easeStandard starts fast: at 50 % time it is well past 50 % progress.
        assert!(ease_standard(0.5) > 0.5);
    }

    #[test]
    fn switch_and_segment_metrics_are_token_derived() {
        let t = theme(ThemeId::ClearDark);
        let m = switch_metrics(&t);
        assert_eq!(m.height, t.layout.control - space::S1);
        assert_eq!(m.width, m.height * SWITCH_ASPECT);
        assert_eq!(m.knob, m.height - space::S1);
        assert_eq!(m.padding * 2.0 + m.knob, m.height);
        assert_eq!(
            segment_height(&t) + 2.0 * space::S0 + 2.0 * HAIRLINE,
            t.layout.control
        );
        assert_eq!(kbd_height(&t), t.sizes.xs + space::S1 + space::S0);
    }

    #[test]
    fn control_state_builders() {
        let s = ControlState::new().with_disabled(true).with_selected(true);
        assert!(s.disabled);
        assert!(s.selected);
        assert!(ControlState::disabled().disabled);
        assert!(ControlState::selected().selected);
    }

    #[test]
    fn focus_ring_uses_focus_token() {
        let t = theme(ThemeId::Phosphor);
        let ring = focus_ring_shadow(&t);
        assert_eq!(ring.len(), 2);
        assert_eq!(ring[0].color, Hsla::from(t.tokens.focus_ring));
        assert_eq!(ring[0].spread_radius, px(space::S0));
        let soft = soft_focus_ring(&t);
        assert_eq!(soft[0].color, Hsla::from(t.tokens.focus_ring));
    }

    #[test]
    fn default_labels_come_from_i18n() {
        assert_eq!(
            default_dismiss_label(Language::Zh),
            t(Language::Zh, "toast.dismiss")
        );
        assert_eq!(
            default_dismiss_label(Language::En),
            t(Language::En, "toast.dismiss")
        );
        // Sanity: all themes expose glass tokens (frosted surfaces).
        for id in ThemeId::ALL {
            let spec = theme_spec(id);
            assert!(spec.tokens.glass.a > 0.0 && spec.tokens.glass.a <= 1.0);
        }
    }
}
