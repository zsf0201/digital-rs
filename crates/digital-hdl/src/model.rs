//! HDL model (port of `de.neemann.digital.hdl.model2.*`).
//!
//! The model is stored in per-circuit arenas: nets, ports and nodes are
//! addressed by stable indices, expressions reference nets by index. This
//! mirrors the Java object graph while keeping Rust ownership simple.

use crate::HdlError;
use crate::external::external_pins;
use digital_components::generic::{GenericResolver, ResolvedCircuit};
use digital_components::pins::{
    ElemPin, PinDir, SplitterPort, custom_element_pins, element_pins, external_ports,
    is_ignored_element, output_bits, parse_splitter_ports, subcircuit_ports,
};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::bits::mask;
use digital_formats::{CircuitData, DigElement, Library};
use digital_hgs::ObjRef;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub type NetId = usize;
pub type PortId = usize;
pub type NodeId = usize;
pub type CircuitId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
    InOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    And,
    Or,
    Xor,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Var(NetId),
    VarRange { net: NetId, msb: i32, lsb: i32 },
    Constant { value: u64, bits: u32 },
    Not(Box<Expr>),
    Operate { op: Op, operands: Vec<Expr> },
}

impl Expr {
    pub fn constant(value: u64, bits: u32) -> Expr {
        Expr::Constant {
            value: value & mask(bits),
            bits,
        }
    }

    pub fn is_var(&self, net: NetId) -> bool {
        matches!(self, Expr::Var(n) if *n == net)
    }

    /// Replaces every `Var(net)` with `expr` (Java `Expression.replace`).
    pub fn replace(&mut self, net: NetId, expr: &Expr) {
        match self {
            Expr::Var(n) => {
                if *n == net {
                    *self = expr.clone();
                }
            }
            Expr::VarRange { .. } | Expr::Constant { .. } => {}
            Expr::Not(inner) => inner.replace(net, expr),
            Expr::Operate { operands, .. } => {
                for o in operands {
                    o.replace(net, expr);
                }
            }
        }
    }

    pub fn visit_nets(&self, f: &mut impl FnMut(NetId)) {
        match self {
            Expr::Var(n) => f(*n),
            Expr::VarRange { net, .. } => f(*net),
            Expr::Constant { .. } => {}
            Expr::Not(inner) => inner.visit_nets(f),
            Expr::Operate { operands, .. } => {
                for o in operands {
                    o.visit_nets(f);
                }
            }
        }
    }

    pub fn contains_var_range(&self, net: NetId) -> bool {
        match self {
            Expr::VarRange { net: n, .. } => *n == net,
            Expr::Not(inner) => inner.contains_var_range(net),
            Expr::Operate { operands, .. } => operands.iter().any(|o| o.contains_var_range(net)),
            _ => false,
        }
    }

