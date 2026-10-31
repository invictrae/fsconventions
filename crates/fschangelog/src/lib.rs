//! Renders changelog sections from git history through gix.

pub mod changelog;
pub mod history;

pub use changelog::{Entry, Release, Rendered, Section, sections};
pub use history::{Commit, Repository, Tag};
