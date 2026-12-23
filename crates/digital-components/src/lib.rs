//! digital-components: element geometry, netlist building and built-in elements.

pub mod builder;
pub mod elements;
pub mod generic;
pub mod keys;
pub mod pins;
pub mod switch_net;

pub use builder::{
    create_model, create_model_with_library, create_model_with_testcase_generic,
    preload_program_memory,
};
pub use generic::{GenericResolver, ResolvedCircuit};
