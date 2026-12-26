//! Point hit testing and rubber-band box selection.

use crate::geom::{Rect, Vec2, point_on_segment, point_segment_distance, segment_intersects_rect};
use crate::schematic::Schematic;

/// Pin pick radius in screen pixels (converted to world units via zoom).
pub const PIN_HIT_RADIUS_PX: f32 = 8.0;
/// Wire pick distance in screen pixels (converted to world units via zoom).
pub const WIRE_HIT_RADIUS_PX: f32 = 4.0;

/// Result of a point hit test.
///
/// `element` fields hold [`crate::SchematicElement::index`] (the index into
/// the original `CircuitData::elements`), while `pin_index` indexes that
/// element's `pins` slice and `Wire(usize)` indexes `Schematic::wires`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Pin { element: usize, pin_index: usize },
    Element(usize),
    Wire(usize),
}

/// Box-selection matching rule (rectangles are normalized first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxSelectMode {
    /// Select items that intersect or touch the box boundary.
    Intersect,
    /// Select only items fully contained inside the box (inclusive bounds).
    Contain,
}

/// Indices returned by a box selection: top-level element indices and
/// `Schematic::wires` indices, in ascending order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub elements: Vec<usize>,
    pub wires: Vec<usize>,
}

fn positive_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 1e-6 {
        zoom
    } else {
        1.0
    }
}

/// Hit tests a world point `p` at `zoom` (screen pixels per world unit).
///
/// Priority: nearest pin within [`PIN_HIT_RADIUS_PX`] screen pixels, then the
/// topmost drawn element body containing `p`, then the closest wire segment
/// within [`WIRE_HIT_RADIUS_PX`] screen pixels.
pub fn hit_test(schematic: &Schematic, p: Vec2, zoom: f32) -> Option<Hit> {
    let z = positive_zoom(zoom);
    let pin_radius = PIN_HIT_RADIUS_PX / z;

    let mut best_pin: Option<(f32, usize, usize, usize)> = None;
    for (slot, el) in schematic.elements.iter().enumerate() {
        for (pin_index, pin) in el.pins.iter().enumerate() {
            let pos = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
            let d = p.distance(pos);
            if d > pin_radius {
                continue;
            }
            let key = (d, slot, pin_index);
            let better = match best_pin {
                Some((bd, bs, bp, _)) => {
                    key.0 < bd - 1e-4
                        || ((key.0 - bd).abs() <= 1e-4
                            && (key.1 < bs || (key.1 == bs && key.2 < bp)))
                }
                None => true,
            };
            if better {
                best_pin = Some((d, slot, pin_index, el.index));
            }
        }
    }
    if let Some((_, _, pin_index, element_index)) = best_pin {
        return Some(Hit::Pin {
            element: element_index,
            pin_index,
        });
    }

    // Later elements are painted on top of earlier ones.
    for el in schematic.elements.iter().rev() {
        if el.body.contains(p) {
            return Some(Hit::Element(el.index));
        }
    }

    let wire_radius = WIRE_HIT_RADIUS_PX / z;
    let mut best_wire: Option<(f32, usize)> = None;
    for (index, &(a, b)) in schematic.wires.iter().enumerate() {
        if !point_on_segment(p, a, b, wire_radius) {
            continue;
        }
        let d = point_segment_distance(p, a, b);
        if best_wire.is_none_or(|(bd, _)| d < bd) {
            best_wire = Some((d, index));
        }
    }
    best_wire.map(|(_, i)| Hit::Wire(i))
}

/// Returns every hit at `p`, ordered by priority: pins by distance, then
/// elements topmost-first, then wires by distance. Used by the item picker
/// when several elements overlap at the clicked position.
pub fn hit_test_all(schematic: &Schematic, p: Vec2, zoom: f32) -> Vec<Hit> {
    let z = positive_zoom(zoom);
    let pin_radius = PIN_HIT_RADIUS_PX / z;
    let mut out = Vec::new();
    let mut pins: Vec<(f32, usize, usize, usize)> = Vec::new();
    for (slot, el) in schematic.elements.iter().enumerate() {
        for (pin_index, pin) in el.pins.iter().enumerate() {
            let pos = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
            let d = p.distance(pos);
            if d <= pin_radius {
                pins.push((d, slot, pin_index, el.index));
            }
        }
    }
    pins.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, _, pin_index, element_index) in pins {
        out.push(Hit::Pin {
            element: element_index,
            pin_index,
        });
    }
    for el in schematic.elements.iter().rev() {
        if el.body.contains(p) {
            out.push(Hit::Element(el.index));
        }
    }
    let wire_radius = WIRE_HIT_RADIUS_PX / z;
    let mut wires: Vec<(f32, usize)> = Vec::new();
    for (index, &(a, b)) in schematic.wires.iter().enumerate() {
        if point_on_segment(p, a, b, wire_radius) {
            wires.push((point_segment_distance(p, a, b), index));
        }
    }
    wires.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, i) in wires {
        out.push(Hit::Wire(i));
    }
    out
}

fn rect_contains_rect(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

/// Runs a box selection in world coordinates (normalized from `rect` even
/// when dragged up/left).
pub fn box_select(schematic: &Schematic, rect: Rect, mode: BoxSelectMode) -> Selection {
    let r = Rect::from_two(rect.min(), rect.max());
    let mut out = Selection::default();
    for el in &schematic.elements {
        let hit = match mode {
            BoxSelectMode::Intersect => el.body.intersects(r),
            BoxSelectMode::Contain => rect_contains_rect(r, el.body),
        };
        if hit {
            out.elements.push(el.index);
        }
    }
    for (i, &(a, b)) in schematic.wires.iter().enumerate() {
        let hit = match mode {
            BoxSelectMode::Intersect => segment_intersects_rect(a, b, r),
            BoxSelectMode::Contain => r.contains(a) && r.contains(b),
        };
        if hit {
            out.wires.push(i);
        }
    }
    out
}
