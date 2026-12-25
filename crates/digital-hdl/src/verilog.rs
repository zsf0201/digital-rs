//! Verilog export (port of `hdl.verilog2.*`).

use crate::HdlError;
use crate::model::{ClockIntegrator, Direction, Expr, HDLModel, NodeKind, Op, Renaming};
use crate::printer::{CodePrinter, Separator};
use crate::template::{eval_verilog_template, format_verilog_generic};
use crate::vhdl::{check_unique_net_names, emit_rows};
use digital_core::bits::mask;
use digital_core::testing_parser::{CellValue, parse_test};
use digital_formats::{CircuitData, Library};
use digital_hgs::Vm;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct VerilogRenaming;

const KEYWORDS: &[&str] = &[
    "always",
    "and",
    "assign",
    "automatic",
    "begin",
    "buf",
    "bufif0",
    "bufif1",
    "case",
    "casex",
    "casez",
    "cell",
    "cmos",
    "config",
    "deassign",
    "default",
    "defparam",
    "design",
    "disable",
    "edge",
    "else",
    "end",
    "endcase",
    "endconfig",
    "endfunction",
    "endgenerate",
    "endmodule",
    "endprimitive",
    "endspecify",
    "endtable",
    "endtask",
    "event",
    "for",
    "force",
    "forever",
    "fork",
    "function",
    "generate",
    "genvar",
    "highz0",
    "highz1",
    "if",
    "ifnone",
    "incdir",
    "include",
    "initial",
    "inout",
    "input",
    "instance",
    "integer",
    "join",
    "large",
    "liblist",
    "library",
    "localparam",
    "macromodule",
    "medium",
    "module",
    "nand",
    "negedge",
    "nmos",
    "nor",
    "noshowcancelledno",
    "not",
    "notif0",
    "notif1",
    "or",
    "output",
    "parameter",
    "pmos",
    "posedge",
    "primitive",
    "pull0",
    "pull1",
    "pulldown",
    "pullup",
    "pulsestyle_oneventglitch",
    "pulsestyle_ondetectglitch",
    "remos",
    "real",
    "realtime",
    "reg",
    "release",
    "repeat",
    "rnmos",
    "rpmos",
    "rtran",
    "rtranif0",
    "rtranif1",
    "scalared",
    "showcancelled",
    "signed",
    "small",
    "specify",
    "specparam",
    "strong0",
    "strong1",
    "supply0",
    "supply1",
    "table",
    "task",
    "time",
    "tran",
    "tranif0",
    "tranif1",
    "tri",
    "tri0",
    "tri1",
    "triand",
    "trior",
    "trireg",
    "unsigned",
    "use",
    "vectored",
    "wait",
    "wand",
    "weak0",
    "weak1",
    "while",
    "wire",
    "wor",
    "xnor",
    "xor",
];

impl Renaming for VerilogRenaming {
    fn check_name(&self, name: &str) -> String {
        let first_ok = name
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false);
        if KEYWORDS.contains(&name.to_lowercase().as_str()) || !first_ok {
            let escaped = name.replace([' ', '\t'], "_");
            return format!("\\{escaped} ");
        }
        clean_name(name)
    }
}

fn clean_name(name: &str) -> String {
    let mut sb = String::new();
    let mut need_escaping = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '$' {
            sb.push(c);
        } else {
            match c {
                '\\' => {}
                '\t' | ' ' => sb.push('_'),
                '/' | '!' | '~' | '\u{00AC}' => sb.push_str("not"),
                _ => {
                    sb.push(c);
                    need_escaping = true;
                }
            }
        }
    }
    if need_escaping {
        format!("\\{sb} ")
    } else {
        sb
    }
}

pub fn get_range(bits: u32) -> String {
    if bits == 1 {
        String::new()
    } else {
        format!("[{}:0]", bits - 1)
    }
}

pub fn get_type(def: Direction, dir: Direction, bits: u32) -> String {
    let mut result = if dir == Direction::InOut {
        "inout".to_string()
    } else if def == Direction::In {
        "input".to_string()
    } else {
        "output".to_string()
    };
    if bits > 1 {
        result.push_str(&format!(" [{}:0]", bits - 1));
    }
    result
}

pub fn value(val: u64, bits: u32) -> String {
    let masked = if bits >= 64 { val } else { val & mask(bits) };
    format!("{bits}'b{masked:b}")
}

