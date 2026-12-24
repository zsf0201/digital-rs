//! digital-core: value model, simulation kernel and test-vector engine.

pub mod attrs;
pub mod bits;
pub mod data;
pub mod model;
pub mod recorder;
pub mod testing_executor;
pub mod testing_parser;

pub use data::{ColumnInfo, DataValue, DataValueKind, ValueFormat};
pub use recorder::{
    CHUNK_SIZE, ChunkView, Recorder, RecorderSnapshot, Sample, SignalSpec, SnapshotSlice, Trigger,
    TriggerMode,
};
pub use testing_executor::{TestResult, ValueTable, run_test};
pub use testing_parser::{ParsedTest, TestError, parse_test};
