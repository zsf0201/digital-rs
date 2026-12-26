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
    /// Bidirectional pin (switch terminals, diodes): its element both drives
    /// the pin and reads the resolved net value.
    Both,
}

/// Elements whose bidirectional pins are switch terminals (PlainSwitch based
/// pass elements). Their terminal nets are resolved dynamically by the
/// builder's switch network node.
pub fn is_switch_element(name: &str) -> bool {
    matches!(
        name,
        "NFET"
            | "PFET"
            | "FGNFET"
            | "FGPFET"
            | "TransGate"
            | "Switch"
            | "SwitchDT"
            | "Fuse"
            | "Relay"
            | "RelayDT"
    )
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

/// Parses a Java `PortDefinition` string (`name[:bits],...`).
///
/// `Port` splits at the first `:`, decodes the bit count with `Bits.decode`
/// and falls back to one bit when the number is invalid.
pub fn parse_external_ports(def: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for tok in def.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let (name, bits) = match t.find(':') {
            Some(p) => {
                let name = t[..p].to_string();
                let b = bits_decode(&t[p + 1..], false)
                    .map(|v| v.clamp(0, 64) as u32)
                    .unwrap_or(1);
                (name, b)
            }
            None => (t.to_string(), 1),
        };
        out.push((name, bits));
    }
    out
}

/// External/ExternalFile port list (`externalInputs` / `externalOutputs`).
pub fn external_ports(attrs: &Attrs, key: &str, default: &str) -> Vec<(String, u32)> {
    let def = attrs.get_str(key).unwrap_or(default);
    parse_external_ports(def)
}

/// `Seven-Seg` common connection (`commonCathode`).
pub fn seven_seg_common_cathode(attrs: &Attrs) -> bool {
    attrs.bool_or("commonCathode", false)
}

/// `Seven-Seg` common connection type is `anode` (otherwise `cathode`).
pub fn seven_seg_common_anode(attrs: &Attrs) -> bool {
    attrs
        .string("commonConnectionType")
        .trim()
        .eq_ignore_ascii_case("anode")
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
    // Java computes `mirror * TransformRotate(pos, rotation)` which applies
    // the mirror in local coordinates first, then the rotation and origin
    // translation (verified against rotated+mirrored elements in the corpus).
    let (x, y) = if mirror { (p.0, -p.1) } else { p };
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    };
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
        "Clock" | "Comparator" | "Decoder" | "JK_FF" | "JK_FF_AS" | "T_FF" | "Monoflop"
        | "BitSelector" => 1,
        "PriorityEncoder" => {
            if pin_name == "any" {
                1
            } else {
                a.int_or("Selector Bits", 1).clamp(1, 8) as u32
            }
        }
        "Diode" | "DiodeForward" | "DiodeBackward" => 1,
        "BusSplitter" => {
            if pin_name == "D" {
                a.bits()
            } else {
                1
            }
        }
        "Add" | "Sub" => {
            if pin_name == "c_o" {
                1
            } else {
                a.bits()
            }
        }
        "Mul" => {
            let bits = a.bits();
            (bits * 2).min(64)
        }
        "Div" | "BarrelShifter" | "ROMDualPort" => a.bits(),
        "BitCount" => digital_core::bits::bin_ln2(a.bits() as u64),
        "RS_FF"
        | "RS_FF_AS"
        | "Button"
        | "ButtonLED"
        | "DipSwitch"
        | "RotEncoder"
        | "StepperMotorUnipolar"
        | "StepperMotorBipolar" => 1,
        "Keyboard" => {
            if pin_name == "D" {
                16
            } else {
                1
            }
        }
        "Telnet" => {
            if pin_name == "out" {
                8
            } else {
                1
            }
        }
        "External" | "ExternalFile" => external_ports(a, "externalOutputs", "out")
            .into_iter()
            .find(|(n, _)| n == pin_name)
            .map(|(_, b)| b)
            .unwrap_or(1),
        "Counter" | "CounterPreset" => {
            if pin_name == "ovf" {
                1
            } else {
                a.bits()
            }
        }
        "BitExtender" => {
            let v = a.int_or("outputBits", 16);
            v.clamp(0, 64) as u32
        }
        "Splitter" => {
            let def = a.string_or("Output Splitting", "8");
            parse_splitter_ports(&def)
                .ok()
                .and_then(|ps| ps.into_iter().find(|p| p.name == pin_name))
                .map(|p| p.bits.clamp(0, 64) as u32)
                .unwrap_or(1)
        }
        _ => a.bits(),
    }
}

/// One port of a splitter definition (Java `Splitter.Ports` / `Port`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitterPort {
    pub pos: i64,
    pub bits: i64,
    pub name: String,
}

