//! Conversion of a [`crate::Schematic`] into theme-coloured screen-space
//! primitives ready to be painted by a GPUI canvas.

use crate::camera::Camera;
use crate::geom::{Rect, Vec2};
use crate::palette::Palette;
use crate::schematic::{
    ConnectionMarks, ElementShape, MinimizedShape, Schematic, SchematicElement,
};
use crate::shapes::{
    MINIMIZED_DASH_GAP, MINIMIZED_DASH_LEN, MINIMIZED_FONT_SCALE, MINIMIZED_LABEL_SIZE,
    MINIMIZED_MIN_FONT, MINIMIZED_SCALE, MINIMIZED_STROKE_SCALE, const_value_text,
    display_type_label, gate_back_anchor_x, gate_has_inverted_output, gate_mid_y,
    gate_outline_local, is_gate, rounded_rect_points, transform_point, tunnel_display_label,
};
use crate::text::eval_multilingual;
use crate::{GRID, hit_test::Hit};

/// Grid pattern rendered when [`DrawOptions::show_grid`] is enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridStyle {
    Dots,
    #[default]
    Lines,
}

/// Horizontal alignment of a [`DrawCommand::Text`] baseline anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// One drawing primitive. All coordinates, radii, font sizes and stroke widths
/// are **canvas screen pixels** relative to the viewport top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    Line {
        from: Vec2,
        to: Vec2,
        color: u32,
        width: f32,
    },
    Path {
        points: Vec<Vec2>,
        closed: bool,
        fill: Option<u32>,
        stroke: Option<u32>,
        width: f32,
    },
    Rect {
        rect: Rect,
        fill: Option<u32>,
        stroke: Option<u32>,
        width: f32,
    },
    Circle {
        center: Vec2,
        radius: f32,
        fill: Option<u32>,
        stroke: Option<u32>,
        width: f32,
    },
    /// `position` is the baseline anchor point.
    Text {
        text: String,
        position: Vec2,
        size: f32,
        color: u32,
        align: TextAlign,
    },
}

/// Ordered list of screen-space commands; paint from index 0 upward.
pub type DrawList = Vec<DrawCommand>;

/// Overlay, selection and LOD settings for [`build_draw_list`].
#[derive(Clone, Debug, PartialEq)]
pub struct DrawOptions<'a> {
    pub show_grid: bool,
    pub grid_style: GridStyle,
    /// Top-level element indices (`SchematicElement::index`).
    pub selected_elements: &'a [usize],
    /// Wire indices (`Schematic::wires` positions).
    pub selected_wires: &'a [usize],
    pub hover: Option<Hit>,
    /// Rubber-band selection rectangle in **world** coordinates.
    pub marquee: Option<Rect>,
    /// In-progress wire `(start, end)` in **world** coordinates.
    pub wire_preview: Option<(Vec2, Vec2)>,
    /// Per-wire logic state: `Some(0)` low, `Some(1)` high, `Some(2)` high-Z,
    /// `Some(3)` (or any other value) unknown/conflict, `None` un-simulated.
    pub wire_levels: Option<&'a [Option<u8>]>,
    /// Draw wires and bodies with thinner strokes (`SETTINGS_THIN_LINES`).
    pub thin_lines: bool,
    /// Draw gates with IEEE distinctive shapes; `false` uses DIN rectangles
    /// with `&`/`≥1`/`=1` symbols (`SETTINGS_IEEE_SHAPES`).
    pub ieee_shapes: bool,
    /// Draw pin names next to the pins (`SETTINGS_SHOW_PIN_NAMES`).
    pub show_pin_names: bool,
    /// Elements being dragged (top-level indices); drawn shifted by
    /// [`Self::drag_delta`] so the move previews live.
    pub drag_elements: &'a [usize],
    /// Wires attached to the dragged elements; drawn shifted by
    /// [`Self::drag_delta`].
    pub drag_wires: &'a [usize],
    /// World-space offset applied to [`Self::drag_elements`] and
    /// [`Self::drag_wires`].
    pub drag_delta: Vec2,
    /// Per top-level element index logic level for state display (lit LED,
    /// `In` value badge).
    pub element_levels: Option<&'a [Option<u8>]>,
    /// Wire connection diagnostics: junction dots and dangling endpoints.
    pub connection_marks: Option<&'a ConnectionMarks>,
    /// Current-flow animation phase in `0.0..1.0`; `Some` while simulating
    /// draws moving pulses along logic-high wires.
    pub flow_phase: Option<f32>,
}

impl Default for DrawOptions<'_> {
    fn default() -> Self {
        Self {
            show_grid: true,
            grid_style: GridStyle::Lines,
            selected_elements: &[],
            selected_wires: &[],
            hover: None,
            marquee: None,
            wire_preview: None,
            wire_levels: None,
            thin_lines: false,
            ieee_shapes: true,
            show_pin_names: true,
            drag_elements: &[],
            drag_wires: &[],
            drag_delta: Vec2::ZERO,
            element_levels: None,
            connection_marks: None,
            flow_phase: None,
        }
    }
}

/// Maps a per-wire logic level to its palette colour (`None` uses
/// `palette.wire_low`, the default un-simulated wire colour).
pub fn wire_level_color(palette: &Palette, level: Option<u8>) -> u32 {
    match level {
        Some(1) => palette.wire_high,
        Some(2) => palette.wire_z,
        Some(3) => palette.wire_x,
        Some(0) | None => palette.wire_low,
        Some(_) => palette.wire_x,
    }
}

fn screen_rect(camera: &Camera, r: Rect) -> Rect {
    Rect::from_two(
        camera.world_to_screen(r.min()),
        camera.world_to_screen(r.max()),
    )
}

fn cull_rect(camera: &Camera) -> Option<Rect> {
    if camera.viewport_w > 0.0 && camera.viewport_h > 0.0 {
        Some(camera.visible_world_rect().expand(20.0))
    } else {
        None
    }
}

