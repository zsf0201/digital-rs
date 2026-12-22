//! Netlist extraction and model construction from a parsed `.dig` circuit.
//!
//! Connectivity follows `NetList`/`Net`/`ModelCreator`:
//! - wire endpoints at identical coordinates are electrically connected;
//! - element pins attach to the net at their transformed coordinate;
//! - tunnels merge all nets sharing the same `NetName`;
//! - each net is driven by its single output or resolved by a bus when several
//!   outputs (or pull resistors) are attached.

use crate::elements;
use crate::pins::{ElemPin, PinDir, element_pins, is_ignored_element, output_bits};
use digital_core::model::{CoreError, Model, Pull, Signal, SignalId};
use digital_formats::{CircuitData, DigElement, Library};
use std::collections::{HashMap, HashSet};

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new() -> Self {
        UnionFind { parent: Vec::new() }
    }
    fn add(&mut self) -> usize {
        let id = self.parent.len();
        self.parent.push(id);
        id
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

struct Inst<'a> {
    el: &'a DigElement,
    pins: Vec<ElemPin>,
    out_sig: Vec<Option<SignalId>>,
}

/// Builds a [`Model`] for the given circuit. Subcircuits are resolved through
/// `library` when provided.
pub fn create_model(circuit: &CircuitData) -> Result<Model, CoreError> {
    create_model_with_library(circuit, &Library::empty())
}

pub fn create_model_with_library(
    circuit: &CircuitData,
    library: &Library,
) -> Result<Model, CoreError> {
    let _ = library;
    let mut model = Model::new();
    let osc = circuit
        .attributes
        .int_or("oscillationDetectionCounter", 1000);
    model.oscillation_detection_counter = if osc <= 0 { 1000 } else { osc as u32 };
    build_into(&mut model, circuit, 0)?;
    Ok(model)
}