    /// Java `ExprNot.OptimizeNotNot` applied recursively.
    pub fn optimize_not_not(self) -> Expr {
        match self {
            Expr::Not(inner) => {
                let inner = inner.optimize_not_not();
                match inner {
                    Expr::Not(x) => x.optimize_not_not(),
                    other => Expr::Not(Box::new(other)),
                }
            }
            Expr::Operate { op, operands } => Expr::Operate {
                op,
                operands: operands.into_iter().map(|o| o.optimize_not_not()).collect(),
            },
            other => other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HDLNet {
    pub name: Option<String>,
    pub user_named: bool,
    pub output: Option<PortId>,
    pub inputs: Vec<PortId>,
    pub in_outputs: Vec<PortId>,
    pub needs_variable: bool,
    pub is_input: bool,
    pub removed: bool,
}

impl HDLNet {
    pub fn new(name: Option<String>) -> Self {
        HDLNet {
            user_named: name.is_some(),
            name,
            output: None,
            inputs: Vec::new(),
            in_outputs: Vec::new(),
            needs_variable: true,
            is_input: false,
            removed: false,
        }
    }

    pub fn is_in_out_net(&self) -> bool {
        !self.in_outputs.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct HDLPort {
    pub name: String,
    pub direction: Direction,
    pub bits: u32,
    pub description: Option<String>,
    pub is_clock: bool,
    pub net: Option<NetId>,
    pub pin_number: Option<String>,
    pub parent: Option<NodeId>,
}

impl HDLPort {
    pub fn has_description(&self) -> bool {
        self.description
            .as_deref()
            .map(|d| !d.trim().is_empty())
            .unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
pub struct InputAssignment {
    pub name: String,
    pub expr: Expr,
}

#[derive(Clone, Debug)]
pub struct SplitterAssignment {
    pub msb: i32,
    pub lsb: i32,
    pub expr: Expr,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    Assignment {
        expr: Expr,
    },
    BuildIn {
        assignments: Vec<InputAssignment>,
    },
    Custom {
        circuit: CircuitId,
        assignments: Vec<InputAssignment>,
    },
    SplitterManyToOne {
        assignments: Vec<SplitterAssignment>,
    },
    SplitterOneToMany {
        output_split: Vec<SplitterPort>,
    },
}

#[derive(Clone, Debug)]
pub struct HDLNode {
    pub element_name: String,
    pub attrs: Attrs,
    pub kind: NodeKind,
    pub inputs: Vec<PortId>,
    pub outputs: Vec<PortId>,
    pub in_outputs: Vec<PortId>,
    pub hdl_entity_name: Option<String>,
}

impl HDLNode {
    pub fn is_build_in(&self) -> bool {
        matches!(self.kind, NodeKind::BuildIn { .. })
    }

    pub fn is_custom(&self) -> bool {
        matches!(self.kind, NodeKind::Custom { .. })
    }

    pub fn is_assignment(&self) -> bool {
        matches!(self.kind, NodeKind::Assignment { .. })
    }

    pub fn is_splitter_many_to_one(&self) -> bool {
        matches!(self.kind, NodeKind::SplitterManyToOne { .. })
    }

    pub fn is_splitter_one_to_many(&self) -> bool {
        matches!(self.kind, NodeKind::SplitterOneToMany { .. })
    }

    pub fn expr(&self) -> Option<&Expr> {
        match &self.kind {
            NodeKind::Assignment { expr } => Some(expr),
            _ => None,
        }
    }

    pub fn expr_mut(&mut self) -> Option<&mut Expr> {
        match &mut self.kind {
            NodeKind::Assignment { expr } => Some(expr),
            _ => None,
        }
    }

    pub fn constant(&self) -> Option<(u64, u32)> {
        match &self.kind {
            NodeKind::Assignment {
                expr: Expr::Constant { value, bits },
            } => Some((*value, *bits)),
            _ => None,
        }
    }

    pub fn assignments(&self) -> Option<&[InputAssignment]> {
        match &self.kind {
            NodeKind::BuildIn { assignments } | NodeKind::Custom { assignments, .. } => {
                Some(assignments)
            }
            _ => None,
        }
    }

    pub fn assignments_mut(&mut self) -> Option<&mut Vec<InputAssignment>> {
        match &mut self.kind {
            NodeKind::BuildIn { assignments } | NodeKind::Custom { assignments, .. } => {
                Some(assignments)
            }
            _ => None,
        }
    }

    pub fn splitter_assignments(&self) -> Option<&[SplitterAssignment]> {
        match &self.kind {
            NodeKind::SplitterManyToOne { assignments } => Some(assignments),
            _ => None,
        }
    }

    pub fn splitter_assignments_mut(&mut self) -> Option<&mut Vec<SplitterAssignment>> {
        match &mut self.kind {
            NodeKind::SplitterManyToOne { assignments } => Some(assignments),
            _ => None,
        }
    }

    pub fn output_split(&self) -> Option<&[SplitterPort]> {
        match &self.kind {
            NodeKind::SplitterOneToMany { output_split } => Some(output_split),
            _ => None,
        }
    }

    pub fn replace_net_by_expression(&mut self, net: NetId, expr: &Expr) {
        match &mut self.kind {
            NodeKind::Assignment { expr: e } => e.replace(net, expr),
            NodeKind::BuildIn { assignments } | NodeKind::Custom { assignments, .. } => {
                for a in assignments {
                    if a.expr.is_var(net) {
                        a.expr = expr.clone();
                    } else {
                        a.expr.replace(net, expr);
                    }
                }
            }
            NodeKind::SplitterManyToOne { assignments } => {
                for a in assignments {
                    if a.expr.is_var(net) {
                        a.expr = expr.clone();
                    } else {
                        a.expr.replace(net, expr);
                    }
                }
            }
            NodeKind::SplitterOneToMany { .. } => {}
        }
    }

    /// Visits all nets used by expressions of this node.
    pub fn visit_expr_nets(&self, f: &mut impl FnMut(NetId)) {
        match &self.kind {
            NodeKind::Assignment { expr } => expr.visit_nets(f),
            NodeKind::BuildIn { assignments } | NodeKind::Custom { assignments, .. } => {
                for a in assignments {
                    a.expr.visit_nets(f);
                }
            }
            NodeKind::SplitterManyToOne { assignments } => {
                for a in assignments {
                    a.expr.visit_nets(f);
                }
            }
            NodeKind::SplitterOneToMany { .. } => {}
        }
    }

    pub fn rename_assignments(&mut self, ren: &mut RenameSingleCheck) {
        if let Some(assignments) = self.assignments_mut() {
            for a in assignments {
                a.name = ren.check(&a.name);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClockInfo {
    pub port: PortId,
    pub frequency: i32,
}

#[derive(Clone, Debug)]
pub struct HDLCircuit {
    pub element_name: String,
    pub hdl_entity_name: String,
    pub depth: usize,
    pub description: String,
    pub origin: Option<PathBuf>,
    pub skip_hdl: bool,
    pub inputs: Vec<PortId>,
    pub outputs: Vec<PortId>,
    pub nets: Vec<HDLNet>,
    pub ports: Vec<HDLPort>,
    pub nodes: Vec<HDLNode>,
    pub node_order: Vec<NodeId>,
}

impl HDLCircuit {
    pub fn new(element_name: String, depth: usize) -> Self {
        let hdl_entity_name = if element_name.to_ascii_lowercase().ends_with(".dig") {
            element_name[..element_name.len() - 4].to_string()
        } else {
            element_name.clone()
        };
        HDLCircuit {
            element_name,
            hdl_entity_name,
            depth,
            description: String::new(),
            origin: None,
            skip_hdl: false,
            inputs: Vec::new(),
            outputs: Vec::new(),
            nets: Vec::new(),
            ports: Vec::new(),
            nodes: Vec::new(),
            node_order: Vec::new(),
        }
    }

    pub fn iter_nodes(&self) -> impl Iterator<Item = (NodeId, &HDLNode)> {
        self.node_order.iter().map(|&id| (id, &self.nodes[id]))
    }

    pub fn active_nets(&self) -> impl Iterator<Item = (NetId, &HDLNet)> {
        self.nets.iter().enumerate().filter(|(_, n)| !n.removed)
    }

    pub fn get_ports(&self) -> Vec<PortId> {
        self.inputs.iter().chain(&self.outputs).copied().collect()
    }

    pub fn add_net(&mut self, name: Option<String>) -> NetId {
        let id = self.nets.len();
        self.nets.push(HDLNet::new(name));
        id
    }

    pub fn add_port(&mut self, port: HDLPort) -> PortId {
        let id = self.ports.len();
        self.ports.push(port);
        id
    }

    pub fn add_node(&mut self, node: HDLNode) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(node);
        self.node_order.push(id);
        id
    }

    pub fn remove_node(&mut self, id: NodeId) {
        self.node_order.retain(|&n| n != id);
    }

    pub fn remove_net(&mut self, id: NetId) {
        if let Some(n) = self.nets.get_mut(id) {
            n.removed = true;
        }
    }

    pub fn net_add_port(&mut self, net: NetId, port: PortId) -> Result<(), HdlError> {
        let dir = self.ports[port].direction;
        let n = &mut self.nets[net];
        match dir {
            Direction::Out => {
                if let Some(old) = n.output
                    && old != port
                {
                    return Err(HdlError::new(format!(
                        "Multiple outputs connected to net {}",
                        n.name.as_deref().unwrap_or("<unnamed>")
                    )));
                }
                n.output = Some(port);
            }
            Direction::In => {
                if !n.inputs.contains(&port) {
                    n.inputs.push(port);
                }
            }
            Direction::InOut => {
                if !n.in_outputs.contains(&port) {
                    n.in_outputs.push(port);
                }
            }
        }
        Ok(())
    }

    pub fn net_remove_port(&mut self, net: NetId, port: PortId) {
        let n = &mut self.nets[net];
        if n.output == Some(port) {
            n.output = None;
        }
        n.inputs.retain(|&p| p != port);
        n.in_outputs.retain(|&p| p != port);
    }

    pub fn set_port_net(&mut self, port: PortId, new_net: Option<NetId>) {
        let old = self.ports[port].net;
        if let Some(old) = old {
            self.net_remove_port(old, port);
        }
        self.ports[port].net = new_net;
        if let Some(new_net) = new_net {
            let _ = self.net_add_port(new_net, port);
        }
    }

    pub fn create_not(&mut self, in_net: NetId) -> Result<NetId, HdlError> {
        let out_net = self.add_net(None);
        let not_out = self.add_port(HDLPort {
            name: "out".to_string(),
            direction: Direction::Out,
            bits: 0,
            description: None,
            is_clock: false,
            net: Some(out_net),
            pin_number: None,
            parent: None,
        });
        let in_port = self.add_port(HDLPort {
            name: "in".to_string(),
            direction: Direction::In,
            bits: 0,
            description: None,
            is_clock: false,
            net: Some(in_net),
            pin_number: None,
            parent: None,
        });
        self.net_add_port(out_net, not_out)?;
        self.net_add_port(in_net, in_port)?;
        let node = HDLNode {
            element_name: "Not".to_string(),
            attrs: Attrs::new(),
            kind: NodeKind::Assignment {
                expr: Expr::Not(Box::new(Expr::Var(in_net))),
            },
            inputs: vec![in_port],
            outputs: vec![not_out],
            in_outputs: Vec::new(),
            hdl_entity_name: None,
        };
        let node_id = self.add_node(node);
        self.ports[not_out].parent = Some(node_id);
        self.ports[in_port].parent = Some(node_id);
        Ok(out_net)
    }

    pub fn fix_bits(&mut self) -> Result<(), HdlError> {
        let mut fixed = vec![false; self.nets.len()];
        let mut remaining = self
            .nets
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.removed)
            .count();
        while remaining > 0 {
            let mut progress = false;
            for ni in 0..self.nets.len() {
                if self.nets[ni].removed || fixed[ni] {
                    continue;
                }
                let bits = if let Some(out) = self.nets[ni].output {
                    let b = self.ports[out].bits;
                    if b == 0 {
                        continue;
                    }
                    b
                } else if self.nets[ni].in_outputs.is_empty() {
                    return Err(HdlError::new("no output connected to net"));
                } else {
                    let mut b = 0;
                    for &p in &self.nets[ni].in_outputs {
                        if self.ports[p].bits > 0 {
                            b = self.ports[p].bits;
                            break;
                        }
                    }
                    if b == 0 {
                        continue;
                    }
                    b
                };
                fixed[ni] = true;
                remaining -= 1;
                progress = true;
                let inputs = self.nets[ni].inputs.clone();
                let mut propagate: Vec<(PortId, u32)> = Vec::new();
                for p in inputs {
                    self.ports[p].bits = bits;
                    if let Some(parent) = self.ports[p].parent {
                        let is_not = matches!(
                            &self.nodes[parent].kind,
                            NodeKind::Assignment { expr: Expr::Not(inner) }
                                if matches!(inner.as_ref(), Expr::Var(n) if *n == ni)
                        );
                        if is_not && let Some(&outp) = self.nodes[parent].outputs.first() {
                            propagate.push((outp, bits));
                        }
                    }
                }
                for (p, b) in propagate {
                    self.ports[p].bits = b;
                }
            }
            if !progress {
                for ni in 0..self.nets.len() {
                    if self.nets[ni].removed || fixed[ni] {
                        continue;
                    }
                    if let Some(out) = self.nets[ni].output {
                        return Err(HdlError::new(format!(
                            "no bit number set for output {}",
                            self.ports[out].name
                        )));
                    }
                    return Err(HdlError::new("no bit number set for inOutputs"));
                }
            }
        }
        Ok(())
    }

    pub fn check_pin_control_usage(&self) -> Result<(), HdlError> {
        for n in self.nets.iter().filter(|n| !n.removed) {
            if n.output.is_none() && !n.in_outputs.is_empty() {
                if n.inputs.len() > 1 {
                    return Err(HdlError::new(
                        "multiple components connected to PinControl output",
                    ));
                }
                if n.inputs.len() == 1 && self.ports[n.inputs[0]].parent.is_some() {
                    return Err(HdlError::new(
                        "only a single output is allowed on a PinControl component",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn net_bits(&self, net: NetId) -> Result<u32, HdlError> {
        let n = &self.nets[net];
        if let Some(out) = n.output {
            return Ok(self.ports[out].bits);
        }
        for &p in &n.in_outputs {
            if self.ports[p].bits > 0 {
                return Ok(self.ports[p].bits);
            }
        }
        Err(HdlError::new("no bit number set for inOutputs"))
    }

    pub fn net_is_clock(&self, net: NetId) -> bool {
        let n = &self.nets[net];
        n.output.map(|p| self.ports[p].is_clock).unwrap_or(false)
    }

    pub fn net_is_constant(&self, net: NetId) -> Option<(u64, u32)> {
        let out = self.nets[net].output?;
        let parent = self.ports[out].parent?;
        self.nodes[parent].constant()
    }

    pub fn replace_net_by_expression(&mut self, net: NetId, expr: &Expr) {
        for &id in &self.node_order {
            self.nodes[id].replace_net_by_expression(net, expr);
        }
    }

    pub fn get_bits(&self, name: &str) -> u32 {
        for &o in &self.outputs {
            if self.ports[o].name == name {
                return self.ports[o].bits;
            }
        }
        0
    }

    pub fn integrate_clock_node(
        &mut self,
        clock: PortId,
        mut clock_node: HDLNode,
    ) -> Result<(), HdlError> {
        let out_net = self.ports[clock]
            .net
            .ok_or_else(|| HdlError::new("Clock is not used!"))?;
        let in_net = self.add_net(None);
        self.nets[out_net].output = None;
        self.nets[out_net].name = None;
        self.set_port_net(clock, Some(in_net));

        let cout = self.add_port(HDLPort {
            name: "cout".to_string(),
            direction: Direction::Out,
            bits: 1,
            description: None,
            is_clock: false,
            net: Some(out_net),
            pin_number: None,
            parent: None,
        });
        let cin = self.add_port(HDLPort {
            name: "cin".to_string(),
            direction: Direction::In,
            bits: 1,
            description: None,
            is_clock: false,
            net: Some(in_net),
            pin_number: None,
            parent: None,
        });
        self.net_add_port(out_net, cout)?;
        self.net_add_port(in_net, cin)?;
        clock_node.inputs.push(cin);
        clock_node.outputs.push(cout);
        if let NodeKind::BuildIn { assignments } = &mut clock_node.kind {
            assignments.push(InputAssignment {
                name: "cin".to_string(),
                expr: Expr::Var(in_net),
            });
        }
        let node_id = self.add_node(clock_node);
        self.ports[cout].parent = Some(node_id);
        self.ports[cin].parent = Some(node_id);
        Ok(())
    }

    pub fn name_unnamed_signals(&mut self) {
        let mut map: HashSet<String> = HashSet::new();
        for &p in self.inputs.iter().chain(&self.outputs) {
            map.insert(self.ports[p].name.to_lowercase());
        }
        for n in self.nets.iter().filter(|n| !n.removed) {
            if let Some(name) = &n.name {
                map.insert(name.to_lowercase());
            }
        }
        let mut num = 0usize;
        for n in self.nets.iter_mut().filter(|n| !n.removed) {
            if n.name.is_none() {
                let mut name;
                loop {
                    name = format!("s{num}");
                    num += 1;
                    if !map.contains(&name.to_lowercase()) {
                        break;
                    }
                }
                map.insert(name.to_lowercase());
                n.name = Some(name);
            }
        }
    }

    pub fn rename(&mut self, ren: &mut RenameSingleCheck) -> Result<(), HdlError> {
        for &p in &self.outputs {
            self.ports[p].name = ren.check(&self.ports[p].name);
        }
        for &p in &self.inputs {
            self.ports[p].name = ren.check(&self.ports[p].name);
        }
        for n in self.nets.iter_mut().filter(|n| !n.removed) {
            if let Some(name) = &n.name {
                n.name = Some(ren.check(name));
            }
        }
        for &id in &self.node_order {
            let port_ids: Vec<PortId> = self.nodes[id]
                .outputs
                .iter()
                .chain(&self.nodes[id].inputs)
                .chain(&self.nodes[id].in_outputs)
                .copied()
                .collect();
            for p in port_ids {
                self.ports[p].name = ren.check(&self.ports[p].name);
            }
            let mut node = self.nodes[id].clone();
            node.rename_assignments(ren);
            self.nodes[id] = node;
        }
        self.hdl_entity_name = ren.check(&self.hdl_entity_name);

        let mut seen = HashSet::new();
        for &p in self.inputs.iter().chain(&self.outputs) {
            let name = &self.ports[p].name;
            if !seen.insert(name.clone()) {
                return Err(HdlError::new(format!("Names are not unique: {name}")));
            }
        }
        let mut seen = HashSet::new();
        for n in self.nets.iter().filter(|n| !n.removed) {
            if let Some(name) = &n.name
                && !seen.insert(name.clone())
            {
                return Err(HdlError::new(format!("Names are not unique: {name}")));
            }
        }
        Ok(())
    }

    pub fn apply_default_optimizations(&mut self) -> Result<(), HdlError> {
        replace_one_to_many(self)?;
        merge_assignments(self)?;
        optimize_expressions(self);
        inline_many_to_one(self)?;
        remove_constant_signals(self)?;
        merge_constants(self)?;
        name_constant_signals(self);
        node_sorter_expression_based(self);
        self.name_unnamed_signals();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Renaming
// ---------------------------------------------------------------------------

pub trait Renaming {
    fn check_name(&self, name: &str) -> String;
}

pub struct RenameSingleCheck<'a> {
    parent: &'a dyn Renaming,
    map: HashMap<String, String>,
}

impl<'a> RenameSingleCheck<'a> {
    pub fn new(parent: &'a dyn Renaming) -> Self {
        RenameSingleCheck {
            parent,
            map: HashMap::new(),
        }
    }

    pub fn check(&mut self, name: &str) -> String {
        if let Some(n) = self.map.get(name) {
            return n.clone();
        }
        let n = self.parent.check_name(name);
        self.map.insert(name.to_string(), n.clone());
        n
    }
}

// ---------------------------------------------------------------------------
// Optimizations
// ---------------------------------------------------------------------------

fn replace_one_to_many(circuit: &mut HDLCircuit) -> Result<(), HdlError> {
    let mut new_nodes: Vec<HDLNode> = Vec::new();
    let ids: Vec<NodeId> = circuit.node_order.clone();
    for id in ids {
        if !circuit.nodes[id].is_splitter_one_to_many() {
            continue;
        }
        circuit.remove_node(id);
        let in_port = circuit.nodes[id].inputs[0];
        let in_net = circuit.ports[in_port].net;
        let in_bits = circuit.ports[in_port].bits;
        if let Some(net) = in_net {
            circuit.net_remove_port(net, in_port);
            circuit.ports[in_port].net = None;
        }
        let output_split = circuit.nodes[id].output_split().unwrap().to_vec();
        let outputs = circuit.nodes[id].outputs.clone();
        for (i, sp) in output_split.iter().enumerate() {
            let out_port = outputs[i];
            if circuit.ports[out_port].net.is_some() {
                let in_net = in_net.ok_or_else(|| HdlError::new("splitter input not connected"))?;
                let expr = Expr::VarRange {
                    net: in_net,
                    msb: (sp.pos + sp.bits - 1) as i32,
                    lsb: sp.pos as i32,
                };
                let new_in = circuit.add_port(HDLPort {
                    name: "in".to_string(),
                    direction: Direction::In,
                    bits: in_bits,
                    description: None,
                    is_clock: false,
                    net: Some(in_net),
                    pin_number: None,
                    parent: None,
                });
                circuit.net_add_port(in_net, new_in)?;
                new_nodes.push(HDLNode {
                    element_name: "splitter".to_string(),
                    attrs: Attrs::new(),
                    kind: NodeKind::Assignment { expr },
                    inputs: vec![new_in],
                    outputs: vec![out_port],
                    in_outputs: Vec::new(),
                    hdl_entity_name: None,
                });
            }
        }
    }
    for node in new_nodes {
        let id = circuit.add_node(node);
        let outputs = circuit.nodes[id].outputs.clone();
        let inputs = circuit.nodes[id].inputs.clone();
        for p in outputs.into_iter().chain(inputs) {
            circuit.ports[p].parent = Some(id);
        }
    }
    Ok(())
}

fn merge_assignments(circuit: &mut HDLCircuit) -> Result<(), HdlError> {
    loop {
        let mut changed = false;
        let order = circuit.node_order.clone();
        'outer: for &host_id in &order {
            if !circuit.nodes[host_id].is_assignment() {
                continue;
            }
            let host_inputs = circuit.nodes[host_id].inputs.clone();
            for p in host_inputs {
                let Some(net) = circuit.ports[p].net else {
                    continue;
                };
                let creator = circuit.node_order.iter().copied().find(|&nid| {
                    circuit.nodes[nid]
                        .outputs
                        .iter()
                        .any(|&op| circuit.ports[op].net == Some(net))
                });
                let Some(creator) = creator else { continue };
                if !circuit.nodes[creator].is_assignment() {
                    continue;
                }
                if circuit.nodes[creator].outputs.len() != 1 {
                    continue;
                }
                let inc_out = circuit.nodes[creator].outputs[0];
                let Some(inc_net) = circuit.ports[inc_out].net else {
                    continue;
                };
                if circuit.nets[inc_net].inputs.len() != 1 {
                    continue;
                }
                let host_expr = circuit.nodes[host_id].expr().unwrap().clone();
                if host_expr.contains_var_range(inc_net) {
                    continue;
                }
                let inc_expr = circuit.nodes[creator].expr().unwrap().clone();
                let mut expr = host_expr;
                expr.replace(inc_net, &inc_expr);

                let host_out = circuit.nodes[host_id].outputs[0];
                let host_in = circuit.nodes[host_id].inputs.clone();
                let inc_inputs = circuit.nodes[creator].inputs.clone();

                let mut new_inputs: Vec<PortId> = Vec::new();
                for &ip in &host_in {
                    if circuit.ports[ip].net == Some(inc_net) {
                        continue;
                    }
                    if !new_inputs
                        .iter()
                        .any(|&q| circuit.ports[q].net == circuit.ports[ip].net)
                    {
                        new_inputs.push(ip);
                    }
                }
                for &ip in &inc_inputs {
                    let same = new_inputs
                        .iter()
                        .any(|&q| circuit.ports[q].net == circuit.ports[ip].net);
                    if !same {
                        new_inputs.push(ip);
                    } else if let Some(n) = circuit.ports[ip].net {
                        circuit.net_remove_port(n, ip);
                    }
                }

                circuit.remove_net(inc_net);
                circuit.nodes[host_id] = HDLNode {
                    element_name: "merged expression".to_string(),
                    attrs: Attrs::new(),
                    kind: NodeKind::Assignment { expr },
                    inputs: new_inputs.clone(),
                    outputs: vec![host_out],
                    in_outputs: Vec::new(),
                    hdl_entity_name: None,
                };
                circuit.ports[host_out].parent = Some(host_id);
                for p in new_inputs {
                    circuit.ports[p].parent = Some(host_id);
                }
                circuit.remove_node(creator);
                changed = true;
                break 'outer;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(())
}

fn optimize_expressions(circuit: &mut HDLCircuit) {
    let ids = circuit.node_order.clone();
    for id in ids {
        if let Some(expr) = circuit.nodes[id].expr_mut() {
            let e = std::mem::replace(expr, Expr::Constant { value: 0, bits: 1 });
            *expr = e.optimize_not_not();
        }
    }
}

fn inline_many_to_one(circuit: &mut HDLCircuit) -> Result<(), HdlError> {
    let ids = circuit.node_order.clone();
    for id in ids {
        if !circuit.nodes[id].is_assignment() {
            continue;
        }
        let Some(out_port) = circuit.nodes[id].outputs.first().copied() else {
            continue;
        };
        let Some(net) = circuit.ports[out_port].net else {
            continue;
        };
        if circuit.nets[net].inputs.len() != 1 {
            continue;
        }
        let recv_port = circuit.nets[net].inputs[0];
        let Some(recv_node) = circuit.ports[recv_port].parent else {
            continue;
        };
        if !circuit.nodes[recv_node].is_splitter_many_to_one() {
            continue;
        }
        let expr = circuit.nodes[id].expr().unwrap().clone();
        circuit.nodes[recv_node].replace_net_by_expression(net, &expr);
        circuit.remove_node(id);
        circuit.remove_net(net);
    }
    Ok(())
}

fn remove_constant_signals(circuit: &mut HDLCircuit) -> Result<(), HdlError> {
    let net_ids: Vec<NetId> = circuit.active_nets().map(|(i, _)| i).collect();
    for net in net_ids {
        let Some((value, bits)) = circuit.net_is_constant(net) else {
            continue;
        };
        let supported = circuit.nets[net].inputs.iter().all(|&p| {
            circuit.ports[p]
                .parent
                .map(|nid| {
                    let n = &circuit.nodes[nid];
                    n.is_build_in() || n.is_custom() || n.is_splitter_many_to_one()
                })
                .unwrap_or(false)
        });
        if !supported {
            continue;
        }
        if let Some(out) = circuit.nets[net].output
            && let Some(parent) = circuit.ports[out].parent
        {
            circuit.remove_node(parent);
        }
        circuit.remove_net(net);
        let expr = Expr::constant(value, bits);
        circuit.replace_net_by_expression(net, &expr);
    }
    Ok(())
}

fn merge_constants(circuit: &mut HDLCircuit) -> Result<(), HdlError> {
    let order = circuit.node_order.clone();
    let mut i = 0;
    while i < order.len() {
        let n1 = order[i];
        let Some(c1) = circuit.nodes[n1].constant() else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < order.len() {
            let n2 = order[j];
            let Some(c2) = circuit.nodes[n2].constant() else {
                j += 1;
                continue;
            };
            if c1 == c2 {
                let used_net = circuit.nodes[n1].outputs[0];
                let used_net = circuit.ports[used_net].net;
                let obsolete_net = circuit.nodes[n2].outputs[0];
                let obsolete_net = circuit.ports[obsolete_net].net;
                if let (Some(used_net), Some(obsolete_net)) = (used_net, obsolete_net) {
                    let ins = circuit.nets[obsolete_net].inputs.clone();
                    for p in ins {
                        circuit.set_port_net(p, Some(used_net));
                    }
                    let expr = Expr::Var(used_net);
                    circuit.replace_net_by_expression(obsolete_net, &expr);
                    circuit.remove_net(obsolete_net);
                    circuit.remove_node(n2);
                }
                j += 1;
            } else {
                j += 1;
            }
        }
        i += 1;
    }
    Ok(())
}

fn name_constant_signals(circuit: &mut HDLCircuit) {
    let ids = circuit.node_order.clone();
    for id in ids {
        if let Some((value, bits)) = circuit.nodes[id].constant()
            && let Some(out) = circuit.nodes[id].outputs.first().copied()
            && let Some(net) = circuit.ports[out].net
            && circuit.nets[net].name.is_none()
        {
            circuit.nets[net].name = Some(format!("const{bits}b{value}"));
        }
    }
}

fn node_sorter_expression_based(circuit: &mut HDLCircuit) {
    let mut nodes_avail: Vec<NodeId> = circuit.node_order.clone();
    let mut nets: HashSet<NetId> = HashSet::new();
    for &p in &circuit.inputs {
        if let Some(n) = circuit.ports[p].net {
            nets.insert(n);
        }
    }
    let mut sorted: Vec<NodeId> = Vec::new();

    let mut no_input: Vec<NodeId> = Vec::new();
    for &nid in &nodes_avail {
        if circuit.nodes[nid].inputs.is_empty() {
            no_input.push(nid);
        }
    }
    for &nid in &no_input {
        sorted.push(nid);
        for &op in &circuit.nodes[nid].outputs {
            if let Some(n) = circuit.ports[op].net {
                nets.insert(n);
            }
        }
    }
    nodes_avail.retain(|n| !no_input.contains(n));

    while !nodes_avail.is_empty() {
        let mut layer: Vec<NodeId> = Vec::new();
        for &nid in &nodes_avail {
            if depends_only_on(circuit, nid, &nets) {
                layer.push(nid);
            }
        }
        if layer.is_empty() {
            for &nid in &nodes_avail {
                if depends_at_least_on_one(circuit, nid, &nets) {
                    layer.push(nid);
                }
            }
        }
        if layer.is_empty() {
            break;
        }
        for &nid in &layer {
            sorted.push(nid);
            for &op in &circuit.nodes[nid].outputs {
                if let Some(n) = circuit.ports[op].net {
                    nets.insert(n);
                }
            }
        }
        nodes_avail.retain(|n| !layer.contains(n));
    }
    if !nodes_avail.is_empty() {
        sorted.extend(nodes_avail);
    }
    circuit.node_order = sorted;
}

fn depends_only_on(circuit: &HDLCircuit, nid: NodeId, nets: &HashSet<NetId>) -> bool {
    let node = &circuit.nodes[nid];
    if node.is_splitter_one_to_many() {
        return node.inputs.iter().all(|&p| {
            circuit.ports[p]
                .net
                .map(|n| circuit.net_is_clock(n) || nets.contains(&n))
                .unwrap_or(true)
        });
    }
    let mut ok = true;
    node.visit_expr_nets(&mut |n| {
        if !circuit.net_is_clock(n) && !nets.contains(&n) {
            ok = false;
        }
    });
    ok
}

fn depends_at_least_on_one(circuit: &HDLCircuit, nid: NodeId, nets: &HashSet<NetId>) -> bool {
    let node = &circuit.nodes[nid];
    if node.is_splitter_one_to_many() {
        return node.inputs.iter().any(|&p| {
            circuit.ports[p]
                .net
                .map(|n| !circuit.net_is_clock(n) && nets.contains(&n))
                .unwrap_or(false)
        });
    }
    let mut ok = false;
    node.visit_expr_nets(&mut |n| {
        if !circuit.net_is_clock(n) && nets.contains(&n) {
            ok = true;
        }
    });
    ok
}

// ---------------------------------------------------------------------------
// Clock integration
// ---------------------------------------------------------------------------

pub trait ClockIntegrator {
    fn integrate_clocks(
        &mut self,
        circuit: &mut HDLCircuit,
        clocks: &[ClockInfo],
    ) -> Result<(), HdlError>;
}

pub struct ClockIntegratorGeneric {
    pub period_ns: f64,
    pub clock_generator: Option<String>,
}

impl ClockIntegratorGeneric {
    pub fn new(period_ns: f64) -> Self {
        ClockIntegratorGeneric {
            period_ns,
            clock_generator: None,
        }
    }

    pub fn set_clock_generator(mut self, name: Option<String>) -> Self {
        self.clock_generator = name;
        self
    }
}

impl ClockIntegrator for ClockIntegratorGeneric {
    fn integrate_clocks(
        &mut self,
        circuit: &mut HDLCircuit,
        clocks: &[ClockInfo],
    ) -> Result<(), HdlError> {
        for ci in clocks {
            let freq = ci.frequency as f64;
            if freq <= 0.0 || self.period_ns <= 0.0 {
                continue;
            }
            let counter = (1_000_000_000.0 / (self.period_ns * 2.0 * freq)) as i32;
            if counter >= 2 {
                let mut attrs = Attrs::new();
                attrs.insert("maxCounter", AttrValue::text(counter.to_string()));
                if let Some(cg) = &self.clock_generator {
                    attrs.insert("clockGenerator", AttrValue::text(cg.clone()));
                }
                let node = HDLNode {
                    element_name: "simpleClockDivider".to_string(),
                    attrs,
                    kind: NodeKind::BuildIn {
                        assignments: Vec::new(),
                    },
                    inputs: Vec::new(),
                    outputs: Vec::new(),
                    in_outputs: Vec::new(),
                    hdl_entity_name: None,
                };
                circuit.integrate_clock_node(ci.port, node)?;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

pub struct HDLModel {
    pub circuits: Vec<HDLCircuit>,
    pub main: CircuitId,
    pub root: Option<PathBuf>,
    pub renaming: Option<Box<dyn Renaming>>,
}

impl HDLModel {
    pub fn create(
        circuit: &CircuitData,
        library: &Library,
        clock_integrator: Option<&mut dyn ClockIntegrator>,
    ) -> Result<HDLModel, HdlError> {
        let root = library.root().map(|p| p.to_path_buf()).or_else(|| {
            circuit
                .origin
                .as_ref()
                .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        });
        let mut builder = ModelBuilder {
            library,
            generic: GenericResolver::new(library),
            circuits: Vec::new(),
            circuit_map: HashMap::new(),
            generic_counter: HashMap::new(),
            generic_cache: HashMap::new(),
            root: root.clone(),
        };
        let resolved_top = if circuit.attributes.bool_or("isGeneric", false) {
            Some(
                builder
                    .generic
                    .resolve_top(circuit, None)
                    .map_err(|e| HdlError::new(e.message))?,
            )
        } else {
            None
        };
        let (top_circuit, top_args): (&CircuitData, &[Option<ObjRef>]) = match &resolved_top {
            Some(r) => (&r.circuit, &r.elem_args),
            None => (circuit, &[]),
        };
        let main = builder.build_circuit(
            top_circuit,
            "main".to_string(),
            0,
            clock_integrator,
            top_args,
        )?;
        let mut model = HDLModel {
            circuits: builder.circuits,
            main,
            root,
            renaming: None,
        };
        for c in &mut model.circuits {
            c.apply_default_optimizations()?;
        }
        Ok(model)
    }

    pub fn get_main(&self) -> &HDLCircuit {
        &self.circuits[self.main]
    }

    pub fn get_main_mut(&mut self) -> &mut HDLCircuit {
        &mut self.circuits[self.main]
    }

    pub fn rename_labels(&mut self, ren: Box<dyn Renaming>) -> Result<(), HdlError> {
        let mut single = RenameSingleCheck::new(ren.as_ref());
        for c in &mut self.circuits {
            c.rename(&mut single)?;
        }
        self.renaming = Some(ren);
        Ok(())
    }

    pub fn check_name(&self, name: &str) -> String {
        match &self.renaming {
            Some(r) => r.check_name(name),
            None => name.to_string(),
        }
    }

    pub fn root_path(&self) -> Option<&std::path::Path> {
        self.root.as_deref()
    }
}

struct ModelBuilder<'a> {
    library: &'a Library,
    generic: GenericResolver<'a>,
    circuits: Vec<HDLCircuit>,
    circuit_map: HashMap<String, CircuitId>,
    generic_counter: HashMap<String, usize>,
    generic_cache: HashMap<(String, GenericKey), CircuitId>,
    #[allow(dead_code)]
    root: Option<PathBuf>,
}

/// Cache key for resolved generic circuits (Java `GenericsCache` keyed by
/// element name and `ResolveGenerics.Args`). Args inherited from a parent
/// resolution carry per-element host objects, so they never compare equal
/// across elements; args evaluated from an element's own `generic` code are
/// identified by that code.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum GenericKey {
    Parent(ObjRef),
    Code(String),
}

struct ChildInfo {
    data: CircuitData,
    #[allow(dead_code)]
    ports: digital_components::pins::Ports,
    generic: bool,
    elem_args: Vec<Option<ObjRef>>,
}

impl<'a> ModelBuilder<'a> {
    fn build_circuit(
        &mut self,
        circuit: &CircuitData,
        element_name: String,
        depth: usize,
        clock_integrator: Option<&mut dyn ClockIntegrator>,
        elem_args: &[Option<ObjRef>],
    ) -> Result<CircuitId, HdlError> {
        if let Some(&id) = self.circuit_map.get(&element_name) {
            return Ok(id);
        }
        let id = self.circuits.len();
        let mut hc = HDLCircuit::new(element_name.clone(), depth);
        hc.description = eval_multilingual_content(&circuit.attributes.string("Description"));
        hc.origin = circuit.origin.clone();
        hc.skip_hdl = circuit.attributes.bool_or("skipHDL", false);
        self.circuits.push(hc);
        self.circuit_map.insert(element_name, id);

        // 1. collect pins and child info for every element
        let mut elem_pins: Vec<Vec<ElemPin>> = Vec::with_capacity(circuit.elements.len());
        let mut child_infos: Vec<Option<ChildInfo>> = Vec::with_capacity(circuit.elements.len());
        for (ei, el) in circuit.elements.iter().enumerate() {
            let name = el.element_name.as_str();
            if is_ignored_element(name) || matches!(name, "Break" | "Probe" | "VGA" | "PowerSupply")
            {
                elem_pins.push(Vec::new());
                child_infos.push(None);
                continue;
            }
            if name.ends_with(".dig") {
                let raw = self
                    .library
                    .load(name)
                    .map_err(|e| HdlError::new(format!("error loading {name}: {e}")))?;
                let is_generic = raw.attributes.bool_or("isGeneric", false);
                let (data, child_args): (CircuitData, Vec<Option<ObjRef>>) = if is_generic {
                    let code = el.attributes.string("generic");
                    let parent_args = elem_args.get(ei).copied().flatten();
                    let resolved: ResolvedCircuit = self
                        .generic
                        .resolve_child(&raw, parent_args, &code)
                        .map_err(|e| HdlError::new(e.message))?;
                    (resolved.circuit, resolved.elem_args)
                } else {
                    (raw, Vec::new())
                };
                let ports = subcircuit_ports(&data).map_err(|e| HdlError::new(e.message))?;
                let pins =
                    custom_element_pins(el, &data, &ports).map_err(|e| HdlError::new(e.message))?;
                elem_pins.push(pins);
                child_infos.push(Some(ChildInfo {
                    data,
                    ports,
                    generic: is_generic,
                    elem_args: child_args,
                }));
                continue;
            }
            if matches!(name, "External" | "ExternalFile") {
                let pins = external_pins(el).map_err(|e| HdlError::new(e.message))?;
                elem_pins.push(pins);
                child_infos.push(None);
                continue;
            }
            let pins = element_pins(el).map_err(|e| HdlError::new(e.message))?;
            elem_pins.push(pins);
            child_infos.push(None);
        }

        // 2. build netlist (union-find over coordinates)
        let mut uf = UnionFind::new();
        let mut coord: HashMap<(i64, i64), usize> = HashMap::new();
        let pt = |c: (i64, i64), uf: &mut UnionFind, coord: &mut HashMap<(i64, i64), usize>| {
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
            uf.union(a, b);
        }
        let mut pin_count: HashMap<(i64, i64), usize> = HashMap::new();
        for pins in &elem_pins {
            for p in pins {
                *pin_count.entry(p.pos).or_insert(0) += 1;
            }
        }
        for pins in &elem_pins {
            for p in pins {
                let _ = pt(p.pos, &mut uf, &mut coord);
            }
        }
        // pins at the same coordinate are directly connected
        let mut first_at: HashMap<(i64, i64), usize> = HashMap::new();
        for pins in &elem_pins {
            for p in pins {
                let id = pt(p.pos, &mut uf, &mut coord);
                if let Some(&first) = first_at.get(&p.pos) {
                    uf.union(id, first);
                } else {
                    first_at.insert(p.pos, id);
                }
            }
        }
        // tunnels
        let mut labels: HashMap<(i64, i64), Vec<String>> = HashMap::new();
        let mut tunnel_groups: HashMap<String, usize> = HashMap::new();
        for el in &circuit.elements {
            if el.element_name != "Tunnel" {
                continue;
            }
            let label = el.attributes.string("NetName").trim().to_string();
            if label.is_empty() {
                continue;
            }
            let connected = circuit
                .wires
                .iter()
                .any(|w| w.p1 == el.pos || w.p2 == el.pos)
                || pin_count.get(&el.pos).copied().unwrap_or(0) >= 2;
            if !connected {
                return Err(HdlError::new(format!("A tunnel {label} is not connected!")));
            }
            let pid = pt(el.pos, &mut uf, &mut coord);
            labels.entry(el.pos).or_default().push(label.clone());
            if let Some(&first) = tunnel_groups.get(&label) {
                uf.union(pid, first);
            } else {
                tunnel_groups.insert(label, pid);
            }
        }
        // collect roots and labels
        let mut root_labels: HashMap<usize, HashSet<String>> = HashMap::new();
        for (pos, labs) in &labels {
            if let Some(&pid) = coord.get(pos) {
                let root = uf.find(pid);
                let e = root_labels.entry(root).or_default();
                for l in labs {
                    e.insert(l.clone());
                }
            }
        }
        // assign net ids in order of first pin occurrence
        let mut root_net: HashMap<usize, NetId> = HashMap::new();
        let mut pin_net: Vec<Vec<Option<NetId>>> =
            elem_pins.iter().map(|ps| vec![None; ps.len()]).collect();
        let mut wire_coords: HashSet<(i64, i64)> = HashSet::new();
        for w in &circuit.wires {
            wire_coords.insert(w.p1);
            wire_coords.insert(w.p2);
        }
        for (ei, pins) in elem_pins.iter().enumerate() {
            for (pi, p) in pins.iter().enumerate() {
                // A pin with no wire and no other pin at the same coordinate
                // is unconnected; Java leaves its HDL net as null so unused
                // outputs are omitted from the generated HDL.
                let connected = wire_coords.contains(&p.pos)
                    || pin_count.get(&p.pos).copied().unwrap_or(0) >= 2;
                if !connected {
                    continue;
                }
                let pid = *coord.get(&p.pos).unwrap();
                let root = uf.find(pid);
                let net_id = if let Some(&n) = root_net.get(&root) {
                    n
                } else {
                    let name = root_labels.get(&root).and_then(|s| {
                        if s.len() == 1 {
                            s.iter().next().cloned()
                        } else {
                            None
                        }
                    });
                    let n = self.circuits[id].add_net(name);
                    root_net.insert(root, n);
                    n
                };
                pin_net[ei][pi] = Some(net_id);
            }
        }

        // 3. create ports and nodes
        let mut clocks: Vec<ClockInfo> = Vec::new();
        for (ei, el) in circuit.elements.iter().enumerate() {
            let name = el.element_name.as_str();
            let pins = &elem_pins[ei];
            if matches!(name, "In" | "Clock") {
                let port = HDLPort {
                    name: el.attributes.label(),
                    direction: Direction::Out,
                    bits: el.attributes.bits(),
                    description: nonempty(eval_multilingual_content(
                        &el.attributes.string("Description"),
                    )),
                    is_clock: name == "Clock",
                    net: pins.first().and_then(|_| pin_net[ei][0]),
                    pin_number: nonempty(el.attributes.string("pinNumber")),
                    parent: None,
                };
                let pid = self.circuits[id].add_port(port);
                if let Some(net) = self.circuits[id].ports[pid].net {
                    self.circuits[id].net_add_port(net, pid)?;
                }
                if name == "Clock" {
                    clocks.push(ClockInfo {
                        port: pid,
                        frequency: el.attributes.int_or("Frequency", 1) as i32,
                    });
                }
                self.circuits[id].inputs.push(pid);
            } else if name == "Out" {
                let port = HDLPort {
                    name: el.attributes.label(),
                    direction: Direction::In,
                    bits: el.attributes.bits(),
                    description: nonempty(eval_multilingual_content(
                        &el.attributes.string("Description"),
                    )),
                    is_clock: false,
                    net: pins.first().and_then(|_| pin_net[ei][0]),
                    pin_number: nonempty(el.attributes.string("pinNumber")),
                    parent: None,
                };
                let pid = self.circuits[id].add_port(port);
                if let Some(net) = self.circuits[id].ports[pid].net {
                    self.circuits[id].net_add_port(net, pid)?;
                }
                self.circuits[id].outputs.push(pid);
            } else if name == "Splitter" {
                let node = self.create_node(el, pins, &pin_net[ei], None, id)?;
                self.handle_splitter(id, node)?;
            } else if is_real_element(name) {
                let child = child_infos[ei].take();
                let child_id = if let Some(ci) = &child {
                    if ci.generic {
                        let key = match elem_args.get(ei).copied().flatten() {
                            Some(o) => GenericKey::Parent(o),
                            None => {
                                GenericKey::Code(el.attributes.string("generic").trim().to_string())
                            }
                        };
                        let cache_key = (name.to_string(), key);
                        if let Some(&cid) = self.generic_cache.get(&cache_key) {
                            Some(cid)
                        } else {
                            let base = clean_name(&name[..name.len() - 4]);
                            let n = self.generic_counter.entry(base.clone()).or_insert(0);
                            let child_name = format!("{base}_gen{n}.dig");
                            *n += 1;
                            let cid = self.build_circuit(
                                &ci.data,
                                child_name,
                                depth + 1,
                                None,
                                &ci.elem_args,
                            )?;
                            self.generic_cache.insert(cache_key, cid);
                            Some(cid)
                        }
                    } else {
                        let child_name = clean_name(name);
                        Some(self.build_circuit(
                            &ci.data,
                            child_name,
                            depth + 1,
                            None,
                            &ci.elem_args,
                        )?)
                    }
                } else {
                    None
                };
                let _node_id = self.create_node(el, pins, &pin_net[ei], child_id, id)?;
            }
        }

        if let Some(ci) = clock_integrator
            && !clocks.is_empty()
        {
            ci.integrate_clocks(&mut self.circuits[id], &clocks)?;
        }

        self.circuits[id].fix_bits()?;
        self.circuits[id].check_pin_control_usage()?;

        let inputs = self.circuits[id].inputs.clone();
        for p in inputs {
            if let Some(net) = self.circuits[id].ports[p].net {
                let name = self.circuits[id].ports[p].name.clone();
                self.circuits[id].nets[net].needs_variable = false;
                self.circuits[id].nets[net].is_input = true;
                self.circuits[id].nets[net].name = Some(name);
                if self.circuits[id].nets[net].is_in_out_net() {
                    self.circuits[id].ports[p].direction = Direction::InOut;
                }
            }
        }
        let outputs = self.circuits[id].outputs.clone();
        for p in outputs {
            let Some(net) = self.circuits[id].ports[p].net else {
                continue;
            };
            if self.circuits[id].nets[net].needs_variable {
                let name = self.circuits[id].ports[p].name.clone();
                let single_read = self.circuits[id].nets[net].inputs.len() == 1;
                if single_read {
                    self.circuits[id].nets[net].name = Some(name);
                    self.circuits[id].nets[net].needs_variable = false;
                } else {
                    self.circuits[id].nets[net].name = Some(format!("{name}_temp"));
                }
            }
            if self.circuits[id].nets[net].is_in_out_net() {
                self.circuits[id].ports[p].direction = Direction::InOut;
            }
        }
        Ok(id)
    }

    fn handle_splitter(&mut self, circuit: CircuitId, node_id: NodeId) -> Result<(), HdlError> {
        let attrs = self.circuits[circuit].nodes[node_id].attrs.clone();
        let in_def = attrs.string_or("Input Splitting", "4,4");
        let out_def = attrs.string_or("Output Splitting", "8");
        let input_split = parse_splitter_ports(&in_def).map_err(HdlError::new)?;
        let output_split = parse_splitter_ports(&out_def).map_err(HdlError::new)?;
        let inputs = self.circuits[circuit].nodes[node_id].inputs.clone();
        let outputs = self.circuits[circuit].nodes[node_id].outputs.clone();
        if inputs.len() == 1 {
            let mut n = self.circuits[circuit].nodes[node_id].clone();
            n.kind = NodeKind::SplitterOneToMany { output_split };
            self.circuits[circuit].nodes[node_id] = n;
            return Ok(());
        }
        let out_bits = outputs
            .first()
            .map(|&p| self.circuits[circuit].ports[p].bits)
            .unwrap_or(0);
        let split_bits = input_split
            .iter()
            .map(|p| p.pos + p.bits)
            .max()
            .unwrap_or(0) as u32;
        if outputs.len() == 1 && out_bits == split_bits {
            let assignments: Vec<SplitterAssignment> = input_split
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let net = self.circuits[circuit].ports[inputs[i]]
                        .net
                        .ok_or_else(|| HdlError::new("splitter input not connected"))?;
                    Ok(SplitterAssignment {
                        msb: (p.pos + p.bits - 1) as i32,
                        lsb: p.pos as i32,
                        expr: Expr::Var(net),
                    })
                })
                .collect::<Result<_, HdlError>>()?;
            let mut n = self.circuits[circuit].nodes[node_id].clone();
            n.kind = NodeKind::SplitterManyToOne { assignments };
            self.circuits[circuit].nodes[node_id] = n;
            return Ok(());
        }
        // many-to-many: split into ManyToOne + OneToMany connected by a new net
        let bits = split_bits;
        let net = self.circuits[circuit].add_net(None);
        let left = self.circuits[circuit].add_port(HDLPort {
            name: "single".to_string(),
            direction: Direction::Out,
            bits,
            description: None,
            is_clock: false,
            net: Some(net),
            pin_number: None,
            parent: None,
        });
        let right = self.circuits[circuit].add_port(HDLPort {
            name: "single".to_string(),
            direction: Direction::In,
            bits,
            description: None,
            is_clock: false,
            net: Some(net),
            pin_number: None,
            parent: None,
        });
        self.circuits[circuit].net_add_port(net, left)?;
        self.circuits[circuit].net_add_port(net, right)?;

        let assignments: Vec<SplitterAssignment> = input_split
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let net = self.circuits[circuit].ports[inputs[i]]
                    .net
                    .ok_or_else(|| HdlError::new("splitter input not connected"))?;
                Ok(SplitterAssignment {
                    msb: (p.pos + p.bits - 1) as i32,
                    lsb: p.pos as i32,
                    expr: Expr::Var(net),
                })
            })
            .collect::<Result<_, HdlError>>()?;

        let mut many = self.circuits[circuit].nodes[node_id].clone();
        many.kind = NodeKind::SplitterManyToOne { assignments };
        many.outputs = vec![left];
        self.circuits[circuit].nodes[node_id] = many;
        self.circuits[circuit].ports[left].parent = Some(node_id);

        let one = HDLNode {
            element_name: "Splitter".to_string(),
            attrs,
            kind: NodeKind::SplitterOneToMany { output_split },
            inputs: vec![right],
            outputs,
            in_outputs: Vec::new(),
            hdl_entity_name: None,
        };
        let one_id = self.circuits[circuit].add_node(one);
        self.circuits[circuit].ports[right].parent = Some(one_id);
        for p in self.circuits[circuit].nodes[one_id].outputs.clone() {
            self.circuits[circuit].ports[p].parent = Some(one_id);
        }
        Ok(())
    }

    fn create_node(
        &mut self,
        el: &DigElement,
        pins: &[ElemPin],
        pin_net: &[Option<NetId>],
        child_circuit: Option<CircuitId>,
        circuit: CircuitId,
    ) -> Result<NodeId, HdlError> {
        let name = el.element_name.as_str();
        let mut attrs = el.attributes.clone();
        normalize_data_attr(&mut attrs);
        let mut inputs: Vec<PortId> = Vec::new();
        let mut outputs: Vec<PortId> = Vec::new();
        let mut in_outputs: Vec<PortId> = Vec::new();
        let inv = attrs.inverter_config();
        for (i, pin) in pins.iter().enumerate() {
            let mut net = pin_net[i];
            match pin.dir {
                PinDir::Input => {
                    if inv.iter().any(|n| n == &pin.name)
                        && let Some(n) = net
                    {
                        net = Some(self.circuits[circuit].create_not(n)?);
                    }
                    let pid = self.circuits[circuit].add_port(HDLPort {
                        name: pin.name.clone(),
                        direction: Direction::In,
                        bits: 0,
                        description: None,
                        is_clock: false,
                        net,
                        pin_number: None,
                        parent: None,
                    });
                    if let Some(n) = net {
                        self.circuits[circuit].net_add_port(n, pid)?;
                    }
                    inputs.push(pid);
                }
                PinDir::Output => {
                    let bits = self.output_bits_for(el, &pin.name, child_circuit);
                    let pid = self.circuits[circuit].add_port(HDLPort {
                        name: pin.name.clone(),
                        direction: Direction::Out,
                        bits,
                        description: None,
                        is_clock: false,
                        net,
                        pin_number: None,
                        parent: None,
                    });
                    if let Some(n) = net {
                        self.circuits[circuit].net_add_port(n, pid)?;
                    }
                    outputs.push(pid);
                }
                PinDir::Both => {
                    let bits = self.output_bits_for(el, &pin.name, child_circuit);
                    let dir = if name == "PinControl" {
                        if self.circuits[circuit].depth != 0 {
                            return Err(HdlError::new(
                                "PinControl component is allowed only in the top level circuit",
                            ));
                        }
                        Direction::InOut
                    } else {
                        Direction::Out
                    };
                    let pid = self.circuits[circuit].add_port(HDLPort {
                        name: pin.name.clone(),
                        direction: dir,
                        bits,
                        description: None,
                        is_clock: false,
                        net,
                        pin_number: None,
                        parent: None,
                    });
                    if let Some(n) = net {
                        self.circuits[circuit].net_add_port(n, pid)?;
                    }
                    if dir == Direction::InOut {
                        in_outputs.push(pid);
                    } else {
                        outputs.push(pid);
                    }
                }
            }
        }

        let element_name = if let Some(cid) = child_circuit {
            self.circuits[cid].element_name.clone()
        } else {
            name.to_string()
        };

        let kind = if let Some(child_cid) = child_circuit {
            let assignments = self.make_assignments(&inputs, circuit);
            NodeKind::Custom {
                circuit: child_cid,
                assignments,
            }
        } else {
            match name {
                "Const" => NodeKind::Assignment {
                    expr: Expr::constant(
                        attrs.get_str("Value").and_then(parse_int).unwrap_or(1) as u64,
                        self.circuits[circuit].ports[outputs[0]].bits,
                    ),
                },
                "DipSwitch" => NodeKind::Assignment {
                    expr: Expr::constant(
                        u64::from(attrs.bool_or("dipDefault", false)),
                        self.circuits[circuit].ports[outputs[0]].bits,
                    ),
                },
                "Ground" => NodeKind::Assignment {
                    expr: Expr::constant(0, self.circuits[circuit].ports[outputs[0]].bits),
                },
                "VDD" => NodeKind::Assignment {
                    expr: Expr::constant(u64::MAX, self.circuits[circuit].ports[outputs[0]].bits),
                },
                "Not" => {
                    let net = self.circuits[circuit].ports[inputs[0]]
                        .net
                        .ok_or_else(|| HdlError::new("Not input not connected"))?;
                    NodeKind::Assignment {
                        expr: Expr::Not(Box::new(Expr::Var(net))),
                    }
                }
                "Or" | "And" | "XOr" | "NOr" | "NAnd" | "XNOr" => {
                    let op = match name {
                        "Or" | "NOr" => Op::Or,
                        "And" | "NAnd" => Op::And,
                        _ => Op::Xor,
                    };
                    let operands: Vec<Expr> = inputs
                        .iter()
                        .map(|&p| {
                            self.circuits[circuit].ports[p]
                                .net
                                .map(Expr::Var)
                                .ok_or_else(|| HdlError::new("gate input not connected"))
                        })
                        .collect::<Result<_, _>>()?;
                    let expr = Expr::Operate { op, operands };
                    let expr = if matches!(name, "NOr" | "NAnd" | "XNOr") {
                        Expr::Not(Box::new(expr))
                    } else {
                        expr
                    };
                    NodeKind::Assignment { expr }
                }
                _ => {
                    let assignments = self.make_assignments(&inputs, circuit);
                    NodeKind::BuildIn { assignments }
                }
            }
        };

        let node = HDLNode {
            element_name,
            attrs,
            kind,
            inputs,
            outputs,
            in_outputs,
            hdl_entity_name: None,
        };
        let node_id = self.circuits[circuit].nodes.len();
        self.circuits[circuit].nodes.push(node);
        self.circuits[circuit].node_order.push(node_id);
        let all_ports: Vec<PortId> = self.circuits[circuit].nodes[node_id]
            .inputs
            .iter()
            .chain(&self.circuits[circuit].nodes[node_id].outputs)
            .chain(&self.circuits[circuit].nodes[node_id].in_outputs)
            .copied()
            .collect();
        for p in all_ports {
            self.circuits[circuit].ports[p].parent = Some(node_id);
        }
        Ok(node_id)
    }

    fn make_assignments(&self, inputs: &[PortId], circuit: CircuitId) -> Vec<InputAssignment> {
        inputs
            .iter()
            .map(|&p| {
                let port = &self.circuits[circuit].ports[p];
                let net = port.net.unwrap_or(0);
                InputAssignment {
                    name: port.name.clone(),
                    expr: Expr::Var(net),
                }
            })
            .collect()
    }

    fn output_bits_for(
        &self,
        el: &DigElement,
        pin_name: &str,
        child_circuit: Option<CircuitId>,
    ) -> u32 {
        if let Some(cid) = child_circuit {
            for &o in &self.circuits[cid].outputs {
                if self.circuits[cid].ports[o].name == pin_name {
                    return self.circuits[cid].ports[o].bits;
                }
            }
            return 1;
        }
        if matches!(el.element_name.as_str(), "In" | "Out" | "Clock") {
            return el.attributes.bits();
        }
        output_bits(el, pin_name)
    }
}

fn clean_name(s: &str) -> String {
    s.replace('-', "_")
}

fn nonempty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}

/// Java `Lang.evalMultilingualContent(text)` for the default `en` language:
/// selects the `{{en ...}}` block, falling back to the text before the first
/// `{{` block.
fn eval_multilingual_content(text: &str) -> String {
    let Some(mut pos) = text.find("{{") else {
        return text.to_string();
    };
    let def = text[..pos].trim().to_string();
    loop {
        let bytes = text.as_bytes();
        let mut p2 = pos + 1;
        let mut count = 1i32;
        while count > 0 {
            if p2 >= bytes.len() {
                p2 = 1;
                break;
            }
            match bytes[p2] {
                b'{' => count += 1,
                b'}' => count -= 1,
                _ => {}
            }
            p2 += 1;
        }
        if p2 < 2 {
            return def;
        }
        p2 -= 2;
        if p2 > pos + 3 {
            if let Some(lang) = text.get(pos + 2..pos + 4)
                && lang.eq_ignore_ascii_case("en")
            {
                return text[pos + 4..p2].trim().to_string();
            }
            match text[p2..].find("{{") {
                Some(off) => pos = p2 + off,
                None => return def,
            }
        } else {
            return def;
        }
    }
}

fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else {
        t.parse::<i64>().ok()
    }
}

/// Normalizes a `Data` attribute to Java `DataField` semantics: the XML text
/// is a comma separated list of hex words (`count*word` repeats allowed) and
/// trailing zero words are trimmed. The normalized text is written as decimal
/// words so the HDL template evaluator's generic number decoder reads it back
/// unchanged.
fn normalize_data_attr(attrs: &mut Attrs) {
    let Some(value) = attrs.get("Data") else {
        return;
    };
    let text = value.as_text().to_string();
    if text.trim().is_empty() && !value.children().is_empty() {
        return;
    }
    let mut values: Vec<u64> = Vec::new();
    for tok in text.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let (count, word) = match t.find('*') {
            Some(p) => (
                t[..p].trim().parse::<usize>().unwrap_or(1),
                t[p + 1..].trim(),
            ),
            None => (1, t),
        };
        let word = word
            .strip_prefix("0x")
            .or_else(|| word.strip_prefix("0X"))
            .unwrap_or(word);
        let v = u64::from_str_radix(word, 16).unwrap_or(0);
        for _ in 0..count {
            values.push(v);
        }
    }
    while values.last() == Some(&0) {
        values.pop();
    }
    let normalized = values
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    attrs.insert("Data", AttrValue::text(normalized));
}

fn is_real_element(name: &str) -> bool {
    !matches!(
        name,
        "Tunnel"
            | "Break"
            | "Probe"
            | "VGA"
            | "PowerSupply"
            | "Text"
            | "Data"
            | "Rectangle"
            | "Testcase"
            | "GenericInitCode"
            | "GenericCode"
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

/// Helper used by generators: external port definitions from attributes.
pub fn external_port_defs(attrs: &Attrs, key: &str, default: &str) -> Vec<(String, u32)> {
    external_ports(attrs, key, default)
}
