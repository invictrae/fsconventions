//! Plans and applies the release of one package.

pub mod plan;

pub use plan::{Dependent, Plan, Step, plan};

/// Errors produced while planning a release.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The config or tag template is invalid.
    #[error("{0}")]
    Config(String),
    /// A repository-state precondition failed.
    #[error("{0}")]
    Repository(String),
    /// A file or git operation failed.
    #[error("{0}")]
    Environment(String),
}

impl Error {
    /// Returns the process exit code for this error.
    #[must_use]
    pub const fn code(&self) -> u8 {
        match self {
            Self::Config(_) => 2,
            Self::Repository(_) => 1,
            Self::Environment(_) => 3,
        }
    }
}