/// Builds screen-space primitives with viewport culling and zoom LOD.
///
/// LOD levels (thresholds on `camera.zoom`):
/// * `zoom < 0.6`: pin names are hidden.
/// * `zoom < 0.4`: simplified outlines only plus a single label per element
///   (no pin stubs, pin dots or selection handles).
pub fn build_draw_list(
    schematic: &Schematic,
    camera: &Camera,
    palette: &Palette,
    options: &DrawOptions<'_>,
) -> DrawList {
    let mut out = Vec::new();
    let zoom = if camera.zoom.is_finite() && camera.zoom > 1e-6 {
        camera.zoom
    } else {
        1.0
    };
    let cull = cull_rect(camera);

    if options.show_grid {
        let world_view = cull.unwrap_or_else(|| Rect::from_center(camera.center, 200.0, 200.0));
        draw_grid(
            &mut out,
            camera,
            palette,
            world_view,
            zoom,
            options.grid_style,
        );
    }

    for (i, &(a, b)) in schematic.wires.iter().enumerate() {
        let (a, b) = if options.drag_wires.contains(&i) {
            (a + options.drag_delta, b + options.drag_delta)
        } else {
            (a, b)
        };
        if let Some(v) = cull
            && !Rect::from_two(a, b).intersects(v)
        {
            continue;
        }
        let selected = options.selected_wires.contains(&i);
        let hovered = matches!(options.hover, Some(Hit::Wire(w)) if w == i);
        let level = options
            .wire_levels
            .and_then(|levels| levels.get(i))
            .copied()
            .flatten();
        let from = camera.world_to_screen(a);
        let to = camera.world_to_screen(b);
        if selected {
            out.push(DrawCommand::Line {
                from,
                to,
                color: with_alpha(palette.body_stroke_selected, 0.20),
                width: 6.0,
            });
            out.push(DrawCommand::Line {
                from,
                to,
                color: palette.body_stroke_selected,
                width: 2.2,
            });
        } else if hovered {
            out.push(DrawCommand::Line {
                from,
                to,
                color: with_alpha(palette.hover, 0.30),
                width: 5.0,
            });
            out.push(DrawCommand::Line {
                from,
                to,
                color: palette.hover,
                width: 2.0,
            });
        } else {
            out.push(DrawCommand::Line {
                from,
                to,
                color: wire_level_color(palette, level),
                width: if options.thin_lines { 1.0 } else { 1.8 },
            });
        }
    }

    if let Some(phase) = options.flow_phase {
        draw_wire_flow(&mut out, schematic, camera, palette, options, phase, cull);
    }

    if let Some(marks) = options.connection_marks {
        for &j in &marks.junctions {
            out.push(DrawCommand::Circle {
                center: camera.world_to_screen(j),
                radius: (2.4 * zoom).clamp(1.6, 4.5),
                fill: Some(palette.dot),
                stroke: None,
                width: 0.0,
            });
        }
        for (wi, &(a, b)) in schematic.wires.iter().enumerate() {
            let Some(&(d1, d2)) = marks.dangling.get(wi) else {
                continue;
            };
            for (p, dangling) in [(a, d1), (b, d2)] {
                if !dangling {
                    continue;
                }
                out.push(DrawCommand::Circle {
                    center: camera.world_to_screen(p),
                    radius: 4.0,
                    fill: Some(palette.canvas_bg),
                    stroke: Some(palette.dangling),
                    width: 1.8,
                });
            }
        }
    }

    for el in &schematic.elements {
        let shifted;
        let el = if options.drag_elements.contains(&el.index) && options.drag_delta != Vec2::ZERO {
            shifted = shift_element(el, options.drag_delta);
            &shifted
        } else {
            el
        };
        if let Some(v) = cull
            && !el.body.intersects(v)
        {
            continue;
        }
        if options.drag_elements.contains(&el.index) && options.drag_delta != Vec2::ZERO {
            let shadow = screen_rect(camera, el.body.translate(options.drag_delta));
            let shadow = Rect::new(
                shadow.x + 3.0,
                shadow.y + 6.0,
                shadow.w + 2.0,
                shadow.h + 2.0,
            );
            out.push(DrawCommand::Path {
                points: rounded_rect_points(shadow, 8.0),
                closed: true,
                fill: Some(palette.drag_shadow),
                stroke: None,
                width: 0.0,
            });
        }
        draw_element(&mut out, el, camera, palette, options, zoom);
    }

    if let Some((a, b)) = options.wire_preview {
        out.push(DrawCommand::Line {
            from: camera.world_to_screen(a),
            to: camera.world_to_screen(b),
            color: palette.accent,
            width: 2.0,
        });
    }
    if let Some(m) = options.marquee {
        out.push(DrawCommand::Rect {
            rect: screen_rect(camera, Rect::from_two(m.min(), m.max())),
            fill: Some(palette.rubber_fill),
            stroke: Some(palette.rubber_stroke),
            width: 1.0,
        });
    }

    out
}

/// Mixes two `0xRRGGBBAA` colours (alpha of `a` is kept).
fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let av = ((a >> shift) & 0xFF) as f32;
        let bv = ((b >> shift) & 0xFF) as f32;
        ((av + (bv - av) * t).round() as u32) & 0xFF
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | (a & 0xFF)
}

fn with_alpha(c: u32, alpha: f32) -> u32 {
    (c & 0xFFFF_FF00) | ((alpha.clamp(0.0, 1.0) * 255.0).round() as u32)
}

