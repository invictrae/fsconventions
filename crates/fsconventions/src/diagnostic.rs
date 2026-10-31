//! Formats one lint problem as a single line.

use std::fmt;

/// A single rule violation at a source location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic<'a> {
    /// The label shown for the message source, such as `<message>` or a path.
    pub label: &'a str,
    /// One-based line number.
    pub line: usize,
    /// One-based column number, counted in bytes.
    pub column: usize,
    /// Stable rule identifier.
    pub rule: &'static str,
    /// Human-readable explanation.
    pub message: String,
}

impl Diagnostic<'_> {
    /// Creates a diagnostic.
    #[must_use]
    pub fn new<'a>(
        label: &'a str,
        line: usize,
        column: usize,
        rule: &'static str,
        message: impl Into<String>,
    ) -> Diagnostic<'a> {
        Diagnostic {
            label,
            line,
            column,
            rule,
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}: {}",
            self.label, self.line, self.column, self.rule, self.message
        )
    }
}
