//! Model analyser (`analyse/ModelAnalyser.java`).
//!
//! Builds a model from a `.dig` circuit, substitutes the complex sequential
//! elements (`JK_FF`, `T_FF`, `Counter`, `CounterPreset`, `Register`) by their
//! generic D-flipflop circuits, cuts the remaining `D_FF` state elements into
//! truth-table inputs/outputs and enumerates the resulting combinational
//! model.

use crate::dependency::{CycleDetector, DependencyAnalyser, PathLenAnalyser, SignalGraph};
use crate::error::AnalysisError;
use crate::info::ModelAnalyserInfo;
use crate::misc::{LabelNumbering, SplitPinString};
use crate::truth_table::{BoolTable, TruthTable};
use digital_components::generic::GenericResolver;
use digital_components::keys::{attr_get, attr_set};
use digital_components::pins::{
    PinDir, custom_element_pins, element_pins, is_ignored_element, subcircuit_ports,
};
use digital_components::{ModelProbes, create_model_with_library_and_probes};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::{Model, SignalId, SignalRef};
use digital_formats::{CircuitData, DigElement, DigFile, DigWire, Library};
use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};
use std::collections::{HashMap, HashSet};

const MAX_INPUTS_ALLOWED: usize = 24;

/// A truth-table signal (`analyse/Signal.java`).
#[derive(Clone, Debug)]
pub struct Signal {
    pub name: String,
    pub id: SignalId,
    pub bits: u32,
    pub pin_number: Option<String>,
    pub switch: bool,
    /// Bit index within the underlying model signal for split bus bits.
    pub bit: Option<u32>,
}

impl PartialEq for Signal {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Signal {}

impl Signal {
    pub fn new(name: impl Into<String>, id: SignalId) -> Self {
        Signal {
            name: name.into(),
            id,
            bits: 1,
            pin_number: None,
            switch: false,
            bit: None,
        }
    }
}

struct SubstHost<'a> {
    orig: &'a Attrs,
    this: &'a mut Attrs,
}

impl Host for SubstHost<'_> {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        match obj.0 {
            0 => {
                if key == "inverterConfig" {
                    let inv = self.orig.inverter_config();
                    let names = [
                        "J", "K", "T", "en", "clr", "dir", "in", "ld", "D", "Set", "Clr", "C", "E",
                        "S", "R",
                    ];
                    let mut map: Vec<(String, Value)> = Vec::new();
                    for n in names {
                        map.push((n.to_string(), Value::Bool(inv.iter().any(|x| x == n))));
                    }
                    for n in inv {
                        if !map.iter().any(|(k, _)| k == &n) {
                            map.push((n, Value::Bool(true)));
                        }
                    }
                    Ok(Value::Map(map))
                } else if key == "maxValue" && self.orig.get("maxValue").is_none() {
                    Ok(Value::Int(0))
                } else {
                    Ok(attr_get(self.orig, key))
                }
            }
            1 => Ok(attr_get(self.this, key)),
            _ => Err(EvalError("unknown object".to_string())),
        }
    }

    fn obj_set(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        if obj.0 == 1 {
            attr_set(self.this, key, &value)
        } else {
            Err(EvalError("cannot write orig".to_string()))
        }
    }

    fn obj_declare(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        self.obj_set(obj, key, value)
    }

    fn call_host(&mut self, _id: u32, _args: &[Value]) -> Result<Value, EvalError> {
        Err(EvalError("no host functions".to_string()))
    }
}

fn substitute_source(name: &str, attrs: &Attrs) -> Option<&'static str> {
    match name {
        "JK_FF" => Some(include_str!("../resources/analyser/JK_FF.dig")),
        "T_FF" => {
            if attrs.bool_or("withEnable", true) {
                Some(include_str!("../resources/analyser/T_FF_EN.dig"))
            } else {
                Some(include_str!("../resources/analyser/T_FF.dig"))
            }
        }
        "Counter" => Some(include_str!("../resources/analyser/Counter.dig")),
        "CounterPreset" => Some(include_str!("../resources/analyser/CounterPreset.dig")),
        "Register" => Some(include_str!("../resources/analyser/Register.dig")),
        _ => None,
    }
}

struct ResolvedInput {
    circuit: CircuitData,
    elem_args: Vec<Option<ObjRef>>,
}

impl ResolvedInput {
    fn raw(circuit: CircuitData) -> Self {
        let len = circuit.elements.len();
        ResolvedInput {
            circuit,
            elem_args: vec![None; len],
        }
    }
}

fn combine_names(a: &str, b: &str) -> String {
    if !a.is_empty() {
        if !b.is_empty() {
            format!("{a}-{b}")
        } else {
            a.to_string()
        }
    } else {
        b.to_string()
    }
}

struct FlatCtx<'a> {
    library: &'a Library,
    generic: GenericResolver<'a>,
    cache: HashMap<String, CircuitData>,
    elements: Vec<DigElement>,
    wires: Vec<DigWire>,
    next_ns: usize,
}

impl<'a> FlatCtx<'a> {
    fn new(library: &'a Library) -> Self {
        FlatCtx {
            library,
            generic: GenericResolver::new(library),
            cache: HashMap::new(),
            elements: Vec::new(),
            wires: Vec::new(),
            next_ns: 1,
        }
    }

    fn load_child(&mut self, element_name: &str) -> Result<CircuitData, AnalysisError> {
        let Some(path) = self.library.resolve(element_name) else {
            return Err(AnalysisError::new(format!(
                "Element not found: {element_name}"
            )));
        };
        let key = path.to_string_lossy().to_string();
        if let Some(c) = self.cache.get(&key) {
            return Ok(c.clone());
        }
        let file = DigFile::read(path).map_err(AnalysisError::new)?;
        let data = file.circuit();
        self.cache.insert(key, data.clone());
        Ok(data)
    }

