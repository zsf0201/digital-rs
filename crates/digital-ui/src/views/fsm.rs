//! Finite-state-machine graph view: state circles, curved transitions with
//! arrow heads and labels, initial-state ring and current-state highlight.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, Div, FontWeight, InteractiveElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Rgba, Styled, Window, canvas, div, point, px, size,
};

use super::Handler;
use super::paint::{
    self, STROKE_EDGE, STROKE_HAIRLINE, STROKE_STATE, STROKE_STATE_CURRENT, TextAnchor,
};
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::widgets::{self, space, with_alpha};

/// State radius as a multiple of `layout.row` (2 × 28 = 56 px).
const STATE_RADIUS_ROWS: f32 = 2.0;
/// Minimum fit scale when zooming out large graphs.
const MIN_FIT_SCALE: f32 = 0.25;
/// Maximum fit scale when zooming in small graphs.
const MAX_FIT_SCALE: f32 = 1.5;
/// Perpendicular offset of one direction of a bidirectional transition.
const BIDIRECTIONAL_CURVE_RATIO: f32 = 0.6;
/// Height of a self-loop control point above the state centre.
const SELF_LOOP_HEIGHT_RATIO: f32 = 2.2;
/// Arrow head length relative to the state radius.
const ARROW_LENGTH_RATIO: f32 = 0.24;
/// Arrow head half-width relative to the state radius.
const ARROW_HALF_RATIO: f32 = 0.12;
/// Self-loop start / end angles (degrees, screen coordinates: negative is up).
const SELF_LOOP_START_DEG: f32 = -55.0;
const SELF_LOOP_END_DEG: f32 = -125.0;
/// Alpha of the outer highlight ring around the current state.
const CURRENT_RING_ALPHA: f32 = 0.35;

/// A state node in the FSM graph.
#[derive(Clone, Debug, PartialEq)]
pub struct FsmState {
    pub id: String,
    pub name: String,
    pub outputs: String,
    pub x: f32,
    pub y: f32,
    pub is_initial: bool,
}

impl FsmState {
    pub fn new(id: impl Into<String>, name: impl Into<String>, x: f32, y: f32) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            outputs: String::new(),
            x,
            y,
            is_initial: false,
        }
    }

    pub fn with_outputs(mut self, outputs: impl Into<String>) -> Self {
        self.outputs = outputs.into();
        self
    }

    pub fn initial(mut self) -> Self {
        self.is_initial = true;
        self
    }
}

/// A directed transition between two states.
#[derive(Clone, Debug, PartialEq)]
pub struct FsmTransition {
    pub from: usize,
    pub to: usize,
    pub condition: String,
    pub control: Option<(f32, f32)>,
}

impl FsmTransition {
    pub fn new(from: usize, to: usize, condition: impl Into<String>) -> Self {
        Self {
            from,
            to,
            condition: condition.into(),
            control: None,
        }
    }

    pub fn with_control(mut self, control: (f32, f32)) -> Self {
        self.control = Some(control);
        self
    }
}

/// Labels for the FSM view. `from_lang` fills the shared i18n keys; callers
/// override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FsmLabels {
    pub title: String,
    pub empty: String,
    pub current: String,
    pub states: String,
    pub transitions: String,
}

impl FsmLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct FsmProps {
    pub id: String,
    pub states: Vec<FsmState>,
    pub transitions: Vec<FsmTransition>,
    pub current_state: Option<usize>,
    pub labels: FsmLabels,
    pub show_grid: bool,
}

impl Default for FsmProps {
    fn default() -> Self {
        Self {
            id: "fsm".to_owned(),
            states: Vec::new(),
            transitions: Vec::new(),
            current_state: None,
            labels: FsmLabels::default(),
            show_grid: true,
        }
    }
}

/// Emitted when a state circle is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateClicked {
    pub index: usize,
}

/// Optional callbacks for the FSM view.
#[derive(Clone, Default)]
pub struct FsmHandlers {
    pub on_state: Option<Handler<StateClicked>>,
}

/// World-to-screen transform used to fit the graph into the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FsmTransform {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl FsmTransform {
    pub fn identity() -> Self {
        Self {
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }

    pub fn world_to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x * self.scale + self.offset_x,
            y * self.scale + self.offset_y,
        )
    }

    pub fn screen_to_world(&self, x: f32, y: f32) -> (f32, f32) {
        if self.scale.abs() < f32::EPSILON {
            return (x, y);
        }
        (
            (x - self.offset_x) / self.scale,
            (y - self.offset_y) / self.scale,
        )
    }
}

