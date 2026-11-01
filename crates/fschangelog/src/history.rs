//! Reads tags, remotes, and commit ranges through gix.

use std::collections::{HashMap, HashSet};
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
    /// A worktree entry could not be read.
    #[error("failed to read `{}`: {source}", path.display())]
    Io {
        /// The file or directory that could not be read.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// No reachable tag matches the requested version.
    #[error("{0}")]
    UnknownVersion(String),
    /// The repository has no worktree.
    #[error("this is a bare repository")]
    BareRepository,
    /// `HEAD` points at a commit instead of a branch.
    #[error("HEAD is detached")]
    DetachedHead,
    /// A merge, rebase, cherry-pick, or revert is unfinished.
    #[error("{0} is in progress")]
    OperationInProgress(String),
    /// `HEAD` names no commit.
    #[error("{0}")]
    UnknownRevision(String),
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

    /// Returns the commit `HEAD` names after verifying the repository can release.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BareRepository`], [`Error::UnknownRevision`],
    /// [`Error::DetachedHead`], or [`Error::OperationInProgress`] when the
    /// repository state cannot start a release.
    pub fn release_head(&self) -> Result<String, Error> {
        if self.inner.is_bare() || self.inner.workdir().is_none() {
            return Err(Error::BareRepository);
        }
        let head = self.inner.head()?;
        if head.is_unborn() {
            return Err(Error::UnknownRevision("HEAD has no commits".to_owned()));
        }
        if head.is_detached() {
            return Err(Error::DetachedHead);
        }
        if let Some(operation) = self.in_progress() {
            return Err(Error::OperationInProgress(operation.to_owned()));
        }
        Ok(head
            .id()
            .ok_or_else(|| Error::UnknownRevision("HEAD has no commits".to_owned()))?
            .detach()
            .to_string())
    }

    /// Returns the unfinished operation a repository carries, if any.
    #[must_use]
    pub fn in_progress(&self) -> Option<&'static str> {
        let directory = self.inner.git_dir();
        [
            ("MERGE_HEAD", "a merge"),
            ("CHERRY_PICK_HEAD", "a cherry-pick"),
            ("REVERT_HEAD", "a revert"),
            ("rebase-merge", "a rebase"),
            ("rebase-apply", "a rebase"),
        ]
        .into_iter()
        .find(|(path, _)| directory.join(path).exists())
        .map(|(_, operation)| operation)
    }

    /// Returns whether the worktree matches `HEAD` and holds no untracked files.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BareRepository`] without a worktree, [`Error::Io`] when a
    /// directory cannot be read, and a gix error when a file cannot be hashed.
    pub fn is_clean(&self) -> Result<bool, Error> {
        Ok(self.dirty_paths()?.is_empty())
    }

    /// Returns every worktree path that differs from `HEAD`, including untracked files.
    ///
    /// Ignored files never count. Paths are relative to the worktree root and sorted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BareRepository`] without a worktree, [`Error::Io`] when a
    /// directory cannot be read, and a gix error when a file cannot be hashed.
    pub fn dirty_paths(&self) -> Result<Vec<PathBuf>, Error> {
        let work_dir = self.inner.workdir().ok_or(Error::BareRepository)?;
        let mut tracked = HashMap::new();
        collect_tree(&self.inner.head_tree()?, Path::new(""), &mut tracked)?;
        let mut walk = ignore::WalkBuilder::new(work_dir);
        walk.hidden(false)
            .parents(false)
            .git_global(false)
            .require_git(false)
            .filter_entry(|entry| entry.file_name() != ".git");
        let mut dirty = Vec::new();
        for entry in walk.build() {
            let entry = entry.map_err(|error| walk_error(&error, work_dir))?;
            if entry.file_type().is_some_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry
                .path()
                .strip_prefix(work_dir)
                .unwrap_or_else(|_| entry.path());
            let Some(expected) = tracked.remove(path) else {
                dirty.push(path.to_path_buf());
                continue;
            };
            let data = read_entry(entry.path(), entry.path_is_symlink())?;
            let Some(data) = data else {
                dirty.push(path.to_path_buf());
                continue;
            };
            if !matches_blob(self.inner.object_hash(), &expected, &data)? {
                dirty.push(path.to_path_buf());
            }
        }
        dirty.extend(tracked.into_keys());
        dirty.sort();
        Ok(dirty)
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

/// Collects every blob in `tree`, keyed by its repository-relative path.
fn collect_tree(
    tree: &gix::Tree<'_>,
    prefix: &Path,
    tracked: &mut HashMap<PathBuf, gix::ObjectId>,
) -> Result<(), Error> {
    for entry in tree.iter() {
        let entry = entry?;
        let name = String::from_utf8_lossy(entry.filename().as_ref());
        let path = prefix.join(name.as_ref());
        match entry.kind() {
            gix::objs::tree::EntryKind::Tree => {
                let object = entry.id().object()?;
                collect_tree(&object.try_into_tree()?, &path, tracked)?;
            }
            gix::objs::tree::EntryKind::Commit => {}
            _ => {
                tracked.insert(path, entry.object_id());
            }
        }
    }
    Ok(())
}

/// Returns whether `data` is the blob `expected`, or differs only by CRLF line endings.
fn matches_blob(
    hash_kind: gix::hash::Kind,
    expected: &gix::ObjectId,
    data: &[u8],
) -> Result<bool, Error> {
    let hash = gix::objs::compute_hash(hash_kind, gix::objs::Kind::Blob, data)
        .map_err(|error| Error::Git(error.to_string()))?;
    if hash == *expected || !data.contains(&b'\r') {
        return Ok(hash == *expected);
    }
    // shortcut: a CRLF-only difference means an autocrlf checkout, upgrade with gix's filter pipeline if custom filters matter
    let mut normalized = Vec::with_capacity(data.len());
    for (index, byte) in data.iter().enumerate() {
        if *byte == b'\r' && data.get(index.saturating_add(1)) == Some(&b'\n') {
            continue;
        }
        normalized.push(*byte);
    }
    let hash = gix::objs::compute_hash(hash_kind, gix::objs::Kind::Blob, &normalized)
        .map_err(|error| Error::Git(error.to_string()))?;
    Ok(hash == *expected)
}

/// Reads a worktree entry as a git blob, or `None` when the file has disappeared.
fn read_entry(path: &Path, symlink: bool) -> Result<Option<Vec<u8>>, Error> {
    if symlink {
        return match std::fs::read_link(path) {
            Ok(target) => {
                let mut text = target.to_string_lossy().into_owned();
                #[cfg(windows)]
                {
                    text = text.replace('\\', "/");
                }
                Ok(Some(text.into_bytes()))
            }
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(Error::Io {
                path: path.to_path_buf(),
                source,
            }),
        };
    }
    match std::fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn walk_error(error: &ignore::Error, root: &Path) -> Error {
    error.io_error().map_or_else(
        || Error::Invalid(error.to_string()),
        |source| Error::Io {
            path: root.to_path_buf(),
            source: std::io::Error::new(source.kind(), source.to_string()),
        },
    )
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
