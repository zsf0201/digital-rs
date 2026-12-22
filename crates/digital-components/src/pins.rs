//! Pin geometry and element declarations (DIN / default symbols).
//!
//! Coordinates mirror the Java shape engine (`GenericShape.createPins`,
//! `InputShape`, `OutputShape`, `ClockShape`, `TunnelShape`, ...), with the
//! element rotation (`rotation` 0..3) and `mirror` transform applied the same
//! way as `VisualElement.getPins()`.

use digital_core::attrs::{AttrValue, Attrs};
use digital_core::bits::decode_with as bits_decode;
use digital_core::model::{CoreError, Pull};
use digital_formats::{CircuitData, DigElement};
use std::collections::HashMap;

/// Half raster: the Java `GenericShape.SIZE`.
pub const SIZE: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinDir {
    Input,
    Output,
}

#[derive(Clone, Debug)]
pub struct ElemPin {
    pub name: String,
    pub dir: PinDir,
    /// Absolute circuit coordinate after applying position/rotation/mirror.
    pub pos: (i64, i64),
    pub pull: Pull,
}

/// Parsed `InDefault` value (`<value v="1" z="false"/>` or text).
pub fn in_default(attrs: &Attrs) -> (u64, bool) {
    match attrs.get("InDefault") {
        Some(AttrValue::Tagged { attrs: ta, .. }) => {
            let raw = ta
                .iter()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.as_str())
                .unwrap_or("0");
            let z = ta
                .iter()
                .find(|(k, _)| k == "z")
                .map(|(_, v)| v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            let val = bits_decode(raw, true).unwrap_or(0);
            (val, z)
        }
        Some(v) => {
            let s = v.as_text().trim();
            if s.eq_ignore_ascii_case("z") {
                (0, true)
            } else {
                (bits_decode(s, true).unwrap_or(0), false)
            }
        }
        None => (0, false),
    }
}

/// Elements without electrical pins (drawing, test vectors, code fragments).
pub fn is_ignored_element(name: &str) -> bool {
    matches!(
        name,
        "Text"
            | "Rectangle"
            | "TestCase"
            | "Testcase"
            | "GenericCode"
            | "GenericInitCode"
            | "Data"
            | "ScopeTrigger"
    )
}

fn transform(p: (i64, i64), origin: (i64, i64), rotation: i64, mirror: bool) -> (i64, i64) {
    let (x, y) = p;
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    };
    let ry = if mirror { -ry } else { ry };
    (origin.0 + rx, origin.1 + ry)
}

/// Java `GenericShape.createPins`.
///
/// * `show_labels` - whether the shape was created with pin labels visible
///   (then the width comes from `explicit_width`); otherwise width is 1 for a
///   single-input/single-output box and 3 for everything else.
/// * `wide` - `setWide`: adds one width unit.
/// * `invert_output` - draws the output circle: shifts outputs one unit right.
/// * `inverter_config` - inverted inputs are moved one unit left.
pub fn generic_pins(
    inputs: &[String],
    outputs: &[String],
    invert_output: bool,
    wide: bool,
    inverter_config: &[String],
    show_labels: bool,
    explicit_width: i64,
) -> Vec<(String, PinDir, (i64, i64))> {
    let mut width = if show_labels {
        explicit_width
    } else if inputs.len() == 1 && outputs.len() == 1 {
        1
    } else {
        3
    };
    if wide && !show_labels {
        width += 1;
    }
    generic_pins_width(inputs, outputs, invert_output, width, inverter_config)
}

/// The inner `createPins` with an explicit width (Java units of SIZE).
pub fn generic_pins_width(
    inputs: &[String],
    outputs: &[String],
    invert_output: bool,
    width: i64,
    inverter_config: &[String],
) -> Vec<(String, PinDir, (i64, i64))> {
    let symmetric = outputs.len() == 1;
    let offs = if symmetric {
        (inputs.len() as i64 / 2) * SIZE
    } else {
        0
    };
    let mut pins = Vec::new();
    for (i, name) in inputs.iter().enumerate() {
        let mut correct = 0i64;
        if symmetric && inputs.len().is_multiple_of(2) && i >= inputs.len() / 2 {
            correct = SIZE;
        }
        let mut dx = 0i64;
        if inverter_config.iter().any(|n| n == name) {
            dx = -SIZE;
        }
        pins.push((name.clone(), PinDir::Input, (dx, i as i64 * SIZE + correct)));
    }
    let ox = SIZE * (width + if invert_output { 1 } else { 0 });
    for (i, name) in outputs.iter().enumerate() {
        pins.push((name.clone(), PinDir::Output, (ox, i as i64 * SIZE + offs)));
    }
    pins
}