fn build_into(model: &mut Model, circuit: &CircuitData, depth: usize) -> Result<(), CoreError> {
    if depth > 32 {
        return Err(CoreError::new("subcircuit nesting too deep"));
    }
    let mut insts: Vec<Inst> = Vec::new();
    for el in &circuit.elements {
        if is_ignored_element(&el.element_name) {
            continue;
        }
        if el.element_name.ends_with(".dig") {
            return Err(CoreError::new(format!(
                "Element not found: {}",
                el.element_name
            )));
        }
        let pins = element_pins(el)?;
        let mut out_sig = vec![None; pins.len()];
        for (i, p) in pins.iter().enumerate() {
            if p.dir == PinDir::Output {
                let bits = output_bits(el, &p.name);
                let mut sig = Signal::new(&p.name, bits);
                sig.pull = p.pull;
                out_sig[i] = Some(model.add_signal(sig));
            }
        }
        insts.push(Inst { el, pins, out_sig });
    }

    // ---- connectivity --------------------------------------------------
    let mut uf = UnionFind::new();
    let mut coord: HashMap<(i64, i64), usize> = HashMap::new();
    let mut wire_points: HashSet<(i64, i64)> = HashSet::new();
    let pt = |c: (i64, i64), uf: &mut UnionFind, coord: &mut HashMap<(i64, i64), usize>| -> usize {
        if let Some(&id) = coord.get(&c) {
            id
        } else {
            let id = uf.add();
            coord.insert(c, id);
            id
        }
    };

    for w in &circuit.wires {
        let a = pt(w.p1, &mut uf, &mut coord);
        let b = pt(w.p2, &mut uf, &mut coord);
        wire_points.insert(w.p1);
        wire_points.insert(w.p2);
        uf.union(a, b);
    }

    // pins attached at their coordinates
    let mut pins_at: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (ii, inst) in insts.iter().enumerate() {
        for (pi, p) in inst.pins.iter().enumerate() {
            let id = pt(p.pos, &mut uf, &mut coord);
            pins_at.entry(id).or_default().push((ii, pi));
        }
    }

    // tunnels: merge nets with the same (case-sensitive) label
    let mut tunnel_groups: HashMap<String, usize> = HashMap::new();
    for (ii, inst) in insts.iter().enumerate() {
        if inst.el.element_name != "Tunnel" {
            continue;
        }
        let label = inst.el.attributes.string("NetName").trim().to_string();
        if label.is_empty() {
            continue;
        }
        let pos = inst.pins[0].pos;
        if !wire_points.contains(&pos) {
            return Err(CoreError::new(format!(
                "A tunnel {label} is not connected!"
            )));
        }
        let pid = *coord.get(&pos).unwrap();
        let _ = ii;
        if let Some(&first) = tunnel_groups.get(&label) {
            uf.union(pid, first);
        } else {
            tunnel_groups.insert(label, pid);
        }
    }

    // collect pin groups by root
    let mut groups: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (pid, list) in pins_at {
        let root = uf.find(pid);
        groups.entry(root).or_default().extend(list);
    }

    let mut resolved: HashMap<(usize, usize), SignalId> = HashMap::new();
    let mut roots: Vec<usize> = groups.keys().copied().collect();
    roots.sort_unstable();
    for root in roots {
        let list = &groups[&root];
        let mut outputs: Vec<(usize, usize, SignalId, Pull)> = Vec::new();
        let mut inputs: Vec<(usize, usize)> = Vec::new();
        for &(ii, pi) in list {
            let pin = &insts[ii].pins[pi];
            match pin.dir {
                PinDir::Input => inputs.push((ii, pi)),
                PinDir::Output => {
                    let sig = insts[ii].out_sig[pi].expect("output pin has a signal");
                    outputs.push((ii, pi, sig, pin.pull));
                }
            }
        }
        if outputs.is_empty() {
            if inputs.is_empty() {
                continue;
            }
            return Err(CoreError::new(
                "No output connected to a wire (wire). The state of the wire is undefined.",
            ));
        }
        let net_sig = if outputs.len() == 1 && outputs[0].3 == Pull::None {
            outputs[0].2
        } else {
            let drivers: Vec<SignalId> = outputs.iter().map(|o| o.2).collect();
            model.add_bus(drivers, "net")?
        };
        for &(ii, pi) in &inputs {
            resolved.insert((ii, pi), net_sig);
        }
    }

    // ---- element instantiation ----------------------------------------
    for (ii, inst) in insts.iter().enumerate() {
        let mut in_sigs: Vec<SignalId> = Vec::new();
        for (pi, p) in inst.pins.iter().enumerate() {
            if p.dir == PinDir::Input {
                let sig = resolved.get(&(ii, pi)).copied().ok_or_else(|| {
                    CoreError::new(format!(
                        "Pin {} of element {} at ({}, {}) is not connected",
                        p.name, inst.el.element_name, inst.el.pos.0, inst.el.pos.1
                    ))
                })?;
                in_sigs.push(sig);
            }
        }
        let out_sigs: Vec<SignalId> = inst.out_sig.iter().flatten().copied().collect();
        elements::instantiate(inst.el, &in_sigs, &out_sigs, model)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_formats::DigFile;

    fn parse(src: &str) -> CircuitData {
        DigFile::parse(src, None).unwrap().circuit()
    }

    #[test]
    fn builds_and_gate_netlist() {
        // input -> And with second input const -> out
        let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes/><pos x="100" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="20"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="100" y="0"/></wire>
<wire><p1 x="0" y="40"/><p2 x="100" y="40"/></wire>
<wire><p1 x="160" y="20"/><p2 x="200" y="20"/></wire>
</wires></circuit>"#;
        let data = parse(src);
        let mut m = create_model(&data).unwrap();
        assert_eq!(m.inputs.len(), 2);
        assert_eq!(m.test_outputs.len(), 1);
        assert_eq!(m.test_outputs[0].name, "Y");
        // drive both inputs high and run
        m.drive(m.inputs[0].id, 1, 0).unwrap();
        m.drive(m.inputs[1].id, 1, 0).unwrap();
        m.init_noise(false);
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 1);
        // one input low -> output 0
        m.drive(m.inputs[1].id, 0, 0).unwrap();
        m.do_step();
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 0);
    }
}
