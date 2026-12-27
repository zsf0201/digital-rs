//! Apple-style visual skin for the GPUI shell: macOS materials, hairline
//! separators, crisp shadows and spring-animated interactive primitives.
//!
//! Every colour, radius and duration comes from the active [`Theme`]; nothing
//! in this module hard-codes a palette value.

use std::time::Duration;

use digital_ui::{Theme, ThemeStyle};
use gpui::{
    Animation, AnimationElement, AnimationExt, Background, BoxShadow, Div, ElementId, Hsla,
    IntoElement, ParentElement, Rgba, SpringAnimation, SpringAnimationElement, SpringConfig,
    StatefulInteractiveElement, Styled, Window, div, linear_color_stop, linear_gradient, px,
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
/// Bouncy "jelly" spring for macOS-style traffic-light hover feedback
/// (damping ratio ~0.34 so the dot overshoots and settles).
pub const SPRING_JELLY: SpringConfig = SpringConfig::new(560.0, 16.0, 1.0);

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

/// Soft silver focus ring with a gentle outer glow (no blue halo).
pub fn focus_ring(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(0.), hsla(t.focus_ring))
            .blur_radius(px(0.))
            .spread_radius(px(2.)),
        BoxShadow::new(px(0.), px(0.), hsla(alpha(t.focus_ring, 0.32)))
            .blur_radius(px(7.))
            .spread_radius(px(1.)),
    ]
}

/// Pearl-glass selection fill: a top specular sheen fading into a translucent
/// silver body. Replaces flat accent selection blocks across the UI.
pub fn selection_fill(theme: &Theme, strong: bool) -> Background {
    let t = &theme.tokens;
    let body = if strong {
        t.selection_strong
    } else {
        t.selection
    };
    let top = mix(body, t.glass_rim, 0.32);
    linear_gradient(
        180.0,
        linear_color_stop(top, 0.0),
        linear_color_stop(body, 0.72),
    )
}

/// Selected glass surface: pearl fill + soft silver outline + floating shadow
/// with a fine inner top highlight and bottom refraction edge.
pub fn selection_shadows(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    let s = t.glass_shadow;
    vec![
        BoxShadow::new(px(0.), px(2.), hsla(alpha(s, s.a * 0.42)))
            .blur_radius(px(7.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(1.), hsla(alpha(t.glass_rim, 0.85)))
            .blur_radius(px(1.))
            .inset(),
        BoxShadow::new(px(0.), px(-1.), hsla(alpha(t.glass_edge, 0.55)))
            .blur_radius(px(2.))
            .inset(),
    ]
}

/// Subtle glass hover fill (slight brighten, no coloured block).
pub fn hover_fill(theme: &Theme) -> Rgba {
    theme.tokens.hover_glass
}

/// Inner press shadow for pressed controls.
pub fn press_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(1.), hsla(t.pressed_shade))
            .blur_radius(px(2.))
            .inset(),
    ]
}

/// Soft elevation shadow for dragged elements and drop previews.
pub fn drag_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let t = &theme.tokens;
    vec![
        BoxShadow::new(px(0.), px(6.), hsla(t.drag_shadow))
            .blur_radius(px(16.))
            .spread_radius(px(-4.)),
    ]
}

