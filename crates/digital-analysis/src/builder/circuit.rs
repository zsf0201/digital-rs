//! Circuit builder (`builder/circuit/CircuitBuilder.java`) and
//! `DetermineJKStateMachine`.

use super::collector::BuilderInterface;
use crate::error::{BuilderError, ExpressionError};
use crate::expression::modify::{NAnd, NOr, modify_expression};
use crate::expression::{ContextFiller, Equals, Expression, VariableVisitor};
use crate::info::{Bus, ModelAnalyserInfo};
use crate::quinemc::QuineMcCluskey;
use crate::truth_table::TruthTable;
use digital_components::pins::{ElemPin, PinDir, element_pins};
use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::xml::{XmlElement, XmlNode, write_xml};
use digital_formats::{CircuitData, DigElement, DigWire};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Splits a state transition expression into J and K equations
/// (`analyse/DetermineJKStateMachine.java`).
pub struct DetermineJKStateMachine {
    j: Expression,
    nk: Expression,
    is_dff: bool,
}

impl DetermineJKStateMachine {
    pub fn new(name: &str, e: &Expression) -> Result<Self, ExpressionError> {
        let var = Expression::variable(name);
        let not_var = Expression::not(var.clone());
        let mut j: Option<Expression> = None;
        let mut nk: Option<Expression> = None;
        let mut was_k = false;
        let mut was_j = false;

        for or in get_ors(e) {
            let mut term: Option<Expression> = None;
            let mut belongs_to_k = false;
            let mut belongs_to_j = false;
            for a in get_ands(or) {
                if a == &var {
                    belongs_to_k = true;
                    was_k = true;
                } else if a == &not_var {
                    belongs_to_j = true;
                    was_j = true;
                } else {
                    term = match term {
                        None => Some(a.clone()),
                        Some(t) => Expression::and([t, a.clone()]),
                    };
                }
            }
            if belongs_to_j && belongs_to_k {
                return Err(ExpressionError::new("Contains [var] and [not var]"));
            } else if belongs_to_j {
                let t = term.unwrap_or_else(Expression::one);
                j = or_opt(Some(t), j);
            } else if belongs_to_k {
                let t = term.unwrap_or_else(Expression::one);
                nk = or_opt(Some(t), nk);
            } else {
                j = or_opt(term.clone(), j);
                nk = or_opt(term, nk);
            }
        }
        let j = match j {
            Some(j) => j,
            None => {
                if was_j {
                    Expression::one()
                } else {
                    Expression::zero()
                }
            }
        };
        let nk = match nk {
            Some(nk) => nk,
            None => {
                if was_k {
                    Expression::one()
                } else {
                    Expression::zero()
                }
            }
        };
        Ok(DetermineJKStateMachine {
            j,
            nk,
            is_dff: !was_j && !was_k,
        })
    }

    pub fn get_j(&self) -> &Expression {
        &self.j
    }

    pub fn get_nk(&self) -> &Expression {
        &self.nk
    }

    pub fn get_k(&self) -> Expression {
        Expression::not(self.nk.clone())
    }

    pub fn is_dff(&self) -> bool {
        self.is_dff
    }

    pub fn get_simplified_j(&self) -> Result<Expression, ExpressionError> {
        QuineMcCluskey::simplify(&self.j)
    }

    pub fn get_simplified_k(&self) -> Result<Expression, ExpressionError> {
        QuineMcCluskey::simplify(&self.get_k())
    }

    pub fn get_complexity(&self) -> Result<usize, ExpressionError> {
        let j = self.get_simplified_j()?;
        let k = self.get_simplified_k()?;
        let mut vj = crate::expression::ComplexityVisitor::new();
        j.traverse(&mut vj);
        let mut vk = crate::expression::ComplexityVisitor::new();
        k.traverse(&mut vk);
        Ok(vj.complexity() + vk.complexity())
    }
}

fn or_opt(a: Option<Expression>, b: Option<Expression>) -> Option<Expression> {
    let mut list: Vec<Expression> = Vec::new();
    if let Some(a) = a {
        list.push(a);
    }
    if let Some(b) = b {
        list.push(b);
    }
    if list.is_empty() {
        None
    } else {
        Expression::or(list)
    }
}

fn get_ors(e: &Expression) -> Vec<&Expression> {
    match e {
        Expression::Or(es) => es.iter().collect(),
        other => vec![other],
    }
}

fn get_ands(e: &Expression) -> Vec<&Expression> {
    match e {
        Expression::And(es) => es.iter().collect(),
        other => vec![other],
    }
}

/// Options for [`CircuitBuilder`].
#[derive(Clone, Debug, Default)]
pub struct BuilderOptions {
    pub use_luts: bool,
    pub use_jk: bool,
    pub use_nand_only: bool,
    pub use_nor_only: bool,
    pub resolve_local_vars: bool,
    pub wide_shapes: bool,
}

/// Builds a `.dig` circuit from boolean expressions (`CircuitBuilder`).
#[derive(Clone, Debug, Default)]
pub struct CircuitBuilder {
    options: BuilderOptions,
    combinatorial: Vec<(String, Expression)>,
    sequential: Vec<(String, Expression)>,
    desired_var_ordering: Option<Vec<String>>,
    model_analyzer_info: Option<ModelAnalyserInfo>,
}