struct VerilogModuleState {
    code: String,
    written: bool,
    generics: Vec<String>,
}

struct VerilogLibrary {
    map: HashMap<String, HashMap<String, VerilogModuleState>>,
    vm: Vm,
}

impl VerilogLibrary {
    fn new() -> Self {
        VerilogLibrary {
            map: HashMap::new(),
            vm: Vm::new(),
        }
    }

    fn get_module(
        &mut self,
        element_name: &str,
        attrs: &digital_core::attrs::Attrs,
        root: Option<&Path>,
        inputs: &[(String, u32)],
        outputs: &[(String, u32)],
    ) -> Result<(String, bool), HdlError> {
        let res = eval_verilog_template(element_name, attrs, root, &mut self.vm, inputs, outputs)?;
        let entry = self.map.entry(element_name.to_string()).or_default();
        if let Some(e) = entry.get(&res.module_name) {
            if e.code != res.code {
                return Err(HdlError::new(format!(
                    "If an external component is used twice, the code must be identical: {}",
                    res.module_name
                )));
            }
            return Ok((res.module_name, false));
        }
        entry.insert(
            res.module_name.clone(),
            VerilogModuleState {
                code: res.code,
                written: false,
                generics: res.generics,
            },
        );
        Ok((res.module_name, true))
    }

    fn mark_written(&mut self, element_name: &str, module_name: &str) {
        if let Some(entry) = self.map.get_mut(element_name)
            && let Some(e) = entry.get_mut(module_name)
        {
            e.written = true;
        }
    }

    fn code(&self, element_name: &str, module_name: &str) -> Option<&str> {
        self.map
            .get(element_name)
            .and_then(|m| m.get(module_name))
            .map(|e| e.code.as_str())
    }

    fn generics(&self, element_name: &str, module_name: &str) -> Vec<String> {
        self.map
            .get(element_name)
            .and_then(|m| m.get(module_name))
            .map(|e| e.generics.clone())
            .unwrap_or_default()
    }
}

pub struct VerilogCreator<'a> {
    out: &'a mut CodePrinter,
    library: VerilogLibrary,
    custom_printed: HashSet<String>,
}

impl<'a> VerilogCreator<'a> {
    pub fn new(out: &'a mut CodePrinter) -> Self {
        VerilogCreator {
            out,
            library: VerilogLibrary::new(),
            custom_printed: HashSet::new(),
        }
    }

