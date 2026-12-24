//! Error types of the plugin host.

use crate::manifest::{Capability, ManifestError};
use std::fmt;

/// Which timeout mechanism aborted a plugin call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeoutKind {
    /// Deterministic instruction budget (wasmi fuel) was exhausted.
    Fuel,
    /// Wall-clock deadline (epoch) was reached at a call boundary.
    Epoch,
}

impl fmt::Display for TimeoutKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimeoutKind::Fuel => f.write_str("fuel"),
            TimeoutKind::Epoch => f.write_str("epoch"),
        }
    }
}

/// All errors produced by loading, validating or running a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginError {
    Manifest(ManifestError),
    AbiMismatch { expected: u32, found: u32 },
    CapabilityDenied { capability: Capability },
    UnknownImport { module: String, name: String },
    InvalidModule(String),
    InvalidAbi(String),
    MissingExport(String),
    InvalidPins(String),
    EvalFailed(i32),
    Timeout(TimeoutKind),
    MemoryLimit { limit: usize, message: String },
    Trap(String),
    HdlUnsupported,
    Io(String),
    NotFound(String),
    AlreadyInstalled(String),
    Disabled(String),
    InvalidArgument(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginError::Manifest(e) => write!(f, "{e}"),
            PluginError::AbiMismatch { expected, found } => write!(
                f,
                "plugin ABI mismatch: host expects ABI {expected}, plugin reports ABI {found}"
            ),
            PluginError::CapabilityDenied { capability } => write!(
                f,
                "plugin requires capability `{capability}` which has not been granted"
            ),
            PluginError::UnknownImport { module, name } => {
                write!(f, "plugin import `{module}.{name}` is not allowed by ABI 1")
            }
            PluginError::InvalidModule(message) => write!(f, "invalid wasm module: {message}"),
            PluginError::InvalidAbi(message) => write!(f, "invalid ABI 1 export: {message}"),
            PluginError::MissingExport(name) => {
                write!(f, "plugin is missing required export `{name}`")
            }
            PluginError::InvalidPins(message) => write!(f, "invalid pin description: {message}"),
            PluginError::EvalFailed(code) => write!(f, "plugin evaluation failed with code {code}"),
            PluginError::Timeout(kind) => write!(f, "plugin execution timed out ({kind})"),
            PluginError::MemoryLimit { limit, message } => {
                write!(
                    f,
                    "plugin exceeded memory limit of {limit} bytes: {message}"
                )
            }
            PluginError::Trap(message) => write!(f, "plugin trapped: {message}"),
            PluginError::HdlUnsupported => {
                f.write_str("plugin does not provide an HDL template for this language")
            }
            PluginError::Io(message) => write!(f, "plugin I/O error: {message}"),
            PluginError::NotFound(id) => write!(f, "plugin `{id}` is not installed"),
            PluginError::AlreadyInstalled(id) => write!(f, "plugin `{id}` is already installed"),
            PluginError::Disabled(id) => write!(f, "plugin `{id}` is disabled"),
            PluginError::InvalidArgument(message) => write!(f, "invalid argument: {message}"),
        }
    }
}

impl std::error::Error for PluginError {}

impl From<ManifestError> for PluginError {
    fn from(value: ManifestError) -> Self {
        PluginError::Manifest(value)
    }
}

pub type PluginResult<T> = Result<T, PluginError>;
