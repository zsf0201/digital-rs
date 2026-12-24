//! Additional model information (`ModelAnalyserInfo`).

use std::collections::{BTreeMap, HashMap};

/// A bus made of individual truth-table signals (`ModelAnalyserInfo.Bus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bus {
    pub name: String,
    /// Signal names in LSB-first order (as produced by the original).
    pub signals: Vec<String>,
}

impl Bus {
    pub fn new(name: impl Into<String>, signals: Vec<String>) -> Self {
        Bus {
            name: name.into(),
            signals,
        }
    }
}

/// Additional information obtained from the analysed model.
#[derive(Clone, Debug, Default)]
pub struct ModelAnalyserInfo {
    clock_pin: Option<String>,
    input_bus_list: Vec<Bus>,
    output_bus_list: Vec<Bus>,
    init_value_map: HashMap<String, i64>,
    is_sequential: bool,
    pins: Option<BTreeMap<String, String>>,
    inputs: Vec<(String, Option<String>)>,
    outputs: Vec<(String, Option<String>)>,
    pins_without_number: Option<Vec<String>>,
    state_signal_name: Option<String>,
    state_signal_bit_names: Option<Vec<String>>,
}

impl ModelAnalyserInfo {
    pub fn new(clock_pin: Option<String>, is_sequential: bool) -> Self {
        ModelAnalyserInfo {
            clock_pin,
            is_sequential,
            ..Default::default()
        }
    }

    pub fn set_in_out(
        &mut self,
        inputs: Vec<(String, Option<String>)>,
        outputs: Vec<(String, Option<String>)>,
    ) {
        self.inputs = inputs;
        self.outputs = outputs;
        self.pins = None;
        self.pins_without_number = None;
    }

    pub fn pins(&mut self) -> &BTreeMap<String, String> {
        if self.pins.is_none() {
            let mut map = BTreeMap::new();
            for (name, pin) in self.inputs.iter().chain(self.outputs.iter()) {
                if let Some(p) = pin {
                    if !p.is_empty() {
                        map.insert(name.clone(), p.clone());
                    }
                }
            }
            self.pins = Some(map);
        }
        self.pins.as_ref().unwrap()
    }

    pub fn pins_without_number(&mut self) -> &Vec<String> {
        if self.pins_without_number.is_none() {
            let mut list = Vec::new();
            for (name, pin) in self.inputs.iter().chain(self.outputs.iter()) {
                if pin.as_deref().map(|p| p.is_empty()).unwrap_or(true) {
                    list.push(name.clone());
                }
            }
            self.pins_without_number = Some(list);
        }
        self.pins_without_number.as_ref().unwrap()
    }

    pub fn clock_pin(&self) -> Option<&str> {
        self.clock_pin.as_deref()
    }

    pub fn clock_pin_int(&self) -> i32 {
        match &self.clock_pin {
            Some(s) if !s.is_empty() => s.trim().parse::<i32>().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn add_input_bus(&mut self, name: &str, names: Vec<String>) {
        if self.input_bus_list.iter().any(|b| b.name == name) {
            return;
        }
        self.input_bus_list.push(Bus::new(name, names));
    }

    pub fn add_output_bus(&mut self, name: &str, names: Vec<String>) {
        if self.output_bus_list.iter().any(|b| b.name == name) {
            return;
        }
        self.output_bus_list.push(Bus::new(name, names));
    }

    pub fn input_bus_list(&self) -> &[Bus] {
        &self.input_bus_list
    }

    pub fn output_bus_list(&self) -> &[Bus] {
        &self.output_bus_list
    }

    pub fn is_sequential(&self) -> bool {
        self.is_sequential
    }

    pub fn get_sequential_init_value(&self, name: &str) -> i64 {
        self.init_value_map.get(name).copied().unwrap_or(0)
    }

    pub fn set_sequential_init_value(&mut self, name: &str, value: i64) {
        self.init_value_map.insert(name.to_string(), value);
    }

    pub fn state_signal_name(&self) -> Option<&str> {
        self.state_signal_name.as_deref()
    }

    pub fn set_state_signal_name(&mut self, name: Option<String>) {
        self.state_signal_name = name;
    }

    pub fn state_signal_bit_names(&self) -> Option<&Vec<String>> {
        self.state_signal_bit_names.as_ref()
    }

    pub fn set_state_signal_bit_names(&mut self, names: Vec<String>) {
        self.state_signal_bit_names = Some(names);
    }
}
