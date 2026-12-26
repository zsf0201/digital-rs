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
use crate::generic::GenericResolver;
use crate::pins::{
    ElemPin, PinDir, custom_element_pins, element_pins, is_ignored_element, is_switch_element,
    output_bits, subcircuit_ports,
};
use crate::switch_net::{SwitchKind, SwitchNetDef, SwitchNetworkNode, SwitchSpec};
use digital_core::attrs::AttrValue;
use digital_core::model::{
    CoreError, CoreResult, Model, Node, Pull, Signal, SignalId, StatsEntry, WriteCtx,
};
use digital_formats::{CircuitData, DigElement, DigFile, Library};
use digital_hgs::ObjRef;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A circuit coordinate in a flattening namespace (0 = top level).
type Coord = (usize, i64, i64);

/// Whether the Java element is a `Node` (so its outputs can observe a
/// `CommonBusValue` counted by `Statistics`). Wiring/IO elements such as
/// `In`, `Const`, `PullUp` and `Switch` are only `Element`s.
fn is_java_node_element(name: &str) -> bool {
    !matches!(
        name,
        "In" | "Out"
            | "LED"
            | "Const"
            | "Ground"
            | "VDD"
            | "PullUp"
            | "PullDown"
            | "Clock"
            | "Reset"
            | "Switch"
            | "DiodeForward"
            | "DiodeBackward"
            | "Fuse"
            | "BitExtender"
            | "Probe"
            | "Splitter"
            | "Tunnel"
            | "LightBulb"
            | "AsyncSeq"
    )
}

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

/// Maps top-level schematic elements and wires to the model signals that
/// carry their logic values.
///
/// Returned by [`create_model_with_library_and_probes`]. All indices refer to
/// the top-level [`CircuitData`] passed to the builder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelProbes {
    /// One entry per top-level `circuit.elements` item, in declaration order.
    /// Each row follows the pin order of `pins::element_pins` for built-in
    /// elements or `pins::custom_element_pins` for subcircuit instances.
    /// Ignored elements (drawing, test vectors, code fragments) have an empty
    /// row; pins without a resolved net are `None`.
    pub element_pins: Vec<Vec<Option<SignalId>>>,
    /// One entry per top-level `circuit.wires` item; the resolved signal of
    /// the net containing both wire endpoints, or `None` when the net has no
    /// model signal.
    pub wires: Vec<Option<SignalId>>,
}

struct FlatElement {
    ns: usize,
    el: DigElement,
    pins: Vec<ElemPin>,
    out_sig: Vec<Option<SignalId>>,
    /// Index of the source element in the top-level circuit (`None` for
    /// elements flattened from nested subcircuits).
    src_index: Option<usize>,
}

/// A circuit ready for flattening: either the raw (non-generic) circuit or
/// the concrete copy produced by [`GenericResolver`], together with the
/// per-element argument snapshots handed to nested generic subcircuits.
struct ResolvedInput {
    data: CircuitData,
    elem_args: Vec<Option<ObjRef>>,
}

impl ResolvedInput {
    fn raw(data: CircuitData) -> Self {
        let len = data.elements.len();
        ResolvedInput {
            data,
            elem_args: vec![None; len],
        }
    }
}

/// Flattening state: built-in elements of all nesting levels plus the
/// connectivity edges inside nested namespaces.
struct Flattener<'a> {
    library: &'a Library,
    generic: GenericResolver<'a>,
    cache: HashMap<String, CircuitData>,
    elements: Vec<FlatElement>,
    wire_edges: Vec<(Coord, Coord)>,
    links: Vec<(Coord, Coord)>,
    wire_points: HashSet<Coord>,
    tunnels: Vec<(usize, String, (i64, i64))>,
    next_ns: usize,
    collect_probes: bool,
    /// Top-level elements' pin positions in parent coordinates, in declaration
    /// order. Empty rows are either ignored elements or pinless subcircuits.
    top_pin_coords: Vec<Vec<(i64, i64)>>,
    /// Top-level subcircuit instances (their pins are resolved through links).
    top_subcircuits: Vec<usize>,
    /// Top-level wire endpoints in `circuit.wires` order.
    top_wire_ends: Vec<((i64, i64), (i64, i64))>,
}