fn gate_inputs(n: usize) -> Vec<String> {
    (1..=n.max(2)).map(|i| format!("In_{i}")).collect()
}

fn gate_pins(el: &DigElement) -> Vec<(String, PinDir, (i64, i64))> {
    let a = &el.attributes;
    let name = el.element_name.as_str();
    let inputs = gate_inputs(a.int_or("Inputs", 2) as usize);
    let outputs = vec!["out".to_string()];
    let inv = a.inverter_config();
    let wide = a.bool_or("wideShape", false);
    match name {
        "And" => generic_pins(&inputs, &outputs, false, wide, &inv, false, 0),
        "NAnd" => generic_pins(&inputs, &outputs, true, wide, &inv, false, 0),
        "Or" => generic_pins(&inputs, &outputs, false, wide, &inv, false, 0),
        "NOr" => generic_pins(&inputs, &outputs, true, wide, &inv, false, 0),
        "XOr" => generic_pins(&inputs, &outputs, false, wide, &inv, false, 0),
        "XNOr" => generic_pins(&inputs, &outputs, true, wide, &inv, false, 0),
        "Not" => {
            let ins = vec!["in".to_string()];
            generic_pins(&ins, &outputs, true, wide, &[], false, 0)
        }
        _ => Vec::new(),
    }
}

/// Bit width of an output pin of the given element.
pub fn output_bits(el: &DigElement, pin_name: &str) -> u32 {
    let a = &el.attributes;
    match el.element_name.as_str() {
        "Ground" | "VDD" | "Clock" => 1,
        _ => {
            let _ = pin_name;
            a.bits()
        }
    }
}

/// Returns the element's pins in declaration order (already transformed).
pub fn element_pins(el: &DigElement) -> Result<Vec<ElemPin>, CoreError> {
    let a = &el.attributes;
    let name = el.element_name.as_str();
    let mut raw: Vec<(String, PinDir, (i64, i64))> = Vec::new();
    let mut pull = Pull::None;
    match name {
        "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" | "Not" => raw = gate_pins(el),
        "In" | "Const" | "Ground" | "VDD" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
        }
        "PullUp" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
            pull = Pull::PullUp;
        }
        "PullDown" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
            pull = Pull::PullDown;
        }
        "Out" | "LED" => {
            raw.push(("in".into(), PinDir::Input, (0, 0)));
        }
        "Clock" => {
            raw.push(("C".into(), PinDir::Output, (0, 0)));
        }
        "Tunnel" => {
            raw.push(("in".into(), PinDir::Input, (0, 0)));
        }
        other => {
            return Err(CoreError::new(format!(
                "Element not supported yet: {other}"
            )));
        }
    }
    let rotation = a.rotation();
    let mirror = a.mirror();
    let _ = pull;
    let out: Vec<ElemPin> = raw
        .into_iter()
        .map(|(name, dir, p)| ElemPin {
            name,
            dir,
            pos: transform(p, el.pos, rotation, mirror),
            pull: if dir == PinDir::Output {
                pull
            } else {
                Pull::None
            },
        })
        .collect();
    Ok(out)
}

// ---------------------------------------------------------------------------
// Custom circuit elements (`.dig` subcircuits)
// ---------------------------------------------------------------------------

/// A port of a nested circuit (an `In`, `Out` or `Clock` element).
#[derive(Clone, Debug)]
pub struct PortDef {
    pub name: String,
    pub bits: u32,
    pub pin_number: Option<String>,
    pub is_clock: bool,
    /// Element position inside the child circuit (the port pin is at `pos`).
    pub pos: (i64, i64),
}

#[derive(Clone, Debug, Default)]
pub struct Ports {
    pub inputs: Vec<PortDef>,
    pub outputs: Vec<PortDef>,
}

impl Ports {
    pub fn find(&self, name: &str) -> Option<&PortDef> {
        self.inputs
            .iter()
            .find(|p| p.name == name)
            .or_else(|| self.outputs.iter().find(|p| p.name == name))
    }
}

fn nonempty_pin_number(attrs: &Attrs) -> Option<String> {
    let s = attrs.string("pinNumber");
    if s.trim().is_empty() { None } else { Some(s) }
}

