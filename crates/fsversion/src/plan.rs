//! Computes the next version for one package without writing anything.

use fschangelog::{Commit, Repository};
use fsconventions::{
    Analysis, Bump, CommitInput, Config, LoadedConfig, ResolvedPackage, TagTemplate,
};
use semver::{BuildMetadata, Version};
use serde::Serialize;

use crate::Error;

/// One canonical step of the release transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    /// Write the package version targets.
    Version,
}

/// A dependent whose requirement the next version would break.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dependent {
    /// Configured name of the dependent package.
    pub package: String,
    /// Repository-relative manifest path.
    pub manifest: String,
    /// Dependency table that carries the requirement.
    pub field: String,
    /// The requirement as written.
    pub requirement: String,
    /// Workspace file holding an inherited requirement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirement_file: Option<String>,
}

/// A reviewable release plan.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    /// Configured package name.
    pub package: String,
    /// The greatest reachable tag version, when one exists.
    pub current: Option<Version>,
    /// The computed next version; `None` for a no-op.
    pub next: Option<Version>,
    /// The selected bump level.
    pub bump: Bump,
    /// The tag naming the next version; `None` for a no-op.
    pub tag: Option<String>,
    /// Number of commits contributing to the bump.
    pub commits: usize,
    /// Whether writes are suppressed.
    pub dry_run: bool,
    /// Whether the worktree matches `HEAD` with no untracked files.
    pub clean: bool,
    /// Canonical steps this run would execute.
    pub steps: Vec<Step>,
    /// Dependent packages whose requirement the next version breaks.
    pub dependents: Vec<Dependent>,
    /// Every commit considered and what it did.
    #[serde(skip)]
    pub analysis: Analysis,
}

impl Plan {
    /// Returns the one-line plan, or the no-op line.
    #[must_use]
    pub fn line(&self) -> String {
        let Some(next) = &self.next else {
            return format!("{}: nothing to release", self.package);
        };
        self.current.as_ref().map_or_else(
            || format!("{} -> {next} ({})", self.package, self.bump.as_str()),
            |current| {
                format!(
                    "{} {current} -> {next} ({})",
                    self.package,
                    self.bump.as_str()
                )
            },
        )
    }

    /// Returns the plan line with the dry-run prefix when writes are suppressed.
    #[must_use]
    pub fn rendered_line(&self) -> String {
        let line = self.line();
        if self.dry_run && self.next.is_some() {
            format!("dry-run: {line}")
        } else {
            line
        }
    }
}

/// Computes the plan for `package` at the repository's `HEAD`.
///
/// # Errors
///
/// Returns [`Error::Repository`] for repository-state failures and unparsable
/// or duplicate tags, [`Error::Config`] for an invalid tag template, and
/// [`Error::Environment`] when git data cannot be read.
pub fn plan(
    repository: &Repository,
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    dry_run: bool,
) -> Result<Plan, Error> {
    let config = &loaded.config;
    let template = TagTemplate::compile(&config.version.tag_template, &package.name)
        .map_err(conventions_error)?;
    let head = repository
        .release_head()
        .map_err(|error| history_error(&error))?;
    let tags = repository.tags().map_err(|error| history_error(&error))?;
    let reachable = repository
        .reachable_from(&head)
        .map_err(|error| history_error(&error))?;
    let names: Vec<&str> = tags
        .iter()
        .filter(|tag| reachable.contains(&tag.commit))
        .map(|tag| tag.name.as_str())
        .collect();
    let versions = template.versions(names).map_err(conventions_error)?;
    let greatest = versions.last();
    let hidden = greatest
        .and_then(|greatest| tags.iter().find(|tag| tag.name == greatest.tag))
        .map(|tag| tag.commit.clone());

    let scope = (!package.path.as_os_str().is_empty()).then_some(package.path.as_path());
    let commits = repository
        .commits_between(&head, hidden.as_deref(), scope)
        .map_err(|error| history_error(&error))?;
    let analysis = analyze(&commits, config);

    let current = greatest.map(|greatest| greatest.version.clone());
    let bump = analysis.bump;
    let next = match (&current, bump) {
        (_, Bump::None) => None,
        (Some(current), bump) => Some(bump.apply(current, config.version.breaking_pre_1)),
        (None, _) => {
            let mut first = config.version.first_version.clone();
            first.build = BuildMetadata::EMPTY;
            Some(first)
        }
    };
    let tag = next.as_ref().map(|next| template.format(next));
    let steps = if next.is_some() && config.version.write_version {
        vec![Step::Version]
    } else {
        Vec::new()
    };
    let clean = repository
        .is_clean()
        .map_err(|error| history_error(&error))?;

    Ok(Plan {
        package: package.name.clone(),
        current,
        next,
        bump,
        tag,
        commits: analysis.commits,
        dry_run,
        clean,
        steps,
        dependents: Vec::new(),
        analysis,
    })
}

fn analyze(commits: &[Commit], config: &Config) -> Analysis {
    fsconventions::analyze(
        commits.iter().map(|commit| CommitInput {
            sha: &commit.sha,
            message: &commit.message,
            time: commit.time,
            parents: commit.parents,
        }),
        config,
    )
}

fn conventions_error(error: fsconventions::Error) -> Error {
    match error {
        fsconventions::Error::Config { message } => Error::Config(message),
        fsconventions::Error::InvalidTag { message } => Error::Repository(message),
        other => Error::Environment(other.to_string()),
    }
}

fn history_error(error: &fschangelog::history::Error) -> Error {
    match error {
        fschangelog::history::Error::Git(_) | fschangelog::history::Error::Io { .. } => {
            Error::Environment(error.to_string())
        }
        _ => Error::Repository(error.to_string()),
    }
}