    pub fn print_hdl_circuit(
        &mut self,
        model: &mut HDLModel,
        circuit_id: usize,
        module_name: &str,
    ) -> Result<(), HdlError> {
        if model.circuits[circuit_id].skip_hdl {
            return Ok(());
        }
        let root = model.root.clone();
        let node_ids = model.circuits[circuit_id].node_order.clone();
        for nid in node_ids {
            let is_custom = model.circuits[circuit_id].nodes[nid].is_custom();
            if is_custom {
                let child = match &model.circuits[circuit_id].nodes[nid].kind {
                    NodeKind::Custom { circuit, .. } => *circuit,
                    _ => unreachable!(),
                };
                let name = model.circuits[circuit_id].nodes[nid].element_name.clone();
                let child_module = model.circuits[child].hdl_entity_name.clone();
                model.circuits[circuit_id].nodes[nid].hdl_entity_name = Some(child_module.clone());
                if !self.custom_printed.contains(&name) {
                    self.print_hdl_circuit(model, child, &child_module)?;
                    self.custom_printed.insert(name);
                }
            } else if model.circuits[circuit_id].nodes[nid].is_build_in() {
                let element_name = model.circuits[circuit_id].nodes[nid].element_name.clone();
                let attrs = model.circuits[circuit_id].nodes[nid].attrs.clone();
                let inputs: Vec<(String, u32)> = model.circuits[circuit_id].nodes[nid]
                    .inputs
                    .iter()
                    .map(|&p| {
                        let port = &model.circuits[circuit_id].ports[p];
                        (port.name.clone(), port.bits)
                    })
                    .collect();
                let outputs: Vec<(String, u32)> = model.circuits[circuit_id].nodes[nid]
                    .outputs
                    .iter()
                    .map(|&p| {
                        let port = &model.circuits[circuit_id].ports[p];
                        (port.name.clone(), port.bits)
                    })
                    .collect();
                let (module, is_new) = self.library.get_module(
                    &element_name,
                    &attrs,
                    root.as_deref(),
                    &inputs,
                    &outputs,
                )?;
                if is_new {
                    let code = self
                        .library
                        .code(&element_name, &module)
                        .unwrap_or_default()
                        .to_string();
                    self.out.println(&code);
                    self.library.mark_written(&element_name, &module);
                }
                model.circuits[circuit_id].nodes[nid].hdl_entity_name = Some(module);
            }
        }

        let circuit = &model.circuits[circuit_id];
        let description = circuit.description.clone();
        self.out.println_empty();
        if !description.trim().is_empty() {
            self.out.print_comment("// ", &description);
        }
        self.out
            .print("module ")
            .print(module_name)
            .println(" (")
            .inc();
        write_ports(self.out, circuit);
        self.out.dec();
        self.out.println_empty().println(");");
        self.out.inc();
        for (net_id, net) in circuit.active_nets() {
            if net.needs_variable {
                let bits = circuit.net_bits(net_id).unwrap_or(1);
                let range = if bits > 1 {
                    format!(" [{}:0]", bits - 1)
                } else {
                    String::new()
                };
                self.out
                    .print("wire")
                    .print(&range)
                    .print(" ")
                    .print(net.name.as_deref().unwrap_or(""))
                    .println(";");
            }
        }
        let mut num = 0usize;
        let node_ids = circuit.node_order.clone();
        for nid in node_ids {
            let node = &model.circuits[circuit_id].nodes[nid];
            match &node.kind {
                NodeKind::Assignment { .. } => {
                    print_expression_assignment(self.out, model, circuit_id, nid)?;
                }
                NodeKind::BuildIn { .. } | NodeKind::Custom { .. } => {
                    print_module_instantiation(
                        self.out,
                        model,
                        circuit_id,
                        nid,
                        num,
                        &self.library,
                    )?;
                    num += 1;
                }
                NodeKind::SplitterOneToMany { .. } => {
                    print_one_to_many(self.out, model, circuit_id, nid)?;
                }
                NodeKind::SplitterManyToOne { .. } => {
                    print_many_to_one(self.out, model, circuit_id, nid)?;
                }
            }
        }
        for &p in &model.circuits[circuit_id].outputs {
            let port = &model.circuits[circuit_id].ports[p];
            if let Some(net_id) = port.net {
                let net = &model.circuits[circuit_id].nets[net_id];
                if net.needs_variable || net.is_input {
                    self.out
                        .print("assign ")
                        .print(&port.name)
                        .print(" = ")
                        .print(net.name.as_deref().unwrap_or(""))
                        .println(";");
                }
            }
        }
        self.out.dec().println("endmodule");
        Ok(())
    }
}

fn port_comment(out: &CodePrinter, description: &str, has_separator: bool) -> String {
    let last = out.as_str().rsplit('\n').next().unwrap_or("");
    let indent = last.chars().take_while(|c| *c == ' ').count();
    let col = last.chars().count() + usize::from(has_separator);
    let mut result = String::new();
    for (i, line) in description.split('\n').enumerate() {
        if i == 0 {
            result.push_str(" // ");
        } else {
            result.push('\n');
            result.push_str(&" ".repeat(col.saturating_sub(indent)));
            result.push_str(" // ");
        }
        result.push_str(line);
    }
    result.push('\n');
    result
}

pub fn write_ports(out: &mut CodePrinter, circuit: &crate::model::HDLCircuit) {
    let mut sep = Separator::new(",\n");
    let total = circuit.inputs.len() + circuit.outputs.len();
    let mut index = 0usize;
    for &p in &circuit.inputs {
        index += 1;
        sep.check(out);
        let port = &circuit.ports[p];
        out.print(&get_type(Direction::In, port.direction, port.bits))
            .print(" ")
            .print(&port.name);
        if port.has_description() {
            sep.set_line_finalizer(port_comment(
                out,
                port.description.as_deref().unwrap_or(""),
                index < total,
            ));
        }
    }
    for &p in &circuit.outputs {
        index += 1;
        sep.check(out);
        let port = &circuit.ports[p];
        out.print(&get_type(Direction::Out, port.direction, port.bits))
            .print(" ")
            .print(&port.name);
        if port.has_description() {
            sep.set_line_finalizer(port_comment(
                out,
                port.description.as_deref().unwrap_or(""),
                index < total,
            ));
        }
    }
    sep.close(out);
}

