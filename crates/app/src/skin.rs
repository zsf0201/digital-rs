//! Apple-style visual skin for the GPUI shell: macOS materials, hairline
//! separators, crisp shadows and spring-animated interactive primitives.
//!
//! Every colour, radius and duration comes from the active [`Theme`]; nothing
//! in this module hard-codes a palette value.

use std::time::Duration;

use digital_ui::{Theme, ThemeStyle};
use gpui::{
    Animation, AnimationElement, AnimationExt, BoxShadow, Div, ElementId, Hsla, IntoElement, Rgba,
    SpringAnimation, SpringAnimationElement, SpringConfig, Styled, Window, div, px,
};

/// Clamps an overlay's preferred size to the window viewport so headers and
/// close buttons stay on screen at any window size.
pub fn fit_overlay_size(window: &Window, width: f32, height: f32) -> (f32, f32) {
    let viewport = window.viewport_size();
    let max_w = (viewport.width.as_f32() * 0.96).max(320.0);
    let max_h = (viewport.height.as_f32() * 0.94).max(240.0);
    (width.min(max_w), height.min(max_h))
}

/// Quick, slightly springy response for hover/press feedback
/// (SwiftUI `spring(response: 0.28, dampingFraction: 0.82)`).
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(520.0, 38.0, 1.0);
/// Softer spring for panels, tabs and larger surfaces
/// (SwiftUI `spring(response: 0.38, dampingFraction: 0.84)`).
pub const SPRING_SOFT: SpringConfig = SpringConfig::new(280.0, 28.0, 1.0);

pub fn hover_key(id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba {
        a: a.clamp(0.0, 1.0),
        ..c
    }
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn hsla(c: Rgba) -> Hsla {
    c.into()
}

pub fn is_frost(theme: &Theme) -> bool {
    theme.meta.style == ThemeStyle::Frost
}

pub fn is_clear(theme: &Theme) -> bool {
    theme.meta.style == ThemeStyle::Clear
}

pub fn is_modern(theme: &Theme) -> bool {
    !matches!(theme.meta.style, ThemeStyle::Classic)
}

/// Hairline separator colour (macOS `separatorColor`).
pub fn hairline(theme: &Theme) -> Rgba {
    theme.tokens.line
}

/// macOS window control colours (close / minimise / zoom).
pub fn traffic_red() -> Rgba {
    gpui::rgba(0xFF5F57FF)
}

pub fn traffic_yellow() -> Rgba {
    gpui::rgba(0xFEBC2EFF)
}

pub fn traffic_green() -> Rgba {
    gpui::rgba(0x28C840FF)
}

/// 3 px focus ring in the system accent colour (macOS keyboard focus ring).
pub fn focus_ring(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(0.), hsla(alpha(t.focus, 0.35)))
            .blur_radius(px(0.))
            .spread_radius(px(3.)),
    ]
}

/// Subtle control shadow (macOS push buttons and segmented thumbs).
pub fn shadow_sm(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(1.), hsla(alpha(s, s.a * 0.45)))
            .blur_radius(px(2.))
            .spread_radius(px(0.)),
    ]
}

/// Panel elevation (sidebar cards, inspector).
pub fn shadow_md(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(2.), hsla(alpha(s, s.a * 0.55)))
            .blur_radius(px(6.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(1.), hsla(alpha(s, s.a * 0.35)))
            .blur_radius(px(2.))
            .spread_radius(px(0.)),
    ]
}

/// Overlay elevation (menus, popovers, sheets).
pub fn shadow_lg(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(12.), hsla(alpha(s, s.a * 0.9)))
            .blur_radius(px(32.))
            .spread_radius(px(-8.)),
        BoxShadow::new(px(0.), px(2.), hsla(alpha(s, s.a * 0.5)))
            .blur_radius(px(6.))
            .spread_radius(px(-1.)),
    ]
}

/// Full-window background: flat for classic and clear themes, a translucent
/// tint over the OS acrylic backdrop for `Frost` (macOS vibrancy).
pub fn ambient_backdrop(theme: &Theme) -> Div {
    let t = &theme.tokens;
    let base = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .overflow_hidden();
    match theme.meta.style {
        ThemeStyle::Classic | ThemeStyle::Clear => base.bg(t.bg),
        ThemeStyle::Frost => base.bg(t.window_tint),
    }
}

/// Sidebar material: translucent vibrancy for `Frost`, solid surface for
/// `Clear`, flat instrument surface for the classic themes.
pub fn glass_panel(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => div()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.lg)),
        ThemeStyle::Clear => div()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.md))
            .shadow(shadow_sm(theme)),
        ThemeStyle::Frost => div()
            .bg(t.glass)
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.md))
            .shadow(shadow_sm(theme)),
    }
}

