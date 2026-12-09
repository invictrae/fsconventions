//! Shared commit grammar, config, and diagnostics for the fscommit suite.

pub mod bump;
pub mod commit;
pub mod config;
pub mod diagnostic;
pub mod init;
pub mod tag;

pub use bump::{
    Analysis, Bump, CommitDisposition, CommitInput, Disposition, IgnoreReason, RevertOutcome,
    analyze,
};
pub use commit::{CommitMessage, HeaderError, HeaderErrorKind, parse};
pub use config::{
    BreakingPre1, ChangelogConfig, ChangelogSection, CommitConfig, Config, DEFAULT_SECTIONS,
    DEFAULT_TYPES, Dependents, Key, KeySegment, LoadedConfig, LockfileRule, Package, Requirement,
    ResolvedPackage, Target, TargetFormat, TypeBump, VersionConfig, Workspace, discover_config,
    load, worktree_root,
};
pub use diagnostic::Diagnostic;
pub use tag::{TagMatch, TagTemplate, TaggedVersion};

use std::path::PathBuf;

/// Errors produced while loading configuration, reading files, or reading tags.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The invocation or config file is invalid.
    #[error("{message}")]
    Config {
        /// What is wrong, naming the offending path.
        message: String,
    },
    /// A tag matched a template but could not supply a version.
    #[error("{message}")]
    InvalidTag {
        /// What is wrong, naming the offending tag.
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
