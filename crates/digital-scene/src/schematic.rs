//! Scene model built from parsed `.dig` circuits.

use crate::camera::Camera;
use crate::geom::{Rect, Vec2};
use crate::hit_test::{BoxSelectMode, Hit, Selection};
use crate::shapes::{
    HALF_SIZE, IO_HALF, SIZE, const_local_body, inverse_transform_point, inverse_transform_rect,
    is_gate, small_local_body, transform_point, transform_rect,
};
use digital_components::pins::{
    ElemPin, PinDir, custom_element_pins, element_pins, is_ignored_element, subcircuit_ports,
};
use digital_core::attrs::Attrs;
use digital_formats::{CircuitData, DigElement};

/// Symbol family used to choose the drawn outline and local body geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementShape {
    And,
    Or,
    Xor,
    NAnd,
    NOr,
    XNOr,
    Not,
    Input,
    Output,
    Led,
    Clock,
    Const,
    Tunnel,
    Rectangle,
    Text,
    Generic,
}

impl ElementShape {
    /// Maps a `.dig` `<elementName>` to its symbol family (`"XOr"` maps to
    /// [`ElementShape::Xor`]).
    pub fn from_name(name: &str) -> Self {
        match name {
            "And" => Self::And,
            "Or" => Self::Or,
            "XOr" | "Xor" => Self::Xor,
            "NAnd" => Self::NAnd,
            "NOr" => Self::NOr,
            "XNOr" => Self::XNOr,
            "Not" => Self::Not,
            "In" => Self::Input,
            "Out" => Self::Output,
            "LED" => Self::Led,
            "Clock" => Self::Clock,
            "Const" => Self::Const,
            "Tunnel" => Self::Tunnel,
            "Rectangle" => Self::Rectangle,
            "Text" => Self::Text,
            _ => Self::Generic,
        }
    }
}

/// One visual element in world coordinates.
#[derive(Clone, Debug)]
pub struct SchematicElement {
    /// Index into the original `CircuitData::elements` slice.
    pub index: usize,
    pub element_name: String,
    /// Element origin (`pos` in the `.dig` file), in world coordinates.
    pub pos: Vec2,
    /// Quarter-turn rotation `0..3` (`attributes.rotation().rem_euclid(4)`).
    pub rotation: u8,
    pub mirror: bool,
    pub attributes: Attrs,
    /// Pins with already-transformed absolute coordinates (as returned by
    /// `element_pins` / `custom_element_pins`).
    pub pins: Vec<ElemPin>,
    pub shape: ElementShape,
    /// Axis-aligned world-space body bounding box (outline, excluding pin
    /// labels). Gate outlines stay inside this box.
    pub body: Rect,
    /// Local (unrotated, unmirrored, origin-relative) body rectangle.
    pub local_body: Rect,
}

impl SchematicElement {
    /// Transforms a local symbol point into world coordinates.
    pub fn local_to_world(&self, local: Vec2) -> Vec2 {
        transform_point(local, self.pos, self.rotation, self.mirror)
    }

    /// Transforms a world point into the element's local symbol coordinates.
    pub fn world_to_local(&self, world: Vec2) -> Vec2 {
        inverse_transform_point(world, self.pos, self.rotation, self.mirror)
    }

    /// Transforms a local rectangle to its axis-aligned world bounding box.
    pub fn local_rect_to_world(&self, local: Rect) -> Rect {
        transform_rect(local, self.pos, self.rotation, self.mirror)
    }

    /// Inverse of [`Self::local_rect_to_world`].
    pub fn world_rect_to_local(&self, world: Rect) -> Rect {
        inverse_transform_rect(world, self.pos, self.rotation, self.mirror)
    }

    /// World position of pin `pin_index` (`ElemPin::pos` as `f32`).
    pub fn pin_world_pos(&self, pin_index: usize) -> Option<Vec2> {
        self.pins
            .get(pin_index)
            .map(|p| Vec2::new(p.pos.0 as f32, p.pos.1 as f32))
    }

    /// Pin position in local symbol coordinates (before mirror/rotate).
    pub fn pin_local_pos(&self, pin_index: usize) -> Option<Vec2> {
        self.pin_world_pos(pin_index)
            .map(|p| self.world_to_local(p))
    }

    /// Non-multilingual `Label` attribute (empty string when unset).
    pub fn label(&self) -> String {
        crate::text::eval_multilingual(&self.attributes.label())
    }
}