/// Geometry of one transition curve in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionGeometry {
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub control: (f32, f32),
    pub label: (f32, f32),
    pub arrow: [(f32, f32); 3],
}

/// Radius of a state circle in world units.
pub fn state_radius(theme: &Theme) -> f32 {
    theme.layout.row * STATE_RADIUS_ROWS
}

/// Computes a fit-to-viewport transform for the given states.
pub fn fit_transform(
    states: &[FsmState],
    viewport_w: f32,
    viewport_h: f32,
    padding: f32,
    radius: f32,
) -> FsmTransform {
    if states.is_empty() || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return FsmTransform::identity();
    }
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for state in states {
        min_x = min_x.min(state.x - radius);
        max_x = max_x.max(state.x + radius);
        min_y = min_y.min(state.y - radius);
        max_y = max_y.max(state.y + radius);
    }
    let bbox_w = (max_x - min_x).max(1.0);
    let bbox_h = (max_y - min_y).max(1.0);
    let available_w = (viewport_w - 2.0 * padding).max(1.0);
    let available_h = (viewport_h - 2.0 * padding).max(1.0);
    let scale = (available_w / bbox_w)
        .min(available_h / bbox_h)
        .clamp(MIN_FIT_SCALE, MAX_FIT_SCALE);
    let offset_x = (viewport_w - bbox_w * scale) * 0.5 - min_x * scale;
    let offset_y = (viewport_h - bbox_h * scale) * 0.5 - min_y * scale;
    FsmTransform {
        scale,
        offset_x,
        offset_y,
    }
}

/// Point on a quadratic Bézier curve at parameter `t`.
pub fn quadratic_point(p0: (f32, f32), ctrl: (f32, f32), p1: (f32, f32), t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * ctrl.0 + t * t * p1.0,
        u * u * p0.1 + 2.0 * u * t * ctrl.1 + t * t * p1.1,
    )
}

