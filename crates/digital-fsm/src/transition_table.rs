//! State transition table generator (port of `TransitionTableCreator`).
//!
//! The generated [`TruthTable`] has the state variables `Z_{bits-1}^n` …
//! `Z_0^n` first, followed by the sorted input variables used in transition
//! conditions. Result columns are the next-state bits `Z_{bits-1}^{n+1}` …
//! `Z_0^{n+1}` followed by the sorted output names. Unconditional transitions
//! are filled first and conditional transitions overwrite them, matching the
//! Java "unconditional transition only if no condition matches" semantics.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::error::FsmError;
use crate::expr::Expr;
use crate::model::{CircuitRepresentation, Fsm, State, Transition};
use crate::truth_table::{ModelAnalyserInfo, SignalInfo, TruthTable};
use crate::value_parser::ValueParser;

pub struct TransitionTableCreator<'a> {
    fsm: &'a Fsm,
    state_signal_name: Option<String>,
}

impl<'a> TransitionTableCreator<'a> {
    pub fn new(fsm: &'a Fsm, state_signal_name: Option<&str>) -> Self {
        TransitionTableCreator {
            fsm,
            state_signal_name: state_signal_name.map(|s| s.to_string()),
        }
    }

    /// Creates the truth table without attaching a `CircuitRepresentation`.
    pub fn create(&self) -> Result<TruthTable, FsmError> {
        Ok(self.create_with_representation()?.0)
    }

    /// Creates the truth table and the representation used to highlight the
    /// active state/transition while the circuit is running.
    pub fn create_with_representation(
        &self,
    ) -> Result<(TruthTable, CircuitRepresentation), FsmError> {
        let states = &self.fsm.states;
        let transitions = &self.fsm.transitions;
        let init_state = self.fsm.get_init_state()?;

        let mut model_info = ModelAnalyserInfo::new();
        model_info.set_state_signal_name(self.state_signal_name.clone());

        let mut state_values: Vec<BTreeMap<String, u8>> = Vec::with_capacity(states.len());
        for s in states {
            state_values.push(ValueParser::new(&s.values).parse_with_info(&mut model_info)?);
        }
        let mut trans_values: Vec<BTreeMap<String, u8>> = Vec::with_capacity(transitions.len());
        for t in transitions {
            trans_values.push(ValueParser::new(&t.values).parse_with_info(&mut model_info)?);
        }

        let state_bits = get_state_var_bits(states)?;
        let mut cr = CircuitRepresentation::new();
        cr.set_state_var_bits(state_bits);

        let mut vars: Vec<String> = Vec::new();
        let mut mai_names: Vec<String> = Vec::new();
        for i in (0..state_bits).rev() {
            let var = format!("Z_{i}^n");
            mai_names.insert(0, var.clone());
            vars.push(var.clone());
            let init_val = ((init_state as u32) >> i) & 1 != 0;
            model_info.set_sequential_init_value(&var, if init_val { 1 } else { 0 });
        }

        let mut truth_table = TruthTable::new(vars);

        for i in (0..state_bits).rev() {
            truth_table.add_result(&format!("Z_{i}^{{n+1}}"));
        }

        let mut results: BTreeSet<String> = BTreeSet::new();
        for values in &state_values {
            results.extend(values.keys().cloned());
        }
        for values in &trans_values {
            results.extend(values.keys().cloned());
        }
        let mut output_signals: Vec<SignalInfo> = Vec::new();
        for name in &results {
            truth_table.add_result(name);
            output_signals.push(SignalInfo::new(name));
        }

        truth_table.modify_values(|_| 2);

        for (idx, s) in states.iter().enumerate() {
            let row = state_row(s)?;
            cr.add_state(row as i32, idx);
            for (offset, name) in results.iter().enumerate() {
                let col = state_bits as usize * 2 + offset;
                let def = if s.default_dc { 2 } else { 0 };
                let val = state_values[idx].get(name).copied().unwrap_or(def);
                truth_table.set_value(row, col, val);
            }
        }

        for s in states {
            let row = state_row(s)?;
            let mut c = state_bits as usize * 2;
            let mut m = row;
            for _ in 0..state_bits {
                c -= 1;
                let a_value = if s.default_dc { 2 } else { (m & 1) as u8 };
                truth_table.set_value(row, c, a_value);
                m >>= 1;
            }
        }

        let mut condition_exprs: Vec<Option<Expr>> = Vec::with_capacity(transitions.len());
        let mut in_vars_set: BTreeSet<String> = BTreeSet::new();
        for t in transitions {
            let expr = t.condition_expression()?;
            if let Some(e) = &expr {
                in_vars_set.extend(e.variables());
            }
            condition_exprs.push(expr);
        }
        let in_vars: Vec<String> = in_vars_set.into_iter().collect();
        let mut input_signals: Vec<SignalInfo> = Vec::new();
        for v in &in_vars {
            truth_table.add_variable(v);
            input_signals.push(SignalInfo::new(v));
            mai_names.push(v.clone());
        }

        let rows_per_state = 1usize << in_vars.len();
        let mut transition_set = vec![false; truth_table.rows()];

        for (ti, t) in transitions.iter().enumerate() {
            if condition_exprs[ti].is_none() {
                fill_in_transition(
                    ti,
                    t,
                    None,
                    states,
                    &trans_values[ti],
                    &results,
                    &in_vars,
                    rows_per_state,
                    state_bits,
                    &mut truth_table,
                    &mut transition_set,
                    &mut cr,
                    self.fsm,
                )?;
            }
        }

        transition_set = vec![false; truth_table.rows()];
        for (ti, t) in transitions.iter().enumerate() {
            if let Some(expr) = &condition_exprs[ti] {
                fill_in_transition(
                    ti,
                    t,
                    Some(expr),
                    states,
                    &trans_values[ti],
                    &results,
                    &in_vars,
                    rows_per_state,
                    state_bits,
                    &mut truth_table,
                    &mut transition_set,
                    &mut cr,
                    self.fsm,
                )?;
            }
        }

        model_info.set_in_out(input_signals, output_signals);
        model_info.set_state_signal_bit_names(mai_names);
        truth_table.model_analyser_info = Some(model_info);
        Ok((truth_table, cr))
    }
}

