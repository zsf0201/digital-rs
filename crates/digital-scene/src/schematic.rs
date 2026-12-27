//! Scene model built from parsed `.dig` circuits.

use crate::camera::Camera;
use crate::draw::{DrawCommand, DrawOptions, TextAlign, build_draw_list};
use crate::geom::{Rect, Vec2};
use crate::hit_test::{BoxSelectMode, Hit, Selection};
use crate::palette::Palette;
use crate::shapes::{
    HALF_SIZE, IO_HALF, SIZE, const_local_body, inverse_transform_point, inverse_transform_rect,
    is_gate, short_type_name, small_local_body, transform_point, transform_rect,
};
use digital_components::pins::{
    ElemPin, PinDir, custom_element_pins, element_pins, is_ignored_element, subcircuit_ports,
};
use digital_core::attrs::Attrs;
use digital_core::model::Pull;
use digital_formats::{CircuitData, DigElement};
use std::collections::HashMap;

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
    Switch,
    Clock,
    Const,
    Tunnel,
    Rectangle,
    Text,
    Relay,
    RelayDT,
    FetN,
    FetP,
    FgFetN,
    FgFetP,
    Diode,
    DiodeForward,
    DiodeBackward,
    Fuse,
    PullUp,
    PullDown,
    Probe,
    PinControl,
    Muxer,
    Demuxer,
    Splitter,
    BusSplitter,
    Driver,
    DriverInvSel,
    Break,
    Delay,
    SwitchDT,
    TransGate,
    BitSel,
    Button,
    ButtonLED,
    LightBulb,
    RgbLed,
    PolarityLed,
    Reset,
    Ground,
    Vdd,
    NotConnected,
    Scope,
    AsyncClock,
    DipSwitch,
    Generic,
    Minimized,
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
            "Switch" => Self::Switch,
            "Clock" => Self::Clock,
            "Const" => Self::Const,
            "Tunnel" => Self::Tunnel,
            "Rectangle" => Self::Rectangle,
            "Text" => Self::Text,
            "Relay" => Self::Relay,
            "RelayDT" => Self::RelayDT,
            "NFET" => Self::FetN,
            "PFET" => Self::FetP,
            "FGNFET" => Self::FgFetN,
            "FGPFET" => Self::FgFetP,
            "Diode" => Self::Diode,
            "DiodeForward" => Self::DiodeForward,
            "DiodeBackward" => Self::DiodeBackward,
            "Fuse" => Self::Fuse,
            "PullUp" => Self::PullUp,
            "PullDown" => Self::PullDown,
            "Probe" => Self::Probe,
            "PinControl" => Self::PinControl,
            "Multiplexer" => Self::Muxer,
            "Demultiplexer" | "Decoder" => Self::Demuxer,
            "Splitter" => Self::Splitter,
            "BusSplitter" => Self::BusSplitter,
            "Driver" => Self::Driver,
            "DriverInvSel" => Self::DriverInvSel,
            "Break" => Self::Break,
            "Delay" => Self::Delay,
            "SwitchDT" => Self::SwitchDT,
            "TransGate" => Self::TransGate,
            "BitSelector" => Self::BitSel,
            "Button" => Self::Button,
            "ButtonLED" => Self::ButtonLED,
            "LightBulb" => Self::LightBulb,
            "RGBLED" => Self::RgbLed,
            "PolarityAwareLED" => Self::PolarityLed,
            "Reset" => Self::Reset,
            "Ground" => Self::Ground,
            "VDD" => Self::Vdd,
            "NotConnected" => Self::NotConnected,
            "ScopeTrigger" => Self::Scope,
            "AsyncSeq" => Self::AsyncClock,
            "DipSwitch" => Self::DipSwitch,
            _ => Self::Generic,
        }
    }

    /// True for elements drawn with a dedicated symbol instead of the generic
    /// labelled rectangle.
    pub fn is_custom_symbol(self) -> bool {
        matches!(
            self,
            Self::Relay
                | Self::RelayDT
                | Self::FetN
                | Self::FetP
                | Self::FgFetN
                | Self::FgFetP
                | Self::Diode
                | Self::DiodeForward
                | Self::DiodeBackward
                | Self::Fuse
                | Self::PullUp
                | Self::PullDown
                | Self::Probe
                | Self::PinControl
                | Self::Muxer
                | Self::Demuxer
                | Self::Splitter
                | Self::BusSplitter
                | Self::Driver
                | Self::DriverInvSel
                | Self::Break
                | Self::Delay
                | Self::SwitchDT
                | Self::TransGate
                | Self::BitSel
                | Self::Button
                | Self::ButtonLED
                | Self::LightBulb
                | Self::RgbLed
                | Self::PolarityLed
                | Self::Reset
                | Self::Ground
                | Self::Vdd
                | Self::NotConnected
                | Self::Scope
                | Self::AsyncClock
                | Self::DipSwitch
        )
    }
}