fn print_many_to_one(
    out: &mut CodePrinter,
    model: &HDLModel,
    cid: usize,
    nid: usize,
) -> Result<(), HdlError> {
    let circuit = &model.circuits[cid];
    let node = &circuit.nodes[nid];
    let target = node
        .outputs
        .first()
        .and_then(|&p| circuit.ports[p].net)
        .and_then(|n| circuit.nets[n].name.clone());
    if let Some(target) = target {
        for a in node.splitter_assignments().unwrap_or(&[]) {
            out.print("assign ").print(&target).print("[");
            if a.lsb == a.msb {
                out.print_i64(a.lsb as i64);
            } else {
                out.print_i64(a.msb as i64)
                    .print(":")
                    .print_i64(a.lsb as i64);
            }
            out.print("] = ");
            print_expression(out, circuit, &a.expr)?;
            out.println(";");
        }
    }
    Ok(())
}

fn print_one_to_many(
    out: &mut CodePrinter,
    model: &HDLModel,
    cid: usize,
    nid: usize,
) -> Result<(), HdlError> {
    let circuit = &model.circuits[cid];
    let node = &circuit.nodes[nid];
    let source = node
        .inputs
        .first()
        .and_then(|&p| circuit.ports[p].net)
        .and_then(|n| circuit.nets[n].name.clone())
        .unwrap_or_default();
    let split = node.output_split().unwrap_or(&[]);
    for (i, &out_port) in node.outputs.iter().enumerate() {
        let Some(sp) = split.get(i) else { continue };
        let Some(net) = circuit.ports[out_port].net else {
            continue;
        };
        let name = circuit.nets[net].name.as_deref().unwrap_or("");
        out.print("assign ")
            .print(name)
            .print(" = ")
            .print(&source)
            .print("[");
        if circuit.ports[out_port].bits == 1 {
            out.print_i64(sp.pos);
        } else {
            out.print_i64(sp.pos + sp.bits - 1)
                .print(":")
                .print_i64(sp.pos);
        }
        out.println("];");
    }
    Ok(())
}

fn print_module_instantiation(
    out: &mut CodePrinter,
    model: &HDLModel,
    cid: usize,
    nid: usize,
    num: usize,
    library: &VerilogLibrary,
) -> Result<(), HdlError> {
    let circuit = &model.circuits[cid];
    let node = &circuit.nodes[nid];
    let entity_name = node.hdl_entity_name.clone().unwrap_or_default();
    let label = node.attrs.label();
    if !label.is_empty() {
        out.print("// ").println(&label.replace('\n', " "));
    }
    out.print(&entity_name).print(" ");
    if !node.is_custom() {
        let generics = library.generics(&node.element_name, &entity_name);
        if !generics.is_empty() {
            out.println("#(").inc();
            let mut sep = Separator::new(",\n");
            for name in &generics {
                sep.check(out);
                let value = format_verilog_generic(&node.attrs, name)?;
                out.print(".")
                    .print(name)
                    .print("(")
                    .print(&value)
                    .print(")");
            }
            out.dec();
            out.println_empty().println(")");
        }
    }
    let instance_name = format!("{}_i{}", entity_name.trim(), num);
    out.print(&instance_name).println(" (");
    out.inc();
    let mut sep = Separator::new(",\n");
    if let Some(assignments) = node.assignments() {
        for a in assignments {
            sep.check(out);
            out.print(".").print(&a.name).print("( ");
            print_expression(out, circuit, &a.expr)?;
            out.print(" )");
        }
    }
    for &o in &node.outputs {
        if let Some(net) = circuit.ports[o].net {
            sep.check(out);
            out.print(".")
                .print(&circuit.ports[o].name)
                .print("( ")
                .print(circuit.nets[net].name.as_deref().unwrap_or(""))
                .print(" )");
        }
    }
    for &o in &node.in_outputs {
        if let Some(net) = circuit.ports[o].net {
            sep.check(out);
            out.print(".")
                .print(&circuit.ports[o].name)
                .print("( ")
                .print(circuit.nets[net].name.as_deref().unwrap_or(""))
                .print(" )");
        }
    }
    out.dec();
    out.println_empty().println(");");
    Ok(())
}