impl<'a> Flattener<'a> {
    fn new(library: &'a Library, collect_probes: bool) -> Self {
        Flattener {
            library,
            generic: GenericResolver::new(library),
            cache: HashMap::new(),
            elements: Vec::new(),
            wire_edges: Vec::new(),
            links: Vec::new(),
            wire_points: HashSet::new(),
            tunnels: Vec::new(),
            next_ns: 1,
            collect_probes,
            top_pin_coords: Vec::new(),
            top_subcircuits: Vec::new(),
            top_wire_ends: Vec::new(),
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
        input: &ResolvedInput,
        ns: usize,
        is_child: bool,
        depth: usize,
        sub_name: &str,
    ) -> Result<(), CoreError> {
        let circuit = &input.data;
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

        if self.collect_probes && !is_child {
            self.top_pin_coords = vec![Vec::new(); circuit.elements.len()];
            self.top_subcircuits.clear();
            self.top_wire_ends.clear();
        }

        for w in &circuit.wires {
            let a = (ns, w.p1.0, w.p1.1);
            let b = (ns, w.p2.0, w.p2.1);
            if self.collect_probes && !is_child {
                self.top_wire_ends.push((w.p1, w.p2));
            }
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

        for (ei, el) in circuit.elements.iter().enumerate() {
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
                        .resolve_child(&child_raw, parent_args, &elem_generic)?;
                    ResolvedInput {
                        data: rc.circuit,
                        elem_args: rc.elem_args,
                    }
                } else {
                    ResolvedInput::raw(child_raw)
                };
                let ports = subcircuit_ports(&child_input.data)?;
                let parent_pins = custom_element_pins(el, &child_input.data, &ports)?;
                if self.collect_probes && !is_child {
                    self.top_pin_coords[ei] = parent_pins.iter().map(|p| p.pos).collect();
                    self.top_subcircuits.push(ei);
                }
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
                self.expand(&child_input, child_ns, true, depth + 1, &child_sub)?;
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
            if self.collect_probes && !is_child {
                self.top_pin_coords[ei] = pins.iter().map(|p| p.pos).collect();
            }
            self.elements.push(FlatElement {
                ns,
                el: inst,
                pins,
                out_sig: Vec::new(),
                src_index: if is_child { None } else { Some(ei) },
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

/// Builds a model from a circuit; a generic top circuit is resolved with its
/// enabled `GenericInitCode` arguments (Java `ModelCreator.fixGenerics`).
pub fn create_model_with_library(
    circuit: &CircuitData,
    library: &Library,
) -> Result<Model, CoreError> {
    build_model(circuit, library, None)
}

/// Builds a model together with [`ModelProbes`], mapping every top-level
/// element pin and wire to the generated model signal that carries its value.
///
/// The returned model is identical to [`create_model_with_library`]. Generic
/// top-level circuits are resolved as usual, but their probes are currently
/// placeholders (empty pin rows and `None` wires) because generic resolution
/// may rewrite elements and wires. Nested generic subcircuits are fully
/// supported because their parent pins are mapped from the resolved child
/// ports.
pub fn create_model_with_library_and_probes(
    circuit: &CircuitData,
    library: &Library,
) -> Result<(Model, ModelProbes), CoreError> {
    let mut model = Model::new();
    let osc = circuit
        .attributes
        .int_or("oscillationDetectionCounter", 1000);
    model.oscillation_detection_counter = if osc <= 0 { 1000 } else { osc as u32 };
    let probes = build_into_with_probes(&mut model, circuit, library, None, true)?;
    Ok((model, probes))
}

/// Builds a model from a circuit using the `generic` code of the test case
/// as the top-level arguments (Java `TestExecutor.createModel`): when the
/// circuit is generic and `generic_code` is non-empty, the test case args are
/// used instead of the `GenericInitCode` defaults.
pub fn create_model_with_testcase_generic(
    circuit: &CircuitData,
    library: &Library,
    generic_code: Option<&str>,
) -> Result<Model, CoreError> {
    build_model(circuit, library, generic_code)
}

fn build_model(
    circuit: &CircuitData,
    library: &Library,
    testcase_generic: Option<&str>,
) -> Result<Model, CoreError> {
    let mut model = Model::new();
    let osc = circuit
        .attributes
        .int_or("oscillationDetectionCounter", 1000);
    model.oscillation_detection_counter = if osc <= 0 { 1000 } else { osc as u32 };
    build_into(&mut model, circuit, library, testcase_generic)?;
    Ok(model)
}

/// Combinational inverter for an input pin selected by `inverterConfig`
/// (Java `InverterConfig.invert` wraps the input in a `NodeWithoutDelay`).
struct InvertNode {
    src: SignalId,
    out: SignalId,
    cached: (u64, u64),
}

impl Node for InvertNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let s = &signals[self.src];
        self.cached = (s.value, s.high_z);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (v, hz) = self.cached;
        ctx.set_raw(signals, self.out, !v, hz)
    }
}

/// Stored ROM content from the circuit's `romContent` attribute.
#[derive(Clone, Debug)]
enum StoredRom {
    /// Inline data field text (`<data>` in legacy `storedRoms`, `<dataField>`
    /// in current `romList`).
    Inline(String),
    /// External file reference (`<romFile>`), resolved relative to the
    /// circuit file.
    File { path: String, big_endian: bool },
}

/// Parses `romContent` (`ROMManager` legacy `storedRoms` or `ROMManagerFile`
/// `romList`), returning label -> stored ROM. Mirrors the XStream layout:
/// `<storedRoms><entry><string>Label</string><data>…</data></entry>…`
/// `<romList><roms><entry><string>Label</string><romData>…</romData>
/// | <romFile><romFile>path</romFile><bigEndian>false</bigEndian></romFile>
/// </entry>…</roms></romList>`
fn parse_rom_content(attrs: &digital_core::attrs::Attrs) -> CoreResult<HashMap<String, StoredRom>> {
    let mut out: HashMap<String, StoredRom> = HashMap::new();
    let Some(AttrValue::Tagged { tag, children, .. }) = attrs.get("romContent") else {
        return Ok(out);
    };
    let entries: &[AttrValue] = match tag.as_str() {
        "storedRoms" => children.as_slice(),
        "romList" => {
            // <romList><roms><entry>…</entry>…</roms></romList>
            let Some(roms) = children.iter().find_map(|c| match c {
                AttrValue::Tagged { tag, children, .. } if tag == "roms" => {
                    Some(children.as_slice())
                }
                _ => None,
            }) else {
                return Ok(out);
            };
            roms
        }
        _ => return Ok(out),
    };
    for entry in entries {
        let AttrValue::Tagged { tag, children, .. } = entry else {
            continue;
        };
        if tag != "entry" || children.len() < 2 {
            continue;
        }
        let label = children[0].deep_text();
        if label.is_empty() {
            continue;
        }
        let value = &children[1];
        let stored = match value {
            AttrValue::Tagged { tag, .. } if tag == "romData" => {
                // <romData><dataField>…</dataField></romData>
                StoredRom::Inline(value.deep_text())
            }
            AttrValue::Tagged { tag, children, .. } if tag == "romFile" => {
                // <romFile><romFile>path</romFile><bigEndian>false</bigEndian></romFile>
                let path = children.first().map(|c| c.deep_text()).unwrap_or_default();
                let big_endian = children
                    .get(1)
                    .map(|c| c.as_text().trim() == "true")
                    .unwrap_or(false);
                StoredRom::File { path, big_endian }
            }
            // legacy storedRoms: <data>…</data>
            other => StoredRom::Inline(other.as_text().to_string()),
        };
        out.insert(label, stored);
    }
    Ok(out)
}

/// Reads an external Logisim hex file (`v2.0 raw`) into a data field text
/// made of comma separated hex values.
pub(crate) fn read_hex_data_file(path: &std::path::Path) -> CoreResult<String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| CoreError::new(format!("could not load ROM file {}: {e}", path.display())))?;
    let mut tokens: Vec<String> = Vec::new();
    let mut header = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if header {
            header = false;
            if line.eq_ignore_ascii_case("v2.0 raw") || line.eq_ignore_ascii_case("v2.0") {
                continue;
            }
        }
        for tok in line.split_whitespace() {
            if let Some(p) = tok.find('*') {
                let count: usize = tok[..p]
                    .parse()
                    .map_err(|_| CoreError::new(format!("invalid ROM file token: {tok}")))?;
                let val = tok[p + 1..].trim_start_matches("0x");
                for _ in 0..count {
                    tokens.push(val.to_string());
                }
            } else {
                tokens.push(tok.trim_start_matches("0x").to_string());
            }
        }
    }
    Ok(tokens.join(","))
}

/// Java `ProgramMemoryLoader.preInit`: loads a hex file into the model's
/// program memory node(s) before `init()`.
pub fn preload_program_memory(
    model: &mut Model,
    base_file: Option<&std::path::Path>,
    file_name: &str,
    _big_endian: bool,
) -> CoreResult<()> {
    let load_err = || CoreError::new("Error loading the program memory.");
    let base_dir = base_file.and_then(|p| p.parent());
    let path = resolve_rom_file(base_dir, file_name);
    let text = read_hex_data_file(&path).map_err(|_| load_err())?;
    let mut data: Vec<u64> = Vec::new();
    for tok in text.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let v = u64::from_str_radix(t.trim_start_matches("0x"), 16).map_err(|_| load_err())?;
        data.push(v);
    }
    let nodes = model.program_memory_nodes();
    match nodes.len() {
        0 => Err(CoreError::new(
            "No program memory found! The program memory needs to be flagged as such.",
        )),
        1 => {
            model.set_program_memory(nodes[0], &data);
            Ok(())
        }
        _ => Err(CoreError::new(
            "If programs are to be loaded into several RAMs, all RAMs must have different labels!",
        )),
    }
}

