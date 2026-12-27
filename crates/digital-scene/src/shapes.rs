//! Shared symbol geometry: element transforms, special-shape outlines and
//! naming helpers used by both the scene builder and the draw list builder.
//!
//! All local coordinates are relative to the element origin (`pos`) before
//! `mirror -> rotate -> translate` is applied, exactly like
//! `digital_components::pins::element_pins`.

use crate::geom::{Rect, Vec2};
use crate::schematic::ElementShape;
use crate::text::estimate_width;
use digital_core::attrs::Attrs;

/// Pin raster in world units (`GenericShape.SIZE`).
pub(crate) const SIZE: f32 = 20.0;
/// Half of the pin raster; distance between a pin and its inverter bubble.
pub(crate) const HALF_SIZE: f32 = 10.0;
/// Half extent of the square input/output/clock bodies (Java `OUT_SIZE`).
pub(crate) const IO_HALF: f32 = 15.0;

/// Scale applied to the embedded child circuit of a `MINIMIZED` shape.
pub(crate) const MINIMIZED_SCALE: f32 = 0.5;
/// Stroke-width scale for the embedded child circuit and dashed outer frame.
pub(crate) const MINIMIZED_STROKE_SCALE: f32 = 0.5;
/// Font-size scale for text inside the embedded child circuit.
pub(crate) const MINIMIZED_FONT_SCALE: f32 = 0.5;
/// Smallest font size used for text inside a `MINIMIZED` shape.
pub(crate) const MINIMIZED_MIN_FONT: f32 = 6.0;
/// Dash length of the `MINIMIZED` outer frame.
pub(crate) const MINIMIZED_DASH_LEN: f32 = 4.0;
/// Gap length of the `MINIMIZED` outer frame.
pub(crate) const MINIMIZED_DASH_GAP: f32 = 4.0;
/// Font size of the instance label and short name of a `MINIMIZED` shape.
pub(crate) const MINIMIZED_LABEL_SIZE: f32 = 12.0;

/// Applies mirror (negate y), rotation by 90° steps and translation in the
/// same order as `element_pins` (`mirror -> rotate -> translate`).
pub(crate) fn transform_point(p: Vec2, origin: Vec2, rotation: u8, mirror: bool) -> Vec2 {
    let (x, y) = if mirror { (p.x, -p.y) } else { (p.x, p.y) };
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    };
    Vec2::new(origin.x + rx, origin.y + ry)
}

/// Inverse of [`transform_point`].
pub(crate) fn inverse_transform_point(p: Vec2, origin: Vec2, rotation: u8, mirror: bool) -> Vec2 {
    let dx = p.x - origin.x;
    let dy = p.y - origin.y;
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (dx, dy),
        1 => (-dy, dx),
        2 => (-dx, -dy),
        _ => (dy, -dx),
    };
    if mirror {
        Vec2::new(rx, -ry)
    } else {
        Vec2::new(rx, ry)
    }
}

/// Transforms a local axis-aligned rectangle into a world-space rectangle.
pub(crate) fn transform_rect(local: Rect, origin: Vec2, rotation: u8, mirror: bool) -> Rect {
    let corners: Vec<Vec2> = local
        .corners()
        .iter()
        .map(|&c| transform_point(c, origin, rotation, mirror))
        .collect();
    Rect::from_points(&corners).unwrap_or(local)
}

/// Recovers the local rectangle from a world rectangle produced by
/// [`transform_rect`].
pub(crate) fn inverse_transform_rect(
    world: Rect,
    origin: Vec2,
    rotation: u8,
    mirror: bool,
) -> Rect {
    let corners: Vec<Vec2> = world
        .corners()
        .iter()
        .map(|&c| inverse_transform_point(c, origin, rotation, mirror))
        .collect();
    Rect::from_points(&corners).unwrap_or(world)
}

/// True for the seven gate shapes drawn with dedicated outlines.
pub(crate) fn is_gate(shape: ElementShape) -> bool {
    matches!(
        shape,
        ElementShape::And
            | ElementShape::Or
            | ElementShape::Xor
            | ElementShape::NAnd
            | ElementShape::NOr
            | ElementShape::XNOr
            | ElementShape::Not
    )
}

/// Gate shapes whose output pin carries an inversion bubble.
pub(crate) fn gate_has_inverted_output(shape: ElementShape) -> bool {
    matches!(
        shape,
        ElementShape::NAnd | ElementShape::NOr | ElementShape::XNOr | ElementShape::Not
    )
}