/// Geometry of a `shapeType=MINIMIZED` subcircuit instance
/// (`draw/shapes/MinimizedShape.java`).
#[derive(Clone, Debug)]
pub struct MinimizedShape {
    /// The child circuit scene (ports and ignored elements removed).
    pub child: Schematic,
    /// Minimum pin position in child-circuit coordinates.
    pub min: Vec2,
    /// Dashed outer rectangle in the element's local coordinates.
    pub outer: Vec<Vec2>,
    /// Label anchor in local coordinates (`CENTERBOTTOM`).
    pub label_pos: Vec2,
    /// Short-name anchor in local coordinates (`CENTERTOP`).
    pub text_pos: Vec2,
    /// Short name of the child circuit.
    pub name: String,
    /// Instance label.
    pub label: String,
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
    /// Present for `shapeType=MINIMIZED` subcircuit instances resolved with
    /// [`Schematic::from_circuit_with_children`].
    pub minimized: Option<MinimizedShape>,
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

/// Wire connection diagnostics used to visualise junctions and broken wires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConnectionMarks {
    /// Per wire: `(p1_dangling, p2_dangling)`.
    pub dangling: Vec<(bool, bool)>,
    /// Points where more than two wire endpoints meet (drawn as dots).
    pub junctions: Vec<Vec2>,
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
        Self::build(circuit, None, None)
    }

    /// Builds a scene with a custom pin resolver for subcircuit/unsupported
    /// elements. The closure returns pins with **absolute** world positions
    /// (e.g. from `custom_element_pins`), or `None` to fall back to
    /// `element_pins` and then to an empty pin list.
    pub fn from_circuit_with<F>(circuit: &CircuitData, custom_pins: F) -> Self
    where
        F: Fn(&DigElement) -> Option<Vec<ElemPin>>,
    {
        Self::build(circuit, Some(&custom_pins), None)
    }

    /// Builds a scene resolving subcircuit instances by file name through
    /// `child_circuit`. Pins are computed with `subcircuit_ports` and
    /// `custom_element_pins`; `shapeType=MINIMIZED` instances also get their
    /// inner circuit geometry and pins. Non-subcircuit or unresolved elements
    /// fall back to `element_pins`.
    pub fn from_circuit_with_children<'a, F>(circuit: &CircuitData, child_circuit: F) -> Self
    where
        F: Fn(&str) -> Option<&'a CircuitData> + 'a,
    {
        Self::build(circuit, None, Some(&child_circuit))
    }

    /// Builds a scene loading child circuits by file name through
    /// `load_child`. Subcircuit pins and `shapeType=MINIMIZED` geometry are
    /// resolved from the loaded child circuits.
    pub fn from_circuit_with_loader<F>(circuit: &CircuitData, load_child: F) -> Self
    where
        F: Fn(&str) -> Option<CircuitData>,
    {
        let mut children: HashMap<String, CircuitData> = HashMap::new();
        for el in &circuit.elements {
            if !el.element_name.ends_with(".dig") && element_pins(el).is_ok() {
                continue;
            }
            if children.contains_key(&el.element_name) {
                continue;
            }
            if let Some(child) = load_child(&el.element_name) {
                children.insert(el.element_name.clone(), child);
            }
        }
        Self::build(circuit, None, Some(&|name| children.get(name)))
    }

    fn build(
        circuit: &CircuitData,
        custom_pins: Option<&CustomPinFn<'_>>,
        child_circuit: Option<&ChildFn<'_>>,
    ) -> Self {
        let mut elements = Vec::new();
        for (index, el) in circuit.elements.iter().enumerate() {
            let child = child_circuit.and_then(|f| f(&el.element_name));
            let minimized = child.and_then(|child| {
                if shape_type_is_minimized(el, child) {
                    build_minimized(el, child)
                } else {
                    None
                }
            });
            let shape = if minimized.is_some() {
                ElementShape::Minimized
            } else {
                ElementShape::from_name(&el.element_name)
            };
            if is_ignored_element(&el.element_name)
                && !matches!(shape, ElementShape::Rectangle | ElementShape::Text)
            {
                continue;
            }
            let (minimized_shape, pins) = match minimized {
                Some((shape, pins)) => (Some(shape), pins),
                None => {
                    let pins = custom_pins
                        .and_then(|f| f(el))
                        .or_else(|| {
                            child.and_then(|child| {
                                let ports = subcircuit_ports(child).ok()?;
                                custom_element_pins(el, child, &ports).ok()
                            })
                        })
                        .or_else(|| element_pins(el).ok())
                        .unwrap_or_default();
                    (None, pins)
                }
            };
            let origin = Vec2::new(el.pos.0 as f32, el.pos.1 as f32);
            let rotation = el.attributes.rotation().rem_euclid(4) as u8;
            let mirror = el.attributes.mirror();
            let local_body = if let Some(m) = &minimized_shape {
                minimized_local_body(m, &pins, origin, rotation, mirror)
            } else {
                compute_local_body(shape, &el.attributes, &pins, origin, rotation, mirror)
            };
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
                minimized: minimized_shape,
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

    /// All hits at a screen position, ordered by priority.
    pub fn hit_test_all_screen(&self, screen: Vec2, camera: &Camera) -> Vec<Hit> {
        crate::hit_test::hit_test_all(self, camera.screen_to_world(screen), camera.zoom)
    }

    /// Box-select query in world coordinates; see [`BoxSelectMode`].
    pub fn box_select(&self, rect: Rect, mode: BoxSelectMode) -> Selection {
        crate::hit_test::box_select(self, rect, mode)
    }

    /// Wire indices with at least one endpoint attached to one of the given
    /// elements: the endpoint lies inside the element's body box (with a small
    /// tolerance) or exactly on one of its pins. Used to keep wires connected
    /// while elements are dragged.
    pub fn wires_attached_to(&self, elements: &[usize]) -> Vec<usize> {
        self.wire_attachments(elements)
            .into_iter()
            .map(|(wi, _, _)| wi)
            .collect()
    }

    /// Computes dangling wire endpoints and junction dots.
    ///
    /// A wire endpoint is connected when it sits on a pin, coincides with
    /// another wire endpoint, or lies on another wire segment.
    pub fn connection_marks(&self) -> ConnectionMarks {
        use std::collections::{HashMap, HashSet};
        let key = |p: Vec2| (p.x.round() as i64, p.y.round() as i64);
        let mut pins: HashSet<(i64, i64)> = HashSet::new();
        for el in &self.elements {
            for pin in &el.pins {
                pins.insert((pin.pos.0, pin.pos.1));
            }
        }
        let mut counts: HashMap<(i64, i64), u32> = HashMap::new();
        for &(a, b) in &self.wires {
            *counts.entry(key(a)).or_insert(0) += 1;
            *counts.entry(key(b)).or_insert(0) += 1;
        }
        let mut junctions: Vec<Vec2> = counts
            .iter()
            .filter(|(_, c)| **c > 2)
            .map(|(&(x, y), _)| Vec2::new(x as f32, y as f32))
            .collect();
        junctions.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let on_other_wire = |p: Vec2, skip: usize| -> bool {
            self.wires.iter().enumerate().any(|(wi, &(a, b))| {
                wi != skip && crate::geom::point_segment_distance(p, a, b) < 0.5
            })
        };
        let dangling: Vec<(bool, bool)> = self
            .wires
            .iter()
            .enumerate()
            .map(|(wi, &(a, b))| {
                let check = |p: Vec2| -> bool {
                    let k = key(p);
                    if pins.contains(&k) {
                        return false;
                    }
                    if counts.get(&k).copied().unwrap_or(0) >= 2 {
                        return false;
                    }
                    !on_other_wire(p, wi)
                };
                (check(a), check(b))
            })
            .collect();
        ConnectionMarks {
            dangling,
            junctions,
        }
    }

    /// Per-wire attachment flags `(wire_index, p1_attached, p2_attached)` for
    /// every wire with at least one endpoint attached to one of the given
    /// elements (see [`Self::wires_attached_to`]).
    pub fn wire_attachments(&self, elements: &[usize]) -> Vec<(usize, bool, bool)> {
        let mut out = Vec::new();
        if elements.is_empty() {
            return out;
        }
        let targets: Vec<&SchematicElement> = elements
            .iter()
            .filter_map(|&idx| self.element_by_index(idx))
            .collect();
        if targets.is_empty() {
            return out;
        }
        let attached = |p: Vec2| {
            targets.iter().any(|el| {
                el.body.expand(1.0).contains(p)
                    || el.pins.iter().any(|pin| {
                        (pin.pos.0 as f32 - p.x).abs() < 0.5 && (pin.pos.1 as f32 - p.y).abs() < 0.5
                    })
            })
        };
        for (wi, &(a, b)) in self.wires.iter().enumerate() {
            let a1 = attached(a);
            let a2 = attached(b);
            if a1 || a2 {
                out.push((wi, a1, a2));
            }
        }
        out
    }
}

type CustomPinFn<'a> = dyn Fn(&DigElement) -> Option<Vec<ElemPin>> + 'a;
type ChildFn<'a> = dyn Fn(&str) -> Option<&'a CircuitData> + 'a;

fn shape_type_is_minimized(el: &DigElement, child: &CircuitData) -> bool {
    let local = el.attributes.string("shapeType");
    let local = local.trim();
    if !local.is_empty() && local != "DEFAULT" {
        return local == "MINIMIZED";
    }
    child.attributes.string("shapeType").trim() == "MINIMIZED"
}

fn java_round_i64(x: f32) -> i64 {
    if x.is_nan() {
        return 0;
    }
    (x + 0.5).floor() as i64
}

fn minimized_to_grid(pos: (i64, i64), min: (i64, i64)) -> (i64, i64) {
    let dx = (pos.0 - min.0) / 2;
    let dy = (pos.1 - min.1) / 2;
    let grid = SIZE as i64;
    (
        java_round_i64(dx as f32 / SIZE) * grid,
        java_round_i64(dy as f32 / SIZE) * grid,
    )
}

fn transform_i64_point(
    p: (i64, i64),
    origin: (i64, i64),
    rotation: u8,
    mirror: bool,
) -> (i64, i64) {
    let (x, y) = if mirror { (p.0, -p.1) } else { p };
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    };
    (origin.0 + rx, origin.1 + ry)
}