/// Resolves a ROM file path using the lookup order of Java `FileLocator`:
/// 1. the path itself (relative paths anchored at the circuit's directory),
/// 2. `<circuit dir>/<file name>` (`new File(baseFile.getParentFile(), file.getName())`),
///    which also recovers foreign absolute paths such as `/home/.../rom_A.hex`.
fn resolve_rom_file(base_dir: Option<&std::path::Path>, path_str: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(path_str);
    let anchored = if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(b) = base_dir {
        b.join(p)
    } else {
        p.to_path_buf()
    };
    if anchored.is_file() {
        return anchored;
    }
    // Extract the trailing file name across both Windows and Unix separators.
    let name_part = path_str.rsplit(['/', '\\']).next().unwrap_or(path_str);
    if let Some(b) = base_dir {
        let fallback = b.join(name_part);
        if fallback.is_file() {
            return fallback;
        }
    }
    anchored
}

fn apply_stored_roms(elements: &mut [FlatElement], circuit: &CircuitData) -> CoreResult<()> {
    let stored = parse_rom_content(&circuit.attributes)?;
    if stored.is_empty() {
        return Ok(());
    }
    for fe in elements.iter_mut() {
        let name = fe.el.element_name.as_str();
        if !matches!(name, "ROM" | "ROMDualPort" | "EEPROM" | "EEPROMDualPort") {
            continue;
        }
        let label = fe.el.attributes.label();
        let Some(rom) = stored.get(&label) else {
            continue;
        };
        let text = match rom {
            StoredRom::Inline(t) => t.clone(),
            StoredRom::File { path, big_endian } => {
                let _ = big_endian;
                let base = circuit
                    .origin
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf());
                let full = resolve_rom_file(base.as_deref(), path);
                read_hex_data_file(&full)?
            }
        };
        fe.el.attributes.insert("Data", AttrValue::text(text));
    }
    Ok(())
}