    fn expand(
        &mut self,
        input: &ResolvedInput,
        offset: (i64, i64),
        ns: usize,
        is_child: bool,
        depth: usize,
        sub_name: &str,
    ) -> Result<(), AnalysisError> {
        if depth > 30 {
            return Err(AnalysisError::new("The circuit imports itself!"));
        }
        for w in &input.circuit.wires {
            self.wires.push(DigWire {
                p1: (w.p1.0 + offset.0, w.p1.1 + offset.1),
                p2: (w.p2.0 + offset.0, w.p2.1 + offset.1),
            });
        }
        for (ei, el) in input.circuit.elements.iter().enumerate() {
            let name = el.element_name.as_str();
            if is_child && matches!(name, "In" | "Out" | "Clock") {
                continue;
            }
            if is_ignored_element(name) {
                continue;
            }
            if name != "Tunnel" && name.ends_with(".dig") {
                let child_raw = self.load_child(name)?;
                let child_input = if child_raw.attributes.bool_or("isGeneric", false) {
                    let parent_args = input.elem_args.get(ei).copied().flatten();
                    let elem_generic = el.attributes.string("generic");
                    let rc = self
                        .generic
                        .resolve_child(&child_raw, parent_args, &elem_generic)
                        .map_err(|e| AnalysisError::new(e.message))?;
                    ResolvedInput {
                        circuit: rc.circuit,
                        elem_args: rc.elem_args,
                    }
                } else {
                    ResolvedInput::raw(child_raw)
                };
                let ports = subcircuit_ports(&child_input.circuit)
                    .map_err(|e| AnalysisError::new(e.message))?;
                let parent_pins = custom_element_pins(el, &child_input.circuit, &ports)
                    .map_err(|e| AnalysisError::new(e.message))?;
                let child_ns = self.next_ns;
                self.next_ns += 1;
                let child_offset = (offset.0 + child_ns as i64 * 1_000_000, offset.1);
                for pp in &parent_pins {
                    let port = ports
                        .find(&pp.name)
                        .ok_or_else(|| AnalysisError::new(format!("Pin {} not found", pp.name)))?;
                    self.wires.push(DigWire {
                        p1: (pp.pos.0 + offset.0, pp.pos.1 + offset.1),
                        p2: (port.pos.0 + child_offset.0, port.pos.1 + child_offset.1),
                    });
                }
                let child_sub = combine_names(sub_name, &el.attributes.label());
                self.expand(
                    &child_input,
                    child_offset,
                    child_ns,
                    true,
                    depth + 1,
                    &child_sub,
                )?;
                continue;
            }
            let mut inst = el.clone();
            inst.pos = (inst.pos.0 + offset.0, inst.pos.1 + offset.1);
            if is_child {
                let lab = inst.attributes.label();
                if lab.contains('*') {
                    let replaced = lab.replace('*', sub_name);
                    inst.attributes.insert("Label", AttrValue::text(replaced));
                }
            }
            if name == "Tunnel" && ns != 0 {
                let net = inst.attributes.string("NetName");
                if !net.trim().is_empty() {
                    inst.attributes
                        .insert("NetName", AttrValue::text(format!("__ns{ns}__{net}")));
                }
            }
            self.elements.push(inst);
        }
        Ok(())
    }
}

fn flatten_circuit(circuit: &CircuitData, library: &Library) -> Result<CircuitData, AnalysisError> {
    let mut ctx = FlatCtx::new(library);
    let top = if circuit.attributes.bool_or("isGeneric", false) {
        let rc = ctx
            .generic
            .resolve_top(circuit, None)
            .map_err(|e| AnalysisError::new(e.message))?;
        ResolvedInput {
            circuit: rc.circuit,
            elem_args: rc.elem_args,
        }
    } else {
        ResolvedInput::raw(circuit.clone())
    };
    ctx.expand(&top, (0, 0), 0, false, 0, "")?;
    Ok(CircuitData {
        version: circuit.version.clone(),
        attributes: circuit.attributes.clone(),
        elements: ctx.elements,
        wires: ctx.wires,
        origin: circuit.origin.clone(),
    })
}

