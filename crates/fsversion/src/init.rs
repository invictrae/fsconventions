//! Generates a `conventions.toml` from detected Cargo packages.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;

use crate::Error;

const CARGO_DEPENDENCY_TABLES: [&str; 6] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "target.*.dependencies",
    "target.*.dev-dependencies",
    "target.*.build-dependencies",
];

struct Target {
    path: PathBuf,
    label: String,
    root: PathBuf,
}

struct Candidate {
    name: String,
    directory: PathBuf,
    manifest: PathBuf,
}

struct Scan {
    candidates: Vec<Candidate>,
    notes: Vec<String>,
    workspaces: HashSet<PathBuf>,
}

/// Writes a generated config, or prints it under `dry_run`.
///
/// # Errors
///
/// Returns [`Error::Config`] for an invalid write target, [`Error::Repository`]
/// for a refused or conflicting package, and [`Error::Environment`] when the
/// repository cannot be read or written.
pub fn run(cwd: &Path, config: Option<&Path>, force: bool, dry_run: bool) -> Result<(), Error> {
    let target = resolve_target(cwd, config)?;
    if target.path.is_dir() {
        return Err(Error::Config(format!(
            "cannot write {}: it is a directory",
            target.label
        )));
    }
    if !dry_run && !force && target.path.symlink_metadata().is_ok() {
        return Err(Error::Repository(format!(
            "cannot write {}: it already exists; pass --force to overwrite",
            target.label
        )));
    }

    let scan = scan(&target.root)?;
    print_detected(&scan.candidates);
    for note in &scan.notes {
        eprintln!("{note}");
    }

    if scan.candidates.is_empty() {
        eprintln!("No Cargo.toml or package.json found; nothing written.");
        return Ok(());
    }
    let packages = scan.candidates;

    validate(&packages, &target.label)?;
    let text = template(&packages, &target.root, &scan.workspaces);
    if dry_run {
        print!("{text}");
        io::stdout().flush().map_err(|source| {
            Error::Environment(format!("failed to write the config: {source}"))
        })?;
        return Ok(());
    }
    crate::apply::write_atomic(&target.path, &text)?;
    eprintln!("wrote {}", target.label);
    Ok(())
}

