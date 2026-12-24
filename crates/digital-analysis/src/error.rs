//! Error types used across the analysis and synthesis modules.

use std::fmt;

/// Generic error carrying the English message used by the original
/// implementation (`Lang.get(...)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalysisError {
    pub message: String,
}

impl AnalysisError {
    pub fn new(message: impl Into<String>) -> Self {
        AnalysisError {
            message: message.into(),
        }
    }
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AnalysisError {}

impl From<digital_core::model::CoreError> for AnalysisError {
    fn from(e: digital_core::model::CoreError) -> Self {
        AnalysisError::new(e.message)
    }
}

impl From<digital_formats::TableExportError> for AnalysisError {
    fn from(e: digital_formats::TableExportError) -> Self {
        AnalysisError::new(e.message)
    }
}

impl From<digital_formats::xml::XmlError> for AnalysisError {
    fn from(e: digital_formats::xml::XmlError) -> Self {
        AnalysisError::new(e.to_string())
    }
}

/// Expression evaluation error (`ExpressionException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionError {
    pub message: String,
}

impl ExpressionError {
    pub fn new(message: impl Into<String>) -> Self {
        ExpressionError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ExpressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ExpressionError {}

/// Expression parser error (`ParseException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
}

impl ParseError {
    pub fn new(message: impl Into<String>) -> Self {
        ParseError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

/// Circuit builder error (`BuilderException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuilderError {
    pub message: String,
}

impl BuilderError {
    pub fn new(message: impl Into<String>) -> Self {
        BuilderError {
            message: message.into(),
        }
    }
}

impl fmt::Display for BuilderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BuilderError {}

/// Pin map error (`PinMapException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinMapError {
    pub message: String,
}

impl PinMapError {
    pub fn new(message: impl Into<String>) -> Self {
        PinMapError {
            message: message.into(),
        }
    }
}

impl fmt::Display for PinMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PinMapError {}

/// Fuse map filler error (`FuseMapFillerException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuseMapError {
    pub message: String,
}

impl FuseMapError {
    pub fn new(message: impl Into<String>) -> Self {
        FuseMapError {
            message: message.into(),
        }
    }
}

impl fmt::Display for FuseMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FuseMapError {}