fn substitute_circuit(circuit: &CircuitData) -> Result<CircuitData, AnalysisError> {
    let mut max_x = 0i64;
    let mut max_y = 0i64;
    for el in &circuit.elements {
        max_x = max_x.max(el.pos.0);
        max_y = max_y.max(el.pos.1);
    }
    for w in &circuit.wires {
        max_x = max_x.max(w.p1.0).max(w.p2.0);
        max_y = max_y.max(w.p1.1).max(w.p2.1);
    }
    let mut next_offset_x = max_x + 2000;
    let offset_y = max_y + 2000;

    let mut elements: Vec<DigElement> = Vec::new();
    let mut wires: Vec<DigWire> = circuit.wires.clone();
    let mut vm = Vm::new();

    for el in &circuit.elements {
        let Some(src) = substitute_source(&el.element_name, &el.attributes) else {
            elements.push(el.clone());
            continue;
        };
        let mut sub = DigFile::parse(src, None)
            .map_err(|e| AnalysisError::new(e.to_string()))?
            .circuit();
        sub.attributes.insert("isGeneric", AttrValue::text("false"));

        for sub_el in &mut sub.elements {
            let code = sub_el.attributes.string("generic");
            if !code.trim().is_empty() {
                let mut root = Env::new();
                root.set("orig", Value::Obj(ObjRef(0)));
                root.set("this", Value::Obj(ObjRef(1)));
                let mut host = SubstHost {
                    orig: &el.attributes,
                    this: &mut sub_el.attributes,
                };
                vm.run(&code, &mut root, &mut host)
                    .map_err(|e| AnalysisError::new(e.to_string()))?;
            }
        }

        let source_label = el.attributes.label();
        for sub_el in &mut sub.elements {
            if sub_el.element_name != "In" && sub_el.element_name != "Out" {
                let label = sub_el.attributes.string("Label");
                if label.contains('*') {
                    let new_label = label.replace('*', &source_label);
                    sub_el
                        .attributes
                        .insert("Label", AttrValue::text(new_label));
                }
            }
        }

        let offset = (next_offset_x, offset_y);
        next_offset_x += 2000;
        for sub_el in &mut sub.elements {
            sub_el.pos = (sub_el.pos.0 + offset.0, sub_el.pos.1 + offset.1);
        }
        for w in &mut sub.wires {
            w.p1 = (w.p1.0 + offset.0, w.p1.1 + offset.1);
            w.p2 = (w.p2.0 + offset.0, w.p2.1 + offset.1);
        }

        let parent_pins = element_pins(el).map_err(|e| AnalysisError::new(e.message))?;
        let mut pin_map: HashMap<String, (i64, i64)> = HashMap::new();
        for p in &parent_pins {
            pin_map.insert(p.name.clone(), p.pos);
        }

        for sub_el in &sub.elements {
            let port_name = match sub_el.element_name.as_str() {
                "In" | "Out" => Some(sub_el.attributes.label()),
                "Clock" => Some("C".to_string()),
                _ => None,
            };
            if let Some(port_name) = port_name {
                let Some(&parent_pos) = pin_map.get(&port_name) else {
                    return Err(AnalysisError::new(format!(
                        "pin {port_name} not found on {}",
                        el.element_name
                    )));
                };
                wires.push(DigWire {
                    p1: sub_el.pos,
                    p2: parent_pos,
                });
            } else {
                elements.push(sub_el.clone());
            }
        }
        wires.extend(sub.wires.iter().copied());
    }

    Ok(CircuitData {
        version: circuit.version.clone(),
        attributes: circuit.attributes.clone(),
        elements,
        wires,
        origin: circuit.origin.clone(),
    })
}

fn is_unsupported_state_element(name: &str) -> bool {
    matches!(
        name,
        "D_FF_AS"
            | "JK_FF_AS"
            | "RS_FF"
            | "RS_FF_AS"
            | "Monoflop"
            | "RAM"
            | "RAMDualPort"
            | "RAMSinglePort"
            | "RAMSinglePortSel"
            | "RAMAsync"
            | "RAMDualAccess"
            | "EEPROM"
            | "EEPROMDualPort"
            | "BlockRAMDualPort"
            | "RegisterFile"
            | "Counter"
            | "CounterPreset"
            | "Register"
            | "JK_FF"
            | "T_FF"
    )
}

fn java_node_name(name: &str) -> &str {
    match name {
        "D_FF_AS" => "FlipflopDAsync",
        "JK_FF_AS" => "FlipflopJKAsync",
        "RS_FF" => "FlipflopRS",
        "RS_FF_AS" => "FlipflopRSAsync",
        "JK_FF" => "FlipflopJK",
        "T_FF" => "FlipflopT",
        "D_FF" => "FlipflopD",
        other => other,
    }
}

struct DffInfo {
    element_index: usize,
    label: String,
    bits: u32,
    default: i64,
    q_id: SignalId,
    c_id: SignalId,
    q_pos: (i64, i64),
    nq_pos: (i64, i64),
    d_pos: (i64, i64),
    invert_d: bool,
    invert_c: bool,
}

struct DffPlan {
    element_index: usize,
    bits: u32,
    q_pos: (i64, i64),
    nq_pos: (i64, i64),
    d_pos: (i64, i64),
    invert_d: bool,
    /// Indexed by bit number (LSB = 0).
    state_names: Vec<String>,
    output_names: Vec<String>,
    init_by_bit: Vec<i64>,
}

fn pin_pos(
    pins: &[digital_components::pins::ElemPin],
    name: &str,
) -> Result<(i64, i64), AnalysisError> {
    pins.iter()
        .find(|p| p.name == name)
        .map(|p| p.pos)
        .ok_or_else(|| AnalysisError::new(format!("pin {name} not found")))
}

/// Adds the `+1` / `^{n+1}` suffix to a state variable name
/// (`ModelAnalyser.addOne`).
pub fn add_one(name: &str) -> String {
    if let Some(stem) = name.strip_suffix("^n") {
        format!("{stem}^{{n+1}}")
    } else {
        format!("{name}+1")
    }
}

fn unique_state_name(base: &str, existing: &HashSet<String>) -> String {
    LabelNumbering::new(base).create(|s| existing.contains(s))
}

fn output_based_name(q_id: SignalId, regular_outputs: &[Signal]) -> String {
    for o in regular_outputs {
        if o.id == q_id {
            return o.name.clone();
        }
    }
    "Z".to_string()
}