fn print_expression_assignment(
    out: &mut CodePrinter,
    model: &HDLModel,
    cid: usize,
    nid: usize,
) -> Result<(), HdlError> {
    let circuit = &model.circuits[cid];
    let node = &circuit.nodes[nid];
    let Some(expr) = node.expr() else {
        return Ok(());
    };
    let target = node
        .outputs
        .first()
        .and_then(|&p| circuit.ports[p].net)
        .and_then(|n| circuit.nets[n].name.clone());
    if let Some(target) = target {
        out.print("assign ").print(&target).print(" = ");
        print_expression(out, circuit, expr)?;
        out.println(";");
    }
    Ok(())
}

pub fn print_expression(
    out: &mut CodePrinter,
    circuit: &crate::model::HDLCircuit,
    expr: &Expr,
) -> Result<(), HdlError> {
    match expr {
        Expr::Var(net) => {
            out.print(circuit.nets[*net].name.as_deref().unwrap_or(""));
        }
        Expr::VarRange { net, msb, lsb } => {
            out.print(circuit.nets[*net].name.as_deref().unwrap_or(""))
                .print("[");
            if msb == lsb {
                out.print_i64(*msb as i64);
            } else {
                out.print_i64(*msb as i64).print(":").print_i64(*lsb as i64);
            }
            out.print("]");
        }
        Expr::Constant { value: v, bits } => {
            out.print(&value(*v, *bits));
        }
        Expr::Not(inner) => {
            out.print("~ ");
            if matches!(inner.as_ref(), Expr::Not(_)) {
                out.print("(");
                print_expression(out, circuit, inner)?;
                out.print(")");
            } else {
                print_expression(out, circuit, inner)?;
            }
        }
        Expr::Operate { op, operands } => {
            out.print("(");
            let op_str = match op {
                Op::Or => " | ",
                Op::And => " & ",
                Op::Xor => " ^ ",
            };
            for (i, e) in operands.iter().enumerate() {
                if i > 0 {
                    out.print(op_str);
                }
                print_expression(out, circuit, e)?;
            }
            out.print(")");
        }
    }
    Ok(())
}

pub fn generate_verilog(
    circuit: &CircuitData,
    library: &Library,
    clock_integrator: Option<&mut dyn ClockIntegrator>,
    top_module_name: Option<&str>,
) -> Result<(String, HDLModel), HdlError> {
    if !circuit.attributes.string("romContent").is_empty() {
        return Err(HdlError::new("Centrally defined ROMs are not supported!"));
    }
    let mut model = HDLModel::create(circuit, library, clock_integrator)?;
    model.rename_labels(Box::new(VerilogRenaming))?;
    for c in &mut model.circuits {
        check_unique_net_names(c)?;
    }
    let top = match top_module_name {
        Some(n) => n.to_string(),
        None => {
            let file_name = circuit
                .origin
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("main");
            let stem = file_name.split('.').next().unwrap_or(file_name);
            VerilogRenaming.check_name(stem)
        }
    };
    let mut out = CodePrinter::new();
    out.println("/*");
    out.println(" * Generated by Digital. Don't modify this file!");
    out.println(" * Any changes will be lost if this file is regenerated.");
    out.println(" */");
    let main = model.main;
    let mut creator = VerilogCreator::new(&mut out);
    creator.print_hdl_circuit(&mut model, main, &top)?;
    Ok((out.into_string(), model))
}

pub fn export_verilog(circuit: &CircuitData, library: &Library) -> Result<String, HdlError> {
    generate_verilog(circuit, library, None, None).map(|(s, _)| s)
}

pub fn export_verilog_with_clock(
    circuit: &CircuitData,
    library: &Library,
    clock_integrator: &mut dyn ClockIntegrator,
) -> Result<String, HdlError> {
    generate_verilog(circuit, library, Some(clock_integrator), None).map(|(s, _)| s)
}

pub fn write_verilog(
    circuit: &CircuitData,
    library: &Library,
    out_file: &Path,
) -> Result<Vec<PathBuf>, HdlError> {
    let file_name = out_file
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("main.v");
    let stem = file_name.split('.').next().unwrap_or(file_name);
    let top = VerilogRenaming.check_name(stem);
    let (text, model) = generate_verilog(circuit, library, None, Some(&top))?;
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| HdlError::new(format!("could not create folder: {e}")))?;
    }
    std::fs::write(out_file, text)
        .map_err(|e| HdlError::new(format!("could not write {}: {e}", out_file.display())))?;
    let benches = generate_verilog_testbenches(circuit, &model, &top, file_name)?;
    let dir = out_file.parent().unwrap_or_else(|| Path::new("."));
    let mut paths = Vec::new();
    for (name, content) in benches {
        let p = dir.join(name);
        std::fs::write(&p, content)
            .map_err(|e| HdlError::new(format!("could not write {}: {e}", p.display())))?;
        paths.push(p);
    }
    Ok(paths)
}

