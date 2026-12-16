//! One error type for every stage (image parsing, recognition, planning,
//! configuration, memory application). Messages are written for the log file
//! the user may attach to a bug report, so they say *what* was expected.

use std::fmt;

/// Failure category; the message carries the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The module is not a PE32 image we can interpret.
    Image,
    /// An engine anchor was not found, or not found exactly once.
    NotRecognised,
    /// Anchors were found but their operands contradict each other.
    Inconsistent,
    /// The INI contains an invalid value.
    Config,
    /// The patch plan could not be built (overlap, range, byte mismatch).
    Plan,
    /// A memory operation failed (permissions, live bytes differ, ...).
    Memory,
}

/// Error returned by the whole crate. Cheap to clone, easy to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    pub fn image(message: impl Into<String>) -> Self {
        Self::new(Kind::Image, message)
    }
    pub fn not_recognised(message: impl Into<String>) -> Self {
        Self::new(Kind::NotRecognised, message)
    }
    pub fn inconsistent(message: impl Into<String>) -> Self {
        Self::new(Kind::Inconsistent, message)
    }
    pub fn config(message: impl Into<String>) -> Self {
        Self::new(Kind::Config, message)
    }
    pub fn plan(message: impl Into<String>) -> Self {
        Self::new(Kind::Plan, message)
    }
    pub fn memory(message: impl Into<String>) -> Self {
        Self::new(Kind::Memory, message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