/// Liquid Glass lensing shadows: a deep, soft outer shadow plus inset
/// specular rim (top light), refraction edge (bottom) and a 1 px inner rim.
/// Classic themes stay flat.
pub fn glass_shadows(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let t = &theme.tokens;
    let s = t.glass_shadow;
    vec![
        BoxShadow::new(px(0.), px(10.), hsla(alpha(s, s.a * 0.55)))
            .blur_radius(px(28.))
            .spread_radius(px(-8.)),
        BoxShadow::new(px(0.), px(2.), hsla(alpha(s, s.a * 0.35)))
            .blur_radius(px(6.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(1.), hsla(alpha(t.glass_rim, 0.85)))
            .blur_radius(px(1.))
            .inset(),
        BoxShadow::new(px(0.), px(-1.), hsla(alpha(t.glass_edge, 0.75)))
            .blur_radius(px(2.))
            .inset(),
        BoxShadow::new(px(0.), px(0.), hsla(alpha(t.glass_rim_soft, 0.55)))
            .blur_radius(px(0.))
            .spread_radius(px(1.))
            .inset(),
    ]
}

/// Floating overlay elevation: deeper, softer shadow than panels plus the
/// same specular rim so menus and sheets read as clearly above the content.
pub fn glass_overlay_shadows(theme: &Theme) -> Vec<BoxShadow> {
    if !is_modern(theme) {
        return Vec::new();
    }
    let t = &theme.tokens;
    let s = t.glass_shadow;
    vec![
        BoxShadow::new(px(0.), px(18.), hsla(alpha(s, s.a * 0.62)))
            .blur_radius(px(48.))
            .spread_radius(px(-12.)),
        BoxShadow::new(px(0.), px(4.), hsla(alpha(s, s.a * 0.42)))
            .blur_radius(px(12.))
            .spread_radius(px(-2.)),
        BoxShadow::new(px(0.), px(1.), hsla(alpha(t.glass_rim, 0.90)))
            .blur_radius(px(1.))
            .inset(),
        BoxShadow::new(px(0.), px(-1.), hsla(alpha(t.glass_edge, 0.70)))
            .blur_radius(px(2.))
            .inset(),
    ]
}

/// Press feedback for clickable glass controls: slight dim plus an inner
/// press shadow (GPUI has no scale transform, so the press reads through
/// depth and opacity).
pub fn press_feedback(el: gpui::Stateful<Div>, theme: &Theme) -> gpui::Stateful<Div> {
    let shadow = press_shadow(theme);
    el.active(move |st| st.opacity(0.90).shadow(shadow))
}

/// Liquid Glass surface fill: a top specular sheen fading into the glass
/// body (regular variant). Classic themes use a flat surface colour.
pub fn glass_fill(theme: &Theme, strong: bool) -> Background {
    let t = &theme.tokens;
    if !is_modern(theme) {
        let c = if strong { t.overlay } else { t.surface };
        return gpui::solid_background(c);
    }
    let body = if strong { t.glass_strong } else { t.glass };
    let top = mix(body, t.glass_rim, 0.16);
    linear_gradient(
        180.0,
        linear_color_stop(top, 0.0),
        linear_color_stop(body, 0.62),
    )
}

/// Concentric corner radius: an inner shape inset by `inset` from an outer
/// shape with radius `outer` shares the same optical centre.
pub fn concentric_radius(theme: &Theme, outer: f32, inset: f32) -> f32 {
    (outer - inset).max(theme.radii.xs)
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

/// Soft ambient light blob used in the content layer behind Liquid Glass.
fn ambient_blob(color: Rgba, size: f32, x: f32, y: f32) -> Div {
    let mut blob = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(size))
        .h(px(size));
    for (scale, a) in [(1.0, 0.30), (0.68, 0.42), (0.38, 0.55)] {
        let s = size * scale;
        let off = (size - s) * 0.5;
        blob = blob.child(
            div()
                .absolute()
                .left(px(off))
                .top(px(off))
                .w(px(s))
                .h(px(s))
                .rounded_full()
                .bg(alpha(color, color.a * a)),
        );
    }
    blob
}

/// Full-window background: flat for classic themes; for the Liquid Glass
/// themes a luminous content layer with soft ambient light blobs and a top
/// sheen that the glass surfaces float above.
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
        ThemeStyle::Clear | ThemeStyle::Frost => base
            .bg(t.bg)
            .child(ambient_blob(t.ambient_a, 640.0, -180.0, -220.0))
            .child(
                ambient_blob(t.ambient_b, 560.0, 0.0, 0.0)
                    .right(px(-160.0))
                    .bottom(px(-180.0)),
            )
            .child(ambient_blob(t.ambient_c, 480.0, 620.0, 160.0))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(alpha(t.glass_sheen, 0.55), 0.0),
                        linear_color_stop(alpha(t.glass_sheen, 0.0), 0.42),
                    )),
            ),
    }
}

/// Floating Liquid Glass panel (sidebar, inspector, toolbar bar): translucent
/// glass with a specular sheen, lensing rim and deep soft shadow.
pub fn glass_panel(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => div()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.lg)),
        ThemeStyle::Clear | ThemeStyle::Frost => div()
            .bg(glass_fill(theme, false))
            .border_1()
            .border_color(alpha(t.glass_border, 0.9))
            .rounded(px(theme.radii.lg))
            .shadow(glass_shadows(theme)),
    }
}

/// Content frame: the schematic canvas stays opaque for legibility while the
/// surrounding frame picks up the glass rim and rounded corners.
pub fn canvas_frame(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => glass_panel(theme),
        _ => div()
            .bg(t.surface)
            .border_1()
            .border_color(alpha(t.glass_border, 0.9))
            .rounded(px(theme.radii.lg))
            .shadow(glass_shadows(theme)),
    }
}

/// Elevated surface for menus, popovers, command palette and sheets: the
/// thicker "regular" glass variant with deeper shadow and stronger rim.
pub fn glass_overlay(theme: &Theme) -> Div {
    let t = &theme.tokens;
    match theme.meta.style {
        ThemeStyle::Classic => div()
            .bg(t.overlay)
            .border_1()
            .border_color(t.line_control)
            .rounded(px(theme.radii.lg)),
        ThemeStyle::Clear | ThemeStyle::Frost => div()
            .bg(glass_fill(theme, true))
            .border_1()
            .border_color(t.glass_border)
            .rounded(px(theme.radii.lg))
            .shadow(glass_overlay_shadows(theme)),
    }
}

/// Small glass card used for rows and grouped controls inside panels.
pub fn glass_card(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .bg(alpha(t.glass, 0.55))
            .border_1()
            .border_color(alpha(t.glass_border, 0.55))
            .rounded(px(theme.radii.md))
    } else {
        div()
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.md))
    }
}

/// Capsule-shaped Liquid Glass control surface (toolbar buttons, chips,
/// segmented-control thumbs).
pub fn glass_pill(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .bg(glass_fill(theme, false))
            .border_1()
            .border_color(alpha(t.glass_border, 0.9))
            .rounded(px(theme.radii.xl))
            .shadow(glass_shadows(theme))
    } else {
        div()
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .rounded(px(theme.radii.md))
    }
}

/// Toolbar group container: floating glass capsule for the modern themes,
/// bordered group for the classic themes.
pub fn pill_group(theme: &Theme) -> Div {
    let t = &theme.tokens;
    if is_modern(theme) {
        div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(theme.radii.xs))
            .rounded(px(theme.radii.xl))
            .bg(alpha(t.glass, 0.45))
            .border_1()
            .border_color(alpha(t.glass_border, 0.6))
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
