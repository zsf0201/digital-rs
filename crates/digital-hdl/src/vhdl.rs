//! VHDL export (port of `hdl.vhdl2.*`).

use crate::HdlError;
use crate::model::{ClockIntegrator, Direction, Expr, HDLModel, NodeKind, Op, Renaming};
use crate::printer::{CodePrinter, Separator};
use crate::template::{eval_vhdl_template, format_vhdl_generic, vhdl_value};
use digital_core::attrs::Attrs;
use digital_core::testing_parser::{CellValue, ParsedTest, Runtime, Stmt, parse_test};
use digital_formats::{CircuitData, Library};
use digital_hgs::Vm;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

type EntityTemplate = (String, bool, Vec<(String, String)>);

pub struct VHDLRenaming;

const KEYWORDS: &[&str] = &[
    "abs",
    "access",
    "after",
    "alias",
    "all",
    "and",
    "architecture",
    "array",
    "assert",
    "attribute",
    "begin",
    "block",
    "body",
    "buffer",
    "bus",
    "case",
    "component",
    "configuration",
    "constant",
    "disconnect",
    "downto",
    "else",
    "elsif",
    "end",
    "entity",
    "exit",
    "file",
    "for",
    "function",
    "generate",
    "generic",
    "group",
    "guarded",
    "if",
    "impure",
    "in",
    "inertial",
    "inout",
    "is",
    "label",
    "library",
    "linkage",
    "literal",
    "loop",
    "map",
    "mod",
    "nand",
    "new",
    "next",
    "nor",
    "not",
    "null",
    "of",
    "on",
    "open",
    "or",
    "others",
    "out",
    "package",
    "port",
    "postponed",
    "procedure",
    "process",
    "pure",
    "range",
    "record",
    "register",
    "reject",
    "rem",
    "report",
    "return",
    "rol",
    "ror",
    "select",
    "severity",
    "signal",
    "shared",
    "sla",
    "sll",
    "sra",
    "srl",
    "subtype",
    "then",
    "to",
    "transport",
    "type",
    "unaffected",
    "units",
    "until",
    "use",
    "variable",
    "wait",
    "when",
    "while",
    "with",
    "xnor",
    "xor",
];

impl Renaming for VHDLRenaming {
    fn check_name(&self, name: &str) -> String {
        if KEYWORDS.contains(&name.to_lowercase().as_str()) {
            return format!("p_{name}");
        }
        let mut name = name.to_string();
        if name
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
        {
            name = format!("n{name}");
        }
        clean_name(&name)
    }
}

fn clean_name(name: &str) -> String {
    let mut sb = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            sb.push(c);
        } else {
            match c {
                '/' | '!' | '~' | '\u{00AC}' => sb.push_str("not"),
                '=' => sb.push_str("eq"),
                '<' => sb.push_str("le"),
                '>' => sb.push_str("gr"),
                _ => {
                    if !sb.is_empty() && !sb.ends_with('_') {
                        sb.push('_');
                    }
                }
            }
        }
    }
    while sb.ends_with('_') {
        sb.pop();
    }
    sb
}

pub fn get_type(bits: u32) -> String {
    if bits == 1 {
        "std_logic".to_string()
    } else {
        format!("std_logic_vector({} downto 0)", bits - 1)
    }
}