/// Orients every wire along the current flow: away from output pins
/// (sources) through junctions towards input pins (sinks). Wires on nets
/// without a reachable source keep their stored `a -> b` direction.
pub(crate) fn wire_flow_dirs(schematic: &Schematic) -> Vec<(Vec2, Vec2)> {
    use crate::PinDir;
    use std::collections::{HashMap, VecDeque};
    let key = |p: Vec2| (p.x.round() as i64, p.y.round() as i64);
    let mut nodes: HashMap<(i64, i64), usize> = HashMap::new();
    let mut node_pos: Vec<Vec2> = Vec::new();
    let mut node_of = |p: Vec2| -> usize {
        let k = key(p);
        if let Some(&n) = nodes.get(&k) {
            return n;
        }
        let n = node_pos.len();
        node_pos.push(p);
        nodes.insert(k, n);
        n
    };
    let mut edges: Vec<(usize, usize)> = Vec::with_capacity(schematic.wires.len());
    for &(a, b) in &schematic.wires {
        let na = node_of(a);
        let nb = node_of(b);
        edges.push((na, nb));
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); node_pos.len()];
    for &(na, nb) in &edges {
        if na != nb {
            adj[na].push(nb);
            adj[nb].push(na);
        }
    }
    let mut depth: Vec<Option<u32>> = vec![None; node_pos.len()];
    let mut queue = VecDeque::new();
    for el in &schematic.elements {
        for pin in &el.pins {
            if pin.dir == PinDir::Output {
                let p = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
                if let Some(&n) = nodes.get(&key(p))
                    && depth[n].is_none()
                {
                    depth[n] = Some(0);
                    queue.push_back(n);
                }
            }
        }
    }
    while let Some(n) = queue.pop_front() {
        let d = depth[n].unwrap_or(0);
        for &m in &adj[n] {
            if depth[m].is_none() {
                depth[m] = Some(d + 1);
                queue.push_back(m);
            }
        }
    }
    schematic
        .wires
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| {
            let (na, nb) = edges[i];
            match (depth[na], depth[nb]) {
                (Some(da), Some(db)) if da < db => (a, b),
                (Some(da), Some(db)) if db < da => (b, a),
                _ => (a, b),
            }
        })
        .collect()
}

/// Draws animated current-flow pulses along logic-high wires.
fn draw_wire_flow(
    out: &mut DrawList,
    schematic: &Schematic,
    camera: &Camera,
    palette: &Palette,
    options: &DrawOptions<'_>,
    phase: f32,
    cull: Option<Rect>,
) {
    let phase = phase.rem_euclid(1.0);
    let bright = mix_rgb(palette.wire_high, 0xFFFF_FFFF, 0.55);
    let glow = with_alpha(bright, 0.20);
    let dirs = wire_flow_dirs(schematic);
    for (i, &(a, b)) in schematic.wires.iter().enumerate() {
        let level = options
            .wire_levels
            .and_then(|levels| levels.get(i))
            .copied()
            .flatten();
        if level != Some(1) {
            continue;
        }
        let (a, b) = if options.drag_wires.contains(&i) {
            (a + options.drag_delta, b + options.drag_delta)
        } else {
            (a, b)
        };
        if let Some(v) = cull
            && !Rect::from_two(a, b).intersects(v)
        {
            continue;
        }
        let (start, end) = dirs.get(i).copied().unwrap_or((a, b));
        let sa = camera.world_to_screen(start);
        let sb = camera.world_to_screen(end);
        let dx = sb.x - sa.x;
        let dy = sb.y - sa.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 14.0 {
            continue;
        }
        let spacing = 30.0_f32;
        let count = ((len / spacing).floor() as usize).max(1);
        let offset = (i as f32 * 0.173) % 1.0;
        for k in 0..count {
            let t = (phase + offset + k as f32 / count as f32) % 1.0;
            for (dt, alpha, rad) in [(0.035_f32, 0.42_f32, 1.5_f32), (0.07, 0.22, 1.2)] {
                let tt = t - dt;
                if tt < 0.0 {
                    continue;
                }
                out.push(DrawCommand::Circle {
                    center: Vec2::new(sa.x + dx * tt, sa.y + dy * tt),
                    radius: rad,
                    fill: Some(with_alpha(bright, alpha)),
                    stroke: None,
                    width: 0.0,
                });
            }
            let head = Vec2::new(sa.x + dx * t, sa.y + dy * t);
            out.push(DrawCommand::Circle {
                center: head,
                radius: 4.2,
                fill: Some(glow),
                stroke: None,
                width: 0.0,
            });
            out.push(DrawCommand::Circle {
                center: head,
                radius: 1.9,
                fill: Some(bright),
                stroke: None,
                width: 0.0,
            });
        }
    }
}

fn shift_element(el: &SchematicElement, delta: Vec2) -> SchematicElement {
    let mut shifted = el.clone();
    shifted.pos += delta;
    shifted.body = shifted.body.translate(delta);
    for pin in &mut shifted.pins {
        pin.pos = (
            pin.pos.0 + delta.x.round() as i64,
            pin.pos.1 + delta.y.round() as i64,
        );
    }
    shifted
}

fn draw_grid(
    out: &mut DrawList,
    camera: &Camera,
    palette: &Palette,
    world: Rect,
    zoom: f32,
    style: GridStyle,
) {
    let minor_step = GRID;
    let major_step = GRID * 5.0;
    let minor_ok = minor_step * zoom >= 8.0;
    let major_ok = major_step * zoom >= 10.0;
    if !minor_ok && !major_ok {
        return;
    }

    if minor_ok {
        match style {
            GridStyle::Dots => {
                draw_grid_dots(out, camera, palette.grid_minor, world, minor_step, 1.0)
            }
            GridStyle::Lines => {
                draw_grid_lines(out, camera, palette.grid_minor, world, minor_step, 1.0)
            }
        }
    }
    if major_ok {
        match style {
            GridStyle::Dots => {
                draw_grid_dots(out, camera, palette.grid_major, world, major_step, 1.4)
            }
            GridStyle::Lines => {
                draw_grid_lines(out, camera, palette.grid_major, world, major_step, 1.2)
            }
        }
    }
}

fn draw_grid_lines(
    out: &mut DrawList,
    camera: &Camera,
    color: u32,
    world: Rect,
    step: f32,
    width: f32,
) {
    let i0 = (world.x / step).ceil() as i64;
    let i1 = (world.right() / step).floor() as i64;
    let j0 = (world.y / step).ceil() as i64;
    let j1 = (world.bottom() / step).floor() as i64;
    if i0 <= i1 {
        for i in i0..=i1.min(i0 + 10_000) {
            let wx = i as f32 * step;
            out.push(DrawCommand::Line {
                from: camera.world_to_screen(Vec2::new(wx, world.y)),
                to: camera.world_to_screen(Vec2::new(wx, world.bottom())),
                color,
                width,
            });
        }
    }
    if j0 <= j1 {
        for j in j0..=j1.min(j0 + 10_000) {
            let wy = j as f32 * step;
            out.push(DrawCommand::Line {
                from: camera.world_to_screen(Vec2::new(world.x, wy)),
                to: camera.world_to_screen(Vec2::new(world.right(), wy)),
                color,
                width,
            });
        }
    }
}

