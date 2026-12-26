//! Official example plugins shipped as WAT sources.
//!
//! Each example is a complete plugin directory: a `plugin.toml` manifest and
//! a `plugin.wat` module implementing ABI 1.  The WAT sources are compiled by
//! the tests and by `cargo run -p digital-plugin-host --example build_plugins`
//! (the `wat` crate is a dev-dependency, so the host itself stays free of a
//! WAT compiler).

/// One official example plugin.
#[derive(Clone, Copy, Debug)]
pub struct ExamplePlugin {
    /// Stable directory / registry id.
    pub id: &'static str,
    /// Display name from the manifest.
    pub name: &'static str,
    /// `plugin.toml` source.
    pub manifest_toml: &'static str,
    /// WAT module source implementing ABI 1.
    pub wat: &'static str,
}

/// 2-input AND gate with VHDL and Verilog HDL templates.
pub const AND_GATE: ExamplePlugin = ExamplePlugin {
    id: "and-gate",
    name: "AND Gate",
    manifest_toml: include_str!("../plugins/and_gate/plugin.toml"),
    wat: include_str!("../plugins/and_gate/plugin.wat"),
};

/// 8-bit synchronous counter with enable and reset (stateful, no HDL template).
pub const COUNTER: ExamplePlugin = ExamplePlugin {
    id: "counter",
    name: "Counter",
    manifest_toml: include_str!("../plugins/counter/plugin.toml"),
    wat: include_str!("../plugins/counter/plugin.wat"),
};

/// All official example plugins.
pub const EXAMPLES: &[ExamplePlugin] = &[AND_GATE, COUNTER];

/// Looks up an official example by its id.
pub fn example(id: &str) -> Option<&'static ExamplePlugin> {
    EXAMPLES.iter().find(|e| e.id == id)
}