pub fn check_unique_net_names(circuit: &mut crate::model::HDLCircuit) -> Result<(), HdlError> {
    let len = circuit.nets.len();
    for i in 0..len {
        if circuit.nets[i].removed || !circuit.nets[i].user_named {
            continue;
        }
        let name = circuit.nets[i].name.clone().unwrap_or_default();
        let dup = (0..len).any(|j| {
            j != i
                && !circuit.nets[j].removed
                && circuit.nets[j]
                    .name
                    .as_deref()
                    .map(|n| n.eq_ignore_ascii_case(&name))
                    .unwrap_or(false)
        });
        if dup {
            let mut new_name = format!("s_{name}");
            let mut k = 1;
            while (0..len).any(|j| {
                !circuit.nets[j].removed
                    && circuit.nets[j]
                        .name
                        .as_deref()
                        .map(|n| n.eq_ignore_ascii_case(&new_name))
                        .unwrap_or(false)
            }) {
                new_name = format!("s_{name}{k}");
                k += 1;
            }
            circuit.nets[i].name = Some(new_name);
        }
    }
    for i in 0..len {
        if circuit.nets[i].removed {
            continue;
        }
        for j in (i + 1)..len {
            if circuit.nets[j].removed {
                continue;
            }
            if let (Some(a), Some(b)) = (&circuit.nets[i].name, &circuit.nets[j].name)
                && a.eq_ignore_ascii_case(b)
            {
                return Err(HdlError::new(format!("Names are not unique: {a}=={b}")));
            }
        }
    }
    Ok(())
}

struct VhdlEntityState {
    code: String,
    written: bool,
    generics: Vec<(String, String)>,
}

struct Vhdllibrary {
    map: HashMap<String, HashMap<String, VhdlEntityState>>,
    vm: Vm,
}

impl Vhdllibrary {
    fn new() -> Self {
        Vhdllibrary {
            map: HashMap::new(),
            vm: Vm::new(),
        }
    }

    fn get_entity(
        &mut self,
        element_name: &str,
        attrs: &Attrs,
        root: Option<&Path>,
    ) -> Result<EntityTemplate, HdlError> {
        let res = eval_vhdl_template(element_name, attrs, root, &mut self.vm)?;
        let entry = self.map.entry(element_name.to_string()).or_default();
        if let Some(e) = entry.get(&res.entity_name) {
            if e.code != res.code {
                return Err(HdlError::new(format!(
                    "If an external component is used twice, the code must be identical: {}",
                    res.entity_name
                )));
            }
            return Ok((res.entity_name, false, e.generics.clone()));
        }
        entry.insert(
            res.entity_name.clone(),
            VhdlEntityState {
                code: res.code,
                written: false,
                generics: res.generics.clone(),
            },
        );
        Ok((res.entity_name, true, res.generics))
    }

    fn mark_written(&mut self, element_name: &str, entity_name: &str) {
        if let Some(entry) = self.map.get_mut(element_name)
            && let Some(e) = entry.get_mut(entity_name)
        {
            e.written = true;
        }
    }

    fn code(&self, element_name: &str, entity_name: &str) -> Option<&str> {
        self.map
            .get(element_name)
            .and_then(|m| m.get(entity_name))
            .map(|e| e.code.as_str())
    }

    fn generics(&self, element_name: &str, entity_name: &str) -> Vec<(String, String)> {
        self.map
            .get(element_name)
            .and_then(|m| m.get(entity_name))
            .map(|e| e.generics.clone())
            .unwrap_or_default()
    }
}

pub struct VhdlCreator<'a> {
    out: &'a mut CodePrinter,
    library: Vhdllibrary,
    custom_printed: HashSet<String>,
}

impl<'a> VhdlCreator<'a> {
    pub fn new(out: &'a mut CodePrinter) -> Self {
        VhdlCreator {
            out,
            library: Vhdllibrary::new(),
            custom_printed: HashSet::new(),
        }
    }