fn normalize(dx: f32, dy: f32) -> (f32, f32) {
    let len = (dx * dx + dy * dy).sqrt();
    if len <= f32::EPSILON {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

/// True when a transition exists in the opposite direction.
pub fn has_reverse(transitions: &[FsmTransition], from: usize, to: usize) -> bool {
    from != to
        && transitions
            .iter()
            .any(|transition| transition.from == to && transition.to == from)
}

/// Builds the curve geometry for one transition.
pub fn transition_geometry(
    from: (f32, f32),
    to: (f32, f32),
    radius: f32,
    control: Option<(f32, f32)>,
    from_index: usize,
    to_index: usize,
    reverse_exists: bool,
) -> TransitionGeometry {
    let arrow_len = radius * ARROW_LENGTH_RATIO;
    let arrow_half = radius * ARROW_HALF_RATIO;
    let is_self_loop = from_index == to_index
        || ((from.0 - to.0).abs() < f32::EPSILON && (from.1 - to.1).abs() < f32::EPSILON);
    if is_self_loop {
        let start_angle = SELF_LOOP_START_DEG.to_radians();
        let end_angle = SELF_LOOP_END_DEG.to_radians();
        let start = (
            from.0 + radius * start_angle.cos(),
            from.1 + radius * start_angle.sin(),
        );
        let end = (
            from.0 + radius * end_angle.cos(),
            from.1 + radius * end_angle.sin(),
        );
        let ctrl = (from.0, from.1 - radius * SELF_LOOP_HEIGHT_RATIO);
        let label = quadratic_point(start, ctrl, end, 0.5);
        let dir = normalize(end.0 - ctrl.0, end.1 - ctrl.1);
        let base = (end.0 - dir.0 * arrow_len, end.1 - dir.1 * arrow_len);
        let perp = (-dir.1, dir.0);
        let arrow = [
            end,
            (base.0 + perp.0 * arrow_half, base.1 + perp.1 * arrow_half),
            (base.0 - perp.0 * arrow_half, base.1 - perp.1 * arrow_half),
        ];
        return TransitionGeometry {
            start,
            end,
            control: ctrl,
            label,
            arrow,
        };
    }

    let ctrl = match control {
        Some(ctrl) => ctrl,
        None => {
            let mid = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
            if reverse_exists {
                let dir = normalize(to.0 - from.0, to.1 - from.1);
                let perp = (-dir.1, dir.0);
                let offset = radius * BIDIRECTIONAL_CURVE_RATIO;
                (mid.0 + perp.0 * offset, mid.1 + perp.1 * offset)
            } else {
                mid
            }
        }
    };
    let start_dir = normalize(ctrl.0 - from.0, ctrl.1 - from.1);
    let end_dir = normalize(ctrl.0 - to.0, ctrl.1 - to.1);
    let start = (from.0 + start_dir.0 * radius, from.1 + start_dir.1 * radius);
    let end = (to.0 + end_dir.0 * radius, to.1 + end_dir.1 * radius);
    let label = quadratic_point(start, ctrl, end, 0.5);
    let mut dir = normalize(end.0 - ctrl.0, end.1 - ctrl.1);
    if (end.0 - ctrl.0).abs() < f32::EPSILON && (end.1 - ctrl.1).abs() < f32::EPSILON {
        dir = normalize(to.0 - from.0, to.1 - from.1);
    }
    let base = (end.0 - dir.0 * arrow_len, end.1 - dir.1 * arrow_len);
    let perp = (-dir.1, dir.0);
    let arrow = [
        end,
        (base.0 + perp.0 * arrow_half, base.1 + perp.1 * arrow_half),
        (base.0 - perp.0 * arrow_half, base.1 - perp.1 * arrow_half),
    ];
    TransitionGeometry {
        start,
        end,
        control: ctrl,
        label,
        arrow,
    }
}

/// Builds geometry for all transitions; transitions with invalid indices are
/// skipped.
pub fn transition_geometries(
    states: &[FsmState],
    transitions: &[FsmTransition],
    radius: f32,
) -> Vec<TransitionGeometry> {
    let mut out = Vec::new();
    for transition in transitions {
        let Some(from) = states.get(transition.from) else {
            continue;
        };
        let Some(to) = states.get(transition.to) else {
            continue;
        };
        let reverse = has_reverse(transitions, transition.from, transition.to);
        out.push(transition_geometry(
            (from.x, from.y),
            (to.x, to.y),
            radius,
            transition.control,
            transition.from,
            transition.to,
            reverse,
        ));
    }
    out
}

/// Returns the nearest state whose circle contains `(x, y)`.
pub fn hit_state(states: &[FsmState], x: f32, y: f32, radius: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (index, state) in states.iter().enumerate() {
        let dx = x - state.x;
        let dy = y - state.y;
        let distance_sq = dx * dx + dy * dy;
        if distance_sq <= radius * radius
            && best.is_none_or(|(_, best_distance)| distance_sq < best_distance)
        {
            best = Some((index, distance_sq));
        }
    }
    best.map(|(index, _)| index)
}

/// Splits an output assignment string into characters for per-bit colouring.
pub fn output_bits(outputs: &str) -> Vec<char> {
    outputs.chars().collect()
}

/// Colour for one output character (`1` accent, `0` ink3, others ink2).
pub fn output_bit_color(theme: &Theme, bit: char) -> Rgba {
    match bit {
        '1' => theme.tokens.accent,
        '0' => theme.tokens.ink3,
        _ => theme.tokens.ink2,
    }
}

/// Renders the FSM graph without callbacks.
pub fn render(theme: &Theme, props: &FsmProps) -> Div {
    render_with_handlers(theme, props, FsmHandlers::default())
}

/// Renders the FSM graph with an optional state-click callback.
pub fn render_with_handlers(theme: &Theme, props: &FsmProps, handlers: FsmHandlers) -> Div {
    let tokens = &theme.tokens;
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props));
    if props.states.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    root.child(render_canvas(theme, props, handlers))
}