impl CircuitBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_var_ordering(var_ordering: Vec<String>) -> Self {
        CircuitBuilder {
            desired_var_ordering: Some(var_ordering),
            ..Default::default()
        }
    }

    pub fn set_resolve_local_vars(&mut self, resolve: bool) -> &mut Self {
        self.options.resolve_local_vars = resolve;
        self
    }

    pub fn set_use_jk(&mut self, use_jk: bool) -> &mut Self {
        self.options.use_jk = use_jk;
        self
    }

    pub fn set_use_luts(&mut self, use_luts: bool) -> &mut Self {
        self.options.use_luts = use_luts;
        self
    }

    pub fn set_use_nand_only(&mut self, nand_only: bool) -> &mut Self {
        self.options.use_nand_only = nand_only;
        self
    }

    pub fn set_use_nor_only(&mut self, nor_only: bool) -> &mut Self {
        self.options.use_nor_only = nor_only;
        self
    }

    pub fn set_wide_shapes(&mut self, wide: bool) -> &mut Self {
        self.options.wide_shapes = wide;
        self
    }

    pub fn set_model_analyzer_info(&mut self, info: ModelAnalyserInfo) -> &mut Self {
        self.model_analyzer_info = Some(info);
        self
    }

    fn apply_modifiers(&self, mut expression: Expression) -> Expression {
        if self.options.use_nand_only {
            let mut m = NAnd;
            expression = modify_expression(expression, &mut m);
        }
        if self.options.use_nor_only {
            let mut m = NOr;
            expression = modify_expression(expression, &mut m);
        }
        expression
    }

    pub fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        let (name, expression) = match expression {
            Expression::Named { name, expr } => (name, *expr),
            other => (name.to_string(), other),
        };
        let expression = self.apply_modifiers(expression);
        self.combinatorial.push((name, expression));
        Ok(self)
    }

    pub fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        let expression = self.apply_modifiers(expression);
        self.sequential.push((name.to_string(), expression));
        Ok(self)
    }

    pub fn create_circuit(&mut self) -> Result<CircuitData, BuilderError> {
        let mut canvas = Canvas::new();

        let pins_map: BTreeMap<String, String> = self
            .model_analyzer_info
            .as_mut()
            .map(|m| m.pins().clone())
            .unwrap_or_default();
        let input_buses: Vec<Bus> = self
            .model_analyzer_info
            .as_ref()
            .map(|m| m.input_bus_list().to_vec())
            .unwrap_or_default();
        let output_buses: Vec<Bus> = self
            .model_analyzer_info
            .as_ref()
            .map(|m| m.output_bus_list().to_vec())
            .unwrap_or_default();
        let state_signal_name = self
            .model_analyzer_info
            .as_ref()
            .and_then(|m| m.state_signal_name().map(|s| s.to_string()));
        let state_signal_bit_names = self
            .model_analyzer_info
            .as_ref()
            .and_then(|m| m.state_signal_bit_names().cloned());

        let mut vars = VariableVisitor::new();
        for (_, e) in &self.combinatorial {
            e.traverse(&mut vars);
        }
        for (_, e) in &self.sequential {
            e.traverse(&mut vars);
        }
        let mut variables: Vec<String> = vars.into_variables().into_iter().collect();
        if let Some(order) = &self.desired_var_ordering {
            variables = move_to_end(variables, order);
        }
        let seq_names: Vec<String> = self.sequential.iter().map(|(n, _)| n.clone()).collect();
        variables = move_to_end(variables, &seq_names);

        let seq_set: HashSet<String> = seq_names.iter().cloned().collect();
        let comb_names: HashSet<String> =
            self.combinatorial.iter().map(|(n, _)| n.clone()).collect();

        let mut local_vars: HashSet<String> = HashSet::new();
        if self.options.resolve_local_vars {
            for (name, _) in &self.combinatorial {
                let mut used = false;
                for (other, expr) in &self.combinatorial {
                    if other != name && expr_uses_var(expr, name) {
                        used = true;
                        break;
                    }
                }
                if !used {
                    for (_, expr) in &self.sequential {
                        if expr_uses_var(expr, name) {
                            used = true;
                            break;
                        }
                    }
                }
                if used {
                    local_vars.insert(name.clone());
                }
            }
        }

        let mut input_bus_vars: HashSet<String> = HashSet::new();
        let mut usable_input_buses: Vec<Bus> = Vec::new();
        for bus in &input_buses {
            if bus.signals.is_empty() {
                continue;
            }
            let ok = bus.signals.iter().all(|s| {
                variables.iter().any(|v| v == s)
                    && !seq_set.contains(s)
                    && !comb_names.contains(s)
                    && !local_vars.contains(s)
                    && !input_bus_vars.contains(s)
            });
            if ok {
                for s in &bus.signals {
                    input_bus_vars.insert(s.clone());
                }
                usable_input_buses.push(bus.clone());
            }
        }

        let mut output_bus_vars: HashSet<String> = HashSet::new();
        let mut usable_output_buses: Vec<Bus> = Vec::new();
        for bus in &output_buses {
            if bus.signals.is_empty() {
                continue;
            }
            let ok = bus
                .signals
                .iter()
                .all(|s| comb_names.contains(s) && !output_bus_vars.contains(s));
            if ok {
                for s in &bus.signals {
                    output_bus_vars.insert(s.clone());
                }
                usable_output_buses.push(bus.clone());
            }
        }

        let mut sources: HashMap<String, Source> = HashMap::new();

        // Input buses
        let mut bus_y = -200i64;
        for bus in &usable_input_buses {
            let bits = bus.signals.len();
            let pin_number = join_pins(&pins_map, &bus.signals);
            let mut in_attrs = Attrs::new();
            in_attrs.insert("Label", AttrValue::text(bus.name.clone()));
            in_attrs.insert("Bits", AttrValue::text(bits.to_string()));
            if !pin_number.is_empty() {
                in_attrs.insert("pinNumber", AttrValue::text(pin_number));
            }
            let in_idx = canvas.add_element("In", in_attrs, (-400, bus_y));
            let in_pins = canvas.pins(in_idx)?;
            let in_out = in_pins[0].pos;
            let mut sp_attrs = Attrs::new();
            sp_attrs.insert("Input Splitting", AttrValue::text(bits.to_string()));
            sp_attrs.insert("Output Splitting", AttrValue::text(format!("1*{bits}")));
            let sp_idx = canvas.add_element("Splitter", sp_attrs, (-200, bus_y));
            let sp_pins = canvas.pins(sp_idx)?;
            let sp_in = sp_pins
                .iter()
                .find(|p| p.dir == PinDir::Input)
                .map(|p| p.pos)
                .ok_or_else(|| BuilderError::new("splitter input pin not found"))?;
            canvas.add_wire(in_out, sp_in);
            for (i, sig) in bus.signals.iter().enumerate() {
                let pos = pin_pos(&sp_pins, &i.to_string())?;
                sources.insert(
                    sig.clone(),
                    Source {
                        pos,
                        inverted: None,
                    },
                );
            }
            bus_y += (bits as i64 + 2) * 20;
        }

        // Inputs
        let mut input_y = 0i64;
        for v in &variables {
            if seq_set.contains(v) || input_bus_vars.contains(v) || local_vars.contains(v) {
                continue;
            }
            let mut attrs = Attrs::new();
            attrs.insert("Label", AttrValue::text(v.clone()));
            if let Some(p) = pins_map.get(v) {
                if !p.is_empty() {
                    attrs.insert("pinNumber", AttrValue::text(p.clone()));
                }
            }
            let idx = canvas.add_element("In", attrs, (0, input_y));
            let pins = canvas.pins(idx)?;
            let pos = pins[0].pos;
            sources.insert(
                v.clone(),
                Source {
                    pos,
                    inverted: None,
                },
            );
            input_y += 60;
        }

        // Flip-flops
        let mut ff_y = 0i64;
        let mut flipflops: Vec<FlipFlopBuild> = Vec::new();
        for (name, expr) in &self.sequential {
            let init = self
                .model_analyzer_info
                .as_ref()
                .map(|m| m.get_sequential_init_value(name))
                .unwrap_or(0);
            if let Expression::Constant(v) = expr {
                if i64::from(*v) == init {
                    let mut attrs = Attrs::new();
                    attrs.insert("Value", AttrValue::text(if *v { "1" } else { "0" }));
                    let idx = canvas.add_element("Const", attrs, (400, ff_y));
                    let pins = canvas.pins(idx)?;
                    sources.insert(
                        name.clone(),
                        Source {
                            pos: pins[0].pos,
                            inverted: None,
                        },
                    );
                    ff_y += 60;
                    continue;
                }
            }
            let mut use_dff = true;
            let mut jk_info: Option<(Expression, Expression, bool)> = None;
            if self.options.use_jk {
                let jk = DetermineJKStateMachine::new(name, expr)
                    .map_err(|e| BuilderError::new(e.message))?;
                use_dff = jk.is_dff();
                if !use_dff {
                    let sj = jk
                        .get_simplified_j()
                        .map_err(|e| BuilderError::new(e.message))?;
                    let sk = jk
                        .get_simplified_k()
                        .map_err(|e| BuilderError::new(e.message))?;
                    let equal = Equals::new(&sj, &sk)
                        .is_equal()
                        .map_err(|e| BuilderError::new(e.message))?;
                    jk_info = Some((sj, sk, equal));
                }
            }
            if use_dff {
                let mut attrs = Attrs::new();
                attrs.insert("Label", AttrValue::text(name.clone()));
                attrs.insert("Default", AttrValue::text(init.to_string()));
                let idx = canvas.add_element("D_FF", attrs, (400, ff_y));
                let pins = canvas.pins(idx)?;
                let d = pin_pos(&pins, "D")?;
                let c = pin_pos(&pins, "C")?;
                let q = pin_pos(&pins, "Q")?;
                let nq = pin_pos(&pins, "~Q")?;
                sources.insert(
                    name.clone(),
                    Source {
                        pos: q,
                        inverted: Some(nq),
                    },
                );
                flipflops.push(FlipFlopBuild {
                    kind: FlipFlopKind::Dff { d },
                    clock_pin: c,
                    name: name.clone(),
                    expr: expr.clone(),
                });
                ff_y += 120;
            } else {
                let mut attrs = Attrs::new();
                attrs.insert("Label", AttrValue::text(name.clone()));
                attrs.insert("Default", AttrValue::text(init.to_string()));
                let idx = canvas.add_element("JK_FF", attrs, (400, ff_y));
                let pins = canvas.pins(idx)?;
                let j = pin_pos(&pins, "J")?;
                let c = pin_pos(&pins, "C")?;
                let k = pin_pos(&pins, "K")?;
                let q = pin_pos(&pins, "Q")?;
                let nq = pin_pos(&pins, "~Q")?;
                sources.insert(
                    name.clone(),
                    Source {
                        pos: q,
                        inverted: Some(nq),
                    },
                );
                let (sj, sk, equal) =
                    jk_info.ok_or_else(|| BuilderError::new("JK state machine not available"))?;
                flipflops.push(FlipFlopBuild {
                    kind: FlipFlopKind::Jk {
                        j,
                        k,
                        j_expr: sj,
                        k_expr: sk,
                        equal,
                    },
                    clock_pin: c,
                    name: name.clone(),
                    expr: expr.clone(),
                });
                ff_y += 140;
            }
        }

        let seq_output_sources: Vec<(String, (i64, i64))> = self
            .sequential
            .iter()
            .filter_map(|(name, _)| sources.get(name).map(|s| (name.clone(), s.pos)))
            .collect();

        let mut builder = BuildState {
            canvas: &mut canvas,
            options: &self.options,
            sources: &mut sources,
            local_vars: &local_vars,
            output_bus_vars: &output_bus_vars,
            pins_map: &pins_map,
            comb_sources: HashMap::new(),
            comb_outputs: HashSet::new(),
            comb_exprs: self.combinatorial.iter().cloned().collect(),
            building: HashSet::new(),
            gate_y: 0,
            out_y: 0,
            inv_y: 0,
            channel: 200_000,
            const_sources: HashMap::new(),
            const_y: input_y + 60,
            lut_number: 0,
        };

        // Build sequential next-state logic
        for ff in &flipflops {
            match &ff.kind {
                FlipFlopKind::Dff { d } => {
                    let src = builder.build_expr(&ff.expr)?;
                    builder.connect(src, *d);
                }
                FlipFlopKind::Jk {
                    j,
                    k,
                    j_expr,
                    k_expr,
                    equal,
                } => {
                    let sj = builder.build_expr(j_expr)?;
                    builder.connect(sj, *j);
                    if *equal {
                        builder.connect(sj, *k);
                    } else {
                        let sk = builder.build_expr(k_expr)?;
                        builder.connect(sk, *k);
                    }
                }
            }
            let _ = &ff.name;
        }

        // Build combinatorial outputs
        let comb_names_vec: Vec<String> =
            self.combinatorial.iter().map(|(n, _)| n.clone()).collect();
        for name in &comb_names_vec {
            builder.build_combinatorial_output(name)?;
        }

        // Output buses
        let mut out_bus_y = builder.out_y;
        for bus in &usable_output_buses {
            let bits = bus.signals.len();
            let pin_number = join_pins(&pins_map, &bus.signals);
            let mut sp_attrs = Attrs::new();
            sp_attrs.insert("Input Splitting", AttrValue::text(format!("1*{bits}")));
            sp_attrs.insert("Output Splitting", AttrValue::text(bits.to_string()));
            let sp_idx = builder
                .canvas
                .add_element("Splitter", sp_attrs, (1200, out_bus_y));
            let sp_pins = builder.canvas.pins(sp_idx)?;
            let sp_out = sp_pins
                .iter()
                .find(|p| p.dir == PinDir::Output)
                .map(|p| p.pos)
                .ok_or_else(|| BuilderError::new("splitter output pin not found"))?;
            let mut out_attrs = Attrs::new();
            out_attrs.insert("Label", AttrValue::text(bus.name.clone()));
            out_attrs.insert("Bits", AttrValue::text(bits.to_string()));
            if !pin_number.is_empty() {
                out_attrs.insert("pinNumber", AttrValue::text(pin_number));
            }
            let out_idx = builder
                .canvas
                .add_element("Out", out_attrs, (1400, out_bus_y));
            let out_pins = builder.canvas.pins(out_idx)?;
            let out_in = out_pins[0].pos;
            builder.connect(sp_out, out_in);
            for (i, sig) in bus.signals.iter().enumerate() {
                let src = builder.build_combinatorial_source(sig)?;
                let in_pos = pin_pos(&sp_pins, &i.to_string())?;
                builder.connect(src, in_pos);
            }
            out_bus_y += (bits as i64 + 2) * 20;
        }
        builder.out_y = out_bus_y;

        // Clock
        if !flipflops.is_empty() {
            let mut attrs = Attrs::new();
            attrs.insert("Label", AttrValue::text("C"));
            attrs.insert("Frequency", AttrValue::text("2"));
            attrs.insert("runRealTime", AttrValue::text("true"));
            let idx = builder.canvas.add_element("Clock", attrs, (200, -100));
            let pins = builder.canvas.pins(idx)?;
            let clock_pos = pins[0].pos;
            for ff in &flipflops {
                builder.connect(clock_pos, ff.clock_pin);
            }
        }

        // Outputs for sequential state variables
        for (name, src) in &seq_output_sources {
            let o_name = output_name_for_state(name);
            if self.combinatorial.iter().any(|(n, _)| n == &o_name) {
                continue;
            }
            let out_pos = (1000, builder.out_y);
            let mut attrs = Attrs::new();
            attrs.insert("Label", AttrValue::text(o_name.clone()));
            if let Some(p) = pins_map.get(&o_name) {
                if !p.is_empty() {
                    attrs.insert("pinNumber", AttrValue::text(p.clone()));
                }
            }
            let idx = builder.canvas.add_element("Out", attrs, out_pos);
            let pins = builder.canvas.pins(idx)?;
            let in_pos = pins[0].pos;
            builder.connect(*src, in_pos);
            builder.out_y += 60;
        }

        // State variable probe
        if let (Some(name), Some(bit_names)) = (state_signal_name, state_signal_bit_names) {
            if !bit_names.is_empty() {
                let bits = bit_names.len();
                let mut sp_attrs = Attrs::new();
                sp_attrs.insert("Input Splitting", AttrValue::text(format!("1*{bits}")));
                sp_attrs.insert("Output Splitting", AttrValue::text(bits.to_string()));
                let sp_idx =
                    builder
                        .canvas
                        .add_element("Splitter", sp_attrs, (1200, builder.out_y));
                let sp_pins = builder.canvas.pins(sp_idx)?;
                let sp_out = sp_pins
                    .iter()
                    .find(|p| p.dir == PinDir::Output)
                    .map(|p| p.pos)
                    .ok_or_else(|| BuilderError::new("splitter output pin not found"))?;
                let mut probe_attrs = Attrs::new();
                probe_attrs.insert("Label", AttrValue::text(name));
                probe_attrs.insert("Bits", AttrValue::text(bits.to_string()));
                let probe_idx =
                    builder
                        .canvas
                        .add_element("Probe", probe_attrs, (1400, builder.out_y));
                let probe_pins = builder.canvas.pins(probe_idx)?;
                let probe_in = probe_pins[0].pos;
                builder.connect(sp_out, probe_in);
                for (i, bit_name) in bit_names.iter().enumerate() {
                    if let Some(src) = builder.source_pos(bit_name)? {
                        let in_pos = pin_pos(&sp_pins, &i.to_string())?;
                        builder.connect(src, in_pos);
                    }
                }
                builder.out_y += (bits as i64 + 2) * 20;
            }
        }

        Ok(CircuitData {
            version: "1".to_string(),
            attributes: Attrs::new(),
            elements: builder.canvas.elements.clone(),
            wires: builder.canvas.wires.clone(),
            origin: None,
        })
    }

    pub fn create_dig_xml(&mut self) -> Result<String, BuilderError> {
        let circuit = self.create_circuit()?;
        Ok(circuit_to_dig_xml(&circuit))
    }
}