    pub fn print_hdl_circuit(
        &mut self,
        model: &mut HDLModel,
        circuit_id: usize,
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
                let child_entity = model.circuits[child].hdl_entity_name.clone();
                model.circuits[circuit_id].nodes[nid].hdl_entity_name = Some(child_entity);
                if !self.custom_printed.contains(&name) {
                    self.print_hdl_circuit(model, child)?;
                    self.custom_printed.insert(name);
                }
            } else if model.circuits[circuit_id].nodes[nid].is_build_in() {
                let element_name = model.circuits[circuit_id].nodes[nid].element_name.clone();
                let attrs = model.circuits[circuit_id].nodes[nid].attrs.clone();
                let (entity_name, is_new, _) =
                    self.library
                        .get_entity(&element_name, &attrs, root.as_deref())?;
                if is_new {
                    let code = self
                        .library
                        .code(&element_name, &entity_name)
                        .unwrap_or_default()
                        .trim_end_matches([' ', '\t', '\n', '\r'])
                        .to_string();
                    self.out.println_empty();
                    self.out.println(&code);
                    self.out.println_empty();
                    self.library.mark_written(&element_name, &entity_name);
                }
                model.circuits[circuit_id].nodes[nid].hdl_entity_name = Some(entity_name);
            }
        }

        let circuit = &model.circuits[circuit_id];
        let entity_name = circuit.hdl_entity_name.clone();
        let description = circuit.description.clone();
        let has_description = !description.trim().is_empty();

        self.out.println_empty();
        self.out.println("LIBRARY ieee;");
        self.out.println("USE ieee.std_logic_1164.all;");
        self.out.println("USE ieee.numeric_std.all;");
        self.out.println_empty();
        if has_description {
            self.out.print_comment("-- ", &description);
        }
        self.out
            .print("entity ")
            .print(&entity_name)
            .println(" is")
            .inc();
        write_ports(self.out, circuit);
        self.out.dec();
        self.out.print("end ").print(&entity_name).println(";");
        self.out.println_empty();
        self.out
            .print(&format!("architecture Behavioral of {entity_name}"))
            .println(" is")
            .inc();
        for (net_id, net) in circuit.active_nets() {
            if net.needs_variable {
                let bits = circuit.net_bits(net_id).unwrap_or(1);
                self.out
                    .print("signal ")
                    .print(net.name.as_deref().unwrap_or(""))
                    .print(": ")
                    .print(&get_type(bits))
                    .println(";");
            }
        }
        self.out.dec().println("begin").inc();

        let mut num = 0usize;
        let node_ids = circuit.node_order.clone();
        for nid in node_ids {
            let node = &model.circuits[circuit_id].nodes[nid];
            match &node.kind {
                NodeKind::Assignment { .. } => {
                    print_expression_assignment(self.out, model, circuit_id, nid)?;
                }
                NodeKind::BuildIn { .. } | NodeKind::Custom { .. } => {
                    print_entity_instantiation(
                        self.out,
                        model,
                        circuit_id,
                        nid,
                        num,
                        &self.library,
                        root.as_deref(),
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
                        .print(&port.name)
                        .print(" <= ")
                        .print(net.name.as_deref().unwrap_or(""))
                        .println(";");
                }
            }
        }
        self.out.dec().println("end Behavioral;");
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
            result.push_str(" -- ");
        } else {
            result.push('\n');
            result.push_str(&" ".repeat(col.saturating_sub(indent)));
            result.push_str(" -- ");
        }
        result.push_str(line);
    }
    result.push('\n');
    result
}

pub fn write_ports(out: &mut CodePrinter, circuit: &crate::model::HDLCircuit) {
    out.println("port (").inc();
    let mut sep = Separator::new(";\n");
    let total = circuit.inputs.len() + circuit.outputs.len();
    let mut index = 0usize;
    for &p in &circuit.inputs {
        index += 1;
        sep.check(out);
        let port = &circuit.ports[p];
        out.print(&port.name)
            .print(": ")
            .print(dir_name(port.direction, "in"))
            .print(" ")
            .print(&get_type(port.bits));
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
        out.print(&port.name)
            .print(": ")
            .print(dir_name(port.direction, "out"))
            .print(" ")
            .print(&get_type(port.bits));
        if port.has_description() {
            sep.set_line_finalizer(port_comment(
                out,
                port.description.as_deref().unwrap_or(""),
                index < total,
            ));
        }
    }
    sep.close(out);
    out.println(");").dec();
}

