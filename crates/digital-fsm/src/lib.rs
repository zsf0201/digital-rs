//! digital-fsm — finite state machine core for digital-rs.
//!
//! This crate is a pure-Rust port of Digital's `de.neemann.digital.fsm`
//! package:
//!
//! * [`model`]: [`Fsm`], [`State`], [`Transition`], layout forces, drawing and
//!   run-time highlighting ([`CircuitRepresentation`]).
//! * [`fsm_file`]: lossless `.fsm` (XStream) reader/writer.
//! * [`expr`]: condition expression parser, evaluator and complexity metric.
//! * [`value_parser`]: state/transition output value parser (`A=1,B=2`).
//! * [`truth_table`]: truth table model and [`ModelAnalyserInfo`].
//! * [`qm`]: Quine–McCluskey minimisation.
//! * [`transition_table`]: [`TransitionTableCreator`] from FSM to truth table.
//! * [`permute`]: permutation generator used by the optimizer.
//! * [`optimizer`]: state encoding optimizer (sequential and parallel).
//! * [`transitions`]: transition test generator (`testing.Transitions`).
//! * [`editor`]: headless editor logic (drag, zoom, pan, fit, preview).
//! * [`svg`]: SVG export and text metrics.
//! * [`demos`]: built-in demo FSMs.

pub mod demos;
pub mod editor;
pub mod error;
pub mod expr;
pub mod fsm_file;
pub mod model;
pub mod optimizer;
pub mod permute;
pub mod qm;
pub mod svg;
pub mod transition_table;
pub mod transitions;
pub mod truth_table;
pub mod value_parser;

pub use demos::FSMDemos;
pub use editor::{ClickAction, FsmEditor, MouseButton, ViewTransform};
pub use error::FsmError;
pub use expr::{Expr, parse_expression, parse_expressions};
pub use fsm_file::{fsm_to_xml, load_fsm, parse_fsm};
pub use model::{
    CircuitRepresentation, Extras, Fsm, MovableRef, MovingState, State, Transition, Vec2,
};
pub use optimizer::{
    Optimizer, calc_complexity, complexity_details, fac, get_time_complexity, one_bit_per_state,
};
pub use permute::{Divider, PermPull, Permute};
pub use qm::{minimize_all, minimize_complexity, minimize_first};
pub use svg::{
    ColorKey, Graphic, MinMaxGraphic, Orientation, PathElem, Polygon, Style, SvgGraphic,
    approx_text_size, draw_arrow, draw_text_cc, format_text_for_svg, fsm_to_svg, get_text_width,
    java_float, java_float64, java_round_f32, java_round_f64, mirror_y_orientation,
};
pub use transition_table::TransitionTableCreator;
pub use transitions::Transitions;
pub use truth_table::{BusInfo, ModelAnalyserInfo, ResultColumn, SignalInfo, TruthTable};
pub use value_parser::{ValueParser, parse_values};