impl BuilderInterface for CircuitBuilder {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        CircuitBuilder::add_combinatorial(self, name, expression)
    }

    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        CircuitBuilder::add_sequential(self, name, expression)
    }
}

fn move_to_end(mut vars: Vec<String>, last_items: &[String]) -> Vec<String> {
    for item in last_items {
        if let Some(pos) = vars.iter().position(|v| v == item) {
            let v = vars.remove(pos);
            vars.push(v);
        }
    }
    vars
}

fn expr_uses_var(expr: &Expression, name: &str) -> bool {
    let mut vv = VariableVisitor::new();
    expr.traverse(&mut vv);
    vv.variables().contains(name)
}

fn join_pins(pins: &BTreeMap<String, String>, names: &[String]) -> String {
    let mut s = String::new();
    for n in names {
        if let Some(p) = pins.get(n) {
            if !p.is_empty() {
                if !s.is_empty() {
                    s.push(',');
                }
                s.push_str(p);
            }
        }
    }
    s
}

fn output_name_for_state(name: &str) -> String {
    let mut o = name.to_string();
    if o.ends_with('n') {
        o.pop();
        if o.ends_with('_') || o.ends_with('^') {
            o.pop();
        }
    }
    o
}

#[derive(Clone, Copy, Debug)]
struct Source {
    pos: (i64, i64),
    inverted: Option<(i64, i64)>,
}

