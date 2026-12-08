use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;

use gix::actor::SignatureRef;
use gix::bstr::BStr;
use gix::refs::transaction::PreviousValue;

/// A temporary repository authored through gix.
pub struct Fixture {
    dir: tempfile::TempDir,
    repo: gix::Repository,
    head: Option<gix::ObjectId>,
    tree: Option<gix::ObjectId>,
}

// The same fixture serves both test targets, so some helpers are unused in each.
#[allow(dead_code)]
impl Fixture {
    /// Creates a repository whose default branch is `main`.
    pub fn init() -> Result<Self, Box<dyn Error>> {
        Self::open(false)
    }

    /// Creates a bare repository.
    pub fn init_bare() -> Result<Self, Box<dyn Error>> {
        Self::open(true)
    }

    fn open(bare: bool) -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let repo = if bare {
            gix::init_bare(dir.path())?
        } else {
            gix::init(dir.path())?
        };
        if !bare {
            fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/main\n")?;
        }
        Ok(Self {
            dir,
            repo,
            head: None,
            tree: None,
        })
    }

    /// Returns the repository directory.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Commits `message` with a fixed identity at `seconds` since the epoch.
    pub fn commit(&mut self, message: &str, seconds: i64) -> Result<String, Box<dyn Error>> {
        let tree = self.repo.write_object(gix::objs::Tree::default())?.detach();
        self.commit_tree(message, seconds, tree)
    }

    /// Writes `files` to the worktree and commits them on top of the previous tree.
    pub fn commit_files(
        &mut self,
        message: &str,
        seconds: i64,
        files: &[(&str, &str)],
    ) -> Result<String, Box<dyn Error>> {
        let mut editor = match self.tree {
            Some(tree) => self.repo.edit_tree(tree)?,
            None => self.repo.empty_tree().edit()?,
        };
        for (path, content) in files {
            let blob = self.repo.write_blob(content)?.detach();
            editor.upsert(*path, gix::objs::tree::EntryKind::Blob, blob)?;
            let destination = self.dir.path().join(path);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(destination, content)?;
        }
        let tree = editor.write()?.detach();
        self.commit_tree(message, seconds, tree)
    }

    fn commit_tree(
        &mut self,
        message: &str,
        seconds: i64,
        tree: gix::ObjectId,
    ) -> Result<String, Box<dyn Error>> {
        let time = format!("{seconds} +0000");
        let signature = SignatureRef {
            name: BStr::new("Fixture"),
            email: BStr::new("fixture@example.com"),
            time: time.as_str(),
        };
        let parents: Vec<gix::ObjectId> = self.head.iter().copied().collect();
        let id = self.repo.commit_as(
            signature,
            signature,
            "refs/heads/main",
            message,
            tree,
            parents,
        )?;
        let id = id.detach();
        self.head = Some(id);
        self.tree = Some(tree);
        Ok(id.to_string())
    }

    /// Stages `content` as the blob at `path` without touching the worktree.
    pub fn stage(&self, path: &str, content: &str) -> Result<(), Box<dyn Error>> {
        let mut index = self.repo.index_from_tree(&self.repo.head_tree()?.id)?;
        let blob = self.repo.write_blob(content)?.detach();
        let position = index
            .entry_index_by_path(BStr::new(path))
            .map_err(|_| "missing index entry")?;
        let entry = index
            .entries_mut()
            .get_mut(position)
            .ok_or("missing index entry")?;
        entry.id = blob;
        index.remove_tree();
        let umask =
            gix::config::tree::Core::SHARED_REPOSITORY.try_into_shared_repository(Some("umask"))?;
        index.write(gix::index::write::Options::default(), umask)?;
        Ok(())
    }

    /// Tags the current `HEAD` with an annotated tag.
    pub fn tag(&self, name: &str, seconds: i64) -> Result<(), Box<dyn Error>> {
        let target = self.head.ok_or("fixture has no commit")?;
        let time = format!("{seconds} +0000");
        let signature = SignatureRef {
            name: BStr::new("Fixture"),
            email: BStr::new("fixture@example.com"),
            time: time.as_str(),
        };
        self.repo.tag(
            name,
            target,
            gix::objs::Kind::Commit,
            Some(signature),
            format!("{name}\n"),
            PreviousValue::MustNotExist,
        )?;
        Ok(())
    }

    /// Appends `text` to the repository's local configuration.
    pub fn config(&self, text: &str) -> Result<(), Box<dyn Error>> {
        let path = self.dir.path().join(".git/config");
        let mut file = fs::OpenOptions::new().append(true).open(path)?;
        writeln!(file, "{text}")?;
        Ok(())
    }

    /// Opens the repository again so the test sees writes made by another process.
    pub fn repo(&self) -> Result<gix::Repository, Box<dyn Error>> {
        Ok(gix::open(self.dir.path())?)
    }

    /// Writes a commit on a side branch that the release never sees.
    pub fn stray_commit(
        &self,
        message: &str,
        seconds: i64,
    ) -> Result<gix::ObjectId, Box<dyn Error>> {
        let tree = self.repo.write_object(gix::objs::Tree::default())?.detach();
        let time = format!("{seconds} +0000");
        let signature = SignatureRef {
            name: BStr::new("Fixture"),
            email: BStr::new("fixture@example.com"),
            time: time.as_str(),
        };
        let id = self.repo.commit_as(
            signature,
            signature,
            "refs/heads/stray",
            message,
            tree,
            std::iter::empty::<gix::ObjectId>(),
        )?;
        Ok(id.detach())
    }

    /// Tags `target` with an annotated tag without moving `HEAD`.
    pub fn tag_object(
        &self,
        name: &str,
        target: gix::ObjectId,
        seconds: i64,
    ) -> Result<(), Box<dyn Error>> {
        let time = format!("{seconds} +0000");
        let signature = SignatureRef {
            name: BStr::new("Fixture"),
            email: BStr::new("fixture@example.com"),
            time: time.as_str(),
        };
        self.repo.tag(
            name,
            target,
            gix::objs::Kind::Commit,
            Some(signature),
            format!("{name}\n"),
            PreviousValue::MustNotExist,
        )?;
        Ok(())
    }

    /// Detaches `HEAD` at the current commit.
    pub fn detach(&self) -> Result<(), Box<dyn Error>> {
        let head = self.head.ok_or("fixture has no commit")?;
        fs::write(self.dir.path().join(".git/HEAD"), format!("{head}\n"))?;
        Ok(())
    }

    /// Creates an in-progress state file.
    pub fn state(&self, name: &str) -> Result<(), Box<dyn Error>> {
        let mut file = fs::File::create(self.dir.path().join(".git").join(name))?;
        writeln!(file, "{}", self.head.ok_or("fixture has no commit")?)?;
        Ok(())
    }
}
