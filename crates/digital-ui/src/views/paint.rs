//! Low-level canvas painting helpers shared by the custom-drawn views
//! (waveform, FSM graph). All colours are supplied by the caller from the
//! active [`crate::Theme`]; nothing here hard-codes a palette.

use gpui::{
    App, BorderStyle, Bounds, Font, FontWeight, Hsla, LineCap, LineJoin, PathBuilder, PathStyle,
    Pixels, Point, Rgba, SharedString, StrokeOptions, TextRun, Window, font, point, px, quad, size,
    transparent_black,
};

/// Hairline stroke (grid, separators).
pub(crate) const STROKE_HAIRLINE: f32 = 1.0;
/// Step waveform stroke.
pub(crate) const STROKE_WAVE: f32 = 1.8;
/// Bus waveform stroke.
pub(crate) const STROKE_BUS: f32 = 3.4;
/// Cursor / marker stroke.
pub(crate) const STROKE_CURSOR: f32 = 1.3;
/// FSM transition curve stroke.
pub(crate) const STROKE_EDGE: f32 = 1.6;
/// FSM state circle stroke.
pub(crate) const STROKE_STATE: f32 = 1.5;
/// FSM current-state highlight stroke.
pub(crate) const STROKE_STATE_CURRENT: f32 = 2.0;

/// Horizontal text anchor for canvas labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAnchor {
    Start,
    Middle,
    End,
}

/// Paints a (optionally rounded) rectangle with optional fill and border.
pub(crate) fn rect(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    fill: Option<Rgba>,
    border: Option<(f32, Rgba)>,
    radius: f32,
) {
    let bg: Hsla = fill.map(Hsla::from).unwrap_or_else(transparent_black);
    let (bw, bc) = match border {
        Some((width, color)) => (px(width.max(0.0)), Hsla::from(color)),
        None => (px(0.0), transparent_black()),
    };
    window.paint_quad(quad(
        bounds,
        px(radius.max(0.0)),
        bg,
        bw,
        bc,
        BorderStyle::Solid,
    ));
}

/// Paints a straight line with butt caps and miter joins (waveform style).
pub(crate) fn line(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Rgba,
    width: f32,
) {
    let mut pb =
        PathBuilder::stroke(px(width.max(0.5))).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width.max(0.5),
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
        }));
    pb.move_to(from);
    pb.line_to(to);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Paints an open polyline with butt caps and miter joins.
pub(crate) fn polyline(window: &mut Window, points: &[Point<Pixels>], color: Rgba, width: f32) {
    if points.len() < 2 {
        return;
    }
    let mut pb =
        PathBuilder::stroke(px(width.max(0.5))).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width.max(0.5),
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
        }));
    pb.move_to(points[0]);
    for p in &points[1..] {
        pb.line_to(*p);
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Paints a quadratic Bézier curve with round caps and joins.
pub(crate) fn curve(
    window: &mut Window,
    from: Point<Pixels>,
    ctrl: Point<Pixels>,
    to: Point<Pixels>,
    color: Rgba,
    width: f32,
) {
    let mut pb =
        PathBuilder::stroke(px(width.max(0.5))).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width.max(0.5),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            miter_limit: 4.0,
        }));
    pb.move_to(from);
    pb.curve_to(to, ctrl);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Paints a filled circle, optionally with a border.
pub(crate) fn circle(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    fill: Option<Rgba>,
    border: Option<(f32, Rgba)>,
) {
    let r = radius.max(0.5);
    let bounds = Bounds::new(
        point(px(center.x.as_f32() - r), px(center.y.as_f32() - r)),
        size(px(r * 2.0), px(r * 2.0)),
    );
    rect(window, bounds, fill, border, r);
}

/// Paints a filled triangle (used for arrow heads).
pub(crate) fn triangle(
    window: &mut Window,
    a: Point<Pixels>,
    b: Point<Pixels>,
    c: Point<Pixels>,
    color: Rgba,
) {
    let mut pb = PathBuilder::fill();
    pb.move_to(a);
    pb.line_to(b);
    pb.line_to(c);
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn shape_line(
    window: &Window,
    text: &str,
    size_px: f32,
    color: Rgba,
    family: &str,
    weight: FontWeight,
) -> gpui::ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..font(family.to_owned())
        },
        color: Hsla::from(color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        px(size_px),
        &[run],
        None,
    )
}

/// Measures the width of a single-line text run.
pub(crate) fn measure_text(
    window: &Window,
    text: &str,
    size_px: f32,
    color: Rgba,
    family: &str,
    weight: FontWeight,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    shape_line(window, text, size_px, color, family, weight)
        .width()
        .as_f32()
}

/// Paints single-line text. `(x, y)` is the anchor point; `y` is the vertical
/// centre of the line.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    x: f32,
    y: f32,
    size_px: f32,
    color: Rgba,
    family: &str,
    weight: FontWeight,
    anchor: TextAnchor,
) {
    if text.is_empty() {
        return;
    }
    let line = shape_line(window, text, size_px, color, family, weight);
    let width = line.width().as_f32();
    let left = match anchor {
        TextAnchor::Start => x,
        TextAnchor::Middle => x - width * 0.5,
        TextAnchor::End => x - width,
    };
    let top = y - size_px * 0.85;
    let _ = line.paint(
        point(px(left), px(top)),
        px(size_px * 1.25),
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    );
}