enum FlipFlopKind {
    Dff {
        d: (i64, i64),
    },
    Jk {
        j: (i64, i64),
        k: (i64, i64),
        j_expr: Expression,
        k_expr: Expression,
        equal: bool,
    },
}

struct FlipFlopBuild {
    kind: FlipFlopKind,
    clock_pin: (i64, i64),
    name: String,
    expr: Expression,
}

struct Canvas {
    elements: Vec<DigElement>,
    wires: Vec<DigWire>,
}

impl Canvas {
    fn new() -> Self {
        Canvas {
            elements: Vec::new(),
            wires: Vec::new(),
        }
    }

    fn add_element(&mut self, name: &str, attributes: Attrs, pos: (i64, i64)) -> usize {
        let idx = self.elements.len();
        self.elements.push(DigElement {
            element_name: name.to_string(),
            attributes,
            pos,
        });
        idx
    }

    fn pins(&self, idx: usize) -> Result<Vec<ElemPin>, BuilderError> {
        element_pins(&self.elements[idx]).map_err(|e| BuilderError::new(e.message))
    }

    fn add_wire(&mut self, p1: (i64, i64), p2: (i64, i64)) {
        if p1 != p2 {
            self.wires.push(DigWire { p1, p2 });
        }
    }
}

fn pin_pos(pins: &[ElemPin], name: &str) -> Result<(i64, i64), BuilderError> {
    pins.iter()
        .find(|p| p.name == name)
        .map(|p| p.pos)
        .ok_or_else(|| BuilderError::new(format!("pin {name} not found")))
}

