//! Netlist extraction and model construction from a parsed `.dig` circuit.
//!
//! Connectivity follows `NetList`/`Net`/`ModelCreator`:
//! - wire endpoints at identical coordinates are electrically connected;
//! - element pins attach to the net at their transformed coordinate;
//! - tunnels merge all nets sharing the same `NetName` (within one circuit);
//! - custom `.dig` elements (subcircuits) are flattened: every instance gets
//!   its own coordinate namespace, and each parent pin is linked to the
//!   matching `In`/`Out`/`Clock` port inside the child;
//! - each net is driven by its single output or resolved by a bus when several
//!   outputs (or pull resistors) are attached.

use crate::elements;
use crate::pins::{
    ElemPin, PinDir, custom_element_pins, element_pins, is_ignored_element, output_bits,
    subcircuit_ports,
};
use digital_core::attrs::AttrValue;
use digital_core::model::{CoreError, Model, Pull, Signal, SignalId};
use digital_formats::{CircuitData, DigElement, DigFile, Library};
use std::collections::{HashMap, HashSet};

/// A circuit coordinate in a flattening namespace (0 = top level).
type Coord = (usize, i64, i64);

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

struct FlatElement {
    ns: usize,
    el: DigElement,
    pins: Vec<ElemPin>,
    out_sig: Vec<Option<SignalId>>,
}

/// Flattening state: built-in elements of all nesting levels plus the
/// connectivity edges inside nested namespaces.
struct Flattener<'a> {
    library: &'a Library,
    cache: HashMap<String, CircuitData>,
    elements: Vec<FlatElement>,
    wire_edges: Vec<(Coord, Coord)>,
    links: Vec<(Coord, Coord)>,
    wire_points: HashSet<Coord>,
    tunnels: Vec<(usize, String, (i64, i64))>,
    next_ns: usize,
}

impl<'a> Flattener<'a> {
    fn new(library: &'a Library) -> Self {
        Flattener {
            library,
            cache: HashMap::new(),
            elements: Vec::new(),
            wire_edges: Vec::new(),
            links: Vec::new(),
            wire_points: HashSet::new(),
            tunnels: Vec::new(),
            next_ns: 1,
        }
    }

    fn load_child(&mut self, element_name: &str) -> Result<CircuitData, CoreError> {
        let Some(path) = self.library.resolve(element_name) else {
            return Err(CoreError::new(format!("Element not found: {element_name}")));
        };
        let key = path.to_string_lossy().to_string();
        if let Some(c) = self.cache.get(&key) {
            return Ok(c.clone());
        }
        let file = DigFile::read(path).map_err(CoreError::new)?;
        let data = file.circuit();
        self.cache.insert(key, data.clone());
        Ok(data)
    }