fn draw_grid_dots(
    out: &mut DrawList,
    camera: &Camera,
    color: u32,
    world: Rect,
    step: f32,
    radius: f32,
) {
    let i0 = (world.x / step).ceil() as i64;
    let i1 = (world.right() / step).floor() as i64;
    let j0 = (world.y / step).ceil() as i64;
    let j1 = (world.bottom() / step).floor() as i64;
    let nx = (i1 - i0 + 1).max(1);
    let ny = (j1 - j0 + 1).max(1);
    if nx > 0 && ny > 0 && nx.saturating_mul(ny) > 60_000 {
        return;
    }
    for i in i0..=i1 {
        for j in j0..=j1 {
            out.push(DrawCommand::Circle {
                center: camera.world_to_screen(Vec2::new(i as f32 * step, j as f32 * step)),
                radius,
                fill: Some(color),
                stroke: None,
                width: 0.0,
            });
        }
    }
}

fn world_outline_to_screen(el: &SchematicElement, camera: &Camera, pts: &[Vec2]) -> Vec<Vec2> {
    pts.iter()
        .map(|&p| camera.world_to_screen(el.local_to_world(p)))
        .collect()
}

fn draw_element(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    options: &DrawOptions<'_>,
    zoom: f32,
) {
    let selected = options.selected_elements.contains(&el.index);
    let hovered = matches!(options.hover, Some(Hit::Element(i)) if i == el.index);
    let hovered_pin = match options.hover {
        Some(Hit::Pin { element, pin_index }) if element == el.index => Some(pin_index),
        _ => None,
    };
    let body_screen = screen_rect(camera, el.body);
    let stroke = if selected {
        palette.body_stroke_selected
    } else if hovered {
        palette.hover
    } else {
        palette.body_stroke
    };
    let stroke_width = if selected || hovered {
        2.0
    } else if options.thin_lines {
        1.0
    } else {
        1.6
    };
    if selected {
        let halo = body_screen.expand(4.0);
        out.push(DrawCommand::Path {
            points: rounded_rect_points(halo, 9.0),
            closed: true,
            fill: Some(with_alpha(palette.body_stroke_selected, 0.16)),
            stroke: Some(with_alpha(palette.body_stroke_selected, 0.35)),
            width: 1.0,
        });
    }
    let label = el.label();
    let level = options
        .element_levels
        .and_then(|levels| levels.get(el.index))
        .copied()
        .flatten();

    if zoom < 0.4 {
        if let Some(m) = &el.minimized {
            out.push(DrawCommand::Path {
                points: world_outline_to_screen(el, camera, &m.outer),
                closed: true,
                fill: None,
                stroke: Some(stroke),
                width: stroke_width,
            });
            let text = if !label.is_empty() {
                label
            } else {
                m.name.clone()
            };
            if !text.is_empty() {
                out.push(DrawCommand::Text {
                    text,
                    position: Vec2::new(body_screen.center().x, body_screen.center().y + 4.0),
                    size: 13.0,
                    color: palette.label,
                    align: TextAlign::Center,
                });
            }
            return;
        }
        if is_gate(el.shape) {
            let outline = gate_outline_local(el.shape, el.local_body);
            out.push(DrawCommand::Path {
                points: world_outline_to_screen(el, camera, &outline.main),
                closed: true,
                fill: None,
                stroke: Some(stroke),
                width: stroke_width,
            });
            if let Some(extra) = outline.extra {
                out.push(DrawCommand::Path {
                    points: world_outline_to_screen(el, camera, &extra),
                    closed: false,
                    fill: None,
                    stroke: Some(stroke),
                    width: stroke_width,
                });
            }
        } else if el.shape != ElementShape::Text {
            out.push(DrawCommand::Rect {
                rect: body_screen,
                fill: None,
                stroke: Some(stroke),
                width: stroke_width,
            });
        }
        let text = if !label.is_empty() {
            label
        } else {
            display_type_label(&el.element_name)
        };
        if !text.is_empty() {
            out.push(DrawCommand::Text {
                text,
                position: Vec2::new(body_screen.center().x, body_screen.center().y + 4.0),
                size: 13.0,
                color: palette.label,
                align: TextAlign::Center,
            });
        }
        return;
    }

    if let Some(m) = &el.minimized {
        draw_minimized(
            out,
            el,
            m,
            camera,
            palette,
            hovered_pin,
            stroke,
            stroke_width,
            zoom,
        );
    } else if is_gate(el.shape) {
        if options.ieee_shapes {
            draw_gate(out, el, camera, palette, hovered_pin, stroke, stroke_width);
        } else {
            draw_gate_din(out, el, camera, palette, hovered_pin, stroke, stroke_width);
        }
    } else if el.shape == ElementShape::Switch {
        draw_switch(out, el, camera, palette, stroke, stroke_width, zoom);
    } else if el.shape.is_custom_symbol() {
        crate::symbols::draw_custom_symbol(
            out,
            el,
            camera,
            palette,
            stroke,
            stroke_width,
            zoom,
            hovered_pin,
            level,
        );
    } else if el.shape == ElementShape::Text {
        let raw = el
            .attributes
            .get("Text")
            .map(|v| v.deep_text())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| label.clone());
        let text = eval_multilingual(&raw);
        if !text.is_empty() {
            let size = (el.attributes.int_or("textFontSize", 14) as f32 * zoom).clamp(6.0, 96.0);
            out.push(DrawCommand::Text {
                text,
                position: camera.world_to_screen(el.pos),
                size,
                color: palette.label,
                align: TextAlign::Left,
            });
        }
    } else {
        let lit_led = el.shape == ElementShape::Led && level == Some(1);
        let body_fill = if lit_led {
            palette.led_on
        } else if el.shape == ElementShape::Input && level == Some(1) {
            palette.input_high
        } else {
            palette.body_fill
        };
        let body_radius = match el.shape {
            ElementShape::Tunnel => (el.local_body.h * 0.5 * zoom).clamp(2.0, 9.0),
            _ => (5.0 * zoom).clamp(2.0, 12.0),
        };
        if lit_led {
            out.push(DrawCommand::Circle {
                center: body_screen.center(),
                radius: body_screen.w.max(body_screen.h) * 0.95,
                fill: Some(palette.led_on_soft),
                stroke: None,
                width: 0.0,
            });
        }
        out.push(DrawCommand::Path {
            points: rounded_rect_points(body_screen, body_radius),
            closed: true,
            fill: Some(body_fill),
            stroke: Some(if lit_led { palette.led_on } else { stroke }),
            width: stroke_width,
        });
        draw_generic_pins(out, el, camera, palette, hovered_pin);

        match el.shape {
            ElementShape::Input | ElementShape::Clock => {
                let text = if label.is_empty() {
                    if el.shape == ElementShape::Clock {
                        "C".to_string()
                    } else {
                        String::new()
                    }
                } else {
                    label.clone()
                };
                if !text.is_empty() {
                    push_centered_body_text(out, body_screen, text, 12.0, palette.label);
                }
                if el.shape == ElementShape::Input
                    && let Some(lv) = level
                {
                    let (txt, col) = if lv == 1 {
                        ("1", palette.wire_high)
                    } else {
                        ("0", palette.label_muted)
                    };
                    out.push(DrawCommand::Text {
                        text: txt.to_string(),
                        position: Vec2::new(body_screen.center().x, body_screen.bottom() + 13.0),
                        size: 11.0,
                        color: col,
                        align: TextAlign::Center,
                    });
                }
            }
            ElementShape::Output | ElementShape::Rectangle => {
                if !label.is_empty() {
                    push_centered_body_text(out, body_screen, label.clone(), 12.0, palette.label);
                }
            }
            ElementShape::Led => {
                draw_led_glyph(
                    out,
                    body_screen,
                    if lit_led {
                        palette.led_glyph_on
                    } else {
                        stroke
                    },
                    zoom,
                );
                if !label.is_empty() {
                    out.push(DrawCommand::Text {
                        text: label.clone(),
                        position: Vec2::new(body_screen.center().x, body_screen.y - 5.0),
                        size: 12.0,
                        color: palette.label_muted,
                        align: TextAlign::Center,
                    });
                }
            }
            ElementShape::Tunnel => {
                out.push(DrawCommand::Text {
                    text: tunnel_display_label(&el.attributes),
                    position: Vec2::new(body_screen.right() + 5.0, body_screen.center().y + 4.0),
                    size: 12.0,
                    color: palette.label,
                    align: TextAlign::Left,
                });
            }
            ElementShape::Const => {
                push_centered_body_text(
                    out,
                    body_screen,
                    const_value_text(&el.attributes),
                    13.0,
                    palette.label,
                );
            }
            _ => {
                draw_generic_pin_names(out, el, camera, palette, hovered_pin);
                let kind = display_type_label(&el.element_name);
                if !kind.is_empty() {
                    out.push(DrawCommand::Text {
                        text: kind,
                        position: Vec2::new(
                            body_screen.center().x,
                            body_screen.bottom() + 4.0 + 12.0 * 0.8,
                        ),
                        size: 12.0,
                        color: palette.pin_text,
                        align: TextAlign::Center,
                    });
                }
                if !label.is_empty() {
                    out.push(DrawCommand::Text {
                        text: label.clone(),
                        position: Vec2::new(body_screen.center().x, body_screen.y - 5.0),
                        size: 12.0,
                        color: palette.label_muted,
                        align: TextAlign::Center,
                    });
                }
            }
        }
    }

    if is_gate(el.shape) && !label.is_empty() {
        out.push(DrawCommand::Text {
            text: label,
            position: Vec2::new(body_screen.center().x, body_screen.y - 5.0),
            size: 12.0,
            color: palette.label_muted,
            align: TextAlign::Center,
        });
    }

    if zoom >= 0.6 && options.show_pin_names {
        draw_pin_names(out, el, camera, palette, body_screen, hovered_pin);
    }

    if selected {
        for corner in body_screen.corners() {
            out.push(DrawCommand::Path {
                points: rounded_rect_points(Rect::from_center(corner, 7.0, 7.0), 2.0),
                closed: true,
                fill: Some(palette.handle_fill),
                stroke: Some(palette.body_stroke_selected),
                width: 1.5,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_minimized(
    out: &mut DrawList,
    el: &SchematicElement,
    m: &MinimizedShape,
    camera: &Camera,
    palette: &Palette,
    hovered_pin: Option<usize>,
    stroke: u32,
    stroke_width: f32,
    zoom: f32,
) {
    let base = camera.world_to_screen(el.pos);
    let map = |p: Vec2| -> Vec2 {
        base + transform_point(p, Vec2::ZERO, el.rotation, el.mirror) * MINIMIZED_SCALE
    };
    let child_camera = Camera {
        center: m.min,
        zoom,
        viewport_w: 0.0,
        viewport_h: 0.0,
    };
    let child_options = DrawOptions {
        show_grid: false,
        ..DrawOptions::default()
    };
    let child_list = build_draw_list(&m.child, &child_camera, palette, &child_options);
    let child_width = |w: f32| w * MINIMIZED_STROKE_SCALE;
    for cmd in child_list {
        match cmd {
            DrawCommand::Line {
                from, to, width, ..
            } => out.push(DrawCommand::Line {
                from: map(from),
                to: map(to),
                color: palette.body_stroke,
                width: child_width(width),
            }),
            DrawCommand::Path {
                points,
                closed,
                width,
                ..
            } => out.push(DrawCommand::Path {
                points: points.into_iter().map(map).collect(),
                closed,
                fill: None,
                stroke: Some(palette.body_stroke),
                width: child_width(width),
            }),
            DrawCommand::Rect { rect, width, .. } => out.push(DrawCommand::Path {
                points: rect.corners().iter().map(|&c| map(c)).collect(),
                closed: true,
                fill: None,
                stroke: Some(palette.body_stroke),
                width: child_width(width),
            }),
            DrawCommand::Circle {
                center,
                radius,
                width,
                ..
            } => out.push(DrawCommand::Circle {
                center: map(center),
                radius: radius * MINIMIZED_SCALE,
                fill: None,
                stroke: Some(palette.body_stroke),
                width: child_width(width),
            }),
            DrawCommand::Text {
                text,
                position,
                size,
                align,
                ..
            } => out.push(DrawCommand::Text {
                text,
                position: map(position),
                size: (size * MINIMIZED_FONT_SCALE).max(MINIMIZED_MIN_FONT),
                color: palette.label,
                align,
            }),
        }
    }

    let outer_screen: Vec<Vec2> = m
        .outer
        .iter()
        .map(|&p| camera.world_to_screen(el.local_to_world(p)))
        .collect();
    let dash_width = stroke_width * MINIMIZED_STROKE_SCALE;
    for i in 0..outer_screen.len() {
        let a = outer_screen[i];
        let b = outer_screen[(i + 1) % outer_screen.len()];
        push_dashed_line(
            out,
            a,
            b,
            stroke,
            dash_width,
            MINIMIZED_DASH_LEN * zoom,
            MINIMIZED_DASH_GAP * zoom,
        );
    }

    if !m.label.is_empty() {
        out.push(DrawCommand::Text {
            text: m.label.clone(),
            position: camera.world_to_screen(el.local_to_world(m.label_pos)),
            size: MINIMIZED_LABEL_SIZE,
            color: palette.label,
            align: TextAlign::Center,
        });
    }
    if !m.name.is_empty() {
        let p = camera.world_to_screen(el.local_to_world(m.text_pos));
        out.push(DrawCommand::Text {
            text: m.name.clone(),
            position: Vec2::new(p.x, p.y + MINIMIZED_LABEL_SIZE),
            size: MINIMIZED_LABEL_SIZE,
            color: palette.pin_text,
            align: TextAlign::Center,
        });
    }

    draw_generic_pins(out, el, camera, palette, hovered_pin);
}

fn push_dashed_line(
    out: &mut DrawList,
    from: Vec2,
    to: Vec2,
    color: u32,
    width: f32,
    dash: f32,
    gap: f32,
) {
    let delta = to - from;
    let len = delta.length();
    if !len.is_finite() || len <= f32::EPSILON {
        return;
    }
    let dir = delta * (1.0 / len);
    let period = (dash + gap).max(f32::EPSILON);
    let mut t = 0.0;
    while t < len {
        let end = (t + dash).min(len);
        out.push(DrawCommand::Line {
            from: from + dir * t,
            to: from + dir * end,
            color,
            width,
        });
        t += period;
    }
}

/// Switch symbol: straight contact when closed, angled contact when open,
/// plus the dashed actuator and label (`SwitchShape.java`).
fn draw_switch(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    stroke: u32,
    stroke_width: f32,
    zoom: f32,
) {
    let closed = el.attributes.bool_or("Closed", false);
    let poles = el.attributes.int_or("poles", 1).max(1);
    let w = (1.6 * zoom).clamp(1.0, 2.4);
    for p in 0..poles {
        let y = 40.0 * p as f32;
        let a = camera.world_to_screen(el.local_to_world(Vec2::new(0.0, y)));
        let b_local = if closed {
            Vec2::new(40.0, y)
        } else {
            Vec2::new(36.0, y - 10.0)
        };
        let b = camera.world_to_screen(el.local_to_world(b_local));
        out.push(DrawCommand::Line {
            from: a,
            to: b,
            color: stroke,
            width: w,
        });
    }
    let top = camera.world_to_screen(el.local_to_world(Vec2::new(20.0, -10.0)));
    let top2 = camera.world_to_screen(el.local_to_world(Vec2::new(20.0, -30.0)));
    push_dashed_line(out, top, top2, palette.label_muted, 1.0, 4.0, 4.0);
    let bar_a = camera.world_to_screen(el.local_to_world(Vec2::new(10.0, -30.0)));
    let bar_b = camera.world_to_screen(el.local_to_world(Vec2::new(30.0, -30.0)));
    out.push(DrawCommand::Line {
        from: bar_a,
        to: bar_b,
        color: palette.label_muted,
        width: 1.0,
    });
    let label = el.label();
    if !label.is_empty() {
        let center = camera
            .world_to_screen(el.local_to_world(Vec2::new(20.0, 40.0 * (poles - 1) as f32 + 18.0)));
        out.push(DrawCommand::Text {
            text: label,
            position: center,
            size: 12.0,
            color: palette.label_muted,
            align: TextAlign::Center,
        });
    }
    let _ = stroke_width;
}

/// Diode glyph inside an LED body: triangle, cathode bar and two light rays.
fn draw_led_glyph(out: &mut DrawList, body: Rect, color: u32, zoom: f32) {
    let c = body.center();
    let s = (body.w.min(body.h) * 0.5).clamp(4.0, 40.0);
    let w = (1.3 * zoom).clamp(1.0, 2.0);
    out.push(DrawCommand::Path {
        points: vec![
            Vec2::new(c.x - s * 0.42, c.y - s * 0.42),
            Vec2::new(c.x - s * 0.42, c.y + s * 0.42),
            Vec2::new(c.x + s * 0.26, c.y),
        ],
        closed: true,
        fill: None,
        stroke: Some(color),
        width: w,
    });
    out.push(DrawCommand::Line {
        from: Vec2::new(c.x + s * 0.30, c.y - s * 0.42),
        to: Vec2::new(c.x + s * 0.30, c.y + s * 0.42),
        color,
        width: w,
    });
    for (dx, dy) in [(0.44, -0.58), (0.70, -0.32)] {
        out.push(DrawCommand::Line {
            from: Vec2::new(c.x + s * dx, c.y + s * dy),
            to: Vec2::new(c.x + s * (dx + 0.24), c.y + s * (dy - 0.24)),
            color,
            width: w,
        });
    }
}

fn push_centered_body_text(
    out: &mut DrawList,
    body_screen: Rect,
    text: String,
    size: f32,
    color: u32,
) {
    out.push(DrawCommand::Text {
        text,
        position: Vec2::new(body_screen.center().x, body_screen.center().y + size * 0.35),
        size,
        color,
        align: TextAlign::Center,
    });
}

fn draw_gate(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    hovered_pin: Option<usize>,
    stroke: u32,
    stroke_width: f32,
) {
    let outline = gate_outline_local(el.shape, el.local_body);
    out.push(DrawCommand::Path {
        points: world_outline_to_screen(el, camera, &outline.main),
        closed: true,
        fill: Some(palette.body_fill),
        stroke: Some(stroke),
        width: stroke_width,
    });
    if let Some(extra) = outline.extra {
        out.push(DrawCommand::Path {
            points: world_outline_to_screen(el, camera, &extra),
            closed: false,
            fill: None,
            stroke: Some(stroke),
            width: stroke_width,
        });
    }

    let inverted_inputs = el.attributes.inverter_config();
    let bubble_r = (4.0 * camera.zoom).clamp(2.0, 6.0);
    for (pin_index, pin) in el.pins.iter().enumerate() {
        let Some(p_local) = el.pin_local_pos(pin_index) else {
            continue;
        };
        let p_world = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
        let ps = camera.world_to_screen(p_world);
        let pin_color = if hovered_pin == Some(pin_index) {
            palette.pin_selected
        } else {
            palette.pin
        };
        if pin.dir != digital_components::pins::PinDir::Output {
            let t = ((p_local.y - el.local_body.y) / el.local_body.h.max(1.0)).clamp(0.0, 1.0);
            let ax = gate_back_anchor_x(el.shape, el.local_body, t);
            let anchor = camera.world_to_screen(el.local_to_world(Vec2::new(ax, p_local.y)));
            out.push(DrawCommand::Line {
                from: ps,
                to: anchor,
                color: pin_color,
                width: 1.5,
            });
            if inverted_inputs.iter().any(|n| n == &pin.name) {
                let bc_local = Vec2::new((p_local.x + ax) * 0.5, p_local.y);
                out.push(DrawCommand::Circle {
                    center: camera.world_to_screen(el.local_to_world(bc_local)),
                    radius: bubble_r,
                    fill: Some(palette.body_fill),
                    stroke: Some(stroke),
                    width: stroke_width,
                });
            }
        } else {
            let mid = gate_mid_y(el.local_body);
            let anchor_y = if (p_local.y - mid).abs() <= el.local_body.h {
                p_local.y
            } else {
                mid
            };
            let anchor = camera
                .world_to_screen(el.local_to_world(Vec2::new(el.local_body.right(), anchor_y)));
            out.push(DrawCommand::Line {
                from: anchor,
                to: ps,
                color: pin_color,
                width: 1.5,
            });
            if gate_has_inverted_output(el.shape) {
                let bc_local = Vec2::new(el.local_body.right() + 5.0, p_local.y);
                out.push(DrawCommand::Circle {
                    center: camera.world_to_screen(el.local_to_world(bc_local)),
                    radius: bubble_r,
                    fill: Some(palette.body_fill),
                    stroke: Some(stroke),
                    width: stroke_width,
                });
            }
        }
        out.push(DrawCommand::Circle {
            center: ps,
            radius: 2.2,
            fill: Some(pin_color),
            stroke: None,
            width: 0.0,
        });
    }
}

fn din_gate_symbol(shape: ElementShape) -> &'static str {
    match shape {
        ElementShape::And | ElementShape::NAnd => "&",
        ElementShape::Or | ElementShape::NOr => "≥1",
        ElementShape::Xor | ElementShape::XNOr => "=1",
        ElementShape::Not => "1",
        _ => "",
    }
}

fn draw_gate_din(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    hovered_pin: Option<usize>,
    stroke: u32,
    stroke_width: f32,
) {
    let lb = el.local_body;
    out.push(DrawCommand::Rect {
        rect: screen_rect(camera, el.body),
        fill: Some(palette.body_fill),
        stroke: Some(stroke),
        width: stroke_width,
    });
    let symbol = din_gate_symbol(el.shape);
    if !symbol.is_empty() {
        let size = (lb.h * 0.62 * camera.zoom).clamp(8.0, 26.0);
        out.push(DrawCommand::Text {
            text: symbol.to_string(),
            position: camera.world_to_screen(
                el.local_to_world(Vec2::new(lb.x + lb.w * 0.5, lb.y + lb.h * 0.5)),
            ),
            size,
            color: palette.label,
            align: TextAlign::Center,
        });
    }
    let bubble_r = (4.0 * camera.zoom).clamp(2.0, 6.0);
    let mid_y = gate_mid_y(lb);
    for (pin_index, pin) in el.pins.iter().enumerate() {
        let Some(p_local) = el.pin_local_pos(pin_index) else {
            continue;
        };
        let p_world = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
        let ps = camera.world_to_screen(p_world);
        let pin_color = if hovered_pin == Some(pin_index) {
            palette.pin_selected
        } else {
            palette.pin
        };
        if pin.dir != digital_components::pins::PinDir::Output {
            let anchor = camera.world_to_screen(el.local_to_world(Vec2::new(lb.x, p_local.y)));
            out.push(DrawCommand::Line {
                from: ps,
                to: anchor,
                color: pin_color,
                width: 1.5,
            });
        } else {
            let anchor = camera.world_to_screen(el.local_to_world(Vec2::new(lb.right(), mid_y)));
            out.push(DrawCommand::Line {
                from: anchor,
                to: ps,
                color: pin_color,
                width: 1.5,
            });
            if gate_has_inverted_output(el.shape) {
                let bc_local = Vec2::new(lb.right() + 5.0, mid_y);
                out.push(DrawCommand::Circle {
                    center: camera.world_to_screen(el.local_to_world(bc_local)),
                    radius: bubble_r,
                    fill: Some(palette.body_fill),
                    stroke: Some(stroke),
                    width: stroke_width,
                });
            }
        }
        out.push(DrawCommand::Circle {
            center: ps,
            radius: 2.2,
            fill: Some(pin_color),
            stroke: None,
            width: 0.0,
        });
    }
}

pub(crate) fn draw_generic_pins(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    hovered_pin: Option<usize>,
) {
    let lb = el.local_body;
    for (pin_index, pin) in el.pins.iter().enumerate() {
        let p_world = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
        let local = el.world_to_local(p_world);
        let on_edge = Vec2::new(
            local.x.clamp(lb.x, lb.right()),
            local.y.clamp(lb.y, lb.bottom()),
        );
        let pin_color = if hovered_pin == Some(pin_index) {
            palette.pin_selected
        } else {
            palette.pin
        };
        out.push(DrawCommand::Line {
            from: camera.world_to_screen(el.local_to_world(on_edge)),
            to: camera.world_to_screen(p_world),
            color: pin_color,
            width: 1.4,
        });
        out.push(DrawCommand::Circle {
            center: camera.world_to_screen(p_world),
            radius: 2.2,
            fill: Some(pin_color),
            stroke: None,
            width: 0.0,
        });
    }
}

/// Pin names drawn inside a generic component body, matching Java
/// `GenericShape.drawTo`: inputs left-aligned next to their pin, outputs
/// right-aligned, clock inputs with a small triangle, inverted inputs with a
/// bubble.
fn draw_generic_pin_names(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    hovered_pin: Option<usize>,
) {
    let lb = el.local_body;
    let inverted = el.attributes.inverter_config();
    let bubble_r = (7.0 * camera.zoom).clamp(2.0, 8.0);
    for (pin_index, pin) in el.pins.iter().enumerate() {
        let Some(local) = el.pin_local_pos(pin_index) else {
            continue;
        };
        let color = if hovered_pin == Some(pin_index) {
            palette.pin_selected
        } else {
            palette.pin_text
        };
        let on_left = (local.x - lb.x).abs() <= 0.5;
        let on_right = (local.x - lb.right()).abs() <= 0.5;
        let is_input = pin.dir != digital_components::pins::PinDir::Output;
        if is_input && inverted.iter().any(|n| n == &pin.name) {
            let center =
                camera.world_to_screen(el.local_to_world(Vec2::new(local.x + 10.0, local.y)));
            out.push(DrawCommand::Circle {
                center,
                radius: bubble_r,
                fill: Some(palette.body_fill),
                stroke: Some(palette.body_stroke),
                width: 1.2,
            });
        }
        if pin.name.is_empty() {
            continue;
        }
        let mut dx = 4.0;
        if is_input && pin.name == "C" && on_left {
            let tri = 5.5;
            let base_x = local.x + 4.0;
            let pts = [
                Vec2::new(base_x - 3.0, local.y + tri),
                Vec2::new(base_x + tri - 3.0, local.y),
                Vec2::new(base_x - 3.0, local.y - tri),
            ];
            let points = pts
                .iter()
                .map(|&p| camera.world_to_screen(el.local_to_world(p)))
                .collect();
            out.push(DrawCommand::Path {
                points,
                closed: false,
                fill: None,
                stroke: Some(color),
                width: 1.0,
            });
            dx += tri;
        }
        let (pos_local, align) = if on_left || (is_input && !on_right) {
            (
                Vec2::new(local.x + dx, local.y + 12.0 * 0.35),
                TextAlign::Left,
            )
        } else if on_right || !is_input {
            (
                Vec2::new(local.x - 4.0, local.y + 12.0 * 0.35),
                TextAlign::Right,
            )
        } else if local.y < lb.y + lb.h * 0.5 {
            (
                Vec2::new(local.x, local.y + 4.0 + 12.0 * 0.8),
                TextAlign::Center,
            )
        } else {
            (Vec2::new(local.x, local.y - 4.0), TextAlign::Center)
        };
        out.push(DrawCommand::Text {
            text: pin.name.clone(),
            position: camera.world_to_screen(el.local_to_world(pos_local)),
            size: 12.0,
            color,
            align,
        });
    }
}

fn draw_pin_names(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    body_screen: Rect,
    hovered_pin: Option<usize>,
) {
    if matches!(
        el.shape,
        ElementShape::Input
            | ElementShape::Output
            | ElementShape::Led
            | ElementShape::Clock
            | ElementShape::Const
            | ElementShape::Tunnel
            | ElementShape::Minimized
            | ElementShape::Generic
    ) || el.shape.is_custom_symbol()
    {
        return;
    }
    let bc = body_screen.center();
    for (pin_index, pin) in el.pins.iter().enumerate() {
        if pin.name.is_empty() {
            continue;
        }
        let Some(p_world) = el.pin_world_pos(pin_index) else {
            continue;
        };
        let ps = camera.world_to_screen(p_world);
        let (position, align) = if (ps.x - bc.x).abs() >= (ps.y - bc.y).abs() {
            if ps.x <= bc.x {
                (Vec2::new(ps.x + 5.0, ps.y + 3.5), TextAlign::Left)
            } else {
                (Vec2::new(ps.x - 5.0, ps.y + 3.5), TextAlign::Right)
            }
        } else if ps.y < bc.y {
            (Vec2::new(ps.x, ps.y - 4.0), TextAlign::Center)
        } else {
            (Vec2::new(ps.x, ps.y + 12.0), TextAlign::Center)
        };
        out.push(DrawCommand::Text {
            text: pin.name.clone(),
            position,
            size: 12.0,
            color: if hovered_pin == Some(pin_index) {
                palette.pin_selected
            } else {
                palette.pin_text
            },
            align,
        });
    }
}