/// A schematic extracted from `CircuitData` for rendering and hit testing.
#[derive(Clone, Debug, Default)]
pub struct Schematic {
    /// Visible elements. Non-drawing `is_ignored_element` entries (test cases,
    /// code blocks, etc.) are skipped; `Rectangle` and `Text` are kept. Each
    /// element's `index` is its original `CircuitData::elements` index.
    pub elements: Vec<SchematicElement>,
    /// Wire endpoints `(start, end)` in world coordinates, one per
    /// `CircuitData::wires` entry (so slice position == wire index).
    pub wires: Vec<(Vec2, Vec2)>,
    /// Overall world bounding box covering bodies, pins and wires
    /// (`Rect::ZERO` for an empty circuit).
    pub bbox: Rect,
}

impl Schematic {
    /// Builds a scene using `element_pins`. Unsupported element pin layouts
    /// (such as subcircuit instances without a resolver) keep an empty pin
    /// list and still get a generic body.
    pub fn from_circuit(circuit: &CircuitData) -> Self {
        Self::build(circuit, None)
    }

    /// Builds a scene with a custom pin resolver for subcircuit/unsupported
    /// elements. The closure returns pins with **absolute** world positions
    /// (e.g. from `custom_element_pins`), or `None` to fall back to
    /// `element_pins` and then to an empty pin list.
    pub fn from_circuit_with<F>(circuit: &CircuitData, custom_pins: F) -> Self
    where
        F: Fn(&DigElement) -> Option<Vec<ElemPin>>,
    {
        Self::build(circuit, Some(&custom_pins))
    }

    /// Builds a scene resolving subcircuit instances by file name through
    /// `child_circuit`. Pins are computed with `subcircuit_ports` and
    /// `custom_element_pins`; non-subcircuit or unresolved elements fall back
    /// to `element_pins`.
    pub fn from_circuit_with_children<'a, F>(circuit: &CircuitData, child_circuit: F) -> Self
    where
        F: Fn(&str) -> Option<&'a CircuitData>,
    {
        Self::from_circuit_with(circuit, |el| {
            let child = child_circuit(&el.element_name)?;
            let ports = subcircuit_ports(child).ok()?;
            custom_element_pins(el, child, &ports).ok()
        })
    }

    fn build(circuit: &CircuitData, custom_pins: Option<&CustomPinFn<'_>>) -> Self {
        let mut elements = Vec::new();
        for (index, el) in circuit.elements.iter().enumerate() {
            let shape = ElementShape::from_name(&el.element_name);
            if is_ignored_element(&el.element_name)
                && !matches!(shape, ElementShape::Rectangle | ElementShape::Text)
            {
                continue;
            }
            let pins = custom_pins
                .and_then(|f| f(el))
                .or_else(|| element_pins(el).ok())
                .unwrap_or_default();
            let origin = Vec2::new(el.pos.0 as f32, el.pos.1 as f32);
            let rotation = el.attributes.rotation().rem_euclid(4) as u8;
            let mirror = el.attributes.mirror();
            let local_body =
                compute_local_body(shape, &el.attributes, &pins, origin, rotation, mirror);
            let body = transform_rect(local_body, origin, rotation, mirror);
            elements.push(SchematicElement {
                index,
                element_name: el.element_name.clone(),
                pos: origin,
                rotation,
                mirror,
                attributes: el.attributes.clone(),
                pins,
                shape,
                body,
                local_body,
            });
        }

        let wires: Vec<(Vec2, Vec2)> = circuit
            .wires
            .iter()
            .map(|w| {
                (
                    Vec2::new(w.p1.0 as f32, w.p1.1 as f32),
                    Vec2::new(w.p2.0 as f32, w.p2.1 as f32),
                )
            })
            .collect();

        let mut bbox: Option<Rect> = None;
        let mut include = |r: Rect| {
            bbox = Some(match bbox {
                Some(b) => b.union(r),
                None => r,
            });
        };
        for el in &elements {
            include(el.body);
            for p in &el.pins {
                let pt = Vec2::new(p.pos.0 as f32, p.pos.1 as f32);
                include(Rect::from_center(pt, 0.0, 0.0));
            }
        }
        for &(a, b) in &wires {
            include(Rect::from_two(a, b));
        }

        Self {
            elements,
            wires,
            bbox: bbox.unwrap_or(Rect::ZERO),
        }
    }

    /// Finds an element by its top-level `SchematicElement::index`.
    pub fn element_by_index(&self, index: usize) -> Option<&SchematicElement> {
        self.elements.iter().find(|el| el.index == index)
    }

    /// Hit tests a world-space point at `zoom` (pixels per world unit).
    pub fn hit_test(&self, world: Vec2, zoom: f32) -> Option<Hit> {
        crate::hit_test::hit_test(self, world, zoom)
    }