fn java_decode_int(s: &str) -> Option<i64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (neg, rest) = match t.as_bytes()[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, digits) = if rest.starts_with("0x") || rest.starts_with("0X") {
        (16u32, &rest[2..])
    } else if let Some(d) = rest.strip_prefix('#') {
        (16u32, d)
    } else if rest.starts_with('0') && rest.len() > 1 {
        (8u32, &rest[1..])
    } else {
        (10u32, rest)
    };
    if digits.is_empty() {
        return None;
    }
    let v = i64::from_str_radix(digits, radix).ok()?;
    Some(if neg { -v } else { v })
}

fn splitter_port_name(pos: i64, bits: i64) -> String {
    if bits == 1 {
        format!("{pos}")
    } else if bits == 2 {
        format!("{},{}", pos, pos + 1)
    } else {
        format!("{}-{}", pos, pos + bits - 1)
    }
}

/// Java `new Splitter.Ports(definition)`. `definition` is the raw attribute
/// text (`Input Splitting` / `Output Splitting`).
pub fn parse_splitter_ports(definition: &str) -> Result<Vec<SplitterPort>, String> {
    fn add_port(ports: &mut Vec<SplitterPort>, bits: &mut i64, pos: i64, width: i64) {
        ports.push(SplitterPort {
            pos,
            bits: width,
            name: splitter_port_name(pos, width),
        });
        let b = pos + width;
        if b > *bits {
            *bits = b;
        }
    }
    let syntax = || format!("Syntax error in splitter definition {definition}");
    let mut ports: Vec<SplitterPort> = Vec::new();
    let mut bits: i64 = 0;
    for tok in definition.split(',').filter(|t| !t.is_empty()) {
        let s = tok.trim();
        if let Some(pos) = s.find('*') {
            let b = java_decode_int(&s[..pos]).ok_or_else(syntax)?;
            let count = java_decode_int(&s[pos + 1..]).ok_or_else(syntax)?;
            let mut i = 0;
            while i < count {
                let pos = bits;
                add_port(&mut ports, &mut bits, pos, b);
                i += 1;
            }
        } else if let Some(pos) = s.find('-') {
            let mut from = java_decode_int(&s[..pos]).ok_or_else(syntax)?;
            let mut to = java_decode_int(&s[pos + 1..]).ok_or_else(syntax)?;
            if to < from {
                std::mem::swap(&mut from, &mut to);
            }
            add_port(&mut ports, &mut bits, from, to - from + 1);
        } else {
            let width = java_decode_int(s).ok_or_else(syntax)?;
            let pos = bits;
            add_port(&mut ports, &mut bits, pos, width);
        }
    }
    if ports.is_empty() {
        let pos = bits;
        add_port(&mut ports, &mut bits, pos, 1);
    }
    if bits > 64 {
        return Err("Only 64 bits allowed in splitter!".to_string());
    }
    Ok(ports)
}

/// Total bit span of a splitter port list (`Ports.getBits`).
pub fn splitter_bits(ports: &[SplitterPort]) -> i64 {
    ports.iter().map(|p| p.pos + p.bits).max().unwrap_or(0)
}

/// Java `Ports.checkInputConsistency`.
pub fn check_splitter_input_consistency(ports: &[SplitterPort]) -> Result<(), CoreError> {
    let total = splitter_bits(ports).clamp(0, 64) as u32;
    let mut full_mask = digital_core::bits::mask(total);
    for p in ports {
        let width = p.bits.clamp(0, 64) as u32;
        let pos = p.pos.clamp(0, 63) as u32;
        let m = digital_core::bits::bits_up(digital_core::bits::mask(width), pos);
        if (full_mask & m) != m {
            return Err(CoreError::new("Input bits are defined several times!"));
        }
        full_mask &= !m;
    }
    if full_mask != 0 {
        return Err(CoreError::new("Not all input bits are defined!"));
    }
    Ok(())
}

/// Raw pin declaration before transform: name, direction, local position.
type RawPinDef = (String, PinDir, (i64, i64));

fn splitter_pins(el: &DigElement) -> Result<Vec<RawPinDef>, CoreError> {
    let a = &el.attributes;
    let in_def = a.string_or("Input Splitting", "4,4");
    let out_def = a.string_or("Output Splitting", "8");
    let ins = parse_splitter_ports(&in_def).map_err(CoreError::new)?;
    let outs = parse_splitter_ports(&out_def).map_err(CoreError::new)?;
    let spread = a.int_or("splitterSpreading", 1);
    let mut raw = Vec::new();
    for (i, p) in ins.iter().enumerate() {
        raw.push((p.name.clone(), PinDir::Input, (0, i as i64 * spread * SIZE)));
    }
    for (i, p) in outs.iter().enumerate() {
        raw.push((
            p.name.clone(),
            PinDir::Output,
            (SIZE, i as i64 * spread * SIZE),
        ));
    }
    Ok(raw)
}