/// Java `Circuit.getInputNames()` + `getOutputNames()` and the ioMap
/// duplicate check of `ModelCreator` (nested circuit mode).
pub fn subcircuit_ports(child: &CircuitData) -> Result<Ports, CoreError> {
    let mut ports = Ports::default();
    let mut seen: Vec<String> = Vec::new();
    let origin = child
        .origin
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    for el in &child.elements {
        let name = el.element_name.as_str();
        if !matches!(name, "In" | "Out" | "Clock") {
            continue;
        }
        let label = el.attributes.label();
        if label.is_empty() {
            return Err(CoreError::new(if name == "Clock" {
                "Found a clock without a label. If a clock is embedded the clock also needs a label."
            } else {
                "Found a pin without a label."
            }));
        }
        if seen.iter().any(|s| s == &label) {
            return Err(CoreError::new(format!(
                "Pin '{}' in component '{}' exists twice.",
                label, origin
            )));
        }
        seen.push(label.clone());
        let port = PortDef {
            name: label,
            bits: if name == "Clock" {
                1
            } else {
                el.attributes.bits()
            },
            pin_number: nonempty_pin_number(&el.attributes),
            is_clock: name == "Clock",
            pos: el.pos,
        };
        if name == "Out" {
            ports.outputs.push(port);
        } else {
            ports.inputs.push(port);
        }
    }
    Ok(ports)
}

struct RawPin {
    name: String,
    dir: PinDir,
    pos: (i64, i64),
}

fn child_tag<'a>(v: &'a AttrValue, tag: &str) -> Option<&'a AttrValue> {
    v.children()
        .iter()
        .find(|c| matches!(c, AttrValue::Tagged { tag: t, .. } if t == tag))
}

/// Parses `<customShape><shape><pins>…</pins></shape>`; returns `None` when
/// the shape is empty (Java `CustomShapeDescription.isEmpty`).
fn custom_shape_pins(child: &CircuitData) -> Option<Vec<(String, (i64, i64))>> {
    let shape = child.attributes.get("customShape")?;
    let pins_node = child_tag(shape, "pins");
    let drawables_nonempty = child_tag(shape, "drawables")
        .map(|d| !d.children().is_empty())
        .unwrap_or(false);
    let mut pins = Vec::new();
    if let Some(pn) = pins_node {
        for entry in pn.children() {
            let ch = entry.children();
            if ch.len() < 2 {
                continue;
            }
            let name = ch[0].as_text().to_string();
            if let Some(pos_el) = child_tag(&ch[1], "pos") {
                let x = pos_el
                    .attr("x")
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                let y = pos_el
                    .attr("y")
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                pins.push((name, (x, y)));
            }
        }
    }
    if pins.is_empty() && !drawables_nonempty {
        return None;
    }
    Some(pins)
}

fn shape_type(el: &DigElement, child: &CircuitData) -> String {
    let local = el.attributes.string("shapeType");
    let local = local.trim();
    if !local.is_empty() && local != "DEFAULT" {
        return local.to_string();
    }
    let global = child.attributes.string("shapeType");
    let global = global.trim();
    if global.is_empty() {
        "DEFAULT".to_string()
    } else {
        global.to_string()
    }
}

fn raw_pins_generic(ports: &Ports, child: &CircuitData) -> Vec<RawPin> {
    // ShapeFactory default branch: GenericShape(shortName, inputs, outputs,
    // label, showPinLabels=true, custom circuit Width).
    let width = child.attributes.int_or("Width", 3);
    let ins: Vec<String> = ports.inputs.iter().map(|p| p.name.clone()).collect();
    let outs: Vec<String> = ports.outputs.iter().map(|p| p.name.clone()).collect();
    generic_pins_width(&ins, &outs, false, width, &[])
        .into_iter()
        .map(|(name, dir, pos)| RawPin { name, dir, pos })
        .collect()
}

fn raw_pins_custom(pins: &[(String, (i64, i64))], ports: &Ports) -> Result<Vec<RawPin>, CoreError> {
    let lookup = |name: &str| -> Result<(i64, i64), CoreError> {
        pins.iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| *p)
            .ok_or_else(|| CoreError::new(format!("The custom shape does not define a pin {name}")))
    };
    // Java CustomShape.initPins iterates outputs first, then inputs.
    let mut out = Vec::new();
    for p in &ports.outputs {
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Output,
            pos: lookup(&p.name)?,
        });
    }
    for p in &ports.inputs {
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Input,
            pos: lookup(&p.name)?,
        });
    }
    Ok(out)
}

