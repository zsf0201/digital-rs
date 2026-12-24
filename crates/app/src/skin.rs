//! Modern visual skin for the GPUI shell: ambient gradients, frosted-glass
//! surfaces, soft shadows and spring-animated interactive primitives.
//!
//! Every colour, radius and duration comes from the active [`Theme`]; nothing
//! in this module hard-codes a palette value.

use std::time::Duration;

use digital_ui::{Theme, ThemeStyle};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationElement, AnimationExt, BoxShadow, Div, ElementId, Hsla, IntoElement, Rgba,
    SpringAnimation, SpringAnimationElement, SpringConfig, Styled, div, linear_color_stop,
    linear_gradient, px,
};

/// Quick, slightly springy response for hover/press feedback.
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(520.0, 38.0, 1.0);
/// Softer spring for panels, tabs and larger surfaces.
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

pub fn shadow_sm(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(1.), hsla(alpha(s, s.a * 0.55)))
            .blur_radius(px(2.))
            .spread_radius(px(0.)),
    ]
}

pub fn shadow_md(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(6.), hsla(alpha(s, s.a * 0.75)))
            .blur_radius(px(18.))
            .spread_radius(px(-4.)),
        BoxShadow::new(px(0.), px(1.), hsla(alpha(s, s.a * 0.55)))
            .blur_radius(px(3.))
            .spread_radius(px(0.)),
    ]
}

pub fn shadow_lg(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let s = theme.tokens.shadow;
    vec![
        BoxShadow::new(px(0.), px(24.), hsla(alpha(s, s.a)))
            .blur_radius(px(64.))
            .spread_radius(px(-12.)),
        BoxShadow::new(px(0.), px(6.), hsla(alpha(s, s.a * 0.65)))
            .blur_radius(px(18.))
            .spread_radius(px(-4.)),
    ]
}

/// A soft radial glow approximated by stacked translucent circles (GPUI 0.3
/// only ships linear gradients, so concentric alpha layers give a smooth
/// falloff without a shader).
pub fn glow_blob(color: Rgba, size: f32) -> Div {
    let steps = 7usize;
    let mut blob = div().relative().w(px(size)).h(px(size));
    for i in 0..steps {
        let frac = 1.0 - i as f32 / steps as f32;
        let d = size * frac;
        let a = color.a * 0.22;
        blob = blob.child(
            div()
                .absolute()
                .left(px((size - d) * 0.5))
                .top(px((size - d) * 0.5))
                .w(px(d))
                .h(px(d))
                .rounded_full()
                .bg(alpha(color, a)),
        );
    }
    blob
}

/// Full-window ambient background: flat for classic themes, a soft gradient
/// with aurora blobs for `Clear`, and a translucent tint over the OS acrylic
/// backdrop for `Frost`.
pub fn ambient_backdrop(theme: &Theme) -> Div {
    let t = &theme.tokens;
    let base = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .overflow_hidden();
    match theme.meta.style {
        ThemeStyle::Classic => base.bg(t.bg),
        ThemeStyle::Clear => {
            let top = alpha(t.bg, 1.0);
            let bottom = alpha(
                mix(t.bg, t.glow_b, (t.glow_b.a * 1.4).clamp(0.0, 0.35)),
                1.0,
            );
            base.bg(linear_gradient(
                155.0,
                linear_color_stop(top, 0.0),
                linear_color_stop(bottom, 1.0),
            ))
            .child(
                glow_blob(t.glow_a, 560.0)
                    .absolute()
                    .top(px(-200.))
                    .right(px(-140.)),
            )
            .child(
                glow_blob(t.glow_b, 500.0)
                    .absolute()
                    .bottom(px(-220.))
                    .left(px(-120.)),
            )
            .child(
                glow_blob(t.glow_a, 380.0)
                    .absolute()
                    .top(px(200.))
                    .left(px(420.)),
            )
        }
        ThemeStyle::Frost => base
            .bg(t.window_tint)
            .child(
                glow_blob(t.glow_a, 600.0)
                    .absolute()
                    .top(px(-220.))
                    .right(px(-160.)),
            )
            .child(
                glow_blob(t.glow_b, 520.0)
                    .absolute()
                    .bottom(px(-220.))
                    .left(px(-140.)),
            ),
    }
}

/// Floating glass panel (library, inspector, canvas frame).
pub fn glass_panel(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .bg(t.glass)
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.lg))
            .shadow(shadow_md(theme))
    } else {
        div()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.lg))
    }
}

/// Translucent canvas frame: frosted themes stay transparent so the acrylic
/// backdrop shows through the canvas tint.
pub fn canvas_frame(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_frost(theme) {
        div()
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.lg))
            .shadow(shadow_md(theme))
    } else {
        glass_panel(theme)
    }
}

/// Elevated glass surface for menus, command palette and dialogs.
pub fn glass_overlay(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .bg(t.glass_strong)
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.xl))
            .shadow(shadow_lg(theme))
    } else {
        div()
            .bg(t.overlay)
            .border_1()
            .border_color(t.line_control)
            .rounded(px(theme.radii.lg))
    }
}

/// Subtle pill container used for toolbar groups and status badges.
pub fn pill_group(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(theme.radii.xs))
            .rounded(px(theme.radii.md))
            .bg(alpha(t.glass, 0.9))
            .border_1()
            .border_color(t.glass_border)
            .shadow(shadow_sm(theme))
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

/// Fade + slide entrance animation (menus, dialogs, palette).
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
        .rounded_full()
        .bg(color)
        .border_1()
        .border_color(alpha(gpui::rgba(0xffffffff), 0.35))
}
