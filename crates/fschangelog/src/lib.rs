//! Renders changelog sections from git history through gix.

pub mod history;

pub use history::{Commit, Repository, Tag};