fn state_row(s: &State) -> Result<usize, FsmError> {
    if s.number < 0 {
        return Err(FsmError::Expression(format!(
            "State number {} is negative!",
            s.number
        )));
    }
    Ok(s.number as usize)
}

fn get_state_var_bits(states: &[State]) -> Result<u32, FsmError> {
    let mut numbers: HashSet<i32> = HashSet::new();
    let mut max_number = 0i32;
    for s in states {
        let n = s.number;
        if n > max_number {
            max_number = n;
        }
        if !numbers.insert(n) {
            return Err(FsmError::DuplicateStateNumber(n));
        }
    }
    let mut n = 1u32;
    while (1u64 << n) <= max_number as u64 {
        n += 1;
    }
    Ok(n)
}

#[allow(clippy::too_many_arguments)]
fn fill_in_transition(
    ti: usize,
    t: &Transition,
    condition: Option<&Expr>,
    states: &[State],
    trans_values: &BTreeMap<String, u8>,
    results: &BTreeSet<String>,
    in_vars: &[String],
    rows_per_state: usize,
    state_bits: u32,
    truth_table: &mut TruthTable,
    transition_set: &mut [bool],
    cr: &mut CircuitRepresentation,
    fsm: &Fsm,
) -> Result<(), FsmError> {
    let start_state = state_row(&states[t.from])?;
    let start_row = start_state * rows_per_state;
    let target_state = state_row(&states[t.to])?;

    for r in 0..rows_per_state {
        let mut trans_val = 0i32;
        let mut trans_val_mask = 1i32;
        let mut m = if in_vars.is_empty() {
            0usize
        } else {
            1usize << (in_vars.len() - 1)
        };
        let mut ctx: HashMap<String, bool> = HashMap::with_capacity(in_vars.len());
        for v in in_vars {
            let b = (r & m) != 0;
            ctx.insert(v.clone(), b);
            if b {
                trans_val |= trans_val_mask;
            }
            m >>= 1;
            trans_val_mask <<= 1;
        }

        let active = match condition {
            None => true,
            Some(expr) => expr.calculate(&ctx)?,
        };
        if !active {
            continue;
        }

        let n = start_state as i32 | (trans_val << state_bits);
        cr.add_transition(n, ti);

        let mut col = state_bits as usize * 2 + in_vars.len();
        let row = start_row + r;

        if transition_set[row] {
            return Err(FsmError::NotDeterministic(fsm.transition_display(ti)));
        }
        transition_set[row] = true;

        let mut mask = target_state;
        for _ in 0..state_bits {
            col -= 1;
            truth_table.set_value(row, col, (mask & 1) as u8);
            mask >>= 1;
        }

        if !trans_values.is_empty() {
            for (offset, name) in results.iter().enumerate() {
                let col = state_bits as usize * 2 + in_vars.len() + offset;
                if let Some(val) = trans_values.get(name) {
                    truth_table.set_value(row, col, *val);
                }
            }
        }
    }
    Ok(())
}
