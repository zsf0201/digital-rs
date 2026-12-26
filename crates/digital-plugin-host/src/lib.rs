//! digital-plugin-host — WASM plugin host for Digital-RS.
//!
//! Replaces the Java component jar mechanism (DEVIATION-01) with a sandboxed
//! WebAssembly plugin ABI:
//!
//! - [`manifest`]: `plugin.toml` (name, version, author, ABI version and
//!   capability declarations);
//! - [`abi`]: ABI 1 types (pins, evaluation callback, HDL templates);
//! - [`runtime`]: pure-Rust `wasmi` sandbox with fuel/epoch timeouts, a
//!   linear-memory limit and SHA-256 hashing;
//! - [`registry`]: install / enable / disable / uninstall, capability grants
//!   and hot reload;
//! - [`node`]: adapter that lets plugin elements participate in
//!   `digital-core` simulations.

pub mod abi;
pub mod error;
pub mod examples;
pub mod manifest;
pub mod node;
pub mod registry;
pub mod runtime;

pub use abi::{
    ABI_VERSION, ElementSpec, EvalRequest, EvalResponse, HdlKind, HdlTemplate, PinDirection,
    PinSpec,
};
pub use error::{PluginError, PluginResult, TimeoutKind};
pub use examples::{AND_GATE, COUNTER, EXAMPLES, ExamplePlugin, example};
pub use manifest::{
    Capability, CapabilitySet, ManifestError, PluginManifest, load_manifest, parse_manifest,
};
pub use node::PluginNode;
pub use registry::{PluginHandle, PluginInfo, PluginRegistry};
pub use runtime::{
    DEFAULT_FUEL, DEFAULT_MEMORY_LIMIT_BYTES, DEFAULT_TIMEOUT_MS, LoadedPlugin, PluginInstance,
    RuntimeConfig, sha256_hex,
};