fn dir_name(d: Direction, def: &str) -> &'static str {
    match d {
        Direction::InOut => "inout",
        _ => {
            if def == "in" {
                "in"
            } else {
                "out"
            }
        }
    }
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
            out.print(&target).print("(");
            if a.lsb == a.msb {
                out.print_i64(a.lsb as i64);
            } else {
                out.print_i64(a.msb as i64)
                    .print(" downto ")
                    .print_i64(a.lsb as i64);
            }
            out.print(") <= ");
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
        out.print(name).print(" <= ").print(&source).print("(");
        if circuit.ports[out_port].bits == 1 {
            out.print_i64(sp.pos);
        } else {
            out.print_i64(sp.pos + sp.bits - 1)
                .print(" downto ")
                .print_i64(sp.pos);
        }
        out.println(");");
    }
    Ok(())
}

fn print_entity_instantiation(
    out: &mut CodePrinter,
    model: &HDLModel,
    cid: usize,
    nid: usize,
    num: usize,
    library: &Vhdllibrary,
    root: Option<&Path>,
) -> Result<(), HdlError> {
    let circuit = &model.circuits[cid];
    let node = &circuit.nodes[nid];
    let entity_name = node.hdl_entity_name.clone().unwrap_or_default();
    out.print("gate")
        .print_u64(num as u64)
        .print(": entity work.")
        .print(&entity_name);
    let label = node.attrs.label();
    if !label.is_empty() {
        out.print(" -- ").print(&label.replace('\n', " "));
    }
    out.println_empty().inc();
    if !node.is_custom() {
        let generics = library.generics(&node.element_name, &entity_name);
        if !generics.is_empty() {
            out.println("generic map (").inc();
            let mut sep = Separator::new(",\n");
            for (name, ty) in &generics {
                sep.check(out);
                let value = format_vhdl_generic(&node.attrs, name, ty)?;
                out.print(name).print(" => ").print(&value);
            }
            out.println(")").dec();
        }
    }
    let _ = root;
    out.println("port map (").inc();
    let mut sep = Separator::new(",\n");
    if let Some(assignments) = node.assignments() {
        for a in assignments {
            sep.check(out);
            out.print(&a.name).print(" => ");
            print_expression(out, circuit, &a.expr)?;
        }
    }
    for &o in &node.outputs {
        if let Some(net) = circuit.ports[o].net {
            sep.check(out);
            out.print(&circuit.ports[o].name)
                .print(" => ")
                .print(circuit.nets[net].name.as_deref().unwrap_or(""));
        }
    }
    for &o in &node.in_outputs {
        if let Some(net) = circuit.ports[o].net {
            sep.check(out);
            out.print(&circuit.ports[o].name)
                .print(" => ")
                .print(circuit.nets[net].name.as_deref().unwrap_or(""));
        }
    }
    out.println(");").dec().dec();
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
        out.print(&target).print(" <= ");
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
                .print("(");
            if msb == lsb {
                out.print_i64(*msb as i64);
            } else {
                out.print_i64(*msb as i64)
                    .print(" downto ")
                    .print_i64(*lsb as i64);
            }
            out.print(")");
        }
        Expr::Constant { value, bits } => {
            out.print(&vhdl_value(*value, *bits));
        }
        Expr::Not(inner) => {
            out.print("NOT ");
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
                Op::Or => " OR ",
                Op::And => " AND ",
                Op::Xor => " XOR ",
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

pub fn generate_vhdl(
    circuit: &CircuitData,
    library: &Library,
    clock_integrator: Option<&mut dyn ClockIntegrator>,
) -> Result<(String, HDLModel), HdlError> {
    if !circuit.attributes.string("romContent").is_empty() {
        return Err(HdlError::new("Centrally defined ROMs are not supported!"));
    }
    let mut model = HDLModel::create(circuit, library, clock_integrator)?;
    model.rename_labels(Box::new(VHDLRenaming))?;
    for c in &mut model.circuits {
        check_unique_net_names(c)?;
    }
    let mut out = CodePrinter::new();
    out.println("-- generated by Digital. Don't modify this file!");
    out.println("-- Any changes will be lost if this file is regenerated.");
    let main = model.main;
    let mut creator = VhdlCreator::new(&mut out);
    creator.print_hdl_circuit(&mut model, main)?;
    Ok((out.into_string(), model))
}

pub fn export_vhdl(circuit: &CircuitData, library: &Library) -> Result<String, HdlError> {
    generate_vhdl(circuit, library, None).map(|(s, _)| s)
}

pub fn export_vhdl_with_clock(
    circuit: &CircuitData,
    library: &Library,
    clock_integrator: &mut dyn ClockIntegrator,
) -> Result<String, HdlError> {
    generate_vhdl(circuit, library, Some(clock_integrator)).map(|(s, _)| s)
}

pub fn write_vhdl(
    circuit: &CircuitData,
    library: &Library,
    out_file: &Path,
) -> Result<Vec<PathBuf>, HdlError> {
    let (text, model) = generate_vhdl(circuit, library, None)?;
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| HdlError::new(format!("could not create folder: {e}")))?;
    }
    std::fs::write(out_file, text)
        .map_err(|e| HdlError::new(format!("could not write {}: {e}", out_file.display())))?;
    let file_name = out_file
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("main.vhdl");
    let benches = generate_vhdl_testbenches(circuit, &model, file_name)?;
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