fn split_inputs(
    refs: &[SignalRef],
    exclude: &HashSet<(SignalId, String)>,
    mut info: Option<&mut ModelAnalyserInfo>,
) -> Result<Vec<Signal>, AnalysisError> {
    let mut inputs = Vec::new();
    for r in refs {
        if exclude.contains(&(r.id, r.name.clone())) {
            continue;
        }
        if r.name == "VCC" || r.name == "GND" {
            continue;
        }
        if r.bits == 1 {
            inputs.push(Signal {
                name: r.name.clone(),
                id: r.id,
                bits: 1,
                pin_number: r.pin_number.clone(),
                switch: r.switch,
                bit: None,
            });
        } else {
            let mut name = r.name.clone();
            if !name.contains('_') {
                name.push('_');
            }
            let pins = SplitPinString::create(r.pin_number.as_deref());
            for i in (0..r.bits).rev() {
                inputs.push(Signal {
                    name: format!("{name}{i}"),
                    id: r.id,
                    bits: 1,
                    pin_number: pins.get_pin(i as usize).map(|s| s.to_string()),
                    switch: r.switch,
                    bit: Some(i),
                });
            }
            let names: Vec<String> = (0..r.bits).map(|i| format!("{name}{i}")).collect();
            if let Some(info) = info.as_deref_mut() {
                info.add_input_bus(&r.name, names);
            }
        }
    }
    for i in 0..inputs.len() {
        for j in (i + 1)..inputs.len() {
            if inputs[i].name == inputs[j].name {
                return Err(AnalysisError::new(format!(
                    "The variable {} is used twice!",
                    inputs[i].name
                )));
            }
        }
    }
    Ok(inputs)
}

fn split_outputs(
    refs: &[SignalRef],
    exclude: &HashSet<(SignalId, String)>,
    mut info: Option<&mut ModelAnalyserInfo>,
) -> Result<Vec<Signal>, AnalysisError> {
    let mut outputs = Vec::new();
    for r in refs {
        if exclude.contains(&(r.id, r.name.clone())) {
            continue;
        }
        if r.bits == 1 {
            outputs.push(Signal {
                name: r.name.clone(),
                id: r.id,
                bits: 1,
                pin_number: r.pin_number.clone(),
                switch: false,
                bit: None,
            });
        } else {
            let mut name = r.name.clone();
            if !name.contains('_') {
                name.push('_');
            }
            let pins = SplitPinString::create(r.pin_number.as_deref());
            for i in (0..r.bits).rev() {
                outputs.push(Signal {
                    name: format!("{name}{i}"),
                    id: r.id,
                    bits: 1,
                    pin_number: pins.get_pin(i as usize).map(|s| s.to_string()),
                    switch: false,
                    bit: Some(i),
                });
            }
            let names: Vec<String> = (0..r.bits).map(|i| format!("{name}{i}")).collect();
            if let Some(info) = info.as_deref_mut() {
                info.add_output_bus(&r.name, names);
            }
        }
    }
    Ok(outputs)
}

fn route_wire(wires: &mut Vec<DigWire>, src: (i64, i64), dst: (i64, i64), channel: &mut i64) {
    if src == dst {
        return;
    }
    if src.0 == dst.0 || src.1 == dst.1 {
        wires.push(DigWire { p1: src, p2: dst });
        return;
    }
    let ch = *channel;
    *channel += 10;
    wires.push(DigWire {
        p1: src,
        p2: (ch, src.1),
    });
    wires.push(DigWire {
        p1: (ch, src.1),
        p2: (ch, dst.1),
    });
    wires.push(DigWire {
        p1: (ch, dst.1),
        p2: dst,
    });
}

struct StateElemRef {
    dff_index: usize,
    bit: u32,
    element_index: usize,
}