fn render_header(theme: &Theme, props: &FsmProps) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut left = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.title.is_empty() {
        left = left.child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .whitespace_nowrap()
                .child(labels.title.clone()),
        );
    }
    let mut counts = format!("{}", props.states.len());
    if !labels.states.is_empty() {
        counts = format!("{} {}", counts, labels.states);
    }
    counts.push_str(" \u{00b7} ");
    counts.push_str(&props.transitions.len().to_string());
    if !labels.transitions.is_empty() {
        counts.push(' ');
        counts.push_str(&labels.transitions);
    }
    left = left.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .whitespace_nowrap()
            .child(counts),
    );

    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if let Some(current) = props.current_state
        && let Some(state) = props.states.get(current)
    {
        let mut pill = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(theme.layout.control - space::S1))
            .px(px(space::S3))
            .rounded(px(theme.radii.xl))
            .bg(tokens.overlay)
            .border_1()
            .border_color(tokens.line)
            .shadow(widgets::panel_shadow(theme))
            .child(widgets::status_dot(theme, widgets::Tone::Info, space::S2));
        if !labels.current.is_empty() {
            pill = pill.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .child(labels.current.clone()),
            );
        }
        let state_text = if state.name.is_empty() {
            state.id.clone()
        } else {
            format!("{} {}", state.id, state.name)
        };
        pill = pill.child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.accent)
                .child(state_text),
        );
        right = right.child(pill);
    }

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .h(px(theme.layout.toolbar))
        .px(px(space::S3))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line)
        .child(left)
        .child(right)
}

#[derive(Clone, Copy, Debug, Default)]
struct CanvasMetrics {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone)]
struct FsmPaintData {
    theme: Theme,
    states: Vec<FsmState>,
    transitions: Vec<FsmTransition>,
    current_state: Option<usize>,
    show_grid: bool,
    radius: f32,
}

fn render_canvas(theme: &Theme, props: &FsmProps, handlers: FsmHandlers) -> Div {
    let tokens = &theme.tokens;
    let metrics = Rc::new(RefCell::new(CanvasMetrics::default()));
    let metrics_pre = metrics.clone();
    let data = FsmPaintData {
        theme: theme.clone(),
        states: props.states.clone(),
        transitions: props.transitions.clone(),
        current_state: props.current_state,
        show_grid: props.show_grid,
        radius: state_radius(theme),
    };
    let prepaint = move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
        *metrics_pre.borrow_mut() = CanvasMetrics {
            origin_x: bounds.origin.x.as_f32(),
            origin_y: bounds.origin.y.as_f32(),
            width: bounds.size.width.as_f32(),
            height: bounds.size.height.as_f32(),
        };
        data
    };
    let paint =
        move |bounds: Bounds<Pixels>, data: FsmPaintData, window: &mut Window, cx: &mut App| {
            paint_fsm(bounds, &data, window, cx);
        };
    let mut area = div()
        .relative()
        .flex_1()
        .min_h(px(0.))
        .overflow_hidden()
        .bg(tokens.bg)
        .child(
            canvas(prepaint, paint)
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        );
    if let Some(callback) = handlers.on_state {
        let states = props.states.clone();
        let radius = state_radius(theme);
        let padding = theme.layout.row;
        area = area.cursor(CursorStyle::PointingHand).on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                let m = *metrics.borrow();
                if m.width <= 0.0 || m.height <= 0.0 {
                    return;
                }
                let transform = fit_transform(&states, m.width, m.height, padding, radius);
                let local_x = event.position.x.as_f32() - m.origin_x;
                let local_y = event.position.y.as_f32() - m.origin_y;
                let (world_x, world_y) = transform.screen_to_world(local_x, local_y);
                if let Some(index) = hit_state(&states, world_x, world_y, radius) {
                    callback(&StateClicked { index }, window, cx);
                }
            },
        );
    }
    area
}