pub fn generate_vhdl_testbenches(
    circuit: &CircuitData,
    model: &HDLModel,
    top_file_name: &str,
) -> Result<Vec<(String, String)>, HdlError> {
    let mut filename = top_file_name.to_string();
    if let Some(p) = filename.find('.')
        && p > 0
    {
        filename.truncate(p);
    }
    let renaming = VHDLRenaming;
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
            format!("{}_{}_tb", filename, renaming.check_name(&tc.label))
        } else {
            format!("{filename}_tb")
        };
        let content = write_test_bench(model, &test_name, &tc.test_data)?;
        out.push((format!("{test_name}.vhdl"), content));
    }
    Ok(out)
}

pub(crate) fn emit_rows(parsed: &ParsedTest) -> Result<Vec<Vec<CellValue>>, HdlError> {
    let mut rows = Vec::new();
    let mut rt = Runtime::new(0);
    emit_stmts(parsed, &parsed.stmts, &mut rt, &mut rows)?;
    Ok(rows)
}

fn emit_stmts(
    parsed: &ParsedTest,
    stmts: &[Stmt],
    rt: &mut Runtime,
    rows: &mut Vec<Vec<CellValue>>,
) -> Result<(), HdlError> {
    for st in stmts {
        match st {
            Stmt::Row(row) => {
                let mut vals: Vec<CellValue> = Vec::new();
                for item in &row.items {
                    match item {
                        digital_core::testing_parser::RowItem::Value(v) => vals.push(v.clone()),
                        digital_core::testing_parser::RowItem::Bits { count, expr } => {
                            let value = expr
                                .eval(rt, None)
                                .map_err(|e| HdlError::new(e.to_string()))?;
                            let mut m: i64 = 1i64.wrapping_shl(count.wrapping_sub(1) as u32);
                            for _ in 0..*count {
                                let bit = (value & m) != 0;
                                vals.push(CellValue::Normal(if bit { 1 } else { 0 }));
                                m = ((m as u64) >> 1) as i64;
                            }
                        }
                        digital_core::testing_parser::RowItem::Expr(expr) => {
                            let v = expr
                                .eval(rt, None)
                                .map_err(|e| HdlError::new(e.to_string()))?;
                            vals.push(CellValue::Normal(v as u64));
                        }
                    }
                }
                if vals.len() != parsed.names.len() {
                    return Err(HdlError::new(format!(
                        "Expected {} but found {} values in line {}!",
                        parsed.names.len(),
                        vals.len(),
                        row.line
                    )));
                }
                rows.push(vals);
            }
            Stmt::Let { name, expr } => {
                let v = expr
                    .eval(rt, None)
                    .map_err(|e| HdlError::new(e.to_string()))?;
                rt.set_var(name, v);
            }
            Stmt::ResetRandom => rt.reset_random(),
            Stmt::Repeat { var, count, inner } => {
                rt.push_scope();
                let mut i = 0i64;
                while i < *count {
                    rt.set_var(var, i);
                    emit_stmts(parsed, inner, rt, rows)?;
                    i += 1;
                }
                rt.pop_scope();
            }
            Stmt::While { cond, inner } => loop {
                let c = cond
                    .eval(rt, None)
                    .map_err(|e| HdlError::new(e.to_string()))?;
                if c == 0 {
                    break;
                }
                emit_stmts(parsed, inner, rt, rows)?;
            },
        }
    }
    Ok(())
}

