//! Shared commit grammar and diagnostics for the fscommit suite.

pub mod commit;
pub mod diagnostic;

pub use commit::{CommitMessage, HeaderError, HeaderErrorKind, parse};
pub use diagnostic::Diagnostic;