fn paint_fsm(bounds: Bounds<Pixels>, data: &FsmPaintData, window: &mut Window, cx: &mut App) {
    let theme = &data.theme;
    let tokens = &theme.tokens;
    let origin = bounds.origin;
    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32();
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    paint::rect(window, bounds, Some(tokens.bg), None, 0.0);

    if data.show_grid {
        let spacing = theme.layout.row;
        let mut y = spacing * 0.5;
        while y < height {
            let mut x = spacing * 0.5;
            while x < width {
                paint::circle(
                    window,
                    point(px(origin.x.as_f32() + x), px(origin.y.as_f32() + y)),
                    space::PX,
                    Some(tokens.canvas_grid),
                    None,
                );
                x += spacing;
            }
            y += spacing;
        }
    }

    let padding = theme.layout.row;
    let transform = fit_transform(&data.states, width, height, padding, data.radius);
    let to_screen = |x: f32, y: f32| -> (f32, f32) {
        let (sx, sy) = transform.world_to_screen(x, y);
        (origin.x.as_f32() + sx, origin.y.as_f32() + sy)
    };
    let screen_radius = (data.radius * transform.scale).max(1.0);

    // Transitions first so state circles sit on top.
    for transition in &data.transitions {
        let Some(from) = data.states.get(transition.from) else {
            continue;
        };
        let Some(to) = data.states.get(transition.to) else {
            continue;
        };
        let reverse = has_reverse(&data.transitions, transition.from, transition.to);
        let geometry = transition_geometry(
            (from.x, from.y),
            (to.x, to.y),
            data.radius,
            transition.control,
            transition.from,
            transition.to,
            reverse,
        );
        let active = data.current_state == Some(transition.from);
        let color = if active {
            tokens.accent
        } else {
            tokens.line_strong
        };
        let start = to_screen(geometry.start.0, geometry.start.1);
        let ctrl = to_screen(geometry.control.0, geometry.control.1);
        let end = to_screen(geometry.end.0, geometry.end.1);
        paint::curve(
            window,
            point(px(start.0), px(start.1)),
            point(px(ctrl.0), px(ctrl.1)),
            point(px(end.0), px(end.1)),
            color,
            STROKE_EDGE,
        );
        let a = to_screen(geometry.arrow[0].0, geometry.arrow[0].1);
        let b = to_screen(geometry.arrow[1].0, geometry.arrow[1].1);
        let c = to_screen(geometry.arrow[2].0, geometry.arrow[2].1);
        paint::triangle(
            window,
            point(px(a.0), px(a.1)),
            point(px(b.0), px(b.1)),
            point(px(c.0), px(c.1)),
            color,
        );
        if !transition.condition.is_empty() {
            let label_pos = to_screen(geometry.label.0, geometry.label.1);
            let text_w = paint::measure_text(
                window,
                &transition.condition,
                theme.sizes.xs,
                tokens.ink2,
                &theme.fonts.mono,
                FontWeight::MEDIUM,
            );
            let pad_x = space::S2;
            let pad_y = space::S1;
            let label_w = text_w + 2.0 * pad_x;
            let label_h = theme.sizes.xs + 2.0 * pad_y;
            paint::rect(
                window,
                Bounds::new(
                    point(
                        px(label_pos.0 - label_w * 0.5),
                        px(label_pos.1 - label_h * 0.5),
                    ),
                    size(px(label_w), px(label_h)),
                ),
                Some(tokens.surface),
                Some((STROKE_HAIRLINE, tokens.line)),
                theme.radii.xs,
            );
            paint::text(
                window,
                cx,
                &transition.condition,
                label_pos.0,
                label_pos.1,
                theme.sizes.xs,
                tokens.ink2,
                &theme.fonts.mono,
                FontWeight::MEDIUM,
                TextAnchor::Middle,
            );
        }
    }

    // States.
    for (index, state) in data.states.iter().enumerate() {
        let center = to_screen(state.x, state.y);
        let is_current = data.current_state == Some(index);
        if is_current {
            paint::circle(
                window,
                point(px(center.0), px(center.1)),
                screen_radius + space::S1,
                None,
                Some((
                    STROKE_HAIRLINE,
                    with_alpha(tokens.accent, CURRENT_RING_ALPHA),
                )),
            );
        }
        if state.is_initial {
            paint::circle(
                window,
                point(px(center.0), px(center.1)),
                screen_radius + space::S0,
                None,
                Some((STROKE_HAIRLINE, tokens.line_strong)),
            );
        }
        paint::circle(
            window,
            point(px(center.0), px(center.1)),
            screen_radius,
            Some(if is_current {
                tokens.accent_soft
            } else {
                tokens.surface
            }),
            Some((
                if is_current {
                    STROKE_STATE_CURRENT
                } else {
                    STROKE_STATE
                },
                if is_current {
                    tokens.accent
                } else {
                    tokens.line_control
                },
            )),
        );
        let id_y = if state.name.is_empty() {
            center.1
        } else {
            center.1 - screen_radius * 0.36
        };
        paint::text(
            window,
            cx,
            &state.id,
            center.0,
            id_y,
            theme.sizes.xs,
            if is_current {
                tokens.accent
            } else {
                tokens.ink3
            },
            &theme.fonts.mono,
            FontWeight::SEMIBOLD,
            TextAnchor::Middle,
        );
        if !state.name.is_empty() {
            paint::text(
                window,
                cx,
                &state.name,
                center.0,
                center.1,
                theme.sizes.sm,
                tokens.ink,
                &theme.fonts.ui,
                FontWeight::SEMIBOLD,
                TextAnchor::Middle,
            );
        }
        if !state.outputs.is_empty() {
            paint_outputs(
                window,
                cx,
                theme,
                &state.outputs,
                center.0,
                center.1 + screen_radius * 0.38,
            );
        }
    }
}

