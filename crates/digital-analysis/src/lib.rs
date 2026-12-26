#![allow(
    clippy::needless_range_loop,
    clippy::collapsible_if,
    clippy::ptr_arg,
    clippy::vec_init_then_push,
    clippy::should_implement_trait,
    clippy::derivable_impls
)]

//! digital-analysis: analysis and synthesis modules.
//!
//! Boolean expressions (AST, parser, formatting, modifiers), truth tables
//! (CSV/XML/export formats), Quine-McCluskey minimization (including the exam
//! variant and prime selectors), model analysis (`ModelAnalyser`, dependency,
//! cycle and path-length analysis), circuit/PLD builders (GAL, ATF, CUPL,
//! JEDEC, TT2 and `.dig` circuit generation), statistics/speed test and the
//! `LabelNumbering` / `SplitPinString` helpers.

pub mod analyser;
pub mod builder;
pub mod dependency;
pub mod error;
pub mod expression;
pub mod info;
pub mod karnaugh;
pub mod misc;
pub mod quinemc;
pub mod stats;
pub mod truth_table;

pub use analyser::{ModelAnalyser, Signal, add_one, analyse_truth_table};
pub use builder::{
    ATF150xCuplExporter, ATFDevice, BuilderCollector, BuilderCollectorGAL, BuilderInterface,
    BuilderOptions, CircuitBuilder, CleanNameBuilder, CuplBuilder, CuplExporter,
    DEFAULT_FITTER_DIR, DetermineJKStateMachine, FITTER_SUCCESS_MARKER, FitterConfig, FitterError,
    FitterResult, FuseMap, FuseMapFiller, Gal16v8JedecExporter, Gal22v10CuplExporter,
    Gal22v10JedecExporter, JedecWriter, NameCleaner, PL, PinDirection, PinMap, TT2Exporter,
    build_circuit_from_truth_table, circuit_to_dig_xml, create_chn, default_fitter_dir,
    fitter_executable_name, jed_file_for, run_fitter, run_fitter_with_dir, sequential_var_name,
};
pub use dependency::{CycleDetector, DependencyAnalyser, PathLenAnalyser, SignalGraph};
pub use error::{
    AnalysisError, BuilderError, ExpressionError, FuseMapError, ParseError, PinMapError,
};
pub use expression::jk::{
    CollectListener, ExpressionListener, JkEquations, JkListener, OptimizeJkListener,
    is_sequential_var, jk_equations, jk_results, optimize_jk_results,
};
pub use expression::modify::{
    Identity, NAnd, NInputs, NOr, modify_expression, modify_expression_all,
};
pub use expression::{
    Context, ContextFiller, ContextMap, Equals, Expression, ExpressionModifier, ExpressionVisitor,
    VariableVisitor,
};
pub use info::{Bus, ModelAnalyserInfo};
pub use karnaugh::{
    HeaderSegment, KarnaughCell, KarnaughCover, KarnaughError, KarnaughHeader, KarnaughMap,
    KarnaughPos, MapLayout, VarState,
};
pub use misc::{LabelNumbering, SplitPinString};
pub use quinemc::primeselector::{
    BruteForce, BruteForceGetAll, LargestFirst, PrimeSelector, PrimeSelectorDefault,
};
pub use quinemc::{
    IndependentChecker, QuineMcCluskey, QuineMcCluskeyExam, TableReducer, TableRow, TableRows,
};
pub use stats::{SpeedTest, SpeedTestResult, Statistics, StatisticsRow};
pub use truth_table::{BoolTable, ThreeStateValue, TruthTable};