fn resolve_target(cwd: &Path, config: Option<&Path>) -> Result<Target, Error> {
    let worktree = fsconventions::worktree_root(cwd);
    let root = worktree.clone().unwrap_or_else(|| cwd.to_path_buf());
    if let Some(config) = config {
        let path = if config.is_absolute() {
            config.to_path_buf()
        } else {
            cwd.join(config)
        };
        let label = relative_label(&normalize_lexically(&path), &root);
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if !parent.is_dir() {
            return Err(Error::Config(format!(
                "cannot write {label}: its directory does not exist"
            )));
        }
        if let Some(worktree) = &worktree {
            let canonical = if path.exists() {
                fs::canonicalize(&path).map_err(|source| {
                    Error::Environment(format!("failed to resolve `{}`: {source}", path.display()))
                })?
            } else {
                let name = path.file_name().ok_or_else(|| {
                    Error::Config(format!(
                        "cannot write {}: it is outside the worktree {}",
                        path.display(),
                        worktree.display()
                    ))
                })?;
                fs::canonicalize(parent)
                    .map_err(|source| {
                        Error::Environment(format!(
                            "failed to resolve `{}`: {source}",
                            parent.display()
                        ))
                    })?
                    .join(name)
            };
            let canonical_root = fs::canonicalize(worktree).map_err(|source| {
                Error::Environment(format!(
                    "failed to resolve `{}`: {source}",
                    worktree.display()
                ))
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err(Error::Config(format!(
                    "cannot write {}: it is outside the worktree {}",
                    path.display(),
                    canonical_root.display()
                )));
            }
        }
        return Ok(Target { path, label, root });
    }
    let path = fsconventions::discover_config(cwd).unwrap_or_else(|| root.join("conventions.toml"));
    let label = relative_label(&path, &root);
    Ok(Target { path, label, root })
}

fn relative_label(path: &Path, root: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(root) {
        let label = posix_path(relative);
        if !label.is_empty() {
            return label;
        }
    }
    path.display().to_string()
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn posix_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn scan(root: &Path) -> Result<Scan, Error> {
    let mut manifests = Vec::new();
    let mut walk = WalkBuilder::new(root);
    walk.filter_entry(|entry| entry.file_name() != OsStr::new(".git"));
    for entry in walk.build() {
        let entry = entry.map_err(|error| {
            Error::Environment(format!("failed to walk `{}`: {error}", root.display()))
        })?;
        if entry.file_name() != OsStr::new("Cargo.toml") {
            continue;
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let relative = entry.path().strip_prefix(root).map_err(|_| {
            Error::Environment(format!("failed to resolve `{}`", entry.path().display()))
        })?;
        manifests.push(relative.to_path_buf());
    }
    manifests.sort();

    let mut scan = Scan {
        candidates: Vec::new(),
        notes: Vec::new(),
        workspaces: HashSet::new(),
    };
    for manifest in manifests {
        scan_manifest(root, &manifest, &mut scan)?;
    }
    Ok(scan)
}

fn scan_manifest(root: &Path, manifest: &Path, scan: &mut Scan) -> Result<(), Error> {
    let text = fs::read_to_string(root.join(manifest)).map_err(|source| {
        Error::Environment(format!("failed to read `{}`: {source}", manifest.display()))
    })?;
    let table: toml::Table = toml::from_str(&text).map_err(|error| {
        Error::Repository(format!(
            "`{}` is not valid TOML: {error}",
            manifest.display()
        ))
    })?;
    let directory = manifest
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    if table.get("workspace").is_some_and(toml::Value::is_table) {
        scan.workspaces.insert(directory.clone());
    }
    let Some(package) = table.get("package").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    let Some(name) = package.get("name").and_then(toml::Value::as_str) else {
        scan.notes
            .push(format!("skipped {}: no package.name", posix_path(manifest)));
        return Ok(());
    };
    match package.get("version") {
        Some(toml::Value::String(_)) => {}
        Some(toml::Value::Table(version))
            if version.get("workspace").and_then(toml::Value::as_bool) == Some(true) =>
        {
            scan.notes.push(format!(
                "skipped {}: version is inherited from the workspace; declare an explicit version",
                posix_path(manifest)
            ));
            return Ok(());
        }
        _ => {
            scan.notes.push(format!(
                "skipped {}: no package.version",
                posix_path(manifest)
            ));
            return Ok(());
        }
    }
    scan.candidates.push(Candidate {
        name: name.to_owned(),
        directory,
        manifest: manifest.to_path_buf(),
    });
    Ok(())
}

fn print_detected(candidates: &[Candidate]) {
    if candidates.is_empty() {
        return;
    }
    eprintln!("Detected manifests:");
    for candidate in candidates {
        eprintln!("  cargo  {}", posix_path(&candidate.manifest));
    }
    eprintln!();
}

fn valid_name(name: &str) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && characters.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '.' | '_' | '-')
        })
}

fn validate(candidates: &[Candidate], target: &str) -> Result<(), Error> {
    for candidate in candidates {
        if !valid_name(&candidate.name) {
            return Err(grouping_error(
                target,
                &format!(
                    "package name `{}` from `{}` must match `^[a-z0-9][a-z0-9._-]*$`; rename it or configure manually",
                    candidate.name,
                    posix_path(&candidate.manifest)
                ),
            ));
        }
    }
    for (index, candidate) in candidates.iter().enumerate() {
        if let Some(previous) = candidates
            .iter()
            .take(index)
            .find(|other| other.name == candidate.name)
        {
            return Err(grouping_error(
                target,
                &format!(
                    "package name `{}` is declared by both `{}` and `{}`; rename one or configure manually",
                    candidate.name,
                    posix_path(&previous.manifest),
                    posix_path(&candidate.manifest)
                ),
            ));
        }
    }
    for child in candidates {
        for ancestor in child.directory.ancestors().skip(1) {
            let Some(parent) = candidates.iter().find(|other| other.directory == ancestor) else {
                continue;
            };
            let root = if parent.directory.as_os_str().is_empty() {
                " (the repository root)"
            } else {
                ""
            };
            return Err(grouping_error(
                target,
                &format!(
                    "`{}` is nested inside `{}`{root}; the config forbids nested package paths",
                    posix_path(&child.manifest),
                    posix_path(&parent.manifest)
                ),
            ));
        }
    }
    Ok(())
}

fn grouping_error(target: &str, message: &str) -> Error {
    Error::Repository(format!("cannot write {target}: {message}"))
}