fn transform_dffs(
    circuit: &CircuitData,
    plans: &[DffPlan],
) -> Result<(CircuitData, Vec<StateElemRef>, Vec<StateElemRef>), AnalysisError> {
    let mut max_x = 0i64;
    let mut max_y = 0i64;
    for el in &circuit.elements {
        max_x = max_x.max(el.pos.0);
        max_y = max_y.max(el.pos.1);
    }
    for w in &circuit.wires {
        max_x = max_x.max(w.p1.0).max(w.p2.0);
        max_y = max_y.max(w.p1.1).max(w.p2.1);
    }
    let aux_x = max_x + 2000;
    let mut aux_y = max_y + 2000;
    let mut channel = aux_x + 5000;

    let mut new_elements: Vec<DigElement> = Vec::new();
    let mut new_wires: Vec<DigWire> = circuit.wires.clone();
    let mut state_in_elems: Vec<(usize, u32, DigElement)> = Vec::new();
    let mut state_out_elems: Vec<(usize, u32, DigElement)> = Vec::new();
    let mut aux_elems: Vec<DigElement> = Vec::new();

    for (idx, el) in circuit.elements.iter().enumerate() {
        let Some((dff_index, plan)) = plans
            .iter()
            .enumerate()
            .find(|(_, p)| p.element_index == idx)
        else {
            new_elements.push(el.clone());
            continue;
        };
        if plan.bits == 1 {
            let mut in_attrs = Attrs::new();
            in_attrs.insert("Label", AttrValue::text(plan.state_names[0].clone()));
            in_attrs.insert("Bits", AttrValue::text("1"));
            state_in_elems.push((
                dff_index,
                0,
                DigElement {
                    element_name: "In".to_string(),
                    attributes: in_attrs,
                    pos: plan.q_pos,
                },
            ));
            let mut out_attrs = Attrs::new();
            out_attrs.insert("Label", AttrValue::text(plan.output_names[0].clone()));
            out_attrs.insert("Bits", AttrValue::text("1"));
            let out_pos = if plan.invert_d {
                let mut d_not_attrs = Attrs::new();
                d_not_attrs.insert("Bits", AttrValue::text("1"));
                let d_not = DigElement {
                    element_name: "Not".to_string(),
                    attributes: d_not_attrs,
                    pos: (aux_x, aux_y),
                };
                let d_pins = element_pins(&d_not).map_err(|e| AnalysisError::new(e.message))?;
                let d_in = pin_pos(&d_pins, "in")?;
                let d_out = pin_pos(&d_pins, "out")?;
                route_wire(&mut new_wires, plan.d_pos, d_in, &mut channel);
                aux_elems.push(d_not);
                aux_y += 60;
                d_out
            } else {
                plan.d_pos
            };
            state_out_elems.push((
                dff_index,
                0,
                DigElement {
                    element_name: "Out".to_string(),
                    attributes: out_attrs,
                    pos: out_pos,
                },
            ));
            let mut not_attrs = Attrs::new();
            not_attrs.insert("Bits", AttrValue::text("1"));
            let not_el = DigElement {
                element_name: "Not".to_string(),
                attributes: not_attrs,
                pos: (aux_x, aux_y),
            };
            let pins = element_pins(&not_el).map_err(|e| AnalysisError::new(e.message))?;
            let in_pos = pin_pos(&pins, "in")?;
            let out_pos = pin_pos(&pins, "out")?;
            route_wire(&mut new_wires, in_pos, plan.q_pos, &mut channel);
            route_wire(&mut new_wires, out_pos, plan.nq_pos, &mut channel);
            aux_elems.push(not_el);
            aux_y += 60;
        } else {
            let bits = plan.bits as usize;
            // Combine Q bits into the Q bus.
            let mut q_split_attrs = Attrs::new();
            q_split_attrs.insert(
                "Input Splitting",
                AttrValue::text(vec!["1"; bits].join(",")),
            );
            q_split_attrs.insert("Output Splitting", AttrValue::text(bits.to_string()));
            let q_split = DigElement {
                element_name: "Splitter".to_string(),
                attributes: q_split_attrs,
                pos: (aux_x, aux_y),
            };
            let q_pins = element_pins(&q_split).map_err(|e| AnalysisError::new(e.message))?;
            let q_out = q_pins
                .iter()
                .find(|p| p.dir == PinDir::Output)
                .map(|p| p.pos)
                .ok_or_else(|| AnalysisError::new("splitter output pin not found"))?;
            route_wire(&mut new_wires, q_out, plan.q_pos, &mut channel);
            for i in (0..bits).rev() {
                let pin_name = i.to_string();
                let pos = pin_pos(&q_pins, &pin_name)?;
                let mut in_attrs = Attrs::new();
                in_attrs.insert("Label", AttrValue::text(plan.state_names[i].clone()));
                in_attrs.insert("Bits", AttrValue::text("1"));
                state_in_elems.push((
                    dff_index,
                    i as u32,
                    DigElement {
                        element_name: "In".to_string(),
                        attributes: in_attrs,
                        pos,
                    },
                ));
            }
            aux_elems.push(q_split);
            aux_y += (bits as i64 * 20 + 40).max(60);

            // Split the D bus into bits.
            let d_source = if plan.invert_d {
                let mut d_not_attrs = Attrs::new();
                d_not_attrs.insert("Bits", AttrValue::text(bits.to_string()));
                let d_not = DigElement {
                    element_name: "Not".to_string(),
                    attributes: d_not_attrs,
                    pos: (aux_x, aux_y),
                };
                let d_pins = element_pins(&d_not).map_err(|e| AnalysisError::new(e.message))?;
                let d_in = pin_pos(&d_pins, "in")?;
                let d_out = pin_pos(&d_pins, "out")?;
                route_wire(&mut new_wires, plan.d_pos, d_in, &mut channel);
                aux_elems.push(d_not);
                aux_y += 60;
                d_out
            } else {
                plan.d_pos
            };
            let mut d_split_attrs = Attrs::new();
            d_split_attrs.insert("Input Splitting", AttrValue::text(bits.to_string()));
            d_split_attrs.insert(
                "Output Splitting",
                AttrValue::text(vec!["1"; bits].join(",")),
            );
            let d_split = DigElement {
                element_name: "Splitter".to_string(),
                attributes: d_split_attrs,
                pos: (aux_x, aux_y),
            };
            let d_pins = element_pins(&d_split).map_err(|e| AnalysisError::new(e.message))?;
            let d_in = d_pins
                .iter()
                .find(|p| p.dir == PinDir::Input)
                .map(|p| p.pos)
                .ok_or_else(|| AnalysisError::new("splitter input pin not found"))?;
            route_wire(&mut new_wires, d_source, d_in, &mut channel);
            for i in (0..bits).rev() {
                let pin_name = i.to_string();
                let pos = pin_pos(&d_pins, &pin_name)?;
                let mut out_attrs = Attrs::new();
                out_attrs.insert("Label", AttrValue::text(plan.output_names[i].clone()));
                out_attrs.insert("Bits", AttrValue::text("1"));
                state_out_elems.push((
                    dff_index,
                    i as u32,
                    DigElement {
                        element_name: "Out".to_string(),
                        attributes: out_attrs,
                        pos,
                    },
                ));
            }
            aux_elems.push(d_split);
            aux_y += (bits as i64 * 20 + 40).max(60);

            // Invert the Q bus for ~Q.
            let mut not_attrs = Attrs::new();
            not_attrs.insert("Bits", AttrValue::text(bits.to_string()));
            let not_el = DigElement {
                element_name: "Not".to_string(),
                attributes: not_attrs,
                pos: (aux_x, aux_y),
            };
            let pins = element_pins(&not_el).map_err(|e| AnalysisError::new(e.message))?;
            let in_pos = pin_pos(&pins, "in")?;
            let out_pos = pin_pos(&pins, "out")?;
            route_wire(&mut new_wires, in_pos, plan.q_pos, &mut channel);
            route_wire(&mut new_wires, out_pos, plan.nq_pos, &mut channel);
            aux_elems.push(not_el);
            aux_y += 60;
        }
    }

    let mut state_in_refs = Vec::new();
    for (dff_index, bit, el) in state_in_elems {
        let element_index = new_elements.len();
        new_elements.push(el);
        state_in_refs.push(StateElemRef {
            dff_index,
            bit,
            element_index,
        });
    }
    let mut state_out_refs = Vec::new();
    for (dff_index, bit, el) in state_out_elems {
        let element_index = new_elements.len();
        new_elements.push(el);
        state_out_refs.push(StateElemRef {
            dff_index,
            bit,
            element_index,
        });
    }
    new_elements.extend(aux_elems);

    Ok((
        CircuitData {
            version: circuit.version.clone(),
            attributes: circuit.attributes.clone(),
            elements: new_elements,
            wires: new_wires,
            origin: circuit.origin.clone(),
        },
        state_in_refs,
        state_out_refs,
    ))
}