    /// Hit tests a screen-space pixel using `camera` for unprojection and zoom.
    pub fn hit_test_screen(&self, screen: Vec2, camera: &Camera) -> Option<Hit> {
        self.hit_test(camera.screen_to_world(screen), camera.zoom)
    }

    /// Box-select query in world coordinates; see [`BoxSelectMode`].
    pub fn box_select(&self, rect: Rect, mode: BoxSelectMode) -> Selection {
        crate::hit_test::box_select(self, rect, mode)
    }
}

type CustomPinFn<'a> = dyn Fn(&DigElement) -> Option<Vec<ElemPin>> + 'a;

fn compute_local_body(
    shape: ElementShape,
    attrs: &Attrs,
    pins: &[ElemPin],
    origin: Vec2,
    rotation: u8,
    mirror: bool,
) -> Rect {
    if is_gate(shape) {
        let local: Vec<(PinDir, Vec2)> = pins
            .iter()
            .map(|p| {
                (
                    p.dir,
                    inverse_transform_point(
                        Vec2::new(p.pos.0 as f32, p.pos.1 as f32),
                        origin,
                        rotation,
                        mirror,
                    ),
                )
            })
            .collect();
        let in_xs: Vec<f32> = local
            .iter()
            .filter(|(d, _)| *d != PinDir::Output)
            .map(|(_, p)| p.x)
            .collect();
        let out_pts: Vec<Vec2> = local
            .iter()
            .filter(|(d, _)| *d == PinDir::Output)
            .map(|(_, p)| *p)
            .collect();
        let in_min_x = in_xs.iter().copied().fold(f32::INFINITY, f32::min);
        let in_min_x = if in_min_x.is_finite() { in_min_x } else { 0.0 };
        let in_min_y = local
            .iter()
            .filter(|(d, _)| *d != PinDir::Output)
            .map(|(_, p)| p.y)
            .fold(f32::INFINITY, f32::min);
        let in_max_y = local
            .iter()
            .filter(|(d, _)| *d != PinDir::Output)
            .map(|(_, p)| p.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let (in_min_y, in_max_y) = if in_min_y.is_finite() && in_max_y.is_finite() {
            (in_min_y, in_max_y)
        } else {
            (-IO_HALF, IO_HALF)
        };
        let out_x = out_pts
            .iter()
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let out_x = if out_x.is_finite() {
            out_x
        } else {
            in_min_x + 3.0 * SIZE
        };

        let left = in_min_x + HALF_SIZE;
        let right_margin = if crate::shapes::gate_has_inverted_output(shape) {
            2.0 * HALF_SIZE
        } else {
            HALF_SIZE
        };
        let mut right = out_x - right_margin;
        if right < left + SIZE {
            right = (left + SIZE).min(out_x - 4.0).max(left + 4.0);
        }
        let top = in_min_y - IO_HALF;
        let bottom = (in_max_y + IO_HALF).max(top + SIZE);
        return Rect::new(left, top, right - left, bottom - top);
    }

    if let Some(r) = small_local_body(shape) {
        return r;
    }
    match shape {
        ElementShape::Const => return const_local_body(attrs),
        ElementShape::Rectangle => {
            let w = (attrs.int_or("RectWidth", 4).max(1) as f32) * SIZE;
            let h = (attrs.int_or("RectHeight", 3).max(1) as f32) * SIZE;
            return Rect::new(0.0, 0.0, w, h);
        }
        ElementShape::Text => {
            let label = crate::text::eval_multilingual(&attrs.label());
            let size = attrs.int_or("textFontSize", 14).clamp(6, 72) as f32;
            let w = crate::text::estimate_width(&label, size, false, false).max(size);
            return Rect::new(0.0, -size, w, size * 1.2);
        }
        _ => {}
    }

    if pins.is_empty() {
        return Rect::from_center(Vec2::ZERO, 2.0 * SIZE, 3.0 * SIZE);
    }
    let local_pts: Vec<Vec2> = pins
        .iter()
        .map(|p| {
            inverse_transform_point(
                Vec2::new(p.pos.0 as f32, p.pos.1 as f32),
                origin,
                rotation,
                mirror,
            )
        })
        .collect();
    let bounds = Rect::from_points(&local_pts).unwrap_or_else(|| Rect::new(0.0, 0.0, SIZE, SIZE));
    let w = bounds.w.max(2.0 * SIZE);
    let h = (bounds.h + 2.0 * IO_HALF).max(3.0 * SIZE);
    Rect::new(bounds.x, bounds.y - IO_HALF, w, h)
}