/// Local rectangle of the small fixed-size symbols (`In`, `Out`, `LED`,
/// `Clock`, `Tunnel` and the dedicated component symbols). `Const` depends on
/// the value text and is computed by [`const_local_body`]; shapes whose size
/// depends on attributes (Relay poles, Muxer inputs, ...) are handled in
/// `schematic::compute_local_body`.
pub(crate) fn small_local_body(shape: ElementShape) -> Option<Rect> {
    match shape {
        ElementShape::Input => Some(Rect::new(-31.0, -15.0, 30.0, 30.0)),
        ElementShape::Output => Some(Rect::new(1.0, -15.0, 30.0, 30.0)),
        ElementShape::Led => Some(Rect::new(1.0, -10.0, 20.0, 20.0)),
        ElementShape::Clock => Some(Rect::new(-31.0, -15.0, 30.0, 30.0)),
        ElementShape::Tunnel => Some(Rect::new(0.0, -8.0, 14.0, 16.0)),
        ElementShape::FetN | ElementShape::FetP | ElementShape::FgFetN | ElementShape::FgFetP => {
            Some(Rect::new(0.0, 0.0, 20.0, 40.0))
        }
        ElementShape::Diode | ElementShape::DiodeBackward => {
            Some(Rect::new(-10.0, -20.0, 20.0, 20.0))
        }
        ElementShape::DiodeForward => Some(Rect::new(-10.0, 0.0, 20.0, 20.0)),
        ElementShape::Fuse => Some(Rect::new(0.0, -5.0, 20.0, 10.0)),
        ElementShape::PullUp => Some(Rect::new(-10.0, -49.0, 20.0, 49.0)),
        ElementShape::PullDown => Some(Rect::new(-10.0, 0.0, 20.0, 42.0)),
        ElementShape::Probe => Some(Rect::new(0.0, -12.0, 30.0, 24.0)),
        ElementShape::PinControl => Some(Rect::new(0.0, -20.0, 60.0, 40.0)),
        ElementShape::Driver | ElementShape::DriverInvSel => {
            Some(Rect::new(-20.0, -12.0, 40.0, 24.0))
        }
        ElementShape::Break => Some(Rect::new(2.0, -15.0, 30.0, 30.0)),
        ElementShape::Delay => Some(Rect::new(0.0, -10.0, 40.0, 20.0)),
        ElementShape::TransGate => Some(Rect::new(0.0, -20.0, 40.0, 40.0)),
        ElementShape::BitSel => Some(Rect::new(0.0, -30.0, 40.0, 60.0)),
        ElementShape::Button => Some(Rect::new(-39.0, -23.0, 38.0, 38.0)),
        ElementShape::ButtonLED => Some(Rect::new(-39.0, -23.0, 38.0, 46.0)),
        ElementShape::LightBulb => Some(Rect::new(-18.0, 0.0, 36.0, 40.0)),
        ElementShape::RgbLed => Some(Rect::new(0.0, -20.0, 21.0, 40.0)),
        ElementShape::PolarityLed => Some(Rect::new(-7.0, 0.0, 14.0, 80.0)),
        ElementShape::Reset => Some(Rect::new(-51.0, -15.0, 49.0, 30.0)),
        ElementShape::Ground => Some(Rect::new(-10.0, -2.0, 20.0, 14.0)),
        ElementShape::Vdd => Some(Rect::new(-10.0, -18.0, 20.0, 22.0)),
        ElementShape::NotConnected => Some(Rect::new(-6.0, -6.0, 12.0, 12.0)),
        ElementShape::Scope => Some(Rect::new(0.0, -40.0, 80.0, 50.0)),
        ElementShape::AsyncClock => Some(Rect::new(10.0, 10.0, 80.0, 40.0)),
        ElementShape::DipSwitch => Some(Rect::new(-61.0, -10.0, 61.0, 20.0)),
        _ => None,
    }
}

/// Formats the value shown inside a `Const` element (binary `0`/`1` for one
/// bit, lower-case hex for multi-bit constants).
pub(crate) fn const_value_text(attrs: &Attrs) -> String {
    let bits = attrs.bits();
    let raw = attrs.int_or("Value", 1) as u64;
    let mask = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits).wrapping_sub(1)
    };
    let val = raw & mask;
    if bits > 1 {
        format!("{val:x}")
    } else {
        format!("{}", val & 1)
    }
}

