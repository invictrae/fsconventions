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

impl Fixture {
    /// Creates a repository whose default branch is `main`.
    pub fn init(origin: Option<&str>) -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let repo = gix::init(dir.path())?;
        fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/main\n")?;
        if let Some(origin) = origin {
            let mut config = fs::OpenOptions::new()
                .append(true)
                .open(dir.path().join(".git/config"))?;
            writeln!(config, "[remote \"origin\"]")?;
            writeln!(config, "\turl = {origin}")?;
            writeln!(config, "\tfetch = +refs/heads/*:refs/remotes/origin/*")?;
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

    /// Commits `message` after writing `files` on top of the previous tree.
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
}