fn raw_pins_layout(
    el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<RawPin>, CoreError> {
    #[derive(Clone)]
    struct Lp {
        order: i64,
        label: String,
    }
    const L: usize = 0;
    const R: usize = 1;
    const T: usize = 2;
    const B: usize = 3;
    let mut lists: [Vec<Lp>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for e in &child.elements {
        let nm = e.element_name.as_str();
        let is_in = nm == "In" || nm == "Clock";
        let is_out = nm == "Out";
        if !is_in && !is_out {
            continue;
        }
        let rot = e.attributes.rotation().rem_euclid(4);
        let side = if is_in {
            match rot {
                0 => L,
                1 => B,
                2 => R,
                _ => T,
            }
        } else {
            match rot {
                0 => R,
                1 => T,
                2 => L,
                _ => B,
            }
        };
        let horizontal = side == T || side == B;
        lists[side].push(Lp {
            order: if horizontal { e.pos.0 } else { e.pos.1 },
            label: e.attributes.label(),
        });
    }
    // Java PinList.max: `allHavePosDeltas` stays false (source quirk), so
    // only the pin count and the circuit fallback matter.
    let pinlist_max = |v: &[Lp], m: i64| m.max(v.len() as i64 + 1);
    let h_attr = child.attributes.int_or("Height", 3);
    let w_attr = child.attributes.int_or("Width", 3);
    let height = pinlist_max(&lists[L], pinlist_max(&lists[R], h_attr));
    let width = pinlist_max(&lists[T], pinlist_max(&lists[B], w_attr));

    let label = el.attributes.label();
    let short_name = child
        .origin
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "circuit".to_string());
    let comp_name = if !label.is_empty() { label } else { short_name };

    let mut map: HashMap<String, (i64, i64)> = HashMap::new();
    let create_position = |list: &mut Vec<Lp>,
                           start: (i64, i64),
                           length: i64,
                           horizontal: bool,
                           map: &mut HashMap<String, (i64, i64)>|
     -> Result<(), CoreError> {
        list.sort_by_key(|p| p.order);
        let size = list.len() as i64;
        let delta = (length + 2) / (size + 1);
        let pins_only = delta * (size - 1);
        let mut cur = (length - pins_only) / 2;
        for p in list.iter() {
            let pos = if horizontal {
                (start.0 + SIZE * cur, start.1)
            } else {
                (start.0, start.1 + SIZE * cur)
            };
            if map.contains_key(&p.label) {
                return Err(CoreError::new(format!(
                    "Pin '{}' in component '{}' exists twice.",
                    p.label, comp_name
                )));
            }
            map.insert(p.label.clone(), pos);
            cur += delta;
        }
        Ok(())
    };
    create_position(&mut lists[T], (0, 0), width, true, &mut map)?;
    create_position(&mut lists[B], (0, SIZE * height), width, true, &mut map)?;
    create_position(&mut lists[L], (0, 0), height, false, &mut map)?;
    create_position(&mut lists[R], (SIZE * width, 0), height, false, &mut map)?;

    let mut out = Vec::new();
    for p in &ports.inputs {
        let pos = map
            .get(&p.name)
            .copied()
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Input,
            pos,
        });
    }
    for p in &ports.outputs {
        let pos = map
            .get(&p.name)
            .copied()
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Output,
            pos,
        });
    }
    Ok(out)
}

fn raw_pins_dil(
    el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<RawPin>, CoreError> {
    let _ = el;
    const SPACING: i64 = 2;
    let width = child.attributes.int_or("Width", 3) + 1;
    let mut pin_count = child.attributes.int_or("pinCount", 0);
    let mut map: HashMap<i64, String> = HashMap::new();
    let mut not_assigned: Vec<String> = Vec::new();
    for p in ports.inputs.iter().chain(ports.outputs.iter()) {
        // Java Integer.parseInt: anything unparsable (including >i32) counts as 0.
        let num: i64 = p
            .pin_number
            .as_deref()
            .and_then(|s| s.parse::<i32>().ok())
            .map(|v| v as i64)
            .unwrap_or(0);
        if num == 0 || map.contains_key(&num) {
            not_assigned.push(p.name.clone());
        } else {
            map.insert(num, p.name.clone());
            if num > pin_count {
                pin_count = num;
            }
        }
    }
    // ShapePinMap.assignNotAssigned runs once (even for an empty list).
    let mut num: i64 = 1;
    for name in not_assigned {
        while map.contains_key(&num) {
            num += 1;
        }
        map.insert(num, name);
    }
    if num > pin_count {
        pin_count = num;
    }
    if pin_count % 2 != 0 {
        pin_count += 1;
    }
    let mut num_of: HashMap<&str, i64> = HashMap::new();
    for (n, name) in &map {
        num_of.insert(name.as_str(), *n);
    }
    let pos_of = |n: i64| -> (i64, i64) {
        if n <= pin_count / 2 {
            (0, (n - 1) * SIZE * SPACING)
        } else {
            (SIZE * width, (pin_count - n) * SIZE * SPACING)
        }
    };
    let mut out = Vec::new();
    for p in &ports.inputs {
        let n = *num_of
            .get(p.name.as_str())
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Input,
            pos: pos_of(n),
        });
    }
    for p in &ports.outputs {
        let n = *num_of
            .get(p.name.as_str())
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Output,
            pos: pos_of(n),
        });
    }
    Ok(out)
}