struct BuildState<'a> {
    canvas: &'a mut Canvas,
    options: &'a BuilderOptions,
    sources: &'a mut HashMap<String, Source>,
    local_vars: &'a HashSet<String>,
    output_bus_vars: &'a HashSet<String>,
    pins_map: &'a BTreeMap<String, String>,
    comb_sources: HashMap<String, (i64, i64)>,
    comb_outputs: HashSet<String>,
    comb_exprs: HashMap<String, Expression>,
    building: HashSet<String>,
    gate_y: i64,
    out_y: i64,
    inv_y: i64,
    channel: i64,
    const_sources: HashMap<bool, (i64, i64)>,
    const_y: i64,
    lut_number: usize,
}

impl BuildState<'_> {
    fn connect(&mut self, src: (i64, i64), dst: (i64, i64)) {
        if src == dst {
            return;
        }
        if src.0 == dst.0 || src.1 == dst.1 {
            self.canvas.add_wire(src, dst);
            return;
        }
        let ch = self.channel;
        self.channel += 10;
        self.canvas.add_wire(src, (ch, src.1));
        self.canvas.add_wire((ch, src.1), (ch, dst.1));
        self.canvas.add_wire((ch, dst.1), dst);
    }

    fn build_combinatorial_source(&mut self, name: &str) -> Result<(i64, i64), BuilderError> {
        if let Some(pos) = self.comb_sources.get(name) {
            return Ok(*pos);
        }
        if !self.building.insert(name.to_string()) {
            return Err(BuilderError::new(format!(
                "cycle detected while building {name}"
            )));
        }
        let expr = self
            .comb_exprs
            .get(name)
            .cloned()
            .ok_or_else(|| BuilderError::new(format!("output {name} not found")))?;
        let src = match self.build_expr(&expr) {
            Ok(s) => s,
            Err(e) => {
                self.building.remove(name);
                return Err(e);
            }
        };
        self.building.remove(name);
        self.comb_sources.insert(name.to_string(), src);
        Ok(src)
    }

    fn build_combinatorial_output(&mut self, name: &str) -> Result<(i64, i64), BuilderError> {
        let src = self.build_combinatorial_source(name)?;
        if self.comb_outputs.contains(name)
            || self.local_vars.contains(name)
            || self.output_bus_vars.contains(name)
        {
            return Ok(src);
        }
        let out_pos = (1000, self.out_y);
        let mut attrs = Attrs::new();
        attrs.insert("Label", AttrValue::text(name.to_string()));
        if let Some(p) = self.pins_map.get(name) {
            if !p.is_empty() {
                attrs.insert("pinNumber", AttrValue::text(p.clone()));
            }
        }
        let idx = self.canvas.add_element("Out", attrs, out_pos);
        let pins = self.canvas.pins(idx)?;
        let in_pos = pins[0].pos;
        self.connect(src, in_pos);
        self.out_y += 60;
        self.comb_outputs.insert(name.to_string());
        Ok(src)
    }

    fn source_pos(&mut self, name: &str) -> Result<Option<(i64, i64)>, BuilderError> {
        if let Some(s) = self.sources.get(name) {
            return Ok(Some(s.pos));
        }
        if let Some(pos) = self.comb_sources.get(name) {
            return Ok(Some(*pos));
        }
        if self.comb_exprs.contains_key(name) {
            return Ok(Some(self.build_combinatorial_source(name)?));
        }
        Ok(None)
    }

    fn constant_source(&mut self, value: bool) -> Result<(i64, i64), BuilderError> {
        if let Some(pos) = self.const_sources.get(&value) {
            return Ok(*pos);
        }
        let mut attrs = Attrs::new();
        attrs.insert("Value", AttrValue::text(if value { "1" } else { "0" }));
        let idx = self.canvas.add_element("Const", attrs, (0, self.const_y));
        let pins = self.canvas.pins(idx)?;
        let pos = pins[0].pos;
        self.const_y += 60;
        self.const_sources.insert(value, pos);
        Ok(pos)
    }

    fn variable_source(&mut self, name: &str) -> Result<Source, BuilderError> {
        if let Some(s) = self.sources.get(name) {
            return Ok(*s);
        }
        if self.comb_exprs.contains_key(name) {
            let pos = self.build_combinatorial_output(name)?;
            return Ok(Source {
                pos,
                inverted: None,
            });
        }
        Err(BuilderError::new(format!("variable {name} not found")))
    }

    fn inverted_source(&mut self, name: &str) -> Result<(i64, i64), BuilderError> {
        let src = self.variable_source(name)?;
        if let Some(inv) = src.inverted {
            return Ok(inv);
        }
        let not_pos = (100, self.inv_y);
        self.inv_y += 60;
        let attrs = Attrs::new();
        let idx = self.canvas.add_element("Not", attrs, not_pos);
        let pins = self.canvas.pins(idx)?;
        let in_pos = pin_pos(&pins, "in")?;
        let out_pos = pin_pos(&pins, "out")?;
        self.connect(src.pos, in_pos);
        if let Some(s) = self.sources.get_mut(name) {
            s.inverted = Some(out_pos);
        }
        Ok(out_pos)
    }

    fn create_gate(
        &mut self,
        name: &str,
        inputs: &[Expression],
    ) -> Result<(i64, i64), BuilderError> {
        let mut srcs = Vec::with_capacity(inputs.len());
        for e in inputs {
            srcs.push(self.build_expr(e)?);
        }
        let mut attrs = Attrs::new();
        attrs.insert("Inputs", AttrValue::text(inputs.len().max(2).to_string()));
        if self.options.wide_shapes {
            attrs.insert("wideShape", AttrValue::text("true"));
        }
        let idx = self.canvas.add_element(name, attrs, (600, self.gate_y));
        let pins = self.canvas.pins(idx)?;
        let out_pos = pin_pos(&pins, "out")?;
        for (i, src) in srcs.into_iter().enumerate() {
            let pin_name = format!("In_{}", i + 1);
            let in_pos = pin_pos(&pins, &pin_name)?;
            self.connect(src, in_pos);
        }
        let min_y = pins.iter().map(|p| p.pos.1).min().unwrap_or(0);
        let max_y = pins.iter().map(|p| p.pos.1).max().unwrap_or(0);
        self.gate_y += (max_y - min_y) + 60;
        Ok(out_pos)
    }

    fn create_not(&mut self, input: &Expression) -> Result<(i64, i64), BuilderError> {
        let src = self.build_expr(input)?;
        let attrs = Attrs::new();
        let idx = self.canvas.add_element("Not", attrs, (600, self.gate_y));
        let pins = self.canvas.pins(idx)?;
        let in_pos = pin_pos(&pins, "in")?;
        let out_pos = pin_pos(&pins, "out")?;
        self.connect(src, in_pos);
        let min_y = pins.iter().map(|p| p.pos.1).min().unwrap_or(0);
        let max_y = pins.iter().map(|p| p.pos.1).max().unwrap_or(0);
        self.gate_y += (max_y - min_y) + 60;
        Ok(out_pos)
    }

    fn build_expr(&mut self, expr: &Expression) -> Result<(i64, i64), BuilderError> {
        if self.options.use_luts && should_use_lut(expr) {
            return self.create_lut(expr);
        }
        match expr {
            Expression::Variable(name) => Ok(self.variable_source(name)?.pos),
            Expression::Constant(v) => self.constant_source(*v),
            Expression::Named { expr, .. } => self.build_expr(expr),
            Expression::Not { expr, .. } => match expr.as_ref() {
                Expression::Variable(name) => self.inverted_source(name),
                Expression::And(es) if es.len() == 1 => self.create_not(&es[0]),
                Expression::Or(es) if es.len() == 1 => self.create_not(&es[0]),
                Expression::XOr(es) if es.len() == 1 => self.create_not(&es[0]),
                Expression::And(es) => self.create_gate("NAnd", es),
                Expression::Or(es) => self.create_gate("NOr", es),
                Expression::XOr(es) => self.create_gate("XNOr", es),
                other => self.create_not(other),
            },
            Expression::And(es) => {
                if es.len() == 1 {
                    return self.build_expr(&es[0]);
                }
                self.create_gate("And", es)
            }
            Expression::Or(es) => {
                if es.len() == 1 {
                    return self.build_expr(&es[0]);
                }
                self.create_gate("Or", es)
            }
            Expression::XOr(es) => {
                if es.len() == 1 {
                    return self.build_expr(&es[0]);
                }
                self.create_gate("XOr", es)
            }
        }
    }

    fn create_lut(&mut self, expr: &Expression) -> Result<(i64, i64), BuilderError> {
        let mut vv = VariableVisitor::new();
        expr.traverse(&mut vv);
        let vars: Vec<String> = vv.into_variables().into_iter().collect();
        if vars.len() > 20 {
            return Err(BuilderError::new("too many variables for LUT"));
        }
        let size = 1usize << vars.len();
        let mut data: Vec<u64> = Vec::with_capacity(size);
        let mut cf = ContextFiller::from_vars(vars.clone());
        for i in 0..size {
            cf.set_context_to(i);
            let r = expr
                .calculate(&cf)
                .map_err(|e| BuilderError::new(e.message))?;
            data.push(u64::from(r));
        }
        if vars.len() == 1 {
            if data == [0, 1] {
                return Ok(self.variable_source(&vars[0])?.pos);
            }
            if data == [1, 0] {
                return self.inverted_source(&vars[0]);
            }
        }
        if is_xor(&data) {
            let exprs: Vec<Expression> = vars
                .iter()
                .map(|v| Expression::variable(v.clone()))
                .collect();
            return self.create_gate("XOr", &exprs);
        }
        if is_xnor(&data) {
            let exprs: Vec<Expression> = vars
                .iter()
                .map(|v| Expression::variable(v.clone()))
                .collect();
            return self.create_gate("XNOr", &exprs);
        }
        let mut srcs = Vec::with_capacity(vars.len());
        for v in &vars {
            srcs.push(self.variable_source(v)?.pos);
        }
        self.lut_number += 1;
        let mut attrs = Attrs::new();
        attrs.insert("Label", AttrValue::text(format!("L{}", self.lut_number)));
        attrs.insert("Inputs", AttrValue::text(vars.len().to_string()));
        let data_str: Vec<String> = data.iter().map(|v| v.to_string()).collect();
        attrs.insert("Data", AttrValue::text(data_str.join(",")));
        attrs.insert("Bits", AttrValue::text("1"));
        let idx = self
            .canvas
            .add_element("LookUpTable", attrs, (600, self.gate_y));
        let pins = self.canvas.pins(idx)?;
        let out_pos = pin_pos(&pins, "out")?;
        for (i, src) in srcs.into_iter().rev().enumerate() {
            let in_pos = pin_pos(&pins, &i.to_string())?;
            self.connect(src, in_pos);
        }
        let min_y = pins.iter().map(|p| p.pos.1).min().unwrap_or(0);
        let max_y = pins.iter().map(|p| p.pos.1).max().unwrap_or(0);
        self.gate_y += (max_y - min_y) + 60;
        Ok(out_pos)
    }
}