// ---------------------------------------------------------------------------
// Test bench generation
// ---------------------------------------------------------------------------

pub fn generate_verilog_testbenches(
    circuit: &CircuitData,
    model: &HDLModel,
    top_module_name: &str,
    top_file_name: &str,
) -> Result<Vec<(String, String)>, HdlError> {
    let mut filename = top_file_name.to_string();
    if let Some(p) = filename.find('.')
        && p > 0
    {
        filename.truncate(p);
    }
    let mut out = Vec::new();
    for tc in circuit.test_cases() {
        if tc
            .generic
            .as_deref()
            .map(|g| !g.trim().is_empty())
            .unwrap_or(false)
        {
            return Err(HdlError::new("Test case has generic code!"));
        }
        let test_name = if !tc.label.is_empty() {
            format!("{}_{}_tb", filename, tc.label)
        } else {
            format!("{filename}_tb")
        };
        let content = write_test_bench(model, top_module_name, &test_name, &tc.test_data)?;
        out.push((format!("{test_name}.v"), content));
    }
    Ok(out)
}

fn to_binary_string(_val: u64, ty: &CellValue, bits: u32) -> String {
    let (mut bin, fill) = match ty {
        CellValue::DontCare => (String::new(), 'x'),
        CellValue::HighZ => (String::new(), 'z'),
        CellValue::Clock => (String::new(), '0'),
        CellValue::Normal(v) => {
            let masked = if bits >= 64 { *v } else { *v & mask(bits) };
            (format!("{masked:b}"), '0')
        }
    };
    if bin.len() < bits as usize {
        let diff = bits as usize - bin.len();
        bin = format!("{}{}", fill.to_string().repeat(diff), bin);
    }
    bin
}

