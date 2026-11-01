//! Shared commit grammar, config, and diagnostics for the fscommit suite.

pub mod commit;
pub mod config;
pub mod diagnostic;

pub use commit::{CommitMessage, HeaderError, HeaderErrorKind, parse};
pub use config::{
    BreakingPre1, ChangelogConfig, ChangelogSection, CommitConfig, Config, LoadedConfig, Manifest,
    Package, ResolvedPackage, Target, TargetFormat, TypeBump, VersionConfig, load,
};
pub use diagnostic::Diagnostic;

use std::path::PathBuf;

/// Errors produced while loading configuration or reading files.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The invocation or config file is invalid.
    #[error("{message}")]
    Config {
        /// What is wrong, naming the offending path.
        message: String,
    },
    /// A file could not be read.
    #[error("failed to read `{}`: {source}", path.display())]
    Io {
        /// The file that could not be read.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}