/// Pins of a custom circuit element in the parent circuit coordinates
/// (`CustomShape` / `LayoutShape` / `DILShape` / default `GenericShape`).
pub fn custom_element_pins(
    el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<ElemPin>, CoreError> {
    let st = shape_type(el, child);
    let raw: Vec<RawPin> = match st.as_str() {
        "CUSTOM" => match custom_shape_pins(child) {
            Some(pins) => raw_pins_custom(&pins, ports)?,
            // Java switch falls through to the generic default shape.
            None => raw_pins_generic(ports, child),
        },
        "LAYOUT" => raw_pins_layout(el, child, ports)?,
        "DIL" => raw_pins_dil(el, child, ports)?,
        "MINIMIZED" => {
            return Err(CoreError::new(
                "Element not supported yet: shapeType MINIMIZED",
            ));
        }
        _ => raw_pins_generic(ports, child),
    };
    let rotation = el.attributes.rotation();
    let mirror = el.attributes.mirror();
    Ok(raw
        .into_iter()
        .map(|r| ElemPin {
            name: r.name,
            dir: r.dir,
            pos: transform(r.pos, el.pos, rotation, mirror),
            pull: Pull::None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::attrs::Attrs;

    fn elem(name: &str, attrs: Attrs, pos: (i64, i64)) -> DigElement {
        DigElement {
            element_name: name.into(),
            attributes: attrs,
            pos,
        }
    }

    #[test]
    fn and_gate_geometry_matches_digital() {
        // FullAdder.dig: And at (600,240): inputs (600,240)/(600,280), output (660,260)
        let pins = element_pins(&elem("And", Attrs::new(), (600, 240))).unwrap();
        assert_eq!(pins[0].pos, (600, 240));
        assert_eq!(pins[1].pos, (600, 280));
        assert_eq!(pins[2].pos, (660, 260));
        // XOr at (600,320): inputs (600,320)/(600,360), output (660,340)
        let pins = element_pins(&elem("XOr", Attrs::new(), (600, 320))).unwrap();
        assert_eq!(pins[0].pos, (600, 320));
        assert_eq!(pins[1].pos, (600, 360));
        assert_eq!(pins[2].pos, (660, 340));
    }

    #[test]
    fn inverted_input_and_output() {
        let mut a = Attrs::new();
        a.insert(
            "inverterConfig",
            AttrValue::Tagged {
                tag: "inverterConfig".into(),
                attrs: vec![],
                children: vec![AttrValue::text("In_1")],
                text: String::new(),
            },
        );
        let pins = element_pins(&elem("NAnd", a, (100, 100))).unwrap();
        // In_1 inverted -> x - 20; output inverted -> x = 20*(3+1) = 80
        assert_eq!(pins[0].pos, (80, 100));
        assert_eq!(pins[1].pos, (100, 140));
        assert_eq!(pins[2].pos, (180, 120));
    }

    #[test]
    fn io_and_clock_pins_at_origin() {
        assert_eq!(
            element_pins(&elem("In", Attrs::new(), (520, 240))).unwrap()[0].pos,
            (520, 240)
        );
        assert_eq!(
            element_pins(&elem("Out", Attrs::new(), (960, 440))).unwrap()[0].pos,
            (960, 440)
        );
        let pins = element_pins(&elem("Not", Attrs::new(), (40, 40))).unwrap();
        assert_eq!(pins[0].pos, (40, 40));
        assert_eq!(pins[1].pos, (80, 40));
    }
}
