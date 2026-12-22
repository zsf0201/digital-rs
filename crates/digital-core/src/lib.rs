//! digital-core: value model, simulation kernel and test-vector engine.

pub mod attrs;
pub mod bits;
pub mod model;
pub mod testing_executor;
pub mod testing_parser;

pub use testing_executor::{TestResult, ValueTable, run_test};
pub use testing_parser::{ParsedTest, TestError, parse_test};
