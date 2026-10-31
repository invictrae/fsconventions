//! Checks that commit messages follow Conventional Commits.

pub mod lint;

pub use lint::{Report, lint};
