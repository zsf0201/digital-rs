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
//! Implemented so far: boolean expressions (AST, parser, formatting,
//! modifiers), truth tables (CSV/XML/export formats), Quine-McCluskey
//! minimization (including the exam variant and prime selectors) and the
//! `LabelNumbering` / `SplitPinString` helpers.

pub mod error;
pub mod expression;
pub mod info;
pub mod misc;
pub mod quinemc;
pub mod truth_table;

pub use error::{
    AnalysisError, BuilderError, ExpressionError, FuseMapError, ParseError, PinMapError,
};
pub use expression::{
    Context, ContextFiller, ContextMap, Equals, Expression, ExpressionModifier, ExpressionVisitor,
    VariableVisitor,
};
pub use info::{Bus, ModelAnalyserInfo};
pub use misc::{LabelNumbering, SplitPinString};
pub use quinemc::primeselector::{
    BruteForce, BruteForceGetAll, LargestFirst, PrimeSelector, PrimeSelectorDefault,
};
pub use quinemc::{
    IndependentChecker, QuineMcCluskey, QuineMcCluskeyExam, TableReducer, TableRow, TableRows,
};
pub use truth_table::{BoolTable, ThreeStateValue, TruthTable};