/// Returns the element's pins in declaration order (already transformed).
pub fn element_pins(el: &DigElement) -> Result<Vec<ElemPin>, CoreError> {
    let a = &el.attributes;
    let name = el.element_name.as_str();
    let mut raw: Vec<RawPinDef> = Vec::new();
    let mut pull = Pull::None;
    match name {
        "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" | "Not" => raw = gate_pins(el),
        "In" => {
            // Bidirectional In when `isHighZ` or `InDefault` is high-Z: the
            // pin gets an extra read-back input (Java `setBidirectional`).
            let bidir = a.bool_or("isHighZ", false) || in_default(a).1;
            raw.push((
                "out".into(),
                if bidir { PinDir::Both } else { PinDir::Output },
                (0, 0),
            ));
        }
        "Const" | "Ground" | "VDD" | "NotConnected" => {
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
        "Add" | "Sub" => {
            let ins = vec!["a".into(), "b".into(), "c_i".into()];
            let outs = vec!["s".into(), "c_o".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "Mul" => {
            let ins = vec!["a".into(), "b".into()];
            let outs = vec!["mul".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "Neg" => {
            let ins = vec!["in".into()];
            let outs = vec!["out".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "Div" => {
            let ins = vec!["a".into(), "b".into()];
            let outs = vec!["q".into(), "r".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "BarrelShifter" => {
            let ins = vec!["in".into(), "shift".into()];
            let outs = vec!["out".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "BitCount" => {
            let ins = vec!["in".into()];
            let outs = vec!["out".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "RS_FF" => {
            let ins = vec!["S".into(), "C".into(), "R".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, 3);
        }
        "RS_FF_AS" => {
            let ins = vec!["S".into(), "R".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, 3);
        }
        "Button" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
        }
        "ButtonLED" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
            raw.push(("in".into(), PinDir::Input, (0, SIZE)));
        }
        "DipSwitch" => {
            raw.push(("out".into(), PinDir::Output, (0, 0)));
        }
        "SwitchDT" => {
            let poles = a.int_or("poles", 1).max(1);
            for p in 0..poles {
                raw.push((format!("A{}", p + 1), PinDir::Both, (0, SIZE * 2 * p)));
                raw.push((
                    format!("B{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p),
                ));
                raw.push((
                    format!("C{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p + SIZE),
                ));
            }
        }
        "Stop" => {
            let ins = vec!["stop".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &[], false, false, &inv, true, 3);
        }
        "ROMDualPort" => {
            let ins = vec!["A1".into(), "s1".into(), "A2".into(), "s2".into()];
            let outs = vec!["D1".into(), "D2".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3);
        }
        "Seven-Seg" => {
            let names = ["a", "b", "c", "d", "e", "f", "g", "dp"];
            for (i, n) in names.iter().enumerate() {
                let (x, y) = if i < 4 {
                    (i as i64 * SIZE, 0)
                } else {
                    ((i - 4) as i64 * SIZE, SIZE * 7)
                };
                raw.push(((*n).into(), PinDir::Input, (x, y)));
            }
            if seven_seg_common_cathode(a) {
                let n = if seven_seg_common_anode(a) {
                    "ca"
                } else {
                    "cc"
                };
                raw.push((n.into(), PinDir::Input, (SIZE * 4, SIZE * 7)));
            }
        }
        "Seven-Seg-Hex" => {
            raw.push(("d".into(), PinDir::Input, (SIZE * 2, SIZE * 7)));
            raw.push(("dp".into(), PinDir::Input, (SIZE * 3, SIZE * 7)));
        }
        "SixteenSeg" => {
            raw.push(("led".into(), PinDir::Input, (SIZE * 2, SIZE * 7)));
            raw.push(("dp".into(), PinDir::Input, (SIZE * 3, SIZE * 7)));
        }
        "RGBLED" => {
            raw.push(("R".into(), PinDir::Input, (0, -SIZE)));
            raw.push(("G".into(), PinDir::Input, (0, 0)));
            raw.push(("B".into(), PinDir::Input, (0, SIZE)));
        }
        "PolarityAwareLED" => {
            raw.push(("A".into(), PinDir::Input, (0, 0)));
            raw.push(("C".into(), PinDir::Input, (0, SIZE * 4)));
        }
        "LightBulb" => {
            raw.push(("A".into(), PinDir::Input, (0, 0)));
            raw.push(("B".into(), PinDir::Input, (0, SIZE * 2)));
        }
        "RotEncoder" => {
            raw.push(("A".into(), PinDir::Output, (0, 0)));
            raw.push(("B".into(), PinDir::Output, (0, SIZE)));
        }
        "StepperMotorUnipolar" => {
            for (i, n) in ["P0", "P1", "P2", "P3", "com"].iter().enumerate() {
                raw.push((
                    (*n).into(),
                    PinDir::Input,
                    (-SIZE * 2, (i as i64 - 1) * SIZE),
                ));
            }
            raw.push(("S0".into(), PinDir::Output, (SIZE * 3, -SIZE)));
            raw.push(("S1".into(), PinDir::Output, (SIZE * 3, SIZE * 3)));
        }
        "StepperMotorBipolar" => {
            for (i, n) in ["A+", "A-", "B+", "B-"].iter().enumerate() {
                raw.push((
                    (*n).into(),
                    PinDir::Input,
                    (-SIZE * 2, (i as i64 - 1) * SIZE),
                ));
            }
            raw.push(("S0".into(), PinDir::Output, (SIZE * 3, -SIZE)));
            raw.push(("S1".into(), PinDir::Output, (SIZE * 3, SIZE * 3)));
        }
        "LedMatrix" => {
            let ins = vec!["r-data".into(), "c-addr".into()];
            raw = generic_pins(&ins, &[], false, false, &[], true, 3);
        }
        "VGA" => {
            let ins = vec![
                "R".into(),
                "G".into(),
                "B".into(),
                "H".into(),
                "V".into(),
                "C".into(),
            ];
            raw = generic_pins(&ins, &[], false, false, &[], true, 3);
        }
        "Keyboard" => {
            let ins = vec!["C".into(), "en".into()];
            let outs = vec!["D".into(), "av".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, 3);
        }
        "MIDI" => {
            let prog = a.bool_or("midiProgChange", false);
            let ins: Vec<String> = if prog {
                vec![
                    "N".into(),
                    "V".into(),
                    "OnOff".into(),
                    "PC".into(),
                    "en".into(),
                    "C".into(),
                ]
            } else {
                vec![
                    "N".into(),
                    "V".into(),
                    "OnOff".into(),
                    "en".into(),
                    "C".into(),
                ]
            };
            raw = generic_pins(&ins, &[], false, false, &[], true, 3);
        }
        "Telnet" => {
            let ins = vec!["in".into(), "C".into(), "wr".into(), "rd".into()];
            let outs = vec!["out".into(), "av".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3);
        }
        "External" | "ExternalFile" => {
            let ins: Vec<String> = external_ports(a, "externalInputs", "in")
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            let outs: Vec<String> = external_ports(a, "externalOutputs", "out")
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "AsyncSeq" => {}
        "Reset" => {
            raw.push(("Reset".into(), PinDir::Output, (0, 0)));
        }
        "RAMSinglePort" => {
            let ins = vec!["A".into(), "str".into(), "C".into(), "ld".into()];
            let outs = vec!["D".into()];
            // Output D is bidirectional (Java RAMSinglePort).
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3)
                .into_iter()
                .map(|(n, d, p)| (n, if d == PinDir::Output { PinDir::Both } else { d }, p))
                .collect();
        }
        "GraphicCard" => {
            let ins = vec![
                "A".into(),
                "str".into(),
                "C".into(),
                "ld".into(),
                "B".into(),
            ];
            let outs = vec!["D".into()];
            // Output D is bidirectional (Java GraphicCard.setBidirectional()).
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3)
                .into_iter()
                .map(|(n, d, p)| (n, if d == PinDir::Output { PinDir::Both } else { d }, p))
                .collect();
        }
        "Comparator" => {
            let ins = vec!["a".into(), "b".into()];
            let outs = vec![">".into(), "=".into(), "<".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "BitExtender" => {
            let ins = vec!["in".into()];
            let outs = vec!["out".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "D_FF" => {
            let ins = vec!["D".into(), "C".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "D_FF_AS" => {
            let ins = vec!["Set".into(), "D".into(), "C".into(), "Clr".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "JK_FF" => {
            let ins = vec!["J".into(), "C".into(), "K".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "T_FF" => {
            let with_enable = a.bool_or("withEnable", true);
            let ins: Vec<String> = if with_enable {
                vec!["T".into(), "C".into()]
            } else {
                vec!["C".into()]
            };
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "Counter" => {
            let ins = vec!["en".into(), "C".into(), "clr".into()];
            let outs = vec!["out".into(), "ovf".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "JK_FF_AS" => {
            let ins = vec![
                "Set".into(),
                "J".into(),
                "C".into(),
                "K".into(),
                "Clr".into(),
            ];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "CounterPreset" => {
            let ins = vec![
                "en".into(),
                "C".into(),
                "dir".into(),
                "in".into(),
                "ld".into(),
                "clr".into(),
            ];
            let outs = vec!["out".into(), "ovf".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "Monoflop" => {
            let ins = vec!["C".into(), "R".into()];
            let outs = vec!["Q".into(), "~Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "PRNG" => {
            let ins = vec!["S".into(), "se".into(), "ne".into(), "C".into()];
            let outs = vec!["R".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "BitSelector" => {
            // Java `BitSelShape.getPins()` adds `sel` first, then `in`, then `out`.
            let flip = a.bool_or("flipSelPos", false);
            raw.push((
                "sel".into(),
                PinDir::Input,
                (SIZE, if flip { -SIZE } else { SIZE }),
            ));
            raw.push(("in".into(), PinDir::Input, (0, 0)));
            raw.push(("out".into(), PinDir::Output, (SIZE * 2, 0)));
        }
        "PriorityEncoder" => {
            let n = 1usize << a.int_or("Selector Bits", 1).clamp(1, 8) as u32;
            let ins: Vec<String> = (0..n).map(|i| format!("in{i}")).collect();
            let outs = vec!["num".into(), "any".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 4);
        }
        "LookUpTable" => {
            let n = a.int_or("Inputs", 2).clamp(0, 20) as usize;
            let ins: Vec<String> = (0..n).map(|i| i.to_string()).collect();
            let outs = vec!["out".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "RAMAsync" => {
            let ins = vec!["A".into(), "D".into(), "we".into()];
            let outs = vec!["Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, 3);
        }
        "BlockRAMDualPort" => {
            let ins = vec!["A".into(), "Din".into(), "str".into(), "C".into()];
            let outs = vec!["D".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3);
        }
        "RAMDualAccess" => {
            let ins = vec![
                "str".into(),
                "C".into(),
                "ld".into(),
                "1A".into(),
                "1Din".into(),
                "2A".into(),
            ];
            let outs = vec!["1D".into(), "2D".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3);
        }
        "RegisterFile" => {
            let ins = vec![
                "Din".into(),
                "we".into(),
                "Rw".into(),
                "C".into(),
                "Ra".into(),
                "Rb".into(),
            ];
            let outs = vec!["Da".into(), "Db".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 4);
        }
        "PinControl" => {
            raw.push(("wr".into(), PinDir::Input, (0, 0)));
            raw.push(("oe".into(), PinDir::Input, (SIZE, -SIZE)));
            raw.push(("rd".into(), PinDir::Output, (SIZE * 2, SIZE)));
            raw.push(("pin".into(), PinDir::Both, (SIZE * 3, 0)));
        }
        "Probe" => {
            raw.push(("in".into(), PinDir::Input, (0, 0)));
        }
        "Relay" => {
            raw.push(("in1".into(), PinDir::Input, (0, -SIZE * 2)));
            raw.push(("in2".into(), PinDir::Input, (SIZE * 2, -SIZE * 2)));
            let poles = a.int_or("poles", 1).max(1);
            for p in 0..poles {
                raw.push((format!("A{}", p + 1), PinDir::Both, (0, SIZE * 2 * p)));
                raw.push((
                    format!("B{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p),
                ));
            }
        }
        "RelayDT" => {
            raw.push(("in1".into(), PinDir::Input, (0, -SIZE * 2)));
            raw.push(("in2".into(), PinDir::Input, (SIZE * 2, -SIZE * 2)));
            let poles = a.int_or("poles", 1).max(1);
            for p in 0..poles {
                raw.push((format!("A{}", p + 1), PinDir::Both, (0, SIZE * 2 * p)));
                raw.push((
                    format!("B{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p),
                ));
                raw.push((
                    format!("C{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p + SIZE),
                ));
            }
        }
        "ROM" => {
            let ins = vec!["A".into(), "sel".into()];
            let outs = vec!["D".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, a.int_or("Width", 3));
        }
        "Register" => {
            let ins = vec!["D".into(), "C".into(), "en".into()];
            let outs = vec!["Q".into()];
            let inv = a.inverter_config();
            raw = generic_pins(&ins, &outs, false, false, &inv, true, a.int_or("Width", 3));
        }
        "Break" => {
            raw.push(("brk".into(), PinDir::Input, (0, 0)));
        }
        "NFET" | "FGNFET" => {
            raw.push(("G".into(), PinDir::Input, (0, SIZE * 2)));
            raw.push(("D".into(), PinDir::Both, (SIZE, 0)));
            raw.push(("S".into(), PinDir::Both, (SIZE, SIZE * 2)));
        }
        "PFET" | "FGPFET" => {
            raw.push(("G".into(), PinDir::Input, (0, 0)));
            raw.push(("S".into(), PinDir::Both, (SIZE, 0)));
            raw.push(("D".into(), PinDir::Both, (SIZE, SIZE * 2)));
        }
        "TransGate" => {
            raw.push(("S".into(), PinDir::Input, (SIZE, -SIZE)));
            raw.push(("~S".into(), PinDir::Input, (SIZE, SIZE)));
            raw.push(("A".into(), PinDir::Both, (0, 0)));
            raw.push(("B".into(), PinDir::Both, (SIZE * 2, 0)));
        }
        "Switch" => {
            let poles = a.int_or("poles", 1).max(1);
            for p in 0..poles {
                raw.push((format!("A{}", p + 1), PinDir::Both, (0, SIZE * 2 * p)));
                raw.push((
                    format!("B{}", p + 1),
                    PinDir::Both,
                    (SIZE * 2, SIZE * 2 * p),
                ));
            }
        }
        "Fuse" => {
            raw.push(("out1".into(), PinDir::Both, (0, 0)));
            raw.push(("out2".into(), PinDir::Both, (SIZE, 0)));
        }
        "DiodeForward" => {
            raw.push(("in".into(), PinDir::Input, (0, 0)));
            raw.push(("out".into(), PinDir::Both, (0, SIZE)));
        }
        "DiodeBackward" => {
            raw.push(("in".into(), PinDir::Input, (0, 0)));
            raw.push(("out".into(), PinDir::Both, (0, -SIZE)));
        }
        "Diode" => {
            raw.push(("cathode".into(), PinDir::Both, (0, 0)));
            raw.push(("anode".into(), PinDir::Both, (0, -SIZE)));
        }
        "Terminal" => {
            let ins = vec!["D".into(), "C".into(), "en".into()];
            raw = generic_pins(&ins, &[], false, false, &[], true, a.int_or("Width", 3));
        }
        "PowerSupply" => {
            let ins = vec!["VDD".into(), "GND".into()];
            raw = generic_pins(&ins, &[], false, false, &[], true, a.int_or("Width", 3));
        }
        "RAMDualPort" | "EEPROMDualPort" => {
            let ins = vec![
                "A".into(),
                "Din".into(),
                "str".into(),
                "C".into(),
                "ld".into(),
            ];
            let outs = vec!["D".into()];
            raw = generic_pins(&ins, &outs, false, false, &[], true, 3);
        }
        "EEPROM" | "RAMSinglePortSel" => {
            let ins = vec!["A".into(), "CS".into(), "WE".into(), "OE".into()];
            let outs = vec!["D".into()];
            let inv = a.inverter_config();
            // The data pin D is bidirectional (Java setBidirectional()).
            raw = generic_pins(&ins, &outs, false, false, &inv, true, 3)
                .into_iter()
                .map(|(n, d, p)| (n, if d == PinDir::Output { PinDir::Both } else { d }, p))
                .collect();
        }
        "BusSplitter" => {
            let bits = a.int_or("Bits", 1).clamp(0, 64);
            let spread = a.int_or("splitterSpreading", 1);
            raw.push(("D".into(), PinDir::Both, (0, 0)));
            raw.push(("OE".into(), PinDir::Input, (0, SIZE)));
            for i in 0..bits {
                raw.push((format!("D{i}"), PinDir::Both, (SIZE, i * spread * SIZE)));
            }
        }
        "Multiplexer" => {
            let sb = a.int_or("Selector Bits", 1).clamp(0, 8);
            let count = 1usize << sb;
            let flip = a.bool_or("flipSelPos", false);
            raw.push((
                "sel".into(),
                PinDir::Input,
                (SIZE, if flip { 0 } else { count as i64 * SIZE }),
            ));
            if count == 2 {
                raw.push(("in_0".into(), PinDir::Input, (0, 0)));
                raw.push(("in_1".into(), PinDir::Input, (0, 2 * SIZE)));
            } else {
                for i in 0..count {
                    raw.push((format!("in_{i}"), PinDir::Input, (0, i as i64 * SIZE)));
                }
            }
            raw.push((
                "out".into(),
                PinDir::Output,
                (SIZE * 2, (count as i64 / 2) * SIZE),
            ));
        }
        "Demultiplexer" | "Decoder" => {
            let is_demux = name == "Demultiplexer";
            let sb = a.int_or("Selector Bits", 1).clamp(0, 8);
            let count = 1usize << sb;
            let flip = a.bool_or("flipSelPos", false);
            let height = if is_demux || count <= 2 {
                count as i64 * SIZE
            } else {
                (count as i64 - 1) * SIZE
            };
            raw.push((
                "sel".into(),
                PinDir::Input,
                (SIZE, if flip { 0 } else { height }),
            ));
            if count == 2 {
                raw.push(("out_0".into(), PinDir::Output, (2 * SIZE, 0)));
                raw.push(("out_1".into(), PinDir::Output, (2 * SIZE, 2 * SIZE)));
            } else {
                for i in 0..count {
                    raw.push((
                        format!("out_{i}"),
                        PinDir::Output,
                        (2 * SIZE, i as i64 * SIZE),
                    ));
                }
            }
            if is_demux {
                raw.push(("in".into(), PinDir::Input, (0, (count as i64 / 2) * SIZE)));
            }
        }
        "Driver" | "DriverInvSel" => {
            let flip = a.bool_or("flipSelPos", false);
            let invert_out = a.bool_or("invertDriverOutput", false);
            raw.push(("in".into(), PinDir::Input, (-SIZE, 0)));
            raw.push((
                "sel".into(),
                PinDir::Input,
                (0, if flip { SIZE } else { -SIZE }),
            ));
            raw.push((
                "out".into(),
                PinDir::Output,
                (if invert_out { SIZE * 2 } else { SIZE }, 0),
            ));
        }
        "Delay" => {
            raw.push(("out".into(), PinDir::Output, (SIZE * 2, 0)));
            raw.push(("in".into(), PinDir::Input, (0, 0)));
        }
        "Splitter" => {
            raw = splitter_pins(el)?;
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

/// Java `MinimizedShape`: pins are placed on the halved child grid relative to
/// the child's top-left pin, rounded to the nearest 20-unit grid step.
fn raw_pins_minimized(
    _el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<RawPin>, CoreError> {
    let mut pin_map: Vec<(String, (i64, i64))> = Vec::new();
    for e in &child.elements {
        if !matches!(e.element_name.as_str(), "In" | "Out" | "Clock") {
            continue;
        }
        let label = e.attributes.label();
        if pin_map.iter().any(|(n, _)| n == &label) {
            return Err(CoreError::new(format!("Pin '{label}' exists twice.")));
        }
        pin_map.push((label, e.pos));
    }
    let min = pin_map
        .iter()
        .map(|(_, p)| *p)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
        .unwrap_or((0, 0));
    let to_grid = |pos: (i64, i64)| -> (i64, i64) {
        let dx = (pos.0 - min.0) / 2;
        let dy = (pos.1 - min.1) / 2;
        let round = |v: i64| -> i64 {
            let f = v as f32 / 20.0;
            ((f + 0.5).floor() as i64) * 20
        };
        (round(dx), round(dy))
    };
    let mut raw = Vec::new();
    for (port, dir) in ports
        .inputs
        .iter()
        .map(|p| (p, PinDir::Input))
        .chain(ports.outputs.iter().map(|p| (p, PinDir::Output)))
    {
        let pos = pin_map
            .iter()
            .find(|(n, _)| n == &port.name)
            .map(|(_, p)| *p)
            .ok_or_else(|| CoreError::new(format!("Pin '{}' not found.", port.name)))?;
        raw.push(RawPin {
            name: port.name.clone(),
            dir,
            pos: to_grid(pos),
        });
    }
    Ok(raw)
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

/// One pin of a `LAYOUT` shape with its assigned local position.
#[derive(Clone, Debug)]
pub struct LayoutPin {
    pub label: String,
    pub pos: (i64, i64),
}

/// Geometry and pin labels of a `LAYOUT` shape (Java `LayoutShape`).
#[derive(Clone, Debug)]
pub struct LayoutInfo {
    pub width: i64,
    pub height: i64,
    /// Element label or the circuit short name (for drawing).
    pub name: String,
    pub left: Vec<LayoutPin>,
    pub right: Vec<LayoutPin>,
    pub top: Vec<LayoutPin>,
    pub bottom: Vec<LayoutPin>,
    pub positions: HashMap<String, (i64, i64)>,
}

/// Computes the `LayoutShape` pin lists and positions.
pub fn layout_info(
    el: &DigElement,
    child: &CircuitData,
    _ports: &Ports,
) -> Result<LayoutInfo, CoreError> {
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
    let comp_name = if !label.is_empty() {
        label.clone()
    } else {
        short_name.clone()
    };
    let draw_name = if !label.is_empty() {
        label
    } else {
        short_name.trim_end_matches(".dig").replace('_', "\\_")
    };

    let mut positions: HashMap<String, (i64, i64)> = HashMap::new();
    let mut side_pins: [Vec<LayoutPin>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let create_position = |list: &mut Vec<Lp>,
                           start: (i64, i64),
                           length: i64,
                           horizontal: bool,
                           side: usize,
                           positions: &mut HashMap<String, (i64, i64)>,
                           side_pins: &mut [Vec<LayoutPin>; 4]|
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
            if positions.contains_key(&p.label) {
                return Err(CoreError::new(format!(
                    "Pin '{}' in component '{}' exists twice.",
                    p.label, comp_name
                )));
            }
            positions.insert(p.label.clone(), pos);
            side_pins[side].push(LayoutPin {
                label: p.label.clone(),
                pos,
            });
            cur += delta;
        }
        Ok(())
    };
    create_position(
        &mut lists[T],
        (0, 0),
        width,
        true,
        T,
        &mut positions,
        &mut side_pins,
    )?;
    create_position(
        &mut lists[B],
        (0, SIZE * height),
        width,
        true,
        B,
        &mut positions,
        &mut side_pins,
    )?;
    create_position(
        &mut lists[L],
        (0, 0),
        height,
        false,
        L,
        &mut positions,
        &mut side_pins,
    )?;
    create_position(
        &mut lists[R],
        (SIZE * width, 0),
        height,
        false,
        R,
        &mut positions,
        &mut side_pins,
    )?;
    let [left, right, top, bottom] = side_pins;
    Ok(LayoutInfo {
        width,
        height,
        name: draw_name,
        left,
        right,
        top,
        bottom,
        positions,
    })
}

fn raw_pins_layout(
    el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<RawPin>, CoreError> {
    let info = layout_info(el, child, ports)?;
    let mut out = Vec::new();
    for p in &ports.inputs {
        let pos = info
            .positions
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
        let pos = info
            .positions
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

/// Geometry and pin number map of a `DIL` shape (Java `DILShape`).
#[derive(Clone, Debug)]
pub struct DilInfo {
    pub width: i64,
    pub pin_count: i64,
    pub names: HashMap<i64, String>,
}

/// Computes the `DILShape` pin numbering (Java `ShapePinMap`).
pub fn dil_info(child: &CircuitData, ports: &Ports) -> DilInfo {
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
    DilInfo {
        width,
        pin_count,
        names: map,
    }
}

/// Local pin position of a DIL pin number (Java `ShapePinMap.getPinPos`).
pub fn dil_pin_pos(info: &DilInfo, n: i64) -> (i64, i64) {
    if n <= info.pin_count / 2 {
        (0, (n - 1) * SIZE * 2)
    } else {
        (SIZE * info.width, (info.pin_count - n) * SIZE * 2)
    }
}

fn raw_pins_dil(
    el: &DigElement,
    child: &CircuitData,
    ports: &Ports,
) -> Result<Vec<RawPin>, CoreError> {
    let _ = el;
    let info = dil_info(child, ports);
    let mut num_of: HashMap<&str, i64> = HashMap::new();
    for (n, name) in &info.names {
        num_of.insert(name.as_str(), *n);
    }
    let mut out = Vec::new();
    for p in &ports.inputs {
        let n = *num_of
            .get(p.name.as_str())
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Input,
            pos: dil_pin_pos(&info, n),
        });
    }
    for p in &ports.outputs {
        let n = *num_of
            .get(p.name.as_str())
            .ok_or_else(|| CoreError::new(format!("Pin {} not found", p.name)))?;
        out.push(RawPin {
            name: p.name.clone(),
            dir: PinDir::Output,
            pos: dil_pin_pos(&info, n),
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
        "MINIMIZED" => raw_pins_minimized(el, child, ports)?,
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

    #[test]
    fn rot_encoder_pins_match_java_shape() {
        // Java `RotEncoder` has no inputs; `RotEncoderShape.getPins` places
        // outputs A at (0, 0) and B at (0, SIZE).
        let pins = element_pins(&elem("RotEncoder", Attrs::new(), (200, 200))).unwrap();
        assert_eq!(pins.len(), 2);
        assert_eq!(pins[0].name, "A");
        assert_eq!(pins[0].dir, PinDir::Output);
        assert_eq!(pins[0].pos, (200, 200));
        assert_eq!(pins[1].name, "B");
        assert_eq!(pins[1].dir, PinDir::Output);
        assert_eq!(pins[1].pos, (200, 220));
        assert!(pins.iter().all(|p| p.dir != PinDir::Input));

        let mut rotated = Attrs::new();
        rotated.insert("rotation", AttrValue::text("1"));
        let pins = element_pins(&elem("RotEncoder", rotated, (200, 200))).unwrap();
        assert_eq!(pins[0].pos, (200, 200));
        assert_eq!(pins[1].pos, (220, 200));

        let mut mirrored = Attrs::new();
        mirrored.insert("mirror", AttrValue::text("true"));
        let pins = element_pins(&elem("RotEncoder", mirrored, (200, 200))).unwrap();
        assert_eq!(pins[0].pos, (200, 200));
        assert_eq!(pins[1].pos, (200, 180));
    }
}
