//! Shared commit grammar and diagnostics for the fscommit suite.

pub mod commit;

pub use commit::{CommitMessage, HeaderError, HeaderErrorKind, parse};
