//! Error type for the FSM crate.
//!
//! Messages mirror the English strings from Digital's `lang_en.xml` where the
//! original throws `FiniteStateMachineException` / `ParseException`.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsmError {
    /// I/O failure while loading or storing a file.
    Io(String),
    /// XML parsing failure.
    Xml(String),
    /// XStream document is not a valid `.fsm` file. The payload carries details.
    InvalidFileFormat(String),
    /// `FSM.findState` failed.
    StateNotFound(String),
    /// `FSM.getInitState` found no initial state.
    NoInitialState,
    /// Two states use the same number.
    DuplicateStateNumber(i32),
    /// Two transitions cover the same state/input row.
    NotDeterministic(String),
    /// `ValueParser` failed to parse an output assignment.
    InvalidOutputAssignment(String),
    /// A transition condition could not be parsed.
    Condition(String),
    /// Expression evaluation / minimisation error.
    Expression(String),
    /// Test vector parsing / emission error (from `digital-core`).
    Test(String),
    /// A state or transition index is out of range.
    IndexOutOfRange(String),
}

impl FsmError {
    pub fn invalid_file(detail: impl Into<String>) -> Self {
        FsmError::InvalidFileFormat(detail.into())
    }

    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for FsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsmError::Io(m) => write!(f, "{m}"),
            FsmError::Xml(m) => write!(f, "{m}"),
            FsmError::InvalidFileFormat(_) => write!(f, "Invalid file format"),
            FsmError::StateNotFound(n) => write!(f, "State ''{n}'' not found!"),
            FsmError::NoInitialState => {
                write!(f, "There is no initial state (state number zero).")
            }
            FsmError::DuplicateStateNumber(n) => write!(f, "State Number {n} used twice."),
            FsmError::NotDeterministic(t) => write!(f, "The FSM is not deterministic: {t}"),
            FsmError::InvalidOutputAssignment(s) => {
                write!(f, "Wrong assignment to output (''{s}'')!")
            }
            FsmError::Condition(c) => write!(f, "Error in condition ''{c}''!"),
            FsmError::Expression(m) => write!(f, "{m}"),
            FsmError::Test(m) => write!(f, "{m}"),
            FsmError::IndexOutOfRange(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for FsmError {}

impl From<std::io::Error> for FsmError {
    fn from(e: std::io::Error) -> Self {
        FsmError::Io(e.to_string())
    }
}

impl From<digital_formats::xml::XmlError> for FsmError {
    fn from(e: digital_formats::xml::XmlError) -> Self {
        FsmError::Xml(e.to_string())
    }
}

impl From<digital_core::testing_parser::TestError> for FsmError {
    fn from(e: digital_core::testing_parser::TestError) -> Self {
        FsmError::Test(e.to_string())
    }
}