fn should_use_lut(expr: &Expression) -> bool {
    if expr.is_var_or_not_var() || expr.is_constant() {
        return false;
    }
    if let Some(ops) = expr.operands()
        && ops.iter().all(|e| e.is_var_or_not_var())
    {
        return false;
    }
    true
}

fn is_xor(data: &[u64]) -> bool {
    for (i, &v) in data.iter().enumerate() {
        if ((i.count_ones() & 1) as u64) != v {
            return false;
        }
    }
    true
}

fn is_xnor(data: &[u64]) -> bool {
    for (i, &v) in data.iter().enumerate() {
        if ((i.count_ones() & 1) as u64) == v {
            return false;
        }
    }
    true
}

/// Builds a circuit from a truth table by minimizing each result column.
pub fn build_circuit_from_truth_table(
    tt: &TruthTable,
    options: &BuilderOptions,
) -> Result<CircuitData, BuilderError> {
    let mut builder = CircuitBuilder::new();
    builder.options = options.clone();
    builder.desired_var_ordering = Some(tt.get_var_names());
    if let Some(info) = tt.model_analyzer_info() {
        builder.set_model_analyzer_info(info.clone());
    }
    let mut contained: HashSet<String> = HashSet::new();
    for i in 0..tt.result_count() {
        let name = tt.get_result_name(i).to_string();
        if !contained.insert(name.clone()) {
            continue;
        }
        let table = tt.get_result(i);
        let mut q = QuineMcCluskey::new(tt.get_var_names());
        q.fill_table_with(table)
            .map_err(|e| BuilderError::new(e.message))?;
        q.simplify_default();
        let expr = q.get_expression();
        if let Some(state_name) = sequential_var_name(&name) {
            builder.add_sequential(&state_name, expr)?;
        } else {
            builder.add_combinatorial(&name, expr)?;
        }
    }
    builder.create_circuit()
}