fn lockfile(candidate: &Candidate, root: &Path, workspaces: &HashSet<PathBuf>) -> Option<String> {
    let workspace = candidate
        .directory
        .ancestors()
        .find(|ancestor| workspaces.contains(*ancestor))
        .unwrap_or(&candidate.directory);
    let path = workspace.join("Cargo.lock");
    if root.join(&path).is_file() {
        Some(posix_path(&path))
    } else {
        None
    }
}

fn template(candidates: &[Candidate], root: &Path, workspaces: &HashSet<PathBuf>) -> String {
    let mut text = String::new();
    text.push_str("# conventions.toml, generated by `fsversion --init`.\n");
    text.push_str("# Unknown sections and keys are errors.\n\n");
    text.push_str("[commit]\ntypes = ");
    push_array(&mut text, &fsconventions::config::DEFAULT_TYPES);
    text.push_str("scopes = []\n");
    text.push_str("header-length = 100\n");
    text.push_str("body-line-length = 100\n");
    text.push_str("footer-line-length = 100\n");
    text.push_str("allow-empty-scope = false\n");
    text.push_str("ignore-merge-commits = true\n");
    text.push_str("ignore-fixup-squash = true\n");
    for (title, types) in [
        ("Added", &["feat"][..]),
        ("Changed", &["perf", "refactor"][..]),
        ("Deprecated", &[][..]),
        ("Removed", &[][..]),
        ("Fixed", &["fix"][..]),
        ("Security", &[][..]),
    ] {
        push_section(&mut text, title, types);
    }
    text.push_str("\n[version]\ntag-template = ");
    let tag_template = if candidates.len() > 1 {
        "{package}-v{version}"
    } else {
        "v{version}"
    };
    text.push_str(&toml_string(tag_template));
    text.push('\n');
    text.push_str("first-version = \"0.1.0\"\n");
    text.push_str("breaking-pre-1 = \"minor\"\n");
    text.push_str("write-version = true\n");
    text.push_str("tag = true\n");
    text.push_str("commit = true\n");
    for candidate in candidates {
        text.push_str("\n[[version.packages]]\nname = ");
        text.push_str(&toml_string(&candidate.name));
        text.push_str("\npath = ");
        text.push_str(&toml_string(&posix_path(&candidate.directory)));
        text.push_str("\n\n[[version.packages.files]]\npath = ");
        text.push_str(&toml_string(&posix_path(&candidate.manifest)));
        text.push_str("\nformat = \"toml\"\nkey = \"package.version\"\n");
        if let Some(lockfile) = lockfile(candidate, root, workspaces) {
            text.push_str("\n[[version.packages.lockfiles]]\npath = ");
            text.push_str(&toml_string(&lockfile));
            text.push_str(
                "\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\nabsent = [\"source\"]\n",
            );
        }
        text.push_str("\n[version.packages.dependents]\nmanifest = ");
        text.push_str(&toml_string(&posix_path(&candidate.manifest)));
        text.push_str("\nname-key = \"package.name\"\ntables = ");
        push_array(&mut text, &CARGO_DEPENDENCY_TABLES);
        text.push_str("requirement = \"cargo\"\n");
        text.push_str("rename-key = \"package\"\n");
        text.push_str(
            "workspace = { table = \"workspace.dependencies\", marker = \"workspace\" }\n",
        );
    }
    let mut text = text.trim_end().to_owned();
    text.push('\n');
    text
}

fn push_array(text: &mut String, values: &[&str]) {
    text.push_str("[\n");
    for value in values {
        text.push_str("  ");
        text.push_str(&toml_string(value));
        text.push_str(",\n");
    }
    text.push_str("]\n");
}

fn push_section(text: &mut String, title: &str, types: &[&str]) {
    text.push_str("\n[[changelog.sections]]\ntitle = ");
    text.push_str(&toml_string(title));
    text.push_str("\ntypes = [");
    for (index, kind) in types.iter().enumerate() {
        if index != 0 {
            text.push_str(", ");
        }
        text.push_str(&toml_string(kind));
    }
    text.push_str("]\n");
}

fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_package_list_still_writes_a_parsable_config() {
        let text = template(&[], Path::new(""), &HashSet::new());
        let config = fsconventions::Config::from_toml(&text).unwrap();
        assert_eq!(config.version.tag_template, "v{version}");
        assert_eq!(config.version.packages.len(), 0);
    }
}
