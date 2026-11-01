//! Renders changelog sections from git history through gix.

pub mod changelog;
pub mod history;
mod render;

pub use changelog::{Entry, Release, Rendered, Section, sections};
pub use history::{Commit, Repository, Tag};
pub use render::{release_section, section};