/// Local body rectangle of a `Const` element, sized to fit its value text.
pub(crate) fn const_local_body(attrs: &Attrs) -> Rect {
    let text = const_value_text(attrs);
    let w = estimate_width(&text, 13.0, true, false).ceil().max(8.0);
    Rect::new(-(w + 6.0), -10.0, w + 4.0, 20.0)
}

/// Quadratic Bézier interpolation.
pub(crate) fn quad_bezier(p0: Vec2, p1: Vec2, p2: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    p0.scale(u * u) + p1.scale(2.0 * u * t) + p2.scale(t * t)
}

fn push_quad(out: &mut Vec<Vec2>, p0: Vec2, p1: Vec2, p2: Vec2, steps: usize, skip_first: bool) {
    let start = usize::from(skip_first);
    for i in start..=steps {
        let t = i as f32 / steps as f32;
        out.push(quad_bezier(p0, p1, p2, t));
    }
}

/// Outline of a rounded rectangle (clockwise from the top-right arc), used for
/// the Apple-style rounded component bodies and selection handles.
pub(crate) fn rounded_rect_points(rect: Rect, radius: f32) -> Vec<Vec2> {
    let r = radius.clamp(0.0, rect.w.min(rect.h) * 0.5);
    if r <= 0.01 {
        return rect.corners().to_vec();
    }
    let steps = 6;
    let mut pts = Vec::with_capacity(4 * (steps + 1));
    let corners = [
        (
            Vec2::new(rect.right() - r, rect.y + r),
            -std::f32::consts::FRAC_PI_2,
        ),
        (Vec2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (
            Vec2::new(rect.x + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
        ),
        (Vec2::new(rect.x + r, rect.y + r), std::f32::consts::PI),
    ];
    for (c, start) in corners {
        for i in 0..=steps {
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / steps as f32);
            pts.push(Vec2::new(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    pts
}

/// Outline of a gate in local coordinates.
#[derive(Clone, Debug)]
pub(crate) struct GateOutline {
    /// Closed body outline (fill + stroke).
    pub main: Vec<Vec2>,
    /// Optional open extra arc (XOR/XNOR back arc), stroke only.
    pub extra: Option<Vec<Vec2>>,
}

/// Back-curve x coordinate for an input pin at vertical fraction `t`
/// (`0` = top of the body, `1` = bottom).
pub(crate) fn gate_back_anchor_x(shape: ElementShape, body: Rect, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let w = body.w.max(1.0);
    let bulge = match shape {
        ElementShape::Or | ElementShape::NOr => 2.0 * t * (1.0 - t) * 0.35 * w,
        ElementShape::Xor | ElementShape::XNOr => 2.0 * t * (1.0 - t) * 0.24 * w,
        _ => 0.0,
    };
    body.x + bulge
}

/// Vertical position of the output tip / pin centre inside `body`.
pub(crate) fn gate_mid_y(body: Rect) -> f32 {
    body.y + body.h * 0.5
}

/// Builds the local outline for a gate body rectangle.
pub(crate) fn gate_outline_local(shape: ElementShape, body: Rect) -> GateOutline {
    let l = body.x;
    let t = body.y;
    let r = body.right();
    let b = body.bottom();
    let w = (r - l).max(1.0);
    let h = (b - t).max(1.0);
    let cy = gate_mid_y(body);

    match shape {
        ElementShape::And | ElementShape::NAnd => {
            let rx = (w * 0.5).min(h * 0.5).max(2.0).min(w * 0.5);
            let ry = h * 0.5;
            let mut pts = Vec::with_capacity(32);
            pts.push(Vec2::new(l, t));
            pts.push(Vec2::new(r - rx, t));
            let steps = 28;
            for i in 1..=steps {
                let a =
                    -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / steps as f32);
                pts.push(Vec2::new(r - rx + rx * a.cos(), cy + ry * a.sin()));
            }
            pts.push(Vec2::new(l, b));
            GateOutline {
                main: pts,
                extra: None,
            }
        }
        ElementShape::Not => GateOutline {
            main: vec![Vec2::new(l, t), Vec2::new(r, cy), Vec2::new(l, b)],
            extra: None,
        },
        ElementShape::Or | ElementShape::NOr | ElementShape::Xor | ElementShape::XNOr => {
            let xor = matches!(shape, ElementShape::Xor | ElementShape::XNOr);
            let x0 = if xor { l + w * 0.12 } else { l };
            let wm = (r - x0).max(1.0);
            let mut pts = Vec::with_capacity(64);
            pts.push(Vec2::new(x0, t));
            // Top curve: (x0, t) -> tip (r, cy).
            push_quad(
                &mut pts,
                Vec2::new(x0, t),
                Vec2::new(x0 + 0.55 * wm, t),
                Vec2::new(r, cy),
                16,
                true,
            );
            // Bottom curve reversed: tip -> (x0, b).
            let bp0 = Vec2::new(x0, b);
            let bp1 = Vec2::new(x0 + 0.55 * wm, b);
            let tip = Vec2::new(r, cy);
            for i in 1..=16 {
                let tt = 1.0 - i as f32 / 16.0;
                pts.push(quad_bezier(bp0, bp1, tip, tt));
            }
            // Back curve: (x0, b) -> (x0, t).
            let back_c = if xor { 0.20 * w } else { 0.35 * w };
            let back_p1 = Vec2::new(x0 + back_c, cy);
            for i in 1..16 {
                let tt = i as f32 / 16.0;
                pts.push(quad_bezier(Vec2::new(x0, b), back_p1, Vec2::new(x0, t), tt));
            }
            let extra = if xor {
                let mut arc = Vec::new();
                push_quad(
                    &mut arc,
                    Vec2::new(l, t),
                    Vec2::new(l + 0.24 * w, cy),
                    Vec2::new(l, b),
                    16,
                    false,
                );
                Some(arc)
            } else {
                None
            };
            GateOutline { main: pts, extra }
        }
        _ => GateOutline {
            main: body.corners().to_vec(),
            extra: None,
        },
    }
}

/// Strips directory components and a trailing `.dig` suffix from an element
/// name (`sub/FullAdder.dig` -> `FullAdder`).
pub(crate) fn short_type_name(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let bytes = base.as_bytes();
    if bytes.len() > 4 && base[bytes.len() - 4..].eq_ignore_ascii_case(".dig") {
        &base[..bytes.len() - 4]
    } else {
        base
    }
}

/// Compact type name shown inside generic component bodies.
pub(crate) fn display_type_label(name: &str) -> String {
    let short = short_type_name(name);
    match short {
        "Multiplexer" => "MUX".to_string(),
        "Demultiplexer" => "DMUX".to_string(),
        "Decoder" => "DEC".to_string(),
        "BusSplitter" => "SPLIT".to_string(),
        "Splitter" => String::new(),
        "RegisterFile" => "Register".to_string(),
        "PriorityEncoder" => "Priority".to_string(),
        "LookUpTable" => "LUT".to_string(),
        "BitExtender" => "SignEx".to_string(),
        "BitCount" => "Bit count".to_string(),
        "BarrelShifter" => "Shift".to_string(),
        "Comparator" => "Comp".to_string(),
        "CounterPreset" => "Counter".to_string(),
        "RS_FF" | "RS_FF_AS" => "RS".to_string(),
        "JK_FF" => "JK".to_string(),
        "JK_FF_AS" => "JK-AS".to_string(),
        "D_FF" => "D".to_string(),
        "D_FF_AS" => "D-AS".to_string(),
        "T_FF" => "T".to_string(),
        "Monoflop" => "Mono".to_string(),
        "Register" => "Reg".to_string(),
        "ROMDualPort" => "ROM".to_string(),
        "RAMDualPort" | "BlockRAMDualPort" | "RAMSinglePort" | "RAMSinglePortSel"
        | "RAMDualAccess" | "RAMAsync" => "RAM".to_string(),
        "EEPROMDualPort" => "EEPROM".to_string(),
        "ScopeTrigger" => "Scope".to_string(),
        other => other.to_string(),
    }
}

/// Visible label of a `Tunnel`: the `NetName` attribute is the net name,
/// falling back to `Label` and finally `"Tunnel"`.
pub(crate) fn tunnel_display_label(attrs: &Attrs) -> String {
    let net = attrs.string("NetName");
    let net = net.trim();
    if !net.is_empty() {
        return net.to_string();
    }
    let label = attrs.label();
    let label = label.trim();
    if !label.is_empty() {
        return label.to_string();
    }
    "Tunnel".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "expected {b}, got {a}");
    }

    #[test]
    fn transforms_match_pins_rs() {
        // Same cases as digital_components::pins::transform.
        for rotation in 0..4u8 {
            for mirror in [false, true] {
                let origin = Vec2::new(100.0, 200.0);
                let local = Vec2::new(20.0, 40.0);
                let world = transform_point(local, origin, rotation, mirror);
                // Java: mirror first, then rotate: r1 -> (y, -x).
                let expected = match rotation {
                    0 => Vec2::new(100.0 + 20.0, 200.0 + if mirror { -40.0 } else { 40.0 }),
                    1 => {
                        let y = if mirror { -40.0 } else { 40.0 };
                        Vec2::new(100.0 + y, 200.0 - 20.0)
                    }
                    2 => Vec2::new(100.0 - 20.0, 200.0 - if mirror { -40.0 } else { 40.0 }),
                    _ => {
                        let y = if mirror { -40.0 } else { 40.0 };
                        Vec2::new(100.0 - y, 200.0 + 20.0)
                    }
                };
                approx(world.x, expected.x);
                approx(world.y, expected.y);
                let back = inverse_transform_point(world, origin, rotation, mirror);
                approx(back.x, local.x);
                approx(back.y, local.y);
            }
        }
    }

    #[test]
    fn rect_round_trip_through_rotation_and_mirror() {
        let local = Rect::new(-10.0, -4.0, 30.0, 16.0);
        let origin = Vec2::new(50.0, 60.0);
        for rotation in 0..4u8 {
            for mirror in [false, true] {
                let world = transform_rect(local, origin, rotation, mirror);
                let back = inverse_transform_rect(world, origin, rotation, mirror);
                approx(back.x, local.x);
                approx(back.y, local.y);
                approx(back.w, local.w);
                approx(back.h, local.h);
            }
        }
        // Rotating the input box by 2 moves it to the right of its pin.
        let in_world = transform_rect(
            small_local_body(ElementShape::Input).unwrap(),
            Vec2::ZERO,
            2,
            false,
        );
        assert_eq!(in_world, Rect::new(1.0, -15.0, 30.0, 30.0));
        // Rotation 1: local (-31..-1, -15..15) -> world x -15..15, y 1..31.
        let rot1 = transform_rect(
            small_local_body(ElementShape::Input).unwrap(),
            Vec2::ZERO,
            1,
            false,
        );
        assert_eq!(rot1, Rect::new(-15.0, 1.0, 30.0, 30.0));
    }

    #[test]
    fn gate_outlines_are_closed_and_reach_pin_edges() {
        let body = Rect::new(0.0, 0.0, 60.0, 40.0);
        for shape in [
            ElementShape::And,
            ElementShape::NAnd,
            ElementShape::Or,
            ElementShape::NOr,
            ElementShape::Xor,
            ElementShape::XNOr,
        ] {
            let o = gate_outline_local(shape, body);
            assert!(o.main.len() >= 20, "{shape:?} has too few outline points");
            // Output tip touches the right body edge at mid height.
            let max_x = o.main.iter().fold(f32::MIN, |m, p| m.max(p.x));
            assert!((max_x - 60.0).abs() < 0.5, "{shape:?} tip at {max_x}");
            // All points stay inside the body rectangle (within tiny eps).
            for p in &o.main {
                assert!(p.x >= -0.01 && p.x <= 60.01 && p.y >= -0.01 && p.y <= 40.01);
            }
            if matches!(shape, ElementShape::Xor | ElementShape::XNOr) {
                assert!(o.extra.is_some());
            } else {
                assert!(o.extra.is_none());
            }
        }
        let not = gate_outline_local(ElementShape::Not, Rect::new(0.0, -10.0, 20.0, 20.0));
        assert_eq!(
            not.main,
            vec![
                Vec2::new(0.0, -10.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(0.0, 10.0)
            ]
        );
    }

    #[test]
    fn names_and_const_formatting() {
        assert_eq!(short_type_name("sub/FullAdder.dig"), "FullAdder");
        assert_eq!(short_type_name("FullAdder.DIG"), "FullAdder");
        assert_eq!(short_type_name("And"), "And");
        assert_eq!(display_type_label("Multiplexer"), "MUX");
        assert_eq!(display_type_label("And"), "And");

        let mut a = Attrs::new();
        assert_eq!(const_value_text(&a), "1");
        a.insert("Value", digital_core::attrs::AttrValue::text("10"));
        assert_eq!(const_value_text(&a), "0");
        a.insert("Bits", digital_core::attrs::AttrValue::text("8"));
        assert_eq!(const_value_text(&a), "a");
        a.insert("NetName", digital_core::attrs::AttrValue::text("BUS"));
        assert_eq!(tunnel_display_label(&a), "BUS");
    }
}