    fn expand(
        &mut self,
        circuit: &CircuitData,
        ns: usize,
        is_child: bool,
        depth: usize,
        sub_name: &str,
    ) -> Result<(), CoreError> {
        if depth > 30 {
            let origin = circuit
                .origin
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            return Err(CoreError::new(format!(
                "The circuit {origin} imports itself!"
            )));
        }

        for w in &circuit.wires {
            let a = (ns, w.p1.0, w.p1.1);
            let b = (ns, w.p2.0, w.p2.1);
            self.wire_edges.push((a, b));
            self.wire_points.insert(a);
            self.wire_points.insert(b);
        }
        for el in &circuit.elements {
            if el.element_name != "Tunnel" {
                continue;
            }
            let label = el.attributes.string("NetName").trim().to_string();
            if label.is_empty() {
                continue;
            }
            self.tunnels.push((ns, label, el.pos));
        }

        for el in &circuit.elements {
            let name = el.element_name.as_str();
            if is_child && matches!(name, "In" | "Out" | "Clock") {
                continue;
            }
            if is_ignored_element(name) {
                continue;
            }
            if name != "Tunnel" && name.ends_with(".dig") {
                let child = self.load_child(name)?;
                if child.attributes.bool_or("isGeneric", false) {
                    return Err(CoreError::new(format!(
                        "Generic circuit not supported yet: {name}"
                    )));
                }
                let ports = subcircuit_ports(&child)?;
                let parent_pins = custom_element_pins(el, &child, &ports)?;
                let child_ns = self.next_ns;
                self.next_ns += 1;
                for pp in &parent_pins {
                    let port = ports
                        .find(&pp.name)
                        .ok_or_else(|| CoreError::new(format!("Pin {} not found", pp.name)))?;
                    self.links
                        .push(((ns, pp.pos.0, pp.pos.1), (child_ns, port.pos.0, port.pos.1)));
                }
                let child_sub = combine_names(sub_name, &el.attributes.label());
                self.expand(&child, child_ns, true, depth + 1, &child_sub)?;
                continue;
            }
            // built-in element (Tunnel included: its pin must stay on the net)
            let mut inst = el.clone();
            if is_child {
                let lab = inst.attributes.label();
                if lab.contains('*') {
                    let replaced = lab.replace('*', sub_name);
                    inst.attributes.insert("Label", AttrValue::Text(replaced));
                }
            }
            let pins = element_pins(&inst)?;
            self.elements.push(FlatElement {
                ns,
                el: inst,
                pins,
                out_sig: Vec::new(),
            });
        }
        Ok(())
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

/// Builds a [`Model`] for the given circuit. Subcircuits are resolved through
/// `library` when provided.
pub fn create_model(circuit: &CircuitData) -> Result<Model, CoreError> {
    create_model_with_library(circuit, &Library::empty())
}

pub fn create_model_with_library(
    circuit: &CircuitData,
    library: &Library,
) -> Result<Model, CoreError> {
    let mut model = Model::new();
    let osc = circuit
        .attributes
        .int_or("oscillationDetectionCounter", 1000);
    model.oscillation_detection_counter = if osc <= 0 { 1000 } else { osc as u32 };
    build_into(&mut model, circuit, library)?;
    Ok(model)
}

fn build_into(
    model: &mut Model,
    circuit: &CircuitData,
    library: &Library,
) -> Result<(), CoreError> {
    let mut fl = Flattener::new(library);
    fl.expand(circuit, 0, false, 0, "")?;

    // Output signals are allocated for built-in elements only; subcircuit
    // ports are wires into the child namespace, not separate drivers.
    for fe in fl.elements.iter_mut() {
        fe.out_sig = vec![None; fe.pins.len()];
        for (pi, p) in fe.pins.iter().enumerate() {
            if p.dir == PinDir::Output {
                let bits = output_bits(&fe.el, &p.name);
                let mut sig = Signal::new(&p.name, bits);
                sig.pull = p.pull;
                fe.out_sig[pi] = Some(model.add_signal(sig));
            }
        }
    }

    let mut uf = UnionFind::new();
    let mut coord: HashMap<Coord, usize> = HashMap::new();
    let pt = |c: Coord, uf: &mut UnionFind, coord: &mut HashMap<Coord, usize>| -> usize {
        if let Some(&id) = coord.get(&c) {
            id
        } else {
            let id = uf.add();
            coord.insert(c, id);
            id
        }
    };

    // Pins overlapping at the same coordinate form a direct-connection net
    // (relevant for tunnels placed directly on a pin, see NetList.java).
    let mut pin_count: HashMap<Coord, usize> = HashMap::new();
    for fe in &fl.elements {
        for p in &fe.pins {
            *pin_count.entry((fe.ns, p.pos.0, p.pos.1)).or_insert(0) += 1;
        }
    }

    for &(a, b) in &fl.wire_edges {
        let ia = pt(a, &mut uf, &mut coord);
        let ib = pt(b, &mut uf, &mut coord);
        uf.union(ia, ib);
    }
    // Port links: parent pin <-> child In/Out/Clock pin position.
    for &(a, b) in &fl.links {
        let ia = pt(a, &mut uf, &mut coord);
        let ib = pt(b, &mut uf, &mut coord);
        uf.union(ia, ib);
    }

    // tunnels: merge nets with the same label within the same circuit instance
    let mut tunnel_groups: HashMap<(usize, String), usize> = HashMap::new();
    for (ns, label, pos) in &fl.tunnels {
        let c = (*ns, pos.0, pos.1);
        let connected = fl.wire_points.contains(&c) || pin_count.get(&c).copied().unwrap_or(0) >= 2;
        if !connected {
            return Err(CoreError::new(format!(
                "A tunnel {label} is not connected!"
            )));
        }
        let pid = pt(c, &mut uf, &mut coord);
        let key = (*ns, label.clone());
        if let Some(&first) = tunnel_groups.get(&key) {
            uf.union(pid, first);
        } else {
            tunnel_groups.insert(key, pid);
        }
    }

    // pins attached at their coordinates
    let mut pins_at: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (ii, fe) in fl.elements.iter().enumerate() {
        for (pi, p) in fe.pins.iter().enumerate() {
            let id = pt((fe.ns, p.pos.0, p.pos.1), &mut uf, &mut coord);
            pins_at.entry(id).or_default().push((ii, pi));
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
            let pin = &fl.elements[ii].pins[pi];
            match pin.dir {
                PinDir::Input => inputs.push((ii, pi)),
                PinDir::Output => {
                    let sig = fl.elements[ii].out_sig[pi].expect("output pin has a signal");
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
    for (ii, fe) in fl.elements.iter().enumerate() {
        let mut in_sigs: Vec<SignalId> = Vec::new();
        for (pi, p) in fe.pins.iter().enumerate() {
            if p.dir == PinDir::Input {
                let sig = resolved.get(&(ii, pi)).copied().ok_or_else(|| {
                    CoreError::new(format!(
                        "Pin {} of element {} at ({}, {}) is not connected",
                        p.name, fe.el.element_name, fe.el.pos.0, fe.el.pos.1
                    ))
                })?;
                in_sigs.push(sig);
            }
        }
        let out_sigs: Vec<SignalId> = fe.out_sig.iter().flatten().copied().collect();
        elements::instantiate(&fe.el, &in_sigs, &out_sigs, model)?;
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

    #[test]
    fn flattens_a_subcircuit_with_default_shape() {
        let dir = std::env::temp_dir().join(format!("digital_rs_subtest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let child = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes/><pos x="100" y="20"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="240" y="40"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="100" y="20"/></wire>
<wire><p1 x="0" y="40"/><p2 x="100" y="60"/></wire>
<wire><p1 x="160" y="40"/><p2 x="240" y="40"/></wire>
</wires></circuit>"#;
        // Parent uses the default generic shape: inputs A=(100,100), B=(100,140),
        // output Y=(160,120) for a child element at (100,100) (Width default 3).
        let parent = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>X</string></entry></elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>Z</string></entry></elementAttributes><pos x="0" y="140"/></visualElement>
<visualElement><elementName>child.dig</elementName><elementAttributes/><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Q</string></entry></elementAttributes><pos x="240" y="120"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="100"/><p2 x="100" y="100"/></wire>
<wire><p1 x="0" y="140"/><p2 x="100" y="140"/></wire>
<wire><p1 x="160" y="120"/><p2 x="240" y="120"/></wire>
</wires></circuit>"#;
        std::fs::write(dir.join("child.dig"), child).unwrap();
        std::fs::write(dir.join("parent.dig"), parent).unwrap();
        let library = Library::scan(&dir);
        let circuit = parse(parent);
        let mut m = create_model_with_library(&circuit, &library).unwrap();
        assert_eq!(m.inputs.len(), 2);
        assert_eq!(m.test_outputs.len(), 1);
        assert_eq!(m.test_outputs[0].name, "Q");
        m.drive(m.inputs[0].id, 1, 0).unwrap();
        m.drive(m.inputs[1].id, 1, 0).unwrap();
        m.init_noise(false);
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 1);
        m.drive(m.inputs[1].id, 0, 0).unwrap();
        m.do_step();
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