fn minimized_short_name(child: &CircuitData) -> String {
    let label = child.attributes.label();
    if !label.is_empty() {
        return label;
    }
    child
        .origin
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| short_type_name(&s.to_string_lossy()).to_string())
        .unwrap_or_else(|| "circuit".to_string())
}

fn filtered_child_circuit(child: &CircuitData) -> CircuitData {
    CircuitData {
        version: child.version.clone(),
        attributes: child.attributes.clone(),
        elements: child
            .elements
            .iter()
            .filter(|e| {
                !matches!(
                    e.element_name.as_str(),
                    "In" | "Out"
                        | "Clock"
                        | "GenericCode"
                        | "GenericInitCode"
                        | "TestCase"
                        | "Testcase"
                )
            })
            .cloned()
            .collect(),
        wires: child.wires.clone(),
        origin: child.origin.clone(),
    }
}

fn build_minimized(el: &DigElement, child: &CircuitData) -> Option<(MinimizedShape, Vec<ElemPin>)> {
    let name = minimized_short_name(child);
    let mut pin_map: Vec<(String, (i64, i64))> = Vec::new();
    for e in &child.elements {
        if !matches!(e.element_name.as_str(), "In" | "Out" | "Clock") {
            continue;
        }
        let label = e.attributes.label();
        if pin_map.iter().any(|(n, _)| n == &label) {
            return None;
        }
        pin_map.push((label, e.pos));
    }
    let min = pin_map
        .iter()
        .map(|(_, p)| *p)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
        .unwrap_or((0, 0));
    let ports = subcircuit_ports(child).ok()?;
    let rotation = el.attributes.rotation().rem_euclid(4) as u8;
    let mirror = el.attributes.mirror();
    let mut pins = Vec::new();
    let mut local_pins: Vec<(i64, i64)> = Vec::new();
    for (port, dir) in ports
        .inputs
        .iter()
        .map(|p| (p, PinDir::Input))
        .chain(ports.outputs.iter().map(|p| (p, PinDir::Output)))
    {
        let pos = pin_map
            .iter()
            .find(|(n, _)| n == &port.name)
            .map(|(_, p)| *p)?;
        let local = minimized_to_grid(pos, min);
        local_pins.push(local);
        let world = transform_i64_point(local, el.pos, rotation, mirror);
        pins.push(ElemPin {
            name: port.name.clone(),
            dir,
            pos: world,
            pull: Pull::None,
        });
    }
    let filtered = filtered_child_circuit(child);
    let child_scene = Schematic::from_circuit(&filtered);
    let child_camera = Camera {
        center: Vec2::ZERO,
        zoom: 1.0,
        viewport_w: 0.0,
        viewport_h: 0.0,
    };
    let child_options = DrawOptions {
        show_grid: false,
        ..DrawOptions::default()
    };
    let child_list = build_draw_list(
        &child_scene,
        &child_camera,
        &Palette::default(),
        &child_options,
    );
    let mut min_max: Option<(i64, i64, i64, i64)> = None;
    let mut include = |x: f32, y: f32| {
        let x = java_round_i64(x);
        let y = java_round_i64(y);
        min_max = Some(match min_max {
            Some((min_x, min_y, max_x, max_y)) => {
                (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
            }
            None => (x, y, x, y),
        });
    };
    for cmd in &child_list {
        match cmd {
            DrawCommand::Line { from, to, .. } => {
                include(from.x, from.y);
                include(to.x, to.y);
            }
            DrawCommand::Path { points, .. } => {
                for p in points {
                    include(p.x, p.y);
                }
            }
            DrawCommand::Rect { rect, .. } => {
                include(rect.x, rect.y);
                include(rect.right(), rect.bottom());
            }
            DrawCommand::Circle { center, radius, .. } => {
                include(center.x - radius, center.y - radius);
                include(center.x + radius, center.y + radius);
            }
            DrawCommand::Text {
                text,
                position,
                size,
                align,
                ..
            } => {
                let w = crate::text::estimate_width(text, *size, false, false);
                let (x0, x1) = match align {
                    TextAlign::Left => (position.x, position.x + w),
                    TextAlign::Center => (position.x - w * 0.5, position.x + w * 0.5),
                    TextAlign::Right => (position.x - w, position.x),
                };
                include(x0, position.y - *size);
                include(x1, position.y);
            }
        }
    }
    for &(lx, ly) in &local_pins {
        include((lx * 2 + min.0) as f32, (ly * 2 + min.1) as f32);
    }
    let (min_x, min_y, max_x, max_y) = min_max.unwrap_or((min.0, min.1, min.0, min.1));
    let half = HALF_SIZE as i64;
    let outer_child = [
        (min_x, min_y - half),
        (min_x, max_y + half),
        (max_x, max_y + half),
        (max_x, min_y - half),
    ];
    let to_local = |p: (i64, i64)| -> Vec2 {
        Vec2::new((p.0 - min.0) as f32 * 0.5, (p.1 - min.1) as f32 * 0.5)
    };
    let outer: Vec<Vec2> = outer_child.iter().map(|&p| to_local(p)).collect();
    let x_mid = (min_x + max_x) / 2;
    let label_pos = Vec2::new(
        ((x_mid - min.0) / 2) as f32,
        (((min_y - half - min.1) / 2) - half / 2) as f32,
    );
    let text_pos = Vec2::new(
        ((x_mid - min.0) / 2) as f32,
        (((max_y + half - min.1) / 2) + half / 2) as f32,
    );
    let label = el.attributes.label();
    Some((
        MinimizedShape {
            child: child_scene,
            min: Vec2::new(min.0 as f32, min.1 as f32),
            outer,
            label_pos,
            text_pos,
            name,
            label,
        },
        pins,
    ))
}

fn minimized_local_body(
    m: &MinimizedShape,
    pins: &[ElemPin],
    origin: Vec2,
    rotation: u8,
    mirror: bool,
) -> Rect {
    let mut points: Vec<Vec2> = m.outer.clone();
    points.push(m.label_pos);
    points.push(m.text_pos);
    for p in pins {
        let world = Vec2::new(p.pos.0 as f32, p.pos.1 as f32);
        points.push(inverse_transform_point(world, origin, rotation, mirror));
    }
    let mut rect = Rect::from_points(&points)
        .unwrap_or_else(|| Rect::from_center(Vec2::ZERO, 2.0 * SIZE, 3.0 * SIZE));
    let label_size = crate::shapes::MINIMIZED_LABEL_SIZE;
    if !m.label.is_empty() {
        let w = crate::text::estimate_width(&m.label, label_size, false, false);
        let label_rect = Rect::new(
            m.label_pos.x - w * 0.5,
            m.label_pos.y - label_size,
            w,
            label_size,
        );
        rect = rect.union(label_rect);
    }
    if !m.name.is_empty() {
        let w = crate::text::estimate_width(&m.name, label_size, false, false);
        let name_rect = Rect::new(m.text_pos.x - w * 0.5, m.text_pos.y, w, label_size);
        rect = rect.union(name_rect);
    }
    rect
}

fn compute_local_body(
    shape: ElementShape,
    attrs: &Attrs,
    pins: &[ElemPin],
    origin: Vec2,
    rotation: u8,
    mirror: bool,
) -> Rect {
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
    if is_gate(shape) {
        let local: Vec<(PinDir, Vec2)> = pins
            .iter()
            .zip(local_pts.iter())
            .map(|(p, &pt)| (p.dir, pt))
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
        ElementShape::Switch => {
            let poles = attrs.int_or("poles", 1).max(1) as f32;
            return Rect::new(0.0, -32.0, 40.0, 44.0 + 40.0 * (poles - 1.0));
        }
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
        ElementShape::Relay
        | ElementShape::RelayDT
        | ElementShape::Muxer
        | ElementShape::Demuxer
        | ElementShape::Splitter
        | ElementShape::BusSplitter
        | ElementShape::SwitchDT => {
            let max_y = local_pts
                .iter()
                .map(|p| p.y)
                .fold(f32::NEG_INFINITY, f32::max);
            let max_y = if max_y.is_finite() { max_y } else { 0.0 };
            let (top, width, pad) = match shape {
                ElementShape::Relay | ElementShape::RelayDT => (-40.0, 40.0, 10.0),
                ElementShape::SwitchDT => (-30.0, 40.0, 10.0),
                ElementShape::Splitter | ElementShape::BusSplitter => (-4.0, 20.0, 8.0),
                _ => (-4.0, 40.0, 8.0),
            };
            let bottom = max_y + pad;
            return Rect::new(0.0, top, width, bottom - top);
        }
        _ => {}
    }

    if pins.is_empty() {
        return Rect::from_center(Vec2::ZERO, 2.0 * SIZE, 3.0 * SIZE);
    }
    let bounds = Rect::from_points(&local_pts).unwrap_or_else(|| Rect::new(0.0, 0.0, SIZE, SIZE));
    let min_x = bounds.x;
    let max_x = bounds.right();
    let left_right_only = max_x - min_x > 0.5
        && local_pts
            .iter()
            .all(|p| (p.x - min_x).abs() < 0.5 || (p.x - max_x).abs() < 0.5);
    if left_right_only {
        let left = 1.0;
        let right = if max_x > 0.5 {
            max_x - 1.0
        } else {
            max_x + 3.0 * SIZE - 1.0
        };
        let top = bounds.y - HALF_SIZE;
        let bottom = bounds.bottom() + HALF_SIZE;
        return Rect::new(
            left,
            top,
            (right - left).max(SIZE),
            (bottom - top).max(SIZE),
        );
    }
    let w = bounds.w.max(2.0 * SIZE);
    let h = (bounds.h + 2.0 * IO_HALF).max(3.0 * SIZE);
    Rect::new(bounds.x, bounds.y - IO_HALF, w, h)
}
