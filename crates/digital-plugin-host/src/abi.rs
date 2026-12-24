//! ABI 1 types shared between the host and WASM plugins.
//!
//! A plugin exports a single element description as JSON through
//! `digital_pins`, evaluates it through `digital_eval` and may provide HDL
//! templates through `digital_hdl_template`.  All multi-byte values in linear
//! memory are little-endian.

use crate::error::PluginError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use crate::manifest::ABI_VERSION;

/// Required and optional export names of ABI 1.
pub const EXPORT_ABI_VERSION: &str = "digital_abi_version";
pub const EXPORT_ALLOC: &str = "digital_alloc";
pub const EXPORT_PINS: &str = "digital_pins";
pub const EXPORT_EVAL: &str = "digital_eval";
pub const EXPORT_HDL_TEMPLATE: &str = "digital_hdl_template";
pub const EXPORT_MEMORY: &str = "memory";

/// `digital_hdl_template` return value: the plugin has no template for the
/// requested language.
pub const HDL_UNSUPPORTED: i32 = -1;
/// `digital_hdl_template` return value: the supplied buffer is too small.
pub const HDL_BUFFER_TOO_SMALL: i32 = -2;

/// Maximum number of pins accepted in one element description.
pub const MAX_PINS: usize = 64;
/// Maximum bit width of a single pin.
pub const MAX_PIN_BITS: u32 = 64;

/// Direction of a pin in the host's element model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PinDirection {
    Input,
    Output,
    InOut,
}

impl PinDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            PinDirection::Input => "in",
            PinDirection::Output => "out",
            PinDirection::InOut => "inout",
        }
    }
}

/// One pin of a plugin element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinSpec {
    pub name: String,
    pub bits: u32,
}

impl PinSpec {
    pub fn new(name: impl Into<String>, bits: u32) -> Self {
        Self {
            name: name.into(),
            bits,
        }
    }
}

/// Element description returned by `digital_pins` (JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementSpec {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<PinSpec>,
    #[serde(default)]
    pub outputs: Vec<PinSpec>,
}

impl ElementSpec {
    pub fn new(name: impl Into<String>, inputs: Vec<PinSpec>, outputs: Vec<PinSpec>) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            inputs,
            outputs,
        }
    }

    pub fn input_count(&self) -> usize {
        self.inputs.len()
    }

    pub fn output_count(&self) -> usize {
        self.outputs.len()
    }

    pub fn all_pins(&self) -> Vec<(PinDirection, &PinSpec)> {
        let mut pins = Vec::with_capacity(self.inputs.len() + self.outputs.len());
        for pin in &self.inputs {
            pins.push((PinDirection::Input, pin));
        }
        for pin in &self.outputs {
            pins.push((PinDirection::Output, pin));
        }
        pins
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        if self.name.trim().is_empty() {
            return Err(PluginError::InvalidPins(
                "element name must not be empty".into(),
            ));
        }
        if self.name.len() > 128 {
            return Err(PluginError::InvalidPins(
                "element name must be at most 128 characters".into(),
            ));
        }
        let total = self.inputs.len() + self.outputs.len();
        if total == 0 {
            return Err(PluginError::InvalidPins(
                "element must declare at least one pin".into(),
            ));
        }
        if total > MAX_PINS {
            return Err(PluginError::InvalidPins(format!(
                "element declares {total} pins, maximum is {MAX_PINS}"
            )));
        }
        let mut names = BTreeSet::new();
        for (direction, pin) in self.all_pins() {
            if pin.name.trim().is_empty() {
                return Err(PluginError::InvalidPins(format!(
                    "{} pin name must not be empty",
                    direction.as_str()
                )));
            }
            if pin.name.len() > 128 {
                return Err(PluginError::InvalidPins(format!(
                    "pin `{}` name is too long",
                    pin.name
                )));
            }
            if pin.bits == 0 || pin.bits > MAX_PIN_BITS {
                return Err(PluginError::InvalidPins(format!(
                    "pin `{}` has invalid width {} (expected 1..={MAX_PIN_BITS})",
                    pin.name, pin.bits
                )));
            }
            if !names.insert(pin.name.clone()) {
                return Err(PluginError::InvalidPins(format!(
                    "duplicate pin name `{}`",
                    pin.name
                )));
            }
        }
        Ok(())
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, PluginError> {
        let spec: ElementSpec = serde_json::from_slice(bytes)
            .map_err(|e| PluginError::InvalidPins(format!("invalid JSON: {e}")))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// HDL language selector for `digital_hdl_template`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HdlKind {
    Vhdl,
    Verilog,
}

impl HdlKind {
    pub fn code(self) -> i32 {
        match self {
            HdlKind::Vhdl => 0,
            HdlKind::Verilog => 1,
        }
    }

    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(HdlKind::Vhdl),
            1 => Some(HdlKind::Verilog),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            HdlKind::Vhdl => "VHDL",
            HdlKind::Verilog => "Verilog",
        }
    }
}

/// HDL template returned by a plugin.  The template text may contain
/// HGS-compatible `<? ... ?>` / `<?= ... ?>` blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdlTemplate {
    pub kind: HdlKind,
    pub template: String,
}

impl HdlTemplate {
    pub fn new(kind: HdlKind, template: impl Into<String>) -> Self {
        Self {
            kind,
            template: template.into(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.template.is_empty()
    }
}

/// Input values passed to `digital_eval` (one `u64` per input pin).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvalRequest {
    pub inputs: Vec<u64>,
}

impl EvalRequest {
    pub fn new(inputs: Vec<u64>) -> Self {
        Self { inputs }
    }
}

/// Output values returned by `digital_eval` (one `u64` per output pin).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvalResponse {
    pub outputs: Vec<u64>,
}

impl EvalResponse {
    pub fn new(outputs: Vec<u64>) -> Self {
        Self { outputs }
    }
}
