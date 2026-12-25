//! Circuit and PLD builders (`builder/*`).

pub mod atf;
pub mod circuit;
pub mod collector;
pub mod cupl;
pub mod gal;
pub mod jedec;
pub mod pinmap;

pub use atf::{
    ATFDevice, DEFAULT_FITTER_DIR, FITTER_SUCCESS_MARKER, FitterConfig, FitterError, FitterResult,
    PL, TT2Exporter, create_chn, default_fitter_dir, fitter_executable_name, jed_file_for,
    run_fitter, run_fitter_with_dir,
};
pub use circuit::{
    BuilderOptions, CircuitBuilder, DetermineJKStateMachine, build_circuit_from_truth_table,
    circuit_to_dig_xml, sequential_var_name,
};
pub use collector::{BuilderCollector, BuilderCollectorGAL, BuilderInterface, CleanNameBuilder};
pub use cupl::{ATF150xCuplExporter, CuplBuilder, CuplExporter, Gal22v10CuplExporter};
pub use gal::{Gal16v8JedecExporter, Gal22v10JedecExporter};
pub use jedec::{FuseMap, FuseMapFiller, JedecWriter};
pub use pinmap::{NameCleaner, PinDirection, PinMap};
