//! Pin geometry and element declarations (DIN / default symbols).
//!
//! Coordinates mirror the Java shape engine (`GenericShape.createPins`,
//! `InputShape`, `OutputShape`, `ClockShape`, `TunnelShape`, ...), with the
//! element rotation (`rotation` 0..3) and `mirror` transform applied the same
//! way as `VisualElement.getPins()`.

use digital_core::attrs::{AttrValue, Attrs};
use digital_core::bits::decode_with as bits_decode;
use digital_core::model::{CoreError, Pull};
use digital_formats::DigElement;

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