/// Java `ExpressionListenerJK.isSequentialVar`.
pub fn sequential_var_name(name: &str) -> Option<String> {
    if name.ends_with("n+1") {
        Some(name[..name.len() - 2].to_string())
    } else {
        name.strip_suffix("{n+1}").map(|stem| format!("{stem}n"))
    }
}

/// Serializes a [`CircuitData`] to `.dig` XML.
pub fn circuit_to_dig_xml(circuit: &CircuitData) -> String {
    let mut root = XmlElement::new("circuit");
    let mut version = XmlElement::new("version");
    version
        .children
        .push(XmlNode::Text(circuit.version.clone()));
    root.children.push(XmlNode::Element(version));
    root.children
        .push(XmlNode::Element(XmlElement::new("attributes")));

    let mut visual = XmlElement::new("visualElements");
    for el in &circuit.elements {
        let mut ve = XmlElement::new("visualElement");
        let mut name = XmlElement::new("elementName");
        name.children.push(XmlNode::Text(el.element_name.clone()));
        ve.children.push(XmlNode::Element(name));
        let mut attrs = XmlElement::new("elementAttributes");
        for (k, v) in el.attributes.iter() {
            let mut entry = XmlElement::new("entry");
            let mut key = XmlElement::new("string");
            key.children.push(XmlNode::Text(k.clone()));
            entry.children.push(XmlNode::Element(key));
            entry.children.push(XmlNode::Element(attr_value_xml(k, v)));
            attrs.children.push(XmlNode::Element(entry));
        }
        ve.children.push(XmlNode::Element(attrs));
        let mut pos = XmlElement::new("pos");
        pos.attrs.push(("x".to_string(), el.pos.0.to_string()));
        pos.attrs.push(("y".to_string(), el.pos.1.to_string()));
        ve.children.push(XmlNode::Element(pos));
        visual.children.push(XmlNode::Element(ve));
    }
    root.children.push(XmlNode::Element(visual));

    let mut wires = XmlElement::new("wires");
    for w in &circuit.wires {
        let mut wire = XmlElement::new("wire");
        let mut p1 = XmlElement::new("p1");
        p1.attrs.push(("x".to_string(), w.p1.0.to_string()));
        p1.attrs.push(("y".to_string(), w.p1.1.to_string()));
        let mut p2 = XmlElement::new("p2");
        p2.attrs.push(("x".to_string(), w.p2.0.to_string()));
        p2.attrs.push(("y".to_string(), w.p2.1.to_string()));
        wire.children.push(XmlNode::Element(p1));
        wire.children.push(XmlNode::Element(p2));
        wires.children.push(XmlNode::Element(wire));
    }
    root.children.push(XmlNode::Element(wires));
    write_xml(&root)
}