/// Analyses a circuit and produces its truth table (`ModelAnalyser`).
pub struct ModelAnalyser {
    inputs: Vec<Signal>,
    outputs: Vec<Signal>,
    info: ModelAnalyserInfo,
    transformed: CircuitData,
    probes: ModelProbes,
    model: Model,
    graph: SignalGraph,
    input_ids: Vec<SignalId>,
}

impl ModelAnalyser {
    pub fn new(circuit: &CircuitData, library: &Library) -> Result<Self, AnalysisError> {
        let flat = flatten_circuit(circuit, library)?;
        let substituted = substitute_circuit(&flat)?;

        for el in &substituted.elements {
            if is_unsupported_state_element(&el.element_name) {
                return Err(AnalysisError::new(format!(
                    "Cannot analyse Node {}",
                    java_node_name(&el.element_name)
                )));
            }
        }

        let (sub_model, sub_probes) = create_model_with_library_and_probes(&substituted, library)
            .map_err(|e| AnalysisError::new(e.message))?;

        let mut dff_infos: Vec<DffInfo> = Vec::new();
        for (idx, el) in substituted.elements.iter().enumerate() {
            if el.element_name != "D_FF" {
                continue;
            }
            let pins = element_pins(el).map_err(|e| AnalysisError::new(e.message))?;
            let row = sub_probes
                .element_pins
                .get(idx)
                .ok_or_else(|| AnalysisError::new("missing D_FF probes"))?;
            let q_id = row
                .get(2)
                .and_then(|v| *v)
                .ok_or_else(|| AnalysisError::new("D_FF Q pin not connected"))?;
            let c_id = row
                .get(1)
                .and_then(|v| *v)
                .ok_or_else(|| AnalysisError::new("D_FF C pin not connected"))?;
            let inv = el.attributes.inverter_config();
            dff_infos.push(DffInfo {
                element_index: idx,
                label: el.attributes.label(),
                bits: el.attributes.bits(),
                default: el.attributes.int_or("Default", 0),
                q_id,
                c_id,
                q_pos: pin_pos(&pins, "Q")?,
                nq_pos: pin_pos(&pins, "~Q")?,
                d_pos: pin_pos(&pins, "D")?,
                invert_d: inv.iter().any(|n| n == "D"),
                invert_c: inv.iter().any(|n| n == "C"),
            });
        }

        if !dff_infos.is_empty() {
            if sub_model.clocks.len() != 1 {
                return Err(AnalysisError::new(
                    "A single clock component is necessary. All flip-flops must use this clock signal.",
                ));
            }
            let clock_id = sub_model.clocks[0].id;
            for dff in &dff_infos {
                if dff.c_id != clock_id || dff.invert_c {
                    return Err(AnalysisError::new(
                        "Flip-flop needs to be connected to the clock.",
                    ));
                }
            }
        }

        let empty = HashSet::new();
        let regular_inputs_tmp = split_inputs(&sub_model.inputs, &empty, None)?;
        let regular_outputs_tmp = split_outputs(&sub_model.outputs, &empty, None)?;
        let mut existing_names: HashSet<String> =
            regular_inputs_tmp.iter().map(|s| s.name.clone()).collect();

        let mut plans: Vec<DffPlan> = Vec::new();
        for dff in &dff_infos {
            let base = if dff.label.is_empty() {
                if dff.bits == 1 {
                    output_based_name(dff.q_id, &regular_outputs_tmp)
                } else {
                    "Z".to_string()
                }
            } else {
                dff.label.clone()
            };
            let bits = dff.bits.max(1);
            let mut state_names = vec![String::new(); bits as usize];
            let mut output_names = vec![String::new(); bits as usize];
            let mut init_by_bit = vec![0i64; bits as usize];
            if bits == 1 {
                let mut label = base;
                if !label.ends_with('n') {
                    label.push_str("^n");
                }
                let state_name = unique_state_name(&label, &existing_names);
                existing_names.insert(state_name.clone());
                output_names[0] = add_one(&state_name);
                state_names[0] = state_name;
                init_by_bit[0] = dff.default;
            } else {
                let mut label = base;
                if !label.contains('_') {
                    label.push('_');
                }
                for i in (0..bits).rev() {
                    let mut l = format!("{label}{i}");
                    if !l.ends_with('n') {
                        l.push_str("^n");
                    }
                    let state_name = unique_state_name(&l, &existing_names);
                    existing_names.insert(state_name.clone());
                    output_names[i as usize] = add_one(&state_name);
                    state_names[i as usize] = state_name;
                    init_by_bit[i as usize] = (dff.default >> i) & 1;
                }
            }
            plans.push(DffPlan {
                element_index: dff.element_index,
                bits,
                q_pos: dff.q_pos,
                nq_pos: dff.nq_pos,
                d_pos: dff.d_pos,
                invert_d: dff.invert_d,
                state_names,
                output_names,
                init_by_bit,
            });
        }

        let clock_pin = if sub_model.clocks.len() == 1 {
            sub_model.clocks[0].pin_number.clone()
        } else {
            None
        };
        let is_sequential = !dff_infos.is_empty();
        let mut info = ModelAnalyserInfo::new(clock_pin, is_sequential);

        let (transformed, state_in_refs, state_out_refs, final_model, final_probes) =
            if plans.is_empty() {
                (substituted, Vec::new(), Vec::new(), sub_model, sub_probes)
            } else {
                let (transformed, in_refs, out_refs) = transform_dffs(&substituted, &plans)?;
                let (model, probes) = create_model_with_library_and_probes(&transformed, library)
                    .map_err(|e| AnalysisError::new(e.message))?;
                (transformed, in_refs, out_refs, model, probes)
            };

        let mut state_in_ids: HashMap<(usize, u32), SignalId> = HashMap::new();
        for r in &state_in_refs {
            let id = final_probes
                .element_pins
                .get(r.element_index)
                .and_then(|row| row.first())
                .and_then(|v| *v)
                .ok_or_else(|| AnalysisError::new("state input signal not found"))?;
            state_in_ids.insert((r.dff_index, r.bit), id);
        }
        let mut state_out_ids: HashMap<(usize, u32), SignalId> = HashMap::new();
        for r in &state_out_refs {
            let id = final_probes
                .element_pins
                .get(r.element_index)
                .and_then(|row| row.first())
                .and_then(|v| *v)
                .ok_or_else(|| AnalysisError::new("state output signal not found"))?;
            state_out_ids.insert((r.dff_index, r.bit), id);
        }

        let mut state_inputs: Vec<Signal> = Vec::new();
        let mut state_outputs: Vec<Signal> = Vec::new();
        for (dff_index, plan) in plans.iter().enumerate() {
            for bit in (0..plan.bits).rev() {
                let id = *state_in_ids
                    .get(&(dff_index, bit))
                    .ok_or_else(|| AnalysisError::new("state input signal not found"))?;
                let name = plan.state_names[bit as usize].clone();
                info.set_sequential_init_value(&name, plan.init_by_bit[bit as usize]);
                state_inputs.push(Signal {
                    name,
                    id,
                    bits: 1,
                    pin_number: None,
                    switch: false,
                    bit: None,
                });
            }
        }
        for (dff_index, plan) in plans.iter().enumerate() {
            for bit in (0..plan.bits).rev() {
                let id = *state_out_ids
                    .get(&(dff_index, bit))
                    .ok_or_else(|| AnalysisError::new("state output signal not found"))?;
                state_outputs.push(Signal {
                    name: plan.output_names[bit as usize].clone(),
                    id,
                    bits: 1,
                    pin_number: None,
                    switch: false,
                    bit: None,
                });
            }
        }

        let state_input_set: HashSet<(SignalId, String)> = state_inputs
            .iter()
            .map(|s| (s.id, s.name.clone()))
            .collect();
        let state_output_set: HashSet<(SignalId, String)> = state_outputs
            .iter()
            .map(|s| (s.id, s.name.clone()))
            .collect();
        let regular_inputs = split_inputs(&final_model.inputs, &state_input_set, Some(&mut info))?;
        let regular_outputs =
            split_outputs(&final_model.outputs, &state_output_set, Some(&mut info))?;

        let mut inputs = regular_inputs;
        inputs.extend(state_inputs);
        let mut outputs = state_outputs;
        outputs.extend(regular_outputs);

        if inputs.is_empty() {
            return Err(AnalysisError::new("The circuit has no labeled inputs"));
        }
        if outputs.is_empty() {
            return Err(AnalysisError::new("The circuit has no labeled outputs"));
        }
        for i in 0..inputs.len() {
            for j in (i + 1)..inputs.len() {
                if inputs[i].name == inputs[j].name {
                    return Err(AnalysisError::new(format!(
                        "The variable {} is used twice!",
                        inputs[i].name
                    )));
                }
            }
        }

        info.set_in_out(
            inputs
                .iter()
                .map(|s| (s.name.clone(), s.pin_number.clone()))
                .collect(),
            outputs
                .iter()
                .map(|s| (s.name.clone(), s.pin_number.clone()))
                .collect(),
        );

        let graph = SignalGraph::from_circuit_probes(&transformed, &final_probes)?;
        let input_ids: Vec<SignalId> = inputs.iter().map(|s| s.id).collect();

        Ok(ModelAnalyser {
            inputs,
            outputs,
            info,
            transformed,
            probes: final_probes,
            model: final_model,
            graph,
            input_ids,
        })
    }