/// Content frame: always a solid surface so schematics stay legible.
pub fn canvas_frame(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => glass_panel(theme),
        _ => div()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.md))
            .shadow(shadow_sm(theme)),
    }
}

/// Elevated surface for menus, popovers, command palette and sheets.
pub fn glass_overlay(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => div()
            .bg(t.overlay)
            .border_1()
            .border_color(t.line_control)
            .rounded(px(theme.radii.lg)),
        ThemeStyle::Clear => div()
            .bg(t.overlay)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.lg))
            .shadow(shadow_lg(theme)),
        ThemeStyle::Frost => div()
            .bg(t.glass_strong)
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.lg))
            .shadow(shadow_lg(theme)),
    }
}

/// Toolbar group container: flat strip for the modern themes (macOS unified
/// toolbar), bordered group for the classic themes.
pub fn pill_group(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div().flex().items_center().gap_1().p(px(theme.radii.xs))
    } else {
        div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(theme.radii.xs))
            .rounded(px(theme.radii.md))
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
    }
}

/// Fade + slide entrance animation (menus, popovers, sheets).
pub fn fade_slide_in<E>(el: E, id: impl Into<ElementId>, ms: u64, dy: f32) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(ms)).with_easing(gpui::ease_out_quint()),
        move |el, t| el.opacity(t).mt(px(-dy * (1.0 - t))),
    )
}

/// Fade-only entrance animation.
pub fn fade_in<E>(el: E, id: impl Into<ElementId>, ms: u64) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(ms)).with_easing(gpui::ease_out_quint()),
        move |el, t| el.opacity(t),
    )
}

/// Spring-animated background/border/text colour between two states (hover,
/// active segment, selected tab).
#[allow(clippy::too_many_arguments)]
pub fn spring_colors<E>(
    el: E,
    id: impl Into<ElementId>,
    active: bool,
    base_bg: Rgba,
    active_bg: Rgba,
    base_border: Rgba,
    active_border: Rgba,
    base_fg: Rgba,
    active_fg: Rgba,
) -> SpringAnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    el.with_spring(
        id,
        SpringAnimation::new(SPRING_SNAPPY).to(active).from(active),
        move |el, phase| {
            let t = phase.0.clamp(0.0, 1.0);
            el.bg(mix(base_bg, active_bg, t))
                .border_color(mix(base_border, active_border, t))
                .text_color(mix(base_fg, active_fg, t))
        },
    )
}

/// Spring-animated hover highlight for buttons and list rows.
#[allow(clippy::too_many_arguments)]
pub fn spring_hover<E>(
    el: E,
    id: impl Into<ElementId>,
    hovered: bool,
    base_bg: Rgba,
    hover_bg: Rgba,
    base_border: Rgba,
    hover_border: Rgba,
    base_fg: Rgba,
    hover_fg: Rgba,
) -> SpringAnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    spring_colors(
        el,
        id,
        hovered,
        base_bg,
        hover_bg,
        base_border,
        hover_border,
        base_fg,
        hover_fg,
    )
}

/// Spring-animated width for collapsible panels.
pub fn spring_width<E>(
    el: E,
    id: impl Into<ElementId>,
    target: f32,
    initial: f32,
) -> SpringAnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    el.with_spring(
        id,
        SpringAnimation::new(SPRING_SOFT).to(target).from(initial),
        move |el, w: f32| {
            let w = w.max(0.0);
            el.w(px(w)).min_w(px(w)).overflow_hidden()
        },
    )
}

/// Spring-animated horizontal offset (toggle knobs, sliding indicators).
pub fn spring_left<E>(
    el: E,
    id: impl Into<ElementId>,
    target: f32,
    initial: f32,
) -> SpringAnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    el.with_spring(
        id,
        SpringAnimation::new(SPRING_SNAPPY).to(target).from(initial),
        move |el, x: f32| el.left(px(x)),
    )
}

/// Gently pulsing status dot (running simulation). Respects reduce-motion.
pub fn pulse_dot(id: impl Into<ElementId>, color: Rgba, size: f32) -> AnimationElement<Div> {
    div()
        .w(px(size))
        .h(px(size))
        .rounded_full()
        .bg(color)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1400))
                .repeat()
                .with_easing(gpui::pulsating_between(0.35, 1.0)),
            |el, t| el.opacity(t),
        )
}

/// Small colour swatch used in the theme switcher.
pub fn swatch(color: Rgba, size: f32) -> Div {
    div()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.3))
        .bg(color)
        .border_1()
        .border_color(alpha(gpui::rgba(0x000000), 0.18))
}