fn paint_outputs(
    window: &mut Window,
    cx: &mut App,
    theme: &Theme,
    outputs: &str,
    center_x: f32,
    y: f32,
) {
    let tokens = &theme.tokens;
    let chars: Vec<char> = output_bits(outputs);
    if chars.is_empty() {
        return;
    }
    let size = theme.sizes.xs;
    let mut widths = Vec::with_capacity(chars.len());
    for ch in &chars {
        let mut buffer = [0u8; 4];
        let text = ch.encode_utf8(&mut buffer);
        widths.push(paint::measure_text(
            window,
            text,
            size,
            tokens.ink2,
            &theme.fonts.mono,
            FontWeight::MEDIUM,
        ));
    }
    let total: f32 = widths.iter().sum();
    let mut x = center_x - total * 0.5;
    for (ch, width) in chars.iter().zip(widths) {
        let mut buffer = [0u8; 4];
        let text = ch.encode_utf8(&mut buffer);
        paint::text(
            window,
            cx,
            text,
            x + width * 0.5,
            y,
            size,
            output_bit_color(theme, *ch),
            &theme.fonts.mono,
            FontWeight::MEDIUM,
            TextAnchor::Middle,
        );
        x += width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn theme() -> Theme {
        Theme::from_id(ThemeId::ClearLight)
    }

    fn sample_states() -> Vec<FsmState> {
        vec![
            FsmState::new("S0", "red", 0.0, 0.0)
                .with_outputs("100")
                .initial(),
            FsmState::new("S1", "green", 300.0, 0.0).with_outputs("001"),
            FsmState::new("S2", "yellow", 150.0, 260.0).with_outputs("010"),
        ]
    }

    #[test]
    fn state_radius_derives_from_theme() {
        let t = theme();
        assert_eq!(state_radius(&t), t.layout.row * 2.0);
    }

    #[test]
    fn fit_transform_centers_and_scales_graph() {
        let states = vec![FsmState::new("S0", "", 0.0, 0.0)];
        let transform = fit_transform(&states, 400.0, 300.0, 20.0, 50.0);
        assert_eq!(transform.scale, MAX_FIT_SCALE);
        let (sx, sy) = transform.world_to_screen(0.0, 0.0);
        assert!((sx - 200.0).abs() < 1e-3);
        assert!((sy - 150.0).abs() < 1e-3);
        let (wx, wy) = transform.screen_to_world(sx, sy);
        assert!(wx.abs() < 1e-3 && wy.abs() < 1e-3);

        let wide = vec![
            FsmState::new("A", "", 0.0, 0.0),
            FsmState::new("B", "", 1000.0, 0.0),
        ];
        let transform = fit_transform(&wide, 500.0, 400.0, 20.0, 50.0);
        assert!(transform.scale < 1.0);
        let (ax, _) = transform.world_to_screen(0.0, 0.0);
        let (bx, _) = transform.world_to_screen(1000.0, 0.0);
        assert!(ax >= 20.0 - 1e-3);
        assert!(bx <= 480.0 + 1e-3);
        assert!((ax + bx - 500.0).abs() < 1e-2);

        assert_eq!(
            fit_transform(&[], 500.0, 400.0, 20.0, 50.0),
            FsmTransform::identity()
        );
        assert_eq!(
            fit_transform(&states, 0.0, 400.0, 20.0, 50.0),
            FsmTransform::identity()
        );
    }

    #[test]
    fn quadratic_curve_endpoints_and_midpoint() {
        let p0 = (0.0, 0.0);
        let ctrl = (50.0, 100.0);
        let p1 = (100.0, 0.0);
        assert_eq!(quadratic_point(p0, ctrl, p1, 0.0), p0);
        assert_eq!(quadratic_point(p0, ctrl, p1, 1.0), p1);
        let mid = quadratic_point(p0, ctrl, p1, 0.5);
        assert!((mid.0 - 50.0).abs() < 1e-4);
        assert!((mid.1 - 50.0).abs() < 1e-4);
    }

    #[test]
    fn straight_transition_geometry() {
        let g = transition_geometry((0.0, 0.0), (200.0, 0.0), 50.0, None, 0, 1, false);
        assert!((g.start.0 - 50.0).abs() < 1e-3);
        assert!((g.start.1).abs() < 1e-3);
        assert!((g.end.0 - 150.0).abs() < 1e-3);
        assert!((g.end.1).abs() < 1e-3);
        assert!((g.label.0 - 100.0).abs() < 1e-3);
        assert!((g.arrow[0].0 - 150.0).abs() < 1e-3);
        // Arrow base is behind the tip and symmetric around the axis.
        assert!(g.arrow[1].0 < g.arrow[0].0);
        assert!(g.arrow[2].0 < g.arrow[0].0);
        assert!((g.arrow[1].1 + g.arrow[2].1).abs() < 1e-3);
    }

    #[test]
    fn bidirectional_transitions_curve_apart() {
        let transitions = vec![
            FsmTransition::new(0, 1, "go"),
            FsmTransition::new(1, 0, "back"),
        ];
        assert!(has_reverse(&transitions, 0, 1));
        assert!(has_reverse(&transitions, 1, 0));
        assert!(!has_reverse(&transitions, 0, 0));
        let states = sample_states();
        let geoms = transition_geometries(&states, &transitions, 50.0);
        assert_eq!(geoms.len(), 2);
        // The two control points sit on opposite sides of the straight line.
        let c0 = geoms[0].control.1;
        let c1 = geoms[1].control.1;
        assert!(c0 * c1 < 0.0, "curves should bend to opposite sides");
        assert!(c0.abs() > 1.0);
    }

    #[test]
    fn self_loop_geometry_sits_above_state() {
        let g = transition_geometry((100.0, 100.0), (100.0, 100.0), 50.0, None, 0, 0, false);
        assert!(g.control.1 < 100.0);
        assert!(g.label.1 < 100.0);
        assert!(g.start.1 < 100.0);
        assert!(g.end.1 < 100.0);
        assert!((g.arrow[0].0 - g.end.0).abs() < 1e-4);
        assert!((g.arrow[0].1 - g.end.1).abs() < 1e-4);
    }

    #[test]
    fn transition_geometries_skip_invalid_indices() {
        let states = sample_states();
        let transitions = vec![
            FsmTransition::new(0, 1, "a"),
            FsmTransition::new(0, 99, "bad"),
            FsmTransition::new(2, 2, "self"),
        ];
        let geoms = transition_geometries(&states, &transitions, 50.0);
        assert_eq!(geoms.len(), 2);
    }

    #[test]
    fn hit_state_finds_nearest_circle() {
        let states = sample_states();
        assert_eq!(hit_state(&states, 0.0, 0.0, 50.0), Some(0));
        assert_eq!(hit_state(&states, 300.0, 10.0, 50.0), Some(1));
        assert_eq!(hit_state(&states, 150.0, 260.0, 50.0), Some(2));
        assert_eq!(hit_state(&states, 150.0, 130.0, 50.0), None);
        // Overlapping circles pick the nearest centre.
        let overlap = vec![
            FsmState::new("A", "", 0.0, 0.0),
            FsmState::new("B", "", 20.0, 0.0),
        ];
        assert_eq!(hit_state(&overlap, 18.0, 0.0, 50.0), Some(1));
    }

    #[test]
    fn output_bits_and_colors() {
        let t = theme();
        assert_eq!(
            output_bits("R=1 Y=0"),
            vec!['R', '=', '1', ' ', 'Y', '=', '0']
        );
        assert_eq!(output_bit_color(&t, '1'), t.tokens.accent);
        assert_eq!(output_bit_color(&t, '0'), t.tokens.ink3);
        assert_eq!(output_bit_color(&t, 'R'), t.tokens.ink2);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = FsmLabels::from_lang(Language::Zh);
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = FsmLabels::from_lang(Language::En);
        assert_eq!(en.empty, t(Language::En, "palette.empty"));
    }
}