    pub fn inputs(&self) -> &[Signal] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[Signal] {
        &self.outputs
    }

    pub fn model_analyser_info(&self) -> &ModelAnalyserInfo {
        &self.info
    }

    pub fn transformed_circuit(&self) -> &CircuitData {
        &self.transformed
    }

    pub fn probes(&self) -> &ModelProbes {
        &self.probes
    }

    pub fn signal_graph(&self) -> &SignalGraph {
        &self.graph
    }

    pub fn dependency_analyser(&self) -> DependencyAnalyser {
        DependencyAnalyser::new(&self.graph, &self.input_ids)
    }

    pub fn check_for_cycles(&self) -> Result<(), AnalysisError> {
        let has_switches = self
            .transformed
            .elements
            .iter()
            .any(|e| matches!(e.element_name.as_str(), "Relay" | "RelayDT" | "NFET"));
        if has_switches {
            return Ok(());
        }
        CycleDetector::check_for_cycles(&self.graph, &self.input_ids)
    }

    pub fn calc_max_path_len(&self) -> Result<usize, AnalysisError> {
        self.check_for_cycles()?;
        let pa = PathLenAnalyser::new(&self.graph, &self.input_ids);
        Ok(pa.get_max_path_len())
    }

    pub fn analyse(&mut self) -> Result<TruthTable, AnalysisError> {
        self.check_for_cycles()?;

        let mut tt = TruthTable::with_vars(self.inputs.iter().map(|s| s.name.clone()).collect());
        tt.set_model_analyzer_info(self.info.clone());

        let da = DependencyAnalyser::new(&self.graph, &self.input_ids);
        let output_pairs: Vec<(SignalId, ())> = self.outputs.iter().map(|s| (s.id, ())).collect();
        let steps = da.get_required_steps(&output_pairs);
        let table_rows = if self.inputs.len() >= 64 {
            u64::MAX
        } else {
            1u64 << self.inputs.len()
        };
        let has_switch_input = self.inputs.iter().any(|s| s.switch);
        if table_rows <= steps || table_rows <= 128 || has_switch_input {
            self.simple_filler(&mut tt)?;
        } else {
            self.dependant_filler(&mut tt, &da)?;
        }
        Ok(tt)
    }