fn attr_value_xml(key: &str, value: &AttrValue) -> XmlElement {
    match value {
        AttrValue::Tagged {
            tag,
            attrs,
            children,
            text,
        } => {
            let mut e = XmlElement::new(tag.clone());
            e.attrs = attrs.clone();
            for c in children {
                e.children.push(XmlNode::Element(attr_value_xml("", c)));
            }
            if !text.is_empty() {
                e.children.push(XmlNode::Text(text.clone()));
            }
            e
        }
        AttrValue::Text(s) => {
            let tag = match key {
                "Bits" | "Inputs" | "Selector Bits" | "Width" | "Frequency" | "AddrBits" => "int",
                "Value" | "Default" => "long",
                "runRealTime" | "withEnable" | "wideShape" | "isHighZ" | "valueIsProbe" => {
                    "boolean"
                }
                "Data" => "data",
                "inverterConfig" => "inverterConfig",
                "rotation" => "rotation",
                _ => "string",
            };
            let mut e = XmlElement::new(tag);
            if tag == "rotation" {
                e.attrs.push(("rotation".to_string(), s.clone()));
            } else if tag == "inverterConfig" {
                let mut child = XmlElement::new("string");
                child.children.push(XmlNode::Text(s.clone()));
                e.children.push(XmlNode::Element(child));
            } else {
                e.children.push(XmlNode::Text(s.clone()));
            }
            e
        }
    }
}
