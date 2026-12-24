//! Truth table data structure produced by `TransitionTableCreator`.
//!
//! Mirrors `de.neemann.digital.analyse.TruthTable` and `ModelAnalyserInfo`
//! closely enough for `digital-analysis` / the GUI to consume the table and
//! generate circuits. Values are `0`, `1` or `2` (don't care).

use std::collections::BTreeMap;
use std::fmt;

use crate::error::FsmError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalInfo {
    pub name: String,
    pub pin_number: Option<String>,
}

impl SignalInfo {
    pub fn new(name: impl Into<String>) -> Self {
        SignalInfo {
            name: name.into(),
            pin_number: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusInfo {
    pub bus_name: String,
    pub signal_names: Vec<String>,
}

impl BusInfo {
    pub fn new(bus_name: impl Into<String>, signal_names: Vec<String>) -> Self {
        BusInfo {
            bus_name: bus_name.into(),
            signal_names,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelAnalyserInfo {
    pub clock_pin: Option<String>,
    pub sequential: bool,
    pub input_buses: Vec<BusInfo>,
    pub output_buses: Vec<BusInfo>,
    pub init_values: BTreeMap<String, i64>,
    pub inputs: Vec<SignalInfo>,
    pub outputs: Vec<SignalInfo>,
    pub state_signal_name: Option<String>,
    pub state_signal_bit_names: Option<Vec<String>>,
}

impl ModelAnalyserInfo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_in_out(&mut self, inputs: Vec<SignalInfo>, outputs: Vec<SignalInfo>) {
        self.inputs = inputs;
        self.outputs = outputs;
    }

    pub fn add_input_bus(&mut self, name: &str, names: Vec<String>) {
        if !self.input_buses.iter().any(|b| b.bus_name == name) {
            self.input_buses.push(BusInfo::new(name, names));
        }
    }

    pub fn add_output_bus(&mut self, name: &str, names: Vec<String>) {
        if !self.output_buses.iter().any(|b| b.bus_name == name) {
            self.output_buses.push(BusInfo::new(name, names));
        }
    }

    pub fn set_sequential_init_value(&mut self, name: &str, value: i64) {
        self.init_values.insert(name.to_string(), value);
    }

    pub fn sequential_init_value(&self, name: &str) -> i64 {
        self.init_values.get(name).copied().unwrap_or(0)
    }

    pub fn set_state_signal_name(&mut self, name: Option<String>) {
        self.state_signal_name = name;
    }

    pub fn state_signal_name(&self) -> Option<&str> {
        self.state_signal_name.as_deref()
    }

    pub fn set_state_signal_bit_names(&mut self, names: Vec<String>) {
        self.state_signal_bit_names = Some(names);
    }

    pub fn state_signal_bit_names(&self) -> Option<&[String]> {
        self.state_signal_bit_names.as_deref()
    }

    /// Pins assigned to inputs/outputs (only signals carrying a pin number).
    pub fn pins(&self) -> BTreeMap<String, String> {
        let mut pins = BTreeMap::new();
        for s in self.inputs.iter().chain(self.outputs.iter()) {
            if let Some(p) = &s.pin_number
                && !p.is_empty()
            {
                pins.insert(s.name.clone(), p.clone());
            }
        }
        pins
    }

    pub fn clock_pin_int(&self) -> i32 {
        self.clock_pin
            .as_deref()
            .and_then(|p| p.parse::<i32>().ok())
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultColumn {
    pub name: String,
    pub values: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TruthTable {
    pub vars: Vec<String>,
    pub results: Vec<ResultColumn>,
    pub model_analyser_info: Option<ModelAnalyserInfo>,
}

impl TruthTable {
    pub fn new(vars: Vec<String>) -> Self {
        TruthTable {
            vars,
            results: Vec::new(),
            model_analyser_info: None,
        }
    }

    pub fn rows(&self) -> usize {
        1usize << self.vars.len()
    }

    pub fn cols(&self) -> usize {
        self.vars.len() + self.results.len()
    }

    pub fn result_count(&self) -> usize {
        self.results.len()
    }

    pub fn result(&self, index: usize) -> &[u8] {
        &self.results[index].values
    }

    pub fn result_mut(&mut self, index: usize) -> &mut [u8] {
        &mut self.results[index].values
    }

    pub fn result_name(&self, index: usize) -> &str {
        &self.results[index].name
    }

    pub fn result_by_name(&self, name: &str) -> Option<&[u8]> {
        self.results
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.values.as_slice())
    }

    pub fn add_result(&mut self, name: &str) {
        let rows = self.rows();
        self.results.push(ResultColumn {
            name: name.to_string(),
            values: vec![0; rows],
        });
    }

    pub fn add_variable(&mut self, name: &str) {
        self.vars.push(name.to_string());
        for r in &mut self.results {
            let mut doubled = Vec::with_capacity(r.values.len() * 2);
            for v in &r.values {
                doubled.push(*v);
                doubled.push(*v);
            }
            r.values = doubled;
        }
    }

    pub fn modify_values(&mut self, f: impl Fn(u8) -> u8) {
        for r in &mut self.results {
            for v in &mut r.values {
                *v = f(*v);
            }
        }
    }

    pub fn set_value(&mut self, row: usize, col: usize, value: u8) {
        if col >= self.vars.len() {
            let idx = col - self.vars.len();
            if let Some(r) = self.results.get_mut(idx)
                && let Some(v) = r.values.get_mut(row)
            {
                *v = value;
            }
        }
    }

    pub fn get_value(&self, row: usize, col: usize) -> u8 {
        if col < self.vars.len() {
            let bit = self.vars.len() - 1 - col;
            ((row >> bit) & 1) as u8
        } else {
            self.results[col - self.vars.len()].values[row]
        }
    }

    pub fn column_name(&self, col: usize) -> &str {
        if col < self.vars.len() {
            &self.vars[col]
        } else {
            &self.results[col - self.vars.len()].name
        }
    }

    pub fn set_column_name(&mut self, col: usize, name: &str) {
        if col < self.vars.len() {
            self.vars[col] = name.to_string();
        } else {
            self.results[col - self.vars.len()].name = name.to_string();
        }
    }

    pub fn remove_result(&mut self, index: usize) {
        self.results.remove(index);
    }

    pub fn is_editable(&self, col: usize) -> bool {
        col >= self.vars.len()
    }

    /// Java `TruthTable.getByContext`: evaluates a result column for a context.
    pub fn get_by_context(
        &self,
        result: usize,
        ctx: &std::collections::HashMap<String, bool>,
    ) -> Result<u8, FsmError> {
        let mut index = 0usize;
        for v in &self.vars {
            index <<= 1;
            let b = ctx
                .get(v)
                .ok_or_else(|| FsmError::Expression(format!("Variable {v} not found!")))?;
            if *b {
                index |= 1;
            }
        }
        Ok(self.results[result].values[index])
    }

    pub fn set_by_context(
        &mut self,
        result: usize,
        ctx: &std::collections::HashMap<String, bool>,
        value: u8,
    ) -> Result<(), FsmError> {
        let mut index = 0usize;
        for v in &self.vars {
            index <<= 1;
            let b = ctx
                .get(v)
                .ok_or_else(|| FsmError::Expression(format!("Variable {v} not found!")))?;
            if *b {
                index |= 1;
            }
        }
        self.results[result].values[index] = value;
        Ok(())
    }
}

impl fmt::Display for TruthTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for v in &self.vars {
            write!(f, "{v}\t")?;
        }
        for r in &self.results {
            write!(f, "{}\t", r.name)?;
        }
        if self.rows() <= 256 {
            f.write_str("\n")?;
            for row in 0..self.rows() {
                for col in 0..self.vars.len() {
                    if self.get_value(row, col) != 0 {
                        f.write_str("1\t")?;
                    } else {
                        f.write_str("0\t")?;
                    }
                }
                for r in &self.results {
                    match r.values[row] {
                        1 => f.write_str("1\t")?,
                        0 => f.write_str("0\t")?,
                        _ => f.write_str("x\t")?,
                    }
                }
                f.write_str("\n")?;
            }
        }
        Ok(())
    }
}