    fn drive_row(&mut self, inputs: &[Signal], row: usize) -> Result<(), AnalysisError> {
        let mut values: HashMap<SignalId, u64> = HashMap::new();
        for (i, sig) in inputs.iter().enumerate() {
            let bit = ((row >> (inputs.len() - 1 - i)) & 1) != 0;
            if let Some(b) = sig.bit {
                let e = values.entry(sig.id).or_insert(0);
                if bit {
                    *e |= 1u64 << b;
                } else {
                    *e &= !(1u64 << b);
                }
            } else {
                values.insert(sig.id, u64::from(bit));
            }
        }
        for (id, value) in values {
            self.model
                .drive(id, value, 0)
                .map_err(|e| AnalysisError::new(e.message))?;
        }
        self.model.do_step();
        if let Some(err) = self.model.error() {
            return Err(AnalysisError::new(err.message.clone()));
        }
        Ok(())
    }

    fn read_output(&self, sig: &Signal) -> u8 {
        let v = self.model.signals[sig.id].get_value();
        let bit = if let Some(b) = sig.bit {
            (v >> b) & 1
        } else {
            v & 1
        };
        bit as u8
    }

    fn simple_filler(&mut self, tt: &mut TruthTable) -> Result<(), AnalysisError> {
        if self.inputs.len() > MAX_INPUTS_ALLOWED {
            return Err(AnalysisError::new(format!(
                "Too many variables (inputs+flip-flops), {MAX_INPUTS_ALLOWED} are allowed but {} were found.",
                self.inputs.len()
            )));
        }
        let rows = 1usize << self.inputs.len();
        let mut tables: Vec<BoolTable> = self
            .outputs
            .iter()
            .map(|_| BoolTable::byte_array(rows))
            .collect();

        self.model.init();
        if let Some(err) = self.model.error() {
            return Err(AnalysisError::new(err.message.clone()));
        }
        let inputs = self.inputs.clone();
        for row in 0..rows {
            self.drive_row(&inputs, row)?;
            for (j, sig) in self.outputs.iter().enumerate() {
                tables[j].set(row, self.read_output(sig));
            }
        }
        for (i, sig) in self.outputs.iter().enumerate() {
            tt.add_result_with_values(sig.name.clone(), tables[i].clone());
        }
        Ok(())
    }

    fn dependant_filler(
        &mut self,
        tt: &mut TruthTable,
        da: &DependencyAnalyser,
    ) -> Result<(), AnalysisError> {
        self.model.init();
        if let Some(err) = self.model.error() {
            return Err(AnalysisError::new(err.message.clone()));
        }
        let input_pairs: Vec<(SignalId, Signal)> =
            self.inputs.iter().map(|s| (s.id, s.clone())).collect();
        let outputs = self.outputs.clone();
        for out in &outputs {
            let deps = da.get_inputs(out.id, &input_pairs);
            let ins: Vec<Signal> = self
                .inputs
                .iter()
                .filter(|i| deps.iter().any(|d| d.id == i.id))
                .cloned()
                .collect();
            if ins.len() > MAX_INPUTS_ALLOWED {
                return Err(AnalysisError::new(format!(
                    "Too many variables (inputs+flip-flops), {MAX_INPUTS_ALLOWED} are allowed but {} were found.",
                    ins.len()
                )));
            }
            let rows = 1usize << ins.len();
            let mut table = BoolTable::byte_array(rows);
            for row in 0..rows {
                self.drive_row(&ins, row)?;
                table.set(row, self.read_output(out));
            }
            let mut bits_to_remove: Vec<u32> = Vec::new();
            for (bit, sig) in self.inputs.iter().rev().enumerate() {
                if !ins.iter().any(|s| s.id == sig.id) {
                    bits_to_remove.push(bit as u32);
                }
            }
            let expanded = BoolTable::Expanded {
                table: table.to_byte_array(),
                vars: ins.iter().map(|s| s.name.clone()).collect(),
                bits_to_remove,
            };
            tt.add_result_with_values(out.name.clone(), expanded);
        }
        Ok(())
    }
}

/// Convenience helper: analyses a circuit and returns its truth table.
pub fn analyse_truth_table(
    circuit: &CircuitData,
    library: &Library,
) -> Result<TruthTable, AnalysisError> {
    let mut analyser = ModelAnalyser::new(circuit, library)?;
    analyser.analyse()
}
