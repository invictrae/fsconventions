//! Reads tags, remotes, and commit ranges through gix.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Errors produced while reading a repository.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The directory is not inside a git repository.
    #[error("no git repository found at `{}`: {message}", path.display())]
    NotARepository {
        /// The directory where discovery started.
        path: PathBuf,
        /// The underlying discovery failure.
        message: String,
    },
    /// A gix operation failed.
    #[error("git error: {0}")]
    Git(String),
    /// No reachable tag matches the requested version.
    #[error("{0}")]
    UnknownVersion(String),
    /// Stored data could not be interpreted.
    #[error("{0}")]
    Invalid(String),
}

impl From<gix::Error> for Error {
    fn from(error: gix::Error) -> Self {
        Self::Git(error.to_string())
    }
}

/// One commit read from the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// Full commit id.
    pub sha: String,
    /// Raw commit message.
    pub message: String,
    /// Committer time in seconds since the Unix epoch.
    pub time: i64,
    /// Committer date in UTC, formatted `YYYY-MM-DD`.
    pub date: String,
    /// Number of parents.
    pub parents: usize,
}

/// A tag peeled to the commit it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Tag name without `refs/tags/`.
    pub name: String,
    /// The tagged commit id.
    pub commit: String,
    /// The tagged commit's UTC date.
    pub date: String,
}

/// A repository opened for changelog reads.
#[derive(Debug)]
pub struct Repository {
    inner: gix::Repository,
}

impl Repository {
    /// Discovers the repository containing `directory`.
    ///
    /// Global and system config, `GIT_*` environment variables, and developer
    /// settings never influence the result.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotARepository`] when no repository is found.
    pub fn discover(directory: &Path) -> Result<Self, Error> {
        let inner = gix::discover_opts(
            directory,
            gix::discover::upwards::Options::default(),
            gix::open::Options::isolated(),
        )
        .map_err(|error| Error::NotARepository {
            path: directory.to_path_buf(),
            message: error.to_string(),
        })?;
        Ok(Self { inner })
    }

    /// Returns the link base derived from `origin`, or `None` when it cannot be formed.
    #[must_use]
    pub fn origin_base(&self) -> Option<String> {
        let remote = self
            .inner
            .try_find_remote(gix::bstr::BStr::new("origin"))?
            .ok()?;
        let url = remote.url(gix::remote::Direction::Fetch)?;
        link_base(url)
    }

    /// Returns the id of the commit `HEAD` points at.
    ///
    /// # Errors
    ///
    /// Returns a gix error when `HEAD` is unborn or unreadable.
    pub fn head(&self) -> Result<String, Error> {
        Ok(self.inner.head_id()?.detach().to_string())
    }

    /// Returns the ids of every commit reachable from `tip`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Invalid`] for a malformed id and a gix error when the
    /// walk fails.
    pub fn reachable_from(&self, tip: &str) -> Result<HashSet<String>, Error> {
        let mut ids = HashSet::new();
        for info in self.inner.rev_walk([object_id(tip)?]).all()? {
            ids.insert(info?.id.to_string());
        }
        Ok(ids)
    }

    /// Returns every tag that peels to a commit, annotated or lightweight.
    ///
    /// # Errors
    ///
    /// Returns a gix error when the references cannot be read.
    pub fn tags(&self) -> Result<Vec<Tag>, Error> {
        let mut tags = Vec::new();
        for reference in self.inner.references()?.tags()? {
            let mut reference = reference?;
            let name = reference.name().shorten().to_string();
            let Ok(id) = reference.peel_to_id() else {
                continue;
            };
            let Ok(commit) = id.object()?.try_into_commit() else {
                continue;
            };
            tags.push(Tag {
                name,
                commit: commit.id().detach().to_string(),
                date: format_date(commit.time()?)?,
            });
        }
        tags.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(tags)
    }

    /// Returns the commits reachable from `tip`, excluding those reachable from `hidden`.
    ///
    /// With `package`, only commits that change something below that path are kept.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Invalid`] for a malformed id and a gix error when the
    /// walk fails.
    pub fn commits_between(
        &self,
        tip: &str,
        hidden: Option<&str>,
        package: Option<&Path>,
    ) -> Result<Vec<Commit>, Error> {
        let mut walk = self.inner.rev_walk([object_id(tip)?]);
        if let Some(hidden) = hidden {
            walk = walk.with_hidden([object_id(hidden)?]);
        }
        let mut commits = Vec::new();
        for info in walk.all()? {
            let info = info?;
            let commit = info.object()?;
            if let Some(package) = package
                && !touches(&commit, package)?
            {
                continue;
            }
            let time = commit.time()?;
            commits.push(Commit {
                sha: info.id.to_string(),
                message: commit.message_raw()?.to_string(),
                time: time.seconds,
                date: format_date(time)?,
                parents: commit.parent_ids().count(),
            });
        }
        Ok(commits)
    }
}

/// Returns whether `path` differs between `commit` and its first parent.
fn touches(commit: &gix::Commit<'_>, path: &Path) -> Result<bool, Error> {
    let now = subtree(commit, path)?;
    // shortcut: a shallow boundary has no parent object and counts as a root commit
    let parent = commit
        .parent_ids()
        .next()
        .and_then(|parent| parent.object().ok());
    let before = match parent {
        Some(object) => subtree(&object.try_into_commit()?, path)?,
        None => None,
    };
    Ok(now != before)
}

/// Returns the id of the subtree at `path`, or `None` when there is none.
fn subtree(commit: &gix::Commit<'_>, path: &Path) -> Result<Option<gix::ObjectId>, Error> {
    let Some(entry) = commit.tree()?.lookup_entry_by_path(path)? else {
        return Ok(None);
    };
    Ok(Some(entry.id().detach()))
}

/// Normalizes a remote URL to `https://host/owner/repo`.
fn link_base(url: &gix::url::Url) -> Option<String> {
    let host = url.host.as_deref()?;
    let path = url.path.to_string();
    let path = path.trim_matches('/').trim_end_matches(".git");
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("https://{host}/{path}"))
}

/// Formats a commit time as its UTC date.
fn format_date(time: gix::date::Time) -> Result<String, Error> {
    gix::date::Time {
        seconds: time.seconds,
        offset: 0,
    }
    .format(gix::date::time::format::SHORT)
    .map_err(|error| Error::Invalid(format!("invalid commit timestamp: {error}")))
}

fn object_id(sha: &str) -> Result<gix::ObjectId, Error> {
    gix::ObjectId::from_hex(sha.as_bytes())
        .map_err(|error| Error::Invalid(format!("invalid commit id `{sha}`: {error}")))
}