fn make_inverted_signal(model: &mut Model, src: SignalId) -> SignalId {
    let bits = model.signals[src].bits;
    let v = model.signals[src].value;
    let hz = model.signals[src].high_z;
    let mut sig = Signal::new("~in", bits);
    sig.value = (!v) & sig.mask & !hz;
    sig.high_z = hz & sig.mask;
    let out = model.add_signal(sig);
    let node = InvertNode {
        src,
        out,
        cached: (v, hz),
    };
    model.add_node(&[src], Box::new(node));
    out
}

fn build_into(
    model: &mut Model,
    circuit: &CircuitData,
    library: &Library,
    testcase_generic: Option<&str>,
) -> Result<(), CoreError> {
    build_into_with_probes(model, circuit, library, testcase_generic, false).map(|_| ())
}

fn build_into_with_probes(
    model: &mut Model,
    circuit: &CircuitData,
    library: &Library,
    testcase_generic: Option<&str>,
    want_probes: bool,
) -> Result<ModelProbes, CoreError> {
    let top_is_generic = circuit.attributes.bool_or("isGeneric", false);
    let root_dir: Option<PathBuf> = circuit.origin.as_ref().map(|p| {
        if p.is_dir() {
            p.clone()
        } else {
            p.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| p.clone())
        }
    });
    let mut fl = Flattener::new(library, want_probes && !top_is_generic);
    let top = if top_is_generic {
        let rc = fl.generic.resolve_top(circuit, testcase_generic)?;
        ResolvedInput {
            data: rc.circuit,
            elem_args: rc.elem_args,
        }
    } else {
        ResolvedInput::raw(circuit.clone())
    };
    fl.expand(&top, 0, false, 0, "")?;
    apply_stored_roms(&mut fl.elements, &top.data)?;

    // Output signals are allocated for built-in elements only; subcircuit
    // ports are wires into the child namespace, not separate drivers.
    // Bidirectional pins (diodes) get their own driver signal; switch
    // terminals are resolved by the switch network instead.
    for fe in fl.elements.iter_mut() {
        fe.out_sig = vec![None; fe.pins.len()];
        if is_switch_element(&fe.el.element_name) {
            continue;
        }
        for (pi, p) in fe.pins.iter().enumerate() {
            if p.dir != PinDir::Input {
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
    let mut groups: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (pid, list) in pins_at {
        let root = uf.find(pid);
        groups.entry(root).or_default().extend(list);
    }

    struct NetBuild {
        resolved: SignalId,
        pull: Pull,
        is_bus: bool,
        switch_idx: Option<usize>,
    }
    let mut net_info: Vec<NetBuild> = Vec::new();
    let mut pin_net: HashMap<(usize, usize), usize> = HashMap::new();
    let mut switch_nets: Vec<SwitchNetDef> = Vec::new();
    // Union-find root -> `net_info` index, for resolving top-level pins and
    // wire endpoints after all nets have been built.
    let mut root_net: HashMap<usize, usize> = HashMap::new();

    let mut roots: Vec<usize> = groups.keys().copied().collect();
    roots.sort_unstable();
    for root in roots {
        let list = &groups[&root];
        let net_id = net_info.len();
        let mut drivers: Vec<(SignalId, Pull)> = Vec::new();
        let mut consumer_count = 0usize;
        let mut has_switch = false;
        let mut has_node_driver = false;
        let mut bits_hint: Option<u32> = None;
        for &(ii, pi) in list {
            pin_net.insert((ii, pi), net_id);
            let fe = &fl.elements[ii];
            let pin = &fe.pins[pi];
            if pin.dir == PinDir::Input {
                consumer_count += 1;
            } else if is_switch_element(&fe.el.element_name) {
                if pin.dir == PinDir::Both {
                    has_switch = true;
                }
            } else if let Some(sig) = fe.out_sig[pi] {
                drivers.push((sig, pin.pull));
                if is_java_node_element(&fe.el.element_name) {
                    has_node_driver = true;
                }
            }
            if pin.dir != PinDir::Input && bits_hint.is_none() {
                bits_hint = Some(output_bits(&fe.el, &pin.name));
            }
        }
        if has_switch {
            // switch touched net: resolved dynamically by the switch network
            let mut res = Pull::None;
            for &(_, pull) in &drivers {
                match pull {
                    Pull::PullDown => {
                        if res == Pull::PullUp {
                            return Err(CoreError::new(
                                "It's not allowed to connect a pull up and a pull down resistor to a single wire.",
                            ));
                        }
                        res = Pull::PullDown;
                    }
                    Pull::PullUp => {
                        if res == Pull::PullDown {
                            return Err(CoreError::new(
                                "It's not allowed to connect a pull up and a pull down resistor to a single wire.",
                            ));
                        }
                        res = Pull::PullUp;
                    }
                    Pull::Both => res = Pull::Both,
                    Pull::None => {}
                }
            }
            let driver_bits = drivers.first().map(|(s, _)| model.signals[*s].bits);
            if let Some(b) = driver_bits {
                for &(s, _) in &drivers {
                    if model.signals[s].bits != b {
                        return Err(CoreError::new(
                            "Not all connected outputs have the same bit count",
                        ));
                    }
                }
            }
            let bits = driver_bits.or(bits_hint).unwrap_or(1);
            let mut sig = Signal::new("net", bits);
            sig.value = 0;
            sig.high_z = if res == Pull::None { sig.mask } else { 0 };
            let out = model.add_signal(sig);
            let sidx = switch_nets.len();
            switch_nets.push(SwitchNetDef {
                bits,
                pull: res,
                out,
                drivers: drivers.iter().map(|(s, _)| *s).collect(),
            });
            net_info.push(NetBuild {
                resolved: out,
                pull: res,
                is_bus: true,
                switch_idx: Some(sidx),
            });
            root_net.insert(root, net_id);
        } else {
            let outs: Vec<SignalId> = drivers.iter().map(|(s, _)| *s).collect();
            if outs.is_empty() {
                if consumer_count == 0 {
                    continue;
                }
                return Err(CoreError::new(
                    "No output connected to a wire (wire). The state of the wire is undefined.",
                ));
            }
            if outs.len() == 1 && drivers[0].1 == Pull::None {
                net_info.push(NetBuild {
                    resolved: outs[0],
                    pull: Pull::None,
                    is_bus: false,
                    switch_idx: None,
                });
                root_net.insert(root, net_id);
            } else {
                let out = model.add_bus(outs, "net")?;
                let pull = model.buses.last().map(|b| b.resistor).unwrap_or(Pull::None);
                if has_node_driver {
                    if pull == Pull::PullUp {
                        model.add_stats(StatsEntry::countable(
                            "pullUp",
                            model.signals[out].bits,
                            0,
                            0,
                        ));
                    } else if pull == Pull::PullDown {
                        model.add_stats(StatsEntry::countable(
                            "pullDown",
                            model.signals[out].bits,
                            0,
                            0,
                        ));
                    }
                }
                net_info.push(NetBuild {
                    resolved: out,
                    pull,
                    is_bus: true,
                    switch_idx: None,
                });
                root_net.insert(root, net_id);
            }
        }
    }

    // Diodes need a pull resistor of the matching polarity at their output
    // (Java DiodeForward/DiodeBackward.setInputs checks the CommonBusValue).
    for (ii, fe) in fl.elements.iter().enumerate() {
        let name = fe.el.element_name.as_str();
        if name == "DiodeForward" || name == "DiodeBackward" {
            for (pi, p) in fe.pins.iter().enumerate() {
                if p.dir == PinDir::Both {
                    let nid = pin_net[&(ii, pi)];
                    let net = &net_info[nid];
                    let required = if name == "DiodeForward" {
                        Pull::PullDown
                    } else {
                        Pull::PullUp
                    };
                    if !net.is_bus || net.pull != required {
                        return Err(CoreError::new(if name == "DiodeForward" {
                            "Diode needs a pull down resistor at its output!"
                        } else {
                            "Diode needs a pull up resistor at its output!"
                        }));
                    }
                }
            }
        }
    }

    // Collect switch instances (NFET/PFET/FG/PFET, TransGate, Switch poles, Fuse)
    let mut switch_specs: Vec<SwitchSpec> = Vec::new();
    let check_one_bit = |sig: SignalId, model: &Model| -> Result<(), CoreError> {
        let b = model.signals[sig].bits;
        if b != 1 {
            return Err(CoreError::new(format!(
                "There are 1 bits needed, but {b} bits found"
            )));
        }
        Ok(())
    };
    let check_term_bits = |t: usize, bits: u32| -> Result<(), CoreError> {
        let b = switch_nets[t].bits;
        if b != bits {
            return Err(CoreError::new(format!(
                "There are {bits} bits needed, but {b} bits found"
            )));
        }
        Ok(())
    };
    for (ii, fe) in fl.elements.iter().enumerate() {
        let name = fe.el.element_name.as_str();
        if !is_switch_element(name) {
            continue;
        }
        let a = &fe.el.attributes;
        let mut inputs: Vec<SignalId> = Vec::new();
        let mut terms: Vec<usize> = Vec::new();
        for (pi, p) in fe.pins.iter().enumerate() {
            let nid = *pin_net
                .get(&(ii, pi))
                .ok_or_else(|| CoreError::new("switch pin is not connected to a net"))?;
            match p.dir {
                PinDir::Input => inputs.push(net_info[nid].resolved),
                PinDir::Both => {
                    let sidx = net_info[nid]
                        .switch_idx
                        .ok_or_else(|| CoreError::new("switch terminal on non switch net"))?;
                    terms.push(sidx);
                }
                PinDir::Output => {}
            }
        }
        let bits = a.bits();
        match name {
            "NFET" | "PFET" | "FGNFET" | "FGPFET" => {
                model.add_stats(StatsEntry::countable(name, bits, 0, 0))
            }
            "TransGate" => model.add_stats(StatsEntry::plain("TransGate")),
            "Relay" | "RelayDT" | "SwitchDT" => model.add_stats(StatsEntry::countable(
                name,
                bits,
                a.int_or("poles", 1).max(0) as u32,
                0,
            )),
            _ => {}
        }
        match name {
            "NFET" | "PFET" | "FGNFET" | "FGPFET" => {
                if inputs.len() != 1 || terms.len() != 2 {
                    return Err(CoreError::new(format!("{name} has an invalid pin count")));
                }
                check_one_bit(inputs[0], model)?;
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                let programmed = a.bool_or("Blown", false);
                let kind = match name {
                    "NFET" => SwitchKind::Nfet,
                    "PFET" => SwitchKind::Pfet,
                    "FGNFET" => SwitchKind::FgNfet { programmed },
                    _ => SwitchKind::FgPfet { programmed },
                };
                let unidirectional = a.bool_or("unidirectional", false);
                // Both NFET (PlainSwitch "D","S" + FROM2TO1) and PFET
                // ("S","D" + FROM1TO2) copy the resolved source (S) value to
                // the drain (D). For NFET the pins are ordered D, S.
                let (left, right) = if unidirectional && matches!(name, "NFET" | "FGNFET") {
                    (terms[1], terms[0])
                } else {
                    (terms[0], terms[1])
                };
                switch_specs.push(SwitchSpec {
                    kind,
                    controls: vec![inputs[0]],
                    left,
                    right,
                    unidirectional,
                });
            }
            "TransGate" => {
                if inputs.len() != 2 || terms.len() != 2 {
                    return Err(CoreError::new("TransGate has an invalid pin count"));
                }
                for &i in &inputs {
                    check_one_bit(i, model)?;
                }
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                switch_specs.push(SwitchSpec {
                    kind: SwitchKind::TransGate,
                    controls: vec![inputs[0], inputs[1]],
                    left: terms[0],
                    right: terms[1],
                    unidirectional: false,
                });
            }
            "Switch" => {
                let closed = a.bool_or("Closed", false);
                if terms.len() < 2 || !terms.len().is_multiple_of(2) {
                    return Err(CoreError::new("Switch has an invalid pin count"));
                }
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                // Java `Switch.registerNodes`: `switchActsAsInput` registers an
                // extra model input named by the label which drives the switch.
                let label = a.label();
                let input_ctrl =
                    if a.bool_or("switchActsAsInput", false) && !label.trim().is_empty() {
                        let sig = model.new_signal(&label, 1);
                        model.add_switch_input(sig, &label);
                        Some(sig)
                    } else {
                        None
                    };
                let mut p = 0;
                while p + 1 < terms.len() {
                    let (kind, controls) = match input_ctrl {
                        Some(sig) => (SwitchKind::SwitchInput, vec![sig]),
                        None => (SwitchKind::Static { closed }, Vec::new()),
                    };
                    switch_specs.push(SwitchSpec {
                        kind,
                        controls,
                        left: terms[p],
                        right: terms[p + 1],
                        unidirectional: false,
                    });
                    p += 2;
                }
            }
            "Relay" | "RelayDT" => {
                if inputs.len() != 2 || terms.is_empty() {
                    return Err(CoreError::new(format!("{name} has an invalid pin count")));
                }
                for &i in &inputs {
                    check_one_bit(i, model)?;
                }
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                let coils = vec![inputs[0], inputs[1]];
                if name == "Relay" {
                    if !terms.len().is_multiple_of(2) {
                        return Err(CoreError::new("Relay has an invalid pin count"));
                    }
                    let invers = a.bool_or("relayNormallyClosed", false);
                    let mut p = 0;
                    while p + 1 < terms.len() {
                        switch_specs.push(SwitchSpec {
                            kind: SwitchKind::Relay { invers },
                            controls: coils.clone(),
                            left: terms[p],
                            right: terms[p + 1],
                            unidirectional: false,
                        });
                        p += 2;
                    }
                } else {
                    if !terms.len().is_multiple_of(3) {
                        return Err(CoreError::new("RelayDT has an invalid pin count"));
                    }
                    // closed = in1 ^ in2: closed connects A-B, open connects A-C.
                    let mut p = 0;
                    while p + 2 < terms.len() {
                        switch_specs.push(SwitchSpec {
                            kind: SwitchKind::Relay { invers: false },
                            controls: coils.clone(),
                            left: terms[p],
                            right: terms[p + 1],
                            unidirectional: false,
                        });
                        switch_specs.push(SwitchSpec {
                            kind: SwitchKind::Relay { invers: true },
                            controls: coils.clone(),
                            left: terms[p],
                            right: terms[p + 2],
                            unidirectional: false,
                        });
                        p += 3;
                    }
                }
            }
            "SwitchDT" => {
                let poles = a.int_or("poles", 1).max(1) as usize;
                if terms.len() != poles * 3 {
                    return Err(CoreError::new("SwitchDT has an invalid pin count"));
                }
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                // Java `PlainSwitchDT`: initially open (closed = false), so
                // A-B is open and A-C is closed for every pole.
                for p in 0..poles {
                    switch_specs.push(SwitchSpec {
                        kind: SwitchKind::Static { closed: false },
                        controls: Vec::new(),
                        left: terms[3 * p],
                        right: terms[3 * p + 1],
                        unidirectional: false,
                    });
                    switch_specs.push(SwitchSpec {
                        kind: SwitchKind::Static { closed: true },
                        controls: Vec::new(),
                        left: terms[3 * p],
                        right: terms[3 * p + 2],
                        unidirectional: false,
                    });
                }
            }
            "Fuse" => {
                if terms.len() != 2 {
                    return Err(CoreError::new("Fuse has an invalid pin count"));
                }
                for &t in &terms {
                    check_term_bits(t, bits)?;
                }
                let blown = a.bool_or("Blown", false);
                switch_specs.push(SwitchSpec {
                    kind: SwitchKind::Static { closed: !blown },
                    controls: Vec::new(),
                    left: terms[0],
                    right: terms[1],
                    unidirectional: false,
                });
            }
            _ => {}
        }
    }

    // Java `Statistics` counts a switch-net pull resistor only if the bus is
    // observed by an Element node output (NFET/PFET/FG*/Relay/TransGate are
    // Nodes; Switch/Fuse are not).
    let mut node_switch_net = vec![false; switch_nets.len()];
    for spec in &switch_specs {
        let is_node = matches!(
            spec.kind,
            SwitchKind::Nfet
                | SwitchKind::Pfet
                | SwitchKind::FgNfet { .. }
                | SwitchKind::FgPfet { .. }
                | SwitchKind::TransGate
                | SwitchKind::Relay { .. }
        );
        if is_node {
            node_switch_net[spec.left] = true;
            node_switch_net[spec.right] = true;
        }
    }
    for (sidx, net) in switch_nets.iter().enumerate() {
        if !node_switch_net[sidx] {
            continue;
        }
        match net.pull {
            Pull::PullUp => model.add_stats(StatsEntry::countable("pullUp", net.bits, 0, 0)),
            Pull::PullDown => model.add_stats(StatsEntry::countable("pullDown", net.bits, 0, 0)),
            _ => {}
        }
    }

    // ---- element instantiation ----------------------------------------
    let mut inversions: Vec<(SignalId, SignalId)> = Vec::new();
    let mut pending_monoflops: Vec<(DigElement, Vec<SignalId>, Vec<SignalId>)> = Vec::new();
    for (ii, fe) in fl.elements.iter().enumerate() {
        if is_switch_element(&fe.el.element_name) {
            continue;
        }
        // Gates apply their input inversion inside GateNode; every other
        // element gets an explicitly inverted input signal (InverterConfig).
        let inv_cfg = fe.el.attributes.inverter_config();
        let gates_handle_inv = matches!(
            fe.el.element_name.as_str(),
            "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" | "Not"
        );
        let mut in_sigs: Vec<SignalId> = Vec::new();
        for (pi, p) in fe.pins.iter().enumerate() {
            if p.dir == PinDir::Input {
                let nid = pin_net.get(&(ii, pi)).copied().ok_or_else(|| {
                    CoreError::new(format!(
                        "Pin {} of element {} at ({}, {}) is not connected",
                        p.name, fe.el.element_name, fe.el.pos.0, fe.el.pos.1
                    ))
                })?;
                let mut sig = net_info[nid].resolved;
                if !gates_handle_inv && inv_cfg.iter().any(|n| n == &p.name) {
                    let inv_sig = make_inverted_signal(model, sig);
                    inversions.push((sig, inv_sig));
                    sig = inv_sig;
                }
                in_sigs.push(sig);
            }
        }
        // bidirectional readers are appended after the regular inputs
        for (pi, _p) in fe.pins.iter().enumerate() {
            if fe.pins[pi].dir == PinDir::Both {
                let nid = pin_net.get(&(ii, pi)).copied().ok_or_else(|| {
                    CoreError::new(format!(
                        "Pin {} of element {} at ({}, {}) is not connected",
                        fe.pins[pi].name, fe.el.element_name, fe.el.pos.0, fe.el.pos.1
                    ))
                })?;
                in_sigs.push(net_info[nid].resolved);
            }
        }
        let out_sigs: Vec<SignalId> = fe.out_sig.iter().flatten().copied().collect();
        if fe.el.element_name == "Monoflop" {
            // Needs the unique global clock (Java checks in `Element.init`).
            pending_monoflops.push((fe.el.clone(), in_sigs, out_sigs));
            continue;
        }
        elements::instantiate_with_root(&fe.el, &in_sigs, &out_sigs, model, root_dir.as_deref())
            .map_err(|e| {
                CoreError::new(format!(
                    "{} at ({}, {}): {}",
                    fe.el.element_name, fe.el.pos.0, fe.el.pos.1, e.message
                ))
            })?;
    }

    if !pending_monoflops.is_empty() {
        if model.clocks.len() != 1 {
            return Err(CoreError::new(
                "If a monoflop is used, there must be exactly one clock component!",
            ));
        }
        let gclk = model.clocks[0].id;
        for (el, ins, outs) in pending_monoflops {
            elements::instantiate_monoflop(&el, &ins, &outs, model, gclk).map_err(|e| {
                CoreError::new(format!(
                    "Monoflop at ({}, {}): {}",
                    el.pos.0, el.pos.1, e.message
                ))
            })?;
        }
    }

    if !switch_specs.is_empty() {
        let node = SwitchNetworkNode::new(switch_nets, switch_specs);
        node.register(model);
    }

    // Establish consistent initial signal values before `init()` runs the
    // noisy micro steps (Java initializes element outputs and buses in the
    // constructors/interconnect before Model.init()).
    for _ in 0..8 {
        model.resync_buses();
        for &(src, inv) in &inversions {
            let (v, hz) = {
                let s = &model.signals[src];
                (s.value, s.high_z)
            };
            let s = &mut model.signals[inv];
            s.value = (!v) & s.mask & !hz;
            s.high_z = hz & s.mask;
        }
        model.resync_dynamic_nets();
    }

    if !want_probes {
        return Ok(ModelProbes::default());
    }
    if top_is_generic {
        // `GenericResolver` may append elements and rewrites wires through
        // `WireConsistencyChecker`, so the resolved netlist no longer lines up
        // 1:1 with the original `circuit.elements`/`circuit.wires`. Return
        // size-preserving placeholders instead of misleading indices.
        return Ok(ModelProbes {
            element_pins: vec![Vec::new(); circuit.elements.len()],
            wires: vec![None; circuit.wires.len()],
        });
    }
    let mut element_pins: Vec<Vec<Option<SignalId>>> = vec![Vec::new(); fl.top_pin_coords.len()];
    // Top-level built-in elements map directly through `pin_net`.
    for (ii, fe) in fl.elements.iter().enumerate() {
        let Some(ti) = fe.src_index else { continue };
        if ti >= element_pins.len() {
            continue;
        }
        let row = (0..fe.pins.len())
            .map(|pi| {
                pin_net
                    .get(&(ii, pi))
                    .and_then(|&nid| net_info.get(nid))
                    .map(|net| net.resolved)
            })
            .collect();
        element_pins[ti] = row;
    }
    // Subcircuit parent pins and wire endpoints connect through coordinates
    // (wires/links/tunnels); resolve them via the final union-find groups.
    let mut resolve_coord = |c: (i64, i64)| -> Option<SignalId> {
        let id = *coord.get(&(0, c.0, c.1))?;
        let root = uf.find(id);
        let nid = *root_net.get(&root)?;
        net_info.get(nid).map(|net| net.resolved)
    };
    for &ti in &fl.top_subcircuits {
        if ti >= element_pins.len() {
            continue;
        }
        element_pins[ti] = fl.top_pin_coords[ti]
            .iter()
            .map(|&c| resolve_coord(c))
            .collect();
    }
    let wires = fl
        .top_wire_ends
        .iter()
        .map(|&(a, b)| resolve_coord(a).or_else(|| resolve_coord(b)))
        .collect();
    Ok(ModelProbes {
        element_pins,
        wires,
    })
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

    fn rom_circuit(rom_content: &str) -> CircuitData {
        let src = format!(
            r#"<circuit><version>1</version><attributes>
<entry><string>romContent</string>{rom_content}</entry>
</attributes>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry><entry><string>Bits</string><int>2</int></entry></elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>sel</string></entry></elementAttributes><pos x="0" y="140"/></visualElement>
<visualElement><elementName>ROM</elementName><elementAttributes><entry><string>Label</string><string>R</string></entry><entry><string>AddrBits</string><int>2</int></entry><entry><string>Bits</string><int>8</int></entry><entry><string>Data</string><data>ff,ff,ff,ff</data></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry><entry><string>Bits</string><int>8</int></entry></elementAttributes><pos x="240" y="120"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="100"/><p2 x="100" y="100"/></wire>
<wire><p1 x="0" y="140"/><p2 x="100" y="140"/></wire>
<wire><p1 x="160" y="120"/><p2 x="240" y="120"/></wire>
</wires></circuit>"#
        );
        parse(&src)
    }

    #[test]
    fn stored_roms_attribute_overrides_rom_memory() {
        let data = rom_circuit(
            r#"<storedRoms><entry><string>R</string><data>a,1b,2c,3d</data></entry></storedRoms>"#,
        );
        let mut m = create_model(&data).unwrap();
        let a = m.inputs[0].id;
        let sel = m.inputs[1].id;
        m.drive(a, 2, 0).unwrap();
        m.drive(sel, 1, 0).unwrap();
        m.init_noise(false);
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 0x2c);
    }

    #[test]
    fn rom_list_attribute_overrides_rom_memory() {
        let data = rom_circuit(
            r#"<romList><roms><entry><string>R</string><romData><dataField>5,6,7,8</dataField></romData></entry></roms></romList>"#,
        );
        let mut m = create_model(&data).unwrap();
        let a = m.inputs[0].id;
        let sel = m.inputs[1].id;
        m.drive(a, 3, 0).unwrap();
        m.drive(sel, 1, 0).unwrap();
        m.init_noise(false);
        assert_eq!(m.read_value(m.test_outputs[0].id).value(), 8);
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