fn simple_value(bits: u32, c: char) -> String {
    if bits == 1 {
        format!("'{c}'")
    } else {
        format!("\"{}\"", c.to_string().repeat(bits as usize))
    }
}

fn write_test_bench(
    model: &HDLModel,
    test_name: &str,
    test_data: &str,
) -> Result<String, HdlError> {
    let parsed = parse_test(test_data).map_err(|e| HdlError::new(e.to_string()))?;
    let rows = emit_rows(&parsed)?;
    let main = model.get_main();
    let renaming = VHDLRenaming;
    let mut out = CodePrinter::new();
    out.print("--  A testbench for ").println(test_name);
    out.println("LIBRARY ieee;");
    out.println("USE ieee.std_logic_1164.all;");
    out.println("USE ieee.numeric_std.all;");
    out.println_empty();
    out.print("entity ").print(test_name).println(" is");
    out.print("end ").print(test_name).println(";");
    out.println_empty();
    out.print(&format!("architecture behav of {test_name}"))
        .println(" is")
        .inc();
    out.println("component main").inc();
    write_ports(&mut out, main);
    out.dec().println("end component;");
    out.println_empty();
    for &p in &main.inputs {
        let port = &main.ports[p];
        out.print("signal ")
            .print(&port.name)
            .print(" : ")
            .print(&get_type(port.bits))
            .println(";");
    }
    for &p in &main.outputs {
        let port = &main.ports[p];
        out.print("signal ")
            .print(&port.name)
            .print(" : ")
            .print(&get_type(port.bits))
            .println(";");
    }
    out.print("function to_string ( a: std_logic_vector) return string is\n    variable b : string (1 to a'length) := (others => NUL);\n    variable stri : integer := 1; \nbegin\n    for i in a'range loop\n        b(stri) := std_logic'image(a((i)))(2);\n    stri := stri+1;\n    end loop;\n    return b;\nend function;\n");
    out.dec().println("begin").inc();
    out.println("main_0 : main port map (").inc();
    let mut comma = Separator::new(",\n");
    for &p in main.inputs.iter().chain(&main.outputs) {
        comma.check(&mut out);
        let name = &main.ports[p].name;
        out.print(&format!("{name} => {name}"));
    }
    out.println(" );").dec();
    out.println("process").inc();

    let mut data_order: Vec<usize> = Vec::new();
    out.println("type pattern_type is record").inc();
    for name in &parsed.names {
        let save_name = renaming.check_name(name);
        let found = main
            .get_ports()
            .into_iter()
            .find(|&p| main.ports[p].name == save_name);
        match found {
            Some(p) => {
                out.print(&main.ports[p].name)
                    .print(" : ")
                    .print(&get_type(main.ports[p].bits))
                    .println(";");
                data_order.push(p);
            }
            None => {
                return Err(HdlError::new(format!(
                    "Test signal {name} not found in the circuit!"
                )));
            }
        }
    }
    out.dec().println("end record;");
    out.println("type pattern_array is array (natural range <>) of pattern_type;");
    out.println("constant patterns : pattern_array := (").inc();

    let mut row_index = 0usize;
    let mut first_row = true;
    let write_row = |out: &mut CodePrinter,
                     values: &[CellValue],
                     is_clock: bool,
                     clock: i32,
                     first_row: &mut bool,
                     row_index: &mut usize|
     -> Result<(), HdlError> {
        if !*first_row {
            out.print(&format!(", -- i={}\n", *row_index - 1));
        }
        *first_row = false;
        out.print("(");
        let mut sep = Separator::new(", ");
        for (i, val) in values.iter().enumerate() {
            sep.check(out);
            let p = data_order[i];
            let port = &main.ports[p];
            let bits = port.bits;
            match val {
                CellValue::Normal(v) => {
                    if is_clock && port.direction == Direction::In {
                        out.print(&simple_value(bits, '-'));
                    } else {
                        out.print(&vhdl_value(*v, bits));
                    }
                }
                CellValue::DontCare => {
                    out.print(&simple_value(bits, '-'));
                }
                CellValue::HighZ => {
                    out.print(&simple_value(bits, 'Z'));
                }
                CellValue::Clock => {
                    out.print(&format!("'{clock}'"));
                }
            }
        }
        out.print(")");
        *row_index += 1;
        Ok(())
    };

    for row in &rows {
        let contains_clock = row.iter().any(|v| matches!(v, CellValue::Clock));
        if contains_clock {
            write_row(&mut out, row, true, 0, &mut first_row, &mut row_index)?;
            write_row(&mut out, row, true, 1, &mut first_row, &mut row_index)?;
        }
        write_row(&mut out, row, false, 0, &mut first_row, &mut row_index)?;
    }
    out.println(");").dec();

    let mut loop_var = "i".to_string();
    let mut lv = 0;
    while main
        .get_ports()
        .iter()
        .any(|&p| main.ports[p].name.eq_ignore_ascii_case(&loop_var))
    {
        loop_var = format!("i{lv}");
        lv += 1;
    }
    out.dec().println("begin").inc();
    out.println(&format!("for {loop_var} in patterns'range loop"))
        .inc();
    for &p in &main.inputs {
        let name = &main.ports[p].name;
        out.print(&format!("{name} <= patterns({loop_var}).{name};"))
            .println_empty();
    }
    out.println("wait for 10 ns;");
    for &p in &main.outputs {
        let port = &main.ports[p];
        let name = &port.name;
        let z = simple_value(port.bits, 'Z');
        out.print(&format!(
            "assert std_match({name}, patterns({loop_var}).{name}) OR ({name} = {z} AND patterns({loop_var}).{name} = {z})"
        ))
        .eol();
        let conv = if port.bits > 1 {
            "to_string"
        } else {
            "std_logic'image"
        };
        out.inc()
            .print(&format!(
                "report \"wrong value for {name}, {loop_var}=\" & integer'image({loop_var})"
            ))
            .println_empty()
            .print(&format!(
                " & \", expected \" & {conv}(patterns({loop_var}).{name}) & \", found \" & {conv}({name}) severity error;"
            ))
            .dec();
    }
    out.dec().println("end loop;");
    out.println("wait;");
    out.dec().println("end process;");
    out.dec().println("end behav;");
    Ok(out.into_string())
}

/// Helper used by tests and toolchain: evaluate a VHDL template directly.
pub fn eval_template_code(
    element_name: &str,
    attrs: &Attrs,
    root: Option<&Path>,
) -> Result<String, HdlError> {
    let mut vm = Vm::new();
    eval_vhdl_template(element_name, attrs, root, &mut vm).map(|r| r.code)
}
