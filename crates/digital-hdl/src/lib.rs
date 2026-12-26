//! HDL export, external HDL components and toolchain configuration
//! (port of `de.neemann.digital.hdl.*`, `core.extern.*`, `toolchain.*`).
//!
//! Main entry points:
//! * [`export_vhdl`] / [`export_verilog`] generate HDL source for a circuit.
//! * [`write_vhdl`] / [`write_verilog`] write the HDL file plus test benches.
//! * [`external`] parses external component ports, checks code consistency and
//!   runs GHDL / Icarus Verilog / generic processes via the stdio protocol.
//! * [`toolchain`] loads `.config` toolchain files and creates their files.

pub mod external;
pub mod model;
pub mod printer;
pub mod template;
mod templates_gen;
pub mod toolchain;
pub mod verilog;
pub mod vhdl;

use std::fmt;

/// Error returned by HDL export / external toolchain operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdlError(pub String);

impl HdlError {
    pub fn new(message: impl Into<String>) -> Self {
        HdlError(message.into())
    }
}

impl fmt::Display for HdlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HdlError {}

pub use external::{
    ApplicationType, ExternalSpec, Port, PortDefinition, StdIoInterface, create_verilog,
    create_vhdl, ensure_consistency, external_pins, start_external_from_attrs,
    start_process_with_timeout,
};
pub use model::{
    ClockIntegrator, ClockIntegratorGeneric, Direction, Expr, HDLCircuit, HDLModel, HDLNet,
    HDLNode, HDLPort, NodeKind, Renaming,
};
pub use toolchain::{
    Command, Configuration, FileToCreate, HdlToolMenuItem, HdlTools, ToolchainMenu,
    ToolchainMenuItem, compile_and_simulate_verilog, compile_and_simulate_vhdl, find_ghdl,
    find_iverilog, find_vvp, ghdl_analyze, ghdl_elaborate, ghdl_simulate, iverilog_compile,
    load_toolchain, load_toolchain_menu, require_ghdl, require_iverilog, run_ghdl, run_iverilog,
    run_tool, run_vvp, set_tool_paths, tool_paths, vvp_simulate,
};
pub use verilog::{VerilogRenaming, export_verilog_with_clock, generate_verilog};
pub use vhdl::{VHDLRenaming, export_vhdl_with_clock, generate_vhdl};

use digital_formats::{CircuitData, Library};
use std::path::Path;

/// Exports the given circuit as VHDL (without test benches).
pub fn export_vhdl(circuit: &CircuitData, library: &Library) -> Result<String, HdlError> {
    vhdl::export_vhdl(circuit, library)
}

/// Exports the given circuit as Verilog (without test benches).
pub fn export_verilog(circuit: &CircuitData, library: &Library) -> Result<String, HdlError> {
    verilog::export_verilog(circuit, library)
}

/// Writes VHDL and test benches to `out_file`; returns the test bench paths.
pub fn write_vhdl(
    circuit: &CircuitData,
    library: &Library,
    out_file: &Path,
) -> Result<Vec<std::path::PathBuf>, HdlError> {
    vhdl::write_vhdl(circuit, library, out_file)
}

/// Writes Verilog and test benches to `out_file`; returns the test bench paths.
pub fn write_verilog(
    circuit: &CircuitData,
    library: &Library,
    out_file: &Path,
) -> Result<Vec<std::path::PathBuf>, HdlError> {
    verilog::write_verilog(circuit, library, out_file)
}