fn write_test_bench(
    model: &HDLModel,
    module_name: &str,
    test_name: &str,
    test_data: &str,
) -> Result<String, HdlError> {
    let parsed = parse_test(test_data).map_err(|e| HdlError::new(e.to_string()))?;
    let rows = emit_rows(&parsed)?;
    let main = model.get_main();
    let mut out = CodePrinter::new();
    out.print("//  A testbench for ").println(test_name);
    out.println("`timescale 1us/1ns").println_empty();
    out.print("module ").print(test_name).println(";");
    out.inc();
    for &p in &main.get_ports() {
        let port = &main.ports[p];
        let mut decl = match port.direction {
            Direction::In => "wire ".to_string(),
            Direction::Out => "reg ".to_string(),
            Direction::InOut => "/* Invalid port */".to_string(),
        };
        if port.bits > 1 {
            decl.push_str(&format!("[{}:0] ", port.bits - 1));
        }
        decl.push_str(&port.name);
        out.print("  ").print(&decl).println(";");
    }
    out.println_empty();
    out.print(module_name)
        .print(" ")
        .print(module_name)
        .print("0 (")
        .println_empty();
    out.inc();
    let mut comma = Separator::new(",\n");
    for &p in &main.get_ports() {
        comma.check(&mut out);
        let name = &main.ports[p].name;
        out.print(&format!(".{name}({name})"));
    }
    out.dec()
        .println_empty()
        .print(");")
        .println_empty()
        .println_empty();

    let mut data_order: Vec<usize> = Vec::new();
    let mut inputs_in_order: Vec<usize> = Vec::new();
    let mut outputs_in_order: Vec<usize> = Vec::new();
    for name in &parsed.names {
        let save_name = model.check_name(name);
        let found = main
            .get_ports()
            .into_iter()
            .find(|&p| main.ports[p].name == save_name);
        match found {
            Some(p) => {
                data_order.push(p);
                if main.ports[p].direction == Direction::Out {
                    inputs_in_order.push(p);
                } else {
                    outputs_in_order.push(p);
                }
            }
            None => {
                return Err(HdlError::new(format!(
                    "Test signal {name} not found in the circuit!"
                )));
            }
        }
    }
    let row_bits: u32 = data_order.iter().map(|&p| main.ports[p].bits).sum();

    let mut pattern_lines = String::new();
    let mut row_index = 0usize;
    let mut write_values = |values: &[CellValue], is_clock: bool, clock: i32| {
        pattern_lines.push_str(&format!("  patterns[{row_index}] = {row_bits}'b"));
        for (i, val) in values.iter().enumerate() {
            let p = data_order[i];
            let port = &main.ports[p];
            if port.direction == Direction::Out {
                if matches!(val, CellValue::Clock) {
                    pattern_lines.push_str(&clock.to_string());
                } else {
                    pattern_lines.push_str(&to_binary_string(0, val, port.bits));
                }
                pattern_lines.push('_');
            }
        }
        let mut first = true;
        for (i, val) in values.iter().enumerate() {
            let p = data_order[i];
            let port = &main.ports[p];
            if port.direction == Direction::In {
                if !first {
                    pattern_lines.push('_');
                }
                first = false;
                if is_clock {
                    pattern_lines.push_str(&to_binary_string(0, &CellValue::DontCare, port.bits));
                } else {
                    pattern_lines.push_str(&to_binary_string(0, val, port.bits));
                }
            }
        }
        pattern_lines.push_str(";\n");
        row_index += 1;
    };
    for row in &rows {
        let contains_clock = row.iter().any(|v| matches!(v, CellValue::Clock));
        if contains_clock {
            write_values(row, true, 0);
            write_values(row, true, 1);
        }
        write_values(row, false, 0);
    }
    let line_count = row_index;

    let pattern_range1 = if row_bits == 1 {
        String::new()
    } else {
        format!("[{}:0] ", row_bits - 1)
    };
    let pattern_range2 = if line_count == 1 {
        String::new()
    } else {
        format!("[0:{}]", line_count - 1)
    };
    out.inc();
    out.print("reg ")
        .print(&pattern_range1)
        .print("patterns")
        .print(&pattern_range2)
        .println(";");
    let mut loop_var = "i".to_string();
    let mut lv = 0;
    while main
        .get_ports()
        .iter()
        .any(|&p| main.ports[p].name == loop_var)
    {
        loop_var = format!("i{lv}");
        lv += 1;
    }
    out.print("integer ").print(&loop_var).println(";");
    out.println_empty().println("initial begin");
    out.println(&pattern_lines);
    out.inc();
    out.print(&format!(
        "for ({loop_var} = 0; {loop_var} < {line_count}; {loop_var} = {loop_var} + 1)\n"
    ));
    out.println("begin").inc();
    let mut range_start = row_bits as i32 - 1;
    for &p in &inputs_in_order {
        let port = &main.ports[p];
        let range_end = range_start - port.bits as i32 + 1;
        let range_str = if range_start != range_end {
            format!("[{range_start}:{range_end}]")
        } else {
            format!("[{range_start}]")
        };
        out.print(&format!("{} = patterns[{loop_var}]{range_str};", port.name))
            .println_empty();
        range_start -= port.bits as i32;
    }
    out.println("#10;");
    for &p in &outputs_in_order {
        let port = &main.ports[p];
        let dont_care = format!("{}'hx", port.bits);
        let range_end = range_start - port.bits as i32 + 1;
        let range_str = if range_start != range_end {
            format!("[{range_start}:{range_end}]")
        } else {
            format!("[{range_start}]")
        };
        out.print(&format!(
            "if (patterns[{loop_var}]{range_str} !== {dont_care})"
        ))
        .println("begin");
        out.inc();
        out.print(&format!(
            "if ({} !== patterns[{loop_var}]{range_str})",
            port.name
        ))
        .println("begin");
        out.inc();
        out.print(&format!(
            "$display(\"%d:{}: (assertion error). Expected %h, found %h\", {loop_var}, patterns[{loop_var}]{range_str}, {});",
            port.name, port.name
        ))
        .println_empty();
        out.println("$finish;");
        out.dec().println("end");
        out.dec().println("end");
        range_start -= port.bits as i32;
    }
    out.dec();
    out.println("end");
    out.println_empty()
        .println("$display(\"All tests passed.\");");
    out.dec().println("end");
    out.println("endmodule");
    Ok(out.into_string())
}

/// Helper used by tests: evaluate a Verilog template directly.
pub fn eval_template_code(
    element_name: &str,
    attrs: &digital_core::attrs::Attrs,
    root: Option<&Path>,
) -> Result<String, HdlError> {
    let mut vm = Vm::new();
    eval_verilog_template(element_name, attrs, root, &mut vm, &[], &[]).map(|r| r.code)
}
